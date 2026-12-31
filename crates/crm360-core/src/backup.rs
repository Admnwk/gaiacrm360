// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Backup e restauracao do banco.
//!
//! * O backup e' um `VACUUM INTO` no banco vivo: uma leitura so', consistente, enquanto o sistema segue gravando. A
//!   copia sai cifrada com a mesma chave e o cofre vai junto (sem ele, ela nao abre em outra maquina). O segredo e a
//!   frase nunca vao.
//! * Toda copia e' CONFERIDA antes de valer: abre com a chave, `integrity_check`, `cipher_integrity_check`,
//!   `foreign_key_check`, todas as tabelas lidas ate' o fim e a versao do banco. Copia que nao passa e' apagada.
//! * A rotacao guarda o mais novo de cada um dos ultimos N dias, N semanas e N meses EM QUE HOUVE backup (a semana sem
//!   backup nao gasta a vez de uma antiga), e nunca apaga o mais novo. Regra que nao se le nao apaga nada.
//! * Restaurar e' operacao com o sistema PARADO (a trava do servidor recusa): confere o backup e a versao do banco
//!   dele ANTES de tocar em qualquer coisa, guarda o banco de antes inteiro (com o cofre) e so' entao troca. Falhou em
//!   qualquer passo, ate' o banco restaurado abrir e a trilha gravar, o de antes volta ao lugar.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions as _, Connection as _};
use time::{OffsetDateTime, UtcOffset};

use crate::arquivo_ao_lado;
use crate::banco::{self, Banco};
use crate::cofre::{self, Chave, ErroCofre, Segredo};
use crate::configuracao;
use crate::erro::{Erro, Resultado};
use crate::evento::{self, Autor};
use crate::mensagens::Codigo;
use crate::tempo;

/// Tipos de evento do backup (o texto esta no catalogo, com o prefixo `evento.`).
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Backup feito; `dados` = arquivo, tamanho, tabelas, linhas.
    pub const FEITO: Codigo = "backup.feito";
    /// Banco restaurado de um backup; `dados` = arquivo, pasta do banco de antes.
    pub const RESTAURADO: Codigo = "backup.restaurado";
    /// Regra de rotacao mudada; `dados` = diarios, semanais, mensais.
    pub const POLITICA: Codigo = "backup.politica";
}

const PREFIXO: &str = "gaiacrm360_";
const SUFIXO: &str = ".db";
/// A pasta em que a restauracao guarda o banco de antes.
const PREFIXO_GUARDADO: &str = "antes_da_restauracao_";

/// O que pode dar errado no backup e na restauracao.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ErroBackup {
    /// O banco nao e' um arquivo (banco em memoria).
    #[error("banco sem arquivo")]
    SemArquivo,
    /// A copia nao passou na conferencia.
    #[error("copia invalida: {0}")]
    Invalido(String),
    /// O backup nao tem o cofre ao lado.
    #[error("backup sem cofre")]
    SemCofre,
    /// O backup e' de uma versao do sistema mais nova que esta.
    #[error("backup da versao {backup}, este programa vai ate' a {programa}")]
    VersaoMaisNova {
        /// A versao do banco do backup.
        backup: i64,
        /// A ultima versao que este programa conhece.
        programa: i64,
    },
    /// O banco esta em uso (servidor no ar).
    #[error("banco em uso")]
    EmUso,
    /// Regra de rotacao fora da faixa.
    #[error("politica invalida")]
    PoliticaInvalida,
    /// Outro backup esta sendo feito agora.
    #[error("backup em andamento")]
    EmAndamento,
    /// Uma restauracao parou no meio da troca: o banco nao esta no lugar e o resto dela (o nome) esta ao lado.
    #[error("restauracao interrompida: {0}")]
    Interrompida(String),
    /// O cofre esta no lugar e o banco dele nao: falta o arquivo, ou ele tem zero byte.
    #[error("o banco sumiu")]
    BancoSumiu,
    /// O backup que se faz antes de atualizar o banco nao saiu.
    #[error("copia antes de atualizar: {0}")]
    AntesDeAtualizar(String),
    /// O cofre.
    #[error("cofre: {0}")]
    Cofre(#[from] ErroCofre),
    /// A pasta dos backups (de rede, em geral) nao respondeu no prazo.
    #[error("a pasta dos backups nao respondeu")]
    SemResposta,
    /// O disco da copia encheu.
    #[error("disco cheio")]
    DiscoCheio,
    /// Disco.
    #[error("disco: {0}")]
    Disco(String),
    /// Falha inesperada (panico) no meio do backup.
    #[error("interno: {0}")]
    Interno(String),
}

impl ErroBackup {
    /// O codigo do catalogo de mensagens.
    pub fn codigo(&self) -> Codigo {
        match self {
            ErroBackup::SemArquivo => "backup.sem_arquivo",
            ErroBackup::Invalido(_) => "backup.invalido",
            ErroBackup::SemCofre => "backup.sem_cofre",
            ErroBackup::VersaoMaisNova { .. } => "backup.versao_mais_nova",
            ErroBackup::EmUso => "backup.em_uso",
            ErroBackup::PoliticaInvalida => "backup.politica_invalida",
            ErroBackup::EmAndamento => "backup.em_andamento",
            ErroBackup::Interrompida(_) => "backup.interrompida",
            ErroBackup::BancoSumiu => "backup.banco_sumiu",
            ErroBackup::AntesDeAtualizar(_) => "backup.antes_de_atualizar",
            ErroBackup::Cofre(e) => e.codigo(),
            ErroBackup::SemResposta => "backup.sem_resposta",
            ErroBackup::DiscoCheio => "backup.disco_cheio",
            ErroBackup::Disco(_) => "backup.disco",
            ErroBackup::Interno(_) => "geral.interno",
        }
    }
}

impl From<std::io::Error> for ErroBackup {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::StorageFull {
            return ErroBackup::DiscoCheio;
        }
        ErroBackup::Disco(e.to_string())
    }
}

type R<T> = Result<T, ErroBackup>;

/// Uma copia feita e conferida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copia {
    /// O nome do arquivo (sem a pasta).
    pub nome: String,
    /// Bytes do arquivo.
    pub bytes: u64,
    /// Tabelas.
    pub tabelas: usize,
    /// Linhas somadas de todas as tabelas.
    pub linhas: i64,
    /// A versao do banco (a ultima migracao aplicada).
    pub versao: i64,
    /// `false` = a copia vale, mas a trilha nao gravou o registro dela.
    pub registrada: bool,
    /// `false` = a copia vale, mas a lista de eliminacoes e o livro de incidentes nao foram com ela.
    pub com_listas: bool,
}

/// O resultado da conferencia de uma copia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Laudo {
    /// Tabelas.
    pub tabelas: usize,
    /// Linhas somadas.
    pub linhas: i64,
    /// A versao do banco.
    pub versao: i64,
}

/// Um backup na pasta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// O nome do arquivo.
    pub nome: String,
    /// Quando foi feito (do nome do arquivo).
    pub em: OffsetDateTime,
    /// Bytes.
    pub bytes: u64,
    /// O cofre esta ao lado.
    pub com_cofre: bool,
}

/// Quantos backups guardar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Politica {
    /// O mais novo de cada um dos ultimos N dias com backup.
    pub diarios: u32,
    /// O mais novo de cada uma das ultimas N semanas com backup.
    pub semanais: u32,
    /// O mais novo de cada um dos ultimos N meses com backup.
    pub mensais: u32,
}

impl Default for Politica {
    fn default() -> Self {
        Self {
            diarios: 7,
            semanais: 4,
            mensais: 12,
        }
    }
}

