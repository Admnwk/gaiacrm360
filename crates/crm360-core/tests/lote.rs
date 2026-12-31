// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Acao em lote: a selecao e' o filtro da lista (com o segmento de quem pede), a contagem da previa e' conferida
//! na transacao, tudo ou nada, e quem ja' esta assim nao ganha revisao nem evento.

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::lote::{self, Quem, LOTE_MAX};
use crm360_core::pessoa::{self, Visao};
use crm360_core::{segmento, tarefa, tempo};
use crm360_tipos::lote::{AcaoLote, PedidoLote, TipoAcaoLote};
use crm360_tipos::pessoa::{BuscaPessoas, Estagio, PessoaEntrada};
use crm360_tipos::segmento::{Condicao, Definicao, ModoSegmento, NovoSegmento, TipoCondicao};
use crm360_tipos::tarefa::TipoTarefa;
use time::Duration;

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

async fn usuario(b: &Banco, login: &str) -> i64 {
    b.criar_usuario_para_teste(login, true).await.unwrap()
}

fn como(u: i64, de_todos: bool) -> Quem {
    Quem {
        leitor: segmento::Quem {
            usuario_id: Some(u),
            visao: Visao { ver_pii: true },
            de_todos: false,
        },
        alcance: tarefa::Alcance::usuario(u, de_todos),
    }
}

