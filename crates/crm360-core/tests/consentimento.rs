// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Finalidades, termos e consentimentos, cada teste num banco novo em memoria.

use std::path::Path;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_core::banco::Banco;
use crm360_core::consentimento::{self, impressao, normalizar_termo};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::{entrada, importacao, mescla, pessoa, tempo};
use crm360_tipos::consentimento::{
    Acao, AlteraFinalidade, BaseLegal, Canal, EstadoConsentimento, Finalidade, MotivoRevogacao,
    NovaFinalidade, NovoConsentimento, NovoTermo,
};
use crm360_tipos::entrada::{Aceitar, AlteraOrigem, Envio, Juntar, NovaOrigem, TipoOrigem};
use crm360_tipos::importacao::PedidoImportacao;
use crm360_tipos::mescla::PedidoMescla;
use crm360_tipos::pessoa::PessoaEntrada;
use sqlx::sqlite::SqlitePoolOptions;

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

async fn usuario(b: &Banco, login: &str) -> Autor {
    Autor::usuario(b.criar_usuario_para_teste(login, true).await.unwrap())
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

async fn marketing(b: &Banco) -> Finalidade {
    let id = consentimento::da_instalacao(b, "marketing").await.unwrap();
    consentimento::finalidade(b, id).await.unwrap()
}

async fn publicar(b: &Banco, finalidade_id: i64, texto: &str, pede_renovar: bool) -> i64 {
    let f = consentimento::finalidade(b, finalidade_id).await.unwrap();
    let n = NovoTermo {
        texto: texto.into(),
        pede_renovar,
        versao_atual: f.termo.map_or(0, |t| t.versao),
    };
    consentimento::publicar_termo(b, finalidade_id, &n, &Autor::sistema())
        .await
        .unwrap()
        .id
}

fn conceder(finalidade_id: i64, termo_id: i64) -> NovoConsentimento {
    NovoConsentimento {
        finalidade_id,
        acao: Acao::Concede,
        canal: Canal::Telefone,
        termo_id: Some(termo_id),
        motivo: None,
    }
}

fn revogar(finalidade_id: i64) -> NovoConsentimento {
    NovoConsentimento {
        finalidade_id,
        acao: Acao::Revoga,
        canal: Canal::Whatsapp,
        termo_id: None,
        motivo: Some(MotivoRevogacao::PedidoDoTitular),
    }
}

async fn estado(b: &Banco, p: i64, f: i64) -> EstadoConsentimento {
    consentimento::estado(b, p, f).await.unwrap()
}

async fn contar(b: &Banco, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(b.pool())
        .await
        .unwrap()
}

fn conflito<T: std::fmt::Debug>(r: Result<T, Erro>) -> &'static str {
    match r {
        Err(Erro::Conflito(c)) => c,
        outro => panic!("esperava conflito, veio {outro:?}"),
    }
}

fn campo<T: std::fmt::Debug>(r: Result<T, Erro>) -> (String, &'static str) {
    match r {
        Err(Erro::Campos(v)) => (v[0].campo.clone(), v[0].codigo),
        outro => panic!("esperava erro de campo, veio {outro:?}"),
    }
}

fn altera(f: &Finalidade) -> AlteraFinalidade {
    AlteraFinalidade {
        nome: f.nome.clone(),
        descricao: f.descricao.clone(),
        dados: f.dados.clone(),
        base_legal: f.base_legal,
        retencao: f.retencao.clone(),
        acesso: f.acesso.clone(),
        compartilhamento: f.compartilhamento.clone(),
        ativo: f.ativo,
        rev: f.rev,
    }
}

// ------------------------------------------------------------------ finalidades e termos

#[tokio::test]
async fn a_instalacao_nasce_com_atendimento_e_marketing_escritos_e_sem_texto_de_marketing() {
    let b = banco().await;
    let v = consentimento::finalidades(&b).await.unwrap();
    let sistemas: Vec<Option<&str>> = v.iter().map(|f| f.sistema.as_deref()).collect();
    assert_eq!(sistemas, vec![Some("atendimento"), Some("marketing")]);
    assert_eq!(v[0].nome, "Atendimento");
    assert_eq!(v[0].base_legal, BaseLegal::Contrato);
    assert_eq!(v[1].nome, "Marketing");
    assert_eq!(v[1].base_legal, BaseLegal::Consentimento);
    assert!(v[1].base_fixa && !v[0].base_fixa);
    for f in &v {
        assert_eq!(f.rev, 1, "{}", f.nome);
        assert!(f.ativo);
        assert!(!f.descricao.is_empty() && !f.retencao.is_empty() && !f.dados.is_empty());
        // o texto do consentimento e' da organizacao: nao nasce escrito
        assert_eq!(f.termo, None);
    }
}

