// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Backup e restauracao: a copia sai cifrada, conferida e com o cofre junto; a rotacao guarda o mais novo de cada
//! dia, semana e mes; a restauracao confere tudo antes de trocar e guarda o banco de antes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crm360_core::backup::{self, ErroBackup, Politica, Trava};
use crm360_core::banco::Banco;
use crm360_core::cofre::{self, ErroCofre, Segredo};
use crm360_core::evento::Autor;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};

// ------------------------------------------------------------------ apoio

struct Pasta(PathBuf);

impl Pasta {
    fn nova(nome: &str) -> Self {
        let p = std::env::temp_dir().join(format!("crm360-backup-{nome}-{}", std::process::id()));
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

const CLARO: &[u8; 16] = b"SQLite format 3\0";
const AGORA: OffsetDateTime = datetime!(2026-11-27 15:00:00 UTC);

/// Abrir o banco preenche o titulo de busca que falta (o banco que veio de uma versao sem a coluna).
#[tokio::test]
async fn abrir_preenche_o_titulo_de_busca_que_falta() {
    use crm360_tipos::negocio::NovoNegocio;
    use crm360_tipos::pessoa::PessoaEntrada;
    let p = Pasta::nova("titulo-busca");
    let (b, db, s) = banco_novo(&p).await;
    let eu = Autor::sistema();
    let pessoa = crm360_core::pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            nome: "Ana".into(),
            ..Default::default()
        },
        &eu,
    )
    .await
    .unwrap()
    .id;
    let n = NovoNegocio {
        pessoa_id: pessoa,
        titulo: "Implantação".into(),
        ..Default::default()
    };
    crm360_core::negocio::criar(&b, &n, &eu).await.unwrap();
    sqlx::query("UPDATE negocio SET titulo_busca = NULL")
        .execute(b.pool())
        .await
        .unwrap();
    b.fechar().await;
    let chave = cofre::abrir(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let t: Option<String> = sqlx::query_scalar("SELECT titulo_busca FROM negocio")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(t.as_deref(), Some("implantacao"));
    b.fechar().await;
}

/// Banco cifrado novo, com o segredo ao lado.
async fn banco_novo(p: &Pasta) -> (Banco, PathBuf, Segredo) {
    let db = p.arq("dados").join("crm.db");
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    let s = Segredo::novo_em_arquivo(&p.arq("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    (b, db, s)
}

async fn marcar(b: &Banco, texto: &str) {
    sqlx::query("INSERT INTO evento (em, tipo, dados) VALUES ('2026-11-27T10:00:00Z', 'teste.marca', json_object('t', ?))")
        .bind(texto)
        .execute(b.pool())
        .await
        .unwrap();
}

async fn marcas(b: &Banco) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT json_extract(dados, '$.t') FROM evento WHERE tipo = 'teste.marca' ORDER BY id",
    )
    .fetch_all(b.pool())
    .await
    .unwrap()
}

fn nomes(pasta: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(pasta)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    v.sort();
    v
}

// ------------------------------------------------------------------ fazer

#[tokio::test]
async fn o_backup_sai_cifrado_conferido_e_com_o_cofre() {
    let p = Pasta::nova("fazer");
    let (b, db, s) = banco_novo(&p).await;
    marcar(&b, "Helena Prado").await;
    let pasta = p.arq("backup");
    let c = backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(c.nome, "gaiacrm360_20261127-150000Z.db");
    assert!(c.tabelas > 10, "{c:?}");
    assert!(c.linhas > 0 && c.bytes > 0 && c.versao > 0, "{c:?}");
    let arquivo = pasta.join(&c.nome);
    let bruto = std::fs::read(&arquivo).unwrap();
    assert_ne!(&bruto[..16], CLARO, "o backup saiu em claro");
    assert!(!bruto.windows(12).any(|w| w == b"Helena Prado"));
    // o cofre vai junto e e' o mesmo
    assert_eq!(
        std::fs::read(cofre::caminho_do_cofre(&arquivo)).unwrap(),
        std::fs::read(cofre::caminho_do_cofre(&db)).unwrap()
    );
    b.fechar().await;
    // a copia abre sozinha, com o cofre dela e o mesmo segredo
    let chave = cofre::abrir(&arquivo, &s).unwrap();
    let laudo = backup::conferir(&arquivo, &chave).await.unwrap();
    assert_eq!(laudo.tabelas, c.tabelas);
    assert_eq!(laudo.linhas, c.linhas);
}

#[tokio::test]
async fn o_backup_le_o_que_foi_gravado_ate_o_momento() {
    let p = Pasta::nova("momento");
    let (b, _db, s) = banco_novo(&p).await;
    marcar(&b, "antes").await;
    let pasta = p.arq("backup");
    let c = backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    marcar(&b, "depois").await;
    b.fechar().await;
    let copia = pasta.join(&c.nome);
    let chave = cofre::abrir(&copia, &s).unwrap();
    let r = Banco::abrir_cifrado(&copia, &chave).await.unwrap();
    assert_eq!(marcas(&r).await, ["antes"]);
    r.fechar().await;
}

#[tokio::test]
async fn dois_backups_no_mesmo_segundo_nao_se_sobrescrevem() {
    let p = Pasta::nova("segundo");
    let (b, _db, _s) = banco_novo(&p).await;
    let pasta = p.arq("backup");
    let a = backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    let c = backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    assert_ne!(a.nome, c.nome);
    assert!(pasta.join(&a.nome).exists() && pasta.join(&c.nome).exists());
    b.fechar().await;
}

/// Dois processos no mesmo banco (a linha de comando e a rotina do servidor: cada um com o seu pool) fazendo backup
/// no mesmo segundo: os dois saem inteiros, com nomes diferentes. Antes, os dois escolhiam o mesmo nome livre, o
/// segundo `VACUUM INTO` falhava e o tratamento do erro apagava a copia e o cofre do primeiro.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dois_processos_no_mesmo_segundo_guardam_os_dois_backups() {
    let p = Pasta::nova("dois-processos");
    let (servidor, db, s) = banco_novo(&p).await;
    marcar(&servidor, "x").await;
    let chave = cofre::abrir(&db, &s).unwrap();
    let console = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let pasta = p.arq("backup");
    let eu = Autor::sistema();
    let mut nomes = HashSet::new();
    for rodada in 0..8 {
        let agora = AGORA + Duration::seconds(rodada);
        let (a, c) = tokio::join!(
            backup::fazer(&servidor, &pasta, agora, &eu),
            backup::fazer(&console, &pasta, agora, &eu),
        );
        let (a, c) = (a.unwrap(), c.unwrap());
        assert_ne!(a.nome, c.nome, "rodada {rodada}");
        nomes.insert(a.nome);
        nomes.insert(c.nome);
    }
    assert_eq!(nomes.len(), 16);
    for nome in &nomes {
        let copia = pasta.join(nome);
        assert!(cofre::caminho_do_cofre(&copia).exists(), "{nome} sem cofre");
        backup::conferir(&copia, &chave).await.unwrap();
    }
    console.fechar().await;
    servidor.fechar().await;
}

#[tokio::test]
async fn banco_em_memoria_nao_tem_backup() {
    let b = Banco::em_memoria().await.unwrap();
    let p = Pasta::nova("memoria");
    let erro = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroBackup::SemArquivo), "{erro:?}");
}

#[tokio::test]
async fn copia_estragada_nao_passa_na_conferencia() {
    let p = Pasta::nova("estragada");
    let (b, _db, s) = banco_novo(&p).await;
    marcar(&b, "x").await;
    let pasta = p.arq("backup");
    let c = backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    let arquivo = pasta.join(&c.nome);
    // um byte trocado no meio do arquivo: o HMAC da pagina do SQLCipher nao confere
    let mut bruto = std::fs::read(&arquivo).unwrap();
    let meio = bruto.len() / 2;
    bruto[meio] ^= 0xff;
    std::fs::write(&arquivo, bruto).unwrap();
    let chave = cofre::abrir(&arquivo, &s).unwrap();
    let erro = backup::conferir(&arquivo, &chave).await.unwrap_err();
    assert!(matches!(erro, ErroBackup::Invalido(_)), "{erro:?}");
}