async fn pessoa(b: &Banco, nome: &str, f: impl FnOnce(&mut PessoaEntrada)) -> i64 {
    let mut e = PessoaEntrada {
        nome: nome.into(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    f(&mut e);
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

fn clientes() -> BuscaPessoas {
    BuscaPessoas {
        estagio: Some(Estagio::Cliente),
        ..Default::default()
    }
}

fn etiqueta(acao: TipoAcaoLote, t: &str) -> AcaoLote {
    AcaoLote {
        acao,
        etiqueta: t.into(),
        ..Default::default()
    }
}

fn responsavel(u: Option<i64>) -> AcaoLote {
    AcaoLote {
        acao: TipoAcaoLote::Responsavel,
        responsavel_id: u,
        ..Default::default()
    }
}

fn amanha() -> String {
    (tempo::data_local(tempo::agora(), time::UtcOffset::UTC) + Duration::days(2)).to_string()
}

fn tarefa_para(u: Option<i64>) -> AcaoLote {
    AcaoLote {
        acao: TipoAcaoLote::Tarefa,
        titulo: "Ligar para oferecer a renovacao".into(),
        tipo_tarefa: Some(TipoTarefa::Ligacao),
        dia: amanha(),
        hora: "10:30".into(),
        responsavel_id: u,
        ..Default::default()
    }
}

/// Previa + lote com a contagem dela.
async fn aplicar(
    b: &Banco,
    busca: BuscaPessoas,
    acao: AcaoLote,
    q: &Quem,
) -> Result<crm360_tipos::lote::LoteFeito, Erro> {
    let total = lote::previa(b, &busca, q, tempo::agora()).await?.total;
    lote::aplicar(
        b,
        &PedidoLote {
            busca,
            acao,
            total,
            chave_pedido: String::new(),
        },
        q,
        tempo::agora(),
    )
    .await
}

async fn tags(b: &Banco, id: i64) -> Vec<String> {
    sqlx::query_scalar("SELECT tag FROM pessoa_tag WHERE pessoa_id = ? ORDER BY tag")
        .bind(id)
        .fetch_all(b.pool())
        .await
        .unwrap()
}

async fn rev(b: &Banco, id: i64) -> i64 {
    sqlx::query_scalar("SELECT rev FROM pessoa WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap()
}

async fn responsavel_de(b: &Banco, id: i64) -> Option<i64> {
    sqlx::query_scalar("SELECT responsavel_id FROM pessoa WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap()
}

/// Os eventos da pessoa com este lote: (tipo, dados).
async fn eventos_do_lote(b: &Banco, id: i64, lote_id: i64) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT tipo, dados FROM evento WHERE pessoa_id = ? AND json_extract(dados, '$.lote_id') = ? ORDER BY id",
    )
    .bind(id)
    .bind(lote_id)
    .fetch_all(b.pool())
    .await
    .unwrap()
}

async fn eventos_de(b: &Banco, id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM evento WHERE pessoa_id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap()
}

async fn tarefas_de(b: &Banco, id: i64) -> Vec<(String, String, String, String, i64)> {
    sqlx::query_as(
        "SELECT titulo, tipo, dia, hora, responsavel_id FROM tarefa WHERE pessoa_id = ? AND excluido_em IS NULL",
    )
    .bind(id)
    .fetch_all(b.pool())
    .await
    .unwrap()
}

fn campos(r: Result<impl std::fmt::Debug, Erro>) -> Vec<(String, &'static str)> {
    match r {
        Err(Erro::Campos(v)) => v.into_iter().map(|p| (p.campo, p.codigo)).collect(),
        outro => panic!("esperava erro de campo, veio {outro:?}"),
    }
}

fn cliente(e: &mut PessoaEntrada) {
    e.estagio = Estagio::Cliente;
}

#[tokio::test]
async fn por_etiqueta_so_em_quem_nao_tem_e_com_o_lote_no_evento() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let ja = pessoa(&b, "Ja Tem", |e| {
        cliente(e);
        e.tags = vec!["vip".into()];
    })
    .await;
    let a = pessoa(&b, "Alfa", cliente).await;
    let c = pessoa(&b, "Charlie", cliente).await;
    let fora = pessoa(&b, "Interessado", |_| {}).await;
    let (rev_ja, rev_a, ev_ja) = (
        rev(&b, ja).await,
        rev(&b, a).await,
        eventos_de(&b, ja).await,
    );

    let f = aplicar(
        &b,
        clientes(),
        etiqueta(TipoAcaoLote::EtiquetaPor, "  VIP "),
        &como(u, false),
    )
    .await
    .unwrap();
    assert_eq!((f.total, f.alterados, f.sem_mudanca), (3, 2, 1));
    assert_eq!(tags(&b, a).await, vec!["vip"]);
    assert_eq!(tags(&b, c).await, vec!["vip"]);
    assert_eq!(tags(&b, ja).await, vec!["vip"]);
    assert!(tags(&b, fora).await.is_empty(), "fora do filtro nao muda");
    assert_eq!(rev(&b, a).await, rev_a + 1);
    assert_eq!(
        rev(&b, ja).await,
        rev_ja,
        "quem ja' tinha nao ganha revisao"
    );
    assert_eq!(eventos_de(&b, ja).await, ev_ja, "nem evento");
    let ev = eventos_do_lote(&b, a, f.lote_id).await;
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].0, "pessoa.alterada");
    assert!(ev[0].1.contains("\"tags\""), "{}", ev[0].1);
    let (tipo, usuario_id, pessoa_id): (String, Option<i64>, Option<i64>) =
        sqlx::query_as("SELECT tipo, usuario_id, pessoa_id FROM evento WHERE id = ?")
            .bind(f.lote_id)
            .fetch_one(b.pool())
            .await
            .unwrap();
    assert_eq!(
        (tipo.as_str(), usuario_id, pessoa_id),
        ("lote.aplicado", Some(u), None)
    );
}

#[tokio::test]
async fn tirar_etiqueta_so_de_quem_tem() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let tem = pessoa(&b, "Tem", |e| {
        cliente(e);
        e.tags = vec!["vip".into(), "sul".into()];
    })
    .await;
    let nao = pessoa(&b, "Nao Tem", cliente).await;
    let rev_nao = rev(&b, nao).await;
    let f = aplicar(
        &b,
        clientes(),
        etiqueta(TipoAcaoLote::EtiquetaTirar, "Vip"),
        &como(u, false),
    )
    .await
    .unwrap();
    assert_eq!((f.total, f.alterados, f.sem_mudanca), (2, 1, 1));
    assert_eq!(tags(&b, tem).await, vec!["sul"]);
    assert_eq!(rev(&b, nao).await, rev_nao);
}

