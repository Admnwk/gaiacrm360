// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Banco cifrado e cofre da chave: o arquivo nunca fica legivel, a chave so' sai do cofre com o segredo (ou com a
//! frase de recuperacao) e nada disso aparece no registro.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crm360_core::banco::Banco;
use crm360_core::cofre::{self, Chave, ErroCofre, Segredo};

// ------------------------------------------------------------------ apoio

/// Pasta temporaria propria do teste, apagada no fim.
struct Pasta(PathBuf);

impl Pasta {
    fn nova(nome: &str) -> Self {
        let p = std::env::temp_dir().join(format!("crm360-cifra-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn arq(&self, nome: &str) -> PathBuf {
        self.0.join(nome)
    }
}

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn segredo(p: &Pasta, nome: &str) -> Segredo {
    Segredo::novo_em_arquivo(&p.arq(nome)).unwrap()
}

fn cabecalho(arquivo: &Path) -> Vec<u8> {
    let b = std::fs::read(arquivo).unwrap();
    b[..16.min(b.len())].to_vec()
}

const CLARO: &[u8; 16] = b"SQLite format 3\0";

async fn gravar_marca(b: &Banco, texto: &str) {
    sqlx::query("INSERT INTO evento (em, tipo, dados) VALUES ('2026-11-27T10:00:00Z', 'teste.marca', json_object('t', ?))")
        .bind(texto)
        .execute(b.pool())
        .await
        .unwrap();
}

async fn ler_marca(b: &Banco) -> String {
    sqlx::query_scalar("SELECT json_extract(dados, '$.t') FROM evento WHERE tipo = 'teste.marca'")
        .fetch_one(b.pool())
        .await
        .unwrap()
}

/// O registro inteiro do processo, em memoria: o teste do vazamento le daqui.
fn registro() -> Arc<Mutex<Vec<u8>>> {
    static R: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    R.get_or_init(|| {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let b = buf.clone();
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || Escritor(b.clone()))
            .try_init();
        buf
    })
    .clone()
}

struct Escritor(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Escritor {
    fn write(&mut self, d: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(d);
        Ok(d.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// ------------------------------------------------------------------ banco cifrado

#[tokio::test]
async fn o_banco_nasce_cifrado_e_reabre_com_a_mesma_chave() {
    let p = Pasta::nova("nasce");
    let db = p.arq("crm.db");
    let s = segredo(&p, "crm.segredo");
    let (chave, frase) = cofre::criar(&db, &s).unwrap();
    assert!(!frase.is_empty());
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    gravar_marca(&b, "Helena Prado 529.982.247-25").await;
    b.fechar().await;

    // o arquivo nao e' um SQLite legivel, nem traz o texto gravado
    assert_ne!(cabecalho(&db), CLARO);
    let bruto = std::fs::read(&db).unwrap();
    assert!(!bruto.windows(12).any(|w| w == b"Helena Prado"));
    assert!(!cofre::esta_em_claro(&db).unwrap());

    let chave2 = cofre::abrir(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave2).await.unwrap();
    assert_eq!(ler_marca(&b).await, "Helena Prado 529.982.247-25");
    b.fechar().await;
}

#[tokio::test]
async fn outra_chave_nao_abre_o_banco() {
    let p = Pasta::nova("outra");
    let db = p.arq("crm.db");
    let (chave, _) = cofre::criar(&db, &segredo(&p, "a.segredo")).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    b.fechar().await;
    let erro = Banco::abrir_cifrado(&db, &Chave::nova().unwrap())
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroCofre::ChaveNaoAbre), "{erro:?}");
}

#[tokio::test]
async fn banco_em_claro_nao_abre_como_cifrado_e_e_reconhecido() {
    let p = Pasta::nova("claro");
    let db = p.arq("claro.db");
    criar_banco_em_claro(&db).await;
    assert!(cofre::esta_em_claro(&db).unwrap());
    let erro = Banco::abrir_cifrado(&db, &Chave::nova().unwrap())
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroCofre::BancoEmClaro), "{erro:?}");
    // nada foi escrito por cima
    assert_eq!(cabecalho(&db), CLARO);
}

#[tokio::test]
async fn a_chave_nao_aparece_no_registro() {
    let reg = registro();
    let p = Pasta::nova("registro");
    let db = p.arq("crm.db");
    let (chave, _) = cofre::criar(&db, &segredo(&p, "s.segredo")).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    gravar_marca(&b, "x").await;
    b.fechar().await;
    tracing::info!("marca do teste de registro");
    let texto = String::from_utf8_lossy(&reg.lock().unwrap()).to_string();
    // o registro funciona, mas a chave nao chega nele
    assert!(
        texto.contains("marca do teste de registro"),
        "registro vazio"
    );
    assert!(
        !tem_hexadecimal_de_chave(&texto),
        "a chave vazou no registro: {texto}"
    );
    assert!(!texto.to_lowercase().contains("pragma key"));
    // nem o Debug da chave a mostra
    assert_eq!(format!("{chave:?}"), "Chave(..)");
}

/// 64 algarismos hexadecimais seguidos: o tamanho da chave (32 bytes). A chave nao sai do nucleo nem para o teste.
fn tem_hexadecimal_de_chave(texto: &str) -> bool {
    texto
        .split(|c: char| !c.is_ascii_hexdigit())
        .any(|p| p.len() >= 64)
}

#[test]
fn a_procura_da_chave_no_registro_acha_uma() {
    assert!(tem_hexadecimal_de_chave(&format!(
        "pragma x'{}'",
        "0aF9".repeat(16)
    )));
    assert!(!tem_hexadecimal_de_chave("id 0af9 marca"));
}

// ------------------------------------------------------------------ cofre

#[test]
fn segredo_errado_nao_abre_o_cofre() {
    let p = Pasta::nova("segredo-errado");
    let db = p.arq("crm.db");
    cofre::criar(&db, &segredo(&p, "certo.segredo")).unwrap();
    let erro = cofre::abrir(&db, &segredo(&p, "errado.segredo")).unwrap_err();
    assert!(matches!(erro, ErroCofre::SegredoInvalido), "{erro:?}");
}

#[test]
fn sem_cofre_e_com_banco_existente_nunca_nasce_chave_nova() {
    let p = Pasta::nova("sem-cofre");
    let db = p.arq("crm.db");
    std::fs::write(&db, b"qualquer coisa").unwrap();
    let s = segredo(&p, "s.segredo");
    let erro = cofre::abrir(&db, &s).unwrap_err();
    assert!(matches!(erro, ErroCofre::BancoSemCofre), "{erro:?}");
    let erro = cofre::criar(&db, &s).unwrap_err();
    assert!(matches!(erro, ErroCofre::BancoSemCofre), "{erro:?}");
    assert!(!cofre::caminho_do_cofre(&db).exists());
}

#[test]
fn sem_banco_e_sem_cofre_o_abrir_avisa_que_falta_criar() {
    let p = Pasta::nova("ausente");
    let erro = cofre::abrir(&p.arq("crm.db"), &segredo(&p, "s.segredo")).unwrap_err();
    assert!(matches!(erro, ErroCofre::Ausente), "{erro:?}");
}

#[test]
fn criar_de_novo_recusa_o_cofre_existente() {
    let p = Pasta::nova("de-novo");
    let db = p.arq("crm.db");
    let s = segredo(&p, "s.segredo");
    cofre::criar(&db, &s).unwrap();
    let antes = std::fs::read(cofre::caminho_do_cofre(&db)).unwrap();
    let erro = cofre::criar(&db, &s).unwrap_err();
    assert!(matches!(erro, ErroCofre::JaExiste), "{erro:?}");
    assert_eq!(std::fs::read(cofre::caminho_do_cofre(&db)).unwrap(), antes);
}

#[test]
fn cofre_estragado_e_reconhecido() {
    let p = Pasta::nova("estragado");
    let db = p.arq("crm.db");
    let s = segredo(&p, "s.segredo");
    cofre::criar(&db, &s).unwrap();
    std::fs::write(cofre::caminho_do_cofre(&db), b"{\"v\":1,").unwrap();
    let erro = cofre::abrir(&db, &s).unwrap_err();
    assert!(matches!(erro, ErroCofre::Corrompido), "{erro:?}");
}

#[test]
fn cofre_adulterado_nao_abre() {
    let p = Pasta::nova("adulterado");
    let db = p.arq("crm.db");
    let s = segredo(&p, "s.segredo");
    cofre::criar(&db, &s).unwrap();
    let c = cofre::caminho_do_cofre(&db);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&c).unwrap()).unwrap();
    // um caractere trocado na chave embrulhada: a etiqueta do AES-GCM nao confere
    let dek = v["principal"]["dek"].as_str().unwrap().to_string();
    let trocado = if dek.starts_with('A') { 'B' } else { 'A' };
    v["principal"]["dek"] = serde_json::Value::String(format!("{trocado}{}", &dek[1..]));
    std::fs::write(&c, serde_json::to_vec(&v).unwrap()).unwrap();
    let erro = cofre::abrir(&db, &s).unwrap_err();
    assert!(matches!(erro, ErroCofre::SegredoInvalido), "{erro:?}");
}