// ------------------------------------------------------------------ listar e rotacao

fn criar_falso(pasta: &Path, em: OffsetDateTime) -> String {
    let nome = backup::nome_do_arquivo(em);
    std::fs::write(pasta.join(&nome), b"x").unwrap();
    std::fs::write(pasta.join(format!("{nome}.cofre")), b"{}").unwrap();
    nome
}

#[test]
fn lista_so_os_backups_do_sistema_do_mais_novo_ao_mais_velho() {
    let p = Pasta::nova("lista");
    let a = criar_falso(&p.0, AGORA - Duration::days(2));
    let b = criar_falso(&p.0, AGORA);
    std::fs::write(p.arq("outra-coisa.db"), b"x").unwrap();
    std::fs::write(p.arq("gaiacrm360_lixo.db"), b"x").unwrap();
    let l = backup::listar(&p.0).unwrap();
    assert_eq!(
        l.iter().map(|i| i.nome.as_str()).collect::<Vec<_>>(),
        [b.as_str(), a.as_str()]
    );
    assert!(l.iter().all(|i| i.com_cofre));
    // pasta que ainda nao existe = lista vazia
    assert!(backup::listar(&p.arq("nao-existe")).unwrap().is_empty());
}

/// Copias do mesmo segundo levam `-2`, `-3`, ... `-10` no nome: a de N maior e' a mais nova. Na ordem de texto `-10`
/// vem antes de `-2` e o nome sem sufixo antes dos dois, o que punha a mais velha do segundo no topo.
fn criar_falso_n(pasta: &Path, em: OffsetDateTime, n: u32) -> String {
    let base = backup::nome_do_arquivo(em);
    let nome = format!("{}-{n}.db", base.trim_end_matches(".db"));
    std::fs::write(pasta.join(&nome), b"x").unwrap();
    std::fs::write(pasta.join(format!("{nome}.cofre")), b"{}").unwrap();
    nome
}

#[test]
fn no_mesmo_segundo_a_copia_de_numero_maior_e_a_mais_nova() {
    let p = Pasta::nova("mesmo-segundo");
    let base = criar_falso(&p.0, AGORA);
    let dois = criar_falso_n(&p.0, AGORA, 2);
    let dez = criar_falso_n(&p.0, AGORA, 10);
    let l = backup::listar(&p.0).unwrap();
    assert_eq!(
        l.iter().map(|i| i.nome.as_str()).collect::<Vec<_>>(),
        [dez.as_str(), dois.as_str(), base.as_str()]
    );
}

#[test]
fn rotacao_guarda_a_copia_mais_nova_do_mesmo_segundo() {
    let p = Pasta::nova("mesmo-segundo-rotacao");
    let antes = AGORA - Duration::days(3);
    let base = criar_falso(&p.0, antes);
    let dois = criar_falso_n(&p.0, antes, 2);
    let dez = criar_falso_n(&p.0, antes, 10);
    let hoje = criar_falso(&p.0, AGORA);
    let politica = Politica {
        diarios: 2,
        semanais: 0,
        mensais: 0,
    };
    let mut removidos = backup::expurgar(&p.0, &politica, time::UtcOffset::UTC).unwrap();
    removidos.sort();
    let mut esperado = vec![base, dois];
    esperado.sort();
    assert_eq!(removidos, esperado);
    let ficaram: Vec<String> = backup::listar(&p.0)
        .unwrap()
        .into_iter()
        .map(|i| i.nome)
        .collect();
    assert_eq!(ficaram, [hoje, dez]);
}

#[test]
fn rotacao_guarda_o_mais_novo_de_cada_dia_semana_e_mes() {
    let p = Pasta::nova("rotacao");
    let fuso = time::UtcOffset::from_hms(-3, 0, 0).unwrap();
    // dois por dia nos ultimos 40 dias (10h e 6h no horario de Brasilia, o mesmo dia local), e um por mes ha 2 anos
    let mut todos = Vec::new();
    for d in 0..40 {
        for h in [2, 6] {
            todos.push(criar_falso(
                &p.0,
                AGORA - Duration::days(d) - Duration::hours(h),
            ));
        }
    }
    for m in 2..24 {
        todos.push(criar_falso(&p.0, AGORA - Duration::days(30 * m)));
    }
    let politica = Politica {
        diarios: 7,
        semanais: 4,
        mensais: 12,
    };
    let removidos = backup::expurgar(&p.0, &politica, fuso).unwrap();
    let ficaram: Vec<String> = backup::listar(&p.0)
        .unwrap()
        .into_iter()
        .map(|i| i.nome)
        .collect();
    assert_eq!(removidos.len() + ficaram.len(), todos.len());
    // o mais novo de todos fica
    assert_eq!(
        ficaram[0],
        backup::nome_do_arquivo(AGORA - Duration::hours(2))
    );
    // as das ultimas 24 horas ficam todas (as duas de hoje); depois, 1 por dia (a mais nova), e nunca mais que
    // 1 + 7 + 4 + 12
    assert_eq!(
        ficaram[1],
        backup::nome_do_arquivo(AGORA - Duration::hours(6))
    );
    assert!(ficaram.len() <= 24, "{}", ficaram.len());
    for d in 1..7 {
        assert_eq!(
            ficaram[d + 1],
            backup::nome_do_arquivo(AGORA - Duration::days(d as i64) - Duration::hours(2))
        );
    }
    // o que saiu leva o cofre junto; o que ficou mantem
    let arquivos = nomes(&p.0);
    for r in &removidos {
        assert!(!arquivos.contains(r) && !arquivos.contains(&format!("{r}.cofre")));
    }
    for f in &ficaram {
        assert!(arquivos.contains(&format!("{f}.cofre")));
    }
    // 12 meses DISTINTOS que tem backup (o passo de 30 dias pula um mes): o mais velho fica a menos de 13 meses, e
    // os mais velhos que isso sairam todos
    let velho = backup::listar(&p.0).unwrap().last().unwrap().em;
    assert!(AGORA - velho < Duration::days(31 * 13), "{velho}");
    let meses: HashSet<(i32, u8)> = backup::listar(&p.0)
        .unwrap()
        .iter()
        .map(|i| {
            let d = i.em.to_offset(fuso);
            (d.year(), u8::from(d.month()))
        })
        .collect();
    assert_eq!(meses.len(), 12, "{meses:?}");
}

#[test]
fn o_dia_da_rotacao_e_o_do_fuso_da_organizacao() {
    let p = Pasta::nova("fuso");
    // tudo a mais de 24 horas do mais novo, para so' a regra do dia contar
    let hoje = criar_falso(&p.0, datetime!(2026-11-28 14:00:00 UTC));
    // 01h UTC de 27/11 ainda e' 22h de 26/11 em Brasilia: e' o mais novo do dia 26, nao um dia 27
    let noite_do_26 = criar_falso(&p.0, datetime!(2026-11-27 01:00:00 UTC));
    let manha_do_26 = criar_falso(&p.0, datetime!(2026-11-26 13:00:00 UTC));
    let dia_25 = criar_falso(&p.0, datetime!(2026-11-25 13:00:00 UTC));
    let politica = Politica {
        diarios: 3,
        semanais: 0,
        mensais: 0,
    };
    let fuso = time::UtcOffset::from_hms(-3, 0, 0).unwrap();
    let removidos = backup::expurgar(&p.0, &politica, fuso).unwrap();
    // no fuso: dias 28, 26 e 25; em UTC seriam 28, 27 e 26 (e sairia o do dia 25)
    assert_eq!(removidos, [manha_do_26]);
    let ficaram: Vec<String> = backup::listar(&p.0)
        .unwrap()
        .into_iter()
        .map(|i| i.nome)
        .collect();
    assert_eq!(ficaram, [hoje, noite_do_26, dia_25]);
}

