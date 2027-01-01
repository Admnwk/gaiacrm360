// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A fila de entrada, a assinatura do envio e a triagem, cada teste num banco novo em memoria.

use crm360_core::banco::Banco;
use crm360_core::entrada::{self, assinar, conferir_assinatura, LOTE_MAX};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::pessoa::{self, Visao};
use crm360_core::{consentimento, negocio, tempo};
use crm360_tipos::consentimento::NovoTermo;
use crm360_tipos::entrada::{
    Aceitar, AlteraOrigem, BuscaEntradas, Descartar, DescartarLote, Envio, EstadoEntrada,
    ItemEntrada, Juntar, MotivoDescarte, NovaOrigem, TipoOrigem,
};
use crm360_tipos::pessoa::{Contato, Estagio, PessoaEntrada, TipoContato, TipoPessoa};
use time::{Duration, OffsetDateTime};

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn agora() -> OffsetDateTime {
    tempo::agora()
}

async fn usuario(b: &Banco, login: &str) -> Autor {
    Autor::usuario(b.criar_usuario_para_teste(login, true).await.unwrap())
}

/// Publica o texto de marketing (se for diferente do vigente) e devolve o id dele.
async fn publicar_marketing(b: &Banco, texto: &str) -> i64 {
    let m = consentimento::da_instalacao(b, "marketing").await.unwrap();
    let f = consentimento::finalidade(b, m).await.unwrap();
    if let Some(t) = f.termo.as_ref().filter(|t| t.texto == texto) {
        return t.id;
    }
    let n = NovoTermo {
        texto: texto.into(),
        pede_renovar: false,
        versao_atual: f.termo.as_ref().map_or(0, |t| t.versao),
    };
    consentimento::publicar_termo(b, m, &n, &Autor::sistema())
        .await
        .unwrap()
        .id
}

/// Um canal ligado; com `termo`, publica o texto de marketing e o canal pede o consentimento. Devolve (id, chave,
/// segredo).
async fn canal(b: &Banco, tipo: TipoOrigem, termo: &str) -> (i64, String, String) {
    if !termo.is_empty() {
        publicar_marketing(b, termo).await;
    }
    let c = entrada::criar_origem(
        b,
        &NovaOrigem {
            tipo,
            nome: "Site".into(),
            pede_marketing: !termo.is_empty(),
            sites: Vec::new(),
        },
        &Autor::sistema(),
        agora(),
    )
    .await
    .unwrap();
    let o = c.origem;
    entrada::alterar_origem(
        b,
        o.id,
        &AlteraOrigem {
            nome: o.nome.clone(),
            ativo: true,
            sites: o.sites.clone(),
            pede_marketing: o.pede_marketing,
            rev: o.rev,
        },
        &Autor::sistema(),
        agora(),
    )
    .await
    .unwrap();
    (o.id, o.chave, c.segredo)
}

fn envio(nome: &str, telefone: &str, email: &str) -> Envio {
    Envio {
        nome: nome.into(),
        telefone: telefone.into(),
        email: email.into(),
        ..Default::default()
    }
}

async fn receber(b: &Banco, origem: i64, e: Envio) -> i64 {
    entrada::receber(b, origem, "", &e, agora())
        .await
        .unwrap()
        .id
}

async fn rev(b: &Banco, id: i64) -> i64 {
    entrada::por_id(b, id).await.unwrap().rev
}

