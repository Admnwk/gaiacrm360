// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Funil, etapas, motivos de perda, negocio e quadro, cada teste num banco novo em memoria.

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::{self, Autor};
use crm360_core::negocio::{self, estagio_apos, VALOR_MAX};
use crm360_core::{funil, pessoa};
use crm360_tipos::negocio::{
    AlteraEtapa, AlteraFunil, AlteraNegocio, ArquivarEtapa, BuscaQuadro, EstadoNegocio,
    MotivoEntrada, Mover, NovaEtapa, NovoFunil, NovoNegocio, OrdemEtapas, Perder,
};
use crm360_tipos::pessoa::{Estagio, GrupoEvento, PessoaEntrada};
use time::macros::datetime;
use time::OffsetDateTime;

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn eu() -> Autor {
    Autor::sistema()
}

fn agora() -> OffsetDateTime {
    datetime!(2026-11-26 15:00 UTC)
}

async fn pessoa(b: &Banco, nome: &str) -> i64 {
    let e = PessoaEntrada {
        nome: nome.into(),
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &eu()).await.unwrap().id
}

fn novo(pessoa_id: i64, titulo: &str, valor: i64) -> NovoNegocio {
    NovoNegocio {
        pessoa_id,
        titulo: titulo.into(),
        valor_centavos: valor,
        ..Default::default()
    }
}

async fn abrir(b: &Banco, pessoa_id: i64, titulo: &str, valor: i64) -> i64 {
    negocio::criar(b, &novo(pessoa_id, titulo, valor), &eu())
        .await
        .unwrap()
        .id
}

/// Os codigos de campo de um erro de preenchimento.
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

async fn etapas(b: &Banco) -> Vec<(i64, String)> {
    funil::funis(b, false).await.unwrap()[0]
        .etapas
        .iter()
        .map(|e| (e.id, e.nome.clone()))
        .collect()
}

async fn estagio(b: &Banco, pessoa_id: i64) -> Estagio {
    pessoa::ficha(b, pessoa_id, pessoa::Visao { ver_pii: true }, agora())
        .await
        .unwrap()
        .pessoa
        .estagio
}

async fn rev(b: &Banco, id: i64) -> i64 {
    negocio::por_id(b, id, agora()).await.unwrap().rev
}

async fn motivo(b: &Banco, nome: &str) -> i64 {
    funil::motivos(b)
        .await
        .unwrap()
        .into_iter()
        .find(|m| m.nome == nome)
        .unwrap()
        .id
}

async fn tipos_do_negocio(b: &Banco, id: i64) -> Vec<String> {
    let mut v: Vec<String> = evento::do_alvo(b, "negocio", id, None, 100)
        .await
        .unwrap()
        .itens
        .into_iter()
        .map(|e| e.tipo)
        .collect();
    v.reverse();
    v
}

/// Grava a entrada na etapa direto no banco (para medir "parado" sem esperar dias).
async fn entrou_na_etapa_em(b: &Banco, id: i64, em: &str) {
    sqlx::query("UPDATE negocio SET etapa_desde = ? WHERE id = ?")
        .bind(em)
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
}

// ------------------------------------------------------------------ instalacao

#[tokio::test]
async fn instalacao_nova_vem_com_um_funil_de_quatro_etapas_e_sete_motivos() {
    let b = banco().await;
    let f = funil::funis(&b, false).await.unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].nome, "Vendas");
    let nomes: Vec<&str> = f[0].etapas.iter().map(|e| e.nome.as_str()).collect();
    assert_eq!(
        nomes,
        [
            "Novo contato",
            "Qualificado",
            "Proposta enviada",
            "Negociação"
        ]
    );
    assert!(f[0].etapas.iter().all(|e| e.dias_parado > 0));
    let m = funil::motivos(&b).await.unwrap();
    assert_eq!(m.len(), 7);
    assert_eq!(
        m.iter()
            .filter(|m| m.pede_texto)
            .map(|m| m.nome.as_str())
            .collect::<Vec<_>>(),
        ["Outro"]
    );
}

#[tokio::test]
async fn abrir_o_banco_de_novo_nao_duplica_o_funil_pronto() {
    let arquivo = std::env::temp_dir().join(format!("crm360-semente-{}.db", std::process::id()));
    let chave = crm360_core::cofre::Chave::nova().unwrap();
    for _ in 0..2 {
        let b = Banco::abrir_cifrado(&arquivo, &chave).await.unwrap();
        assert_eq!(funil::funis(&b, true).await.unwrap().len(), 1);
        assert_eq!(funil::motivos(&b).await.unwrap().len(), 7);
        b.fechar().await;
    }
    for sufixo in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{sufixo}", arquivo.display()));
    }
}

// ------------------------------------------------------------------ abrir

#[tokio::test]
async fn sem_etapa_o_negocio_nasce_na_primeira_e_a_pessoa_passa_a_em_negociacao() {
    let b = banco().await;
    let p = pessoa(&b, "Helena Prado").await;
    let id = abrir(&b, p, "Kit de inauguração", 280_000).await;
    let n = negocio::por_id(&b, id, agora()).await.unwrap();
    assert_eq!(n.etapa_nome, "Novo contato");
    assert_eq!(n.funil_nome, "Vendas");
    assert_eq!(n.estado, EstadoNegocio::Aberto);
    assert_eq!(n.pessoa_nome, "Helena Prado");
    assert_eq!(n.rev, 1);
    assert_eq!(estagio(&b, p).await, Estagio::EmNegociacao);
    assert_eq!(tipos_do_negocio(&b, id).await, ["negocio.aberto"]);
    // o evento esta na linha do tempo da pessoa, no grupo de negocios, e conta no resumo
    let g = pessoa::eventos_do_grupo(
        &b,
        p,
        Some(GrupoEvento::Negocios),
        None,
        50,
        pessoa::Visao { ver_pii: true },
    )
    .await
    .unwrap();
    assert_eq!(g.itens.len(), 1);
    assert_eq!(g.itens[0].dados["titulo"], "Kit de inauguração");
    let f = pessoa::ficha(&b, p, pessoa::Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert_eq!(f.resumo.negocios, 1);
}

#[tokio::test]
async fn titulo_valor_e_previsao_errados_voltam_todos_juntos() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let r = negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: p,
            titulo: "   ".into(),
            valor_centavos: -1,
            previsao: "2026-02-30".into(),
            ..Default::default()
        },
        &eu(),
    )
    .await;
    assert_eq!(
        campos(r),
        [
            ("titulo".to_string(), "geral.obrigatorio"),
            ("valor_centavos".to_string(), "negocio.valor_invalido"),
            ("previsao".to_string(), "negocio.previsao_invalida"),
        ]
    );
}

