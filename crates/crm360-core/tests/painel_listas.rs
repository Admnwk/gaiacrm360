// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O numero de cada cartao do painel e' o numero da lista que ele abre: o filtro sai de `painel::abrir` (o mesmo que
//! a tela usa) e a lista de negocios ou a contagem de pessoas tem que dar o mesmo. Mais os filtros novos das duas
//! listas, cada um sozinho.

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::pessoa::Visao;
use crm360_core::{funil, negocio, painel, pessoa};
use crm360_tipos::negocio::{BuscaNegocios, EstadoNegocio, NovoNegocio, Perder};
use crm360_tipos::painel::{abrir, BuscaPainel, Painel, Periodo};
use crm360_tipos::pessoa::{BuscaPessoas, Estagio, FaixaContato, PessoaEntrada};
use time::macros::datetime;
use time::OffsetDateTime;

/// Segunda, 30/11/2026, 12:00 em Brasilia.
const AGORA: OffsetDateTime = datetime!(2026-11-30 15:00 UTC);
const TUDO: Visao = Visao { ver_pii: true };

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn eu() -> Autor {
    Autor::sistema()
}

fn campos<T: std::fmt::Debug>(r: Result<T, Erro>) -> Vec<(String, &'static str)> {
    match r {
        Err(Erro::Campos(p)) => p.into_iter().map(|p| (p.campo, p.codigo)).collect(),
        outro => panic!("esperava campos, veio {outro:?}"),
    }
}

async fn usuario(b: &Banco, login: &str) -> i64 {
    b.criar_usuario_para_teste(login, true).await.unwrap()
}