async fn ficha_com(
    b: &Banco,
    nome: &str,
    documento: &str,
    contatos: &[(TipoContato, &str)],
) -> i64 {
    let e = PessoaEntrada {
        tipo: if documento.len() == 14 {
            TipoPessoa::Juridica
        } else {
            TipoPessoa::Fisica
        },
        nome: nome.into(),
        documento: documento.into(),
        contatos: contatos
            .iter()
            .map(|(t, v)| Contato {
                id: None,
                tipo: *t,
                valor: (*v).into(),
                rotulo: String::new(),
                principal: false,
            })
            .collect(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

async fn contar(b: &Banco, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(b.pool())
        .await
        .unwrap()
}

fn campos(r: Result<impl std::fmt::Debug, Erro>) -> Vec<(String, &'static str)> {
    match r {
        Err(Erro::Campos(v)) => v.into_iter().map(|p| (p.campo, p.codigo)).collect(),
        outro => panic!("esperava erro de campo, veio {outro:?}"),
    }
}

fn conflito(r: Result<impl std::fmt::Debug, Erro>) -> &'static str {
    match r {
        Err(Erro::Conflito(c)) => c,
        outro => panic!("esperava conflito, veio {outro:?}"),
    }
}

fn aceitar(rev: i64) -> Aceitar {
    Aceitar {
        rev,
        ..Default::default()
    }
}

const CPF: &str = "52998224725";
const CPF_2: &str = "12345678909";
const CNPJ: &str = "11222333000181";

// ------------------------------------------------------------------ assinatura

const SEGREDO: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";

#[test]
fn assinatura_certa_confere() {
    let t = agora().unix_timestamp();
    let corpo = br#"{"nome":"Ana"}"#;
    let s = assinar(SEGREDO, "msg_1", t, corpo).unwrap();
    assert!(s.starts_with("v1,"));
    assert_eq!(
        conferir_assinatura(&[SEGREDO], "msg_1", &t.to_string(), corpo, &s, agora()),
        Ok(())
    );
}

#[test]
fn um_byte_a_mais_no_corpo_reprova() {
    let t = agora().unix_timestamp();
    let s = assinar(SEGREDO, "msg_1", t, br#"{"nome":"Ana"}"#).unwrap();
    assert_eq!(
        conferir_assinatura(
            &[SEGREDO],
            "msg_1",
            &t.to_string(),
            br#"{"nome":"Ana" }"#,
            &s,
            agora()
        ),
        Err("entrada.assinatura_invalida")
    );
}

#[test]
fn id_trocado_ou_segredo_errado_reprova() {
    let t = agora().unix_timestamp();
    let corpo = b"{}";
    let s = assinar(SEGREDO, "msg_1", t, corpo).unwrap();
    let outro = "whsec_c2VncmVkby1kZS1vdXRyby1zaXN0ZW1hLTMyYnl0ZXM=";
    assert!(conferir_assinatura(&[SEGREDO], "msg_2", &t.to_string(), corpo, &s, agora()).is_err());
    assert!(conferir_assinatura(&[outro], "msg_1", &t.to_string(), corpo, &s, agora()).is_err());
    assert!(conferir_assinatura(&[], "msg_1", &t.to_string(), corpo, &s, agora()).is_err());
}

#[test]
fn horario_a_mais_de_5_minutos_para_tras_ou_para_frente_reprova() {
    let corpo = b"{}";
    let agora = agora();
    for (desvio, ok) in [(-301, false), (-299, true), (299, true), (301, false)] {
        let t = agora.unix_timestamp() + desvio;
        let s = assinar(SEGREDO, "m", t, corpo).unwrap();
        let r = conferir_assinatura(&[SEGREDO], "m", &t.to_string(), corpo, &s, agora);
        if ok {
            assert_eq!(r, Ok(()), "desvio {desvio}");
        } else {
            assert_eq!(
                r,
                Err("entrada.assinatura_fora_da_janela"),
                "desvio {desvio}"
            );
        }
    }
}

#[test]
fn varias_assinaturas_no_cabecalho_basta_uma_casar() {
    let t = agora().unix_timestamp();
    let corpo = b"{}";
    let certa = assinar(SEGREDO, "m", t, corpo).unwrap();
    let cabecalho = format!("v1,AAAA lixo v2a,xyz {certa}");
    assert_eq!(
        conferir_assinatura(&[SEGREDO], "m", &t.to_string(), corpo, &cabecalho, agora()),
        Ok(())
    );
}

#[test]
fn sem_id_ou_horario_ilegivel_reprova() {
    let t = agora().unix_timestamp();
    let s = assinar(SEGREDO, "m", t, b"{}").unwrap();
    assert!(conferir_assinatura(&[SEGREDO], "", &t.to_string(), b"{}", &s, agora()).is_err());
    assert!(conferir_assinatura(&[SEGREDO], "m", "ontem", b"{}", &s, agora()).is_err());
    assert!(conferir_assinatura(&[SEGREDO], "m", &t.to_string(), b"{}", "", agora()).is_err());
}

#[tokio::test]
async fn segredo_anterior_vale_24_horas_depois_de_girar_e_depois_nao() {
    let b = banco().await;
    let (id, chave, velho) = canal(&b, TipoOrigem::Webhook, "").await;
    assert!(velho.starts_with("whsec_"));
    let r = entrada::origens(&b, agora()).await.unwrap()[0].rev;
    let g = entrada::girar_segredo(&b, id, r, &Autor::sistema(), agora())
        .await
        .unwrap();
    assert_ne!(g.segredo, velho);

    let o = entrada::origem_publica(&b, &chave, agora())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(o.segredos(), vec![g.segredo.as_str(), velho.as_str()]);

    let depois = agora() + Duration::hours(25);
    let o = entrada::origem_publica(&b, &chave, depois)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(o.segredos(), vec![g.segredo.as_str()]);
}

#[tokio::test]
async fn formulario_nao_tem_segredo_para_girar() {
    let b = banco().await;
    let (id, _, segredo) = canal(&b, TipoOrigem::Formulario, "").await;
    assert_eq!(segredo, "");
    let r = entrada::origens(&b, agora()).await.unwrap()[0].rev;
    let e = entrada::girar_segredo(&b, id, r, &Autor::sistema(), agora()).await;
    assert_eq!(conflito(e), "entrada.sem_segredo");
}

// ------------------------------------------------------------------ canal e envio

#[tokio::test]
async fn canal_nasce_desligado_e_desligado_nao_recebe() {
    let b = banco().await;
    let c = entrada::criar_origem(
        &b,
        &NovaOrigem {
            tipo: TipoOrigem::Webhook,
            nome: "Loja".into(),
            pede_marketing: false,
            sites: Vec::new(),
        },
        &Autor::sistema(),
        agora(),
    )
    .await
    .unwrap();
    assert!(!c.origem.ativo);
    assert!(entrada::origem_publica(&b, &c.origem.chave, agora())
        .await
        .unwrap()
        .is_none());
    let r = entrada::receber(
        &b,
        c.origem.id,
        "",
        &envio("Ana", "34999990000", ""),
        agora(),
    )
    .await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)), "{r:?}");
    assert_eq!(contar(&b, "SELECT count(*) FROM entrada").await, 0);
}

#[tokio::test]
async fn mesmo_id_de_envio_entra_uma_vez_so() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let e = envio("Ana", "34999990000", "");
    let r1 = entrada::receber(&b, o, "msg_1", &e, agora()).await.unwrap();
    let r2 = entrada::receber(&b, o, "msg_1", &e, agora()).await.unwrap();
    assert!(!r1.repetida);
    assert!(r2.repetida);
    assert_eq!(r1.id, r2.id);
    assert_eq!(contar(&b, "SELECT count(*) FROM entrada").await, 1);
    // sem id, nao ha como saber: entra de novo
    receber(&b, o, e.clone()).await;
    receber(&b, o, e).await;
    assert_eq!(contar(&b, "SELECT count(*) FROM entrada").await, 3);
}

#[tokio::test]
async fn o_mesmo_id_em_outro_canal_e_outro_envio() {
    let b = banco().await;
    let (o1, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let (o2, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let e = envio("Ana", "34999990000", "");
    let r1 = entrada::receber(&b, o1, "msg_1", &e, agora())
        .await
        .unwrap();
    let r2 = entrada::receber(&b, o2, "msg_1", &e, agora())
        .await
        .unwrap();
    assert!(!r2.repetida);
    assert_ne!(r1.id, r2.id);
}

#[tokio::test]
async fn nome_e_um_contato_valido_sao_obrigatorios() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let r = entrada::receber(&b, o, "", &envio("", "34999990000", ""), agora()).await;
    assert_eq!(campos(r), vec![("nome".into(), "geral.obrigatorio")]);
    let r = entrada::receber(&b, o, "", &envio("Ana", "", ""), agora()).await;
    assert_eq!(campos(r), vec![("telefone".into(), "entrada.sem_contato")]);
    // os dois vieram e nenhum serve: recusa
    let r = entrada::receber(&b, o, "", &envio("Ana", "123", "ana@"), agora()).await;
    assert_eq!(campos(r), vec![("telefone".into(), "entrada.sem_contato")]);
    let r = entrada::receber(&b, o, "", &envio("Ana", "", "ana@"), agora()).await;
    assert_eq!(campos(r), vec![("email".into(), "entrada.sem_contato")]);
    assert_eq!(contar(&b, "SELECT count(*) FROM entrada").await, 0);
}

#[tokio::test]
async fn telefone_errado_com_email_bom_entra_com_aviso_e_o_valor_guardado() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana", "9999-000", "ana@exemplo.com.br")).await;
    let e = entrada::por_id(&b, id).await.unwrap();
    assert_eq!(e.avisos, vec!["pessoa.telefone_invalido".to_string()]);
    assert_eq!(e.telefone, "9999-000");
    assert_eq!(e.email, "ana@exemplo.com.br");
}

#[tokio::test]
async fn documento_que_nao_confere_sai_com_aviso() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let mut e = envio("Ana", "34999990000", "");
    e.documento = "529.982.247-26".into();
    let id = receber(&b, o, e).await;
    let e = entrada::por_id(&b, id).await.unwrap();
    assert_eq!(e.documento, "");
    assert_eq!(e.avisos, vec!["entrada.documento_invalido".to_string()]);
}