#[tokio::test]
async fn valor_vai_ate_o_teto_e_a_soma_de_varios_no_teto_nao_estoura() {
    let b = banco().await;
    let p = pessoa(&b, "Grande Compra").await;
    let r = negocio::criar(&b, &novo(p, "Acima", VALOR_MAX + 1), &eu()).await;
    assert_eq!(
        campos(r),
        [("valor_centavos".to_string(), "negocio.valor_invalido")]
    );
    for i in 0..3 {
        abrir(&b, p, &format!("Teto {i}"), VALOR_MAX).await;
    }
    let q = funil::quadro(&b, None, &BuscaQuadro::default(), agora())
        .await
        .unwrap();
    assert_eq!(q.colunas[0].total_centavos, 3 * VALOR_MAX);
    assert_eq!(q.total_centavos, 3 * VALOR_MAX);
}

#[tokio::test]
async fn previsao_no_passado_e_aceita() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let mut n = novo(p, "Atrasado", 0);
    n.previsao = "2020-01-31".into();
    let id = negocio::criar(&b, &n, &eu()).await.unwrap().id;
    assert_eq!(
        negocio::por_id(&b, id, agora()).await.unwrap().previsao,
        "2020-01-31"
    );
}

#[tokio::test]
async fn ficha_excluida_nao_recebe_negocio_e_o_dela_some_do_quadro_e_nao_muda() {
    let b = banco().await;
    let p = pessoa(&b, "Saiu").await;
    let id = abrir(&b, p, "Antes de sair", 100).await;
    pessoa::excluir(&b, p, 2, &eu()).await.unwrap();
    assert_eq!(
        campos(negocio::criar(&b, &novo(p, "Depois", 0), &eu()).await),
        [("pessoa_id".to_string(), "negocio.pessoa_invalida")]
    );
    let q = funil::quadro(&b, None, &BuscaQuadro::default(), agora())
        .await
        .unwrap();
    assert_eq!(q.quantidade, 0);
    assert!(matches!(
        negocio::por_id(&b, id, agora()).await,
        Err(Erro::NaoEncontrado)
    ));
    assert!(matches!(
        negocio::ganhar(&b, id, 1, &eu()).await,
        Err(Erro::NaoEncontrado)
    ));
}

#[tokio::test]
async fn responsavel_inativo_e_recusado_mas_o_que_saiu_nao_trava_a_edicao() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let ana = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let ex = b.criar_usuario_para_teste("ex", false).await.unwrap();
    let mut n = novo(p, "Plano", 0);
    n.responsavel_id = Some(ex);
    assert_eq!(
        campos(negocio::criar(&b, &n, &eu()).await),
        [("responsavel_id".to_string(), "pessoa.responsavel_invalido")]
    );
    n.responsavel_id = Some(ana);
    let id = negocio::criar(&b, &n, &eu()).await.unwrap().id;
    sqlx::query("UPDATE usuario SET ativo = 0 WHERE id = ?")
        .bind(ana)
        .execute(b.pool())
        .await
        .unwrap();
    let g = negocio::alterar(
        &b,
        id,
        &AlteraNegocio {
            titulo: "Plano anual".into(),
            valor_centavos: 0,
            previsao: String::new(),
            responsavel_id: Some(ana),
            campos: Default::default(),
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    assert_eq!(g.rev, 2);
    assert_eq!(
        negocio::por_id(&b, id, agora())
            .await
            .unwrap()
            .responsavel_nome,
        "ana"
    );
}

#[tokio::test]
async fn alterar_sem_mudanca_nao_grava_e_com_mudanca_registra_os_campos() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 500).await;
    let a = AlteraNegocio {
        titulo: "  Plano ".into(),
        valor_centavos: 500,
        previsao: String::new(),
        responsavel_id: None,
        campos: Default::default(),
        rev: 1,
    };
    assert_eq!(negocio::alterar(&b, id, &a, &eu()).await.unwrap().rev, 1);
    assert_eq!(tipos_do_negocio(&b, id).await, ["negocio.aberto"]);
    let a = AlteraNegocio {
        valor_centavos: 900,
        previsao: "2026-12-10".into(),
        ..a
    };
    assert_eq!(negocio::alterar(&b, id, &a, &eu()).await.unwrap().rev, 2);
    let ev = evento::do_alvo(&b, "negocio", id, None, 1).await.unwrap();
    assert_eq!(ev.itens[0].tipo, "negocio.alterado");
    assert_eq!(
        ev.itens[0].dados["campos"],
        serde_json::json!(["valor_centavos", "previsao"])
    );
    // revisao velha: nada muda
    assert_eq!(
        conflito(negocio::alterar(&b, id, &a, &eu()).await),
        "geral.conflito"
    );
}

// ------------------------------------------------------------------ mover