#[tokio::test]
async fn etiqueta_vazia_longa_ou_com_campo_de_outra_acao_e_recusada() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    pessoa(&b, "Alfa", cliente).await;
    let q = como(u, false);
    let r = aplicar(
        &b,
        clientes(),
        etiqueta(TipoAcaoLote::EtiquetaPor, "   "),
        &q,
    )
    .await;
    assert_eq!(campos(r), vec![("etiqueta".into(), "geral.obrigatorio")]);
    let longa = "x".repeat(41);
    let r = aplicar(
        &b,
        clientes(),
        etiqueta(TipoAcaoLote::EtiquetaPor, &longa),
        &q,
    )
    .await;
    assert_eq!(campos(r), vec![("etiqueta".into(), "geral.muito_longo")]);
    let quarenta = "y".repeat(40);
    assert!(aplicar(
        &b,
        clientes(),
        etiqueta(TipoAcaoLote::EtiquetaPor, &quarenta),
        &q
    )
    .await
    .is_ok());
    let mut sobra = etiqueta(TipoAcaoLote::EtiquetaPor, "vip");
    sobra.responsavel_id = Some(u);
    assert_eq!(
        campos(aplicar(&b, clientes(), sobra, &q).await),
        vec![("acao".into(), "lote.acao_invalida")]
    );
    let mut sobra = responsavel(Some(u));
    sobra.etiqueta = "vip".into();
    assert_eq!(
        campos(aplicar(&b, clientes(), sobra, &q).await),
        vec![("acao".into(), "lote.acao_invalida")]
    );
    for mexe in [
        |a: &mut AcaoLote| a.titulo = "x".into(),
        |a: &mut AcaoLote| a.tipo_tarefa = Some(TipoTarefa::Ligacao),
        |a: &mut AcaoLote| a.dia = "2030-01-01".into(),
        |a: &mut AcaoLote| a.hora = "10:00".into(),
    ] {
        let mut sobra = etiqueta(TipoAcaoLote::EtiquetaPor, "vip");
        mexe(&mut sobra);
        assert_eq!(
            campos(aplicar(&b, clientes(), sobra, &q).await),
            vec![("acao".into(), "lote.acao_invalida")]
        );
    }
}

#[tokio::test]
async fn troca_e_tira_o_responsavel() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let v = usuario(&b, "bia").await;
    let ja = pessoa(&b, "Ja E Da Bia", |e| {
        cliente(e);
        e.responsavel_id = Some(v);
    })
    .await;
    let a = pessoa(&b, "Alfa", cliente).await;
    let rev_ja = rev(&b, ja).await;
    let f = aplicar(&b, clientes(), responsavel(Some(v)), &como(u, false))
        .await
        .unwrap();
    assert_eq!((f.alterados, f.sem_mudanca), (1, 1));
    assert_eq!(responsavel_de(&b, a).await, Some(v));
    assert_eq!(rev(&b, ja).await, rev_ja);
    let ev = eventos_do_lote(&b, a, f.lote_id).await;
    assert_eq!(ev.len(), 1);
    assert!(ev[0].1.contains("\"responsavel_id\""), "{}", ev[0].1);

    let f = aplicar(&b, clientes(), responsavel(None), &como(u, false))
        .await
        .unwrap();
    assert_eq!(f.alterados, 2);
    assert_eq!(responsavel_de(&b, a).await, None);
    assert_eq!(responsavel_de(&b, ja).await, None);
}

#[tokio::test]
async fn responsavel_inativo_ou_que_nao_existe_e_recusado_e_nada_muda() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let inativo = b.criar_usuario_para_teste("velho", false).await.unwrap();
    let a = pessoa(&b, "Alfa", cliente).await;
    for x in [inativo, 9999] {
        let r = aplicar(&b, clientes(), responsavel(Some(x)), &como(u, false)).await;
        assert_eq!(
            campos(r),
            vec![("responsavel_id".into(), "pessoa.responsavel_invalido")]
        );
    }
    assert_eq!(responsavel_de(&b, a).await, None);
}