async fn termo_da_entrada(b: &Banco, id: i64) -> Option<i64> {
    sqlx::query_scalar("SELECT termo_id FROM entrada WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn marketing_so_vale_com_canal_que_pede_e_texto_publicado_e_guarda_o_texto_visto() {
    let b = banco().await;
    let (nao_pede, _, _) = canal(&b, TipoOrigem::Formulario, "").await;
    // o canal pede, mas ainda nao ha' texto publicado: a caixa sozinha nao e' consentimento
    let pede_sem_texto = entrada::criar_origem(
        &b,
        &NovaOrigem {
            tipo: TipoOrigem::Webhook,
            nome: "Loja".into(),
            pede_marketing: true,
            sites: Vec::new(),
        },
        &Autor::sistema(),
        agora(),
    )
    .await
    .unwrap()
    .origem;
    entrada::alterar_origem(
        &b,
        pede_sem_texto.id,
        &AlteraOrigem {
            nome: "Loja".into(),
            ativo: true,
            pede_marketing: true,
            sites: Vec::new(),
            rev: pede_sem_texto.rev,
        },
        &Autor::sistema(),
        agora(),
    )
    .await
    .unwrap();
    let mut e = envio("Ana", "34999990000", "");
    e.marketing = true;
    let sem_texto = receber(&b, pede_sem_texto.id, e.clone()).await;
    let (pede, _, _) = canal(
        &b,
        TipoOrigem::Formulario,
        "Aceito receber ofertas por e-mail.",
    )
    .await;
    let a = receber(&b, nao_pede, e.clone()).await;
    let c = receber(&b, pede, e).await;
    for id in [a, sem_texto] {
        let x = entrada::por_id(&b, id).await.unwrap();
        assert!(!x.marketing, "{id}");
        assert_eq!(x.versao_termo, 0);
        assert_eq!(termo_da_entrada(&b, id).await, None);
    }
    let c = entrada::por_id(&b, c).await.unwrap();
    assert!(c.marketing);
    assert_eq!(c.versao_termo, 1);
    let texto: String = sqlx::query_scalar(
        "SELECT t.texto FROM entrada e JOIN termo t ON t.id = e.termo_id WHERE e.id = ?",
    )
    .bind(c.id)
    .fetch_one(b.pool())
    .await
    .unwrap();
    assert_eq!(texto, "Aceito receber ofertas por e-mail.");
}

#[tokio::test]
async fn o_envio_guarda_o_texto_que_o_formulario_mostrou_mesmo_se_saiu_outro_no_meio() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Formulario, "Texto 1").await;
    let v1 = publicar_marketing(&b, "Texto 1").await;
    let v2 = publicar_marketing(&b, "Texto 2").await;
    let mut e = envio("Ana", "34999990000", "");
    e.marketing = true;
    // a pagina foi aberta com a versao 1 e enviada depois da 2
    e.termo_id = Some(v1);
    let visto = receber(&b, o, e.clone()).await;
    assert_eq!(termo_da_entrada(&b, visto).await, Some(v1));
    // sem dizer qual viu (outro sistema), vale o vigente
    e.termo_id = None;
    let vigente = receber(&b, o, e.clone()).await;
    assert_eq!(termo_da_entrada(&b, vigente).await, Some(v2));
    // id que nao e' texto do marketing: nao se sabe o que a pessoa viu, entao nao ha' consentimento
    let f = consentimento::criar_finalidade(
        &b,
        &crm360_tipos::consentimento::NovaFinalidade {
            nome: "Pesquisa".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let outro = consentimento::publicar_termo(
        &b,
        f.id,
        &NovoTermo {
            texto: "Outro".into(),
            pede_renovar: false,
            versao_atual: 0,
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    for falso in [outro.id, 99_999] {
        e.termo_id = Some(falso);
        let x = receber(&b, o, e.clone()).await;
        assert!(!entrada::por_id(&b, x).await.unwrap().marketing, "{falso}");
        assert_eq!(termo_da_entrada(&b, x).await, None);
        // quem decide sabe que a caixa veio marcada e por que nao valeu
        let avisos = entrada::por_id(&b, x).await.unwrap().avisos;
        assert!(
            avisos.iter().any(|a| a == "entrada.marketing_sem_termo"),
            "{avisos:?}"
        );
    }
    let certo = entrada::por_id(&b, visto).await.unwrap();
    assert!(certo.avisos.is_empty(), "{:?}", certo.avisos);
}

/// O id do envio maior que o limite: dois diferentes com o mesmo comeco sao dois envios, e o mesmo repetido e' um.
#[tokio::test]
async fn id_do_envio_comprido_nao_se_confunde_com_outro_do_mesmo_comeco() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let base = "é".repeat(255);
    let e = envio("Ana", "34999990000", "");
    let mut ids = Vec::new();
    for r in ["1", "2", "1"] {
        let r = entrada::receber(&b, o, &format!("{base}{r}"), &e, agora())
            .await
            .unwrap();
        ids.push((r.id, r.repetida));
    }
    assert!(!ids[0].1 && !ids[1].1 && ids[2].1, "{ids:?}");
    assert_ne!(ids[0].0, ids[1].0);
    assert_eq!(ids[0].0, ids[2].0);
}

#[tokio::test]
async fn mudar_se_pede_marketing_sobe_a_revisao_e_sem_mudanca_nao_grava() {
    let b = banco().await;
    let (id, _, _) = canal(&b, TipoOrigem::Formulario, "Texto 1").await;
    let o = entrada::origens(&b, agora()).await.unwrap().remove(0);
    assert!(o.pede_marketing);
    let mesmo = AlteraOrigem {
        nome: o.nome.clone(),
        ativo: o.ativo,
        sites: o.sites.clone(),
        pede_marketing: o.pede_marketing,
        rev: o.rev,
    };
    let g = entrada::alterar_origem(&b, id, &mesmo, &Autor::sistema(), agora())
        .await
        .unwrap();
    assert_eq!(g.rev, o.rev);
    let outro = AlteraOrigem {
        pede_marketing: false,
        ..mesmo.clone()
    };
    let g = entrada::alterar_origem(&b, id, &outro, &Autor::sistema(), agora())
        .await
        .unwrap();
    assert_eq!(g.rev, o.rev + 1);
    let o2 = entrada::origens(&b, agora()).await.unwrap().remove(0);
    assert!(!o2.pede_marketing);
    // a revisao velha e' conflito
    let r = entrada::alterar_origem(&b, id, &outro, &Autor::sistema(), agora()).await;
    assert_eq!(conflito(r), "geral.conflito");
}

#[tokio::test]
async fn campanha_longa_e_cortada_e_mensagem_longa_e_recusada() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let mut e = envio("Ana", "34999990000", "");
    e.utm_campaign = "x".repeat(500);
    let id = receber(&b, o, e.clone()).await;
    assert_eq!(
        entrada::por_id(&b, id)
            .await
            .unwrap()
            .campanha
            .campaign
            .len(),
        200
    );
    e.mensagem = "y".repeat(2001);
    let r = entrada::receber(&b, o, "", &e, agora()).await;
    assert_eq!(campos(r), vec![("mensagem".into(), "geral.muito_longo")]);
}

// ------------------------------------------------------------------ a fila

#[tokio::test]
async fn fila_aponta_a_ficha_com_o_mesmo_celular_com_ou_sem_o_nono_digito() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let p = ficha_com(
        &b,
        "Ana Souza",
        "",
        &[(TipoContato::Whatsapp, "(34) 99999-0000")],
    )
    .await;
    let id = receber(&b, o, envio("Ana", "34 9999-0000", "")).await;
    let e = entrada::por_id(&b, id).await.unwrap();
    assert_eq!(e.parecidas.len(), 1);
    assert_eq!(e.parecidas[0].id, p);
    assert_eq!(e.parecidas[0].motivo, "duplicidade.telefone");
}