#[test]
fn segredo_curto_e_recusado() {
    let p = Pasta::nova("curto");
    let arq = p.arq("curto.segredo");
    std::fs::write(&arq, "abc123\n").unwrap();
    let erro = Segredo::de_arquivo(&arq).unwrap_err();
    assert!(matches!(erro, ErroCofre::SegredoFraco), "{erro:?}");
    let erro = Segredo::de_arquivo(&p.arq("nao-existe.segredo")).unwrap_err();
    assert!(matches!(erro, ErroCofre::SemSegredo(_)), "{erro:?}");
}

#[test]
fn segredo_novo_nao_sobrescreve_arquivo_existente() {
    let p = Pasta::nova("sobrescreve");
    let arq = p.arq("s.segredo");
    std::fs::write(&arq, "conteudo de quem ja tinha").unwrap();
    let erro = Segredo::novo_em_arquivo(&arq).unwrap_err();
    assert!(matches!(erro, ErroCofre::JaExiste), "{erro:?}");
    assert_eq!(
        std::fs::read_to_string(&arq).unwrap(),
        "conteudo de quem ja tinha"
    );
}

#[test]
fn segredo_lido_do_arquivo_ignora_a_quebra_de_linha() {
    let p = Pasta::nova("quebra");
    let db = p.arq("crm.db");
    let arq = p.arq("s.segredo");
    let s = Segredo::novo_em_arquivo(&arq).unwrap();
    cofre::criar(&db, &s).unwrap();
    // o editor de texto do Windows deixa CRLF no fim
    let mut conteudo = std::fs::read_to_string(&arq).unwrap().trim().to_string();
    conteudo.push_str("\r\n");
    std::fs::write(&arq, conteudo).unwrap();
    assert!(cofre::abrir(&db, &Segredo::de_arquivo(&arq).unwrap()).is_ok());
}

