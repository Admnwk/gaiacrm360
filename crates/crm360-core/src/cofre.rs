// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cofre da chave do banco.
//!
//! * O banco e' cifrado inteiro (SQLCipher) com uma CHAVE de 256 bits sorteada na criacao. Ela nunca fica em claro
//!   no disco: vive no arquivo `<banco>.cofre`, embrulhada em AES-256-GCM.
//! * Quem embrulha e' o SEGREDO do operador, um arquivo com 32 bytes ou mais (o padrao sorteia 32 e grava em
//!   hexadecimal). Do segredo sai, por Argon2id (64 MiB, 3 passadas), a chave que embrulha. Trocar o segredo e'
//!   reembrulhar a mesma chave: o banco nao muda.
//! * A FRASE DE RECUPERACAO (8 grupos de 6 simbolos, ~238 bits) embrulha a mesma chave de novo, num segundo lugar do
//!   cofre. Perdeu o segredo: a frase abre e a chave volta a ser embrulhada por um segredo novo. A frase continua
//!   valendo; gerar outra aposenta a anterior.
//! * Sem cofre e com banco existente, nada nasce: chave nova por cima de dado vivo perderia o banco inteiro.
//! * O cofre e' gravado num arquivo temporario e trocado de uma vez: queda no meio deixa o anterior inteiro.
//!
//! O cofre vai junto do backup (sem ele a copia nao abre); o segredo e a frase, nunca.

use std::fmt;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::mensagens::Codigo;

/// Tamanho da chave do banco e do segredo minimo, em bytes.
const BYTES: usize = 32;
/// Custo do Argon2id: memoria em KiB, passadas, vias.
const KDF_M: u32 = 65_536;
const KDF_T: u32 = 3;
const KDF_P: u32 = 1;
/// Simbolos da frase: sem 0/O, 1/I/L, que se confundem ao copiar a mao.
const ALFABETO: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
const GRUPOS: usize = 8;
const POR_GRUPO: usize = 6;
/// Cabecalho de todo arquivo SQLite que NAO esta cifrado.
const CABECALHO_CLARO: &[u8; 16] = b"SQLite format 3\0";

/// O que pode dar errado com o cofre e com o banco cifrado.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ErroCofre {
    /// Nao ha cofre nem banco: e' a primeira partida.
    #[error("cofre ausente")]
    Ausente,
    /// Ha banco e nao ha cofre: nenhuma chave nova nasce por cima do dado.
    #[error("banco sem cofre")]
    BancoSemCofre,
    /// O cofre ja' existe (ou o arquivo de segredo, ao criar um novo).
    #[error("ja existe")]
    JaExiste,
    /// O cofre nao e' um cofre legivel.
    #[error("cofre corrompido")]
    Corrompido,
    /// O segredo nao abre o cofre.
    #[error("segredo invalido")]
    SegredoInvalido,
    /// O arquivo do segredo tem menos de 32 bytes.
    #[error("segredo fraco")]
    SegredoFraco,
    /// O arquivo do segredo nao foi achado ou nao abre.
    #[error("sem segredo: {0}")]
    SemSegredo(String),
    /// A frase de recuperacao nao abre o cofre.
    #[error("frase invalida")]
    FraseInvalida,
    /// O banco esta em claro: precisa da copia cifrada antes de usar.
    #[error("banco em claro")]
    BancoEmClaro,
    /// A chave nao abre o banco (cofre de outro banco).
    #[error("chave nao abre o banco")]
    ChaveNaoAbre,
    /// O banco esta danificado: a conferencia da partida achou defeito.
    #[error("banco danificado: {0}")]
    Danificado(String),
    /// O banco e' de uma versao do sistema mais nova que esta.
    #[error("banco da versao {banco}, este programa vai ate' a {programa}")]
    VersaoMaisNova {
        /// A versao do banco.
        banco: i64,
        /// A ultima versao que este programa conhece.
        programa: i64,
    },
    /// O arquivo do banco, ou a pasta, nao aceita gravacao.
    #[error("banco so' leitura")]
    SoLeitura,
    /// O banco abriu, mas o arquivo nao ficou cifrado (o SQLite em uso nao cifra).
    #[error("banco sem cifra")]
    SemCifra,
    /// O destino da copia cifrada ja' existe.
    #[error("destino existe")]
    DestinoExiste,
    /// A origem da copia cifrada nao e' um banco em claro.
    #[error("origem nao esta em claro")]
    OrigemNaoEmClaro,
    /// A copia cifrada nao bate com a origem.
    #[error("copia diferente: {0}")]
    CopiaDiferente(String),
    /// Disco.
    #[error("disco: {0}")]
    Disco(String),
    /// Banco.
    #[error("banco: {0}")]
    Banco(String),
}