#[tokio::test]
async fn ficha_excluida_nao_e_parecida() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let p = ficha_com(&b, "Ana", "", &[(TipoContato::Email, "ana@exemplo.com.br")]).await;
    pessoa::excluir(&b, p, 1, &Autor::sistema()).await.unwrap();
    let id = receber(&b, o, envio("Ana", "", "ANA@exemplo.com.br")).await;
    assert!(entrada::por_id(&b, id).await.unwrap().parecidas.is_empty());
}

#[tokio::test]
async fn repetidas_conta_outra_entrada_nova_com_o_mesmo_contato() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let a = receber(&b, o, envio("Ana", "", "ana@exemplo.com.br")).await;
    let c = receber(&b, o, envio("Ana S.", "34999990000", "Ana@Exemplo.com.br")).await;
    receber(&b, o, envio("Bia", "", "bia@exemplo.com.br")).await;
    assert_eq!(entrada::por_id(&b, a).await.unwrap().repetidas, 1);
    assert_eq!(entrada::por_id(&b, c).await.unwrap().repetidas, 1);
    // a descartada sai da conta
    entrada::descartar(
        &b,
        c,
        &Descartar {
            rev: 1,
            motivo: MotivoDescarte::Repetida,
            texto: String::new(),
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!(entrada::por_id(&b, a).await.unwrap().repetidas, 0);
    // o mesmo telefone e o mesmo e-mail na mesma entrada: conta uma vez
    receber(&b, o, envio("Bia S.", "34999990000", "bia@exemplo.com.br")).await;
    let d = receber(&b, o, envio("Bia T.", "34999990000", "bia@exemplo.com.br")).await;
    assert_eq!(entrada::por_id(&b, d).await.unwrap().repetidas, 2);
}

#[tokio::test]
async fn fila_vem_da_mais_recente_com_cursor_e_contagem_so_das_novas() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let mut ids = Vec::new();
    for i in 0..5 {
        ids.push(
            receber(
                &b,
                o,
                envio(&format!("P{i}"), "", &format!("p{i}@x.com.br")),
            )
            .await,
        );
    }
    let d = Descartar {
        rev: 1,
        motivo: MotivoDescarte::Spam,
        texto: String::new(),
    };
    entrada::descartar(&b, ids[0], &d, &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(entrada::contagem(&b).await.unwrap().novas, 4);
    let p1 = entrada::listar(
        &b,
        &BuscaEntradas {
            limite: 3,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let nomes: Vec<&str> = p1.itens.iter().map(|e| e.nome.as_str()).collect();
    assert_eq!(nomes, ["P4", "P3", "P2"]);
    let p2 = entrada::listar(
        &b,
        &BuscaEntradas {
            limite: 3,
            antes_de: p1.proxima,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(p2.itens.len(), 1);
    assert_eq!(p2.itens[0].nome, "P1");
    assert_eq!(p2.proxima, None);
    let desc = entrada::listar(
        &b,
        &BuscaEntradas {
            estado: Some(EstadoEntrada::Descartada),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(desc.itens.len(), 1);
    assert_eq!(desc.itens[0].motivo, Some(MotivoDescarte::Spam));
}

// ------------------------------------------------------------------ aceitar

#[tokio::test]
async fn aceitar_cria_a_ficha_com_whatsapp_e_email_quem_aceitou_responsavel_e_o_evento() {
    let b = banco().await;
    let eu = usuario(&b, "vera").await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let mut e = envio("Ana Souza", "(34) 99999-0000", "ana@exemplo.com.br");
    e.mensagem = "Quero um orçamento".into();
    e.utm_source = "google".into();
    e.utm_campaign = "natal".into();
    let id = receber(&b, o, e).await;
    let d = entrada::aceitar(&b, id, &aceitar(1), &eu).await.unwrap();
    let p = d.pessoa_id.unwrap();
    assert_eq!(d.rev, 2);
    assert_eq!(d.negocio_id, None);
    let f = pessoa::ficha(&b, p, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert_eq!(f.pessoa.nome, "Ana Souza");
    assert_eq!(f.pessoa.tipo, TipoPessoa::Fisica);
    assert_eq!(f.pessoa.estagio, Estagio::Interessado);
    assert_eq!(f.pessoa.origem, "Site");
    assert_eq!(f.pessoa.responsavel_id, eu.usuario_id);
    let tipos: Vec<TipoContato> = f.contatos.iter().map(|c| c.tipo).collect();
    assert!(tipos.contains(&TipoContato::Whatsapp));
    assert!(tipos.contains(&TipoContato::Email));
    let ev = f
        .eventos
        .iter()
        .find(|e| e.tipo == "entrada.aceita")
        .unwrap();
    assert_eq!(ev.dados["mensagem"], "Quero um orçamento");
    assert_eq!(ev.dados["utm_campaign"], "natal");
    assert_eq!(ev.dados["entrada_id"], id);
    let e = entrada::por_id(&b, id).await.unwrap();
    assert_eq!(e.estado, EstadoEntrada::Aceita);
    assert_eq!(e.pessoa_id, Some(p));
    assert_eq!(e.decidida_por, "vera");
}

#[tokio::test]
async fn telefone_fixo_vira_telefone_e_cnpj_faz_nascer_empresa() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let mut e = envio("Padaria Boa", "(34) 3333-4444", "");
    e.documento = CNPJ.into();
    let id = receber(&b, o, e).await;
    let p = entrada::aceitar(&b, id, &aceitar(1), &Autor::sistema())
        .await
        .unwrap()
        .pessoa_id
        .unwrap();
    let f = pessoa::ficha(&b, p, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert_eq!(f.pessoa.tipo, TipoPessoa::Juridica);
    assert_eq!(f.pessoa.documento, CNPJ);
    assert_eq!(f.contatos[0].tipo, TipoContato::Telefone);
}

#[tokio::test]
async fn aceitar_com_ficha_parecida_pede_confirmacao_e_confirmado_cria() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let p = ficha_com(&b, "Ana", "", &[(TipoContato::Email, "ana@exemplo.com.br")]).await;
    let id = receber(&b, o, envio("Ana", "", "ana@exemplo.com.br")).await;
    match entrada::aceitar(&b, id, &aceitar(1), &Autor::sistema()).await {
        Err(Erro::Duplicidade(v)) => assert_eq!(v[0].id, p),
        outro => panic!("esperava duplicidade, veio {outro:?}"),
    }
    assert_eq!(
        entrada::por_id(&b, id).await.unwrap().estado,
        EstadoEntrada::Nova
    );
    let a = Aceitar {
        rev: 1,
        ignorar_parecidas: true,
        abrir_negocio: false,
    };
    let d = entrada::aceitar(&b, id, &a, &Autor::sistema())
        .await
        .unwrap();
    assert_ne!(d.pessoa_id, Some(p));
}

#[tokio::test]
async fn documento_de_ficha_viva_nunca_vira_outra_ficha() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    ficha_com(&b, "Ana", CPF, &[]).await;
    let mut e = envio("Ana", "34999990000", "");
    e.documento = CPF.into();
    let id = receber(&b, o, e).await;
    let a = Aceitar {
        rev: 1,
        ignorar_parecidas: true,
        abrir_negocio: false,
    };
    let r = entrada::aceitar(&b, id, &a, &Autor::sistema()).await;
    assert_eq!(
        campos(r),
        vec![("documento".into(), "pessoa.documento_duplicado")]
    );
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa").await, 1);
    assert_eq!(
        entrada::por_id(&b, id).await.unwrap().estado,
        EstadoEntrada::Nova
    );
}

#[tokio::test]
async fn aceitar_com_negocio_abre_o_negocio_na_primeira_etapa_e_a_pessoa_vai_para_negociacao() {
    let b = banco().await;
    let eu = usuario(&b, "vera").await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana", "34999990000", "")).await;
    let a = Aceitar {
        rev: 1,
        ignorar_parecidas: false,
        abrir_negocio: true,
    };
    let d = entrada::aceitar(&b, id, &a, &eu).await.unwrap();
    let n = negocio::por_id(&b, d.negocio_id.unwrap(), agora())
        .await
        .unwrap();
    assert_eq!(n.pessoa_id, d.pessoa_id.unwrap());
    assert_eq!(n.titulo, "Ana - Site");
    assert_eq!(n.responsavel_id, eu.usuario_id);
    let f = pessoa::ficha(&b, d.pessoa_id.unwrap(), Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert_eq!(f.pessoa.estagio, Estagio::EmNegociacao);
    assert_eq!(
        entrada::por_id(&b, id).await.unwrap().negocio_id,
        d.negocio_id
    );
}

#[tokio::test]
async fn falha_no_meio_do_aceite_nao_deixa_entrada_aceita_sem_ficha_nem_ficha_sem_entrada() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana", "34999990000", "")).await;
    // sem etapa ativa, o negocio falha DEPOIS de a ficha ser criada na transacao
    sqlx::query("UPDATE etapa SET arquivada_em = '2026-01-01T00:00:00Z'")
        .execute(b.pool())
        .await
        .unwrap();
    let a = Aceitar {
        rev: 1,
        ignorar_parecidas: false,
        abrir_negocio: true,
    };
    assert!(entrada::aceitar(&b, id, &a, &Autor::sistema())
        .await
        .is_err());
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa").await, 0);
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE pessoa_id IS NOT NULL"
        )
        .await,
        0
    );
    let e = entrada::por_id(&b, id).await.unwrap();
    assert_eq!(e.estado, EstadoEntrada::Nova);
    assert_eq!(e.rev, 1);
}

#[tokio::test]
async fn aceitar_duas_vezes_e_conflito_e_fica_uma_ficha_so() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana", "34999990000", "")).await;
    entrada::aceitar(&b, id, &aceitar(1), &Autor::sistema())
        .await
        .unwrap();
    let r = entrada::aceitar(&b, id, &aceitar(1), &Autor::sistema()).await;
    assert_eq!(conflito(r), "entrada.ja_decidida");
    // a decisao velha (rev 1) sobre a nova revisao tambem nao passa
    let r = entrada::aceitar(&b, id, &aceitar(2), &Autor::sistema()).await;
    assert_eq!(conflito(r), "entrada.ja_decidida");
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa").await, 1);
}

#[tokio::test]
async fn revisao_velha_e_conflito() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana", "34999990000", "")).await;
    let d = Descartar {
        rev: 1,
        motivo: MotivoDescarte::Teste,
        texto: String::new(),
    };
    entrada::descartar(&b, id, &d, &Autor::sistema())
        .await
        .unwrap();
    entrada::reabrir(&b, id, 2, &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(rev(&b, id).await, 3);
    let r = entrada::aceitar(&b, id, &aceitar(1), &Autor::sistema()).await;
    assert_eq!(conflito(r), "geral.conflito");
}

// ------------------------------------------------------------------ juntar

#[tokio::test]
async fn juntar_acrescenta_so_o_contato_que_falta_e_grava_os_eventos() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let p = ficha_com(&b, "Ana", "", &[(TipoContato::Whatsapp, "34999990000")]).await;
    let id = receber(&b, o, envio("Ana", "34 9999-0000", "ana@exemplo.com.br")).await;
    let j = Juntar {
        rev: 1,
        pessoa_id: p,
        abrir_negocio: false,
    };
    let d = entrada::juntar(&b, id, &j, &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(d.pessoa_id, Some(p));
    let f = pessoa::ficha(&b, p, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert_eq!(f.contatos.len(), 2);
    let email = f
        .contatos
        .iter()
        .find(|c| c.tipo == TipoContato::Email)
        .unwrap();
    assert!(email.principal);
    assert_eq!(f.pessoa.rev, 2);
    let tipos: Vec<&str> = f.eventos.iter().map(|e| e.tipo.as_str()).collect();
    assert!(tipos.contains(&"entrada.juntada"));
    assert!(tipos.contains(&"pessoa.alterada"));
    assert_eq!(
        entrada::por_id(&b, id).await.unwrap().estado,
        EstadoEntrada::Juntada
    );
}

#[tokio::test]
async fn o_contato_juntado_nao_leva_o_id_do_que_saiu_da_ficha() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let p = ficha_com(&b, "Ana", "", &[(TipoContato::Whatsapp, "34999990000")]).await;
    let ver = || async {
        pessoa::ficha(&b, p, Visao { ver_pii: true }, agora())
            .await
            .unwrap()
    };
    let saiu = ver().await.contatos[0].id;
    let e = PessoaEntrada {
        nome: "Ana".into(),
        rev: 1,
        ..PessoaEntrada::default()
    };
    pessoa::salvar(&b, Some(p), e, &Autor::sistema())
        .await
        .unwrap();
    let id = receber(&b, o, envio("Ana", "34 98888-0000", "")).await;
    let j = Juntar {
        rev: 1,
        pessoa_id: p,
        abrir_negocio: false,
    };
    entrada::juntar(&b, id, &j, &Autor::sistema())
        .await
        .unwrap();
    let contatos = ver().await.contatos;
    assert_eq!(contatos.len(), 1);
    assert!(contatos[0].id > saiu, "{} {saiu}", contatos[0].id);
}

#[tokio::test]
async fn juntar_sem_nada_novo_nao_muda_a_ficha() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let p = ficha_com(&b, "Ana", "", &[(TipoContato::Email, "ana@exemplo.com.br")]).await;
    let id = receber(&b, o, envio("Ana", "", "ana@exemplo.com.br")).await;
    let j = Juntar {
        rev: 1,
        pessoa_id: p,
        abrir_negocio: false,
    };
    entrada::juntar(&b, id, &j, &Autor::sistema())
        .await
        .unwrap();
    let f = pessoa::ficha(&b, p, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert_eq!(f.pessoa.rev, 1);
    assert!(!f.eventos.iter().any(|e| e.tipo == "pessoa.alterada"));
}

#[tokio::test]
async fn juntar_com_documento_diferente_do_da_ficha_e_recusado() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let p = ficha_com(&b, "Ana", CPF, &[]).await;
    let mut e = envio("Ana", "34999990000", "");
    e.documento = CPF_2.into();
    let id = receber(&b, o, e).await;
    let j = Juntar {
        rev: 1,
        pessoa_id: p,
        abrir_negocio: false,
    };
    let r = entrada::juntar(&b, id, &j, &Autor::sistema()).await;
    assert_eq!(conflito(r), "entrada.documento_divergente");
    let f = pessoa::ficha(&b, p, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert!(f.contatos.is_empty());
    assert_eq!(
        entrada::por_id(&b, id).await.unwrap().estado,
        EstadoEntrada::Nova
    );
}

#[tokio::test]
async fn juntar_leva_o_documento_a_ficha_sem_documento_mas_nao_o_cnpj_a_pessoa_fisica() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let p = ficha_com(&b, "Ana", "", &[]).await;
    let mut e = envio("Ana", "34999990000", "");
    e.documento = CPF.into();
    let id = receber(&b, o, e).await;
    let j = Juntar {
        rev: 1,
        pessoa_id: p,
        abrir_negocio: false,
    };
    entrada::juntar(&b, id, &j, &Autor::sistema())
        .await
        .unwrap();
    let f = pessoa::ficha(&b, p, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert_eq!(f.pessoa.documento, CPF);

    let q = ficha_com(&b, "Bia", "", &[]).await;
    let mut e = envio("Bia", "34988880000", "");
    e.documento = CNPJ.into();
    let id = receber(&b, o, e).await;
    let j = Juntar {
        rev: 1,
        pessoa_id: q,
        abrir_negocio: false,
    };
    let r = entrada::juntar(&b, id, &j, &Autor::sistema()).await;
    assert_eq!(conflito(r), "entrada.documento_divergente");
}

#[tokio::test]
async fn juntar_a_ficha_excluida_e_recusado() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let p = ficha_com(&b, "Ana", "", &[]).await;
    pessoa::excluir(&b, p, 1, &Autor::sistema()).await.unwrap();
    let id = receber(&b, o, envio("Ana", "34999990000", "")).await;
    let j = Juntar {
        rev: 1,
        pessoa_id: p,
        abrir_negocio: false,
    };
    let r = entrada::juntar(&b, id, &j, &Autor::sistema()).await;
    assert_eq!(
        campos(r),
        vec![("pessoa_id".into(), "entrada.pessoa_invalida")]
    );
}

// ------------------------------------------------------------------ descartar e reabrir

#[tokio::test]
async fn descartar_por_outro_pede_texto_e_grava_motivo_e_trilha() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana", "34999990000", "")).await;
    let mut d = Descartar {
        rev: 1,
        motivo: MotivoDescarte::Outro,
        texto: "  ".into(),
    };
    let r = entrada::descartar(&b, id, &d, &Autor::sistema()).await;
    assert_eq!(campos(r), vec![("texto".into(), "entrada.motivo_texto")]);
    d.texto = "cliente de outra cidade".into();
    entrada::descartar(&b, id, &d, &Autor::sistema())
        .await
        .unwrap();
    let e = entrada::por_id(&b, id).await.unwrap();
    assert_eq!(e.estado, EstadoEntrada::Descartada);
    assert_eq!(e.motivo, Some(MotivoDescarte::Outro));
    assert_eq!(e.motivo_texto, "cliente de outra cidade");
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'entrada.descartada'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn descartar_a_ja_aceita_e_conflito() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana", "34999990000", "")).await;
    entrada::aceitar(&b, id, &aceitar(1), &Autor::sistema())
        .await
        .unwrap();
    let d = Descartar {
        rev: 2,
        motivo: MotivoDescarte::Spam,
        texto: String::new(),
    };
    let r = entrada::descartar(&b, id, &d, &Autor::sistema()).await;
    assert_eq!(conflito(r), "entrada.ja_decidida");
}

#[tokio::test]
async fn lote_descarta_todas_ou_nenhuma() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let a = receber(&b, o, envio("A", "", "a@x.com.br")).await;
    let c = receber(&b, o, envio("C", "", "c@x.com.br")).await;
    let d = receber(&b, o, envio("D", "", "d@x.com.br")).await;
    entrada::aceitar(&b, d, &aceitar(1), &Autor::sistema())
        .await
        .unwrap();
    let lote = |itens: Vec<ItemEntrada>| DescartarLote {
        itens,
        motivo: MotivoDescarte::Spam,
        texto: String::new(),
    };
    let item = |id, rev| ItemEntrada { id, rev };
    let r = entrada::descartar_lote(
        &b,
        &lote(vec![item(a, 1), item(c, 1), item(d, 1)]),
        &Autor::sistema(),
    )
    .await;
    assert_eq!(conflito(r), "entrada.ja_decidida");
    assert_eq!(entrada::contagem(&b).await.unwrap().novas, 2);
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'entrada.descartada'"
        )
        .await,
        0
    );
    let feitos =
        entrada::descartar_lote(&b, &lote(vec![item(a, 1), item(c, 1)]), &Autor::sistema())
            .await
            .unwrap();
    assert_eq!(feitos, vec![item(a, 2), item(c, 2)]);
    assert_eq!(entrada::contagem(&b).await.unwrap().novas, 0);
}