#[tokio::test]
async fn semear_de_novo_nao_apaga_o_que_a_organizacao_escreveu() {
    let arquivo =
        std::env::temp_dir().join(format!("crm360-consentimento-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&arquivo);
    let chave = crm360_core::cofre::Chave::nova().unwrap();
    {
        let b = Banco::abrir_cifrado(&arquivo, &chave).await.unwrap();
        let m = marketing(&b).await;
        let mut a = altera(&m);
        a.descricao = "Nossa descricao".into();
        consentimento::alterar_finalidade(&b, m.id, &a, &Autor::sistema())
            .await
            .unwrap();
        b.fechar().await;
    }
    let b = Banco::abrir_cifrado(&arquivo, &chave).await.unwrap();
    assert_eq!(marketing(&b).await.descricao, "Nossa descricao");
    b.fechar().await;
    drop(b);
    for sufixo in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{sufixo}", arquivo.display()));
    }
}

#[tokio::test]
async fn publicar_cria_versoes_que_nunca_mudam_e_texto_igual_nao_vira_versao() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    let m = marketing(&b).await;
    let n = |texto: &str, versao_atual| NovoTermo {
        texto: texto.into(),
        pede_renovar: true,
        versao_atual,
    };
    let r = consentimento::publicar_termo(&b, m.id, &n("  ", 0), &eu).await;
    assert_eq!(campo(r), ("texto".into(), "geral.obrigatorio"));
    let r = consentimento::publicar_termo(&b, m.id, &n(&"x".repeat(4001), 0), &eu).await;
    assert_eq!(campo(r), ("texto".into(), "geral.muito_longo"));
    let t1 = consentimento::publicar_termo(&b, m.id, &n(" Aceito ofertas.\r\n ", 0), &eu)
        .await
        .unwrap();
    assert_eq!(t1.versao, 1);
    assert_eq!(t1.texto, "Aceito ofertas.");
    // a primeira versao nao pede renovar: nao ha' consentimento anterior
    assert!(!t1.pede_renovar);
    assert_eq!(t1.publicado_por, "ana");
    assert_eq!(t1.impressao, impressao("Aceito ofertas."));
    assert_eq!(t1.impressao.len(), 64);
    let r = consentimento::publicar_termo(&b, m.id, &n("Aceito ofertas.", 1), &eu).await;
    assert_eq!(campo(r), ("texto".into(), "termo.igual"));
    // a tela que mostrava a versao velha recebe conflito em vez de publicar por cima
    let r = consentimento::publicar_termo(&b, m.id, &n("Outro", 0), &eu).await;
    assert_eq!(conflito(r), "geral.conflito");
    let t2 = consentimento::publicar_termo(&b, m.id, &n("Aceito ofertas e novidades.", 1), &eu)
        .await
        .unwrap();
    assert_eq!((t2.versao, t2.pede_renovar), (2, true));
    let todos = consentimento::termos(&b, m.id).await.unwrap();
    assert_eq!(
        todos.iter().map(|t| t.versao).collect::<Vec<_>>(),
        vec![2, 1]
    );
    assert_eq!(marketing(&b).await.termo.unwrap().id, t2.id);
    // o banco recusa mudar ou apagar uma versao
    let mudar = sqlx::query("UPDATE termo SET texto = 'outro' WHERE id = ?")
        .bind(t1.id)
        .execute(b.pool())
        .await;
    assert!(mudar
        .unwrap_err()
        .to_string()
        .contains("termo_nao_se_altera"));
    let apagar = sqlx::query("DELETE FROM termo WHERE id = ?")
        .bind(t1.id)
        .execute(b.pool())
        .await;
    assert!(apagar
        .unwrap_err()
        .to_string()
        .contains("termo_nao_se_apaga"));
    // publicar fica na trilha
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'finalidade.configurada' AND json_extract(dados, '$.acao') = 'termo'"
        )
        .await,
        2
    );
}

