// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Registro por tipo na linha do tempo: a nota ganha o meio (ligacao, WhatsApp, visita, e-mail, reuniao), sem mexer
//! nas antigas. Cada teste num banco novo em memoria.

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::pessoa::{self, Visao};
use crm360_tipos::pessoa::{ContagemRegistro, GrupoEvento, PessoaEntrada, TipoRegistro};
use time::macros::datetime;
use time::OffsetDateTime;

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn eu() -> Autor {
    Autor::sistema()
}

fn agora() -> OffsetDateTime {
    datetime!(2026-12-02 15:00 UTC)
}

async fn helena(b: &Banco) -> i64 {
    let p = PessoaEntrada {
        nome: "Helena Prado".into(),
        ..Default::default()
    };
    pessoa::salvar(b, None, p, &eu()).await.unwrap().id
}

async fn registrar(b: &Banco, id: i64, texto: &str, tipo: TipoRegistro) -> i64 {
    pessoa::registro(b, id, texto, tipo, "", &eu())
        .await
        .unwrap()
}

#[test]
fn o_codigo_vai_e_volta_e_a_nota_e_o_padrao() {
    for t in TipoRegistro::TODOS {
        assert_eq!(TipoRegistro::do_codigo(t.codigo()), Some(t));
    }
    assert_eq!(TipoRegistro::default(), TipoRegistro::Nota);
    assert_eq!(TipoRegistro::do_codigo("outro"), None);
    let serie = serde_json::to_value(TipoRegistro::Ligacao).unwrap();
    assert_eq!(serie, "ligacao");
}

#[tokio::test]
async fn o_meio_vai_no_evento_e_a_nota_fica_como_sempre_foi() {
    let b = banco().await;
    let id = helena(&b).await;
    let ligacao = registrar(&b, id, "confirmou a entrega", TipoRegistro::Ligacao).await;
    let nota = registrar(&b, id, "prefere de manha", TipoRegistro::Nota).await;
    let antiga = pessoa::nota(&b, id, "nota pelo caminho antigo", &eu())
        .await
        .unwrap();

    let p = pessoa::eventos(&b, id, None, 50).await.unwrap();
    let ev = |x: i64| p.itens.iter().find(|e| e.id == x).unwrap();
    assert_eq!(
        ev(ligacao).tipo,
        "pessoa.nota",
        "o registro e' uma nota: conta como contato e tudo que vale para ela"
    );
    assert_eq!(ev(ligacao).dados["tipo"], "ligacao");
    assert_eq!(ev(ligacao).dados["texto"], "confirmou a entrega");
    // a nota nao grava o meio: igual as que ja' existiam
    assert!(ev(nota).dados.get("tipo").is_none(), "{}", ev(nota).dados);
    assert!(
        ev(antiga).dados.get("tipo").is_none(),
        "{}",
        ev(antiga).dados
    );
}