#[tokio::test]
async fn mover_carimba_de_e_para_e_zera_os_dias_na_etapa() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let e = etapas(&b).await;
    entrou_na_etapa_em(&b, id, "2026-11-10T12:00:00Z").await;
    assert_eq!(
        negocio::por_id(&b, id, agora())
            .await
            .unwrap()
            .dias_na_etapa,
        16
    );
    let g = negocio::mover(
        &b,
        id,
        &Mover {
            etapa_id: e[2].0,
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    assert_eq!(g.rev, 2);
    let n = negocio::por_id(&b, id, OffsetDateTime::now_utc())
        .await
        .unwrap();
    assert_eq!(n.etapa_nome, "Proposta enviada");
    assert_eq!(n.dias_na_etapa, 0);
    let ev = evento::do_alvo(&b, "negocio", id, None, 1).await.unwrap();
    let d = &ev.itens[0].dados;
    assert_eq!(ev.itens[0].tipo, "negocio.etapa");
    assert_eq!(
        (d["de"].as_str(), d["para"].as_str()),
        (Some("Novo contato"), Some("Proposta enviada"))
    );
    assert!(d.get("funil_de").is_none(), "mesmo funil: {d}");
}

#[tokio::test]
async fn mover_para_a_mesma_etapa_nao_grava_nada() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let e = etapas(&b).await;
    let g = negocio::mover(
        &b,
        id,
        &Mover {
            etapa_id: e[0].0,
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    assert_eq!(g.rev, 1);
    assert_eq!(tipos_do_negocio(&b, id).await, ["negocio.aberto"]);
}

#[tokio::test]
async fn dois_movendo_o_mesmo_negocio_o_segundo_recebe_conflito() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let e = etapas(&b).await;
    let m = |etapa_id| Mover { etapa_id, rev: 1 };
    negocio::mover(&b, id, &m(e[1].0), &eu()).await.unwrap();
    assert_eq!(
        conflito(negocio::mover(&b, id, &m(e[3].0), &eu()).await),
        "geral.conflito"
    );
    assert_eq!(
        negocio::por_id(&b, id, agora()).await.unwrap().etapa_nome,
        "Qualificado"
    );
}

#[tokio::test]
async fn negocio_fechado_nao_muda_de_etapa() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let e = etapas(&b).await;
    negocio::ganhar(&b, id, 1, &eu()).await.unwrap();
    assert_eq!(
        conflito(
            negocio::mover(
                &b,
                id,
                &Mover {
                    etapa_id: e[1].0,
                    rev: 2
                },
                &eu()
            )
            .await
        ),
        "negocio.fechado"
    );
    assert_eq!(
        conflito(negocio::ganhar(&b, id, 2, &eu()).await),
        "negocio.fechado"
    );
}

#[tokio::test]
async fn etapa_arquivada_ou_de_funil_arquivado_nao_recebe_negocio() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let e = etapas(&b).await;
    funil::arquivar_etapa(
        &b,
        e[3].0,
        &ArquivarEtapa {
            destino: None,
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    let r = negocio::mover(
        &b,
        id,
        &Mover {
            etapa_id: e[3].0,
            rev: 1,
        },
        &eu(),
    )
    .await;
    assert_eq!(
        campos(r),
        [("etapa_id".to_string(), "negocio.etapa_invalida")]
    );
    let mut n = novo(p, "Outro", 0);
    n.etapa_id = Some(e[3].0);
    assert_eq!(
        campos(negocio::criar(&b, &n, &eu()).await),
        [("etapa_id".to_string(), "negocio.etapa_invalida")]
    );
}

#[tokio::test]
async fn mover_para_outro_funil_registra_os_dois_funis() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let pos = funil::criar_funil(
        &b,
        &NovoFunil {
            nome: "Pós-venda".into(),
            etapas: vec!["Implantação".into(), "Acompanhamento".into()],
        },
        &eu(),
    )
    .await
    .unwrap();
    let destino = funil::funis(&b, false)
        .await
        .unwrap()
        .into_iter()
        .find(|f| f.id == pos)
        .unwrap()
        .etapas[1]
        .id;
    negocio::mover(
        &b,
        id,
        &Mover {
            etapa_id: destino,
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    let n = negocio::por_id(&b, id, agora()).await.unwrap();
    assert_eq!((n.funil_id, n.etapa_nome.as_str()), (pos, "Acompanhamento"));
    let ev = evento::do_alvo(&b, "negocio", id, None, 1).await.unwrap();
    let d = &ev.itens[0].dados;
    assert_eq!(
        (d["funil_de"].as_str(), d["funil_para"].as_str()),
        (Some("Vendas"), Some("Pós-venda"))
    );
}

// ------------------------------------------------------------------ ganhar, perder, reabrir

#[tokio::test]
async fn perder_exige_motivo_ativo_e_o_texto_quando_o_motivo_pede() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let perder = |motivo_id, texto: &str| Perder {
        motivo_id,
        texto: texto.into(),
        rev: 1,
    };
    assert_eq!(
        campos(negocio::perder(&b, id, &perder(0, ""), &eu()).await),
        [("motivo_id".to_string(), "negocio.motivo_invalido")]
    );
    let outro = motivo(&b, "Outro").await;
    assert_eq!(
        campos(negocio::perder(&b, id, &perder(outro, "   "), &eu()).await),
        [("texto".to_string(), "negocio.motivo_texto")]
    );
    // motivo desativado nao serve para perda nova
    let prazo = motivo(&b, "Prazo").await;
    funil::alterar_motivo(
        &b,
        prazo,
        &MotivoEntrada {
            nome: "Prazo".into(),
            pede_texto: false,
            ativo: false,
        },
        &eu(),
    )
    .await
    .unwrap();
    assert_eq!(
        campos(negocio::perder(&b, id, &perder(prazo, ""), &eu()).await),
        [("motivo_id".to_string(), "negocio.motivo_invalido")]
    );
    assert_eq!(rev(&b, id).await, 1, "nada gravado");
    negocio::perder(&b, id, &perder(outro, "Mudou de cidade"), &eu())
        .await
        .unwrap();
    let n = negocio::por_id(&b, id, agora()).await.unwrap();
    assert_eq!(n.estado, EstadoNegocio::Perdido);
    assert_eq!(
        (n.motivo_perda.as_str(), n.motivo_texto.as_str()),
        ("Outro", "Mudou de cidade")
    );
    assert!(n.fechado_em.is_some());
}

#[tokio::test]
async fn texto_da_perda_conta_caracteres_e_nao_bytes() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let outro = motivo(&b, "Outro").await;
    let longo = |n| Perder {
        motivo_id: outro,
        texto: "é".repeat(n),
        rev: 1,
    };
    assert_eq!(
        campos(negocio::perder(&b, id, &longo(501), &eu()).await),
        [("texto".to_string(), "geral.muito_longo")]
    );
    // 500 letras acentuadas sao 1000 bytes e cabem
    negocio::perder(&b, id, &longo(500), &eu()).await.unwrap();
}