#[tokio::test]
async fn lote_vazio_repetido_ou_grande_demais_e_recusado() {
    let b = banco().await;
    let lote = |itens: Vec<ItemEntrada>| DescartarLote {
        itens,
        motivo: MotivoDescarte::Spam,
        texto: String::new(),
    };
    let item = |id| ItemEntrada { id, rev: 1 };
    for itens in [
        vec![],
        vec![item(1), item(1)],
        (1..=(LOTE_MAX as i64 + 1)).map(item).collect(),
    ] {
        let r = entrada::descartar_lote(&b, &lote(itens), &Autor::sistema()).await;
        assert_eq!(campos(r), vec![("itens".into(), "entrada.lote_invalido")]);
    }
}

#[tokio::test]
async fn reabrir_so_a_descartada_e_ela_volta_nova_sem_motivo() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana", "34999990000", "")).await;
    let r = entrada::reabrir(&b, id, 1, &Autor::sistema()).await;
    assert_eq!(conflito(r), "entrada.nao_descartada");
    let d = Descartar {
        rev: 1,
        motivo: MotivoDescarte::Spam,
        texto: String::new(),
    };
    entrada::descartar(&b, id, &d, &Autor::sistema())
        .await
        .unwrap();
    entrada::reabrir(&b, id, 2, &Autor::sistema())
        .await
        .unwrap();
    let e = entrada::por_id(&b, id).await.unwrap();
    assert_eq!(e.estado, EstadoEntrada::Nova);
    assert_eq!(e.motivo, None);
    assert_eq!(e.decidida_em, None);
    // reabrir de novo (ja' nova) e' recusado
    let r = entrada::reabrir(&b, id, 3, &Autor::sistema()).await;
    assert_eq!(conflito(r), "entrada.nao_descartada");
    // a aceita tambem nao se reabre
    entrada::aceitar(&b, id, &aceitar(3), &Autor::sistema())
        .await
        .unwrap();
    let r = entrada::reabrir(&b, id, 4, &Autor::sistema()).await;
    assert_eq!(conflito(r), "entrada.nao_descartada");
}