impl Politica {
    /// Confere a faixa: dias ate' 90, semanas ate' 52, meses ate' 120, e pelo menos um dos tres.
    pub fn conferir(&self) -> R<()> {
        let ok = self.diarios <= 90
            && self.semanais <= 52
            && self.mensais <= 120
            && self.diarios + self.semanais + self.mensais > 0;
        if ok {
            Ok(())
        } else {
            Err(ErroBackup::PoliticaInvalida)
        }
    }
}

// ------------------------------------------------------------------ nome do arquivo

/// O nome do arquivo de um backup feito em `em`: `gaiacrm360_AAAAMMDD-HHMMSSZ.db` (UTC: ordena como texto).
pub fn nome_do_arquivo(em: OffsetDateTime) -> String {
    let u = em.to_offset(UtcOffset::UTC);
    format!(
        "{PREFIXO}{:04}{:02}{:02}-{:02}{:02}{:02}Z{SUFIXO}",
        u.year(),
        u8::from(u.month()),
        u.day(),
        u.hour(),
        u.minute(),
        u.second()
    )
}

/// O momento do nome e o numero da copia no segundo; `None` = nao e' um backup do sistema. Sem sufixo = 1, `-N` = N
/// (o `reservar` numera em ordem de criacao, de 2 em diante). Numero que nao cabe em `u64` o `reservar` nunca faz:
/// nao e' backup do sistema (nao entra na lista nem na rotacao, e nao passa a frente dos verdadeiros).
fn momento_e_numero(nome: &str) -> Option<(OffsetDateTime, u64)> {
    let meio = nome.strip_prefix(PREFIXO)?.strip_suffix(SUFIXO)?;
    let (data, resto) = (meio.get(..16)?, meio.get(16..)?);
    let numero = if resto.is_empty() {
        1
    } else {
        let n = resto.strip_prefix('-')?;
        if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        n.parse::<u64>().ok()?
    };
    let b = data.as_bytes();
    if b.len() != 16 || b[8] != b'-' || b[15] != b'Z' {
        return None;
    }
    let num = |de: usize, ate: usize| data.get(de..ate)?.parse::<u32>().ok();
    let mes = time::Month::try_from(u8::try_from(num(4, 6)?).ok()?).ok()?;
    let dia = time::Date::from_calendar_date(
        i32::try_from(num(0, 4)?).ok()?,
        mes,
        u8::try_from(num(6, 8)?).ok()?,
    )
    .ok()?;
    let hora = time::Time::from_hms(
        u8::try_from(num(9, 11)?).ok()?,
        u8::try_from(num(11, 13)?).ok()?,
        u8::try_from(num(13, 15)?).ok()?,
    )
    .ok()?;
    Some((dia.with_time(hora).assume_utc(), numero))
}

fn com_sufixo(p: &Path, sufixo: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(sufixo);
    PathBuf::from(s)
}

/// O banco, o que o SQLite deixa ao lado dele e o cofre.
const PARTES: [&str; 5] = ["", "-wal", "-shm", "-journal", ".cofre"];

fn apagar_copia(arquivo: &Path) {
    for s in PARTES {
        let _ = std::fs::remove_file(com_sufixo(arquivo, s));
    }
}

/// Apaga a copia se ela nao chegar ao fim: erro no meio ou pedido largado.
struct PelaMetade<'a>(Option<&'a Path>);

impl Drop for PelaMetade<'_> {
    fn drop(&mut self) {
        if let Some(arquivo) = self.0 {
            apagar_copia(arquivo);
        }
    }
}

/// O conteudo do arquivo chega ao disco (e nao so' ao cache do sistema).
fn firmar(arquivo: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .open(arquivo)?
        .sync_all()
}

// ------------------------------------------------------------------ fazer e conferir