#[test]
fn as_copias_das_ultimas_24_horas_ficam_todas() {
    let p = Pasta::nova("recentes");
    let tarde = criar_falso(&p.0, AGORA);
    let manha = criar_falso(&p.0, AGORA - Duration::hours(6));
    let ontem_cedo = criar_falso(&p.0, AGORA - Duration::hours(23));
    let anteontem = criar_falso(&p.0, AGORA - Duration::hours(30));
    let politica = Politica {
        diarios: 1,
        semanais: 0,
        mensais: 0,
    };
    let removidos = backup::expurgar(&p.0, &politica, time::UtcOffset::UTC).unwrap();
    assert_eq!(removidos, [anteontem]);
    let ficaram: Vec<String> = backup::listar(&p.0)
        .unwrap()
        .into_iter()
        .map(|i| i.nome)
        .collect();
    assert_eq!(ficaram, [tarde, manha, ontem_cedo]);
}

#[test]
fn rotacao_nunca_apaga_o_unico_backup() {
    let p = Pasta::nova("unico");
    let n = criar_falso(&p.0, AGORA - Duration::days(400));
    let politica = Politica {
        diarios: 0,
        semanais: 0,
        mensais: 0,
    };
    let removidos = backup::expurgar(&p.0, &politica, time::UtcOffset::UTC).unwrap();
    assert!(removidos.is_empty());
    assert_eq!(backup::listar(&p.0).unwrap()[0].nome, n);
}

#[test]
fn politica_fora_da_faixa_e_recusada() {
    assert!(Politica {
        diarios: 7,
        semanais: 4,
        mensais: 12
    }
    .conferir()
    .is_ok());
    assert!(Politica {
        diarios: 0,
        semanais: 0,
        mensais: 0
    }
    .conferir()
    .is_err());
    assert!(Politica {
        diarios: 400,
        semanais: 4,
        mensais: 12
    }
    .conferir()
    .is_err());
    assert!(Politica {
        diarios: 7,
        semanais: 60,
        mensais: 12
    }
    .conferir()
    .is_err());
    assert!(Politica {
        diarios: 7,
        semanais: 4,
        mensais: 130
    }
    .conferir()
    .is_err());
}

#[tokio::test]
async fn espelho_recebe_a_copia_e_o_cofre_conferidos() {
    let p = Pasta::nova("espelho");
    let (b, _db, _s) = banco_novo(&p).await;
    let pasta = p.arq("backup");
    let c = backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    let espelho = p.arq("pendrive").join("crm");
    backup::espelhar(&pasta.join(&c.nome), &espelho).unwrap();
    assert_eq!(
        std::fs::read(espelho.join(&c.nome)).unwrap(),
        std::fs::read(pasta.join(&c.nome)).unwrap()
    );
    assert!(cofre::caminho_do_cofre(&espelho.join(&c.nome)).exists());
}

// ------------------------------------------------------------------ restaurar

#[tokio::test]
async fn restaurar_volta_o_banco_e_guarda_o_de_antes() {
    let p = Pasta::nova("restaurar");
    let (b, db, s) = banco_novo(&p).await;
    marcar(&b, "do backup").await;
    let c = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    marcar(&b, "depois do backup").await;
    b.fechar().await;

    let r = backup::restaurar(&p.arq("backup").join(&c.nome), &db, &s, AGORA)
        .await
        .unwrap();
    // o de antes ficou guardado inteiro, com o cofre
    assert!(r.guardado_em.join("crm.db").exists());
    assert!(r.guardado_em.join("crm.db.cofre").exists());
    let chave = cofre::abrir(&db, &s).unwrap();
    let banco = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    assert_eq!(marcas(&banco).await, ["do backup"]);
    banco.fechar().await;
    // e o guardado abre com o que tinha
    let guardado = r.guardado_em.join("crm.db");
    let chave = cofre::abrir(&guardado, &s).unwrap();
    let antes = Banco::abrir_cifrado(&guardado, &chave).await.unwrap();
    assert_eq!(marcas(&antes).await, ["do backup", "depois do backup"]);
    antes.fechar().await;
}

#[tokio::test]
async fn restaurar_com_o_sistema_no_ar_e_recusado_sem_tocar_em_nada() {
    let p = Pasta::nova("no-ar");
    let (b, db, s) = banco_novo(&p).await;
    let c = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    let trava = Trava::tomar(&db).unwrap();
    let erro = backup::restaurar(&p.arq("backup").join(&c.nome), &db, &s, AGORA)
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroBackup::EmUso), "{erro:?}");
    assert!(!nomes(db.parent().unwrap())
        .iter()
        .any(|n| n.starts_with("antes_da_restauracao")));
    drop(trava);
    b.fechar().await;
    // a segunda trava sobre o mesmo banco tambem e' recusada (dois servidores no mesmo arquivo)
    let t1 = Trava::tomar(&db).unwrap();
    assert!(matches!(Trava::tomar(&db), Err(ErroBackup::EmUso)));
    drop(t1);
    assert!(Trava::tomar(&db).is_ok());
}

#[tokio::test]
async fn restaurar_backup_estragado_nao_toca_no_banco() {
    let p = Pasta::nova("restaurar-estragado");
    let (b, db, s) = banco_novo(&p).await;
    marcar(&b, "atual").await;
    let c = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    let arquivo = p.arq("backup").join(&c.nome);
    let mut bruto = std::fs::read(&arquivo).unwrap();
    let meio = bruto.len() / 2;
    bruto[meio] ^= 0xff;
    std::fs::write(&arquivo, bruto).unwrap();
    let antes = std::fs::read(&db).unwrap();
    let erro = backup::restaurar(&arquivo, &db, &s, AGORA)
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroBackup::Invalido(_)), "{erro:?}");
    assert_eq!(std::fs::read(&db).unwrap(), antes);
}

#[tokio::test]
async fn restaurar_sem_o_cofre_do_backup_ou_com_outro_segredo_e_recusado() {
    let p = Pasta::nova("restaurar-cofre");
    let (b, db, s) = banco_novo(&p).await;
    let c = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    let arquivo = p.arq("backup").join(&c.nome);
    let outro = Segredo::novo_em_arquivo(&p.arq("outro.segredo")).unwrap();
    let erro = backup::restaurar(&arquivo, &db, &outro, AGORA)
        .await
        .unwrap_err();
    assert!(
        matches!(erro, ErroBackup::Cofre(cofre::ErroCofre::SegredoInvalido)),
        "{erro:?}"
    );
    std::fs::remove_file(cofre::caminho_do_cofre(&arquivo)).unwrap();
    let erro = backup::restaurar(&arquivo, &db, &s, AGORA)
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroBackup::SemCofre), "{erro:?}");
}

#[tokio::test]
async fn restaurar_backup_de_versao_mais_nova_e_recusado_antes_da_troca() {
    let p = Pasta::nova("restaurar-novo");
    let (b, db, s) = banco_novo(&p).await;
    // o backup "vem do futuro": uma migracao que este programa nao conhece
    sqlx::query("INSERT INTO _sqlx_migrations (version, description, installed_on, success, checksum, execution_time) VALUES (99990101000000, 'do futuro', '2027-01-01', 1, x'00', 0)")
        .execute(b.pool())
        .await
        .unwrap();
    let c = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    sqlx::query("DELETE FROM _sqlx_migrations WHERE version = 99990101000000")
        .execute(b.pool())
        .await
        .unwrap();
    b.fechar().await;
    let antes = std::fs::read(&db).unwrap();
    let erro = backup::restaurar(&p.arq("backup").join(&c.nome), &db, &s, AGORA)
        .await
        .unwrap_err();
    assert!(
        matches!(erro, ErroBackup::VersaoMaisNova { .. }),
        "{erro:?}"
    );
    assert_eq!(std::fs::read(&db).unwrap(), antes);
    assert!(!nomes(db.parent().unwrap())
        .iter()
        .any(|n| n.starts_with("antes_da_restauracao")));
}