async fn pessoa_com(b: &Banco, nome: &str, f: impl FnOnce(&mut PessoaEntrada)) -> i64 {
    let mut e = PessoaEntrada {
        nome: nome.into(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    f(&mut e);
    pessoa::salvar(b, None, e, &eu()).await.unwrap().id
}

async fn sql(b: &Banco, comando: &str, id: i64, valor: &str) {
    sqlx::query(sqlx::AssertSqlSafe(comando.to_string()))
        .bind(valor)
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
}

async fn cadastrada_em(b: &Banco, id: i64, em: &str) {
    sql(b, "UPDATE pessoa SET criado_em = ? WHERE id = ?", id, em).await;
}

async fn etapas(b: &Banco) -> Vec<i64> {
    funil::funis(b, false).await.unwrap()[0]
        .etapas
        .iter()
        .map(|e| e.id)
        .collect()
}

async fn motivos(b: &Banco) -> Vec<i64> {
    funil::motivos(b)
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect()
}

async fn negocio_em(
    b: &Banco,
    pessoa_id: i64,
    etapa_id: i64,
    valor: i64,
    responsavel: Option<i64>,
    criado_em: &str,
) -> (i64, i64) {
    let g = negocio::criar(
        b,
        &NovoNegocio {
            pessoa_id,
            titulo: "Proposta".into(),
            valor_centavos: valor,
            etapa_id: Some(etapa_id),
            responsavel_id: responsavel,
            ..Default::default()
        },
        &eu(),
    )
    .await
    .unwrap();
    sql(
        b,
        "UPDATE negocio SET criado_em = ?1, etapa_desde = ?1 WHERE id = ?2",
        g.id,
        criado_em,
    )
    .await;
    (g.id, g.rev)
}

async fn ganho_em(b: &Banco, (id, rev): (i64, i64), em: &str) {
    negocio::ganhar(b, id, rev, &eu()).await.unwrap();
    sql(b, "UPDATE negocio SET fechado_em = ? WHERE id = ?", id, em).await;
}

async fn perdido_em(b: &Banco, (id, rev): (i64, i64), motivo_id: i64, em: &str) {
    negocio::perder(
        b,
        id,
        &Perder {
            motivo_id,
            texto: "x".into(),
            rev,
        },
        &eu(),
    )
    .await
    .unwrap();
    sql(b, "UPDATE negocio SET fechado_em = ? WHERE id = ?", id, em).await;
}

async fn negocios(b: &Banco, q: &BuscaNegocios) -> (i64, i64) {
    let l = negocio::listar(b, q, AGORA)
        .await
        .expect("lista de negocios");
    (l.quantidade, l.total_centavos)
}

async fn pessoas(b: &Banco, q: &BuscaPessoas) -> i64 {
    pessoa::contar(b, q, TUDO, AGORA)
        .await
        .expect("contagem de pessoas")
}

async fn nomes(b: &Banco, q: &BuscaPessoas) -> Vec<String> {
    let mut v: Vec<String> = pessoa::listar(b, q, TUDO, AGORA)
        .await
        .unwrap()
        .itens
        .into_iter()
        .map(|p| p.nome)
        .collect();
    v.sort();
    v
}

/// Dados de todos os blocos, com dois vendedores, sem responsavel, beiradas do dia local e ficha excluida.
async fn cenario(b: &Banco) -> (i64, i64) {
    let e = etapas(b).await;
    let m = motivos(b).await;
    let vera = usuario(b, "vera").await;
    let rui = usuario(b, "rui").await;
    let ana = pessoa_com(b, "Ana", |x| x.origem = "site".into()).await;
    cadastrada_em(b, ana, "2026-11-05T12:00:00Z").await;
    let bia = pessoa_com(b, "Bia", |x| {
        x.origem = "site".into();
        x.responsavel_id = Some(vera);
    })
    .await;
    cadastrada_em(b, bia, "2026-11-01T03:00:00Z").await; // 1o/11 00:00 local: entra
    let caio = pessoa_com(b, "Caio", |x| x.responsavel_id = Some(rui)).await;
    cadastrada_em(b, caio, "2026-11-01T02:59:59Z").await; // 31/10 local: fica fora
    let duda = pessoa_com(b, "Duda", |x| x.origem = "feira".into()).await;
    cadastrada_em(b, duda, "2026-11-30T14:00:00Z").await;
    b.registrar_nota_em_para_teste(ana, "2026-11-29T12:00:00Z")
        .await
        .unwrap();
    b.registrar_nota_em_para_teste(bia, "2026-10-15T12:00:00Z")
        .await
        .unwrap();
    b.registrar_nota_em_para_teste(caio, "2026-06-01T12:00:00Z")
        .await
        .unwrap();
    // ficha excluida: nada dela conta
    let morta = pessoa_com(b, "Morta", |x| x.origem = "site".into()).await;
    cadastrada_em(b, morta, "2026-11-10T12:00:00Z").await;
    ganho_em(
        b,
        negocio_em(b, morta, e[0], 999, Some(vera), "2026-11-10T12:00:00Z").await,
        "2026-11-11T12:00:00Z",
    )
    .await;
    // ganhos: um no 1o minuto do periodo, um no ultimo do anterior
    ganho_em(
        b,
        negocio_em(b, ana, e[0], 1000, Some(vera), "2026-11-02T12:00:00Z").await,
        "2026-11-01T03:00:00Z",
    )
    .await;
    ganho_em(
        b,
        negocio_em(b, ana, e[1], 2500, Some(rui), "2026-10-20T12:00:00Z").await,
        "2026-11-20T12:00:00Z",
    )
    .await;
    ganho_em(
        b,
        negocio_em(b, bia, e[1], 7000, None, "2026-10-20T12:00:00Z").await,
        "2026-11-01T02:59:59Z",
    )
    .await;
    // perdidos por dois motivos
    perdido_em(
        b,
        negocio_em(b, bia, e[0], 300, Some(vera), "2026-11-03T12:00:00Z").await,
        m[0],
        "2026-11-04T12:00:00Z",
    )
    .await;
    perdido_em(
        b,
        negocio_em(b, caio, e[0], 400, Some(rui), "2026-11-03T12:00:00Z").await,
        m[1],
        "2026-11-05T12:00:00Z",
    )
    .await;
    perdido_em(
        b,
        negocio_em(b, caio, e[0], 500, None, "2026-11-03T12:00:00Z").await,
        m[1],
        "2026-11-06T12:00:00Z",
    )
    .await;
    // abertos: parado ("novo" tem limite de 3 dias), novo de hoje, sem responsavel
    negocio_em(b, ana, e[0], 50, Some(vera), "2026-11-10T12:00:00Z").await;
    negocio_em(b, duda, e[0], 60, Some(rui), "2026-11-30T12:00:00Z").await;
    negocio_em(b, duda, e[2], 70, None, "2026-10-01T12:00:00Z").await;
    sql(
        b,
        "UPDATE pessoa SET excluido_em = ? WHERE id = ?",
        morta,
        "2026-11-30T14:00:00Z",
    )
    .await;
    (vera, rui)
}

/// Confere todo numero do painel contra a lista que o cartao dele abre.
async fn confere(b: &Banco, p: &Painel, responsavel: Option<i64>) {
    let j = &p.janela;
    let f = &p.fechados;
    assert_eq!(
        negocios(b, &abrir::fechados(j, responsavel, EstadoNegocio::Ganho)).await,
        (f.ganhos.atual, f.ganhos_valor.atual),
        "ganhos"
    );
    assert_eq!(
        negocios(b, &abrir::fechados(j, responsavel, EstadoNegocio::Perdido)).await,
        (f.perdidos.atual, f.perdidos_valor.atual),
        "perdidos"
    );
    for x in &p.perdas {
        assert_eq!(
            negocios(b, &abrir::perdas(j, responsavel, x.motivo_id)).await,
            (x.negocios, x.valor_centavos),
            "perda {}",
            x.nome
        );
    }
    let c = &p.coorte;
    for (estado, n) in [
        (None, c.criados),
        (Some(EstadoNegocio::Ganho), c.ganhos),
        (Some(EstadoNegocio::Perdido), c.perdidos),
        (Some(EstadoNegocio::Aberto), c.abertos),
    ] {
        assert_eq!(
            negocios(b, &abrir::coorte(j, responsavel, estado)).await.0,
            n,
            "coorte {estado:?}"
        );
    }
    for x in &p.funil.etapas {
        assert_eq!(
            negocios(b, &abrir::parados(x.etapa_id, responsavel))
                .await
                .0,
            x.parados,
            "parados de {}",
            x.nome
        );
    }
    for x in &p.equipe {
        assert_eq!(
            negocios(b, &abrir::membro(j, x.usuario_id, EstadoNegocio::Aberto))
                .await
                .0,
            x.abertos,
            "abertos de {:?}",
            x.usuario_id
        );
        assert_eq!(
            negocios(b, &abrir::membro(j, x.usuario_id, EstadoNegocio::Ganho)).await,
            (x.ganhos, x.ganhos_valor),
            "ganhos de {:?}",
            x.usuario_id
        );
        assert_eq!(
            negocios(b, &abrir::membro(j, x.usuario_id, EstadoNegocio::Perdido))
                .await
                .0,
            x.perdidos,
            "perdidos de {:?}",
            x.usuario_id
        );
    }
    assert_eq!(
        pessoas(b, &abrir::novas(j, responsavel)).await,
        p.novas.total.atual,
        "novas"
    );
    for o in p.origens.iter().filter(|o| !o.outras) {
        assert_eq!(
            pessoas(b, &abrir::origem(j, responsavel, &o.origem)).await,
            o.novas,
            "origem {:?}",
            o.origem
        );
    }
    let k = &p.contato;
    for (faixa, n) in [
        (FaixaContato::Ate7, k.ate_7),
        (FaixaContato::De8a30, k.de_8_a_30),
        (FaixaContato::De31a90, k.de_31_a_90),
        (FaixaContato::MaisDe90, k.mais_de_90),
        (FaixaContato::Nunca, k.nunca),
    ] {
        assert_eq!(
            pessoas(b, &abrir::contato(faixa, responsavel)).await,
            n,
            "contato {faixa:?}"
        );
    }
}

#[tokio::test]
async fn todo_cartao_abre_a_lista_com_o_mesmo_numero() {
    let b = banco().await;
    let (vera, rui) = cenario(&b).await;
    for periodo in [
        Periodo::Hoje,
        Periodo::Dias7,
        Periodo::Dias30,
        Periodo::Mes,
        Periodo::MesAnterior,
    ] {
        for responsavel in [None, Some(vera), Some(rui)] {
            let q = BuscaPainel {
                periodo,
                responsavel_id: responsavel,
                ..Default::default()
            };
            let p = painel::ler(&b, &q, true, AGORA).await.unwrap();
            confere(&b, &p, responsavel).await;
        }
    }
    // o cenario tem numero de verdade (a conferencia nao passou por tudo ser zero)
    let p = painel::ler(&b, &BuscaPainel::default(), true, AGORA)
        .await
        .unwrap();
    assert_eq!(
        (p.fechados.ganhos.atual, p.fechados.ganhos_valor.atual),
        (2, 3500)
    );
    assert_eq!(p.fechados.perdidos.atual, 3);
    assert_eq!(p.perdas.len(), 2);
    assert_eq!(p.coorte.criados, 6);
    assert_eq!(p.funil.etapas[0].parados, 1);
    assert_eq!(p.novas.total.atual, 3);
    let k = p.contato;
    assert_eq!(
        (k.ate_7, k.de_8_a_30, k.de_31_a_90, k.mais_de_90, k.nunca),
        (1, 0, 1, 1, 1)
    );
    assert!(p.origens.iter().any(|o| o.origem == "site" && o.novas == 2));
    assert!(p.equipe.iter().any(|m| m.usuario_id.is_none()));
}

// ------------------------------------------------------------------ pessoas: filtros novos

#[tokio::test]
async fn pessoas_por_dia_de_cadastro_no_fuso() {
    let b = banco().await;
    for (nome, em) in [
        ("Antes", "2026-11-01T02:59:59Z"),
        ("Primeira", "2026-11-01T03:00:00Z"),
        ("Ultima", "2026-11-11T02:59:59Z"),
        ("Depois", "2026-11-11T03:00:00Z"),
    ] {
        let id = pessoa_com(&b, nome, |_| {}).await;
        cadastrada_em(&b, id, em).await;
    }
    let q = |de: &str, ate: &str| BuscaPessoas {
        criada_de: de.into(),
        criada_ate: ate.into(),
        ..Default::default()
    };
    assert_eq!(
        nomes(&b, &q("2026-11-01", "2026-11-10")).await,
        ["Primeira", "Ultima"]
    );
    assert_eq!(
        nomes(&b, &q("2026-11-01", "")).await,
        ["Depois", "Primeira", "Ultima"]
    );
    assert_eq!(
        nomes(&b, &q("", "2026-11-10")).await,
        ["Antes", "Primeira", "Ultima"]
    );
    assert_eq!(pessoas(&b, &q("2026-11-01", "2026-11-10")).await, 2);
}

#[tokio::test]
async fn pessoas_data_errada_e_periodo_invertido() {
    let b = banco().await;
    let r = pessoa::listar(
        &b,
        &BuscaPessoas {
            criada_de: "31/11/2026".into(),
            criada_ate: "2026-02-30".into(),
            ..Default::default()
        },
        TUDO,
        AGORA,
    )
    .await;
    assert_eq!(
        campos(r),
        vec![
            ("criada_de".to_string(), "pessoa.data_invalida"),
            ("criada_ate".to_string(), "pessoa.data_invalida")
        ]
    );
    let r = pessoa::contar(
        &b,
        &BuscaPessoas {
            criada_de: "2026-11-10".into(),
            criada_ate: "2026-11-09".into(),
            ..Default::default()
        },
        TUDO,
        AGORA,
    )
    .await;
    assert_eq!(
        campos(r),
        vec![("criada_ate".to_string(), "pessoa.periodo_invertido")]
    );
}

#[tokio::test]
async fn pessoas_pela_origem_exata_e_sem_origem() {
    let b = banco().await;
    pessoa_com(&b, "Site", |x| x.origem = "site".into()).await;
    pessoa_com(&b, "Site2", |x| x.origem = "site 2".into()).await;
    pessoa_com(&b, "Nada", |_| {}).await;
    let q = |o: Option<&str>| BuscaPessoas {
        origem: o.map(str::to_string),
        ..Default::default()
    };
    assert_eq!(nomes(&b, &q(Some("site"))).await, ["Site"]);
    assert_eq!(nomes(&b, &q(Some(""))).await, ["Nada"]);
    assert_eq!(nomes(&b, &q(None)).await, ["Nada", "Site", "Site2"]);
}

#[tokio::test]
async fn pessoas_por_faixa_de_contato_nas_beiradas() {
    let b = banco().await;
    let notas = [
        ("A1", Some("2026-11-29T12:00:00Z")), // 1 dia
        ("A7", Some("2026-11-23T03:00:00Z")), // 7 dias (comeco do dia local)
        ("B8", Some("2026-11-23T02:59:59Z")), // 8 dias (fim do dia local anterior)
        ("B30", Some("2026-10-31T12:00:00Z")),
        ("C31", Some("2026-10-30T12:00:00Z")),
        ("C90", Some("2026-09-01T12:00:00Z")),
        ("D91", Some("2026-08-31T12:00:00Z")),
        ("Nunca", None),
    ];
    for (nome, nota) in notas {
        let id = pessoa_com(&b, nome, |_| {}).await;
        if let Some(em) = nota {
            b.registrar_nota_em_para_teste(id, em).await.unwrap();
        }
    }
    // inativa e sem contato ha' muito: nao e' acompanhada, nao entra em faixa nenhuma
    let inativa = pessoa_com(&b, "Inativa", |e| e.estagio = Estagio::Inativo).await;
    b.registrar_nota_em_para_teste(inativa, "2026-01-01T12:00:00Z")
        .await
        .unwrap();
    let q = |f| BuscaPessoas {
        contato: Some(f),
        ..Default::default()
    };
    assert_eq!(nomes(&b, &q(FaixaContato::Ate7)).await, ["A1", "A7"]);
    assert_eq!(nomes(&b, &q(FaixaContato::De8a30)).await, ["B30", "B8"]);
    assert_eq!(nomes(&b, &q(FaixaContato::De31a90)).await, ["C31", "C90"]);
    assert_eq!(nomes(&b, &q(FaixaContato::MaisDe90)).await, ["D91"]);
    assert_eq!(nomes(&b, &q(FaixaContato::Nunca)).await, ["Nunca"]);
}

#[test]
fn faixa_de_dias_e_o_inverso_da_faixa() {
    for d in [-3, 0, 7, 8, 30, 31, 90, 91, 5000] {
        let f = FaixaContato::de(Some(d));
        let (de, ate) = f.dias().unwrap();
        assert!(d >= de && ate.is_none_or(|a| d <= a), "{d} em {f:?}");
    }
    assert_eq!(FaixaContato::de(None), FaixaContato::Nunca);
    assert_eq!(FaixaContato::Nunca.dias(), None);
    assert_eq!(FaixaContato::de(Some(7)), FaixaContato::Ate7);
    assert_eq!(FaixaContato::de(Some(8)), FaixaContato::De8a30);
    assert_eq!(FaixaContato::de(Some(90)), FaixaContato::De31a90);
    assert_eq!(FaixaContato::de(Some(91)), FaixaContato::MaisDe90);
}

// ------------------------------------------------------------------ negocios: a lista

#[tokio::test]
async fn negocios_do_mais_novo_com_os_numeros_de_tudo_e_cursor() {
    let b = banco().await;
    let e = etapas(&b).await;
    let ana = pessoa_com(&b, "Ana", |_| {}).await;
    let mut ids = Vec::new();
    for v in [100, 200, 300] {
        ids.push(
            negocio_em(&b, ana, e[0], v, None, "2026-11-10T12:00:00Z")
                .await
                .0,
        );
    }
    let q = BuscaNegocios {
        limite: 2,
        ..Default::default()
    };
    let p1 = negocio::listar(&b, &q, AGORA).await.unwrap();
    assert_eq!(
        p1.itens.iter().map(|n| n.id).collect::<Vec<_>>(),
        vec![ids[2], ids[1]]
    );
    assert_eq!((p1.quantidade, p1.total_centavos), (3, 600));
    assert_eq!(p1.proxima, Some(ids[1]));
    let p2 = negocio::listar(
        &b,
        &BuscaNegocios {
            antes_de: p1.proxima,
            ..q
        },
        AGORA,
    )
    .await
    .unwrap();
    assert_eq!(
        p2.itens.iter().map(|n| n.id).collect::<Vec<_>>(),
        vec![ids[0]]
    );
    assert_eq!(p2.proxima, None);
    // os numeros sao do filtro inteiro, nao da pagina
    assert_eq!((p2.quantidade, p2.total_centavos), (3, 600));
    let l = &p1.itens[0];
    assert_eq!(
        (l.pessoa_nome.as_str(), l.estado),
        ("Ana", EstadoNegocio::Aberto)
    );
    assert!(!l.etapa_nome.is_empty() && !l.funil_nome.is_empty());
}

#[tokio::test]
async fn negocios_por_estado_motivo_responsavel_e_sem_responsavel() {
    let b = banco().await;
    let e = etapas(&b).await;
    let m = motivos(&b).await;
    let vera = usuario(&b, "vera").await;
    let ana = pessoa_com(&b, "Ana", |_| {}).await;
    let abre = "2026-11-10T12:00:00Z";
    negocio_em(&b, ana, e[0], 1, Some(vera), abre).await;
    negocio_em(&b, ana, e[0], 2, None, abre).await;
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 4, Some(vera), abre).await,
        abre,
    )
    .await;
    perdido_em(
        &b,
        negocio_em(&b, ana, e[0], 8, None, abre).await,
        m[0],
        abre,
    )
    .await;
    perdido_em(
        &b,
        negocio_em(&b, ana, e[0], 16, None, abre).await,
        m[1],
        abre,
    )
    .await;
    let q = |f: fn(&mut BuscaNegocios)| {
        let mut x = BuscaNegocios::default();
        f(&mut x);
        x
    };
    assert_eq!(
        negocios(&b, &q(|x| x.estado = Some(EstadoNegocio::Aberto))).await,
        (2, 3)
    );
    assert_eq!(
        negocios(&b, &q(|x| x.estado = Some(EstadoNegocio::Ganho))).await,
        (1, 4)
    );
    assert_eq!(
        negocios(&b, &q(|x| x.estado = Some(EstadoNegocio::Perdido))).await,
        (2, 24)
    );
    let motivo = BuscaNegocios {
        motivo_perda_id: Some(m[1]),
        ..Default::default()
    };
    assert_eq!(negocios(&b, &motivo).await, (1, 16));
    let dela = BuscaNegocios {
        responsavel_id: Some(vera),
        ..Default::default()
    };
    assert_eq!(negocios(&b, &dela).await, (2, 5));
    assert_eq!(
        negocios(&b, &q(|x| x.sem_responsavel = true)).await,
        (3, 26)
    );
    let perdido = negocio::listar(&b, &motivo, AGORA).await.unwrap();
    assert!(!perdido.itens[0].motivo_perda.is_empty());
    let r = negocio::listar(
        &b,
        &BuscaNegocios {
            responsavel_id: Some(vera),
            sem_responsavel: true,
            ..Default::default()
        },
        AGORA,
    )
    .await;
    assert_eq!(
        campos(r),
        vec![("sem_responsavel".to_string(), "negocio.responsavel_duplo")]
    );
}