#[tokio::test]
async fn motivo_desativado_continua_no_negocio_que_ja_foi_perdido_por_ele() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let preco = motivo(&b, "Preço").await;
    negocio::perder(
        &b,
        id,
        &Perder {
            motivo_id: preco,
            texto: String::new(),
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    funil::alterar_motivo(
        &b,
        preco,
        &MotivoEntrada {
            nome: "Preço".into(),
            pede_texto: false,
            ativo: false,
        },
        &eu(),
    )
    .await
    .unwrap();
    assert_eq!(
        negocio::por_id(&b, id, agora()).await.unwrap().motivo_perda,
        "Preço"
    );
}

#[tokio::test]
async fn ganhar_faz_cliente_e_reabrir_o_unico_ganho_desfaz() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 1_000).await;
    negocio::ganhar(&b, id, 1, &eu()).await.unwrap();
    assert_eq!(estagio(&b, p).await, Estagio::Cliente);
    let n = negocio::por_id(&b, id, agora()).await.unwrap();
    assert_eq!(n.estado, EstadoNegocio::Ganho);
    assert!(!n.parado, "fechado nunca esta parado");
    negocio::reabrir(&b, id, 2, &eu()).await.unwrap();
    assert_eq!(
        estagio(&b, p).await,
        Estagio::EmNegociacao,
        "o ganho foi desfeito: nao ha' venda"
    );
    assert_eq!(
        conflito(negocio::reabrir(&b, id, 3, &eu()).await),
        "negocio.aberto"
    );
}