impl ErroCofre {
    /// O codigo do catalogo de mensagens.
    pub fn codigo(&self) -> Codigo {
        match self {
            ErroCofre::Ausente => "cofre.ausente",
            ErroCofre::BancoSemCofre => "cofre.banco_sem_cofre",
            ErroCofre::JaExiste => "cofre.ja_existe",
            ErroCofre::Corrompido => "cofre.corrompido",
            ErroCofre::SegredoInvalido => "cofre.segredo_invalido",
            ErroCofre::SegredoFraco => "cofre.segredo_fraco",
            ErroCofre::SemSegredo(_) => "cofre.sem_segredo",
            ErroCofre::FraseInvalida => "cofre.frase_invalida",
            ErroCofre::BancoEmClaro => "cofre.banco_em_claro",
            ErroCofre::ChaveNaoAbre => "cofre.chave_nao_abre",
            ErroCofre::Danificado(_) => "geral.banco_danificado",
            ErroCofre::VersaoMaisNova { .. } => "cofre.versao_mais_nova",
            ErroCofre::SoLeitura => "cofre.so_leitura",
            ErroCofre::SemCifra => "cofre.sem_cifra",
            ErroCofre::DestinoExiste => "cofre.destino_existe",
            ErroCofre::OrigemNaoEmClaro => "cofre.origem_nao_em_claro",
            ErroCofre::CopiaDiferente(_) => "cofre.copia_diferente",
            ErroCofre::Disco(_) => "cofre.disco",
            ErroCofre::Banco(_) => "geral.interno",
        }
    }
}

impl From<std::io::Error> for ErroCofre {
    fn from(e: std::io::Error) -> Self {
        ErroCofre::Disco(e.to_string())
    }
}

impl From<sqlx::Error> for ErroCofre {
    fn from(e: sqlx::Error) -> Self {
        ErroCofre::Banco(e.to_string())
    }
}

impl From<sqlx::migrate::MigrateError> for ErroCofre {
    fn from(e: sqlx::migrate::MigrateError) -> Self {
        ErroCofre::Banco(e.to_string())
    }
}

type R<T> = Result<T, ErroCofre>;

// ------------------------------------------------------------------ chave e segredo

/// A chave do banco. Nao se imprime nem se compara; some da memoria ao sair de uso.
pub struct Chave([u8; BYTES]);

impl Chave {
    /// Uma chave sorteada.
    pub fn nova() -> R<Self> {
        let mut b = [0u8; BYTES];
        sortear(&mut b)?;
        Ok(Self(b))
    }

    /// Uma segunda copia na memoria (o banco aberto guarda a sua para conferir o backup).
    pub(crate) fn duplicar(&self) -> Self {
        Self(self.0)
    }

    /// Uma chave de outro uso, derivada desta por HMAC-SHA256 com o `rotulo` (cada uso o seu): quem tem so' a
    /// derivada nao chega a chave do banco.
    pub(crate) fn derivar(&self, rotulo: &str) -> [u8; BYTES] {
        crate::acaso::hmac(&self.0, rotulo.as_bytes())
    }

    /// O valor do `PRAGMA key` do SQLCipher: chave crua em hexadecimal, sem derivacao (ela ja' e' aleatoria).
    pub(crate) fn pragma(&self) -> String {
        format!("\"x'{}'\"", hex(&self.0))
    }
}

impl fmt::Debug for Chave {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Chave(..)")
    }
}

impl Drop for Chave {
    fn drop(&mut self) {
        apagar(&mut self.0);
    }
}

/// O segredo do operador: o conteudo de um arquivo, sem espacos e quebras de linha nas pontas.
pub struct Segredo(Vec<u8>);

/// A marca que o Bloco de Notas poe no comeco do arquivo salvo como "UTF-8 com BOM". Nao se ve, e nao e' do segredo.
const BOM: &[u8] = b"\xEF\xBB\xBF";