#[tokio::test]
async fn negocios_por_dia_de_fechamento_e_de_abertura_no_fuso() {
    let b = banco().await;
    let e = etapas(&b).await;
    let ana = pessoa_com(&b, "Ana", |_| {}).await;
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 1, None, "2026-11-01T02:59:59Z").await,
        "2026-11-01T02:59:59Z",
    )
    .await;
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 2, None, "2026-11-01T03:00:00Z").await,
        "2026-11-01T03:00:00Z",
    )
    .await;
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 4, None, "2026-11-11T02:59:59Z").await,
        "2026-11-11T02:59:59Z",
    )
    .await;
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 8, None, "2026-11-11T03:00:00Z").await,
        "2026-11-11T03:00:00Z",
    )
    .await;
    let fechado = |de: &str, ate: &str| BuscaNegocios {
        fechado_de: de.into(),
        fechado_ate: ate.into(),
        ..Default::default()
    };
    let criado = |de: &str, ate: &str| BuscaNegocios {
        criado_de: de.into(),
        criado_ate: ate.into(),
        ..Default::default()
    };
    assert_eq!(
        negocios(&b, &fechado("2026-11-01", "2026-11-10")).await,
        (2, 6)
    );
    assert_eq!(negocios(&b, &fechado("2026-11-01", "")).await, (3, 14));
    assert_eq!(negocios(&b, &fechado("", "2026-11-10")).await, (3, 7));
    assert_eq!(
        negocios(&b, &criado("2026-11-01", "2026-11-10")).await,
        (2, 6)
    );
    assert_eq!(negocios(&b, &criado("2026-11-11", "")).await, (1, 8));
    // aberto nao tem fechamento: o filtro de fechamento nunca o pega
    negocio_em(&b, ana, e[0], 16, None, "2026-11-05T12:00:00Z").await;
    assert_eq!(
        negocios(&b, &fechado("2026-11-01", "2026-11-10")).await,
        (2, 6)
    );
}