#[tokio::test]
async fn trocar_o_segredo_mantem_a_chave_e_aposenta_o_antigo() {
    let p = Pasta::nova("trocar");
    let db = p.arq("crm.db");
    let antigo = segredo(&p, "antigo.segredo");
    let (chave, frase) = cofre::criar(&db, &antigo).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    gravar_marca(&b, "antes da troca").await;
    b.fechar().await;

    let novo = segredo(&p, "novo.segredo");
    cofre::trocar_segredo(&db, &antigo, &novo).unwrap();
    assert!(matches!(
        cofre::abrir(&db, &antigo),
        Err(ErroCofre::SegredoInvalido)
    ));
    let chave2 = cofre::abrir(&db, &novo).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave2).await.unwrap();
    assert_eq!(ler_marca(&b).await, "antes da troca");
    b.fechar().await;
    // a frase continua valendo
    cofre::recuperar(&db, &frase, &segredo(&p, "terceiro.segredo")).unwrap();
}

#[test]
fn trocar_com_o_segredo_errado_nao_mexe_no_cofre() {
    let p = Pasta::nova("trocar-errado");
    let db = p.arq("crm.db");
    let s = segredo(&p, "s.segredo");
    cofre::criar(&db, &s).unwrap();
    let antes = std::fs::read(cofre::caminho_do_cofre(&db)).unwrap();
    let erro = cofre::trocar_segredo(&db, &segredo(&p, "x.segredo"), &segredo(&p, "y.segredo"))
        .unwrap_err();
    assert!(matches!(erro, ErroCofre::SegredoInvalido), "{erro:?}");
    assert_eq!(std::fs::read(cofre::caminho_do_cofre(&db)).unwrap(), antes);
}

// ------------------------------------------------------------------ frase de recuperacao

#[test]
fn a_frase_tem_8_grupos_de_6_sem_letra_que_confunde() {
    let p = Pasta::nova("frase");
    let (_, frase) = cofre::criar(&p.arq("crm.db"), &segredo(&p, "s.segredo")).unwrap();
    let grupos: Vec<&str> = frase.split('-').collect();
    assert_eq!(grupos.len(), 8, "{frase}");
    for g in grupos {
        assert_eq!(g.len(), 6, "{frase}");
        assert!(
            g.chars()
                .all(|c| "23456789ABCDEFGHJKMNPQRSTUVWXYZ".contains(c)),
            "{frase}"
        );
    }
}

