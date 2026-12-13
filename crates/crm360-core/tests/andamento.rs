// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O andamento do negocio e o tempo medio de cada etapa no painel, montados pelos eventos; e a lista que o tempo
//! abre, que tem de dar o mesmo numero de negocios.

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::{andamento, funil, negocio, painel, pessoa, tempo};
use crm360_tipos::negocio::{BuscaNegocios, Mover, NovoFunil, NovoNegocio};
use crm360_tipos::painel::{abrir, BuscaPainel, Painel, Periodo};
use crm360_tipos::pessoa::PessoaEntrada;
use serde_json::{json, Value};
use time::macros::datetime;
use time::OffsetDateTime;

/// Segunda, 30/11/2026, 12:00 em Brasilia.
const AGORA: OffsetDateTime = datetime!(2026-11-30 15:00 UTC);
const DIA: i64 = 86_400;

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn eu() -> Autor {
    Autor::sistema()
}

async fn executar(b: &Banco, comando: &str, binds: &[Value]) {
    let mut q = sqlx::query(sqlx::AssertSqlSafe(comando.to_string()));
    for v in binds {
        q = match v {
            Value::Null => q.bind(None::<i64>),
            Value::Number(n) => q.bind(n.as_i64().unwrap()),
            Value::String(s) => q.bind(s.clone()),
            outro => q.bind(outro.to_string()),
        };
    }
    q.execute(b.pool()).await.unwrap();
}

async fn pessoa(b: &Banco, nome: &str) -> i64 {
    pessoa::salvar(
        b,
        None,
        PessoaEntrada {
            nome: nome.into(),
            ignorar_parecidas: true,
            ..Default::default()
        },
        &eu(),
    )
    .await
    .unwrap()
    .id
}

async fn etapas(b: &Banco) -> Vec<i64> {
    funil::funis(b, false).await.unwrap()[0]
        .etapas
        .iter()
        .map(|e| e.id)
        .collect()
}

/// Um negocio aberto gravado direto, sem evento (os eventos vem de [`ev`], com a hora escolhida).
async fn negocio_sql(b: &Banco, pessoa_id: i64, etapa: i64, resp: Option<i64>, desde: &str) -> i64 {
    executar(
        b,
        "INSERT INTO negocio (pessoa_id, etapa_id, titulo, titulo_busca, valor_centavos, responsavel_id,
                              etapa_desde, criado_em, atualizado_em)
         VALUES (?1, ?2, 'Proposta', 'proposta', 100, ?3, ?4, ?4, ?4)",
        &[json!(pessoa_id), json!(etapa), json!(resp), json!(desde)],
    )
    .await;
    sqlx::query_scalar("SELECT MAX(id) FROM negocio")
        .fetch_one(b.pool())
        .await
        .unwrap()
}