#[tokio::test]
async fn negocios_data_errada_e_periodo_invertido() {
    let b = banco().await;
    let r = negocio::listar(
        &b,
        &BuscaNegocios {
            fechado_de: "ontem".into(),
            criado_ate: "2026-13-01".into(),
            ..Default::default()
        },
        AGORA,
    )
    .await;
    assert_eq!(
        campos(r),
        vec![
            ("fechado_de".to_string(), "negocio.data_invalida"),
            ("criado_ate".to_string(), "negocio.data_invalida")
        ]
    );
    let r = negocio::listar(
        &b,
        &BuscaNegocios {
            criado_de: "2026-11-10".into(),
            criado_ate: "2026-11-09".into(),
            ..Default::default()
        },
        AGORA,
    )
    .await;
    assert_eq!(
        campos(r),
        vec![("criado_ate".to_string(), "negocio.periodo_invertido")]
    );
}

#[tokio::test]
async fn negocios_parados_funil_e_etapa() {
    let b = banco().await;
    let e = etapas(&b).await;
    let ana = pessoa_com(&b, "Ana", |_| {}).await;
    // "novo" tem limite de 3 dias: 10 dias parado, 1 dia nao; fechado nunca e' parado
    let (velho, _) = negocio_em(&b, ana, e[0], 1, None, "2026-11-20T15:00:00Z").await;
    negocio_em(&b, ana, e[0], 2, None, "2026-11-29T15:00:00Z").await;
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 4, None, "2026-11-01T15:00:00Z").await,
        "2026-11-30T12:00:00Z",
    )
    .await;
    negocio_em(&b, ana, e[1], 8, None, "2026-11-29T15:00:00Z").await;
    let parados = BuscaNegocios {
        parado: true,
        ..Default::default()
    };
    let l = negocio::listar(&b, &parados, AGORA).await.unwrap();
    assert_eq!(
        l.itens.iter().map(|n| n.id).collect::<Vec<_>>(),
        vec![velho]
    );
    assert!(l.itens[0].parado && l.itens[0].dias_na_etapa == 10);
    let etapa = BuscaNegocios {
        etapa_id: Some(e[0]),
        ..Default::default()
    };
    assert_eq!(negocios(&b, &etapa).await, (3, 7));
    let funil_id = funil::funis(&b, false).await.unwrap()[0].id;
    let do_funil = BuscaNegocios {
        funil_id: Some(funil_id),
        ..Default::default()
    };
    assert_eq!(negocios(&b, &do_funil).await, (4, 15));
    let outro = BuscaNegocios {
        funil_id: Some(funil_id + 1000),
        ..Default::default()
    };
    assert_eq!(negocios(&b, &outro).await, (0, 0));
}

