// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Banco ocupado por outra gravacao: ler continua, gravar diz que esta' ocupado, e as buscas da importacao usam indice.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crm360_core::banco::Banco;
use crm360_core::cofre::{self, Segredo};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::{importacao, pessoa, tempo, visto};
use crm360_tipos::importacao::PedidoImportacao;
use crm360_tipos::pessoa::PessoaEntrada;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use sha2::Digest as _;

struct Pasta(PathBuf);

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn banco_em_arquivo(nome: &str) -> (Pasta, Banco) {
    let p = std::env::temp_dir().join(format!("crm360-ocupado-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    let db = p.join("crm.db");
    let s = Segredo::novo_em_arquivo(&p.join("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    (Pasta(p), b)
}

fn ana() -> PessoaEntrada {
    PessoaEntrada {
        nome: "Ana".into(),
        ..Default::default()
    }
}

fn planilha(linhas: usize) -> PedidoImportacao {
    let mut t = String::from("Nome;Telefone\r\n");
    for n in 0..linhas {
        t.push_str(&format!(
            "Pessoa {n};(11) 9{:04}-{:04}\r\n",
            1000 + n / 10_000,
            n % 10_000
        ));
    }
    PedidoImportacao {
        arquivo: "lista.csv".into(),
        conteudo: BASE64.encode(t),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn com_o_banco_ocupado_ler_responde_e_gravar_diz_que_esta_ocupado() {
    let (_p, b) = banco_em_arquivo("ler").await;
    let u = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let id = pessoa::salvar(&b, None, ana(), &Autor::sistema())
        .await
        .unwrap()
        .id;
    let trava = b.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    let t0 = Instant::now();
    visto::ficha(&b, u, id, tempo::agora()).await.unwrap();
    assert!(t0.elapsed() < Duration::from_secs(3), "{:?}", t0.elapsed());
    let r = pessoa::salvar(&b, None, ana(), &Autor::sistema()).await;
    assert!(matches!(r, Err(Erro::Ocupado(_))), "{r:?}");
    drop(trava);
    // solto o banco, o registro de quem viu entra sozinho
    let mut vistos = 0;
    for _ in 0..100 {
        vistos = sqlx::query_scalar("SELECT count(*) FROM visto_ficha")
            .fetch_one(b.pool())
            .await
            .unwrap();
        if vistos == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(vistos, 1);
    b.fechar().await;
}

/// Muitas telas abertas enquanto o banco esta' ocupado: as anotacoes que esperam nao tomam todas as conexoes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn as_anotacoes_que_esperam_deixam_conexao_para_ler() {
    let (_p, b) = banco_em_arquivo("conexoes").await;
    let u = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let id = pessoa::salvar(&b, None, ana(), &Autor::sistema())
        .await
        .unwrap()
        .id;
    let trava = b.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    let telas: Vec<_> = (0..20)
        .map(|_| {
            let b = b.clone();
            tokio::spawn(async move { visto::ficha(&b, u, id, tempo::agora()).await })
        })
        .collect();
    for t in telas {
        t.await.unwrap().unwrap();
    }
    let t0 = Instant::now();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM pessoa")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert!(t0.elapsed() < Duration::from_secs(1), "{:?}", t0.elapsed());
    drop(trava);
    b.fechar().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn simular_nao_espera_quem_grava_nem_segura_o_banco() {
    let (_p, b) = banco_em_arquivo("simular").await;
    let trava = b.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    let t0 = Instant::now();
    let s = importacao::simular(&b, &planilha(50), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!((s.criar, s.duplicadas, s.erros), (50, 0, 0));
    assert!(t0.elapsed() < Duration::from_secs(4), "{:?}", t0.elapsed());
    drop(trava);
    b.fechar().await;
}

/// O indice parcial (`WHERE chave <> ''`) so' serve a consulta que repete a condicao: sem ela, cada linha da planilha lia a
/// tabela inteira.
#[tokio::test]
async fn as_buscas_por_documento_contato_e_envio_usam_o_indice() {
    let b = Banco::em_memoria().await.unwrap();
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut achadas = 0;
    for arquivo in ["pessoa.rs", "entrada.rs", "mescla.rs"] {
        let fonte = std::fs::read_to_string(raiz.join(arquivo)).unwrap();
        for trecho in fonte.split('"').skip(1).step_by(2) {
            // o pedaco da consulta e o indice que tem de servir a ela
            let indices: Vec<&str> = [
                ("WHERE documento = ?", "pessoa_documento"),
                ("WHERE c.chave = ?", "pessoa_contato_chave"),
                ("ref_externa = ?", "entrada_ref"),
                ("telefone_chave = ?", "entrada_telefone"),
                ("email_chave = ?", "entrada_email"),
            ]
            .iter()
            .filter(|(pedaco, _)| trecho.contains(pedaco))
            .map(|(_, indice)| *indice)
            .collect();
            if indices.is_empty() || !trecho.starts_with("SELECT") {
                continue;
            }
            achadas += 1;
            let plano: Vec<(i64, i64, i64, String)> =
                sqlx::query_as(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {trecho}")))
                    .fetch_all(b.pool())
                    .await
                    .unwrap();
            for indice in indices {
                assert!(
                    plano
                        .iter()
                        .any(|(.., passo)| passo.contains(&format!("INDEX {indice} "))),
                    "{arquivo}: sem {indice}: {plano:?}\n{trecho}"
                );
            }
        }
    }
    assert_eq!(
        achadas, 8,
        "consulta nova por documento, contato ou envio: confira o indice dela"
    );
}

/// Desfazer uma importacao pergunta se cada ficha tem movimento: as listas se leem uma vez so', nao uma por ficha.
#[tokio::test]
async fn desfazer_a_importacao_nao_le_as_tabelas_para_cada_ficha() {
    let b = Banco::em_memoria().await.unwrap();
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let fonte = std::fs::read_to_string(raiz.join("importacao.rs")).unwrap();
    let consulta = fonte
        .split('"')
        .skip(1)
        .step_by(2)
        .find(|x| x.starts_with("SELECT p.id, p.nome") && x.contains("p.importacao_id = ?"))
        .unwrap();
    let plano: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "EXPLAIN QUERY PLAN {consulta}"
    )))
    .fetch_all(b.pool())
    .await
    .unwrap();
    // o que se pergunta por ficha: so' a linha do tempo, pelo indice
    let por_ficha: Vec<i64> = plano
        .iter()
        .filter(|(.., passo)| passo.starts_with("CORRELATED"))
        .map(|(id, ..)| *id)
        .collect();
    assert_eq!(por_ficha.len(), 1, "{plano:?}");
    for (_, pai, _, passo) in &plano {
        assert!(
            !por_ficha.contains(pai) || passo.contains("USING INDEX evento_pessoa"),
            "{passo}"
        );
    }
}

/// O programa para com o banco ainda ocupado: fechar espera, e o registro de quem viu esta' la' na abertura seguinte.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fechar_o_banco_espera_o_registro_de_quem_viu() {
    let (p, b) = banco_em_arquivo("fechar").await;
    let u = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let id = pessoa::salvar(&b, None, ana(), &Autor::sistema())
        .await
        .unwrap()
        .id;
    let trava = b.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    let agora = tempo::agora();
    visto::ficha(&b, u, id, agora).await.unwrap();
    visto::ficha(&b, u, id, agora + time::Duration::seconds(5))
        .await
        .unwrap();
    let solta = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        drop(trava);
    });
    b.fechar().await;
    solta.await.unwrap();
    let s = Segredo::de_arquivo(&p.0.join("crm.segredo")).unwrap();
    let db = p.0.join("crm.db");
    let chave = cofre::abrir(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    // na ordem em que aconteceram, e cada uma contada uma vez
    let v: (i64, String, String) =
        sqlx::query_as("SELECT vezes, primeiro_em, ultimo_em FROM visto_ficha")
            .fetch_one(b.pool())
            .await
            .unwrap();
    let depois = tempo::texto(agora + time::Duration::seconds(5));
    assert_eq!(v, (2, tempo::texto(agora), depois));
    b.fechar().await;
}

/// O expurgo que falha depois do registro desfaz os dois: a tentativa seguinte conta uma vez so' e expurga.
#[tokio::test]
async fn o_registro_e_o_expurgo_entram_juntos() {
    let b = Banco::em_memoria().await.unwrap();
    let u = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let id = pessoa::salvar(&b, None, ana(), &Autor::sistema())
        .await
        .unwrap()
        .id;
    let agora = tempo::agora();
    let antigo = agora - time::Duration::days(400);
    visto::lista(&b, u, 3, antigo).await.unwrap();
    visto::ficha(&b, u, id, antigo).await.unwrap();
    sqlx::raw_sql(
        "CREATE TRIGGER falha_teste BEFORE DELETE ON visto_ficha BEGIN SELECT RAISE(ABORT, 'falha de teste'); END",
    )
    .execute(b.pool())
    .await
    .unwrap();
    assert!(visto::ficha(&b, u, id, agora).await.is_err());
    sqlx::raw_sql("DROP TRIGGER falha_teste")
        .execute(b.pool())
        .await
        .unwrap();
    visto::ficha(&b, u, id, agora).await.unwrap();
    let vezes: Vec<i64> = sqlx::query_scalar("SELECT vezes FROM visto_ficha")
        .fetch_all(b.pool())
        .await
        .unwrap();
    assert_eq!(vezes, [1], "uma vez, e o de mais de um ano saiu");
}

/// A hora de uso da sessao so' ajuda: com o banco ocupado, centenas de pedidos nao enchem fila nenhuma, a sessao boa segue
/// valendo e a vencida segue recusada.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn com_o_banco_ocupado_a_sessao_continua_valendo() {
    use crm360_core::sessao;
    let (_p, b) = banco_em_arquivo("sessao").await;
    let u = b.criar_usuario_para_teste("ana", true).await.unwrap();
    // o banco guarda o SHA-256 do token, em hexadecimal
    let hash = |t: &str| -> String {
        sha2::Sha256::digest(t.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    };
    let agora = tempo::agora();
    for (token, atras) in [
        ("boa", time::Duration::minutes(2)),
        ("velha", time::Duration::days(300)),
    ] {
        sqlx::query(
            "INSERT INTO sessao (token_hash, usuario_id, criada_em, usada_em, expira_em) VALUES (?, ?, ?3, ?3, ?4)",
        )
        .bind(hash(token))
        .bind(u)
        .bind(tempo::texto(agora - atras))
        .bind(tempo::texto(agora - atras + time::Duration::days(30)))
        .execute(b.pool())
        .await
        .unwrap();
    }
    let trava = b.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    let t0 = Instant::now();
    for _ in 0..600 {
        sessao::validar(&b, "boa", agora).await.unwrap();
    }
    let r = sessao::validar(&b, "velha", agora).await;
    assert!(matches!(r, Err(Erro::NaoAutenticado(_))), "{r:?}");
    assert!(t0.elapsed() < Duration::from_secs(8), "{:?}", t0.elapsed());
    drop(trava);
    // com o banco livre, o pedido seguinte carimba
    let mut usada = String::new();
    for _ in 0..50 {
        sessao::validar(&b, "boa", agora).await.unwrap();
        usada = sqlx::query_scalar(
            "SELECT usada_em FROM sessao WHERE usuario_id = ? ORDER BY usada_em DESC",
        )
        .bind(u)
        .fetch_one(b.pool())
        .await
        .unwrap();
        if usada == tempo::texto(agora) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(usada, tempo::texto(agora));
    b.fechar().await;
}