#[tokio::test]
async fn reabrir_volta_a_etapa_em_que_estava_e_limpa_o_motivo() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let e = etapas(&b).await;
    negocio::mover(
        &b,
        id,
        &Mover {
            etapa_id: e[2].0,
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    let preco = motivo(&b, "Preço").await;
    negocio::perder(
        &b,
        id,
        &Perder {
            motivo_id: preco,
            texto: "caro".into(),
            rev: 2,
        },
        &eu(),
    )
    .await
    .unwrap();
    assert_eq!(estagio(&b, p).await, Estagio::Interessado);
    negocio::reabrir(&b, id, 3, &eu()).await.unwrap();
    let n = negocio::por_id(&b, id, agora()).await.unwrap();
    assert_eq!(n.estado, EstadoNegocio::Aberto);
    assert_eq!(n.etapa_nome, "Proposta enviada");
    assert_eq!(
        (n.motivo_perda_id, n.motivo_texto.as_str(), n.fechado_em),
        (None, "", None)
    );
    assert_eq!(estagio(&b, p).await, Estagio::EmNegociacao);
    // a perda continua contada na historia do negocio
    assert_eq!(
        tipos_do_negocio(&b, id).await,
        [
            "negocio.aberto",
            "negocio.etapa",
            "negocio.perdido",
            "negocio.reaberto"
        ]
    );
}

#[tokio::test]
async fn reabrir_com_a_etapa_arquivada_vai_para_a_primeira_ativa_do_funil() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "Plano", 0).await;
    let e = etapas(&b).await;
    negocio::mover(
        &b,
        id,
        &Mover {
            etapa_id: e[3].0,
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    negocio::ganhar(&b, id, 2, &eu()).await.unwrap();
    // fechado nao conta como "aberto": a etapa arquiva sem pedir destino e o negocio guarda a referencia
    funil::arquivar_etapa(
        &b,
        e[3].0,
        &ArquivarEtapa {
            destino: None,
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    assert_eq!(
        negocio::por_id(&b, id, agora()).await.unwrap().etapa_nome,
        "Negociação"
    );
    negocio::reabrir(&b, id, 3, &eu()).await.unwrap();
    assert_eq!(
        negocio::por_id(&b, id, agora()).await.unwrap().etapa_nome,
        "Novo contato"
    );
}

#[tokio::test]
async fn com_outro_ganho_reabrir_um_deles_mantem_cliente() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let a = abrir(&b, p, "A", 0).await;
    let c = abrir(&b, p, "B", 0).await;
    negocio::ganhar(&b, a, 1, &eu()).await.unwrap();
    negocio::ganhar(&b, c, 1, &eu()).await.unwrap();
    negocio::reabrir(&b, a, 2, &eu()).await.unwrap();
    assert_eq!(estagio(&b, p).await, Estagio::Cliente);
}

#[tokio::test]
async fn excluir_o_unico_ganho_desfaz_o_cliente_e_tira_do_quadro() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let ganho = abrir(&b, p, "A", 0).await;
    let aberto = abrir(&b, p, "B", 0).await;
    negocio::ganhar(&b, ganho, 1, &eu()).await.unwrap();
    negocio::excluir(&b, ganho, 2, &eu()).await.unwrap();
    assert_eq!(estagio(&b, p).await, Estagio::EmNegociacao);
    negocio::excluir(&b, aberto, 1, &eu()).await.unwrap();
    assert_eq!(estagio(&b, p).await, Estagio::Interessado);
    let q = funil::quadro(&b, None, &BuscaQuadro::default(), agora())
        .await
        .unwrap();
    assert_eq!(q.quantidade, 0);
    assert!(negocio::da_pessoa(&b, p, agora()).await.unwrap().is_empty());
    assert_eq!(
        tipos_do_negocio(&b, aberto).await,
        ["negocio.aberto", "negocio.excluido"]
    );
}

#[tokio::test]
async fn o_estagio_mudado_pelo_negocio_aparece_como_mudanca_da_ficha() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "A", 0).await;
    negocio::ganhar(&b, id, 1, &eu()).await.unwrap();
    let m = pessoa::eventos_do_grupo(
        &b,
        p,
        Some(GrupoEvento::Mudancas),
        None,
        50,
        pessoa::Visao { ver_pii: true },
    )
    .await
    .unwrap();
    let estagios: Vec<(String, String)> = m
        .itens
        .iter()
        .filter(|e| e.tipo == "pessoa.estagio")
        .map(|e| {
            (
                e.dados["de"].as_str().unwrap_or("").to_string(),
                e.dados["para"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    assert_eq!(
        estagios,
        [
            ("em_negociacao".to_string(), "cliente".to_string()),
            ("interessado".to_string(), "em_negociacao".to_string()),
        ]
    );
}

#[test]
fn estagio_segue_os_negocios_sem_desfazer_o_que_foi_marcado_a_mao() {
    use Estagio::*;
    // (atual, abertos, ganhos, desfez_ganho) -> depois
    let casos = [
        (Interessado, 1, 0, false, EmNegociacao),
        (Inativo, 1, 0, false, EmNegociacao),
        (EmNegociacao, 0, 0, false, Interessado),
        (EmNegociacao, 0, 1, false, Cliente),
        (Interessado, 0, 1, false, Cliente),
        // cliente marcado a mao, sem venda no sistema: abrir e perder nao tiram o cliente
        (Cliente, 1, 0, false, Cliente),
        (Cliente, 0, 0, false, Cliente),
        // o ganho foi desfeito e nao ha' outro
        (Cliente, 1, 0, true, EmNegociacao),
        (Cliente, 0, 0, true, Interessado),
        // ainda ha' outro ganho
        (Cliente, 0, 1, true, Cliente),
        // inativo que so' perdeu continua inativo
        (Inativo, 0, 0, false, Inativo),
        (Interessado, 0, 0, false, Interessado),
    ];
    for (atual, abertos, ganhos, desfez, esperado) in casos {
        assert_eq!(
            estagio_apos(atual, abertos, ganhos, desfez),
            esperado,
            "{atual:?} abertos={abertos} ganhos={ganhos} desfez={desfez}"
        );
    }
}

// ------------------------------------------------------------------ quadro

#[tokio::test]
async fn o_quadro_conta_todos_mostra_cem_e_o_mais_antigo_na_etapa_vem_primeiro() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let mut ids = Vec::new();
    for i in 0..105 {
        ids.push(abrir(&b, p, &format!("N{i}"), 100).await);
    }
    entrou_na_etapa_em(&b, ids[50], "2026-11-01T12:00:00Z").await;
    let q = funil::quadro(&b, None, &BuscaQuadro::default(), agora())
        .await
        .unwrap();
    let c = &q.colunas[0];
    assert_eq!((c.quantidade, c.total_centavos), (105, 10_500));
    assert_eq!(c.cartoes.len(), 100);
    assert_eq!(c.cartoes[0].id, ids[50]);
    assert_eq!(q.colunas.len(), 4);
    assert!(q.colunas[1..].iter().all(|c| c.quantidade == 0));
}

#[tokio::test]
async fn o_quadro_tem_so_abertos_e_filtra_por_responsavel() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let ana = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let mut n = novo(p, "Da Ana", 300);
    n.responsavel_id = Some(ana);
    negocio::criar(&b, &n, &eu()).await.unwrap();
    abrir(&b, p, "Sem responsavel", 200).await;
    let ganho = abrir(&b, p, "Ganho", 1_000).await;
    negocio::ganhar(&b, ganho, 1, &eu()).await.unwrap();
    let todos = funil::quadro(&b, None, &BuscaQuadro::default(), agora())
        .await
        .unwrap();
    assert_eq!((todos.quantidade, todos.total_centavos), (2, 500));
    let dela = funil::quadro(
        &b,
        None,
        &BuscaQuadro {
            responsavel_id: Some(ana),
        },
        agora(),
    )
    .await
    .unwrap();
    assert_eq!((dela.quantidade, dela.total_centavos), (1, 300));
    assert_eq!(dela.colunas[0].cartoes[0].responsavel_nome, "ana");
}

async fn executar(b: &Banco, sql: &str, binds: &[&str]) {
    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql.to_string()));
    for v in binds {
        q = q.bind(v.to_string());
    }
    q.execute(b.pool()).await.unwrap();
}