#[tokio::test]
async fn duas_restauracoes_seguidas_guardam_cada_banco_de_antes() {
    let p = Pasta::nova("duas");
    let (b, db, s) = banco_novo(&p).await;
    let c = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    let arquivo = p.arq("backup").join(&c.nome);
    let r1 = backup::restaurar(&arquivo, &db, &s, AGORA).await.unwrap();
    let r2 = backup::restaurar(&arquivo, &db, &s, AGORA).await.unwrap();
    assert_ne!(r1.guardado_em, r2.guardado_em);
    assert!(r1.guardado_em.join("crm.db").exists() && r2.guardado_em.join("crm.db").exists());
}

// ------------------------------------------------------------------ regra guardada e rotina

#[tokio::test]
async fn a_regra_nasce_padrao_e_a_mudanca_fica_gravada_e_na_trilha() {
    let b = Banco::em_memoria().await.unwrap();
    assert_eq!(backup::politica(&b).await.unwrap(), Politica::default());
    let admin = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let nova = Politica {
        diarios: 3,
        semanais: 2,
        mensais: 6,
    };
    backup::salvar_politica(&b, &nova, 0, admin).await.unwrap();
    assert_eq!(backup::politica(&b).await.unwrap(), nova);
    let quem: Option<i64> =
        sqlx::query_scalar("SELECT usuario_id FROM evento WHERE tipo = 'backup.politica'")
            .fetch_one(b.pool())
            .await
            .unwrap();
    assert_eq!(quem, Some(admin));
    // fora da faixa: recusa e nada muda
    let erro = backup::salvar_politica(
        &b,
        &Politica {
            diarios: 0,
            semanais: 0,
            mensais: 0,
        },
        0,
        admin,
    )
    .await
    .unwrap_err();
    assert_eq!(erro.codigo(), "geral.campos");
    assert_eq!(backup::politica(&b).await.unwrap(), nova);
}

#[tokio::test]
async fn o_backup_feito_vai_para_a_trilha() {
    let p = Pasta::nova("trilha");
    let (b, _db, _s) = banco_novo(&p).await;
    let c = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    let arquivo: String = sqlx::query_scalar(
        "SELECT json_extract(dados, '$.arquivo') FROM evento WHERE tipo = 'backup.feito'",
    )
    .fetch_one(b.pool())
    .await
    .unwrap();
    assert_eq!(arquivo, c.nome);
    b.fechar().await;
}

#[tokio::test]
async fn a_rotina_faz_espelha_e_aplica_a_regra_nas_duas_pastas() {
    let p = Pasta::nova("rotina");
    let (b, _db, _s) = banco_novo(&p).await;
    let pasta = p.arq("backup");
    let espelho = p.arq("espelho");
    let admin = b.criar_usuario_para_teste("ana", true).await.unwrap();
    backup::salvar_politica(
        &b,
        &Politica {
            diarios: 1,
            semanais: 0,
            mensais: 0,
        },
        0,
        admin,
    )
    .await
    .unwrap();
    let agenda = backup::Agenda::nova(pasta.clone(), Some(espelho.clone()));
    assert!(agenda.vencida(&b, AGORA, Duration::hours(24)).await);
    let r1 = agenda
        .rodar(&b, AGORA - Duration::days(1), &Autor::sistema())
        .await
        .unwrap();
    assert!(
        !agenda
            .vencida(&b, AGORA - Duration::hours(1), Duration::hours(24))
            .await
    );
    let r2 = agenda.rodar(&b, AGORA, &Autor::sistema()).await.unwrap();
    assert!(r1.erro.is_none() && r2.aviso.is_none(), "{r2:?}");
    // um por dia, 1 dia: so' o mais novo fica, nas duas pastas
    assert_eq!(r2.removidos, 2);
    let nome = r2.copia.as_ref().unwrap().nome.clone();
    assert_eq!(
        backup::listar(&pasta)
            .unwrap()
            .iter()
            .map(|i| i.nome.clone())
            .collect::<Vec<_>>(),
        std::slice::from_ref(&nome)
    );
    assert_eq!(
        backup::listar(&espelho)
            .unwrap()
            .iter()
            .map(|i| i.nome.clone())
            .collect::<Vec<_>>(),
        [nome]
    );
    assert_eq!(agenda.ultima(), Some(r2));
    b.fechar().await;
}

#[tokio::test]
async fn espelho_que_falha_vira_aviso_e_o_backup_fica() {
    let p = Pasta::nova("espelho-falha");
    let (b, _db, _s) = banco_novo(&p).await;
    // o "espelho" e' um arquivo: nao vira pasta
    let espelho = p.arq("nao-e-pasta");
    std::fs::write(&espelho, b"x").unwrap();
    let agenda = backup::Agenda::nova(p.arq("backup"), Some(espelho));
    let r = agenda.rodar(&b, AGORA, &Autor::sistema()).await.unwrap();
    assert_eq!(r.aviso, Some("backup.espelho_falhou"));
    assert!(r.copia.is_some());
    assert_eq!(backup::listar(&p.arq("backup")).unwrap().len(), 1);
    b.fechar().await;
}

#[tokio::test]
async fn a_rodada_que_falha_fica_registrada_com_o_motivo() {
    let b = Banco::em_memoria().await.unwrap();
    let p = Pasta::nova("rodada-falha");
    let agenda = backup::Agenda::nova(p.arq("backup"), None);
    let erro = agenda
        .rodar(&b, AGORA, &Autor::sistema())
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroBackup::SemArquivo));
    let u = agenda.ultima().unwrap();
    assert_eq!(u.erro, Some("backup.sem_arquivo"));
    assert!(u.copia.is_none());
    // a proxima rodada nao fica presa em "em andamento"
    assert!(matches!(
        agenda.rodar(&b, AGORA, &Autor::sistema()).await,
        Err(ErroBackup::SemArquivo)
    ));
}

#[tokio::test]
async fn copia_com_regra_do_banco_quebrada_nao_passa_na_conferencia() {
    let p = Pasta::nova("check");
    let (b, _db, s) = banco_novo(&p).await;
    let pasta = p.arq("backup");
    let c = backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    // o arquivo e' legivel e a cifra confere, mas o `integrity_check` acusa
    let arquivo = pasta.join(&c.nome);
    let chave = cofre::abrir(&arquivo, &s).unwrap();
    let copia = Banco::abrir_cifrado(&arquivo, &chave).await.unwrap();
    let mut con = copia.pool().acquire().await.unwrap();
    // um indice que aponta para a raiz de outro indice, vazio: as linhas "somem" do indice
    for sql in [
        "CREATE TABLE z (a TEXT)",
        "CREATE INDEX zi ON z (a)",
        "CREATE TABLE y (a TEXT)",
        "CREATE INDEX yi ON y (a)",
        "INSERT INTO z VALUES ('um'), ('dois'), ('tres')",
        "PRAGMA writable_schema = ON",
        "UPDATE sqlite_schema SET rootpage = (SELECT rootpage FROM sqlite_schema WHERE name = 'yi') WHERE name = 'zi'",
        "PRAGMA writable_schema = OFF",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&mut *con).await.unwrap();
    }
    drop(con);
    copia.fechar().await;
    let erro = backup::conferir(&arquivo, &chave).await.unwrap_err();
    assert!(matches!(erro, ErroBackup::Invalido(_)), "{erro:?}");
}

#[tokio::test]
async fn pagina_estranha_no_fim_da_copia_nao_passa_na_conferencia() {
    let p = Pasta::nova("pagina-extra");
    let (b, _db, s) = banco_novo(&p).await;
    let pasta = p.arq("backup");
    let c = backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    // uma pagina a mais no fim do arquivo: o SQLite nao a le (o cabecalho diz quantas paginas ha), so' a conferencia
    // da cifra ve que ela nao tem a assinatura certa
    let arquivo = pasta.join(&c.nome);
    let mut bruto = std::fs::read(&arquivo).unwrap();
    bruto.extend(std::iter::repeat_n(0x5a_u8, 4096));
    std::fs::write(&arquivo, bruto).unwrap();
    let chave = cofre::abrir(&arquivo, &s).unwrap();
    let erro = backup::conferir(&arquivo, &chave).await.unwrap_err();
    assert!(matches!(erro, ErroBackup::Invalido(_)), "{erro:?}");
}

