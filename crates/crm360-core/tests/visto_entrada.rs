// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A fila de entradas em "quem viu": quem tria ve o contato de quem mandou, entao cada entrada que vem na tela fica
//! registrada por usuario e dia, com as mesmas travas da ficha. Telefones e e-mails: ficticios.

use crm360_core::banco::Banco;
use crm360_core::evento::Autor;
use crm360_core::{entrada, tempo, visto};
use crm360_tipos::acesso::BuscaVistos;
use crm360_tipos::entrada::{Aceitar, AlteraOrigem, Envio, NovaOrigem, TipoOrigem};
use time::macros::datetime;

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

async fn usuario(b: &Banco, login: &str) -> i64 {
    b.criar_usuario_para_teste(login, true).await.unwrap()
}

/// Um canal webhook ligado.
async fn canal(b: &Banco) -> i64 {
    let c = entrada::criar_origem(
        b,
        &NovaOrigem {
            tipo: TipoOrigem::Webhook,
            nome: "Site".into(),
            pede_marketing: false,
            sites: Vec::new(),
        },
        &Autor::sistema(),
        tempo::agora(),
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
            pede_marketing: false,
            rev: o.rev,
        },
        &Autor::sistema(),
        tempo::agora(),
    )
    .await
    .unwrap();
    o.id
}