async fn ev(b: &Banco, negocio_id: i64, em: &str, tipo: &str, dados: Value) {
    let pessoa_id: i64 = sqlx::query_scalar("SELECT pessoa_id FROM negocio WHERE id = ?")
        .bind(negocio_id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    executar(
        b,
        "INSERT INTO evento (em, tipo, pessoa_id, alvo, alvo_id, dados) VALUES (?1, ?2, ?3, 'negocio', ?4, ?5)",
        &[
            json!(em),
            json!(tipo),
            json!(pessoa_id),
            json!(negocio_id),
            json!(dados.to_string()),
        ],
    )
    .await;
}

async fn abriu(b: &Banco, n: i64, em: &str, etapa: i64) {
    ev(b, n, em, "negocio.aberto", json!({ "etapa_id": etapa })).await;
}

/// Muda de etapa: o evento e a linha.
async fn moveu(b: &Banco, n: i64, em: &str, de: i64, para: i64) {
    ev(
        b,
        n,
        em,
        "negocio.etapa",
        json!({ "de_id": de, "para_id": para }),
    )
    .await;
    executar(
        b,
        "UPDATE negocio SET etapa_id = ?1, etapa_desde = ?2 WHERE id = ?3",
        &[json!(para), json!(em), json!(n)],
    )
    .await;
}

async fn ganhou(b: &Banco, n: i64, em: &str) {
    ev(b, n, em, "negocio.ganho", json!({})).await;
    executar(
        b,
        "UPDATE negocio SET estado = 'ganho', fechado_em = ?1 WHERE id = ?2",
        &[json!(em), json!(n)],
    )
    .await;
}

fn novembro() -> BuscaPainel {
    BuscaPainel {
        periodo: Periodo::Personalizado,
        de: "2026-11-01".into(),
        ate: "2026-11-30".into(),
        ..Default::default()
    }
}

async fn ler(b: &Banco, q: &BuscaPainel) -> Painel {
    painel::ler(b, q, true, AGORA).await.expect("painel")
}

async fn quantos(b: &Banco, q: &BuscaNegocios) -> i64 {
    negocio::listar(b, q, AGORA)
        .await
        .expect("lista")
        .quantidade
}

/// O cenario do tempo medio (fuso de Brasilia; novembro contra os 30 dias antes, 02/10 a 31/10).
async fn cenario(b: &Banco) -> (Vec<i64>, i64) {
    let e = etapas(b).await;
    let vera = b.criar_usuario_para_teste("vera", true).await.unwrap();
    let rui = b.criar_usuario_para_teste("rui", true).await.unwrap();
    let ana = pessoa(b, "Ana").await;
    // 2 dias em e0, 1 em e1, ainda em e2
    let n1 = negocio_sql(b, ana, e[0], Some(vera), "2026-11-02T12:00:00Z").await;
    abriu(b, n1, "2026-11-02T12:00:00Z", e[0]).await;
    moveu(b, n1, "2026-11-04T12:00:00Z", e[0], e[1]).await;
    moveu(b, n1, "2026-11-05T12:00:00Z", e[1], e[2]).await;
    // 4 dias em e0, meio dia em e1 ate' ganhar
    let n2 = negocio_sql(b, ana, e[0], Some(rui), "2026-11-10T12:00:00Z").await;
    abriu(b, n2, "2026-11-10T12:00:00Z", e[0]).await;
    moveu(b, n2, "2026-11-14T12:00:00Z", e[0], e[1]).await;
    ganhou(b, n2, "2026-11-15T00:00:00Z").await;
    // 10 dias em e0, saindo no periodo anterior
    let n3 = negocio_sql(b, ana, e[0], None, "2026-10-01T12:00:00Z").await;
    abriu(b, n3, "2026-10-01T12:00:00Z", e[0]).await;
    moveu(b, n3, "2026-10-11T12:00:00Z", e[0], e[1]).await;
    // passa duas vezes por e0 (1 dia e 2 dias) e uma por e1 (1 dia)
    let n6 = negocio_sql(b, ana, e[0], None, "2026-11-20T12:00:00Z").await;
    abriu(b, n6, "2026-11-20T12:00:00Z", e[0]).await;
    moveu(b, n6, "2026-11-21T12:00:00Z", e[0], e[1]).await;
    moveu(b, n6, "2026-11-22T12:00:00Z", e[1], e[0]).await;
    moveu(b, n6, "2026-11-24T12:00:00Z", e[0], e[1]).await;
    // ficha excluida e negocio excluido nao contam
    let morta = pessoa(b, "Morta").await;
    let n4 = negocio_sql(b, morta, e[0], None, "2026-11-02T12:00:00Z").await;
    abriu(b, n4, "2026-11-02T12:00:00Z", e[0]).await;
    moveu(b, n4, "2026-11-03T12:00:00Z", e[0], e[1]).await;
    executar(
        b,
        "UPDATE pessoa SET excluido_em = '2026-11-04T00:00:00Z' WHERE id = ?1",
        &[json!(morta)],
    )
    .await;
    let n5 = negocio_sql(b, ana, e[0], None, "2026-11-02T12:00:00Z").await;
    abriu(b, n5, "2026-11-02T12:00:00Z", e[0]).await;
    moveu(b, n5, "2026-11-03T12:00:00Z", e[0], e[1]).await;
    executar(
        b,
        "UPDATE negocio SET excluido_em = '2026-11-04T00:00:00Z' WHERE id = ?1",
        &[json!(n5)],
    )
    .await;
    (e, vera)
}

#[tokio::test]
async fn tempo_medio_por_etapa_so_das_passagens_que_sairam_no_periodo() {
    let b = banco().await;
    let (e, vera) = cenario(&b).await;
    let p = ler(&b, &novembro()).await;
    let t = |id: i64| {
        p.funil
            .etapas
            .iter()
            .find(|x| x.etapa_id == id)
            .unwrap()
            .tempo
    };
    // e0: 2 + 4 + 1 + 2 dias em 4 passagens de 3 negocios; antes: os 10 dias
    assert_eq!(t(e[0]).passagens, 4);
    assert_eq!(t(e[0]).negocios, 3);
    assert_eq!(t(e[0]).media_segundos, Some(9 * DIA / 4));
    assert_eq!(t(e[0]).media_anterior_segundos, Some(10 * DIA));
    // e1: 1 + 0,5 + 1 dia; ganhar conta como saida
    assert_eq!(t(e[1]).passagens, 3);
    assert_eq!(t(e[1]).negocios, 3);
    assert_eq!(t(e[1]).media_segundos, Some(5 * DIA / 6));
    assert_eq!(t(e[1]).media_anterior_segundos, None);
    // e2: so' o que ainda esta' nela
    assert_eq!(t(e[2]).passagens, 0);
    assert_eq!(t(e[2]).media_segundos, None);

    // so' de um responsavel
    let q = BuscaPainel {
        responsavel_id: Some(vera),
        ..novembro()
    };
    let p = ler(&b, &q).await;
    let e0 = p
        .funil
        .etapas
        .iter()
        .find(|x| x.etapa_id == e[0])
        .unwrap()
        .tempo;
    assert_eq!(
        (e0.passagens, e0.negocios, e0.media_segundos),
        (1, 1, Some(2 * DIA))
    );
    assert_eq!(e0.media_anterior_segundos, None);
}

#[tokio::test]
async fn o_tempo_medio_abre_a_lista_com_o_mesmo_numero_de_negocios() {
    let b = banco().await;
    let (e, vera) = cenario(&b).await;
    for r in [None, Some(vera)] {
        let q = BuscaPainel {
            responsavel_id: r,
            ..novembro()
        };
        let p = ler(&b, &q).await;
        for et in &p.funil.etapas {
            let lista = quantos(&b, &abrir::tempo(&p.janela, r, et.etapa_id)).await;
            assert_eq!(
                lista, et.tempo.negocios,
                "etapa {} responsavel {r:?}",
                et.nome
            );
        }
    }
    // os dias sozinhos: saiu de qualquer etapa em novembro (n1, n2, n6)
    let q = BuscaNegocios {
        saiu_de: "2026-11-01".into(),
        saiu_ate: "2026-11-30".into(),
        ..Default::default()
    };
    assert_eq!(quantos(&b, &q).await, 3);
    // a etapa sozinha: qualquer dia (e0: n1, n2, n3, n6)
    let q = BuscaNegocios {
        saiu_etapa_id: Some(e[0]),
        ..Default::default()
    };
    assert_eq!(quantos(&b, &q).await, 4);
    // a beirada do dia local: 31/10 23:59:59 em Brasilia e' outubro
    let q = BuscaNegocios {
        saiu_etapa_id: Some(e[0]),
        saiu_de: "2026-10-11".into(),
        saiu_ate: "2026-10-11".into(),
        ..Default::default()
    };
    assert_eq!(quantos(&b, &q).await, 1);
    // o dia corta cada passagem, nao o negocio: em 24/11 o n6 saiu da e0, nao da e1 (que deixou em 22/11)
    let q = BuscaNegocios {
        saiu_etapa_id: Some(e[1]),
        saiu_de: "2026-11-24".into(),
        saiu_ate: "2026-11-24".into(),
        ..Default::default()
    };
    assert_eq!(quantos(&b, &q).await, 0);
    let q = BuscaNegocios {
        saiu_etapa_id: Some(e[0]),
        ..q
    };
    assert_eq!(quantos(&b, &q).await, 1);
    // ninguem saiu: lista vazia, sem erro
    let q = BuscaNegocios {
        saiu_etapa_id: Some(e[2]),
        ..Default::default()
    };
    assert_eq!(quantos(&b, &q).await, 0);
}

#[tokio::test]
async fn as_datas_de_saida_sao_conferidas() {
    let b = banco().await;
    let q = BuscaNegocios {
        saiu_de: "2026-13-01".into(),
        saiu_ate: "2026-11-01".into(),
        criado_de: "lixo".into(),
        ..Default::default()
    };
    match negocio::listar(&b, &q, AGORA).await {
        Err(Erro::Campos(p)) => {
            let campos: Vec<&str> = p.iter().map(|x| x.campo.as_str()).collect();
            assert!(campos.contains(&"saiu_de"), "{campos:?}");
            assert!(campos.contains(&"criado_de"), "{campos:?}");
        }
        outro => panic!("esperava campos, veio {outro:?}"),
    }
    let q = BuscaNegocios {
        saiu_de: "2026-11-30".into(),
        saiu_ate: "2026-11-01".into(),
        ..Default::default()
    };
    match negocio::listar(&b, &q, AGORA).await {
        Err(Erro::Campos(p)) => assert_eq!(p[0].campo, "saiu_ate"),
        outro => panic!("esperava campos, veio {outro:?}"),
    }
}

#[tokio::test]
async fn andamento_do_negocio_aberto_com_prazo() {
    let b = banco().await;
    let e = etapas(&b).await;
    executar(
        &b,
        "UPDATE etapa SET dias_parado = 5 WHERE id = ?1",
        &[json!(e[0])],
    )
    .await;
    let ana = pessoa(&b, "Ana").await;
    let n = negocio_sql(&b, ana, e[0], None, "2026-11-20T12:00:00Z").await;
    abriu(&b, n, "2026-11-20T12:00:00Z", e[0]).await;
    moveu(&b, n, "2026-11-21T12:00:00Z", e[0], e[1]).await;
    moveu(&b, n, "2026-11-22T12:00:00Z", e[1], e[0]).await;
    moveu(&b, n, "2026-11-24T12:00:00Z", e[1], e[0]).await; // de uma etapa em que nao estava: sem passagem inventada
    let a = andamento::do_negocio(&b, n, AGORA).await.unwrap();
    assert_eq!(
        a.etapas.iter().map(|x| x.etapa_id).collect::<Vec<_>>(),
        e,
        "as etapas do funil, na ordem"
    );
    assert!(a.outras.is_empty());
    let e0 = &a.etapas[0];
    assert!(e0.atual);
    // a passagem 20->21 e a atual, que vem da linha (24/11 12:00 ate' agora: 6 dias e 3 horas)
    assert_eq!(e0.passagens.len(), 2);
    assert_eq!(e0.passagens[1].entrou, "2026-11-24T12:00:00Z");
    assert_eq!(e0.passagens[1].saiu, None);
    assert_eq!(e0.segundos, DIA + 6 * DIA + 3 * 3600);
    // 24/11 a 30/11 = 6 dias na etapa, limite 5: venceu ha' 1 dia
    assert_eq!(e0.dias_parado, 5);
    assert_eq!(e0.dias_restantes, Some(-1));
    let e1 = &a.etapas[1];
    assert!(!e1.atual);
    assert_eq!(e1.passagens.len(), 1);
    assert_eq!(e1.segundos, DIA);
    assert_eq!(e1.dias_restantes, None);
    assert!(a.etapas[2].passagens.is_empty());
}

#[tokio::test]
async fn andamento_de_negocio_fechado_de_outro_funil_e_sem_evento() {
    let b = banco().await;
    let e = etapas(&b).await;
    let nome_vendas = funil::funis(&b, false).await.unwrap()[0].nome.clone();
    let pos = funil::criar_funil(
        &b,
        &NovoFunil {
            nome: "Pos-venda".into(),
            etapas: vec!["Entrega".into(), "Suporte".into()],
        },
        &eu(),
    )
    .await
    .unwrap();
    let x = funil::funis(&b, false)
        .await
        .unwrap()
        .into_iter()
        .find(|f| f.id == pos)
        .unwrap()
        .etapas;
    let ana = pessoa(&b, "Ana").await;

    // mudou de funil: as etapas sao as do funil novo; a de antes vai para `outras`
    let n = negocio_sql(&b, ana, e[0], None, "2026-11-01T12:00:00Z").await;
    abriu(&b, n, "2026-11-01T12:00:00Z", e[0]).await;
    moveu(&b, n, "2026-11-02T12:00:00Z", e[0], x[0].id).await;
    let a = andamento::do_negocio(&b, n, AGORA).await.unwrap();
    assert_eq!(a.etapas.len(), 2);
    assert!(a.etapas[0].atual);
    assert_eq!(a.etapas[0].funil_nome, "Pos-venda");
    assert_eq!(a.etapas[0].dias_restantes, None, "etapa sem limite");
    assert_eq!(a.outras.len(), 1);
    assert_eq!(a.outras[0].etapa_id, e[0]);
    assert_eq!(a.outras[0].funil_nome, nome_vendas);
    assert_eq!(a.outras[0].segundos, DIA);
    assert!(!a.outras[0].atual);
    // ida e volta entre os funis: a etapa de fora aparece uma vez, com as duas passagens
    moveu(&b, n, "2026-11-03T12:00:00Z", x[0].id, e[0]).await;
    moveu(&b, n, "2026-11-05T12:00:00Z", e[0], x[0].id).await;
    let a = andamento::do_negocio(&b, n, AGORA).await.unwrap();
    assert_eq!(a.outras.len(), 1);
    assert_eq!(a.outras[0].passagens.len(), 2);
    assert_eq!(a.outras[0].segundos, 3 * DIA);

    // fechado: nenhuma etapa atual; o tempo ate' ganhar conta na etapa
    let g = negocio_sql(&b, ana, e[0], None, "2026-11-01T12:00:00Z").await;
    abriu(&b, g, "2026-11-01T12:00:00Z", e[0]).await;
    ganhou(&b, g, "2026-11-03T12:00:00Z").await;
    let a = andamento::do_negocio(&b, g, AGORA).await.unwrap();
    assert!(a.etapas.iter().all(|x| !x.atual));
    assert_eq!(a.etapas[0].passagens.len(), 1);
    assert_eq!(a.etapas[0].segundos, 2 * DIA);
    assert_eq!(
        a.etapas[0].passagens[0].saiu.as_deref(),
        Some("2026-11-03T12:00:00Z")
    );

    // sem evento nenhum (o negocio de exemplo): a passagem atual sai da linha
    let s = negocio_sql(&b, ana, e[1], None, "2026-11-28T12:00:00Z").await;
    let a = andamento::do_negocio(&b, s, AGORA).await.unwrap();
    let e1 = a.etapas.iter().find(|x| x.etapa_id == e[1]).unwrap();
    assert!(e1.atual);
    assert_eq!(e1.passagens.len(), 1);
    assert_eq!(e1.segundos, 2 * DIA + 3 * 3600);

    // negocio que nao existe
    assert!(matches!(
        andamento::do_negocio(&b, 999_999, AGORA).await,
        Err(Erro::NaoEncontrado)
    ));
}

#[tokio::test]
async fn pelo_caminho_de_verdade_o_painel_ve_a_passagem() {
    let b = banco().await;
    let e = etapas(&b).await;
    let ana = pessoa(&b, "Ana").await;
    let g = negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: ana,
            titulo: "Kit".into(),
            etapa_id: Some(e[0]),
            ..Default::default()
        },
        &eu(),
    )
    .await
    .unwrap();
    let g = negocio::mover(
        &b,
        g.id,
        &Mover {
            etapa_id: e[1],
            rev: g.rev,
        },
        &eu(),
    )
    .await
    .unwrap();
    negocio::ganhar(&b, g.id, g.rev, &eu()).await.unwrap();
    let agora = tempo::agora();
    let q = BuscaPainel {
        periodo: Periodo::Dias7,
        ..Default::default()
    };
    let p = painel::ler(&b, &q, false, agora).await.unwrap();
    for id in [e[0], e[1]] {
        let et = p.funil.etapas.iter().find(|x| x.etapa_id == id).unwrap();
        assert_eq!(
            (et.tempo.passagens, et.tempo.negocios),
            (1, 1),
            "{}",
            et.nome
        );
        let l = negocio::listar(&b, &abrir::tempo(&p.janela, None, id), agora)
            .await
            .unwrap();
        assert_eq!(l.quantidade, 1);
        assert_eq!(l.itens[0].id, g.id);
    }
    let a = andamento::do_negocio(&b, g.id, agora).await.unwrap();
    assert_eq!(a.etapas[0].passagens.len(), 1);
    assert_eq!(a.etapas[1].passagens.len(), 1);
    assert!(a.etapas.iter().all(|x| !x.atual));
}