#[tokio::test]
async fn a_frase_abre_com_segredo_novo_e_o_antigo_deixa_de_valer() {
    let p = Pasta::nova("recuperar");
    let db = p.arq("crm.db");
    let perdido = segredo(&p, "perdido.segredo");
    let (chave, frase) = cofre::criar(&db, &perdido).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    gravar_marca(&b, "dado de antes").await;
    b.fechar().await;

    let novo = segredo(&p, "novo.segredo");
    // digitada em minusculas, com espacos no lugar dos tracos
    let digitada = frase.to_lowercase().replace('-', " ");
    cofre::recuperar(&db, &format!("  {digitada} "), &novo).unwrap();
    assert!(matches!(
        cofre::abrir(&db, &perdido),
        Err(ErroCofre::SegredoInvalido)
    ));
    let b = Banco::abrir_cifrado(&db, &cofre::abrir(&db, &novo).unwrap())
        .await
        .unwrap();
    assert_eq!(ler_marca(&b).await, "dado de antes");
    b.fechar().await;
    // a mesma frase continua valendo para a proxima perda
    cofre::recuperar(&db, &frase, &segredo(&p, "outro.segredo")).unwrap();
}

#[test]
fn frase_errada_nao_mexe_no_cofre() {
    let p = Pasta::nova("frase-errada");
    let db = p.arq("crm.db");
    let s = segredo(&p, "s.segredo");
    let (_, frase) = cofre::criar(&db, &s).unwrap();
    let antes = std::fs::read(cofre::caminho_do_cofre(&db)).unwrap();
    // um simbolo trocado
    let mut errada: Vec<char> = frase.chars().collect();
    errada[0] = if errada[0] == '2' { '3' } else { '2' };
    let errada: String = errada.into_iter().collect();
    for f in [errada.as_str(), "", "ABC"] {
        let erro =
            cofre::recuperar(&db, f, &segredo(&p, &format!("n{}.segredo", f.len()))).unwrap_err();
        assert!(matches!(erro, ErroCofre::FraseInvalida), "{f}: {erro:?}");
    }
    assert_eq!(std::fs::read(cofre::caminho_do_cofre(&db)).unwrap(), antes);
    assert!(cofre::abrir(&db, &s).is_ok());
}

#[test]
fn frase_nova_aposenta_a_anterior() {
    let p = Pasta::nova("frase-nova");
    let db = p.arq("crm.db");
    let s = segredo(&p, "s.segredo");
    let (_, velha) = cofre::criar(&db, &s).unwrap();
    let nova = cofre::nova_frase(&db, &s).unwrap();
    assert_ne!(velha, nova);
    assert!(matches!(
        cofre::recuperar(&db, &velha, &segredo(&p, "a.segredo")),
        Err(ErroCofre::FraseInvalida)
    ));
    cofre::recuperar(&db, &nova, &segredo(&p, "b.segredo")).unwrap();
}

#[test]
fn frase_nova_pede_o_segredo_certo() {
    let p = Pasta::nova("frase-segredo");
    let db = p.arq("crm.db");
    cofre::criar(&db, &segredo(&p, "s.segredo")).unwrap();
    let erro = cofre::nova_frase(&db, &segredo(&p, "x.segredo")).unwrap_err();
    assert!(matches!(erro, ErroCofre::SegredoInvalido), "{erro:?}");
}

// ------------------------------------------------------------------ banco em claro -> cifrado

async fn criar_banco_em_claro(db: &Path) {
    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::ConnectOptions as _;
    let mut c = SqliteConnectOptions::new()
        .filename(db)
        .create_if_missing(true)
        .connect()
        .await
        .unwrap();
    sqlx::query("CREATE TABLE t (id INTEGER PRIMARY KEY, nome TEXT); INSERT INTO t (nome) VALUES ('Ana'), ('Bia'), ('Caio'); CREATE TABLE u (k TEXT PRIMARY KEY) WITHOUT ROWID; INSERT INTO u VALUES ('x');")
        .execute(&mut c)
        .await
        .unwrap();
    use sqlx::Connection as _;
    c.close().await.unwrap();
}