#[tokio::test]
async fn o_registro_conta_como_contato() {
    let b = banco().await;
    let id = helena(&b).await;
    let antes = pessoa::ficha(&b, id, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert_eq!(antes.resumo.ultimo_contato, None);
    registrar(&b, id, "visitou a loja", TipoRegistro::Visita).await;
    let depois = pessoa::ficha(&b, id, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert!(depois.resumo.ultimo_contato.is_some());
}

#[tokio::test]
async fn texto_vazio_e_recusado_em_qualquer_meio() {
    let b = banco().await;
    let id = helena(&b).await;
    for t in TipoRegistro::TODOS {
        assert!(
            pessoa::registro(&b, id, "   ", t, "", &eu()).await.is_err(),
            "{t:?}"
        );
    }
}

#[tokio::test]
async fn o_filtro_por_meio_traz_so_ele_e_o_cursor_anda_dentro_dele() {
    let b = banco().await;
    let id = helena(&b).await;
    registrar(&b, id, "l1", TipoRegistro::Ligacao).await;
    registrar(&b, id, "n1", TipoRegistro::Nota).await;
    registrar(&b, id, "l2", TipoRegistro::Ligacao).await;
    pessoa::nota(&b, id, "n2", &eu()).await.unwrap();
    registrar(&b, id, "v1", TipoRegistro::Visita).await;
    registrar(&b, id, "l3", TipoRegistro::Ligacao).await;
    let tudo = Visao { ver_pii: true };
    let textos = |p: &crm360_tipos::pessoa::Pagina<crm360_tipos::pessoa::Evento>| -> Vec<String> {
        p.itens
            .iter()
            .map(|e| e.dados["texto"].as_str().unwrap().to_string())
            .collect()
    };

    let l1 = pessoa::eventos_filtrados(&b, id, None, Some(TipoRegistro::Ligacao), None, 2, tudo)
        .await
        .unwrap();
    assert_eq!(textos(&l1), ["l3", "l2"]);
    let l2 = pessoa::eventos_filtrados(
        &b,
        id,
        None,
        Some(TipoRegistro::Ligacao),
        l1.proxima,
        2,
        tudo,
    )
    .await
    .unwrap();
    assert_eq!(textos(&l2), ["l1"]);
    assert_eq!(l2.proxima, None);

    // "nota" = as sem meio (as antigas inclusive), nunca o cadastro nem as outras
    let n = pessoa::eventos_filtrados(&b, id, None, Some(TipoRegistro::Nota), None, 50, tudo)
        .await
        .unwrap();
    assert_eq!(textos(&n), ["n2", "n1"]);

    // com o grupo junto: o meio e' dentro das notas; num grupo sem notas, nada
    let g = pessoa::eventos_filtrados(
        &b,
        id,
        Some(GrupoEvento::Notas),
        Some(TipoRegistro::Visita),
        None,
        50,
        tudo,
    )
    .await
    .unwrap();
    assert_eq!(textos(&g), ["v1"]);
    let nada = pessoa::eventos_filtrados(
        &b,
        id,
        Some(GrupoEvento::Mudancas),
        Some(TipoRegistro::Visita),
        None,
        50,
        tudo,
    )
    .await
    .unwrap();
    assert!(nada.itens.is_empty());

    // sem filtro de meio, tudo como antes
    let todos = pessoa::eventos_filtrados(&b, id, Some(GrupoEvento::Notas), None, None, 50, tudo)
        .await
        .unwrap();
    assert_eq!(todos.itens.len(), 6);
}

#[tokio::test]
async fn o_resumo_conta_cada_meio_e_nao_lista_o_que_e_zero() {
    let b = banco().await;
    let id = helena(&b).await;
    let vazio = pessoa::ficha(&b, id, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert!(
        vazio.resumo.registros.is_empty(),
        "{:?}",
        vazio.resumo.registros
    );

    registrar(&b, id, "l1", TipoRegistro::Ligacao).await;
    registrar(&b, id, "l2", TipoRegistro::Ligacao).await;
    registrar(&b, id, "v1", TipoRegistro::Visita).await;
    pessoa::nota(&b, id, "n1", &eu()).await.unwrap();
    let f = pessoa::ficha(&b, id, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    // na ordem da tela (a de TipoRegistro::TODOS)
    assert_eq!(
        f.resumo.registros,
        [
            ContagemRegistro {
                tipo: TipoRegistro::Nota,
                quantos: 1
            },
            ContagemRegistro {
                tipo: TipoRegistro::Ligacao,
                quantos: 2
            },
            ContagemRegistro {
                tipo: TipoRegistro::Visita,
                quantos: 1
            },
        ]
    );
    assert_eq!(f.resumo.notas, 4, "o grupo notas segue contando todos");
}

#[tokio::test]
async fn quem_nao_ve_dado_pessoal_ve_o_meio_e_nao_o_texto() {
    let b = banco().await;
    let id = helena(&b).await;
    registrar(&b, id, "falou da doenca da mae", TipoRegistro::Ligacao).await;
    let p = pessoa::eventos_filtrados(
        &b,
        id,
        None,
        Some(TipoRegistro::Ligacao),
        None,
        50,
        Visao { ver_pii: false },
    )
    .await
    .unwrap();
    assert_eq!(p.itens.len(), 1);
    let e = &p.itens[0];
    assert_eq!(e.dados["tipo"], "ligacao");
    assert!(e.dados.get("texto").is_none(), "{}", e.dados);
    assert!(e.oculto);
}

#[tokio::test]
async fn repetir_a_nota_sem_resposta_nao_grava_duas() {
    let b = banco().await;
    let id = helena(&b).await;
    let nota = |chave: &'static str| {
        let b = b.clone();
        async move { pessoa::registro(&b, id, "ligou", TipoRegistro::Ligacao, chave, &eu()).await }
    };
    let primeira = nota("k1").await.unwrap();
    assert_eq!(nota("k1").await.unwrap(), primeira);
    // a mesma chave noutra ficha, ou com outro texto, nao diz que gravou
    let outra = pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            nome: "Caio".into(),
            ..Default::default()
        },
        &eu(),
    )
    .await
    .unwrap()
    .id;
    for (ficha, texto) in [(outra, "ligou"), (id, "ligou de novo")] {
        let r = pessoa::registro(&b, ficha, texto, TipoRegistro::Ligacao, "k1", &eu()).await;
        assert!(
            matches!(r, Err(Erro::Conflito("geral.chave_repetida"))),
            "{r:?}"
        );
    }
    // outro pedido, ou sem chave: a mesma nota de novo e' vontade da pessoa
    assert_ne!(nota("k2").await.unwrap(), primeira);
    assert_ne!(nota("").await.unwrap(), nota("").await.unwrap());
    // a busca pela chave e' pelo indice: vale por mais eventos que venham depois
    let plano: Vec<(i64, i64, i64, String)> = sqlx::query_as(
        "EXPLAIN QUERY PLAN SELECT id FROM evento WHERE json_extract(dados, '$.chave_pedido') = 'k1'
             AND tipo = 'pessoa.nota' AND usuario_id IS NULL ORDER BY id DESC LIMIT 1",
    )
    .fetch_all(b.pool())
    .await
    .unwrap();
    assert!(plano[0].3.contains("evento_chave_pedido"), "{plano:?}");
    assert!(
        nota("012345678901234567890123456789012345678901234567890123456789012345")
            .await
            .is_err()
    );
}

/// A ficha so' com o nome nao tem contato que acuse a repetida: quem segura o segundo pedido e' a chave.
#[tokio::test]
async fn repetir_a_ficha_nova_sem_resposta_nao_cria_duas() {
    let b = banco().await;
    let maria = |chave: &str| PessoaEntrada {
        nome: "Maria Souza".into(),
        chave_pedido: chave.into(),
        ..Default::default()
    };
    let eu = Autor::sistema();
    let g = pessoa::salvar(&b, None, maria("k1"), &eu).await.unwrap();
    assert_eq!(pessoa::salvar(&b, None, maria("k1"), &eu).await.unwrap(), g);
    let outra = pessoa::salvar(&b, None, maria("k2"), &eu).await.unwrap();
    assert_ne!(outra.id, g.id, "outra chave: outra Maria Souza");
}