#[tokio::test]
async fn copia_com_referencia_quebrada_nao_passa_na_conferencia() {
    let p = Pasta::nova("referencia");
    let (b, _db, s) = banco_novo(&p).await;
    let pasta = p.arq("backup");
    let c = backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    let arquivo = pasta.join(&c.nome);
    let chave = cofre::abrir(&arquivo, &s).unwrap();
    let copia = Banco::abrir_cifrado(&arquivo, &chave).await.unwrap();
    let mut con = copia.pool().acquire().await.unwrap();
    // etiqueta de uma pessoa que nao existe, gravada com as referencias desligadas nesta conexao
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *con)
        .await
        .unwrap();
    sqlx::query("INSERT INTO pessoa_tag (pessoa_id, tag) VALUES (999, 'orfa')")
        .execute(&mut *con)
        .await
        .unwrap();
    drop(con);
    copia.fechar().await;
    let erro = backup::conferir(&arquivo, &chave).await.unwrap_err();
    assert!(matches!(erro, ErroBackup::Invalido(_)), "{erro:?}");
}

// ------------------------------------------------------------------ falha no meio

/// A restauracao que falha depois de por o backup no lugar (aqui, o registro na trilha) devolve o banco de antes.
#[tokio::test]
async fn restauracao_que_falha_depois_da_troca_devolve_o_banco_de_antes() {
    let p = Pasta::nova("restaurar-volta");
    let (b, db, s) = banco_novo(&p).await;
    // o backup leva um gatilho que recusa o registro da restauracao
    sqlx::query(
        "CREATE TRIGGER recusa BEFORE INSERT ON evento WHEN NEW.tipo = 'backup.restaurado'
         BEGIN SELECT RAISE(ABORT, 'recusado'); END",
    )
    .execute(b.pool())
    .await
    .unwrap();
    for sql in [
        "INSERT INTO supressao (marca, em, pessoas) VALUES ('marca', '2026-11-20T10:00:00Z', '[]')",
        "INSERT INTO incidente (marca, titulo, conhecido_em, pequeno_porte, guardar_ate, registrado_em)
         VALUES ('marca', 'Notebook', '2026-11-19', 0, '2031-11-19', '2026-11-20T10:00:00Z')",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(b.pool())
            .await
            .unwrap();
    }
    let c = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    marcar(&b, "depois do backup").await;
    b.fechar().await;
    // os arquivos ao lado do banco: abrir o restaurado acrescenta neles o que o backup tem (aqui, a eliminacao)
    let supressao = crm360_core::titular::caminho_da_supressao(&db);
    let incidentes = crm360_core::incidente::caminho_dos_incidentes(&db);
    std::fs::write(&supressao, b"linha de antes\n").unwrap();
    assert!(!incidentes.exists());

    backup::restaurar(&p.arq("backup").join(&c.nome), &db, &s, AGORA)
        .await
        .unwrap_err();
    assert_eq!(std::fs::read(&supressao).unwrap(), b"linha de antes\n");
    assert!(!incidentes.exists());
    let chave = cofre::abrir(&db, &s).unwrap();
    let banco = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    assert_eq!(marcas(&banco).await, ["depois do backup"]);
    banco.fechar().await;
    let sobra: Vec<String> = nomes(db.parent().unwrap())
        .into_iter()
        .filter(|n| n.contains("restaura"))
        .collect();
    assert_eq!(sobra, Vec::<String>::new());
}

/// O `-journal` do banco de antes sai junto com ele (ao lado do banco restaurado, o SQLite o aplicaria nele), e o
/// resto de uma restauracao interrompida nao se mistura com a copia nova.
#[tokio::test]
async fn restaurar_leva_o_diario_de_antes_e_limpa_a_restauracao_interrompida() {
    let p = Pasta::nova("restaurar-diario");
    let (b, db, s) = banco_novo(&p).await;
    let c = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    let dados = db.parent().unwrap();
    std::fs::write(dados.join("crm.db-journal"), b"diario de antes").unwrap();
    std::fs::write(dados.join("crm.db.restaurando-wal"), b"resto").unwrap();
    let r = backup::restaurar(&p.arq("backup").join(&c.nome), &db, &s, AGORA)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(r.guardado_em.join("crm.db-journal")).unwrap(),
        b"diario de antes"
    );
    assert!(!dados.join("crm.db-journal").exists());
    assert!(!dados.join("crm.db.restaurando-wal").exists());
}

/// Quem pediu o backup desistiu no meio (a aba fechou e o servidor larga o pedido): a rotina nao fica presa em "ja'
/// ha um backup sendo feito".
#[tokio::test]
async fn a_rodada_largada_no_meio_nao_trava_as_seguintes() {
    let p = Pasta::nova("largada");
    let (b, _db, _s) = banco_novo(&p).await;
    let agenda = backup::Agenda::nova(p.arq("backup"), None);
    let autor = Autor::sistema();
    tokio::select! {
        biased;
        r = agenda.rodar(&b, AGORA, &autor) => panic!("terminou antes de ser largada: {r:?}"),
        () = std::future::ready(()) => {}
    }
    // no segundo seguinte: o SQLite termina a copia largada na linha dele, e o nome dela ainda e' dele
    let r = agenda
        .rodar(&b, AGORA + Duration::seconds(1), &autor)
        .await
        .unwrap();
    assert!(r.copia.is_some());
    b.fechar().await;
}

/// Copia sem o cofre (o programa morreu no meio dela) nao abre: nao conta como backup em dia nem toma o lugar de uma
/// boa na rotacao.
#[test]
fn copia_sem_cofre_nao_conta_como_backup() {
    let p = Pasta::nova("sem-cofre");
    let sem_cofre = |em: OffsetDateTime, conteudo: &[u8]| {
        let nome = backup::nome_do_arquivo(em);
        std::fs::write(p.arq(&nome), conteudo).unwrap();
        nome
    };
    let antes = AGORA - Duration::days(3);
    let boa = criar_falso(&p.0, antes);
    let metade = sem_cofre(antes + Duration::hours(1), b"pela metade");
    // as sem cofre tem as vagas delas (2 dias): a terceira sai, e a vazia sai sempre que passa das 24 horas
    let metade_2 = sem_cofre(antes - Duration::days(1), b"pela metade");
    let metade_3 = sem_cofre(antes - Duration::days(2), b"pela metade");
    let vazia = sem_cofre(antes + Duration::hours(2), b"");
    let vazia_de_hoje = sem_cofre(AGORA - Duration::hours(1), b"");
    let hoje = criar_falso(&p.0, AGORA);
    let politica = Politica {
        diarios: 2,
        semanais: 0,
        mensais: 0,
    };
    let removidos = backup::expurgar(&p.0, &politica, time::UtcOffset::UTC).unwrap();
    assert_eq!(removidos, [vazia, metade_3]);
    let ficaram: Vec<String> = backup::listar(&p.0)
        .unwrap()
        .into_iter()
        .map(|i| i.nome)
        .collect();
    assert_eq!(ficaram, [hoje, vazia_de_hoje, metade, boa, metade_2]);
}

/// A copia para o espelho que o programa encerrado deixou pela metade (`.tmp`) sai na rotacao, passadas as 24 horas.
#[test]
fn a_rotacao_tira_o_resto_da_copia_para_o_espelho() {
    let p = Pasta::nova("resto-tmp");
    let nome = |em: OffsetDateTime| backup::nome_do_arquivo(em);
    let (velho, novo) = (AGORA - Duration::days(2), AGORA - Duration::hours(1));
    for n in [
        format!("{}.tmp", nome(velho)),
        format!("{}.cofre.tmp", nome(velho)),
        format!("{}.tmp", nome(novo)),
        "outro.tmp".to_string(),
    ] {
        std::fs::write(p.arq(&n), b"x").unwrap();
    }
    let hoje = criar_falso(&p.0, AGORA);
    backup::expurgar(&p.0, &Politica::default(), time::UtcOffset::UTC).unwrap();
    let mut esperado = vec![
        format!("{}.tmp", nome(novo)),
        hoje.clone(),
        format!("{hoje}.cofre"),
        "outro.tmp".to_string(),
    ];
    esperado.sort();
    assert_eq!(nomes(&p.0), esperado);
}