#[tokio::test]
async fn tarefa_para_cada_pessoa_de_quem_pede_ou_de_outro_so_com_permissao() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let v = usuario(&b, "bia").await;
    let a = pessoa(&b, "Alfa", cliente).await;
    let c = pessoa(&b, "Charlie", cliente).await;
    let f = aplicar(&b, clientes(), tarefa_para(None), &como(u, false))
        .await
        .unwrap();
    assert_eq!((f.total, f.alterados, f.sem_mudanca), (2, 2, 0));
    for p in [a, c] {
        assert_eq!(
            tarefas_de(&b, p).await,
            vec![(
                "Ligar para oferecer a renovacao".into(),
                "ligacao".into(),
                amanha(),
                "10:30".into(),
                u
            )]
        );
        let ev = eventos_do_lote(&b, p, f.lote_id).await;
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].0, "tarefa.criada");
    }
    // a tarefa do lote e' achada pela busca global, sem acento e fora de ordem
    let tudo = crm360_core::busca::Fontes {
        pessoas: true,
        negocios: true,
        tarefas: true,
    };
    let r = crm360_core::busca::buscar(&b, "RENOVAÇÃO ligar", tudo)
        .await
        .unwrap();
    assert_eq!(r.tarefas.unwrap().itens.len(), 2);
    // o proprio id tambem vale sem poder dar a outro
    assert!(
        aplicar(&b, clientes(), tarefa_para(Some(u)), &como(u, false))
            .await
            .is_ok()
    );
    let r = aplicar(&b, clientes(), tarefa_para(Some(v)), &como(u, false)).await;
    assert!(matches!(r, Err(Erro::SemPermissao)), "{r:?}");
    assert_eq!(tarefas_de(&b, a).await.len(), 2, "recusado nao grava nada");
    aplicar(&b, clientes(), tarefa_para(Some(v)), &como(u, true))
        .await
        .unwrap();
    assert_eq!(tarefas_de(&b, a).await.len(), 3);
}

#[tokio::test]
async fn tarefa_conferida_como_na_tela_de_tarefa() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    pessoa(&b, "Alfa", cliente).await;
    let mut t = tarefa_para(None);
    t.titulo = " ".into();
    t.dia = "ontem".into();
    t.hora = "25:00".into();
    let mut c = campos(aplicar(&b, clientes(), t, &como(u, false)).await);
    c.sort();
    assert_eq!(
        c,
        vec![
            ("dia".into(), "tarefa.dia_invalido"),
            ("hora".into(), "tarefa.hora_invalida"),
            ("titulo".into(), "geral.obrigatorio"),
        ]
    );
    let inativo = b.criar_usuario_para_teste("velho", false).await.unwrap();
    let r = aplicar(&b, clientes(), tarefa_para(Some(inativo)), &como(u, true)).await;
    assert_eq!(campos(r).len(), 1);
    let sem_usuario = Quem {
        alcance: tarefa::Alcance::sistema(),
        ..como(u, false)
    };
    let r = aplicar(&b, clientes(), tarefa_para(None), &sem_usuario).await;
    assert_eq!(
        campos(r),
        vec![("responsavel_id".into(), "tarefa.responsavel_obrigatorio")]
    );
}

#[tokio::test]
async fn lista_que_mudou_desde_a_previa_nao_muda_nada() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let a = pessoa(&b, "Alfa", cliente).await;
    let q = como(u, false);
    let previa = lote::previa(&b, &clientes(), &q, tempo::agora())
        .await
        .unwrap();
    assert_eq!((previa.total, previa.teto), (1, LOTE_MAX));
    pessoa(&b, "Nova No Meio", cliente).await;
    let r = lote::aplicar(
        &b,
        &PedidoLote {
            busca: clientes(),
            acao: etiqueta(TipoAcaoLote::EtiquetaPor, "vip"),
            total: previa.total,
            chave_pedido: String::new(),
        },
        &q,
        tempo::agora(),
    )
    .await;
    assert!(matches!(r, Err(Erro::Conflito("lote.mudou"))), "{r:?}");
    assert!(tags(&b, a).await.is_empty());
    let lotes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM evento WHERE tipo = 'lote.aplicado'")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(lotes, 0, "nem o evento da trilha fica");
}