async fn receber(b: &Banco, origem: i64, nome: &str, telefone: &str) -> i64 {
    let e = Envio {
        nome: nome.into(),
        telefone: telefone.into(),
        email: "contato@exemplo.com.br".into(),
        ..Default::default()
    };
    entrada::receber(b, origem, "", &e, tempo::agora())
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn cada_entrada_na_tela_conta_uma_linha_por_usuario_e_dia() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let bia = usuario(&b, "bia").await;
    let o = canal(&b).await;
    let e1 = receber(&b, o, "Helena Prado", "(34) 99999-0001").await;
    let e2 = receber(&b, o, "Maria Lima", "(34) 99999-0002").await;

    visto::entradas(&b, ana, &[e1, e2], datetime!(2026-11-26 12:00 UTC))
        .await
        .unwrap();
    // 02:30 UTC do dia 27 ainda e' dia 26 em Brasilia
    visto::entradas(&b, ana, &[e1], datetime!(2026-11-27 02:30 UTC))
        .await
        .unwrap();
    visto::entradas(&b, bia, &[e2], datetime!(2026-11-27 13:00 UTC))
        .await
        .unwrap();
    // id que nao existe nao vira linha nem erro; lista vazia nao faz nada
    visto::entradas(&b, bia, &[999_999], datetime!(2026-11-27 13:00 UTC))
        .await
        .unwrap();
    visto::entradas(&b, bia, &[], datetime!(2026-11-27 13:00 UTC))
        .await
        .unwrap();

    let r = visto::relatorio(&b, &BuscaVistos::default()).await.unwrap();
    let linhas: Vec<(String, i64, i64, i64)> = r
        .entradas
        .iter()
        .map(|v| (v.dia.clone(), v.usuario_id, v.entrada_id, v.vezes))
        .collect();
    assert_eq!(
        linhas,
        [
            ("2026-11-27".into(), bia, e2, 1),
            ("2026-11-26".into(), ana, e1, 2),
            ("2026-11-26".into(), ana, e2, 1),
        ]
    );
    let dia26 = &r.entradas[1];
    assert_eq!(dia26.primeiro_em, "2026-11-26T12:00:00Z");
    assert_eq!(dia26.ultimo_em, "2026-11-27T02:30:00Z");
    assert_eq!(dia26.usuario_nome, "ana");
    assert_eq!(dia26.entrada_nome, "Helena Prado");
    assert_eq!(dia26.pessoa_id, None);
    assert!(r.fichas.is_empty() && r.listas.is_empty());
    assert!(!r.cortado);

    let so_bia = visto::relatorio(
        &b,
        &BuscaVistos {
            usuario_id: Some(bia),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(so_bia.entradas.len(), 1);
    let periodo = visto::relatorio(
        &b,
        &BuscaVistos {
            desde: Some("2026-11-27".into()),
            ate: Some("2026-11-27".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(periodo.entradas.len(), 1);
    let ate26 = visto::relatorio(
        &b,
        &BuscaVistos {
            ate: Some("2026-11-26".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(ate26.entradas.len(), 2);
}

#[tokio::test]
async fn entrada_anonimizada_nao_conta_e_a_vista_antes_mostra_o_marcador() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let o = canal(&b).await;
    let e1 = receber(&b, o, "Helena Prado", "(34) 99999-0001").await;
    let e2 = receber(&b, o, "Maria Lima", "(34) 99999-0002").await;
    visto::entradas(&b, ana, &[e1], datetime!(2026-11-26 12:00 UTC))
        .await
        .unwrap();
    for id in [e1, e2] {
        sqlx::query(
            "UPDATE entrada SET nome = '[anonimizado]', anonimizada_em = '2026-11-26T13:00:00Z' WHERE id = ?",
        )
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
    }
    // a tela que mostra a anonimizada nao mostra dado pessoal: nao conta
    visto::entradas(&b, ana, &[e1, e2], datetime!(2026-11-26 14:00 UTC))
        .await
        .unwrap();
    let r = visto::relatorio(&b, &BuscaVistos::default()).await.unwrap();
    assert_eq!(r.entradas.len(), 1, "{:?}", r.entradas);
    assert_eq!(r.entradas[0].entrada_id, e1);
    assert_eq!(r.entradas[0].vezes, 1);
    assert_eq!(r.entradas[0].ultimo_em, "2026-11-26T12:00:00Z");
    assert_eq!(r.entradas[0].entrada_nome, "[anonimizado]");
}

#[tokio::test]
async fn filtro_por_ficha_traz_as_entradas_que_viraram_ela() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let o = canal(&b).await;
    let e1 = receber(&b, o, "Helena Prado", "(34) 99999-0001").await;
    let e2 = receber(&b, o, "Maria Lima", "(34) 99999-0002").await;
    visto::entradas(&b, ana, &[e1, e2], datetime!(2026-11-26 12:00 UTC))
        .await
        .unwrap();
    let rev = entrada::por_id(&b, e1).await.unwrap().rev;
    let d = entrada::aceitar(
        &b,
        e1,
        &Aceitar {
            rev,
            ..Default::default()
        },
        &Autor::usuario(ana),
    )
    .await
    .unwrap();
    let p = d.pessoa_id.expect("aceita vira ficha");
    let r = visto::relatorio(
        &b,
        &BuscaVistos {
            pessoa_id: Some(p),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(r.entradas.len(), 1, "{:?}", r.entradas);
    assert_eq!(r.entradas[0].entrada_id, e1);
    assert_eq!(r.entradas[0].pessoa_id, Some(p));
    assert!(r.listas.is_empty(), "filtro por ficha nao traz a lista");
}

#[tokio::test]
async fn registro_da_entrada_vista_so_cresce_e_guarda_um_ano() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let o = canal(&b).await;
    let e1 = receber(&b, o, "Helena Prado", "(34) 99999-0001").await;
    visto::entradas(&b, ana, &[e1], datetime!(2025-11-20 12:00 UTC))
        .await
        .unwrap();
    for sql in [
        "UPDATE visto_entrada SET vezes = 0",
        "UPDATE visto_entrada SET entrada_id = entrada_id + 1",
        "UPDATE visto_entrada SET usuario_id = usuario_id + 1",
        "UPDATE visto_entrada SET dia = '2025-11-21'",
        "UPDATE visto_entrada SET primeiro_em = '2020-01-01T00:00:00Z'",
        "UPDATE visto_entrada SET ultimo_em = '2020-01-01T00:00:00Z'",
        "DELETE FROM visto_entrada",
    ] {
        let e = sqlx::query(sql).execute(b.pool()).await;
        let msg = format!("{e:?}");
        assert!(
            msg.contains("visto_so_cresce") || msg.contains("visto_na_guarda"),
            "{sql}: {msg}"
        );
    }
    assert_eq!(
        visto::expurgar(&b, datetime!(2026-11-19 12:00 UTC))
            .await
            .unwrap(),
        0
    );
    // passou um ano: o primeiro registro do dia novo leva o vencido
    visto::entradas(&b, ana, &[e1], datetime!(2026-11-26 12:00 UTC))
        .await
        .unwrap();
    let r = visto::relatorio(&b, &BuscaVistos::default()).await.unwrap();
    assert_eq!(r.entradas.len(), 1, "{:?}", r.entradas);
    assert_eq!(r.entradas[0].dia, "2026-11-26");
}

/// Quem viu a ficha que depois se juntou a outra viu a mesma pessoa: o filtro pela que ficou mostra.
#[tokio::test]
async fn filtro_por_ficha_traz_quem_viu_a_que_se_juntou_a_ela() {
    use crm360_core::{mescla, pessoa};
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let mut fichas = Vec::new();
    for nome in ["Helena Prado", "Helena P."] {
        let e = crm360_tipos::pessoa::PessoaEntrada {
            nome: nome.into(),
            ignorar_parecidas: true,
            ..Default::default()
        };
        fichas.push(
            pessoa::salvar(&b, None, e, &Autor::sistema())
                .await
                .unwrap()
                .id,
        );
    }
    let agora = datetime!(2026-11-26 12:00 UTC);
    visto::ficha(&b, ana, fichas[1], agora).await.unwrap();
    let mut p = crm360_tipos::mescla::PedidoMescla {
        ficou_id: fichas[0],
        saiu_id: fichas[1],
        ..Default::default()
    };
    p.hash = mescla::planejar(&b, &p).await.unwrap().hash;
    mescla::mesclar(&b, &p, &Autor::sistema(), agora)
        .await
        .unwrap();
    let r = visto::relatorio(
        &b,
        &BuscaVistos {
            pessoa_id: Some(fichas[0]),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let vistas: Vec<i64> = r.fichas.iter().map(|v| v.pessoa_id).collect();
    assert_eq!(vistas, [fichas[1]]);
}
