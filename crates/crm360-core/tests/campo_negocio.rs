// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Campos customizados do negocio: a definicao separada da ficha, o valor na gravacao do negocio (ausente mantem,
//! vazio limpa), o obrigatorio que nao trava negocio antigo nem o que nasce da triagem, e a mascara.

use std::collections::BTreeMap;

use crm360_core::banco::Banco;
use crm360_core::campo::{self, MAX_ATIVOS};
use crm360_core::erro::Erro;
use crm360_core::evento::{self, Autor};
use crm360_core::pessoa::{self, Visao};
use crm360_core::{mascara, negocio, tempo};
use crm360_tipos::campo::{AlvoCampo, NovoCampo, TipoCampo, ValorCampo};
use crm360_tipos::negocio::{AlteraNegocio, Negocio, NovoNegocio};
use crm360_tipos::pessoa::PessoaEntrada;
use serde_json::Value;

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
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

fn do_negocio(rotulo: &str, tipo: TipoCampo) -> NovoCampo {
    NovoCampo {
        alvo: AlvoCampo::Negocio,
        rotulo: rotulo.into(),
        tipo,
        ..Default::default()
    }
}

async fn criar(b: &Banco, n: NovoCampo) -> i64 {
    campo::criar(b, &n, &Autor::sistema()).await.unwrap()
}