/// Reserva o nome da copia criando o arquivo vazio com `create_new`, que falha se outro processo ja' o criou: a
/// linha de comando e a rotina do servidor fazem backup do mesmo banco e, no mesmo segundo, escolhiam o mesmo nome
/// (os dois `VACUUM INTO` escreviam no mesmo arquivo, e o erro de um apagava a copia do outro). O `VACUUM INTO`
/// aceita arquivo existente e vazio: so' recusa tamanho > 0 (sqlcipher-src 4.21.0, `sqlcipher.c`, "output file
/// already exists"). Um `.cofre` solto com o nome tambem pula para o proximo.
fn reservar(pasta: &Path, agora: OffsetDateTime) -> R<(String, PathBuf)> {
    let base = nome_do_arquivo(agora);
    let mut nome = base.clone();
    let mut n = 2;
    loop {
        let destino = pasta.join(&nome);
        if !com_sufixo(&destino, ".cofre").exists() {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destino)
            {
                Ok(_) => return Ok((nome, destino)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        nome = format!("{}-{n}{SUFIXO}", base.trim_end_matches(SUFIXO));
        n += 1;
    }
}

/// Faz o backup do banco na pasta, confere, poe o cofre ao lado e anota na trilha. Devolve a copia; se a conferencia
/// falhar, a copia sai da pasta e o erro volta.
pub async fn fazer(banco: &Banco, pasta: &Path, agora: OffsetDateTime, autor: &Autor) -> R<Copia> {
    let (caminho, chave) = banco.arquivo().ok_or(ErroBackup::SemArquivo)?;
    std::fs::create_dir_all(pasta)?;
    let (nome, destino) = reservar(pasta, agora)?;
    // Daqui em diante o nome e' deste processo: se a copia falhar, apagar so' apaga o que ele mesmo reservou.
    let mut metade = PelaMetade(Some(&destino));
    let laudo = {
        let mut c = banco.pool().acquire().await.map_err(falha_da_copia)?;
        copiar_e_conferir(&mut c, caminho, chave, &destino).await?
    };
    metade.0 = None;
    let mut copia = Copia {
        nome,
        bytes: std::fs::metadata(&destino)?.len(),
        tabelas: laudo.tabelas,
        linhas: laudo.linhas,
        versao: laudo.versao,
        registrada: true,
        com_listas: levar_as_listas(caminho, chave, pasta),
    };
    // a copia ja' esta conferida: sem o registro na trilha ela continua valendo (e indo para o espelho)
    if let Err(e) = anotar_feito(banco, &copia, agora, autor).await {
        tracing::error!(causa = %e, arquivo = copia.nome, "backup feito sem registro na trilha");
        copia.registrada = false;
    }
    Ok(copia)
}

async fn anotar_feito(
    banco: &Banco,
    copia: &Copia,
    agora: OffsetDateTime,
    autor: &Autor,
) -> Resultado<()> {
    let mut c = banco.pool().acquire().await?;
    evento::registrar(
        &mut c,
        autor,
        &tempo::texto(agora),
        evento::Novo {
            tipo: tipo::FEITO,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: serde_json::json!({
                "arquivo": copia.nome,
                "bytes": copia.bytes,
                "tabelas": copia.tabelas,
                "linhas": copia.linhas,
            }),
        },
    )
    .await?;
    Ok(())
}

async fn copiar_e_conferir(
    c: &mut sqlx::SqliteConnection,
    caminho: &Path,
    chave: &Chave,
    destino: &Path,
) -> R<Laudo> {
    sqlx::query("VACUUM INTO ?")
        .bind(destino.to_string_lossy().to_string())
        .execute(c)
        .await
        .map_err(falha_da_copia)?;
    let cofre_do_banco = std::fs::read(cofre::caminho_do_cofre(caminho))?;
    let cofre_da_copia = cofre::caminho_do_cofre(destino);
    std::fs::write(&cofre_da_copia, &cofre_do_banco)?;
    if std::fs::read(&cofre_da_copia)? != cofre_do_banco {
        return Err(ErroBackup::Disco("o cofre copiado nao confere".into()));
    }
    conferir(destino, chave).await
}

/// Por que o SQLite nao fez a copia: disco cheio e banco danificado tem conserto diferente, e a tela diz qual.
fn falha_da_copia(e: sqlx::Error) -> ErroBackup {
    match crate::erro::codigo_do_sqlite(&e) {
        Some(11 | 26) => ErroBackup::Cofre(ErroCofre::Danificado(e.to_string())),
        Some(13) => ErroBackup::DiscoCheio,
        _ => ErroBackup::Invalido(e.to_string()),
    }
}

/// Confere uma copia: abre com a chave, so' leitura, e roda as conferencias do SQLite e do SQLCipher.
pub async fn conferir(arquivo: &Path, chave: &Chave) -> R<Laudo> {
    let invalido = |e: sqlx::Error| ErroBackup::Invalido(e.to_string());
    if cofre::esta_em_claro(arquivo)? {
        return Err(ErroBackup::Invalido("a copia esta em claro".into()));
    }
    let mut c = banco::com_chave(SqliteConnectOptions::new().filename(arquivo), chave)
        .read_only(true)
        .connect()
        .await
        .map_err(invalido)?;
    let r = laudo(&mut c).await;
    let _ = c.close().await;
    r
}

async fn laudo(c: &mut sqlx::SqliteConnection) -> R<Laudo> {
    let invalido = |e: sqlx::Error| ErroBackup::Invalido(e.to_string());
    let integridade: Vec<String> = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_all(&mut *c)
        .await
        .map_err(invalido)?;
    if integridade != ["ok"] {
        return Err(ErroBackup::Invalido(integridade.join("; ")));
    }
    let cifra: Vec<String> = sqlx::query_scalar("PRAGMA cipher_integrity_check")
        .fetch_all(&mut *c)
        .await
        .map_err(invalido)?;
    if !cifra.is_empty() {
        return Err(ErroBackup::Invalido(cifra.join("; ")));
    }
    let chaves = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(&mut *c)
        .await
        .map_err(invalido)?;
    if !chaves.is_empty() {
        return Err(ErroBackup::Invalido(format!(
            "{} referencia(s) quebrada(s)",
            chaves.len()
        )));
    }
    let contagem = banco::contagens(&mut *c)
        .await
        .map_err(|e| ErroBackup::Invalido(e.to_string()))?;
    if contagem.is_empty() {
        return Err(ErroBackup::Invalido("sem tabelas".into()));
    }
    let versao: Option<i64> =
        sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(&mut *c)
            .await
            .map_err(invalido)?;
    Ok(Laudo {
        tabelas: contagem.len(),
        linhas: contagem.iter().map(|(_, n)| n).sum(),
        versao: versao.ok_or_else(|| ErroBackup::Invalido("sem versao do banco".into()))?,
    })
}

// ------------------------------------------------------------------ pasta, rotacao e espelho

/// Os backups da pasta, do mais novo ao mais velho. Pasta que nao existe = lista vazia.
pub fn listar(pasta: &Path) -> R<Vec<Item>> {
    let entradas = match std::fs::read_dir(pasta) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut v = Vec::new();
    for e in entradas {
        let e = e?;
        let nome = e.file_name().to_string_lossy().to_string();
        let Some((em, numero)) = momento_e_numero(&nome) else {
            continue;
        };
        if !e.file_type()?.is_file() {
            continue;
        }
        let item = Item {
            bytes: e.metadata()?.len(),
            com_cofre: com_sufixo(&e.path(), ".cofre").exists(),
            nome,
            em,
        };
        v.push((numero, item));
    }
    // no mesmo segundo, o numero maior e' a copia mais nova (`-10` depois de `-2`, que a ordem de texto inverte)
    v.sort_by(|(na, a), (nb, b)| b.em.cmp(&a.em).then_with(|| nb.cmp(na)));
    Ok(v.into_iter().map(|(_, i)| i).collect())
}

/// Tudo o que saiu nas 24 horas antes do backup mais novo fica, alem da regra: o backup pedido a tarde nao apaga o
/// automatico da manha (o erro feito entre os dois ainda tem volta).
pub const RECENTES: time::Duration = time::Duration::hours(24);

/// Apaga os backups que a politica nao guarda (com o cofre de cada um) e devolve os nomes apagados. Ficam o mais
/// novo, todos os das 24 horas antes dele ([`RECENTES`]) e o mais novo de cada dia, semana e mes da regra, contados
/// no fuso da organizacao. A copia sem cofre nao abre sozinha: tem as vagas dela e nunca toma a de uma boa. A vazia (o
/// programa morreu no comeco da copia) sai passadas as 24 horas.
pub fn expurgar(pasta: &Path, politica: &Politica, fuso: UtcOffset) -> R<Vec<String>> {
    rodizio(pasta, listar(pasta)?, politica, fuso)
}

/// [`expurgar`] so' das copias deste banco: duas instalacoes podem dividir a pasta do espelho, e a conta de uma nao pode
/// apagar as copias da outra. A copia e' deste banco se a chave dele a abre; a vazia nao e' de ninguem.
async fn expurgar_as_minhas(banco: &Banco, pasta: &Path, politica: &Politica) -> R<Vec<String>> {
    let (_, chave) = banco.arquivo().ok_or(ErroBackup::SemArquivo)?;
    let mut minhas = Vec::new();
    for i in listar(pasta)? {
        if i.bytes == 0 || abre_com(&pasta.join(&i.nome), chave).await {
            minhas.push(i);
        }
    }
    rodizio(pasta, minhas, politica, banco.fuso())
}

/// A chave abre o arquivo? So' le a primeira pagina.
async fn abre_com(arquivo: &Path, chave: &Chave) -> bool {
    let o = banco::com_chave(SqliteConnectOptions::new().filename(arquivo), chave).read_only(true);
    let Ok(mut c) = o.connect().await else {
        return false;
    };
    let r = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM sqlite_master")
        .fetch_one(&mut c)
        .await;
    c.close().await.is_ok() && r.is_ok()
}

fn rodizio(pasta: &Path, itens: Vec<Item>, politica: &Politica, fuso: UtcOffset) -> R<Vec<String>> {
    let mut fica: HashSet<String> = HashSet::new();
    let referencia = itens
        .iter()
        .find(|i| i.com_cofre)
        .or(itens.first())
        .map(|i| i.em);
    if let Some(referencia) = referencia {
        for i in itens.iter().filter(|i| referencia - i.em < RECENTES) {
            fica.insert(i.nome.clone());
        }
    }
    let mut guardar = |limite: u32, chave: &dyn Fn(&OffsetDateTime) -> (i32, u32)| {
        for com_cofre in [true, false] {
            let mut vistos: HashSet<(i32, u32)> = HashSet::new();
            for i in itens
                .iter()
                .filter(|i| i.com_cofre == com_cofre && i.bytes > 0)
            {
                let k = chave(&i.em.to_offset(fuso));
                if vistos.contains(&k) {
                    continue;
                }
                if vistos.len() >= limite as usize {
                    break;
                }
                vistos.insert(k);
                fica.insert(i.nome.clone());
            }
        }
    };
    guardar(politica.diarios, &|d| (d.year(), u32::from(d.ordinal())));
    guardar(politica.semanais, &|d| {
        let (ano, semana, _) = d.to_iso_week_date();
        (ano, u32::from(semana))
    });
    guardar(politica.mensais, &|d| {
        (d.year(), u32::from(u8::from(d.month())))
    });
    let mut removidos = Vec::new();
    for i in itens.into_iter().filter(|i| !fica.contains(&i.nome)) {
        let arquivo = pasta.join(&i.nome);
        std::fs::remove_file(&arquivo)?;
        let _ = std::fs::remove_file(com_sufixo(&arquivo, ".cofre"));
        removidos.push(i.nome);
    }
    if let Some(em) = referencia {
        tirar_restos(pasta, em)?;
    }
    Ok(removidos)
}

/// O resto da copia para o espelho que parou no meio (`<backup>.tmp` e `<backup>.cofre.tmp`): o nome nao se repete, e
/// ninguem mais o usaria. O das ultimas 24 horas pode estar em uso.
fn tirar_restos(pasta: &Path, referencia: OffsetDateTime) -> R<()> {
    for e in std::fs::read_dir(pasta)? {
        let e = e?;
        let nome = e.file_name().to_string_lossy().to_string();
        let velho = nome
            .strip_suffix(".tmp")
            .map(|n| n.strip_suffix(".cofre").unwrap_or(n))
            .and_then(momento_e_numero)
            .is_some_and(|(em, _)| referencia - em >= RECENTES);
        if velho {
            std::fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

/// Os dois arquivos tem o mesmo conteudo (lidos aos pedacos: o banco pode ser maior que a memoria livre).
fn iguais(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::BufRead as _;
    let abrir =
        |p: &Path| std::fs::File::open(p).map(|f| std::io::BufReader::with_capacity(256 * 1024, f));
    let (mut a, mut b) = (abrir(a)?, abrir(b)?);
    loop {
        let (x, y) = (a.fill_buf()?, b.fill_buf()?);
        let n = x.len().min(y.len());
        if n == 0 {
            return Ok(x.len() == y.len());
        }
        if x[..n] != y[..n] {
            return Ok(false);
        }
        a.consume(n);
        b.consume(n);
    }
}

/// Os arquivos ao lado do banco que a restauracao soma aos dela: a lista de eliminacoes e o livro de incidentes.
const AO_LADO: [&str; 2] = [".supressao", ".incidentes"];

/// O nome, na pasta dos backups, do arquivo ao lado do banco desta chave: `gaiacrm360_<marca do banco>.supressao`.
fn nome_ao_lado(chave: &Chave, sufixo: &str) -> String {
    let marca = crate::titular::marca_do_banco(&banco::chave_da_lista(chave));
    format!("{PREFIXO}{marca}{sufixo}")
}

/// Leva para a pasta dos backups os arquivos ao lado do banco: restaurar em outro computador sem eles traria de volta quem
/// pediu a eliminacao. E' um de cada por banco, que so' cresce: as linhas que ja' estao la' ficam.
fn levar_ao_lado(banco: &Path, chave: &Chave, pasta: &Path) -> Resultado<()> {
    for sufixo in AO_LADO {
        somar_linhas(
            &com_sufixo(banco, sufixo),
            &pasta.join(nome_ao_lado(chave, sufixo)),
        )?;
    }
    Ok(())
}

/// [`levar_ao_lado`] para a copia que ja' vale sem elas: a falha vai para o registro e volta como `false`.
fn levar_as_listas(banco: &Path, chave: &Chave, pasta: &Path) -> bool {
    match levar_ao_lado(banco, chave, pasta) {
        Ok(()) => true,
        Err(e) => {
            tracing::error!(causa = %e, "backup: a lista de eliminacoes e o livro de incidentes nao foram");
            false
        }
    }
}

/// Traz da pasta do backup as linhas que faltam nos arquivos ao lado do banco. So' as deste banco: a pasta pode ser dividida.
fn trazer_ao_lado(backup: &Path, banco: &Path, chave: &Chave) -> Resultado<()> {
    let pasta = backup
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    for sufixo in AO_LADO {
        somar_linhas(
            &pasta.join(nome_ao_lado(chave, sufixo)),
            &com_sufixo(banco, sufixo),
        )?;
    }
    Ok(())
}

/// Acrescenta em `para` as linhas de `de` que ainda nao estao la'.
fn somar_linhas(de: &Path, para: &Path) -> Resultado<()> {
    const NOME: &str = "arquivo ao lado do banco";
    let mut ja: HashSet<String> = arquivo_ao_lado::linhas(para, NOME)?.into_iter().collect();
    let faltam: Vec<String> = arquivo_ao_lado::linhas(de, NOME)?
        .into_iter()
        .filter(|l| ja.insert(l.clone()))
        .collect();
    arquivo_ao_lado::acrescentar(para, NOME, &faltam)
}

/// Copia o backup e o cofre dele para outra pasta (outro disco, pasta de rede) e confere byte a byte. O cofre ganha o
/// nome final antes do banco: se a troca parar no meio, nao fica la' um banco que nao abre.
pub fn espelhar(copia: &Path, pasta: &Path) -> R<()> {
    std::fs::create_dir_all(pasta)?;
    let nome = copia
        .file_name()
        .ok_or_else(|| ErroBackup::Disco("backup sem nome".into()))?;
    let destino = pasta.join(nome);
    let pares = [
        (
            cofre::caminho_do_cofre(copia),
            cofre::caminho_do_cofre(&destino),
        ),
        (copia.to_path_buf(), destino),
    ];
    let tmp = |para: &Path| com_sufixo(para, ".tmp");
    let levar = || -> R<()> {
        for (de, para) in &pares {
            let t = tmp(para);
            std::fs::copy(de, &t)?;
            firmar(&t)?;
            if !iguais(&t, de)? {
                return Err(ErroBackup::Disco("a copia do espelho nao confere".into()));
            }
        }
        for (_, para) in &pares {
            std::fs::rename(tmp(para), para)?;
        }
        Ok(())
    };
    let r = levar();
    if r.is_err() {
        for (_, para) in &pares {
            let _ = std::fs::remove_file(tmp(para));
        }
    }
    r
}

// ------------------------------------------------------------------ regra de rotacao guardada

const CHAVE_POLITICA: &str = "backup.politica";

#[derive(serde::Serialize, serde::Deserialize)]
struct PoliticaGravada {
    diarios: u32,
    semanais: u32,
    mensais: u32,
}

impl PoliticaGravada {
    fn politica(&self) -> Politica {
        Politica {
            diarios: self.diarios,
            semanais: self.semanais,
            mensais: self.mensais,
        }
    }
}

/// A regra de rotacao em vigor (a padrao, se ninguem mudou). A gravada que nao se le, ou fora da faixa, e' erro
/// ([`configuracao::ILEGIVEL`]): a padrao no lugar dela apagaria o que a pessoa mandou guardar.
pub async fn politica(banco: &Banco) -> Resultado<Politica> {
    Ok(politica_com_rev(banco).await?.0)
}

/// A regra em vigor e a revisao dela (0 = ninguem mudou), que [`salvar_politica`] confere.
pub async fn politica_com_rev(banco: &Banco) -> Resultado<(Politica, i64)> {
    let mut c = banco.pool().acquire().await?;
    let (gravada, rev) =
        configuracao::ler_com_rev::<PoliticaGravada>(banco, &mut c, CHAVE_POLITICA).await?;
    let Some(g) = gravada else {
        return Ok((Politica::default(), rev));
    };
    let p = g.politica();
    p.conferir()
        .map_err(|_| configuracao::ilegivel(CHAVE_POLITICA, "fora da faixa"))?;
    Ok((p, rev))
}

/// Muda a regra de rotacao: confere a faixa, grava e anota na trilha, numa transacao. `rev` velha = outra pessoa mudou
/// no meio (conflito); a gravada que nao se le, ou fora da faixa, se troca com qualquer uma. Devolve a revisao nova.
pub async fn salvar_politica(
    banco: &Banco,
    p: &Politica,
    rev: i64,
    usuario_id: i64,
) -> Resultado<i64> {
    if p.conferir().is_err() {
        return Err(Erro::campo("politica", "backup.politica_invalida"));
    }
    let agora = tempo::agora_texto();
    let nova = PoliticaGravada {
        diarios: p.diarios,
        semanais: p.semanais,
        mensais: p.mensais,
    };
    let mut tx = banco.pool().begin_with("BEGIN IMMEDIATE").await?;
    configuracao::conferir_rev::<PoliticaGravada>(banco, &mut tx, CHAVE_POLITICA, rev, |g| {
        g.politica().conferir().is_ok()
    })
    .await?;
    let rev = configuracao::gravar(
        banco,
        &mut tx,
        CHAVE_POLITICA,
        &nova,
        &agora,
        Some(usuario_id),
    )
    .await?;
    evento::registrar(
        &mut tx,
        &Autor::usuario(usuario_id),
        &agora,
        evento::Novo {
            tipo: tipo::POLITICA,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: serde_json::json!({"diarios": p.diarios, "semanais": p.semanais, "mensais": p.mensais}),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(rev)
}

// ------------------------------------------------------------------ a rotina

/// Como foi a ultima rodada de backup (automatica ou pedida).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rodada {
    /// Quando.
    pub em: OffsetDateTime,
    /// A copia feita; `None` = o backup falhou.
    pub copia: Option<Copia>,
    /// Por que o backup falhou.
    pub erro: Option<Codigo>,
    /// O backup saiu, mas o espelho ou a rotacao falhou.
    pub aviso: Option<Codigo>,
    /// Backups apagados pela rotacao (na pasta e no espelho).
    pub removidos: usize,
}

/// Quanto a tela espera por uma pasta de backups. A de rede que nao responde prende quem le por um minuto ou mais.
const PRAZO_DA_PASTA: std::time::Duration = std::time::Duration::from_secs(3);

/// Quanto a primeira rodada, ao subir, tem para acabar antes de a falta dela virar aviso.
const PRIMEIRA_RODADA: std::time::Duration = std::time::Duration::from_secs(600);

/// [`listar`] fora do caminho dos pedidos. E' uma linha de execucao solta, e nao a fila de trabalhos do servidor: presa numa
/// pasta de rede, ela nao segura nem os outros pedidos nem o programa ao parar.
async fn listar_fora(pasta: &Path) -> R<Vec<Item>> {
    let (manda, recebe) = tokio::sync::oneshot::channel();
    let pasta = pasta.to_path_buf();
    std::thread::spawn(move || {
        // quem pediu pode ter desistido: a resposta cai no vazio
        drop(manda.send(listar(&pasta)));
    });
    recebe
        .await
        .map_err(|_| ErroBackup::Interno("a leitura da pasta parou".into()))?
}

/// Ha' na pasta um backup deste banco, com o cofre, a menos de `intervalo` de agora? A pasta que nao se le conta como sem.
async fn tem_recente(
    pasta: &Path,
    chave: &Chave,
    agora: OffsetDateTime,
    intervalo: time::Duration,
) -> bool {
    let Ok(itens) = listar_fora(pasta).await else {
        return false;
    };
    for i in itens {
        let recente = i.com_cofre && i.bytes > 0 && (agora - i.em).abs() < intervalo;
        if recente && abre_com(&pasta.join(&i.nome), chave).await {
            return true;
        }
    }
    false
}

/// A rotina de backup do servidor: a pasta, o espelho opcional e a ultima rodada. Uma rodada de cada vez.
#[derive(Debug)]
pub struct Agenda {
    pasta: PathBuf,
    espelho: Option<PathBuf>,
    ultima: std::sync::Mutex<Option<Rodada>>,
    correndo: std::sync::atomic::AtomicBool,
    nascida: std::time::Instant,
}

impl Agenda {
    /// A rotina com a pasta dos backups e, se houver, a pasta do espelho (outro disco).
    pub fn nova(pasta: PathBuf, espelho: Option<PathBuf>) -> Self {
        Self {
            pasta,
            espelho,
            ultima: std::sync::Mutex::new(None),
            correndo: std::sync::atomic::AtomicBool::new(false),
            nascida: std::time::Instant::now(),
        }
    }

    /// Tem espelho configurado.
    pub fn tem_espelho(&self) -> bool {
        self.espelho.is_some()
    }

    /// A ultima rodada desde que o servidor subiu.
    pub fn ultima(&self) -> Option<Rodada> {
        self.ultima
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Os backups da pasta.
    pub async fn listar(&self) -> R<Vec<Item>> {
        tokio::time::timeout(PRAZO_DA_PASTA, listar_fora(&self.pasta))
            .await
            .map_err(|_| ErroBackup::SemResposta)?
    }

    /// Nenhum backup deste banco a menos de `intervalo` de agora. Copia sem cofre nao abre e nao conta; a de data la' na
    /// frente (feita com o relogio do computador errado) tambem nao: contando, nenhum backup sairia ate' aquele dia.
    pub async fn vencida(
        &self,
        banco: &Banco,
        agora: OffsetDateTime,
        intervalo: time::Duration,
    ) -> bool {
        match banco.arquivo() {
            Some((_, chave)) => !tem_recente(&self.pasta, chave, agora, intervalo).await,
            None => true,
        }
    }

    /// O que esta' errado com os backups, para quem gere o sistema ver sem abrir a tela deles: os dois ultimos nao sairam, ou
    /// nao chegaram ao espelho. Olha os arquivos, e nao a ultima rodada: vale tambem logo ao abrir.
    pub async fn em_falta(
        &self,
        banco: &Banco,
        agora: OffsetDateTime,
        intervalo: time::Duration,
    ) -> Option<Codigo> {
        let (_, chave) = banco.arquivo()?;
        let na_pasta = async {
            // ao subir com o backup vencido, a primeira rodada esta' saindo
            let saindo = self.ultima().is_none()
                && self.nascida.elapsed() < PRIMEIRA_RODADA
                && self.vencida(banco, agora, intervalo).await;
            let em_dia = saindo || tem_recente(&self.pasta, chave, agora, intervalo * 2).await;
            (saindo, em_dia)
        };
        // um prazo para cada pasta: o aviso diz qual delas nao respondeu
        match tokio::time::timeout(PRAZO_DA_PASTA, na_pasta).await {
            Err(_) => return Some("backup.sem_resposta"),
            Ok((true, _)) => return None,
            Ok((_, false)) => return Some("backup.atrasado"),
            Ok((_, true)) => {}
        }
        let espelho = self.espelho.as_ref()?;
        let no_espelho = tem_recente(espelho, chave, agora, intervalo * 2);
        match tokio::time::timeout(PRAZO_DA_PASTA, no_espelho).await {
            Err(_) => Some("backup.espelho_sem_resposta"),
            Ok(chegou) => (!chegou).then_some("backup.espelho_atrasado"),
        }
    }

    /// Uma rodada: backup conferido, espelho e rotacao das duas pastas. A falha do espelho ou da rotacao nao desfaz
    /// o backup: vira aviso.
    pub async fn rodar(&self, banco: &Banco, agora: OffsetDateTime, autor: &Autor) -> R<Rodada> {
        self.registrar(agora, self.rodar_uma(banco, agora, autor))
            .await
    }

    /// Uma rodada por vez, com o resultado guardado para a tela, inclusive o do panico: sem isso a tela seguiria
    /// mostrando a ultima rodada boa.
    async fn registrar(
        &self,
        agora: OffsetDateTime,
        rodada: impl std::future::Future<Output = R<Rodada>>,
    ) -> R<Rodada> {
        use std::sync::atomic::Ordering;
        if self.correndo.swap(true, Ordering::AcqRel) {
            return Err(ErroBackup::EmAndamento);
        }
        // solta no fim, no erro, no panico e quando quem pediu larga a rodada no meio
        struct Solta<'a>(&'a std::sync::atomic::AtomicBool);
        impl Drop for Solta<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _solta = Solta(&self.correndo);
        let r = crate::panico::SemPanico::novo(rodada)
            .await
            .unwrap_or_else(|texto| Err(ErroBackup::Interno(texto)));
        let rodada = match &r {
            Ok(rodada) => rodada.clone(),
            Err(e) => Rodada {
                em: agora,
                copia: None,
                erro: Some(e.codigo()),
                aviso: None,
                removidos: 0,
            },
        };
        *self.ultima.lock().unwrap_or_else(|e| e.into_inner()) = Some(rodada);
        r
    }

    async fn rodar_uma(&self, banco: &Banco, agora: OffsetDateTime, autor: &Autor) -> R<Rodada> {
        let mut removidos = 0;
        let copia = match fazer(banco, &self.pasta, agora, autor).await {
            // o disco encheu: as copias que a regra ja' nao guarda saem, e tenta mais uma vez
            Err(ErroBackup::DiscoCheio) => {
                removidos += liberar(banco, &self.pasta).await?;
                fazer(banco, &self.pasta, agora, autor).await?
            }
            r => r?,
        };
        let mut aviso = None;
        let sem_registro = (!copia.registrada).then_some("backup.sem_registro");
        if !copia.com_listas {
            aviso = Some("backup.sem_ao_lado");
        }
        let mut pastas = vec![&self.pasta];
        if let Some(espelho) = &self.espelho {
            let feita = self.pasta.join(&copia.nome);
            let r = match espelhar(&feita, espelho) {
                Err(ErroBackup::DiscoCheio) => match liberar(banco, espelho).await {
                    Ok(n) => {
                        removidos += n;
                        espelhar(&feita, espelho)
                    }
                    Err(e) => Err(e),
                },
                r => r,
            };
            // as listas sao pequenas e servem as copias que ja' estao la': vao mesmo que a do banco nao caiba
            let foram = banco
                .arquivo()
                .is_some_and(|(arquivo, chave)| levar_as_listas(arquivo, chave, espelho));
            if !foram {
                aviso = Some("backup.sem_ao_lado");
            }
            match r {
                Ok(()) => pastas.push(espelho),
                // sem a copia nova, o espelho nao perde as antigas
                Err(e) => {
                    tracing::error!(causa = %e, "backup: a copia para o espelho falhou");
                    aviso = Some("backup.espelho_falhou");
                }
            }
        }
        match politica(banco).await {
            Ok(p) => {
                for pasta in pastas {
                    match expurgar_as_minhas(banco, pasta, &p).await {
                        Ok(r) => removidos += r.len(),
                        Err(e) => {
                            tracing::error!(causa = %e, "backup: a rotacao falhou");
                            aviso = aviso.or(Some("backup.rotacao_falhou"));
                        }
                    }
                }
            }
            // sem a regra nada se apaga
            Err(Erro::Conflito(configuracao::ILEGIVEL)) => {
                aviso = aviso.or(Some("backup.regra_ilegivel"));
            }
            Err(e) => {
                tracing::error!(causa = %e, "backup: a regra de rotacao nao saiu do banco");
                aviso = aviso.or(Some("backup.rotacao_falhou"));
            }
        }
        Ok(Rodada {
            em: agora,
            copia: Some(copia),
            erro: None,
            aviso: aviso.or(sem_registro),
            removidos,
        })
    }
}

/// Tira as copias que a regra ja' nao guarda, para caber a nova. Nada a tirar = o disco continua cheio.
async fn liberar(banco: &Banco, pasta: &Path) -> R<usize> {
    let p = politica(banco).await.map_err(|_| ErroBackup::DiscoCheio)?;
    match expurgar_as_minhas(banco, pasta, &p).await?.len() {
        0 => Err(ErroBackup::DiscoCheio),
        n => Ok(n),
    }
}

// ------------------------------------------------------------------ trava e restauracao

/// A trava do banco: o servidor a segura enquanto roda; a restauracao (e um segundo servidor no mesmo banco) e'
/// recusada enquanto ela existe. E' uma trava do sistema operacional sobre `<banco>.trava`: some sozinha se o
/// processo morrer.
#[derive(Debug)]
pub struct Trava {
    _arquivo: std::fs::File,
}

impl Trava {
    /// Toma a trava; `EmUso` se outro processo (ou outra trava deste) ja' a tem.
    pub fn tomar(banco: &Path) -> R<Self> {
        let f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(com_sufixo(banco, ".trava"))?;
        match f.try_lock() {
            Ok(()) => Ok(Self { _arquivo: f }),
            Err(std::fs::TryLockError::WouldBlock) => Err(ErroBackup::EmUso),
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
}

/// O que a restauracao fez.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restauracao {
    /// A pasta onde o banco de antes ficou guardado (com o cofre).
    pub guardado_em: PathBuf,
    /// A versao do banco restaurado (antes das migracoes que este programa aplica).
    pub versao: i64,
}

/// Restaura o banco a partir de um backup. O `segredo` e' o que abre o cofre DO BACKUP (o segredo de quando ele foi
/// feito). Recusa com o sistema no ar, sem cofre, com backup que nao passa na conferencia ou de versao mais nova, e
/// em nenhum desses casos toca no banco. Falha depois disso devolve o banco de antes ao lugar.
pub async fn restaurar(
    backup: &Path,
    banco: &Path,
    segredo: &Segredo,
    agora: OffsetDateTime,
) -> R<Restauracao> {
    // computador novo: a pasta do banco ainda nao existe
    if let Some(pasta) = banco.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(pasta)?;
    }
    let _trava = Trava::tomar(banco)?;
    if !cofre::caminho_do_cofre(backup).exists() {
        return Err(ErroBackup::SemCofre);
    }
    let chave = cofre::abrir(backup, segredo)?;
    let laudo = conferir(backup, &chave).await?;
    let programa = banco::versao_do_programa();
    if laudo.versao > programa {
        return Err(ErroBackup::VersaoMaisNova {
            backup: laudo.versao,
            programa,
        });
    }
    let pasta_do_banco = banco
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);

    let ao_lado = tamanhos_ao_lado(banco)?;

    // a copia nova vem primeiro, ao lado: se faltar disco, nada do que existe mudou. O resto de uma restauracao que
    // caiu no meio sai antes: um `-wal` velho seria aplicado na copia nova
    let novo = com_sufixo(banco, ".restaurando");
    apagar_copia(&novo);
    if let Err(e) = trazer(backup, &novo) {
        apagar_copia(&novo);
        return Err(e.into());
    }

    // guarda o de agora inteiro
    let carimbo = nome_do_arquivo(agora)
        .trim_start_matches(PREFIXO)
        .trim_end_matches(SUFIXO)
        .to_string();
    let mut guardado = pasta_do_banco.join(format!("{PREFIXO_GUARDADO}{carimbo}"));
    let mut n = 2;
    while guardado.exists() {
        guardado = pasta_do_banco.join(format!("{PREFIXO_GUARDADO}{carimbo}_{n}"));
        n += 1;
    }
    let movidos = match trocar(banco, &novo, &guardado) {
        Ok(m) => m,
        Err(e) => {
            apagar_copia(&novo);
            return Err(e);
        }
    };
    let abriu = match trazer_ao_lado(backup, banco, &chave) {
        Ok(()) => abrir_restaurado(backup, banco, &chave, &guardado, laudo.versao, agora).await,
        Err(e) => Err(ErroBackup::Disco(e.to_string())),
    };
    if let Err(e) = abriu {
        // o banco de antes ja' saiu inteiro: o que esta no lugar dele e' so' o restaurado
        apagar_copia(banco);
        let sobra = encolher(&ao_lado);
        let e = voltar(&movidos, &guardado, e);
        if sobra.is_empty() {
            return Err(e);
        }
        return Err(ErroBackup::Disco(format!(
            "{e}; tire do arquivo o que o backup acrescentou no fim (ou apague o que nao existia), antes de abrir o programa: {}",
            sobra.join("; ")
        )));
    }
    Ok(Restauracao {
        guardado_em: guardado,
        versao: laudo.versao,
    })
}

/// Os arquivos ao lado do banco que so' crescem (a lista de eliminacoes e o livro de incidentes) e o tamanho de cada
/// um; `None` = nao existe.
fn tamanhos_ao_lado(banco: &Path) -> std::io::Result<Vec<(PathBuf, Option<u64>)>> {
    [
        crate::titular::caminho_da_supressao(banco),
        crate::incidente::caminho_dos_incidentes(banco),
    ]
    .into_iter()
    .map(|p| match std::fs::metadata(&p) {
        Ok(m) => Ok((p, Some(m.len()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((p, None)),
        Err(e) => Err(e),
    })
    .collect()
}

/// Tira desses arquivos o que a abertura do banco restaurado acrescentou: no banco de antes, seria aplicado na abertura
/// seguinte. Devolve os que nao voltaram, com o tamanho que tinham.
fn encolher(ao_lado: &[(PathBuf, Option<u64>)]) -> Vec<String> {
    let mut sobra = Vec::new();
    for (p, antes) in ao_lado {
        let r = match antes {
            Some(n) => std::fs::OpenOptions::new()
                .write(true)
                .open(p)
                .and_then(|f| f.set_len(*n).and_then(|()| f.sync_all())),
            None => match std::fs::remove_file(p) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                outro => outro,
            },
        };
        if let Err(e) = r {
            tracing::error!(arquivo = ?p.file_name(), causa = %e, "restauracao desfeita: o arquivo ao lado nao voltou");
            let tinha = antes.map_or("nao existia".to_string(), |n| format!("tinha {n} bytes"));
            sobra.push(format!("{} ({tinha})", p.display()));
        }
    }
    sobra
}

/// Confere se o banco falta porque uma restauracao parou no meio da troca (a energia caiu): quem abre criaria um banco
/// vazio, e a equipe comecaria a digitar nele com os dados na pasta ao lado. O banco restaurado que entrou sem o cofre
/// dele tambem parou no meio.
pub fn conferir_no_lugar(banco: &Path) -> R<()> {
    let restaurando = com_sufixo(banco, ".restaurando");
    if banco.try_exists()? && !sem_conteudo(banco)? {
        let cofre_novo = cofre::caminho_do_cofre(&restaurando);
        if cofre_novo.try_exists()? && !cofre::caminho_do_cofre(banco).try_exists()? {
            return Err(ErroBackup::Interrompida(cofre_novo.display().to_string()));
        }
        return Ok(());
    }
    let pasta = banco
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let entradas = match std::fs::read_dir(pasta) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    for e in entradas {
        let e = e?;
        let nome = e.file_name().to_string_lossy().to_string();
        if nome.starts_with(PREFIXO_GUARDADO) || Some(&*e.file_name()) == restaurando.file_name() {
            return Err(ErroBackup::Interrompida(nome));
        }
    }
    if cofre::caminho_do_cofre(banco).try_exists()? {
        return Err(ErroBackup::BancoSumiu);
    }
    Ok(())
}

/// O banco tem zero byte e nada esperando no `-wal` (o banco novo, ate' o primeiro acerto do SQLite, mora la').
fn sem_conteudo(banco: &Path) -> std::io::Result<bool> {
    let bytes = |p: &Path| match std::fs::metadata(p) {
        Ok(m) => Ok(m.len()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    };
    Ok(bytes(banco)? == 0 && bytes(&com_sufixo(banco, "-wal"))? == 0)
}

/// O programa novo vai mudar o banco (ha' migracao por aplicar)? Guarda antes uma copia conferida na `pasta`, com o nome
/// de um backup comum: depois de atualizado, o programa anterior nao abre mais o banco. Banco novo ou em dia: nada a fazer.
/// Se a copia nao sai, quem chama nao abre o banco. Devolve o nome da copia.
pub async fn antes_de_atualizar(
    banco: &Path,
    chave: &Chave,
    pasta: &Path,
    agora: OffsetDateTime,
) -> R<Option<String>> {
    if !banco.try_exists()? || cofre::esta_em_claro(banco)? {
        return Ok(None);
    }
    let falhou = |e: &dyn std::fmt::Display| ErroBackup::AntesDeAtualizar(e.to_string());
    let mut c = banco::com_chave(SqliteConnectOptions::new().filename(banco), chave)
        .connect()
        .await
        .map_err(banco::chave_nao_abre)?;
    // sem saber a versao nao se abre: a abertura, um instante depois, poderia ler e migrar sem a copia
    let versao = banco::versao_aplicada(&mut c)
        .await
        .map_err(banco::falha_de_leitura)?;
    if versao.is_none_or(|v| v >= banco::versao_do_programa()) {
        c.close().await.map_err(banco::falha_de_leitura)?;
        return Ok(None);
    }
    std::fs::create_dir_all(pasta).map_err(|e| falhou(&e))?;
    let (nome, destino) = reservar(pasta, agora).map_err(|e| falhou(&e))?;
    let mut metade = PelaMetade(Some(&destino));
    let r = copiar_e_conferir(&mut c, banco, chave, &destino).await;
    let fechou = c.close().await;
    r.map_err(|e| falhou(&e))?;
    fechou.map_err(|e| falhou(&e))?;
    levar_ao_lado(banco, chave, pasta).map_err(|e| falhou(&e))?;
    metade.0 = None;
    Ok(Some(nome))
}

/// Copia o backup e o cofre dele para `novo`, ate' o disco.
fn trazer(backup: &Path, novo: &Path) -> std::io::Result<()> {
    for (de, para) in [
        (backup.to_path_buf(), novo.to_path_buf()),
        (
            cofre::caminho_do_cofre(backup),
            cofre::caminho_do_cofre(novo),
        ),
    ] {
        std::fs::copy(de, &para)?;
        firmar(&para)?;
    }
    Ok(())
}

/// Guarda o banco de agora na pasta `guardado` e poe o `novo` no lugar. Devolve o que saiu, `(origem, guardado)`; se
/// falhar, tudo o que saiu ja' voltou.
fn trocar(banco: &Path, novo: &Path, guardado: &Path) -> R<Vec<(PathBuf, PathBuf)>> {
    let nome = banco
        .file_name()
        .ok_or_else(|| ErroBackup::Disco("banco sem nome".into()))?;
    let mut sai = Vec::new();
    for sufixo in PARTES {
        let de = com_sufixo(banco, sufixo);
        // nao conseguir olhar nao e' "nao existe": o rename do novo passaria por cima
        if de.try_exists()? {
            let mut alvo = nome.to_owned();
            alvo.push(sufixo);
            sai.push((de, guardado.join(alvo)));
        }
    }
    std::fs::create_dir_all(guardado)?;
    let mut movidos = Vec::new();
    for (de, para) in sai {
        if let Err(e) = std::fs::rename(&de, &para) {
            return Err(voltar(&movidos, guardado, e.into()));
        }
        movidos.push((de, para));
    }
    for sufixo in ["", ".cofre"] {
        if let Err(e) = std::fs::rename(com_sufixo(novo, sufixo), com_sufixo(banco, sufixo)) {
            // o banco de antes ja' saiu inteiro: o que esta no lugar dele e' so' o novo
            apagar_copia(banco);
            return Err(voltar(&movidos, guardado, e.into()));
        }
    }
    Ok(movidos)
}

/// Desfaz a troca e devolve o erro que a causou; o que nao voltou e' dito, com a pasta onde ficou.
fn voltar(movidos: &[(PathBuf, PathBuf)], guardado: &Path, e: ErroBackup) -> ErroBackup {
    let presos = devolver(movidos);
    if presos.is_empty() {
        // so' sai se estiver vazia
        let _ = std::fs::remove_dir(guardado);
        return e;
    }
    ErroBackup::Disco(format!(
        "{e}; nao voltaram ao lugar {} arquivo(s), que ficaram em {}",
        presos.len(),
        guardado.display()
    ))
}

/// Abre o banco restaurado no lugar definitivo (aplica as migracoes que o backup nao tinha, e as eliminacoes e os
/// incidentes dos arquivos ao lado) e anota na trilha.
async fn abrir_restaurado(
    backup: &Path,
    banco: &Path,
    chave: &Chave,
    guardado: &Path,
    versao: i64,
    agora: OffsetDateTime,
) -> R<()> {
    let b = Banco::abrir_cifrado(banco, chave).await?;
    let r = anotar_restauracao(&b, backup, guardado, versao, agora).await;
    b.fechar().await;
    r
}

async fn anotar_restauracao(
    b: &Banco,
    backup: &Path,
    guardado: &Path,
    versao: i64,
    agora: OffsetDateTime,
) -> R<()> {
    let mut c = b
        .pool()
        .acquire()
        .await
        .map_err(|e| ErroBackup::Disco(e.to_string()))?;
    evento::registrar(
        &mut c,
        &Autor::sistema(),
        &tempo::texto(agora),
        evento::Novo {
            tipo: tipo::RESTAURADO,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: serde_json::json!({
                "arquivo": backup.file_name().map(|n| n.to_string_lossy().to_string()),
                "guardado": guardado.file_name().map(|n| n.to_string_lossy().to_string()),
                "versao": versao,
            }),
        },
    )
    .await
    .map_err(|e| ErroBackup::Disco(e.to_string()))?;
    Ok(())
}

/// Devolve cada arquivo guardado (`(origem, guardado)`) ao lugar de origem, do ultimo ao primeiro. Devolve os que
/// nao voltaram (o caminho onde ficaram).
fn devolver(movidos: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
    movidos
        .iter()
        .rev()
        .filter(|(origem, guardado)| std::fs::rename(guardado, origem).is_err())
        .map(|(_, guardado)| guardado.clone())
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;
    use time::macros::datetime;

    #[tokio::test]
    async fn o_panico_no_backup_aparece_como_a_ultima_rodada_e_solta_a_vez() {
        let agenda = super::Agenda::nova(std::path::PathBuf::from("nao-usada"), None);
        let agora = time::OffsetDateTime::UNIX_EPOCH;
        let r = agenda
            .registrar(agora, async { panic!("conta estourou") })
            .await;
        assert_eq!(r.unwrap_err().codigo(), "geral.interno");
        let ultima = agenda.ultima().unwrap();
        assert_eq!(ultima.erro, Some("geral.interno"));
        assert!(ultima.copia.is_none());
        // a vez foi solta: a proxima rodada nao responde "em andamento"
        let r = agenda
            .registrar(agora, async { Err(super::ErroBackup::SemArquivo) })
            .await;
        assert_eq!(r.unwrap_err().codigo(), "backup.sem_arquivo");
    }

    #[test]
    fn devolver_diz_o_que_nao_voltou() {
        let pasta = std::env::temp_dir().join(format!("crm360-devolver-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(pasta.join("guardado")).unwrap();
        let volta = (
            pasta.join("banco.db"),
            pasta.join("guardado").join("banco.db"),
        );
        std::fs::write(&volta.1, b"x").unwrap();
        // o guardado sumiu: este nao tem como voltar
        let sumiu = (
            pasta.join("banco.db-wal"),
            pasta.join("guardado").join("banco.db-wal"),
        );
        let presos = devolver(&[volta.clone(), sumiu.clone()]);
        assert_eq!(presos, [sumiu.1]);
        assert!(volta.0.exists() && !volta.1.exists());
        std::fs::remove_dir_all(&pasta).unwrap();
    }

    /// Qualquer um dos dois arquivos novos que nao entre: o banco de antes volta inteiro ao lugar.
    #[test]
    fn troca_que_falha_devolve_o_banco_de_antes() {
        for falta in ["", ".cofre"] {
            let pasta =
                std::env::temp_dir().join(format!("crm360-trocar-{}{falta}", std::process::id()));
            let _ = std::fs::remove_dir_all(&pasta);
            std::fs::create_dir_all(&pasta).unwrap();
            let (banco, novo) = (pasta.join("crm.db"), pasta.join("crm.db.restaurando"));
            for s in PARTES {
                std::fs::write(com_sufixo(&banco, s), format!("antes{s}")).unwrap();
            }
            for s in ["", ".cofre"].into_iter().filter(|s| *s != falta) {
                std::fs::write(com_sufixo(&novo, s), b"novo").unwrap();
            }
            let guardado = pasta.join("guardado");
            assert!(trocar(&banco, &novo, &guardado).is_err());
            for s in PARTES {
                let tem = std::fs::read_to_string(com_sufixo(&banco, s)).unwrap();
                assert_eq!(tem, format!("antes{s}"), "sem o novo `{falta}`");
            }
            assert!(!guardado.exists());
            std::fs::remove_dir_all(&pasta).unwrap();
        }
    }

    #[test]
    fn encolher_diz_o_que_nao_voltou() {
        let pasta = std::env::temp_dir().join(format!("crm360-encolher-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        let (cresceu, nasceu, preso) = (pasta.join("a"), pasta.join("b"), pasta.join("c"));
        // no lugar do terceiro ha uma pasta: nao se abre nem se apaga como arquivo
        std::fs::create_dir_all(&preso).unwrap();
        std::fs::write(&cresceu, b"antes e depois").unwrap();
        std::fs::write(&nasceu, b"depois").unwrap();
        let sobra = encolher(&[
            (cresceu.clone(), Some(5)),
            (nasceu.clone(), None),
            (preso.clone(), Some(3)),
            (preso, None),
        ]);
        assert_eq!(std::fs::read(&cresceu).unwrap(), b"antes");
        assert!(!nasceu.exists());
        assert_eq!(sobra.len(), 2);
        assert!(sobra[0].ends_with("c (tinha 3 bytes)"), "{sobra:?}");
        assert!(sobra[1].ends_with("c (nao existia)"), "{sobra:?}");
        std::fs::remove_dir_all(&pasta).unwrap();
    }

    #[test]
    fn iguais_compara_ate_o_fim() {
        let pasta = std::env::temp_dir().join(format!("crm360-iguais-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let (a, b) = (pasta.join("a"), pasta.join("b"));
        let mut v = vec![7u8; 600 * 1024];
        std::fs::write(&a, &v).unwrap();
        std::fs::write(&b, &v).unwrap();
        assert!(iguais(&a, &b).unwrap());
        std::fs::write(&b, &v[..v.len() - 1]).unwrap();
        assert!(!iguais(&a, &b).unwrap(), "mais curto");
        *v.last_mut().unwrap() = 8;
        std::fs::write(&b, &v).unwrap();
        assert!(!iguais(&a, &b).unwrap(), "ultimo byte");
        std::fs::remove_dir_all(&pasta).unwrap();
    }

    #[test]
    fn nome_ida_e_volta() {
        let em = datetime!(2026-11-27 15:04:05 UTC);
        let n = nome_do_arquivo(em);
        assert_eq!(n, "gaiacrm360_20261127-150405Z.db");
        assert_eq!(momento_e_numero(&n), Some((em, 1)));
        assert_eq!(
            momento_e_numero("gaiacrm360_20261127-150405Z-2.db"),
            Some((em, 2))
        );
        assert_eq!(
            momento_e_numero("gaiacrm360_20261127-150405Z-10.db"),
            Some((em, 10))
        );
        for ruim in [
            "gaiacrm360_20261127-150405Z-.db",
            "gaiacrm360_20261127-150405Z-999999999999999999999.db",
            "gaiacrm360_20261127-150405Zx.db",
            "gaiacrm360_20261327-150405Z.db",
            "gaiacrm360_lixo.db",
            "outro_20261127-150405Z.db",
            "gaiacrm360_20261127-150405Z.db.cofre",
        ] {
            assert_eq!(momento_e_numero(ruim), None, "{ruim}");
        }
    }
}