#[tokio::test]
async fn negocio_excluido_e_de_ficha_excluida_nao_aparecem() {
    let b = banco().await;
    let e = etapas(&b).await;
    let ana = pessoa_com(&b, "Ana", |_| {}).await;
    let bia = pessoa_com(&b, "Bia", |_| {}).await;
    let (id, _) = negocio_em(&b, ana, e[0], 1, None, "2026-11-10T12:00:00Z").await;
    negocio_em(&b, ana, e[0], 2, None, "2026-11-10T12:00:00Z").await;
    negocio_em(&b, bia, e[0], 4, None, "2026-11-10T12:00:00Z").await;
    sql(
        &b,
        "UPDATE negocio SET excluido_em = ? WHERE id = ?",
        id,
        "2026-11-30T12:00:00Z",
    )
    .await;
    sql(
        &b,
        "UPDATE pessoa SET excluido_em = ? WHERE id = ?",
        bia,
        "2026-11-30T12:00:00Z",
    )
    .await;
    assert_eq!(negocios(&b, &BuscaNegocios::default()).await, (1, 2));
}

#[tokio::test]
async fn limite_fora_da_faixa_vira_o_padrao_ou_o_teto() {
    let b = banco().await;
    let e = etapas(&b).await;
    let ana = pessoa_com(&b, "Ana", |_| {}).await;
    for _ in 0..3 {
        negocio_em(&b, ana, e[0], 1, None, "2026-11-10T12:00:00Z").await;
    }
    for limite in [0, -5, 1000] {
        let l = negocio::listar(
            &b,
            &BuscaNegocios {
                limite,
                ..Default::default()
            },
            AGORA,
        )
        .await
        .unwrap();
        assert_eq!(l.itens.len(), 3, "limite {limite}");
        assert_eq!(l.proxima, None);
    }
}

#[test]
fn celula_da_equipe_sem_usuario_e_os_sem_responsavel() {
    let j = crm360_tipos::painel::Janela {
        de: "2026-11-01".into(),
        ate: "2026-11-30".into(),
        ..Default::default()
    };
    let sem = abrir::membro(&j, None, EstadoNegocio::Ganho);
    assert!(sem.sem_responsavel && sem.responsavel_id.is_none());
    assert_eq!(
        (sem.fechado_de.as_str(), sem.fechado_ate.as_str()),
        ("2026-11-01", "2026-11-30")
    );
    let aberto = abrir::membro(&j, Some(7), EstadoNegocio::Aberto);
    assert_eq!(aberto.responsavel_id, Some(7));
    assert!(!aberto.sem_responsavel && aberto.fechado_de.is_empty());
}