fn com(pares: &[(&str, &str)]) -> BTreeMap<String, String> {
    pares
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

async fn ana(b: &Banco) -> i64 {
    let e = PessoaEntrada {
        nome: "Ana Souza".into(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

fn novo(pessoa_id: i64, pares: &[(&str, &str)]) -> NovoNegocio {
    NovoNegocio {
        pessoa_id,
        titulo: "Kit solar".into(),
        valor_centavos: 150_000,
        campos: com(pares),
        ..Default::default()
    }
}

async fn ler(b: &Banco, id: i64) -> Negocio {
    negocio::por_id(b, id, tempo::agora()).await.unwrap()
}

fn valor<'a>(n: &'a Negocio, chave: &str) -> &'a ValorCampo {
    n.campos
        .iter()
        .find(|c| c.chave == chave)
        .unwrap_or_else(|| panic!("sem o campo {chave}: {:?}", n.campos))
}

/// Altera o negocio mandando so' os campos dados (o resto como esta).
async fn alterar(b: &Banco, id: i64, pares: &[(&str, &str)]) -> Result<i64, Erro> {
    let n = ler(b, id).await;
    let a = AlteraNegocio {
        titulo: n.titulo.clone(),
        valor_centavos: n.valor_centavos,
        previsao: n.previsao.clone(),
        responsavel_id: n.responsavel_id,
        campos: com(pares),
        rev: n.rev,
    };
    negocio::alterar(b, id, &a, &Autor::sistema())
        .await
        .map(|g| g.rev)
}

// ------------------------------------------------------------------ definicao

#[tokio::test]
async fn a_definicao_do_negocio_fica_separada_da_ficha() {
    let b = banco().await;
    let p = criar(
        &b,
        NovoCampo {
            alvo: AlvoCampo::Pessoa,
            ..do_negocio("Origem", TipoCampo::Texto)
        },
    )
    .await;
    // o mesmo rotulo pode existir nos dois alvos; a chave tambem
    let n = criar(&b, do_negocio("Origem", TipoCampo::Texto)).await;
    let r = campo::criar(
        &b,
        &do_negocio("ORIGEM", TipoCampo::Texto),
        &Autor::sistema(),
    )
    .await;
    assert_eq!(campos(r), vec![("rotulo".into(), "campo.rotulo_repetido")]);
    let da_ficha = campo::listar(&b, AlvoCampo::Pessoa).await.unwrap();
    let do_neg = campo::listar(&b, AlvoCampo::Negocio).await.unwrap();
    assert_eq!(da_ficha.itens.iter().map(|d| d.id).collect::<Vec<_>>(), [p]);
    assert_eq!(do_neg.itens.iter().map(|d| d.id).collect::<Vec<_>>(), [n]);
    assert_eq!(do_neg.itens[0].alvo, AlvoCampo::Negocio);
    assert_eq!(do_neg.itens[0].chave, "origem");
    // o teto e' por alvo: a ficha cheia nao trava o negocio
    for i in 1..MAX_ATIVOS {
        criar(
            &b,
            NovoCampo {
                alvo: AlvoCampo::Pessoa,
                ..do_negocio(&format!("P{i}"), TipoCampo::Texto)
            },
        )
        .await;
    }
    let r = campo::criar(
        &b,
        &NovoCampo {
            alvo: AlvoCampo::Pessoa,
            ..do_negocio("Mais um", TipoCampo::Texto)
        },
        &Autor::sistema(),
    )
    .await;
    assert_eq!(campos(r), vec![("rotulo".into(), "campo.limite")]);
    criar(&b, do_negocio("Mais um", TipoCampo::Texto)).await;
}

// ------------------------------------------------------------------ valor no negocio

#[tokio::test]
async fn o_negocio_grava_e_mostra_o_valor_pelo_tipo() {
    let b = banco().await;
    let p = ana(&b).await;
    criar(&b, do_negocio("Potência", TipoCampo::Numero)).await;
    criar(&b, do_negocio("Entrada", TipoCampo::Moeda)).await;
    criar(&b, do_negocio("Instalação", TipoCampo::Data)).await;
    criar(
        &b,
        NovoCampo {
            opcoes: vec!["Telhado".into(), "Solo".into()],
            ..do_negocio("Onde", TipoCampo::Opcao)
        },
    )
    .await;
    let id = negocio::criar(
        &b,
        &novo(
            p,
            &[
                ("potencia", "5,5"),
                ("entrada", "1.000"),
                ("instalacao", "10/12/2026"),
                ("onde", "SOLO"),
            ],
        ),
        &Autor::sistema(),
    )
    .await
    .unwrap()
    .id;
    let n = ler(&b, id).await;
    let vistos: Vec<(&str, &str)> = n
        .campos
        .iter()
        .map(|c| (c.chave.as_str(), c.valor.as_str()))
        .collect();
    assert_eq!(
        vistos,
        [
            ("potencia", "5,5"),
            ("entrada", "1.000,00"),
            ("instalacao", "2026-12-10"),
            ("onde", "solo"),
        ]
    );
    // a linha e' do negocio, nao da ficha
    assert_eq!(
        contar(
            &b,
            &format!(
                "SELECT count(*) FROM campo_valor WHERE negocio_id = {id} AND pessoa_id IS NULL"
            )
        )
        .await,
        4
    );
    // a lista da ficha traz os mesmos campos
    let lista = negocio::da_pessoa(&b, p, tempo::agora()).await.unwrap();
    assert_eq!(lista[0].campos, n.campos);
    // e a ficha nao ganha campo do negocio
    let f = pessoa::ficha(&b, p, Visao { ver_pii: true }, tempo::agora())
        .await
        .unwrap();
    assert!(f.campos.is_empty(), "{:?}", f.campos);
}

#[tokio::test]
async fn chave_da_ficha_no_negocio_e_desconhecida_e_os_erros_voltam_juntos() {
    let b = banco().await;
    let p = ana(&b).await;
    criar(
        &b,
        NovoCampo {
            alvo: AlvoCampo::Pessoa,
            ..do_negocio("Apelido", TipoCampo::Texto)
        },
    )
    .await;
    criar(&b, do_negocio("Potência", TipoCampo::Numero)).await;
    let mut r = campos(
        negocio::criar(
            &b,
            &NovoNegocio {
                titulo: " ".into(),
                ..novo(p, &[("apelido", "x"), ("potencia", "1.234")])
            },
            &Autor::sistema(),
        )
        .await,
    );
    r.sort();
    assert_eq!(
        r,
        vec![
            ("campos.apelido".into(), "campo.desconhecido"),
            ("campos.potencia".into(), "campo.numero_ambiguo"),
            ("titulo".into(), "geral.obrigatorio"),
        ]
    );
    assert_eq!(contar(&b, "SELECT count(*) FROM negocio").await, 0);
    // e a ficha nao aceita chave do negocio
    let e = PessoaEntrada {
        nome: "Bia".into(),
        campos: com(&[("potencia", "5")]),
        ignorar_parecidas: true,
        ..Default::default()
    };
    assert_eq!(
        campos(pessoa::salvar(&b, None, e, &Autor::sistema()).await),
        vec![("campos.potencia".into(), "campo.desconhecido")]
    );
}

#[tokio::test]
async fn alterar_ausente_mantem_vazio_limpa_e_o_evento_leva_so_a_chave() {
    let b = banco().await;
    let p = ana(&b).await;
    criar(&b, do_negocio("Concorrente", TipoCampo::Texto)).await;
    criar(&b, do_negocio("Potência", TipoCampo::Numero)).await;
    let id = negocio::criar(
        &b,
        &novo(p, &[("concorrente", "Sol Forte"), ("potencia", "12")]),
        &Autor::sistema(),
    )
    .await
    .unwrap()
    .id;
    assert_eq!(
        alterar(&b, id, &[]).await.unwrap(),
        1,
        "nada mandado: nada muda"
    );
    assert_eq!(
        alterar(&b, id, &[("potencia", "12,0")]).await.unwrap(),
        1,
        "o mesmo valor escrito de outro jeito"
    );
    assert_eq!(alterar(&b, id, &[("concorrente", "")]).await.unwrap(), 2);
    let n = ler(&b, id).await;
    assert_eq!(valor(&n, "concorrente").valor, "");
    assert_eq!(valor(&n, "potencia").valor, "12", "o que nao veio fica");
    let ev = evento::do_alvo(&b, "negocio", id, None, 1).await.unwrap();
    assert_eq!(ev.itens[0].tipo, "negocio.alterado");
    assert_eq!(
        ev.itens[0].dados["campos"],
        serde_json::json!(["campo:concorrente"])
    );
    // o evento de abrir tambem nao leva valor
    let todos: Vec<String> = sqlx::query_scalar("SELECT dados FROM evento WHERE alvo = 'negocio'")
        .fetch_all(b.pool())
        .await
        .unwrap();
    for d in todos {
        assert!(!d.contains("Sol Forte"), "o valor foi ao evento: {d}");
    }
    // campo e titulo juntos: os dois no evento, uma revisao
    let mut a = AlteraNegocio {
        titulo: "Kit solar 2".into(),
        valor_centavos: n.valor_centavos,
        previsao: n.previsao.clone(),
        responsavel_id: n.responsavel_id,
        campos: com(&[("potencia", "15")]),
        rev: n.rev,
    };
    assert_eq!(
        negocio::alterar(&b, id, &a, &Autor::sistema())
            .await
            .unwrap()
            .rev,
        3
    );
    let ev = evento::do_alvo(&b, "negocio", id, None, 1).await.unwrap();
    assert_eq!(
        ev.itens[0].dados["campos"],
        serde_json::json!(["titulo", "campo:potencia"])
    );
    // erro no campo: nada grava
    a.rev = 3;
    a.titulo = "Outro".into();
    a.campos = com(&[("potencia", "doze")]);
    assert_eq!(
        campos(negocio::alterar(&b, id, &a, &Autor::sistema()).await),
        vec![("campos.potencia".into(), "campo.numero_invalido")]
    );
    assert_eq!(ler(&b, id).await.titulo, "Kit solar 2");
}

#[tokio::test]
async fn o_obrigatorio_barra_o_negocio_novo_e_nao_trava_o_antigo() {
    let b = banco().await;
    let p = ana(&b).await;
    let antigo = negocio::criar(&b, &novo(p, &[]), &Autor::sistema())
        .await
        .unwrap()
        .id;
    criar(
        &b,
        NovoCampo {
            obrigatorio: true,
            ..do_negocio("Indicação", TipoCampo::Texto)
        },
    )
    .await;
    assert_eq!(
        campos(negocio::criar(&b, &novo(p, &[]), &Autor::sistema()).await),
        vec![("campos.indicacao".into(), "geral.obrigatorio")]
    );
    assert_eq!(
        campos(negocio::criar(&b, &novo(p, &[("indicacao", " ")]), &Autor::sistema()).await),
        vec![("campos.indicacao".into(), "geral.obrigatorio")]
    );
    let novo_id = negocio::criar(&b, &novo(p, &[("indicacao", "Bia")]), &Autor::sistema())
        .await
        .unwrap()
        .id;
    // o antigo mostra pendente e grava o resto
    let n = ler(&b, antigo).await;
    assert!(valor(&n, "indicacao").pendente);
    let a = AlteraNegocio {
        titulo: "Kit grande".into(),
        valor_centavos: n.valor_centavos,
        previsao: String::new(),
        responsavel_id: None,
        campos: BTreeMap::new(),
        rev: n.rev,
    };
    negocio::alterar(&b, antigo, &a, &Autor::sistema())
        .await
        .unwrap();
    // limpar o que existe, nao
    assert_eq!(
        campos(alterar(&b, novo_id, &[("indicacao", "")]).await),
        vec![("campos.indicacao".into(), "geral.obrigatorio")]
    );
    assert!(!valor(&ler(&b, novo_id).await, "indicacao").pendente);
}

#[tokio::test]
async fn o_desativado_some_do_negocio_e_o_valor_fica() {
    let b = banco().await;
    let p = ana(&b).await;
    let c = criar(&b, do_negocio("Concorrente", TipoCampo::Texto)).await;
    let id = negocio::criar(
        &b,
        &novo(p, &[("concorrente", "Sol Forte")]),
        &Autor::sistema(),
    )
    .await
    .unwrap()
    .id;
    let d = campo::listar(&b, AlvoCampo::Negocio)
        .await
        .unwrap()
        .itens
        .remove(0);
    assert_eq!(d.valores, 1, "a configuracao conta o valor do negocio");
    let mut a = crm360_tipos::campo::AlteraCampo {
        rotulo: d.rotulo.clone(),
        tipo: d.tipo,
        ativo: false,
        rev: d.rev,
        ..Default::default()
    };
    campo::alterar(&b, c, &a, &Autor::sistema()).await.unwrap();
    assert!(ler(&b, id).await.campos.is_empty());
    // mandar a chave do desativado e' erro
    assert_eq!(
        campos(alterar(&b, id, &[("concorrente", "x")]).await),
        vec![("campos.concorrente".into(), "campo.desconhecido")]
    );
    a.ativo = true;
    a.rev += 1;
    campo::alterar(&b, c, &a, &Autor::sistema()).await.unwrap();
    assert_eq!(valor(&ler(&b, id).await, "concorrente").valor, "Sol Forte");
    // apagar a definicao com valor no negocio, nao
    assert!(matches!(
        campo::apagar(&b, c, a.rev + 1, &Autor::sistema()).await,
        Err(Erro::Conflito("campo.com_valor"))
    ));
}

#[tokio::test]
async fn sem_dado_pessoal_o_sensivel_e_o_texto_do_negocio_nao_aparecem() {
    let b = banco().await;
    let p = ana(&b).await;
    criar(&b, do_negocio("Concorrente", TipoCampo::Texto)).await;
    let plano = criar(
        &b,
        NovoCampo {
            sensivel: true,
            opcoes: vec!["Ouro".into(), "Prata".into()],
            ..do_negocio("Plano", TipoCampo::Opcao)
        },
    )
    .await;
    criar(&b, do_negocio("Potência", TipoCampo::Numero)).await;
    let id = negocio::criar(
        &b,
        &novo(
            p,
            &[
                ("concorrente", "Sol Forte"),
                ("plano", "ouro"),
                ("potencia", "5"),
            ],
        ),
        &Autor::sistema(),
    )
    .await
    .unwrap()
    .id;
    // a opcao escolhida sai da lista (arquiva): quem ve, ve o rotulo; quem nao ve, nao
    let d = campo::listar(&b, AlvoCampo::Negocio)
        .await
        .unwrap()
        .itens
        .into_iter()
        .find(|d| d.id == plano)
        .unwrap();
    let a = crm360_tipos::campo::AlteraCampo {
        rotulo: d.rotulo.clone(),
        tipo: d.tipo,
        sensivel: true,
        ativo: true,
        opcoes: vec![crm360_tipos::campo::OpcaoEntrada {
            chave: "prata".into(),
            rotulo: "Prata".into(),
            ativa: true,
        }],
        rev: d.rev,
        ..Default::default()
    };
    campo::alterar(&b, plano, &a, &Autor::sistema())
        .await
        .unwrap();
    let mut n = ler(&b, id).await;
    assert_eq!(
        valor(&n, "plano").opcoes.len(),
        2,
        "quem ve, ve a arquivada"
    );
    assert!(valor(&n, "plano").sensivel);
    mascara::negocio(&mut n);
    let vistos: Vec<(&str, &str, bool)> = n
        .campos
        .iter()
        .map(|c| (c.chave.as_str(), c.valor.as_str(), c.oculto))
        .collect();
    assert_eq!(
        vistos,
        [
            ("concorrente", "", true),
            ("plano", "", true),
            ("potencia", "5", false)
        ]
    );
    assert_eq!(
        valor(&n, "plano").opcoes.len(),
        1,
        "a arquivada entregaria qual era"
    );
    let json: Value = serde_json::to_value(&n.campos).unwrap();
    for segredo in ["Sol Forte", "ouro", "Ouro"] {
        assert!(
            !json.to_string().contains(segredo),
            "{segredo} vazou: {json}"
        );
    }
}

#[tokio::test]
async fn o_negocio_da_ficha_anonimizada_perde_os_valores() {
    let b = banco().await;
    let p = ana(&b).await;
    criar(&b, do_negocio("Concorrente", TipoCampo::Texto)).await;
    negocio::criar(
        &b,
        &novo(p, &[("concorrente", "Sol Forte")]),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let previa = crm360_core::titular::previa(&b, p).await.unwrap();
    assert_eq!(previa.campos_extras, 1);
}