/// A trilha que nao grava nao joga fora a copia ja' conferida: a rodada segue para o espelho.
#[tokio::test]
async fn copia_conferida_vale_mesmo_sem_o_registro_na_trilha() {
    let p = Pasta::nova("sem-trilha");
    let (b, _db, _s) = banco_novo(&p).await;
    sqlx::query(
        "CREATE TRIGGER recusa BEFORE INSERT ON evento WHEN NEW.tipo = 'backup.feito'
         BEGIN SELECT RAISE(ABORT, 'recusado'); END",
    )
    .execute(b.pool())
    .await
    .unwrap();
    let espelho = p.arq("espelho");
    let agenda = backup::Agenda::nova(p.arq("backup"), Some(espelho.clone()));
    let r = agenda.rodar(&b, AGORA, &Autor::sistema()).await.unwrap();
    assert!(r.copia.is_some() && r.erro.is_none());
    assert_eq!(r.aviso, Some("backup.sem_registro"));
    assert_eq!(backup::listar(&espelho).unwrap().len(), 1);
    b.fechar().await;
}

/// Regra gravada que nao se le (ou fora da faixa) nao vira a padrao, que apagaria o que a pessoa mandou guardar: o
/// backup sai, nada e' apagado e a rodada avisa. Gravar de novo conserta.
#[tokio::test]
async fn regra_ilegivel_faz_o_backup_e_nao_apaga_nada() {
    for estragada in [
        r#"{"diarios":"sete"}"#,
        r#"{"diarios":0,"semanais":0,"mensais":0}"#,
    ] {
        let p = Pasta::nova("regra-ilegivel");
        let (b, _db, _s) = banco_novo(&p).await;
        let admin = b.criar_usuario_para_teste("ana", true).await.unwrap();
        let guarda_90 = Politica {
            diarios: 90,
            semanais: 0,
            mensais: 0,
        };
        backup::salvar_politica(&b, &guarda_90, 0, admin)
            .await
            .unwrap();
        let (pasta, espelho) = (p.arq("backup"), p.arq("espelho"));
        for lugar in [&pasta, &espelho] {
            std::fs::create_dir_all(lugar).unwrap();
            for d in 1..=60 {
                criar_falso(lugar, AGORA - Duration::days(d));
            }
        }
        sqlx::query("UPDATE configuracao SET valor = ? WHERE chave = 'backup.politica'")
            .bind(estragada)
            .execute(b.pool())
            .await
            .unwrap();
        assert_eq!(
            backup::politica(&b).await.unwrap_err().codigo(),
            "configuracao.ilegivel"
        );
        let agenda = backup::Agenda::nova(pasta.clone(), Some(espelho.clone()));
        let r = agenda.rodar(&b, AGORA, &Autor::sistema()).await.unwrap();
        assert!(r.copia.is_some());
        assert_eq!((r.aviso, r.removidos), (Some("backup.regra_ilegivel"), 0));
        assert_eq!(backup::listar(&pasta).unwrap().len(), 61);
        assert_eq!(backup::listar(&espelho).unwrap().len(), 61);

        backup::salvar_politica(&b, &guarda_90, 0, admin)
            .await
            .unwrap();
        assert_eq!(backup::politica(&b).await.unwrap(), guarda_90);
        b.fechar().await;
    }
}

/// O cofre do espelho que nao se grava nao deixa la' uma copia do banco sem cofre.
#[tokio::test]
async fn espelho_sem_o_cofre_nao_fica_com_o_banco_sozinho() {
    let p = Pasta::nova("espelho-meio");
    let (b, _db, _s) = banco_novo(&p).await;
    let pasta = p.arq("backup");
    let c = backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    let espelho = p.arq("espelho");
    // no lugar do cofre ha uma pasta com conteudo: a troca falha
    std::fs::create_dir_all(espelho.join(format!("{}.cofre", c.nome)).join("x")).unwrap();
    backup::espelhar(&pasta.join(&c.nome), &espelho).unwrap_err();
    assert_eq!(nomes(&espelho), [format!("{}.cofre", c.nome)]);
}

// ------------------------------------------------------------------ partida: banco que sumiu, estragou ou e' mais novo

fn cortar(arquivo: &Path, em: std::ops::Range<usize>) {
    let mut b = std::fs::read(arquivo).unwrap();
    for x in &mut b[em] {
        *x ^= 0x5A;
    }
    std::fs::write(arquivo, b).unwrap();
}

/// O arquivo sumiu (antivirus, copia malfeita) ou ficou com zero byte: abrir nao pode criar um vazio por cima.
#[tokio::test]
async fn banco_que_sumiu_ou_ficou_vazio_nao_vira_banco_novo() {
    let p = Pasta::nova("sumiu");
    let (b, db, _s) = banco_novo(&p).await;
    b.fechar().await;
    backup::conferir_no_lugar(&db).unwrap();
    std::fs::write(&db, b"").unwrap();
    assert!(matches!(
        backup::conferir_no_lugar(&db),
        Err(ErroBackup::BancoSumiu)
    ));
    // o banco novo mora no -wal ate' o SQLite passar para o arquivo
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    std::fs::write(&wal, b"x").unwrap();
    backup::conferir_no_lugar(&db).unwrap();
    std::fs::remove_file(&wal).unwrap();
    std::fs::remove_file(&db).unwrap();
    assert!(matches!(
        backup::conferir_no_lugar(&db),
        Err(ErroBackup::BancoSumiu)
    ));
    // sem cofre, e' a primeira partida
    std::fs::remove_file(cofre::caminho_do_cofre(&db)).unwrap();
    backup::conferir_no_lugar(&db).unwrap();
}

#[tokio::test]
async fn banco_danificado_nao_sobe() {
    for (nome, estrago) in [("meio", true), ("cortado", false)] {
        let p = Pasta::nova(nome);
        let (b, db, s) = banco_novo(&p).await;
        b.fechar().await;
        let bytes = std::fs::metadata(&db).unwrap().len() as usize;
        if estrago {
            cortar(&db, bytes / 2..bytes / 2 + 64);
        } else {
            let f = std::fs::OpenOptions::new().write(true).open(&db).unwrap();
            f.set_len((bytes / 2 / 4096 * 4096) as u64).unwrap();
        }
        let chave = cofre::abrir(&db, &s).unwrap();
        let r = Banco::abrir_cifrado(&db, &chave).await;
        assert!(matches!(r, Err(ErroCofre::Danificado(_))), "{nome}: {r:?}");
    }
}

/// O banco estraga com o servidor no ar: o backup falha dizendo por que, e as copias boas ficam.
#[tokio::test]
async fn com_o_banco_danificado_a_rodada_diz_e_nao_apaga_as_copias_boas() {
    let p = Pasta::nova("estragou-no-ar");
    let (b, db, _s) = banco_novo(&p).await;
    let agenda = backup::Agenda::nova(p.arq("backup"), None);
    for d in [3, 2, 1] {
        agenda
            .rodar(&b, AGORA - Duration::days(d), &Autor::sistema())
            .await
            .unwrap();
    }
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(b.pool())
        .await
        .unwrap();
    let bytes = std::fs::metadata(&db).unwrap().len() as usize;
    cortar(&db, bytes / 2..bytes / 2 + 64);
    let r = agenda.rodar(&b, AGORA, &Autor::sistema()).await;
    b.fechar().await;
    assert!(r.is_err(), "{r:?}");
    assert_eq!(
        agenda.ultima().unwrap().erro,
        Some("geral.banco_danificado")
    );
    assert_eq!(backup::listar(&p.arq("backup")).unwrap().len(), 3);
}