impl Segredo {
    /// Le o segredo de um arquivo.
    pub fn de_arquivo(arquivo: &Path) -> R<Self> {
        let bruto = std::fs::read(arquivo)
            .map_err(|e| ErroCofre::SemSegredo(format!("{}: {e}", arquivo.display())))?;
        let s = bruto.trim_ascii().to_vec();
        let mut bruto = bruto;
        apagar(&mut bruto);
        // com a marca do editor na conta: o cofre feito quando ela entrava no segredo tem de abrir (ver `forte`)
        if s.len() < BYTES {
            return Err(ErroCofre::SegredoFraco);
        }
        Ok(Self(s))
    }

    /// O segredo sem a marca do editor de texto ([`BOM`]) e sem os espacos que vinham depois dela.
    fn valor(&self) -> &[u8] {
        match self.0.strip_prefix(BOM) {
            Some(resto) => resto.trim_ascii(),
            None => &self.0,
        }
    }

    /// O segredo que vai fechar um cofre: o tamanho minimo conta sem a marca.
    fn forte(&self) -> R<&[u8]> {
        let v = self.valor();
        if v.len() < BYTES {
            return Err(ErroCofre::SegredoFraco);
        }
        Ok(v)
    }

    /// Sorteia um segredo novo e grava no arquivo, que nao pode existir.
    pub fn novo_em_arquivo(arquivo: &Path) -> R<Self> {
        let mut b = [0u8; BYTES];
        sortear(&mut b)?;
        let texto = hex(&b);
        apagar(&mut b);
        if let Some(pasta) = arquivo.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(pasta)?;
        }
        let mut f = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(arquivo)
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(ErroCofre::JaExiste)
            }
            Err(e) => return Err(e.into()),
        };
        f.write_all(texto.as_bytes())?;
        f.write_all(b"\n")?;
        f.sync_all()?;
        Ok(Self(texto.into_bytes()))
    }
}

impl fmt::Debug for Segredo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Segredo(..)")
    }
}

impl Drop for Segredo {
    fn drop(&mut self) {
        apagar(&mut self.0);
    }
}

// ------------------------------------------------------------------ o arquivo do cofre

#[derive(Serialize, Deserialize)]
struct Arquivo {
    v: u32,
    principal: Embrulho,
    recuperacao: Option<Embrulho>,
    trocado_em: String,
}

#[derive(Serialize, Deserialize)]
struct Embrulho {
    kdf: Kdf,
    nonce: String,
    dek: String,
}

#[derive(Serialize, Deserialize)]
struct Kdf {
    alg: String,
    m: u32,
    t: u32,
    p: u32,
    salt: String,
}

/// Lugar do embrulho: entra no texto associado do AES-GCM, entao um embrulho nao vale no lugar do outro.
#[derive(Clone, Copy)]
enum Lugar {
    Principal,
    Recuperacao,
}

impl Lugar {
    fn aad(self) -> &'static [u8] {
        match self {
            Lugar::Principal => b"gaiacrm360 cofre v1 principal",
            Lugar::Recuperacao => b"gaiacrm360 cofre v1 recuperacao",
        }
    }
}

/// O arquivo do cofre de um banco: `<banco>.cofre`.
pub fn caminho_do_cofre(banco: &Path) -> PathBuf {
    let mut s = banco.as_os_str().to_owned();
    s.push(".cofre");
    PathBuf::from(s)
}

fn kek(segredo: &[u8], salt: &[u8], kdf: &Kdf) -> R<[u8; BYTES]> {
    if kdf.alg != "argon2id" {
        return Err(ErroCofre::Corrompido);
    }
    let params =
        Params::new(kdf.m, kdf.t, kdf.p, Some(BYTES)).map_err(|_| ErroCofre::Corrompido)?;
    let mut saida = [0u8; BYTES];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(segredo, salt, &mut saida)
        .map_err(|_| ErroCofre::Corrompido)?;
    Ok(saida)
}

fn embrulhar(chave: &Chave, segredo: &[u8], lugar: Lugar) -> R<Embrulho> {
    let mut salt = [0u8; 16];
    sortear(&mut salt)?;
    let mut nonce = [0u8; 12];
    sortear(&mut nonce)?;
    let kdf = Kdf {
        alg: "argon2id".into(),
        m: KDF_M,
        t: KDF_T,
        p: KDF_P,
        salt: BASE64.encode(salt),
    };
    let mut k = kek(segredo, &salt, &kdf)?;
    let cifra = Aes256Gcm::new(&Key::<Aes256Gcm>::from(k));
    apagar(&mut k);
    let dek = cifra
        .encrypt(
            &Nonce::from(nonce),
            Payload {
                msg: &chave.0,
                aad: lugar.aad(),
            },
        )
        .map_err(|_| ErroCofre::Corrompido)?;
    Ok(Embrulho {
        kdf,
        nonce: BASE64.encode(nonce),
        dek: BASE64.encode(dek),
    })
}