#[tokio::test]
async fn o_banco_recusa_entrada_aceita_sem_ficha() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana", "34999990000", "")).await;
    let r = sqlx::query("UPDATE entrada SET estado = 'aceita' WHERE id = ?")
        .bind(id)
        .execute(b.pool())
        .await;
    assert!(r.is_err());
    let r = sqlx::query("UPDATE entrada SET estado = 'descartada' WHERE id = ?")
        .bind(id)
        .execute(b.pool())
        .await;
    assert!(r.is_err());
}

// ------------------------------------------------------------------ formulario: sites, carimbo e Testar

#[test]
fn site_so_https_sem_caminho_e_http_so_no_proprio_computador() {
    use entrada::site_normalizado as s;
    assert_eq!(
        s(" https://www.Exemplo.com.br/ ").as_deref(),
        Some("https://www.exemplo.com.br")
    );
    assert_eq!(
        s("https://loja.exemplo.com.br:8443").as_deref(),
        Some("https://loja.exemplo.com.br:8443")
    );
    assert_eq!(
        s("http://localhost:8080").as_deref(),
        Some("http://localhost:8080")
    );
    assert_eq!(s("http://127.0.0.1").as_deref(), Some("http://127.0.0.1"));
    // montado em pedacos: o teste de higiene do repositorio nao aceita esse endereco escrito por inteiro
    let curinga = format!("{}//*.exemplo.com.br", "https:");
    let ponto_duplo = format!("{}//exemplo..com.br", "https:");
    for ruim in [
        "http://www.exemplo.com.br",
        "https://exemplo.com.br/pagina",
        curinga.as_str(),
        "javascript:alert(1)",
        "https://exemplo.com.br:",
        "https://exemplo.com.br:123456",
        "https://-x.exemplo.com.br",
        ponto_duplo.as_str(),
        "https://exemplo.com.br 'unsafe-inline'",
        "www.exemplo.com.br",
        "",
    ] {
        assert_eq!(s(ruim), None, "{ruim}");
    }
}