#[tokio::test]
async fn banco_de_versao_mais_nova_ou_so_leitura_diz_o_que_e() {
    let p = Pasta::nova("mais-nova");
    let (b, db, s) = banco_novo(&p).await;
    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
         VALUES (9999, 'do futuro', 1, x'00', 0)",
    )
    .execute(b.pool())
    .await
    .unwrap();
    b.fechar().await;
    let chave = cofre::abrir(&db, &s).unwrap();
    let r = Banco::abrir_cifrado(&db, &chave).await;
    assert!(
        matches!(r, Err(ErroCofre::VersaoMaisNova { banco: 9999, .. })),
        "{r:?}"
    );

    let p = Pasta::nova("so-leitura");
    let (b, db, s) = banco_novo(&p).await;
    b.fechar().await;
    let mut perm = std::fs::metadata(&db).unwrap().permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&db, perm.clone()).unwrap();
    let chave = cofre::abrir(&db, &s).unwrap();
    let r = Banco::abrir_cifrado(&db, &chave).await;
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    std::fs::set_permissions(&db, perm).unwrap();
    assert!(matches!(r, Err(ErroCofre::SoLeitura)), "{r:?}");
}

/// O programa novo muda o banco: antes, uma copia que o anterior ainda abre.
#[tokio::test]
async fn antes_de_atualizar_o_banco_sai_uma_copia() {
    let p = Pasta::nova("atualizar");
    let (b, db, s) = banco_novo(&p).await;
    b.fechar().await;
    let pasta = p.arq("backup");
    let chave = cofre::abrir(&db, &s).unwrap();
    let copia = || backup::antes_de_atualizar(&db, &chave, &pasta, AGORA);
    assert_eq!(copia().await.unwrap(), None, "em dia");
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    sqlx::query(
        "DELETE FROM _sqlx_migrations WHERE version = (SELECT max(version) FROM _sqlx_migrations)",
    )
    .execute(b.pool())
    .await
    .unwrap();
    b.fechar().await;
    let nome = copia().await.unwrap().expect("o backup anterior");
    let laudo = backup::conferir(&pasta.join(&nome), &chave).await.unwrap();
    assert!(laudo.tabelas > 0);
    assert!(cofre::caminho_do_cofre(&pasta.join(&nome)).exists());
    // sem conseguir copiar, o erro volta e nada muda
    std::fs::remove_dir_all(&pasta).unwrap();
    std::fs::write(&pasta, b"x").unwrap();
    assert!(matches!(
        copia().await,
        Err(ErroBackup::AntesDeAtualizar(_))
    ));
}

/// O Bloco de Notas salva "UTF-8 com BOM": a marca nao se ve, e nao e' do segredo.
#[tokio::test]
async fn segredo_salvo_com_bom_abre_o_mesmo_cofre() {
    let p = Pasta::nova("bom");
    let (b, db, _s) = banco_novo(&p).await;
    b.fechar().await;
    let texto = std::fs::read(p.arq("crm.segredo")).unwrap();
    let com_bom = [b"\xEF\xBB\xBF".as_slice(), &texto].concat();
    std::fs::write(p.arq("editado.segredo"), com_bom).unwrap();
    let s = Segredo::de_arquivo(&p.arq("editado.segredo")).unwrap();
    cofre::abrir(&db, &s).unwrap();
}

// ------------------------------------------------------------------ rotina: relogio, pasta dividida, outro computador

#[tokio::test]
async fn copia_com_data_no_futuro_nao_desliga_o_automatico() {
    let p = Pasta::nova("futuro");
    let (b, _db, _s) = banco_novo(&p).await;
    let (pasta, espelho) = (p.arq("backup"), p.arq("espelho"));
    let agenda = backup::Agenda::nova(pasta.clone(), Some(espelho.clone()));
    let so_a_pasta = backup::Agenda::nova(pasta.clone(), None);
    let dia = Duration::hours(24);
    let eu = Autor::sistema();
    agenda
        .rodar(&b, AGORA + Duration::days(300), &eu)
        .await
        .unwrap();
    assert!(agenda.vencida(&b, AGORA, dia).await);
    assert_eq!(
        agenda.em_falta(&b, AGORA, dia).await,
        Some("backup.atrasado")
    );
    so_a_pasta
        .rodar(&b, AGORA - Duration::hours(30), &eu)
        .await
        .unwrap();
    assert!(agenda.vencida(&b, AGORA, dia).await);
    assert_eq!(
        agenda.em_falta(&b, AGORA, dia).await,
        Some("backup.espelho_atrasado")
    );
    let c = backup::fazer(&b, &pasta, AGORA - Duration::hours(47), &eu)
        .await
        .unwrap();
    backup::espelhar(&pasta.join(&c.nome), &espelho).unwrap();
    assert_eq!(agenda.em_falta(&b, AGORA, dia).await, None);
    // a copia sem cofre nao abre: nao conta
    let c = backup::fazer(&b, &pasta, AGORA - Duration::hours(1), &eu)
        .await
        .unwrap();
    assert!(!agenda.vencida(&b, AGORA, dia).await);
    std::fs::remove_file(pasta.join(format!("{}.cofre", c.nome))).unwrap();
    assert!(agenda.vencida(&b, AGORA, dia).await);
    b.fechar().await;
}