#[test]
fn a_impressao_e_a_do_texto_normalizado() {
    // a mesma letra com acento composto ou decomposto, e o fim de linha do Windows, dao a mesma impressao
    let composto = "Aceito a op\u{e7}\u{e3}o\r\nde ofertas";
    let decomposto = "Aceito a opc\u{327}a\u{303}o\nde ofertas";
    assert_eq!(normalizar_termo(decomposto), normalizar_termo(composto));
    assert_eq!(impressao(composto), impressao(decomposto));
    assert_ne!(impressao("a"), impressao("b"));
    // SHA-256 de "abc"
    assert_eq!(
        impressao("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[tokio::test]
async fn so_finalidade_ativa_por_consentimento_tem_texto() {
    let b = banco().await;
    let atendimento = consentimento::da_instalacao(&b, "atendimento")
        .await
        .unwrap();
    let n = NovoTermo {
        texto: "Texto".into(),
        pede_renovar: false,
        versao_atual: 0,
    };
    let r = consentimento::publicar_termo(&b, atendimento, &n, &Autor::sistema()).await;
    assert_eq!(conflito(r), "finalidade.sem_consentimento");
    let f = consentimento::criar_finalidade(
        &b,
        &NovaFinalidade {
            nome: "Pesquisa de satisfacao".into(),
            base_legal: BaseLegal::Consentimento,
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let mut a = altera(&f);
    a.ativo = false;
    consentimento::alterar_finalidade(&b, f.id, &a, &Autor::sistema())
        .await
        .unwrap();
    let r = consentimento::publicar_termo(&b, f.id, &n, &Autor::sistema()).await;
    assert_eq!(conflito(r), "finalidade.sem_consentimento");
}

#[tokio::test]
async fn finalidade_criada_e_alterada_com_trilha_e_regras_das_da_instalacao() {
    let b = banco().await;
    let r =
        consentimento::criar_finalidade(&b, &NovaFinalidade::default(), &Autor::sistema()).await;
    assert_eq!(campo(r), ("nome".into(), "geral.obrigatorio"));
    let r = consentimento::criar_finalidade(
        &b,
        &NovaFinalidade {
            nome: "  marketing ".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await;
    assert_eq!(campo(r), ("nome".into(), "finalidade.nome_repetido"));
    let r = consentimento::criar_finalidade(
        &b,
        &NovaFinalidade {
            nome: "Pesquisa".into(),
            retencao: "x".repeat(1001),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await;
    assert_eq!(campo(r), ("retencao".into(), "geral.muito_longo"));
    let f = consentimento::criar_finalidade(
        &b,
        &NovaFinalidade {
            nome: "Pesquisa".into(),
            base_legal: BaseLegal::InteresseLegitimo,
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!((f.sistema.clone(), f.base_fixa, f.rev), (None, false, 1));
    // sem mudanca nao grava
    let g = consentimento::alterar_finalidade(&b, f.id, &altera(&f), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(g.rev, 1);
    let mut a = altera(&f);
    a.base_legal = BaseLegal::Consentimento;
    a.acesso = "So a gerencia".into();
    let g = consentimento::alterar_finalidade(&b, f.id, &a, &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(g.rev, 2);
    let r = consentimento::alterar_finalidade(&b, f.id, &a, &Autor::sistema()).await;
    assert_eq!(conflito(r), "geral.conflito");
    let campos: String = sqlx::query_scalar(
        "SELECT json_extract(dados, '$.campos') FROM evento
         WHERE tipo = 'finalidade.configurada' AND alvo_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(f.id)
    .fetch_one(b.pool())
    .await
    .unwrap();
    assert_eq!(campos, r#"["acesso","base_legal"]"#);
    // o marketing e' sempre por consentimento; as da instalacao nao se desligam
    let m = marketing(&b).await;
    let mut a = altera(&m);
    a.base_legal = BaseLegal::InteresseLegitimo;
    let r = consentimento::alterar_finalidade(&b, m.id, &a, &Autor::sistema()).await;
    assert_eq!(campo(r), ("base_legal".into(), "finalidade.base_fixa"));
    let at = consentimento::finalidade(
        &b,
        consentimento::da_instalacao(&b, "atendimento")
            .await
            .unwrap(),
    )
    .await
    .unwrap();
    let mut a = altera(&at);
    a.ativo = false;
    let r = consentimento::alterar_finalidade(&b, at.id, &a, &Autor::sistema()).await;
    assert_eq!(campo(r), ("ativo".into(), "finalidade.da_instalacao"));
    // a base do atendimento muda (cada organizacao escolhe a sua)
    let mut a = altera(&at);
    a.base_legal = BaseLegal::InteresseLegitimo;
    consentimento::alterar_finalidade(&b, at.id, &a, &Autor::sistema())
        .await
        .unwrap();
}

// ------------------------------------------------------------------ conceder e revogar

#[tokio::test]
async fn sem_registro_e_nunca_e_conceder_grava_o_termo_o_canal_e_quem() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    let p = ficha(&b, "Caio").await;
    let m = marketing(&b).await;
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Nunca);
    let t = publicar(&b, m.id, "Aceito ofertas.", false).await;
    let r = consentimento::registrar(&b, p, &conceder(m.id, t), &eu)
        .await
        .unwrap();
    assert_eq!(
        (r.acao, r.canal, r.termo_versao, r.usuario_nome.as_str()),
        (Acao::Concede, Canal::Telefone, Some(1), "ana")
    );
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Concedido);
    assert!(EstadoConsentimento::Concedido.autoriza());
    let d = consentimento::da_pessoa(&b, p).await.unwrap();
    assert_eq!(
        d.cartoes.len(),
        1,
        "so' o marketing depende de consentimento"
    );
    assert_eq!(d.cartoes[0].estado, EstadoConsentimento::Concedido);
    assert_eq!(d.cartoes[0].termo.as_ref().unwrap().id, t);
    assert_eq!(d.historico.len(), 1);
    // a linha do tempo da ficha mostra
    let dados: String = sqlx::query_scalar(
        "SELECT dados FROM evento WHERE tipo = 'consentimento.concedido' AND pessoa_id = ?",
    )
    .bind(p)
    .fetch_one(b.pool())
    .await
    .unwrap();
    let dados: serde_json::Value = serde_json::from_str(&dados).unwrap();
    assert_eq!(dados["versao"], 1);
    assert_eq!(dados["canal"], "telefone");
    assert_eq!(dados["finalidade"], "Marketing");
}

#[tokio::test]
async fn conceder_pede_o_termo_vigente_e_nao_repete() {
    let b = banco().await;
    let p = ficha(&b, "Caio").await;
    let m = marketing(&b).await;
    let mut n = conceder(m.id, 1);
    n.termo_id = None;
    let r = consentimento::registrar(&b, p, &n, &Autor::sistema()).await;
    assert_eq!(campo(r), ("termo_id".into(), "geral.obrigatorio"));
    let r = consentimento::registrar(&b, p, &conceder(m.id, 1), &Autor::sistema()).await;
    assert_eq!(conflito(r), "consentimento.sem_termo");
    let t1 = publicar(&b, m.id, "Texto 1", false).await;
    let t2 = publicar(&b, m.id, "Texto 2", false).await;
    // leu a versao 1 para a pessoa, mas a 2 saiu no meio
    let r = consentimento::registrar(&b, p, &conceder(m.id, t1), &Autor::sistema()).await;
    assert_eq!(conflito(r), "consentimento.termo_mudou");
    consentimento::registrar(&b, p, &conceder(m.id, t2), &Autor::sistema())
        .await
        .unwrap();
    let r = consentimento::registrar(&b, p, &conceder(m.id, t2), &Autor::sistema()).await;
    assert_eq!(conflito(r), "consentimento.ja_concedido");
    assert_eq!(contar(&b, "SELECT count(*) FROM consentimento").await, 1);
}

#[tokio::test]
async fn so_canal_da_equipe_e_finalidade_ativa_por_consentimento() {
    let b = banco().await;
    let p = ficha(&b, "Caio").await;
    let m = marketing(&b).await;
    let t = publicar(&b, m.id, "Texto", false).await;
    for canal in [Canal::Formulario, Canal::Integracao] {
        let mut n = conceder(m.id, t);
        n.canal = canal;
        let r = consentimento::registrar(&b, p, &n, &Autor::sistema()).await;
        assert_eq!(campo(r), ("canal".into(), "consentimento.canal_invalido"));
    }
    let atendimento = consentimento::da_instalacao(&b, "atendimento")
        .await
        .unwrap();
    for f in [atendimento, 99_999] {
        let r = consentimento::registrar(&b, p, &revogar(f), &Autor::sistema()).await;
        assert_eq!(
            campo(r),
            ("finalidade_id".into(), "consentimento.finalidade_invalida")
        );
    }
    let r = consentimento::registrar(&b, 99_999, &revogar(m.id), &Autor::sistema()).await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)));
}

#[tokio::test]
async fn revogar_sem_ter_concedido_vale_e_o_estado_e_o_registro_mais_novo() {
    let b = banco().await;
    let p = ficha(&b, "Caio").await;
    let m = marketing(&b).await;
    let t = publicar(&b, m.id, "Texto", false).await;
    let mut sem_motivo = revogar(m.id);
    sem_motivo.motivo = None;
    let r = consentimento::registrar(&b, p, &sem_motivo, &Autor::sistema()).await;
    assert_eq!(campo(r), ("motivo".into(), "geral.obrigatorio"));
    // recusa explicita antes de qualquer aceite
    consentimento::registrar(&b, p, &revogar(m.id), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Revogado);
    assert!(!EstadoConsentimento::Revogado.autoriza());
    let r = consentimento::registrar(&b, p, &revogar(m.id), &Autor::sistema()).await;
    assert_eq!(conflito(r), "consentimento.ja_revogado");
    consentimento::registrar(&b, p, &conceder(m.id, t), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Concedido);
    let r = consentimento::registrar(&b, p, &revogar(m.id), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(r.motivo, Some(MotivoRevogacao::PedidoDoTitular));
    assert_eq!(r.termo_versao, None);
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Revogado);
    // depois de revogar, concede de novo com o mesmo texto
    consentimento::registrar(&b, p, &conceder(m.id, t), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Concedido);
    let h = consentimento::da_pessoa(&b, p).await.unwrap().historico;
    assert_eq!(
        h.iter().map(|r| r.acao).collect::<Vec<_>>(),
        vec![Acao::Concede, Acao::Revoga, Acao::Concede, Acao::Revoga]
    );
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'consentimento.revogado'"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn texto_que_muda_a_finalidade_pede_renovar_e_correcao_nao() {
    let b = banco().await;
    let p = ficha(&b, "Caio").await;
    let m = marketing(&b).await;
    let t1 = publicar(&b, m.id, "Ofertas por e-mail.", false).await;
    consentimento::registrar(&b, p, &conceder(m.id, t1), &Autor::sistema())
        .await
        .unwrap();
    // correcao de texto: o aceite continua valendo
    publicar(&b, m.id, "Ofertas por e-mail!", false).await;
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Concedido);
    // mudou a finalidade: precisa consentir de novo
    let t3 = publicar(&b, m.id, "Ofertas por e-mail e WhatsApp.", true).await;
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Renovar);
    assert!(!EstadoConsentimento::Renovar.autoriza());
    consentimento::registrar(&b, p, &conceder(m.id, t3), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Concedido);
    // depois do aceite da 3, uma correcao nao pede renovar
    publicar(&b, m.id, "Ofertas por e-mail e WhatsApp!", false).await;
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Concedido);
}

#[tokio::test]
async fn o_banco_recusa_mudar_apagar_ou_apontar_termo_de_outra_finalidade() {
    let b = banco().await;
    let p = ficha(&b, "Caio").await;
    let m = marketing(&b).await;
    let t = publicar(&b, m.id, "Texto", false).await;
    let r = consentimento::registrar(&b, p, &conceder(m.id, t), &Autor::sistema())
        .await
        .unwrap();
    let mudar = sqlx::query(
        "UPDATE consentimento SET acao = 'revoga', motivo = 'outro', termo_id = NULL WHERE id = ?",
    )
    .bind(r.id)
    .execute(b.pool())
    .await;
    assert!(mudar
        .unwrap_err()
        .to_string()
        .contains("consentimento_nao_se_altera"));
    let apagar = sqlx::query("DELETE FROM consentimento WHERE id = ?")
        .bind(r.id)
        .execute(b.pool())
        .await;
    assert!(apagar
        .unwrap_err()
        .to_string()
        .contains("consentimento_nao_se_apaga"));
    let f = consentimento::criar_finalidade(
        &b,
        &NovaFinalidade {
            nome: "Pesquisa".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let outra = sqlx::query(
        "INSERT INTO consentimento (pessoa_id, finalidade_id, acao, termo_id, canal, em)
         VALUES (?, ?, 'concede', ?, 'telefone', '2026-01-01T00:00:00Z')",
    )
    .bind(p)
    .bind(f.id)
    .bind(t)
    .execute(b.pool())
    .await;
    assert!(outra
        .unwrap_err()
        .to_string()
        .contains("consentimento_termo_de_outra_finalidade"));
    // conceder sem termo e revogar sem motivo o banco tambem recusa
    for sql in [
        "INSERT INTO consentimento (pessoa_id, finalidade_id, acao, canal, em) VALUES (?1, ?2, 'concede', 'telefone', 'x')",
        "INSERT INTO consentimento (pessoa_id, finalidade_id, acao, canal, em) VALUES (?1, ?2, 'revoga', 'telefone', 'x')",
    ] {
        let r = sqlx::query(sql).bind(p).bind(m.id).execute(b.pool()).await;
        assert!(r.is_err(), "{sql}");
    }
}

#[tokio::test]
async fn ficha_excluida_nao_recebe_registro() {
    let b = banco().await;
    let p = ficha(&b, "Caio").await;
    let m = marketing(&b).await;
    let t = publicar(&b, m.id, "Texto", false).await;
    let rev: i64 = sqlx::query_scalar("SELECT rev FROM pessoa WHERE id = ?")
        .bind(p)
        .fetch_one(b.pool())
        .await
        .unwrap();
    pessoa::excluir(&b, p, rev, &Autor::sistema())
        .await
        .unwrap();
    for n in [conceder(m.id, t), revogar(m.id)] {
        let r = consentimento::registrar(&b, p, &n, &Autor::sistema()).await;
        assert_eq!(conflito(r), "consentimento.ficha_excluida");
    }
    assert_eq!(contar(&b, "SELECT count(*) FROM consentimento").await, 0);
}

#[tokio::test]
async fn a_mescla_nao_leva_o_consentimento_para_a_ficha_que_fica() {
    let b = banco().await;
    let ficou = ficha(&b, "Caio Souza").await;
    let saiu = ficha(&b, "Caio S.").await;
    let m = marketing(&b).await;
    let t = publicar(&b, m.id, "Texto", false).await;
    consentimento::registrar(&b, saiu, &conceder(m.id, t), &Autor::sistema())
        .await
        .unwrap();
    let mut p = PedidoMescla {
        ficou_id: ficou,
        saiu_id: saiu,
        ..Default::default()
    };
    p.hash = mescla::planejar(&b, &p).await.unwrap().hash;
    let id = mescla::mesclar(&b, &p, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    assert_eq!(estado(&b, ficou, m.id).await, EstadoConsentimento::Nunca);
    // o registro fica com quem consentiu, e a absorvida nao recebe registro novo
    assert_eq!(estado(&b, saiu, m.id).await, EstadoConsentimento::Concedido);
    let r = consentimento::registrar(&b, saiu, &revogar(m.id), &Autor::sistema()).await;
    assert_eq!(conflito(r), "consentimento.ficha_excluida");
    // desfazer devolve a ficha com o consentimento dela
    let rev: i64 = sqlx::query_scalar("SELECT rev FROM mescla WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    mescla::desfazer(&b, id, rev, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    assert_eq!(estado(&b, saiu, m.id).await, EstadoConsentimento::Concedido);
    assert_eq!(estado(&b, ficou, m.id).await, EstadoConsentimento::Nunca);
}

#[tokio::test]
async fn quem_vem_da_planilha_nunca_entra_como_consentiu() {
    let b = banco().await;
    let m = marketing(&b).await;
    publicar(&b, m.id, "Texto", false).await;
    let planilha = "Nome;E-mail;Aceita ofertas;Consentimento\nAna;ana@exemplo.com.br;sim;sim\n";
    let p = PedidoImportacao {
        arquivo: "x.csv".into(),
        conteudo: BASE64.encode(planilha.as_bytes()),
        mapa: None,
        campos: None,
    };
    importacao::importar(&b, &p, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    let ana: i64 = sqlx::query_scalar("SELECT id FROM pessoa WHERE nome = 'Ana'")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(estado(&b, ana, m.id).await, EstadoConsentimento::Nunca);
    assert_eq!(contar(&b, "SELECT count(*) FROM consentimento").await, 0);
}

// ------------------------------------------------------------------ pela entrada

/// Um canal ligado que pede o consentimento de marketing.
async fn canal(b: &Banco, tipo: TipoOrigem) -> i64 {
    let c = entrada::criar_origem(
        b,
        &NovaOrigem {
            tipo,
            nome: "Site".into(),
            pede_marketing: true,
            sites: Vec::new(),
        },
        &Autor::sistema(),
        tempo::agora(),
    )
    .await
    .unwrap()
    .origem;
    entrada::alterar_origem(
        b,
        c.id,
        &AlteraOrigem {
            nome: c.nome,
            ativo: true,
            pede_marketing: true,
            sites: Vec::new(),
            rev: c.rev,
        },
        &Autor::sistema(),
        tempo::agora(),
    )
    .await
    .unwrap();
    c.id
}

async fn envio(b: &Banco, origem: i64, telefone: &str, marketing: bool) -> i64 {
    let e = Envio {
        nome: "Bia".into(),
        telefone: telefone.into(),
        marketing,
        ..Default::default()
    };
    entrada::receber(b, origem, "", &e, tempo::agora())
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn entrada_aceita_com_a_caixa_marcada_grava_o_consentimento_do_envio() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    let m = marketing(&b).await;
    let t1 = publicar(&b, m.id, "Texto 1", false).await;
    let site = canal(&b, TipoOrigem::Formulario).await;
    let integracao = canal(&b, TipoOrigem::Webhook).await;
    let com = envio(&b, site, "34999990000", true).await;
    let sem = envio(&b, site, "34999990001", false).await;
    let outro = envio(&b, integracao, "34999990002", true).await;
    // o texto muda (e pede renovar) depois do envio e antes da decisao
    publicar(&b, m.id, "Texto 2", true).await;
    let aceitar = |rev| Aceitar {
        rev,
        abrir_negocio: false,
        ignorar_parecidas: true,
    };
    let a = entrada::aceitar(&b, com, &aceitar(1), &eu).await.unwrap();
    let s = entrada::aceitar(&b, sem, &aceitar(1), &eu).await.unwrap();
    let o = entrada::aceitar(&b, outro, &aceitar(1), &eu).await.unwrap();
    let pa = a.pessoa_id.unwrap();
    let h = consentimento::da_pessoa(&b, pa).await.unwrap().historico;
    assert_eq!(h.len(), 1);
    assert_eq!(
        (h[0].acao, h[0].canal, h[0].termo_versao, h[0].entrada_id),
        (Acao::Concede, Canal::Formulario, Some(1), Some(com))
    );
    assert_eq!(h[0].usuario_nome, "ana");
    // a pessoa viu a versao 1; a 2 mudou a finalidade depois
    assert_eq!(estado(&b, pa, m.id).await, EstadoConsentimento::Renovar);
    let t: i64 = sqlx::query_scalar("SELECT termo_id FROM consentimento WHERE pessoa_id = ?")
        .bind(pa)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(t, t1);
    assert_eq!(
        estado(&b, s.pessoa_id.unwrap(), m.id).await,
        EstadoConsentimento::Nunca
    );
    let h = consentimento::da_pessoa(&b, o.pessoa_id.unwrap())
        .await
        .unwrap()
        .historico;
    assert_eq!(h[0].canal, Canal::Integracao);
}

#[tokio::test]
async fn entrada_juntada_grava_na_ficha_e_o_mesmo_aceite_nao_repete() {
    let b = banco().await;
    let m = marketing(&b).await;
    let t = publicar(&b, m.id, "Texto", false).await;
    let site = canal(&b, TipoOrigem::Formulario).await;
    let p = ficha(&b, "Bia").await;
    consentimento::registrar(&b, p, &conceder(m.id, t), &Autor::sistema())
        .await
        .unwrap();
    let juntar = |rev| Juntar {
        rev,
        pessoa_id: p,
        abrir_negocio: false,
    };
    // mesmo texto ja' aceito: nada novo
    let e1 = envio(&b, site, "34999990000", true).await;
    entrada::juntar(&b, e1, &juntar(1), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(contar(&b, "SELECT count(*) FROM consentimento").await, 1);
    // revogou pelo telefone e depois marcou a caixa de novo no site: vale o novo aceite
    consentimento::registrar(&b, p, &revogar(m.id), &Autor::sistema())
        .await
        .unwrap();
    let e2 = envio(&b, site, "34999990001", true).await;
    chegou_em(&b, e2, 60).await;
    entrada::juntar(&b, e2, &juntar(1), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Concedido);
    let h = consentimento::da_pessoa(&b, p).await.unwrap().historico;
    assert_eq!(h[0].entrada_id, Some(e2));
    assert_eq!(h[0].canal, Canal::Formulario);
}

/// Muda a hora em que o envio chegou (segundos a partir de agora).
async fn chegou_em(b: &Banco, entrada: i64, segundos: i64) {
    sqlx::query("UPDATE entrada SET recebida_em = ? WHERE id = ?")
        .bind(tempo::texto(
            tempo::agora() + time::Duration::seconds(segundos),
        ))
        .bind(entrada)
        .execute(b.pool())
        .await
        .unwrap();
}

async fn mesclar(b: &Banco, ficou: i64, saiu: i64) -> i64 {
    let mut p = PedidoMescla {
        ficou_id: ficou,
        saiu_id: saiu,
        ..Default::default()
    };
    p.hash = mescla::planejar(b, &p).await.unwrap().hash;
    mescla::mesclar(b, &p, &Autor::sistema(), tempo::agora())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_recusa_de_qualquer_ficha_da_pessoa_vale_para_a_que_ficou() {
    let b = banco().await;
    let m = marketing(&b).await;
    let t = publicar(&b, m.id, "Texto", false).await;
    let sistema = Autor::sistema();
    let (a, meio, fim) = (
        ficha(&b, "Caio Souza").await,
        ficha(&b, "Caio S.").await,
        ficha(&b, "Caio").await,
    );
    consentimento::registrar(&b, a, &conceder(m.id, t), &sistema)
        .await
        .unwrap();
    // a do fim consentiu e depois recusou
    for n in [conceder(m.id, t), revogar(m.id)] {
        consentimento::registrar(&b, fim, &n, &sistema)
            .await
            .unwrap();
    }
    mesclar(&b, meio, fim).await;
    let id = mesclar(&b, a, meio).await;
    assert_eq!(estado(&b, a, m.id).await, EstadoConsentimento::Revogado);
    // a ficha mostra a recusa e de onde o estado veio
    let v = consentimento::da_pessoa(&b, a).await.unwrap();
    let cartao = v.cartoes.iter().find(|c| c.finalidade_id == m.id).unwrap();
    assert_eq!(cartao.estado, EstadoConsentimento::Revogado);
    assert_eq!(cartao.ultimo.as_ref().unwrap().acao, Acao::Revoga);
    assert_eq!(v.historico.len(), 3);
    let r = consentimento::registrar(&b, a, &revogar(m.id), &sistema).await;
    assert_eq!(conflito(r), "consentimento.ja_revogado");
    // desfeita a mescla, cada uma responde por si
    mescla::desfazer(&b, id, 1, &sistema, tempo::agora())
        .await
        .unwrap();
    assert_eq!(estado(&b, a, m.id).await, EstadoConsentimento::Concedido);
    assert_eq!(estado(&b, meio, m.id).await, EstadoConsentimento::Revogado);
    // mesclada de novo, o aceite novo, dado depois da recusa, vale
    mesclar(&b, a, meio).await;
    consentimento::registrar(&b, a, &conceder(m.id, t), &sistema)
        .await
        .unwrap();
    assert_eq!(estado(&b, a, m.id).await, EstadoConsentimento::Concedido);
}

#[tokio::test]
async fn a_que_saiu_recusou_e_voltou_a_consentir_nao_traz_recusa() {
    let b = banco().await;
    let m = marketing(&b).await;
    let t = publicar(&b, m.id, "Texto", false).await;
    let (a, s) = (ficha(&b, "Caio Souza").await, ficha(&b, "Caio S.").await);
    consentimento::registrar(&b, a, &conceder(m.id, t), &Autor::sistema())
        .await
        .unwrap();
    for n in [revogar(m.id), conceder(m.id, t)] {
        consentimento::registrar(&b, s, &n, &Autor::sistema())
            .await
            .unwrap();
    }
    mesclar(&b, a, s).await;
    assert_eq!(estado(&b, a, m.id).await, EstadoConsentimento::Concedido);
}

#[tokio::test]
async fn o_envio_de_antes_da_recusa_nao_consente_de_novo() {
    let b = banco().await;
    let m = marketing(&b).await;
    let t = publicar(&b, m.id, "Texto", false).await;
    let site = canal(&b, TipoOrigem::Formulario).await;
    let sistema = Autor::sistema();
    let juntar = |pessoa_id| Juntar {
        rev: 1,
        pessoa_id,
        abrir_negocio: false,
    };
    // chegou antes, ou no mesmo segundo, da recusa registrada na ficha
    for segundos in [-3600, 0] {
        let p = ficha(&b, "Bia").await;
        let e = envio(&b, site, "34999990000", true).await;
        consentimento::registrar(&b, p, &revogar(m.id), &sistema)
            .await
            .unwrap();
        let recusa: String = sqlx::query_scalar("SELECT max(em) FROM consentimento")
            .fetch_one(b.pool())
            .await
            .unwrap();
        sqlx::query("UPDATE entrada SET recebida_em = ? WHERE id = ?")
            .bind(tempo::texto(
                tempo::ler(&recusa).unwrap() + time::Duration::seconds(segundos),
            ))
            .bind(e)
            .execute(b.pool())
            .await
            .unwrap();
        entrada::juntar(&b, e, &juntar(p), &sistema).await.unwrap();
        assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Revogado);
    }
    // a recusa foi na outra ficha da mesma pessoa
    let (a, s) = (ficha(&b, "Caio Souza").await, ficha(&b, "Caio S.").await);
    let e = envio(&b, site, "34999990003", true).await;
    chegou_em(&b, e, -3600).await;
    consentimento::registrar(&b, s, &revogar(m.id), &sistema)
        .await
        .unwrap();
    mesclar(&b, a, s).await;
    entrada::juntar(&b, e, &juntar(a), &sistema).await.unwrap();
    assert_eq!(estado(&b, a, m.id).await, EstadoConsentimento::Revogado);
    // e nenhum aceite entrou no historico: so' as 3 recusas
    assert_eq!(contar(&b, "SELECT count(*) FROM consentimento").await, 3);
    // o que a versao anterior ja' tinha gravado por cima da recusa tambem nao vale
    sqlx::query(
        "INSERT INTO consentimento (pessoa_id, finalidade_id, acao, termo_id, canal, entrada_id, em)
         VALUES (?, ?, 'concede', ?, 'formulario', ?, ?)",
    )
    .bind(a)
    .bind(m.id)
    .bind(t)
    .bind(e)
    .bind(tempo::agora_texto())
    .execute(b.pool())
    .await
    .unwrap();
    assert_eq!(estado(&b, a, m.id).await, EstadoConsentimento::Revogado);
}

#[tokio::test]
async fn o_envio_velho_nao_troca_o_aceite_mais_novo_por_um_texto_antigo() {
    let b = banco().await;
    let m = marketing(&b).await;
    publicar(&b, m.id, "Texto 1", false).await;
    let site = canal(&b, TipoOrigem::Formulario).await;
    let p = ficha(&b, "Bia").await;
    let e = envio(&b, site, "34999990000", true).await;
    chegou_em(&b, e, -3600).await;
    let t2 = publicar(&b, m.id, "Texto 2", true).await;
    consentimento::registrar(&b, p, &conceder(m.id, t2), &Autor::sistema())
        .await
        .unwrap();
    let j = Juntar {
        rev: 1,
        pessoa_id: p,
        abrir_negocio: false,
    };
    entrada::juntar(&b, e, &j, &Autor::sistema()).await.unwrap();
    assert_eq!(estado(&b, p, m.id).await, EstadoConsentimento::Concedido);
}

#[tokio::test]
async fn entrada_descartada_nao_grava_consentimento() {
    let b = banco().await;
    let m = marketing(&b).await;
    publicar(&b, m.id, "Texto", false).await;
    let site = canal(&b, TipoOrigem::Formulario).await;
    let e = envio(&b, site, "34999990000", true).await;
    entrada::descartar(
        &b,
        e,
        &crm360_tipos::entrada::Descartar {
            rev: 1,
            motivo: crm360_tipos::entrada::MotivoDescarte::Spam,
            texto: String::new(),
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!(contar(&b, "SELECT count(*) FROM consentimento").await, 0);
}

// ------------------------------------------------------------------ migracao

/// O banco da versao anterior (textos no canal e na entrada) passa os textos para a finalidade Marketing, o canal
/// passa a pedir o consentimento e quem ja' aceitou ganha o registro.
#[tokio::test]
async fn a_migracao_leva_os_textos_dos_canais_para_o_marketing() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&pool)
        .await
        .unwrap();
    let pasta = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let migracoes = sqlx::migrate::Migrator::new(pasta).await.unwrap();
    migracoes.run_to(8, &pool).await.unwrap();
    for sql in [
        "INSERT INTO usuario (id, login, nome, perfil, senha_hash, criado_em, atualizado_em)
         VALUES (1, 'ana', 'Ana', 'vendedor', 'x', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO pessoa (id, tipo, nome, nome_busca, criado_em, atualizado_em)
         VALUES (1, 'pf', 'Bia', 'bia', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO origem_entrada (id, tipo, nome, chave, texto_termo, versao_termo, criado_em, atualizado_em)
         VALUES (1, 'formulario', 'Site', 'a', 'Texto novo', 2, '2026-01-01T00:00:00Z', '2026-03-01T00:00:00Z'),
                (2, 'webhook', 'Loja', 'b', '', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO entrada (id, origem_id, recebida_em, nome, marketing, versao_termo, texto_termo, estado, pessoa_id,
                              decidida_em, decidida_por)
         VALUES (1, 1, '2026-02-01T00:00:00Z', 'Bia', 1, 1, 'Texto velho', 'aceita', 1, '2026-02-02T00:00:00Z', 1),
                (2, 1, '2026-03-05T00:00:00Z', 'Caio', 1, 2, 'Texto novo', 'nova', NULL, NULL, NULL),
                (3, 1, '2026-03-06T00:00:00Z', 'Davi', 0, 0, '', 'nova', NULL, NULL, NULL)",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&pool).await.unwrap();
    }
    migracoes.run(&pool).await.unwrap();
    let termos: Vec<(i64, String)> = sqlx::query_as(
        "SELECT t.versao, t.texto FROM termo t JOIN finalidade f ON f.id = t.finalidade_id
         WHERE f.sistema = 'marketing' ORDER BY t.versao",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        termos,
        vec![
            (1, "Texto velho".to_string()),
            (2, "Texto novo".to_string())
        ]
    );
    let pede: Vec<i64> =
        sqlx::query_scalar("SELECT pede_marketing FROM origem_entrada ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(pede, vec![1, 0]);
    let entradas: Vec<(i64, Option<i64>)> = sqlx::query_as(
        "SELECT e.marketing, t.versao FROM entrada e LEFT JOIN termo t ON t.id = e.termo_id ORDER BY e.id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(entradas, vec![(1, Some(1)), (1, Some(2)), (0, None)]);
    let c: (i64, String, String, i64, Option<i64>, String) = sqlx::query_as(
        "SELECT c.pessoa_id, c.acao, c.canal, t.versao, c.usuario_id, c.em
         FROM consentimento c JOIN termo t ON t.id = c.termo_id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        c,
        (
            1,
            "concede".into(),
            "formulario".into(),
            1,
            Some(1),
            "2026-02-02T00:00:00Z".into()
        )
    );
    // as colunas antigas sairam
    for (tabela, coluna) in [
        ("origem_entrada", "texto_termo"),
        ("origem_entrada", "versao_termo"),
        ("entrada", "texto_termo"),
        ("entrada", "versao_termo"),
    ] {
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM pragma_table_info('{tabela}') WHERE name = '{coluna}'"
        )))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(n, 0, "{tabela}.{coluna}");
    }
    let fk: Vec<(String,)> = sqlx::query_as("SELECT \"table\" FROM pragma_foreign_key_check")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(fk.is_empty(), "{fk:?}");
}