/// Abre um embrulho. `None` = o segredo (ou a frase) nao confere.
fn desembrulhar(e: &Embrulho, segredo: &[u8], lugar: Lugar) -> R<Option<Chave>> {
    let salt = BASE64
        .decode(&e.kdf.salt)
        .map_err(|_| ErroCofre::Corrompido)?;
    let nonce: [u8; 12] = BASE64
        .decode(&e.nonce)
        .ok()
        .and_then(|n| n.try_into().ok())
        .ok_or(ErroCofre::Corrompido)?;
    let dek = BASE64.decode(&e.dek).map_err(|_| ErroCofre::Corrompido)?;
    let mut k = kek(segredo, &salt, &e.kdf)?;
    let cifra = Aes256Gcm::new(&Key::<Aes256Gcm>::from(k));
    apagar(&mut k);
    let Ok(mut aberto) = cifra.decrypt(
        &Nonce::from(nonce),
        Payload {
            msg: &dek,
            aad: lugar.aad(),
        },
    ) else {
        return Ok(None);
    };
    let chave = <[u8; BYTES]>::try_from(aberto.as_slice()).map_err(|_| ErroCofre::Corrompido);
    apagar(&mut aberto);
    Ok(Some(Chave(chave?)))
}

fn ler(banco: &Path) -> R<Arquivo> {
    let c = caminho_do_cofre(banco);
    let bruto = match std::fs::read(&c) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(if banco.exists() {
                ErroCofre::BancoSemCofre
            } else {
                ErroCofre::Ausente
            })
        }
        Err(e) => return Err(e.into()),
    };
    let a: Arquivo = serde_json::from_slice(&bruto).map_err(|_| ErroCofre::Corrompido)?;
    if a.v != 1 {
        return Err(ErroCofre::Corrompido);
    }
    Ok(a)
}

/// Grava num temporario ao lado e troca de uma vez.
fn gravar(banco: &Path, a: &Arquivo) -> R<()> {
    let c = caminho_do_cofre(banco);
    let mut tmp = c.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let json = serde_json::to_vec_pretty(a).map_err(|_| ErroCofre::Corrompido)?;
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&json)?;
        f.sync_all()?;
    }
    if let Err(e) = std::fs::rename(&tmp, &c) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

// ------------------------------------------------------------------ operacoes

/// A vez de mudar o cofre: ler, mudar e gravar e' de um de cada vez, senao a mudanca de um some na gravacao do outro
/// (duas janelas da linha de comando). E' uma trava do sistema operacional sobre `<cofre>.trava`, solta quando o
/// arquivo fecha. Quem so' abre o cofre nao precisa dela: a troca do arquivo e' de uma vez.
fn vez(banco: &Path) -> R<std::fs::File> {
    let mut p = caminho_do_cofre(banco).into_os_string();
    p.push(".trava");
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(p)?;
    f.lock()?;
    Ok(f)
}

/// O cofre para mudar, com a vez tomada. Sem cofre, o erro sai antes de criar a trava.
fn ler_para_mudar(banco: &Path) -> R<(Arquivo, std::fs::File)> {
    ler(banco)?;
    let v = vez(banco)?;
    Ok((ler(banco)?, v))
}

fn conferir_vago(banco: &Path) -> R<()> {
    if caminho_do_cofre(banco).exists() {
        return Err(ErroCofre::JaExiste);
    }
    if banco.exists() {
        return Err(ErroCofre::BancoSemCofre);
    }
    Ok(())
}