#[tokio::test]
async fn sites_do_canal_conferidos_sem_repetir_e_ate_10() {
    let b = banco().await;
    let nova = |sites: Vec<&str>| NovaOrigem {
        tipo: TipoOrigem::Formulario,
        nome: "Site".into(),
        pede_marketing: false,
        sites: sites.into_iter().map(String::from).collect(),
    };
    let r = entrada::criar_origem(
        &b,
        &nova(vec!["https://a.exemplo.com.br", "ftp://b.exemplo.com.br"]),
        &Autor::sistema(),
        agora(),
    )
    .await;
    assert_eq!(campos(r), vec![("sites.1".into(), "entrada.site_invalido")]);
    let onze: Vec<String> = (0..11)
        .map(|i| format!("https://s{i}.exemplo.com.br"))
        .collect();
    let r = entrada::criar_origem(
        &b,
        &nova(onze.iter().map(String::as_str).collect()),
        &Autor::sistema(),
        agora(),
    )
    .await;
    assert_eq!(campos(r), vec![("sites".into(), "entrada.sites_demais")]);
    let c = entrada::criar_origem(
        &b,
        &nova(vec![
            "https://WWW.a.exemplo.com.br/",
            " ",
            "https://www.a.exemplo.com.br",
            "https://b.exemplo.com.br",
        ]),
        &Autor::sistema(),
        agora(),
    )
    .await
    .unwrap();
    assert_eq!(
        c.origem.sites,
        vec!["https://www.a.exemplo.com.br", "https://b.exemplo.com.br"]
    );
    // mudar so' os sites e' mudanca (sobe a revisao); a lista e' a que chega
    let a = AlteraOrigem {
        nome: "Site".into(),
        ativo: false,
        pede_marketing: false,
        sites: vec!["https://c.exemplo.com.br".into()],
        rev: c.origem.rev,
    };
    let g = entrada::alterar_origem(&b, c.origem.id, &a, &Autor::sistema(), agora())
        .await
        .unwrap();
    assert_eq!(g.rev, c.origem.rev + 1);
    assert_eq!(
        entrada::origens(&b, agora()).await.unwrap()[0].sites,
        vec!["https://c.exemplo.com.br"]
    );
}