/// Uma tarefa aberta do negocio `n` no dia e hora dados (hora vazia = o dia todo).
async fn tarefa_do_negocio(b: &Banco, p: i64, n: i64, resp: i64, dia: &str, hora: &str) {
    executar(
        b,
        "INSERT INTO tarefa (titulo, tipo, dia, hora, pessoa_id, negocio_id, responsavel_id, criado_em, atualizado_em)
         VALUES ('Ligar', 'ligacao', ?1, ?2, CAST(?3 AS INTEGER), CAST(?4 AS INTEGER), CAST(?5 AS INTEGER),
                 '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
        &[dia, hora, &p.to_string(), &n.to_string(), &resp.to_string()],
    )
    .await;
}

#[tokio::test]
async fn o_cartao_diz_o_atraso_o_prazo_da_etapa_e_o_tempo_ate_a_previsao() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let ana = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let e = etapas(&b).await;
    // agora = 26/11 12:00 em Brasilia; a 1a etapa espera 3 dias, a 2a fica sem limite
    executar(
        &b,
        "UPDATE etapa SET dias_parado = 0 WHERE id = CAST(?1 AS INTEGER)",
        &[&e[1].0.to_string()],
    )
    .await;
    let atrasado = abrir(&b, p, "Atrasado", 0).await;
    let em_dia = abrir(&b, p, "Em dia", 0).await;
    let sem_limite = abrir(&b, p, "Sem limite", 0).await;
    for (id, desde, criado, previsao) in [
        (
            atrasado,
            "2026-11-24T12:00:00Z",
            "2026-11-15T12:00:00Z",
            "2026-11-25",
        ),
        (
            em_dia,
            "2026-11-26T12:00:00Z",
            "2026-11-16T12:00:00Z",
            "2026-12-06",
        ),
        (
            sem_limite,
            "2026-11-20T12:00:00Z",
            "2026-11-20T12:00:00Z",
            "",
        ),
    ] {
        executar(
            &b,
            "UPDATE negocio SET etapa_desde = ?1, criado_em = ?2, previsao = ?3 WHERE id = CAST(?4 AS INTEGER)",
            &[desde, criado, previsao, &id.to_string()],
        )
        .await;
    }
    executar(
        &b,
        "UPDATE negocio SET etapa_id = CAST(?1 AS INTEGER) WHERE id = CAST(?2 AS INTEGER)",
        &[&e[1].0.to_string(), &sem_limite.to_string()],
    )
    .await;
    // atrasada pelo dia; a de hoje depois da hora ainda nao; a de hoje antes da hora ja'
    tarefa_do_negocio(&b, p, atrasado, ana, "2026-11-25", "").await;
    tarefa_do_negocio(&b, p, em_dia, ana, "2026-11-26", "13:00").await;
    tarefa_do_negocio(&b, p, sem_limite, ana, "2026-11-26", "11:00").await;
    // a feita nao conta
    tarefa_do_negocio(&b, p, em_dia, ana, "2026-11-01", "").await;
    executar(&b, "UPDATE tarefa SET estado = 'feita', concluida_em = '2026-11-02T00:00:00Z' WHERE dia = '2026-11-01'", &[]).await;

    let q = funil::quadro(&b, None, &BuscaQuadro::default(), agora())
        .await
        .unwrap();
    let cartao = |id: i64| {
        q.colunas
            .iter()
            .flat_map(|c| &c.cartoes)
            .find(|c| c.id == id)
            .unwrap()
            .clone()
    };
    let a = cartao(atrasado);
    assert_eq!(
        (
            a.tarefa_atrasada,
            a.previsao_vencida,
            a.mover_ate.as_str(),
            a.previsao_pct
        ),
        (true, true, "2026-11-27", Some(100))
    );
    let d = cartao(em_dia);
    assert_eq!(
        (
            d.tarefa_atrasada,
            d.previsao_vencida,
            d.mover_ate.as_str(),
            d.previsao_pct
        ),
        (false, false, "2026-11-29", Some(50))
    );
    let s = cartao(sem_limite);
    assert_eq!(
        (
            s.tarefa_atrasada,
            s.previsao_vencida,
            s.mover_ate.as_str(),
            s.previsao_pct
        ),
        (true, false, "", None)
    );
}

#[tokio::test]
async fn parado_e_passar_do_limite_contando_os_dias_no_fuso_da_organizacao() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let e = etapas(&b).await;
    // a primeira etapa ("Novo contato") espera 3 dias
    let limite = funil::funis(&b, false).await.unwrap()[0].etapas[0].dias_parado;
    assert_eq!(limite, 3);
    let no_limite = abrir(&b, p, "No limite", 0).await;
    let passou = abrir(&b, p, "Passou", 0).await;
    let meia_noite = abrir(&b, p, "Meia-noite", 0).await;
    // agora = 26/11 12:00 em Brasilia. 23/11 = 3 dias (no limite); 22/11 = 4 dias (parado)
    entrou_na_etapa_em(&b, no_limite, "2026-11-23T12:00:00Z").await;
    entrou_na_etapa_em(&b, passou, "2026-11-22T12:00:00Z").await;
    // 23/11 02:30 em UTC ainda e' 22/11 23:30 em Brasilia: 4 dias no fuso, 3 em UTC
    entrou_na_etapa_em(&b, meia_noite, "2026-11-23T02:30:00Z").await;
    let q = funil::quadro(&b, None, &BuscaQuadro::default(), agora())
        .await
        .unwrap();
    let c = &q.colunas[0];
    assert_eq!(c.etapa.id, e[0].0);
    let por_id = |id| c.cartoes.iter().find(|x| x.id == id).unwrap();
    assert_eq!(
        (por_id(no_limite).dias_na_etapa, por_id(no_limite).parado),
        (3, false)
    );
    assert_eq!(
        (por_id(passou).dias_na_etapa, por_id(passou).parado),
        (4, true)
    );
    assert_eq!(
        (por_id(meia_noite).dias_na_etapa, por_id(meia_noite).parado),
        (4, true)
    );
    assert_eq!(c.parados, 2, "a contagem da coluna bate com os cartoes");
    assert!(
        negocio::por_id(&b, passou, agora()).await.unwrap().parado,
        "o detalhe diz o mesmo que o cartao"
    );
}

#[tokio::test]
async fn etapa_com_limite_zero_nunca_tem_parado() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let e = funil::funis(&b, false).await.unwrap()[0].etapas[0].clone();
    funil::alterar_etapa(
        &b,
        e.id,
        &AlteraEtapa {
            nome: e.nome.clone(),
            dias_parado: 0,
            rev: e.rev,
        },
        &eu(),
    )
    .await
    .unwrap();
    let id = abrir(&b, p, "Antigo", 0).await;
    entrou_na_etapa_em(&b, id, "2025-01-01T12:00:00Z").await;
    let q = funil::quadro(&b, None, &BuscaQuadro::default(), agora())
        .await
        .unwrap();
    assert_eq!(q.colunas[0].parados, 0);
    assert!(!q.colunas[0].cartoes[0].parado);
}