#[tokio::test]
async fn copia_cifrada_de_banco_em_claro_confere_as_contagens_e_nao_toca_a_origem() {
    let p = Pasta::nova("cifrar");
    let origem = p.arq("antigo.db");
    criar_banco_em_claro(&origem).await;
    let bytes_antes = std::fs::read(&origem).unwrap();

    let destino = p.arq("novo.db");
    let (chave, _) = cofre::criar(&destino, &segredo(&p, "s.segredo")).unwrap();
    let contagem = Banco::cifrar_copia(&origem, &destino, &chave)
        .await
        .unwrap();
    assert_eq!(contagem, vec![("t".to_string(), 3), ("u".to_string(), 1)]);

    assert_eq!(
        std::fs::read(&origem).unwrap(),
        bytes_antes,
        "a origem mudou"
    );
    assert!(!cofre::esta_em_claro(&destino).unwrap());
    let b = Banco::abrir_cifrado(&destino, &chave).await.unwrap();
    let nomes: Vec<String> = sqlx::query_scalar("SELECT nome FROM t ORDER BY id")
        .fetch_all(b.pool())
        .await
        .unwrap();
    assert_eq!(nomes, ["Ana", "Bia", "Caio"]);
    b.fechar().await;
}

#[tokio::test]
async fn copia_cifrada_recusa_destino_existente_e_origem_cifrada() {
    let p = Pasta::nova("cifrar-recusa");
    let origem = p.arq("antigo.db");
    criar_banco_em_claro(&origem).await;
    let destino = p.arq("novo.db");
    let chave = Chave::nova().unwrap();
    std::fs::write(&destino, b"ja tem coisa").unwrap();
    let erro = Banco::cifrar_copia(&origem, &destino, &chave)
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroCofre::DestinoExiste), "{erro:?}");
    assert_eq!(std::fs::read(&destino).unwrap(), b"ja tem coisa");

    // origem que ja e' cifrada nao e' "em claro"
    let cifrado = p.arq("cifrado.db");
    let (c2, _) = cofre::criar(&cifrado, &segredo(&p, "c.segredo")).unwrap();
    let b = Banco::abrir_cifrado(&cifrado, &c2).await.unwrap();
    b.fechar().await;
    let erro = Banco::cifrar_copia(&cifrado, &p.arq("outro.db"), &chave)
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroCofre::OrigemNaoEmClaro), "{erro:?}");
    assert!(!p.arq("outro.db").exists());
}

#[test]
fn o_cofre_e_gravado_sem_deixar_arquivo_temporario() {
    let p = Pasta::nova("temporario");
    let db = p.arq("crm.db");
    let s = segredo(&p, "s.segredo");
    cofre::criar(&db, &s).unwrap();
    cofre::nova_frase(&db, &s).unwrap();
    let nomes: Vec<String> = std::fs::read_dir(&p.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert!(nomes.iter().all(|n| !n.ends_with(".tmp")), "{nomes:?}");
}

/// Trocar o segredo e gerar frase nova ao mesmo tempo (duas janelas da linha de comando): as duas mudancas ficam.
#[test]
fn trocar_o_segredo_e_a_frase_ao_mesmo_tempo_guarda_os_dois() {
    let p = Pasta::nova("ao-mesmo-tempo");
    let db = p.arq("crm.db");
    let atual = segredo(&p, "atual");
    let (chave, _) = cofre::criar(&db, &atual).unwrap();
    let novo = segredo(&p, "novo");
    let frase = std::thread::scope(|e| {
        let troca = e.spawn(|| cofre::trocar_segredo(&db, &atual, &novo));
        let frase = e.spawn(|| cofre::nova_frase(&db, &atual));
        troca.join().unwrap().unwrap();
        frase.join().unwrap()
    });
    // quem chegou depois da troca ja' nao abre com o segredo antigo: ai' a frase nao muda e o erro diz
    cofre::abrir(&db, &novo).expect("a troca do segredo se perdeu");
    match frase {
        Ok(f) => {
            let outro = segredo(&p, "outro");
            cofre::recuperar(&db, &f, &outro).expect("a frase nova se perdeu");
            cofre::abrir(&db, &outro).unwrap();
        }
        Err(e) => assert!(matches!(e, ErroCofre::SegredoInvalido), "{e:?}"),
    }
    drop(chave);
}

/// Dois `criar` ao mesmo tempo no mesmo banco: um cria, o outro e' recusado, e a chave devolvida e' a do cofre.
#[test]
fn criar_ao_mesmo_tempo_deixa_um_cofre_so() {
    let p = Pasta::nova("criar-dois");
    let db = p.arq("crm.db");
    let s = segredo(&p, "s");
    let r: Vec<_> = std::thread::scope(|e| {
        let v: Vec<_> = (0..2).map(|_| e.spawn(|| cofre::criar(&db, &s))).collect();
        v.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let feitos: Vec<_> = r.iter().filter_map(|x| x.as_ref().ok()).collect();
    assert_eq!(feitos.len(), 1);
    assert!(r.iter().any(|x| matches!(x, Err(ErroCofre::JaExiste))));
}