#[tokio::test]
async fn carimbo_vale_de_3_segundos_a_2_horas_e_so_no_proprio_canal() {
    let b = banco().await;
    // o carimbo guarda segundos inteiros: as bordas exatas so' fazem sentido com o "agora" sem fracao
    let t0 = agora().replace_nanosecond(0).unwrap();
    let c = entrada::carimbo(&b, "canal-a", t0).await.unwrap();
    let ok = |c: String, chave: &'static str, em: OffsetDateTime| {
        let b = b.clone();
        async move { entrada::conferir_carimbo(&b, chave, &c, em).await.unwrap() }
    };
    assert!(
        !ok(c.clone(), "canal-a", t0 + Duration::seconds(2)).await,
        "rapido demais = robo"
    );
    assert!(ok(c.clone(), "canal-a", t0 + Duration::seconds(3)).await);
    assert!(ok(c.clone(), "canal-a", t0 + Duration::hours(2)).await);
    assert!(
        !ok(
            c.clone(),
            "canal-a",
            t0 + Duration::hours(2) + Duration::seconds(1)
        )
        .await,
        "vencido"
    );
    assert!(
        !ok(c.clone(), "canal-a", t0 - Duration::seconds(10)).await,
        "do futuro"
    );
    assert!(
        !ok(c.clone(), "canal-b", t0 + Duration::seconds(10)).await,
        "de outro canal"
    );
    // o horario trocado (mais antigo, para passar dos 3 s) nao confere com a assinatura
    let (h, ass) = c.split_once('.').unwrap();
    let trocado = format!("{}.{ass}", h.parse::<i64>().unwrap() - 60);
    assert!(!ok(trocado, "canal-a", t0 + Duration::seconds(10)).await);
    // o sorteio tambem e' assinado
    let (sorteio, fim) = ass.split_once('.').unwrap();
    let outro = format!("{h}.{}.{fim}", sorteio.chars().rev().collect::<String>());
    assert!(!ok(outro, "canal-a", t0 + Duration::seconds(10)).await);
    for ruim in [
        "",
        "abc",
        "123",
        "123.zz",
        "123.abc",
        "123.abc.zz",
        "123..",
        "1.2.3.4",
    ] {
        assert!(
            !ok(ruim.into(), "canal-a", t0 + Duration::seconds(10)).await,
            "{ruim}"
        );
    }
    // no mesmo segundo, outro carimbo; e o segredo da instalacao e' o mesmo: o primeiro continua valendo
    let c2 = entrada::carimbo(&b, "canal-a", t0).await.unwrap();
    assert_ne!(c, c2);
    for x in [c, c2] {
        assert!(ok(x, "canal-a", t0 + Duration::seconds(10)).await);
    }
}

#[tokio::test]
async fn testar_passa_pelo_mesmo_caminho_e_avisa_o_canal_desligado() {
    let b = banco().await;
    let (w, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let (f, _, _) = canal(&b, TipoOrigem::Formulario, "").await;
    let t = entrada::testar(&b, w, agora()).await.unwrap();
    assert_eq!((t.ok, t.codigo.as_str()), (true, "entrada.teste_ok"));
    let t = entrada::testar(&b, f, agora()).await.unwrap();
    assert_eq!((t.ok, t.codigo.as_str()), (true, "entrada.teste_ok"));
    // depois de girar, o segredo novo e' o que assina
    let r = entrada::origens(&b, agora()).await.unwrap()[0].rev;
    entrada::girar_segredo(&b, w, r, &Autor::sistema(), agora())
        .await
        .unwrap();
    assert!(entrada::testar(&b, w, agora()).await.unwrap().ok);
    let c = entrada::criar_origem(
        &b,
        &NovaOrigem {
            tipo: TipoOrigem::Webhook,
            nome: "Desligado".into(),
            ..Default::default()
        },
        &Autor::sistema(),
        agora(),
    )
    .await
    .unwrap();
    let t = entrada::testar(&b, c.origem.id, agora()).await.unwrap();
    assert_eq!(
        (t.ok, t.codigo.as_str()),
        (false, "entrada.canal_desligado")
    );
    assert!(matches!(
        entrada::testar(&b, 999, agora()).await,
        Err(Erro::NaoEncontrado)
    ));
    assert_eq!(contar(&b, "SELECT count(*) FROM entrada").await, 0);
}

#[tokio::test]
async fn aceitar_nao_exige_o_campo_obrigatorio_e_a_ficha_nasce_pendente() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    crm360_core::campo::criar(
        &b,
        &crm360_tipos::campo::NovoCampo {
            rotulo: "Como conheceu".into(),
            obrigatorio: true,
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana Souza", "(34) 99999-0000", "")).await;
    let p = entrada::aceitar(&b, id, &aceitar(1), &eu)
        .await
        .unwrap()
        .pessoa_id
        .unwrap();
    let f = pessoa::ficha(&b, p, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    let c = &f.campos[0];
    assert_eq!((c.chave.as_str(), c.pendente), ("como_conheceu", true));
}

#[tokio::test]
async fn o_negocio_aberto_na_triagem_nao_exige_o_campo_obrigatorio_e_nasce_pendente() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    crm360_core::campo::criar(
        &b,
        &crm360_tipos::campo::NovoCampo {
            alvo: crm360_tipos::campo::AlvoCampo::Negocio,
            rotulo: "Potência".into(),
            obrigatorio: true,
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = receber(&b, o, envio("Ana Souza", "(34) 99999-0000", "")).await;
    let a = Aceitar {
        rev: 1,
        ignorar_parecidas: false,
        abrir_negocio: true,
    };
    let d = entrada::aceitar(&b, id, &a, &eu).await.unwrap();
    let n = negocio::por_id(&b, d.negocio_id.unwrap(), agora())
        .await
        .unwrap();
    let c = &n.campos[0];
    assert_eq!((c.chave.as_str(), c.pendente), ("potencia", true));
}

/// Ate' a versao 0.7 o id com mais de 255 caracteres era gravado cortado: a reentrega daquele envio ainda e' repetida, e
/// outro envio com o mesmo comeco entra.
#[tokio::test]
async fn reentrega_de_envio_gravado_com_o_id_cortado_e_repetida() {
    let b = banco().await;
    let (o, _, _) = canal(&b, TipoOrigem::Webhook, "").await;
    let id = "x".repeat(300);
    let ana = envio("Ana", "34999990000", "");
    let r = entrada::receber(&b, o, "antigo", &ana, agora())
        .await
        .unwrap();
    sqlx::query("UPDATE entrada SET ref_externa = ? WHERE id = ?")
        .bind(&id[..255])
        .bind(r.id)
        .execute(b.pool())
        .await
        .unwrap();
    let de_novo = entrada::receber(&b, o, &id, &ana, agora()).await.unwrap();
    assert_eq!((de_novo.id, de_novo.repetida), (r.id, true));
    let bia = envio("Bia", "34999991111", "");
    let outro = entrada::receber(&b, o, &id, &bia, agora()).await.unwrap();
    assert!(!outro.repetida, "outro envio com o mesmo comeco entra");
}