/// Cria o cofre de um banco que ainda nao existe: sorteia a chave e a frase de recuperacao. A frase volta uma vez
/// so', para ser mostrada e anotada; ela nao fica em lugar nenhum.
pub fn criar(banco: &Path, segredo: &Segredo) -> R<(Chave, String)> {
    conferir_vago(banco)?;
    let _vez = vez(banco)?;
    conferir_vago(banco)?;
    let chave = Chave::nova()?;
    let frase = sortear_frase()?;
    let a = Arquivo {
        v: 1,
        principal: embrulhar(&chave, segredo.forte()?, Lugar::Principal)?,
        recuperacao: Some(embrulhar(
            &chave,
            frase_normal(&frase).as_bytes(),
            Lugar::Recuperacao,
        )?),
        trocado_em: crate::tempo::agora_texto(),
    };
    gravar(banco, &a)?;
    Ok((chave, frase))
}

/// Abre o cofre com o segredo e devolve a chave do banco.
pub fn abrir(banco: &Path, segredo: &Segredo) -> R<Chave> {
    abrir_principal(&ler(banco)?, segredo)
}

/// O segredo sem a marca do editor abre primeiro; com ela, o cofre feito quando a marca entrava no segredo.
fn abrir_principal(a: &Arquivo, segredo: &Segredo) -> R<Chave> {
    let mut chave = desembrulhar(&a.principal, segredo.valor(), Lugar::Principal)?;
    if chave.is_none() && segredo.valor().len() != segredo.0.len() {
        chave = desembrulhar(&a.principal, &segredo.0, Lugar::Principal)?;
    }
    chave.ok_or(ErroCofre::SegredoInvalido)
}

/// Troca o segredo: a mesma chave, embrulhada pelo novo. A frase continua valendo.
pub fn trocar_segredo(banco: &Path, atual: &Segredo, novo: &Segredo) -> R<()> {
    let (mut a, _vez) = ler_para_mudar(banco)?;
    let chave = abrir_principal(&a, atual)?;
    a.principal = embrulhar(&chave, novo.forte()?, Lugar::Principal)?;
    a.trocado_em = crate::tempo::agora_texto();
    gravar(banco, &a)
}

/// Gera uma frase de recuperacao nova (a anterior deixa de valer).
pub fn nova_frase(banco: &Path, segredo: &Segredo) -> R<String> {
    let (mut a, _vez) = ler_para_mudar(banco)?;
    let chave = abrir_principal(&a, segredo)?;
    let frase = sortear_frase()?;
    a.recuperacao = Some(embrulhar(
        &chave,
        frase_normal(&frase).as_bytes(),
        Lugar::Recuperacao,
    )?);
    a.trocado_em = crate::tempo::agora_texto();
    gravar(banco, &a)?;
    Ok(frase)
}

/// Perdeu o segredo: a frase abre e a chave passa a ser embrulhada pelo segredo novo. A frase continua valendo.
pub fn recuperar(banco: &Path, frase: &str, novo: &Segredo) -> R<()> {
    let (mut a, _vez) = ler_para_mudar(banco)?;
    let normal = frase_normal(frase);
    if normal.len() != GRUPOS * POR_GRUPO {
        return Err(ErroCofre::FraseInvalida);
    }
    let e = a.recuperacao.as_ref().ok_or(ErroCofre::FraseInvalida)?;
    let chave =
        desembrulhar(e, normal.as_bytes(), Lugar::Recuperacao)?.ok_or(ErroCofre::FraseInvalida)?;
    a.principal = embrulhar(&chave, novo.forte()?, Lugar::Principal)?;
    a.trocado_em = crate::tempo::agora_texto();
    gravar(banco, &a)
}

/// O arquivo e' um SQLite legivel (nao cifrado)? Arquivo vazio ou inexistente nao e'.
pub fn esta_em_claro(arquivo: &Path) -> R<bool> {
    use std::io::Read as _;
    let mut f = match std::fs::File::open(arquivo) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let mut cab = [0u8; 16];
    let mut lidos = 0;
    while lidos < cab.len() {
        let n = f.read(&mut cab[lidos..])?;
        if n == 0 {
            break;
        }
        lidos += n;
    }
    Ok(lidos == cab.len() && &cab == CABECALHO_CLARO)
}

// ------------------------------------------------------------------ frase

fn sortear_frase() -> R<String> {
    let mut s = String::with_capacity(GRUPOS * (POR_GRUPO + 1));
    for g in 0..GRUPOS {
        if g > 0 {
            s.push('-');
        }
        for _ in 0..POR_GRUPO {
            s.push(char::from(ALFABETO[simbolo()?]));
        }
    }
    Ok(s)
}