#[tokio::test]
async fn lista_vazia_e_lista_acima_do_teto_sao_recusadas() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u, false);
    let r = aplicar(
        &b,
        clientes(),
        etiqueta(TipoAcaoLote::EtiquetaPor, "vip"),
        &q,
    )
    .await;
    assert_eq!(campos(r), vec![("busca".into(), "lote.vazio")]);
    for i in 0..LOTE_MAX {
        pessoa(&b, &format!("Pessoa {i}"), cliente).await;
    }
    let f = aplicar(
        &b,
        clientes(),
        etiqueta(TipoAcaoLote::EtiquetaPor, "vip"),
        &q,
    )
    .await
    .unwrap();
    assert_eq!(f.total, LOTE_MAX, "o teto ainda passa");
    pessoa(&b, "A Mais", cliente).await;
    let busca = clientes();
    let previa = lote::previa(&b, &busca, &q, tempo::agora()).await.unwrap();
    assert_eq!(previa.total, LOTE_MAX + 1, "a previa conta alem do teto");
    let r = aplicar(&b, busca, etiqueta(TipoAcaoLote::EtiquetaTirar, "vip"), &q).await;
    assert_eq!(campos(r), vec![("busca".into(), "lote.demais")]);
    let com_vip: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pessoa_tag WHERE tag = 'vip'")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(com_vip, LOTE_MAX);
}

#[tokio::test]
async fn excluida_nao_entra_e_o_texto_da_busca_vale() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let ex = pessoa(&b, "Excluida", cliente).await;
    pessoa::excluir(&b, ex, rev(&b, ex).await, &Autor::sistema())
        .await
        .unwrap();
    let maria = pessoa(&b, "Maria Silva", cliente).await;
    let joao = pessoa(&b, "Joao Souza", cliente).await;
    let busca = BuscaPessoas {
        texto: "silva".into(),
        limite: 1,
        antes_de: Some(1),
        ..clientes()
    };
    let f = aplicar(
        &b,
        busca,
        etiqueta(TipoAcaoLote::EtiquetaPor, "vip"),
        &como(u, false),
    )
    .await
    .unwrap();
    assert_eq!(f.total, 1, "cursor e limite da pagina nao contam");
    assert_eq!(tags(&b, maria).await, vec!["vip"]);
    assert!(tags(&b, joao).await.is_empty());
    assert!(tags(&b, ex).await.is_empty());
}

#[tokio::test]
async fn segmento_roda_como_quem_pede() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let v = usuario(&b, "bia").await;
    let minha = pessoa(&b, "Minha", |e| e.responsavel_id = Some(u)).await;
    let dela = pessoa(&b, "Dela", |e| e.responsavel_id = Some(v)).await;
    let def = Definicao {
        modo: ModoSegmento::Todos,
        condicoes: vec![Condicao {
            tipo: TipoCondicao::ResponsavelEu,
            ..Default::default()
        }],
    };
    let seg = segmento::criar(
        &b,
        &NovoSegmento {
            nome: "Minhas".into(),
            compartilhado: true,
            definicao: def,
        },
        &como(u, false).leitor,
        &Autor::usuario(u),
    )
    .await
    .unwrap();
    let busca = BuscaPessoas {
        segmento_id: Some(seg),
        ..Default::default()
    };
    let f = aplicar(
        &b,
        busca.clone(),
        etiqueta(TipoAcaoLote::EtiquetaPor, "carteira"),
        &como(v, false),
    )
    .await
    .unwrap();
    assert_eq!(f.total, 1);
    assert_eq!(
        tags(&b, dela).await,
        vec!["carteira"],
        "\"eu\" e' quem roda"
    );
    assert!(tags(&b, minha).await.is_empty());

    let pessoal = segmento::criar(
        &b,
        &NovoSegmento {
            nome: "So Meu".into(),
            compartilhado: false,
            definicao: Definicao {
                modo: ModoSegmento::Todos,
                condicoes: vec![Condicao {
                    tipo: TipoCondicao::ResponsavelEu,
                    ..Default::default()
                }],
            },
        },
        &como(u, false).leitor,
        &Autor::usuario(u),
    )
    .await
    .unwrap();
    let r = lote::previa(
        &b,
        &BuscaPessoas {
            segmento_id: Some(pessoal),
            ..Default::default()
        },
        &como(v, false),
        tempo::agora(),
    )
    .await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)), "{r:?}");
    let f = lote::aplicar(
        &b,
        &PedidoLote {
            busca: BuscaPessoas {
                segmento_id: Some(seg),
                ..Default::default()
            },
            acao: etiqueta(TipoAcaoLote::EtiquetaPor, "carteira"),
            total: 1,
            chave_pedido: String::new(),
        },
        &como(u, false),
        tempo::agora(),
    )
    .await
    .unwrap();
    assert_eq!(f.alterados, 1);
    assert_eq!(tags(&b, minha).await, vec!["carteira"]);
    let dados: String = sqlx::query_scalar("SELECT dados FROM evento WHERE id = ?")
        .bind(f.lote_id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert!(dados.contains(&format!("\"segmento_id\":{seg}")), "{dados}");
    assert!(dados.contains("\"acao\":\"etiqueta_por\""), "{dados}");
    assert!(!dados.contains("Minha"), "a trilha nunca leva a lista");
}