// ------------------------------------------------------------------ configuracao

#[tokio::test]
async fn funil_novo_confere_nome_etapas_e_repeticao_sem_acento_nem_maiuscula() {
    let b = banco().await;
    let r = funil::criar_funil(
        &b,
        &NovoFunil {
            nome: " vendas ".into(),
            etapas: vec!["Proposta".into(), "proposta ".into(), "  ".into()],
        },
        &eu(),
    )
    .await;
    assert_eq!(
        campos(r),
        [
            ("nome".to_string(), "funil.nome_repetido"),
            ("etapas.1".to_string(), "funil.etapa_repetida"),
            ("etapas.2".to_string(), "geral.obrigatorio"),
        ]
    );
    let r = funil::criar_funil(
        &b,
        &NovoFunil {
            nome: "Locação".into(),
            etapas: vec![],
        },
        &eu(),
    )
    .await;
    assert_eq!(campos(r), [("etapas".to_string(), "funil.precisa_etapa")]);
    let id = funil::criar_funil(
        &b,
        &NovoFunil {
            nome: "Locação".into(),
            etapas: vec!["Visita".into(), "Contrato".into()],
        },
        &eu(),
    )
    .await
    .unwrap();
    let f = funil::funis(&b, false).await.unwrap();
    assert_eq!(f.last().unwrap().id, id, "entra no fim da lista");
}

#[tokio::test]
async fn reordenar_com_lista_velha_e_conflito_e_lista_errada_e_recusada() {
    let b = banco().await;
    let f = funil::funis(&b, false).await.unwrap().remove(0);
    let ids: Vec<i64> = f.etapas.iter().map(|e| e.id).collect();
    let nova = funil::nova_etapa(
        &b,
        f.id,
        &NovaEtapa {
            nome: "Contrato".into(),
            dias_parado: 5,
        },
        &eu(),
    )
    .await
    .unwrap();
    // a tela carregou o funil antes da etapa nova
    let velha = OrdemEtapas {
        etapas: ids.iter().rev().copied().collect(),
        rev: f.rev,
    };
    assert_eq!(
        conflito(funil::ordenar_etapas(&b, f.id, &velha, &eu()).await),
        "geral.conflito"
    );
    let rev = f.rev + 1;
    for errada in [
        ids.clone(),
        vec![ids[0], ids[0], ids[1], ids[2], nova],
        vec![ids[0], ids[1], ids[2], ids[3], nova, 999],
    ] {
        let r = funil::ordenar_etapas(
            &b,
            f.id,
            &OrdemEtapas {
                etapas: errada,
                rev,
            },
            &eu(),
        )
        .await;
        assert_eq!(campos(r), [("etapas".to_string(), "funil.ordem_invalida")]);
    }
    let certa = vec![nova, ids[3], ids[2], ids[1], ids[0]];
    funil::ordenar_etapas(
        &b,
        f.id,
        &OrdemEtapas {
            etapas: certa.clone(),
            rev,
        },
        &eu(),
    )
    .await
    .unwrap();
    let depois: Vec<i64> = funil::funis(&b, false).await.unwrap()[0]
        .etapas
        .iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(depois, certa);
}

#[tokio::test]
async fn arquivar_etapa_com_negocio_aberto_pede_destino_e_move_cada_um_carimbando() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let e = etapas(&b).await;
    let a = abrir(&b, p, "A", 0).await;
    let c = abrir(&b, p, "B", 0).await;
    let sem = ArquivarEtapa {
        destino: None,
        rev: 1,
    };
    assert_eq!(
        campos(funil::arquivar_etapa(&b, e[0].0, &sem, &eu()).await),
        [("destino".to_string(), "funil.etapa_com_negocios")]
    );
    for ruim in [e[0].0, 999] {
        let r = funil::arquivar_etapa(
            &b,
            e[0].0,
            &ArquivarEtapa {
                destino: Some(ruim),
                rev: 1,
            },
            &eu(),
        )
        .await;
        assert_eq!(
            campos(r),
            [("destino".to_string(), "funil.destino_invalido")]
        );
    }
    funil::arquivar_etapa(
        &b,
        e[0].0,
        &ArquivarEtapa {
            destino: Some(e[1].0),
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    for id in [a, c] {
        let n = negocio::por_id(&b, id, agora()).await.unwrap();
        assert_eq!((n.etapa_nome.as_str(), n.rev), ("Qualificado", 2));
        assert_eq!(
            tipos_do_negocio(&b, id).await,
            ["negocio.aberto", "negocio.etapa"]
        );
    }
    let f = funil::funis(&b, true).await.unwrap().remove(0);
    assert!(f.etapas.last().unwrap().arquivada);
    assert_eq!(funil::funis(&b, false).await.unwrap()[0].etapas.len(), 3);
}

#[tokio::test]
async fn a_ultima_etapa_e_o_ultimo_funil_nao_se_arquivam() {
    let b = banco().await;
    let f = funil::funis(&b, false).await.unwrap().remove(0);
    for e in &f.etapas[..3] {
        funil::arquivar_etapa(
            &b,
            e.id,
            &ArquivarEtapa {
                destino: None,
                rev: e.rev,
            },
            &eu(),
        )
        .await
        .unwrap();
    }
    let ultima = &f.etapas[3];
    let r = funil::arquivar_etapa(
        &b,
        ultima.id,
        &ArquivarEtapa {
            destino: None,
            rev: ultima.rev,
        },
        &eu(),
    )
    .await;
    assert_eq!(campos(r), [("etapa".to_string(), "funil.ultima_etapa")]);
    let rev = funil::funis(&b, false).await.unwrap()[0].rev;
    assert_eq!(
        campos(funil::arquivar_funil(&b, f.id, rev, &eu()).await),
        [("funil".to_string(), "funil.ultimo")]
    );
}

#[tokio::test]
async fn funil_com_negocio_aberto_nao_se_arquiva_e_sem_ele_sai_da_lista() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let outro = funil::criar_funil(
        &b,
        &NovoFunil {
            nome: "Locação".into(),
            etapas: vec!["Visita".into()],
        },
        &eu(),
    )
    .await
    .unwrap();
    let etapa = funil::funis(&b, false).await.unwrap()[1].etapas[0].id;
    let mut n = novo(p, "Casa", 0);
    n.etapa_id = Some(etapa);
    let id = negocio::criar(&b, &n, &eu()).await.unwrap().id;
    assert_eq!(
        campos(funil::arquivar_funil(&b, outro, 1, &eu()).await),
        [("funil".to_string(), "funil.com_negocios")]
    );
    negocio::ganhar(&b, id, 1, &eu()).await.unwrap();
    funil::arquivar_funil(&b, outro, 1, &eu()).await.unwrap();
    assert_eq!(funil::funis(&b, false).await.unwrap().len(), 1);
    assert_eq!(funil::funis(&b, true).await.unwrap().len(), 2);
    // a etapa do funil arquivado nao recebe negocio
    assert_eq!(
        campos(negocio::criar(&b, &n, &eu()).await),
        [("etapa_id".to_string(), "negocio.etapa_invalida")]
    );
    // o negocio fechado la' continua legivel
    assert_eq!(
        negocio::por_id(&b, id, agora()).await.unwrap().funil_nome,
        "Locação"
    );
}