/// Logo ao subir: com o backup vencido, a primeira rodada esta' saindo e nao ha' o que avisar; com ele em dia, nenhuma
/// rodada sai agora, e o espelho parado aparece.
#[tokio::test]
async fn ao_subir_o_espelho_parado_aparece_e_a_primeira_rodada_tem_prazo() {
    let p = Pasta::nova("ao-subir");
    let (b, _db, _s) = banco_novo(&p).await;
    let (pasta, espelho) = (p.arq("backup"), p.arq("espelho"));
    let dia = Duration::hours(24);
    let nova = || backup::Agenda::nova(pasta.clone(), Some(espelho.clone()));
    assert_eq!(nova().em_falta(&b, AGORA, dia).await, None, "vai sair ja'");
    backup::fazer(&b, &pasta, AGORA - Duration::hours(1), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(
        nova().em_falta(&b, AGORA, dia).await,
        Some("backup.espelho_atrasado")
    );
    b.fechar().await;
}

/// Duas instalacoes na mesma pasta: o backup de uma nao cobre a falta do da outra.
#[tokio::test]
async fn o_backup_de_outra_instalacao_nao_conta_como_meu() {
    let (pa, pb) = (Pasta::nova("minha"), Pasta::nova("alheia"));
    let ((a, ..), (b, ..)) = (banco_novo(&pa).await, banco_novo(&pb).await);
    let pasta = pa.arq("backup");
    let agenda = backup::Agenda::nova(pasta.clone(), None);
    let dia = Duration::hours(24);
    let eu = Autor::sistema();
    agenda
        .rodar(&a, AGORA - Duration::days(5), &eu)
        .await
        .unwrap();
    backup::fazer(&b, &pasta, AGORA, &eu).await.unwrap();
    assert!(agenda.vencida(&a, AGORA, dia).await);
    assert_eq!(
        agenda.em_falta(&a, AGORA, dia).await,
        Some("backup.atrasado")
    );
    assert!(!agenda.vencida(&b, AGORA, dia).await);
    a.fechar().await;
    b.fechar().await;
}

/// A pasta de rede que nao responde (endereco de documentacao, que ninguem atende) nao prende a tela.
#[cfg(windows)]
#[tokio::test]
async fn espelho_que_nao_responde_nao_prende_quem_pergunta() {
    let p = Pasta::nova("sem-resposta");
    let (b, _db, _s) = banco_novo(&p).await;
    let pasta = p.arq("backup");
    backup::fazer(&b, &pasta, AGORA, &Autor::sistema())
        .await
        .unwrap();
    let mudo = PathBuf::from(r"\\192.0.2.1\backup");
    let agenda = backup::Agenda::nova(pasta, Some(mudo));
    let t0 = std::time::Instant::now();
    let falta = agenda.em_falta(&b, AGORA, Duration::hours(24)).await;
    let durou = t0.elapsed();
    assert!(durou < std::time::Duration::from_secs(6), "{durou:?}");
    // onde a rede recusa na hora, em vez de calar, a pasta conta como sem copia
    assert!(
        matches!(
            falta,
            Some("backup.espelho_sem_resposta" | "backup.espelho_atrasado")
        ),
        "{falta:?}"
    );
    b.fechar().await;
}

#[tokio::test]
async fn duas_instalacoes_no_mesmo_espelho_nao_apagam_uma_a_copia_da_outra() {
    let (pa, pb) = (Pasta::nova("inst-a"), Pasta::nova("inst-b"));
    let ((a, ..), (b, ..)) = (banco_novo(&pa).await, banco_novo(&pb).await);
    let espelho = pa.arq("espelho");
    let mut da_a = Vec::new();
    for (banco, p, dias) in [(&a, &pa, 40..44), (&b, &pb, 0..10)] {
        let admin = banco.criar_usuario_para_teste("ana", true).await.unwrap();
        let um = Politica {
            diarios: 1,
            semanais: 0,
            mensais: 0,
        };
        let agenda = backup::Agenda::nova(p.arq("backup"), Some(espelho.clone()));
        for d in dias.rev() {
            let r = agenda
                .rodar(banco, AGORA - Duration::days(d), &Autor::sistema())
                .await
                .unwrap();
            if std::ptr::eq(banco, &a) {
                da_a.push(r.copia.unwrap().nome);
            }
        }
        if std::ptr::eq(banco, &b) {
            backup::salvar_politica(banco, &um, 0, admin).await.unwrap();
            agenda
                .rodar(banco, AGORA + Duration::days(1), &Autor::sistema())
                .await
                .unwrap();
        }
    }
    a.fechar().await;
    b.fechar().await;
    let no_espelho: Vec<String> = backup::listar(&espelho)
        .unwrap()
        .into_iter()
        .map(|i| i.nome)
        .collect();
    assert!(
        da_a.iter().all(|n| no_espelho.contains(n)),
        "{no_espelho:?}"
    );
    assert_eq!(
        no_espelho.len(),
        da_a.len() + 1,
        "da outra, so' a mais nova: {no_espelho:?}"
    );
}

/// Outro computador, so' com a pasta dos backups e o segredo: a pasta do banco nasce, e quem pediu a eliminacao depois do
/// backup continua eliminado.
#[tokio::test]
async fn restaurar_em_outro_computador_traz_a_lista_de_eliminacoes() {
    let p = Pasta::nova("outro-pc");
    let (b, db, s) = banco_novo(&p).await;
    let pasta = p.arq("backup");
    let agenda = backup::Agenda::nova(pasta.clone(), None);
    let velha = agenda
        .rodar(&b, AGORA, &Autor::sistema())
        .await
        .unwrap()
        .copia
        .unwrap();
    std::fs::write(crm360_core::titular::caminho_da_supressao(&db), "linha 1\n").unwrap();
    agenda
        .rodar(&b, AGORA + Duration::hours(1), &Autor::sistema())
        .await
        .unwrap();
    std::fs::write(
        crm360_core::titular::caminho_da_supressao(&db),
        "linha 1\nlinha 2\n",
    )
    .unwrap();
    agenda
        .rodar(&b, AGORA + Duration::hours(2), &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    let novo = p.arq("outro").join("dados").join("crm.db");
    backup::restaurar(&pasta.join(velha.nome), &novo, &s, AGORA)
        .await
        .unwrap();
    let lista = std::fs::read_to_string(crm360_core::titular::caminho_da_supressao(&novo)).unwrap();
    assert_eq!(lista, "linha 1\nlinha 2\n");
}

/// As listas vao com qualquer backup: o da console, o de antes de atualizar e a primeira copia para um espelho que ainda nao
/// existe. Da pasta dividida so' voltam as deste banco.
#[tokio::test]
async fn as_listas_vao_com_todo_backup_e_so_voltam_as_deste_banco() {
    let (pa, pb) = (Pasta::nova("listas-a"), Pasta::nova("listas-b"));
    let ((a, da, sa), (b, db, _)) = (banco_novo(&pa).await, banco_novo(&pb).await);
    let supressao = crm360_core::titular::caminho_da_supressao;
    std::fs::write(supressao(&da), "da a\n").unwrap();
    std::fs::write(supressao(&db), "da b\n").unwrap();
    let pasta = pa.arq("dividida");
    let eu = Autor::sistema();
    backup::fazer(&b, &pasta, AGORA, &eu).await.unwrap();
    let c = backup::fazer(&a, &pasta, AGORA + Duration::hours(1), &eu)
        .await
        .unwrap();
    assert!(c.com_listas);
    let espelho = pa.arq("espelho");
    let r = backup::Agenda::nova(pasta.clone(), Some(espelho.clone()))
        .rodar(&a, AGORA + Duration::hours(2), &eu)
        .await
        .unwrap();
    assert_eq!(r.aviso, None);
    let listas = |p: &Path| {
        nomes(p)
            .into_iter()
            .filter(|n| n.ends_with(".supressao"))
            .count()
    };
    assert_eq!((listas(&pasta), listas(&espelho)), (2, 1));

    // o de antes de atualizar
    sqlx::query(
        "DELETE FROM _sqlx_migrations WHERE version = (SELECT max(version) FROM _sqlx_migrations)",
    )
    .execute(a.pool())
    .await
    .unwrap();
    a.fechar().await;
    b.fechar().await;
    let chave = cofre::abrir(&da, &sa).unwrap();
    let antes = pa.arq("antes");
    backup::antes_de_atualizar(&da, &chave, &antes, AGORA)
        .await
        .unwrap()
        .expect("o backup anterior");
    assert_eq!(listas(&antes), 1);

    let novo = pa.arq("outro").join("crm.db");
    backup::restaurar(&pasta.join(c.nome), &novo, &sa, AGORA)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(supressao(&novo)).unwrap(), "da a\n");
}

/// Sem conseguir ler a versao do banco, o programa novo nao abre: a abertura, logo depois, migraria sem o backup anterior.
#[tokio::test]
async fn sem_saber_a_versao_nao_se_atualiza() {
    let p = Pasta::nova("versao-presa");
    let (b, db, s) = banco_novo(&p).await;
    b.fechar().await;
    let chave = cofre::abrir(&db, &s).unwrap();
    // o banco de verdade, com a tabela das versoes trocada por uma que nao se le
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    for sql in [
        "ALTER TABLE _sqlx_migrations RENAME TO guardada",
        "CREATE VIEW _sqlx_migrations AS SELECT * FROM nao_existe",
    ] {
        sqlx::query(sql).execute(b.pool()).await.unwrap();
    }
    b.fechar().await;
    let r = backup::antes_de_atualizar(&db, &chave, &p.arq("backup"), AGORA).await;
    assert!(r.is_err(), "{r:?}");
}

/// O espelho que nao recebe a copia do banco ainda recebe a lista: as copias antigas de la' precisam dela.
#[tokio::test]
async fn a_lista_chega_ao_espelho_que_nao_recebe_o_banco() {
    let p = Pasta::nova("espelho-cheio");
    let (b, db, _s) = banco_novo(&p).await;
    std::fs::write(crm360_core::titular::caminho_da_supressao(&db), "linha\n").unwrap();
    let espelho = p.arq("espelho");
    // no lugar da copia ha' uma pasta com conteudo: a do banco nao entra
    std::fs::create_dir_all(espelho.join(backup::nome_do_arquivo(AGORA)).join("x")).unwrap();
    let r = backup::Agenda::nova(p.arq("backup"), Some(espelho.clone()))
        .rodar(&b, AGORA, &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    assert_eq!(r.aviso, Some("backup.espelho_falhou"));
    assert!(nomes(&espelho).iter().any(|n| n.ends_with(".supressao")));
}