/// Alguem do lote foi anonimizado antes da repeticao: a conta que volta e' a do que foi aplicado.
#[tokio::test]
async fn repetir_o_lote_depois_de_anonimizar_devolve_a_mesma_conta() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let mut ids = Vec::new();
    for nome in ["Ana", "Bia", "Caio"] {
        ids.push(pessoa(&b, nome, |e| e.estagio = Estagio::Cliente).await);
    }
    let p = PedidoLote {
        busca: clientes(),
        acao: etiqueta(TipoAcaoLote::EtiquetaPor, "vip"),
        total: 3,
        chave_pedido: "k1".into(),
    };
    let feito = lote::aplicar(&b, &p, &como(u, false), tempo::agora())
        .await
        .unwrap();
    assert_eq!((feito.alterados, feito.sem_mudanca), (3, 0));
    // o que a anonimizacao faz com os eventos da pessoa
    sqlx::query("UPDATE evento SET dados = '{}', anonimizado = 1 WHERE pessoa_id = ?")
        .bind(ids[1])
        .execute(b.pool())
        .await
        .unwrap();
    let de_novo = lote::aplicar(&b, &p, &como(u, false), tempo::agora())
        .await
        .unwrap();
    assert_eq!(de_novo, feito);
}

/// A etiqueta que veio numa mescla, tirada e posta de novo pelo lote, e' da ficha: desfazer a mescla nao a leva.
#[tokio::test]
async fn a_etiqueta_da_mescla_tirada_e_posta_pelo_lote_fica_ao_desfazer() {
    use crm360_core::mescla;
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let f = pessoa(&b, "Ana Souza", cliente).await;
    let s = pessoa(&b, "Ana S.", |e| e.tags = vec!["vip".into()]).await;
    let mut p = crm360_tipos::mescla::PedidoMescla {
        ficou_id: f,
        saiu_id: s,
        ..Default::default()
    };
    p.hash = mescla::planejar(&b, &p).await.unwrap().hash;
    let sistema = crm360_core::evento::Autor::sistema();
    let id = mescla::mesclar(&b, &p, &sistema, tempo::agora())
        .await
        .unwrap();
    for acao in [TipoAcaoLote::EtiquetaTirar, TipoAcaoLote::EtiquetaPor] {
        aplicar(&b, clientes(), etiqueta(acao, "vip"), &como(u, true))
            .await
            .unwrap();
    }
    assert_eq!(tags(&b, f).await, ["vip"]);
    mescla::desfazer(&b, id, 1, &sistema, tempo::agora())
        .await
        .unwrap();
    assert_eq!(tags(&b, f).await, ["vip"]);
}