/// Um indice do alfabeto sem vies: byte acima do maior multiplo de 31 e' descartado.
fn simbolo() -> R<usize> {
    let limite = 256 - (256 % ALFABETO.len());
    loop {
        let mut b = [0u8; 1];
        sortear(&mut b)?;
        let v = usize::from(b[0]);
        if v < limite {
            return Ok(v % ALFABETO.len());
        }
    }
}

/// Maiusculas, so' os simbolos do alfabeto: espaco, traco e quebra de linha somem.
fn frase_normal(frase: &str) -> String {
    frase
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| c.is_ascii() && ALFABETO.contains(&(*c as u8)))
        .collect()
}

// ------------------------------------------------------------------ apoio

fn sortear(buf: &mut [u8]) -> R<()> {
    getrandom::fill(buf).map_err(|e| ErroCofre::Disco(format!("gerador aleatorio: {e}")))
}

fn hex(bytes: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(char::from(D[usize::from(b >> 4)]));
        s.push(char::from(D[usize::from(b & 0x0f)]));
    }
    s
}

/// Zera o buffer antes de solta-lo. Sem `unsafe` (proibido neste crate) nao ha escrita volatil; o `black_box`
/// dificulta o compilador de tirar a escrita, mas nao e' garantia: e' reducao de exposicao, nao prova.
fn apagar(buf: &mut [u8]) {
    buf.fill(0);
    std::hint::black_box(&*buf);
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn frase_normal_aceita_minusculas_e_separadores() {
        assert_eq!(frase_normal("ab2-cd3 ef4\n"), "AB2CD3EF4");
        // letras fora do alfabeto (0, O, 1, I, L) nao contam
        assert_eq!(frase_normal("O0I1L"), "");
    }

    #[test]
    fn simbolos_cobrem_o_alfabeto() {
        let mut visto = [false; 31];
        for _ in 0..3_000 {
            visto[simbolo().unwrap()] = true;
        }
        assert!(visto.iter().all(|v| *v));
    }

    fn segredo(bytes: &[u8]) -> R<Segredo> {
        let p = std::env::temp_dir().join(format!(
            "crm360-seg-{}-{}",
            std::process::id(),
            hex(&{
                let mut b = [0u8; 8];
                sortear(&mut b).unwrap();
                b
            })
        ));
        std::fs::write(&p, bytes).unwrap();
        let s = Segredo::de_arquivo(&p);
        std::fs::remove_file(&p).unwrap();
        s
    }

    /// O cofre feito quando a marca do editor entrava no segredo, e contava no tamanho, continua abrindo com o mesmo arquivo.
    #[test]
    fn cofre_antigo_com_a_marca_no_segredo_abre() {
        let mut b = [0u8; 8];
        sortear(&mut b).unwrap();
        let pasta = std::env::temp_dir().join(format!("crm360-bom-{}", hex(&b)));
        std::fs::create_dir(&pasta).unwrap();
        for tamanho in [29, 30, 31, 32] {
            let banco = pasta.join(format!("{tamanho}.db"));
            let antigo = segredo(&[BOM, &vec![b'a'; tamanho]].concat()).unwrap();
            let (chave, _frase) = criar(&banco, &segredo(&[b'z'; 40]).unwrap()).unwrap();
            let mut a = ler(&banco).unwrap();
            a.principal = embrulhar(&chave, &antigo.0, Lugar::Principal).unwrap();
            gravar(&banco, &a).unwrap();
            assert_eq!(abrir(&banco, &antigo).unwrap().0, chave.0, "{tamanho}");
            nova_frase(&banco, &antigo).unwrap();
        }
        std::fs::remove_dir_all(&pasta).unwrap();
    }

    /// Com a marca ou sem ela, com espacos ou sem, o segredo e' o mesmo; e so' os caracteres dele contam no tamanho.
    #[test]
    fn a_marca_e_os_espacos_nao_mudam_o_segredo() {
        let letras = [b'k'; 32];
        let com = segredo(&[BOM, b"  ", &letras, b"\r\n"].concat()).unwrap();
        let sem = segredo(&[b"  ".as_slice(), &letras].concat()).unwrap();
        assert_eq!(com.valor(), sem.valor());
        assert_eq!(com.forte().unwrap(), letras);
        let curto = segredo(&[BOM, &[b' '; 31], b"x"].concat()).unwrap();
        assert!(matches!(curto.forte(), Err(ErroCofre::SegredoFraco)));
    }
}