#[tokio::test]
async fn renomear_funil_e_etapa_confere_revisao_repeticao_e_limite_de_dias() {
    let b = banco().await;
    let f = funil::funis(&b, false).await.unwrap().remove(0);
    funil::alterar_funil(
        &b,
        f.id,
        &AlteraFunil {
            nome: "Vendas diretas".into(),
            rev: f.rev,
        },
        &eu(),
    )
    .await
    .unwrap();
    assert_eq!(
        conflito(
            funil::alterar_funil(
                &b,
                f.id,
                &AlteraFunil {
                    nome: "X".into(),
                    rev: f.rev
                },
                &eu()
            )
            .await
        ),
        "geral.conflito"
    );
    let e = &f.etapas[1];
    for (nome, dias, esperado) in [
        ("Novo Contato", 3, ("nome", "funil.etapa_repetida")),
        ("Qualificado", 366, ("dias_parado", "funil.dias_invalidos")),
        ("Qualificado", -1, ("dias_parado", "funil.dias_invalidos")),
    ] {
        let r = funil::alterar_etapa(
            &b,
            e.id,
            &AlteraEtapa {
                nome: nome.into(),
                dias_parado: dias,
                rev: e.rev,
            },
            &eu(),
        )
        .await;
        assert_eq!(campos(r), [(esperado.0.to_string(), esperado.1)]);
    }
    funil::alterar_etapa(
        &b,
        e.id,
        &AlteraEtapa {
            nome: "Qualificado".into(),
            dias_parado: 365,
            rev: e.rev,
        },
        &eu(),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn o_ultimo_motivo_ativo_nao_se_desativa_e_nome_repetido_e_recusado() {
    let b = banco().await;
    let ms = funil::motivos(&b).await.unwrap();
    let desligar = |nome: &str| MotivoEntrada {
        nome: nome.into(),
        pede_texto: false,
        ativo: false,
    };
    for m in &ms[..ms.len() - 1] {
        funil::alterar_motivo(&b, m.id, &desligar(&m.nome), &eu())
            .await
            .unwrap();
    }
    let ultimo = ms.last().unwrap();
    assert_eq!(
        campos(funil::alterar_motivo(&b, ultimo.id, &desligar(&ultimo.nome), &eu()).await),
        [("ativo".to_string(), "motivo.ultimo")]
    );
    let r = funil::criar_motivo(
        &b,
        &MotivoEntrada {
            nome: "OUTRO".into(),
            pede_texto: true,
            ativo: true,
        },
        &eu(),
    )
    .await;
    assert_eq!(campos(r), [("nome".to_string(), "motivo.nome_repetido")]);
    // o nome de um motivo inativo pode voltar
    funil::criar_motivo(
        &b,
        &MotivoEntrada {
            nome: "Preço".into(),
            pede_texto: false,
            ativo: true,
        },
        &eu(),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn configuracao_fica_na_trilha() {
    let b = banco().await;
    let f = funil::funis(&b, false).await.unwrap().remove(0);
    let id = funil::nova_etapa(
        &b,
        f.id,
        &NovaEtapa {
            nome: "Contrato".into(),
            dias_parado: 0,
        },
        &eu(),
    )
    .await
    .unwrap();
    let ev = evento::do_alvo(&b, "etapa", id, None, 10).await.unwrap();
    assert_eq!(ev.itens.len(), 1);
    assert_eq!(ev.itens[0].tipo, "funil.configurado");
    assert_eq!(ev.itens[0].dados["acao"], "etapa_criada");
}

#[tokio::test]
async fn o_evento_do_negocio_nao_se_altera() {
    let b = banco().await;
    let p = pessoa(&b, "Helena").await;
    let id = abrir(&b, p, "A", 0).await;
    let r = sqlx::query(
        "UPDATE evento SET dados = '{\"titulo\":\"outro\"}' WHERE alvo = 'negocio' AND alvo_id = ?",
    )
    .bind(id)
    .execute(b.pool())
    .await;
    assert!(r.is_err(), "o banco recusa alterar o evento");
}
