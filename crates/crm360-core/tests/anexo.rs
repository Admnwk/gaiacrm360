// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Anexos da ficha: tipo pelos bytes, nome so' para mostrar, tetos contados na mesma transacao, mesmo arquivo uma
//! vez, baixar so' com dado pessoal e o evento sem o nome.

use std::path::PathBuf;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_core::anexo::{
    self, nome_para_exibir, tipo_pelos_bytes, NOME_MAX, POR_FICHA, TETO_BYTES,
};
use crm360_core::banco::Banco;
use crm360_core::cofre::{self, Segredo};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::pessoa::{self, Visao};
use crm360_tipos::anexo::{NovoAnexo, TipoAnexo};
use crm360_tipos::pessoa::PessoaEntrada;

const VE: Visao = Visao { ver_pii: true };
const NAO_VE: Visao = Visao { ver_pii: false };

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

async fn ficha(b: &Banco, nome: &str) -> i64 {
    let e = PessoaEntrada {
        nome: nome.into(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

/// Um PDF minimo; `n` muda o conteudo (e o hash).
fn pdf(n: u32) -> Vec<u8> {
    format!("%PDF-1.7\n% arquivo {n}\n%%EOF\n").into_bytes()
}

fn novo(nome: &str, bytes: &[u8]) -> NovoAnexo {
    NovoAnexo {
        nome: nome.into(),
        conteudo: BASE64.encode(bytes),
    }
}

fn campos<T: std::fmt::Debug>(r: Result<T, Erro>) -> Vec<(String, &'static str)> {
    match r {
        Err(Erro::Campos(ps)) => ps.into_iter().map(|p| (p.campo, p.codigo)).collect(),
        outro => panic!("esperava campos, veio {outro:?}"),
    }
}

async fn contar(b: &Banco, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(b.pool())
        .await
        .unwrap()
}

// ------------------------------------------------------------------ regras puras

#[test]
fn o_tipo_sai_dos_bytes_e_nao_do_nome() {
    assert_eq!(tipo_pelos_bytes(&pdf(1)), Some(TipoAnexo::Pdf));
    assert_eq!(
        tipo_pelos_bytes(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"),
        Some(TipoAnexo::Png)
    );
    assert_eq!(
        tipo_pelos_bytes(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10]),
        Some(TipoAnexo::Jpeg)
    );
    assert_eq!(
        tipo_pelos_bytes(b"RIFF\x24\0\0\0WEBPVP8 "),
        Some(TipoAnexo::Webp)
    );
    // o que nao e' um dos quatro, por mais que o nome diga
    assert_eq!(tipo_pelos_bytes(b"<html><script>alert(1)</script>"), None);
    assert_eq!(tipo_pelos_bytes(b"<svg viewBox=\"0 0 1 1\">"), None);
    assert_eq!(tipo_pelos_bytes(b"PK\x03\x04 planilha"), None, "zip/docx");
    assert_eq!(tipo_pelos_bytes(b"MZ\x90\0 executavel"), None);
    assert_eq!(tipo_pelos_bytes(b"RIFF\x24\0\0\0WAVEfmt "), None, "audio");
    assert_eq!(tipo_pelos_bytes(b"RIFF"), None, "curto demais");
    assert_eq!(tipo_pelos_bytes(b"%PDF"), None, "sem o traco");
    assert_eq!(tipo_pelos_bytes(&[0xFF, 0xD8]), None);
    assert_eq!(tipo_pelos_bytes(b""), None);
}

#[test]
fn o_nome_perde_o_caminho_e_o_caractere_perigoso() {
    let n = |v: &str| nome_para_exibir(v);
    assert_eq!(n("../../segredo/RG.pdf").as_deref(), Some("RG.pdf"));
    assert_eq!(
        n("Documentos\\ana\\Comprovante.pdf").as_deref(),
        Some("Comprovante.pdf")
    );
    assert_eq!(
        n("a..b.pdf").as_deref(),
        Some("a..b.pdf"),
        "dois pontos no meio e' nome legitimo"
    );
    assert_eq!(
        n("Contrato São João.pdf").as_deref(),
        Some("Contrato São João.pdf")
    );
    assert_eq!(
        n("a\0b\r\n.pdf").as_deref(),
        Some("ab.pdf"),
        "NUL e quebra de linha saem"
    );
    assert_eq!(n("a:b*c?.pdf").as_deref(), Some("a_b_c_.pdf"));
    assert_eq!(n("<x>|\"y\".png").as_deref(), Some("_x___y_.png"));
    assert_eq!(
        n("fatura\u{202E}fdp.exe").as_deref(),
        Some("faturafdp.exe"),
        "inversao de texto sai"
    );
    assert_eq!(
        n("  laudo.pdf. . ").as_deref(),
        Some("laudo.pdf"),
        "ponto e espaco do fim saem"
    );
    assert_eq!(n("con.pdf").as_deref(), Some("_con.pdf"));
    assert_eq!(n("NUL").as_deref(), Some("_NUL"));
    assert_eq!(n("com1.png").as_deref(), Some("_com1.png"));
    assert_eq!(
        n("com0.png").as_deref(),
        Some("com0.png"),
        "COM0 nao e' reservado"
    );
    assert_eq!(n("console.pdf").as_deref(), Some("console.pdf"));
    for vazio in ["", "   ", "..", "...", "pasta/", "\0\0", "\u{202E}"] {
        assert_eq!(n(vazio), None, "{vazio:?}");
    }
}

#[test]
fn nome_longo_e_cortado_mantendo_a_extensao() {
    let longo = format!("{}.pdf", "a".repeat(300));
    let c = nome_para_exibir(&longo).unwrap();
    assert_eq!(c.chars().count(), NOME_MAX);
    assert!(c.ends_with(".pdf"), "{c}");
    let sem_ext = "b".repeat(300);
    assert_eq!(
        nome_para_exibir(&sem_ext).unwrap().chars().count(),
        NOME_MAX
    );
    let exato = format!("{}.pdf", "c".repeat(NOME_MAX - 4));
    assert_eq!(
        nome_para_exibir(&exato).unwrap(),
        exato,
        "no limite fica inteiro"
    );
}

// ------------------------------------------------------------------ anexar

#[tokio::test]
async fn anexar_guarda_o_arquivo_e_o_evento_sem_o_nome() {
    let b = banco().await;
    let id = ficha(&b, "Helena Prado").await;
    let eu = Autor::usuario(b.criar_usuario_para_teste("ana", true).await.unwrap());
    let r = anexo::anexar(&b, id, &novo("RG Helena Prado.pdf", &pdf(1)), &eu)
        .await
        .unwrap();
    assert!(!r.repetido);
    let lista = anexo::listar(&b, id, VE).await.unwrap();
    assert_eq!(lista.itens.len(), 1);
    let a = &lista.itens[0];
    assert_eq!(a.id, r.id);
    assert_eq!(a.nome, "RG Helena Prado.pdf");
    assert_eq!(a.tipo, TipoAnexo::Pdf);
    assert_eq!(a.bytes, pdf(1).len() as i64);
    assert_eq!(a.criado_por_nome, "ana");
    assert!(!lista.mascarado);
    assert_eq!(lista.teto_bytes, TETO_BYTES as i64);
    assert_eq!(lista.por_ficha, POR_FICHA);
    let baixado = anexo::baixar(&b, r.id, VE).await.unwrap();
    assert_eq!(baixado.dados, pdf(1));
    assert_eq!(baixado.pessoa_id, id);
    let (tipo, dados, alvo, alvo_id): (String, String, String, i64) =
        sqlx::query_as("SELECT tipo, dados, alvo, alvo_id FROM evento WHERE tipo LIKE 'anexo.%'")
            .fetch_one(b.pool())
            .await
            .unwrap();
    assert_eq!(tipo, "anexo.adicionado");
    assert_eq!((alvo.as_str(), alvo_id), ("anexo", r.id));
    let dados: serde_json::Value = serde_json::from_str(&dados).unwrap();
    assert_eq!(
        dados,
        serde_json::json!({ "tipo": "pdf", "bytes": pdf(1).len() })
    );
}

#[tokio::test]
async fn o_mesmo_arquivo_na_mesma_ficha_entra_uma_vez() {
    let b = banco().await;
    let id = ficha(&b, "Helena").await;
    let outra = ficha(&b, "Outra").await;
    let primeiro = anexo::anexar(&b, id, &novo("a.pdf", &pdf(1)), &Autor::sistema())
        .await
        .unwrap();
    let de_novo = anexo::anexar(&b, id, &novo("outro nome.pdf", &pdf(1)), &Autor::sistema())
        .await
        .unwrap();
    assert!(de_novo.repetido);
    assert_eq!(de_novo.id, primeiro.id);
    assert_eq!(
        anexo::listar(&b, id, VE).await.unwrap().itens[0].nome,
        "a.pdf"
    );
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'anexo.adicionado'"
        )
        .await,
        1
    );
    // noutra ficha o mesmo arquivo entra
    let noutra = anexo::anexar(&b, outra, &novo("a.pdf", &pdf(1)), &Autor::sistema())
        .await
        .unwrap();
    assert!(!noutra.repetido);
    assert_ne!(noutra.id, primeiro.id);
}

#[tokio::test]
async fn vazio_tipo_errado_nome_vazio_e_conteudo_ilegivel_voltam_juntos_pelo_campo() {
    let b = banco().await;
    let id = ficha(&b, "Helena").await;
    let a = |n: NovoAnexo| {
        let b = b.clone();
        async move { anexo::anexar(&b, id, &n, &Autor::sistema()).await }
    };
    assert_eq!(
        campos(a(novo("x.pdf", b"")).await),
        vec![("conteudo".into(), "anexo.vazio")]
    );
    assert_eq!(
        campos(a(novo("foto.png", b"<html>nao sou png</html>")).await),
        vec![("conteudo".into(), "anexo.tipo")]
    );
    assert_eq!(
        campos(a(novo("..", &pdf(1))).await),
        vec![("nome".into(), "anexo.nome")]
    );
    assert_eq!(
        campos(
            a(NovoAnexo {
                nome: String::new(),
                conteudo: "%%% nao e' base64".into()
            })
            .await
        ),
        vec![
            ("nome".into(), "anexo.nome"),
            ("conteudo".into(), "anexo.conteudo_invalido")
        ]
    );
    assert_eq!(contar(&b, "SELECT count(*) FROM anexo").await, 0);
}

#[tokio::test]
async fn o_teto_aceita_o_exato_e_recusa_um_byte_a_mais() {
    let b = banco().await;
    let id = ficha(&b, "Helena").await;
    let mut exato = pdf(1);
    exato.resize(TETO_BYTES, b' ');
    let r = anexo::anexar(&b, id, &novo("exato.pdf", &exato), &Autor::sistema()).await;
    assert!(r.is_ok(), "{r:?}");
    let mut acima = pdf(2);
    acima.resize(TETO_BYTES + 1, b' ');
    assert_eq!(
        campos(anexo::anexar(&b, id, &novo("acima.pdf", &acima), &Autor::sistema()).await),
        vec![("conteudo".into(), "anexo.grande")]
    );
    assert_eq!(contar(&b, "SELECT count(*) FROM anexo").await, 1);
}

#[tokio::test]
async fn a_ficha_guarda_ate_25_e_o_mesmo_arquivo_nao_conta_de_novo() {
    let b = banco().await;
    let id = ficha(&b, "Helena").await;
    for n in 0..POR_FICHA as u32 {
        anexo::anexar(
            &b,
            id,
            &novo(&format!("{n}.pdf"), &pdf(n)),
            &Autor::sistema(),
        )
        .await
        .unwrap();
    }
    let r = anexo::anexar(&b, id, &novo("mais.pdf", &pdf(999)), &Autor::sistema()).await;
    assert!(matches!(r, Err(Erro::Conflito("anexo.limite"))), "{r:?}");
    // o que ja' esta na ficha devolve o mesmo id, cheia ou nao
    let repetido = anexo::anexar(&b, id, &novo("0.pdf", &pdf(0)), &Autor::sistema())
        .await
        .unwrap();
    assert!(repetido.repetido);
    assert_eq!(contar(&b, "SELECT count(*) FROM anexo").await, POR_FICHA);
}

struct Pasta(PathBuf);

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn dois_envios_juntos_com_uma_vaga_so_um_passa() {
    // banco em arquivo: o pool tem varias conexoes e os dois envios correm de verdade
    let p = Pasta(std::env::temp_dir().join(format!("crm360-anexo-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&p.0);
    std::fs::create_dir_all(&p.0).unwrap();
    let db = p.0.join("crm.db");
    let s = Segredo::novo_em_arquivo(&p.0.join("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let id = ficha(&b, "Helena").await;
    for n in 0..(POR_FICHA - 1) as u32 {
        anexo::anexar(
            &b,
            id,
            &novo(&format!("{n}.pdf"), &pdf(n)),
            &Autor::sistema(),
        )
        .await
        .unwrap();
    }
    let (n1, n2) = (novo("x.pdf", &pdf(500)), novo("y.pdf", &pdf(501)));
    let sistema = Autor::sistema();
    let (r1, r2) = tokio::join!(
        anexo::anexar(&b, id, &n1, &sistema),
        anexo::anexar(&b, id, &n2, &sistema)
    );
    let ok = [&r1, &r2].iter().filter(|r| r.is_ok()).count();
    assert_eq!(ok, 1, "{r1:?} {r2:?}");
    assert_eq!(contar(&b, "SELECT count(*) FROM anexo").await, POR_FICHA);
    b.fechar().await;
}

// ------------------------------------------------------------------ ver, baixar, remover

#[tokio::test]
async fn sem_dado_pessoal_a_lista_mostra_que_ha_anexo_sem_o_nome_e_nao_baixa() {
    let b = banco().await;
    let id = ficha(&b, "Helena").await;
    let r = anexo::anexar(&b, id, &novo("RG Helena.pdf", &pdf(1)), &Autor::sistema())
        .await
        .unwrap();
    let lista = anexo::listar(&b, id, NAO_VE).await.unwrap();
    assert!(lista.mascarado);
    assert_eq!(lista.itens.len(), 1);
    assert_eq!(lista.itens[0].nome, "");
    assert_eq!(lista.itens[0].tipo, TipoAnexo::Pdf);
    assert!(matches!(
        anexo::baixar(&b, r.id, NAO_VE).await,
        Err(Erro::SemPermissao)
    ));
    // e nao diz se o anexo existe
    assert!(matches!(
        anexo::baixar(&b, 9999, NAO_VE).await,
        Err(Erro::SemPermissao)
    ));
}

#[tokio::test]
async fn remover_apaga_a_linha_e_os_bytes_e_o_evento_fica_sem_o_nome() {
    let b = banco().await;
    let id = ficha(&b, "Helena").await;
    let r = anexo::anexar(
        &b,
        id,
        &novo("Laudo Helena.pdf", &pdf(1)),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    anexo::remover(&b, r.id, &Autor::sistema()).await.unwrap();
    assert_eq!(contar(&b, "SELECT count(*) FROM anexo").await, 0);
    assert_eq!(contar(&b, "SELECT count(*) FROM anexo_conteudo").await, 0);
    assert!(matches!(
        anexo::baixar(&b, r.id, VE).await,
        Err(Erro::NaoEncontrado)
    ));
    assert!(matches!(
        anexo::remover(&b, r.id, &Autor::sistema()).await,
        Err(Erro::NaoEncontrado)
    ));
    let dados: String = sqlx::query_scalar(
        "SELECT dados FROM evento WHERE tipo = 'anexo.removido' AND pessoa_id = ?",
    )
    .bind(id)
    .fetch_one(b.pool())
    .await
    .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&dados).unwrap(),
        serde_json::json!({ "tipo": "pdf", "bytes": pdf(1).len() })
    );
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE dados LIKE '%Laudo%' OR dados LIKE '%Helena%'"
        )
        .await,
        0,
        "nenhum evento guarda o nome do arquivo"
    );
    // removido, o mesmo arquivo pode voltar
    assert!(
        !anexo::anexar(&b, id, &novo("Laudo.pdf", &pdf(1)), &Autor::sistema())
            .await
            .unwrap()
            .repetido
    );
}

#[tokio::test]
async fn ficha_excluida_nao_recebe_nao_lista_nao_entrega_e_nao_perde_anexo() {
    let b = banco().await;
    let id = ficha(&b, "Helena").await;
    let r = anexo::anexar(&b, id, &novo("a.pdf", &pdf(1)), &Autor::sistema())
        .await
        .unwrap();
    pessoa::excluir(&b, id, 1, &Autor::sistema()).await.unwrap();
    assert!(matches!(
        anexo::anexar(&b, id, &novo("b.pdf", &pdf(2)), &Autor::sistema()).await,
        Err(Erro::NaoEncontrado)
    ));
    assert!(matches!(
        anexo::listar(&b, id, VE).await,
        Err(Erro::NaoEncontrado)
    ));
    assert!(matches!(
        anexo::baixar(&b, r.id, VE).await,
        Err(Erro::NaoEncontrado)
    ));
    assert!(matches!(
        anexo::remover(&b, r.id, &Autor::sistema()).await,
        Err(Erro::NaoEncontrado)
    ));
    assert_eq!(
        contar(&b, "SELECT count(*) FROM anexo_conteudo").await,
        1,
        "a historia fica"
    );
    assert!(matches!(
        anexo::anexar(&b, 9999, &novo("c.pdf", &pdf(3)), &Autor::sistema()).await,
        Err(Erro::NaoEncontrado)
    ));
}

#[tokio::test]
async fn o_banco_recusa_anexo_sem_tipo_aceito_ou_vazio() {
    let b = banco().await;
    let id = ficha(&b, "Helena").await;
    let r = sqlx::query(
        "INSERT INTO anexo (pessoa_id, nome, tipo, bytes, sha256, criado_em) VALUES (?, 'x.svg', 'svg', 1, ?, 'x')",
    )
    .bind(id)
    .bind("0".repeat(64))
    .execute(b.pool())
    .await;
    assert!(r.is_err());
    let r = sqlx::query(
        "INSERT INTO anexo (pessoa_id, nome, tipo, bytes, sha256, criado_em) VALUES (?, 'x.pdf', 'pdf', 1, ?, 'x')",
    )
    .bind(id)
    .bind("0".repeat(64))
    .execute(b.pool())
    .await
    .unwrap();
    let vazio = sqlx::query("INSERT INTO anexo_conteudo (anexo_id, dados) VALUES (?, x'')")
        .bind(r.last_insert_rowid())
        .execute(b.pool())
        .await;
    assert!(vazio.is_err());
}

#[tokio::test]
async fn os_anexos_somados_nao_passam_do_limite_da_instalacao() {
    let dois = (pdf(1).len() + pdf(2).len()) as i64;
    let b = banco().await.com_teto_de_anexos(dois);
    let (ana, bia) = (ficha(&b, "Ana").await, ficha(&b, "Bia").await);
    let eu = Autor::sistema();
    // exatamente o limite cabe; o seguinte, de qualquer ficha, nao; o mesmo arquivo de novo nao ocupa mais
    anexo::anexar(&b, ana, &novo("a.pdf", &pdf(1)), &eu)
        .await
        .unwrap();
    anexo::anexar(&b, bia, &novo("b.pdf", &pdf(2)), &eu)
        .await
        .unwrap();
    let r = anexo::anexar(&b, bia, &novo("c.pdf", &pdf(3)), &eu).await;
    assert!(
        matches!(r, Err(Erro::Conflito("anexo.sem_espaco"))),
        "{r:?}"
    );
    let r = anexo::anexar(&b, ana, &novo("a.pdf", &pdf(1)), &eu)
        .await
        .unwrap();
    assert!(r.repetido);
}
