// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Campos customizados na lista e na planilha: o filtro pelo tipo (sem oraculo do valor mascarado), a coluna na
//! lista, a importacao de coluna para campo (o obrigatorio mapeado vale) e a exportacao que volta pela importacao.

use std::collections::BTreeMap;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_core::banco::Banco;
use crm360_core::campo;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::importacao;
use crm360_core::pessoa::{self, Visao};
use crm360_core::tempo;
use crm360_tipos::campo::{AlteraCampo, AlvoCampo, NovoCampo, OpcaoEntrada, TipoCampo};
use crm360_tipos::importacao::{AcaoLinha, CampoPlanilha, PedidoImportacao};
use crm360_tipos::pessoa::{BuscaPessoas, PessoaEntrada};

const VE: Visao = Visao { ver_pii: true };
const NAO_VE: Visao = Visao { ver_pii: false };

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn campos<T: std::fmt::Debug>(r: Result<T, Erro>) -> Vec<(String, &'static str)> {
    match r {
        Err(Erro::Campos(ps)) => ps.into_iter().map(|p| (p.campo, p.codigo)).collect(),
        outro => panic!("esperava campos, veio {outro:?}"),
    }
}

async fn criar(b: &Banco, rotulo: &str, tipo: TipoCampo, opcoes: &[&str]) -> i64 {
    campo::criar(
        b,
        &NovoCampo {
            alvo: AlvoCampo::Pessoa,
            rotulo: rotulo.into(),
            tipo,
            opcoes: opcoes.iter().map(|o| o.to_string()).collect(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap()
}

/// Liga `obrigatorio` e/ou `sensivel` (ou desativa) um campo que ja' existe.
async fn mudar(b: &Banco, id: i64, f: impl FnOnce(&mut AlteraCampo)) {
    let d = campo::listar(b, AlvoCampo::Pessoa)
        .await
        .unwrap()
        .itens
        .into_iter()
        .find(|d| d.id == id)
        .unwrap();
    let mut a = AlteraCampo {
        rotulo: d.rotulo.clone(),
        tipo: d.tipo,
        ajuda: d.ajuda.clone(),
        obrigatorio: d.obrigatorio,
        sensivel: d.sensivel,
        ativo: d.ativo,
        opcoes: d
            .opcoes
            .iter()
            .map(|o| OpcaoEntrada {
                chave: o.chave.clone(),
                rotulo: o.rotulo.clone(),
                ativa: o.ativa,
            })
            .collect(),
        rev: d.rev,
    };
    f(&mut a);
    campo::alterar(b, id, &a, &Autor::sistema()).await.unwrap();
}

async fn salvar(b: &Banco, nome: &str, pares: &[(&str, &str)]) -> i64 {
    let e = PessoaEntrada {
        nome: nome.into(),
        campos: pares
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<BTreeMap<_, _>>(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

fn busca(campo: &str) -> BuscaPessoas {
    BuscaPessoas {
        campo: campo.into(),
        ..Default::default()
    }
}

async fn nomes(b: &Banco, q: &BuscaPessoas, v: Visao) -> Vec<String> {
    let mut n: Vec<String> = pessoa::listar(b, q, v, tempo::agora())
        .await
        .unwrap()
        .itens
        .into_iter()
        .map(|p| p.nome)
        .collect();
    n.sort();
    n
}

/// Tres fichas com plano (opcao), vip (sim/nao), area (numero), renda (moeda), visita (data) e apelido (texto).
async fn semear(b: &Banco) {
    criar(b, "Plano", TipoCampo::Opcao, &["Ouro", "Prata"]).await;
    criar(b, "VIP", TipoCampo::SimNao, &[]).await;
    criar(b, "Área", TipoCampo::Numero, &[]).await;
    criar(b, "Renda", TipoCampo::Moeda, &[]).await;
    criar(b, "Visita", TipoCampo::Data, &[]).await;
    criar(b, "Apelido", TipoCampo::Texto, &[]).await;
    salvar(
        b,
        "Ana",
        &[
            ("plano", "ouro"),
            ("vip", "sim"),
            ("area", "50"),
            ("renda", "2.800"),
            ("visita", "10/12/2026"),
            ("apelido", "Aninha"),
        ],
    )
    .await;
    salvar(
        b,
        "Bia",
        &[
            ("plano", "prata"),
            ("vip", "nao"),
            ("area", "120,5"),
            ("renda", "10.000,00"),
            ("visita", "2026-12-20"),
        ],
    )
    .await;
    salvar(b, "Caio", &[]).await;
}

// ------------------------------------------------------------------ filtro

#[tokio::test]
async fn filtra_pela_opcao_pela_chave_ou_pelo_rotulo_e_pelo_sim_nao() {
    let b = banco().await;
    semear(&b).await;
    let mut q = busca("plano");
    q.campo_valor = "ouro".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Ana"]);
    q.campo_valor = "PRATA".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Bia"], "pelo rotulo, sem caixa");
    let mut q = busca("vip");
    q.campo_valor = "sim".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Ana"]);
    q.campo_valor = "n".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Bia"]);
}

#[tokio::test]
async fn filtra_numero_moeda_e_data_por_faixa_com_os_dois_lados_inclusive() {
    let b = banco().await;
    semear(&b).await;
    let mut q = busca("area");
    q.campo_de = "50".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Ana", "Bia"], "50 entra");
    q.campo_de = "50,01".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Bia"]);
    q.campo_de = String::new();
    q.campo_ate = "120,5".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Ana", "Bia"], "120,5 entra");
    q.campo_ate = "120".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Ana"]);

    let mut q = busca("renda");
    q.campo_de = "2.800".into();
    q.campo_ate = "2.800,00".into();
    assert_eq!(
        nomes(&b, &q, VE).await,
        ["Ana"],
        "2.800 sao dois mil e oitocentos reais"
    );
    q.campo_ate = "10.000".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Ana", "Bia"]);

    let mut q = busca("visita");
    q.campo_de = "11/12/2026".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Bia"]);
    q.campo_ate = "2026-12-19".into();
    assert!(nomes(&b, &q, VE).await.is_empty());
    q.campo_de = "2026-12-10".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Ana"]);
}

#[tokio::test]
async fn sem_valor_traz_as_pendentes_e_com_valor_o_resto() {
    let b = banco().await;
    semear(&b).await;
    let mut q = busca("plano");
    q.campo_vazio = Some(true);
    assert_eq!(nomes(&b, &q, VE).await, ["Caio"]);
    q.campo_vazio = Some(false);
    assert_eq!(nomes(&b, &q, VE).await, ["Ana", "Bia"]);
    // o texto filtra so' por ter ou nao ter
    let mut q = busca("apelido");
    q.campo_vazio = Some(false);
    assert_eq!(nomes(&b, &q, VE).await, ["Ana"]);
    // o filtro soma com os outros
    q.texto = "bia".into();
    assert!(nomes(&b, &q, VE).await.is_empty());
}

#[tokio::test]
async fn o_filtro_pagina_pelo_cursor() {
    let b = banco().await;
    semear(&b).await;
    let mut q = busca("plano");
    q.campo_vazio = Some(false);
    q.limite = 1;
    let p1 = pessoa::listar(&b, &q, VE, tempo::agora()).await.unwrap();
    assert_eq!(p1.itens.len(), 1);
    q.antes_de = p1.proxima;
    let p2 = pessoa::listar(&b, &q, VE, tempo::agora()).await.unwrap();
    assert_eq!(p2.itens.len(), 1);
    assert_eq!(p2.proxima, None);
    assert_ne!(p1.itens[0].id, p2.itens[0].id);
}

#[tokio::test]
async fn filtro_sem_sentido_e_recusado_no_parametro_certo() {
    let b = banco().await;
    semear(&b).await;
    let desativado = criar(&b, "Antigo", TipoCampo::Opcao, &["X"]).await;
    mudar(&b, desativado, |a| a.ativo = false).await;
    let err = |q: BuscaPessoas| {
        let b = b.clone();
        async move { campos(pessoa::listar(&b, &q, VE, tempo::agora()).await) }
    };
    assert_eq!(
        err(BuscaPessoas {
            campo: "nao_existe".into(),
            campo_vazio: Some(true),
            ..Default::default()
        })
        .await,
        [("campo".to_string(), "campo.desconhecido")]
    );
    let mut q = busca("antigo");
    q.campo_vazio = Some(true);
    assert_eq!(
        err(q).await,
        [("campo".to_string(), "campo.desconhecido")],
        "desativado nao filtra"
    );
    assert_eq!(
        err(busca("plano")).await,
        [("campo".to_string(), "campo.filtro_invalido")],
        "so' o campo, sem o que procurar"
    );
    let mut q = busca("apelido");
    q.campo_valor = "Aninha".into();
    assert_eq!(
        err(q).await,
        [("campo_valor".to_string(), "campo.filtro_invalido")],
        "texto nao filtra pelo valor"
    );
    let mut q = busca("plano");
    q.campo_de = "1".into();
    assert_eq!(
        err(q).await,
        [("campo_de".to_string(), "campo.filtro_invalido")],
        "opcao nao tem faixa"
    );
    let mut q = busca("area");
    q.campo_valor = "50".into();
    assert_eq!(
        err(q).await,
        [("campo_valor".to_string(), "campo.filtro_invalido")],
        "numero vai por faixa"
    );
    let mut q = busca("plano");
    q.campo_valor = "ouro".into();
    q.campo_vazio = Some(true);
    assert_eq!(
        err(q).await,
        [("campo_vazio".to_string(), "campo.filtro_invalido")],
        "valor e sem valor juntos"
    );
    let mut q = busca("area");
    q.campo_de = "1.234".into();
    assert_eq!(
        err(q).await,
        [("campo_de".to_string(), "campo.numero_ambiguo")]
    );
    let mut q = busca("visita");
    q.campo_ate = "32/12/2026".into();
    assert_eq!(
        err(q).await,
        [("campo_ate".to_string(), "campo.data_invalida")]
    );
    let mut q = busca("plano");
    q.campo_valor = "bronze".into();
    assert_eq!(
        err(q).await,
        [("campo_valor".to_string(), "campo.opcao_invalida")]
    );
    assert_eq!(
        err(BuscaPessoas {
            campo_valor: "ouro".into(),
            ..Default::default()
        })
        .await,
        [("campo".to_string(), "campo.filtro_invalido")],
        "valor sem campo"
    );
}

#[tokio::test]
async fn sem_dado_pessoal_o_campo_sensivel_nao_filtra_pelo_valor() {
    let b = banco().await;
    semear(&b).await;
    let plano = campo::listar(&b, AlvoCampo::Pessoa)
        .await
        .unwrap()
        .itens
        .into_iter()
        .find(|d| d.chave == "plano")
        .unwrap()
        .id;
    mudar(&b, plano, |a| a.sensivel = true).await;
    let mut q = busca("plano");
    q.campo_valor = "ouro".into();
    assert_eq!(nomes(&b, &q, VE).await, ["Ana"], "quem ve, filtra");
    assert_eq!(
        campos(pessoa::listar(&b, &q, NAO_VE, tempo::agora()).await),
        [("campo_valor".to_string(), "campo.filtro_oculto")],
        "o filtro diria o valor que a mascara esconde"
    );
    let mut q = busca("plano");
    q.campo_vazio = Some(true);
    assert_eq!(
        nomes(&b, &q, NAO_VE).await,
        ["Caio"],
        "ter ou nao ter a ficha ja' mostra (oculto)"
    );
    // o que nao e' sensivel filtra para todo perfil
    let mut q = busca("area");
    q.campo_de = "100".into();
    assert_eq!(nomes(&b, &q, NAO_VE).await, ["Bia"]);
}

// ------------------------------------------------------------------ coluna

#[tokio::test]
async fn as_colunas_vem_na_ordem_pedida_com_o_valor_de_cada_ficha() {
    let b = banco().await;
    semear(&b).await;
    let q = BuscaPessoas {
        colunas: " renda , plano,renda".into(),
        ..Default::default()
    };
    let p = pessoa::listar(&b, &q, VE, tempo::agora()).await.unwrap();
    let por_nome = |n: &str| p.itens.iter().find(|i| i.nome == n).unwrap().clone();
    let ana = por_nome("Ana");
    let chaves: Vec<&str> = ana.campos.iter().map(|c| c.chave.as_str()).collect();
    assert_eq!(chaves, ["renda", "plano"], "na ordem pedida, sem repetir");
    assert_eq!(ana.campos[0].valor, "2.800,00");
    assert_eq!(ana.campos[1].valor, "ouro");
    assert_eq!(ana.campos[1].opcoes.len(), 2, "o rotulo da opcao vem junto");
    let caio = por_nome("Caio");
    assert_eq!(caio.campos.len(), 2, "sem valor tambem vem (vazio)");
    assert!(caio.campos.iter().all(|c| c.valor.is_empty()));
    let sem = pessoa::listar(&b, &BuscaPessoas::default(), VE, tempo::agora())
        .await
        .unwrap();
    assert!(
        sem.itens.iter().all(|i| i.campos.is_empty()),
        "sem colunas, nada"
    );
}

#[tokio::test]
async fn a_coluna_sai_mascarada_como_na_ficha() {
    let b = banco().await;
    semear(&b).await;
    let plano = campo::listar(&b, AlvoCampo::Pessoa)
        .await
        .unwrap()
        .itens
        .into_iter()
        .find(|d| d.chave == "plano")
        .unwrap()
        .id;
    mudar(&b, plano, |a| a.sensivel = true).await;
    let q = BuscaPessoas {
        colunas: "plano,apelido,area".into(),
        texto: "ana".into(),
        ..Default::default()
    };
    let p = pessoa::listar(&b, &q, NAO_VE, tempo::agora())
        .await
        .unwrap();
    let ana = &p.itens[0];
    assert_eq!(
        ana.campos
            .iter()
            .map(|c| (c.chave.as_str(), c.valor.as_str(), c.oculto))
            .collect::<Vec<_>>(),
        [
            ("plano", "", true),
            ("apelido", "", true),
            ("area", "50", false)
        ]
    );
}

#[tokio::test]
async fn coluna_desconhecida_ou_demais_e_recusada() {
    let b = banco().await;
    semear(&b).await;
    let q = BuscaPessoas {
        colunas: "plano,xyz".into(),
        ..Default::default()
    };
    assert_eq!(
        campos(pessoa::listar(&b, &q, VE, tempo::agora()).await),
        [("colunas".to_string(), "campo.desconhecido")]
    );
    let q = BuscaPessoas {
        colunas: "plano,vip,area,renda".into(),
        ..Default::default()
    };
    assert_eq!(
        campos(pessoa::listar(&b, &q, VE, tempo::agora()).await),
        [("colunas".to_string(), "campo.colunas_demais")]
    );
}

// ------------------------------------------------------------------ importacao

fn pedido(conteudo: &str) -> PedidoImportacao {
    PedidoImportacao {
        arquivo: "x.csv".into(),
        conteudo: BASE64.encode(conteudo.as_bytes()),
        ..Default::default()
    }
}

async fn contar(b: &Banco, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(b.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn o_cabecalho_sugere_o_campo_pelo_rotulo_pela_chave_ou_por_campo_chave() {
    let b = banco().await;
    criar(&b, "Profissão", TipoCampo::Texto, &[]).await;
    criar(&b, "Área m2", TipoCampo::Numero, &[]).await;
    criar(&b, "Canal", TipoCampo::Texto, &[]).await;
    let s = importacao::simular(
        &b,
        &pedido("Nome;PROFISSAO;area_m2;Canal;campo:canal\nAna;Dentista;50;Site;Indicacao\n"),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!(
        s.mapa,
        [
            Some(CampoPlanilha::Nome),
            None,
            None,
            Some(CampoPlanilha::Origem),
            None
        ],
        "o campo fixo vem primeiro (Canal e' sinonimo de origem)"
    );
    assert_eq!(
        s.campos,
        [
            None,
            Some("profissao".to_string()),
            Some("area_m2".to_string()),
            None,
            Some("canal".to_string())
        ]
    );
}

#[tokio::test]
async fn a_coluna_mapeada_grava_o_campo_pelo_tipo_e_o_erro_fica_na_linha() {
    let b = banco().await;
    criar(&b, "Renda", TipoCampo::Moeda, &[]).await;
    criar(&b, "Plano", TipoCampo::Opcao, &["Ouro", "Prata"]).await;
    let autor = Autor::usuario(b.criar_usuario_para_teste("ana", true).await.unwrap());
    let p = pedido("Nome;Renda;Plano\nAna;2.800;Ouro\nBia;abc;prata\nCaio;;\n");
    let (lote, s) = importacao::importar(&b, &p, &autor, tempo::agora())
        .await
        .unwrap();
    assert_eq!((s.criar, s.erros), (2, 1));
    let erro = s.linhas.iter().find(|l| l.acao == AcaoLinha::Erro).unwrap();
    assert_eq!(erro.linha, 3);
    assert_eq!(erro.erros[0].campo, "campos.renda");
    assert_eq!(erro.erros[0].codigo, "campo.moeda_invalida");
    assert_eq!(
        contar(&b, "SELECT inteiro FROM campo_valor v JOIN campo_def d ON d.id = v.campo_id WHERE d.chave = 'renda'")
            .await,
        280_000
    );
    assert_eq!(
        contar(&b, "SELECT count(*) FROM campo_valor").await,
        2,
        "celula vazia nao grava"
    );
    let mapa: String = sqlx::query_scalar("SELECT mapa FROM importacao WHERE id = ?")
        .bind(lote)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(mapa, r#"["nome","campo:renda","campo:plano"]"#);
}

#[tokio::test]
async fn obrigatorio_mapeado_vale_na_linha_e_o_nao_mapeado_fica_pendente() {
    let b = banco().await;
    let plano = criar(&b, "Plano", TipoCampo::Opcao, &["Ouro"]).await;
    let cpf = criar(&b, "Indicado por", TipoCampo::Texto, &[]).await;
    mudar(&b, plano, |a| a.obrigatorio = true).await;
    mudar(&b, cpf, |a| a.obrigatorio = true).await;
    let s = importacao::simular(
        &b,
        &pedido("Nome;Plano\nAna;Ouro\nBia;\n"),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!((s.criar, s.erros), (1, 1));
    let erro = s.linhas.iter().find(|l| l.acao == AcaoLinha::Erro).unwrap();
    assert_eq!(
        (erro.erros[0].campo.as_str(), erro.erros[0].codigo.as_str()),
        ("campos.plano", "geral.obrigatorio")
    );
    // "Indicado por" nao veio na planilha: a ficha nasce pendente nele
    importacao::importar(
        &b,
        &pedido("Nome;Plano\nAna;Ouro\n"),
        &Autor::sistema(),
        tempo::agora(),
    )
    .await
    .unwrap();
    let id: i64 = sqlx::query_scalar("SELECT id FROM pessoa WHERE nome = 'Ana'")
        .fetch_one(b.pool())
        .await
        .unwrap();
    let f = pessoa::ficha(&b, id, VE, tempo::agora()).await.unwrap();
    let indicado = f.campos.iter().find(|c| c.chave == "indicado_por").unwrap();
    assert!(indicado.pendente);
}

#[tokio::test]
async fn o_mapa_de_campos_escolhido_e_conferido() {
    let b = banco().await;
    criar(&b, "Plano", TipoCampo::Opcao, &["Ouro"]).await;
    criar(&b, "Renda", TipoCampo::Moeda, &[]).await;
    let mut p = pedido("Nome;Coluna\nAna;Ouro\n");
    p.mapa = Some(vec![Some(CampoPlanilha::Nome), None]);
    let s = importacao::simular(&b, &p, &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(
        s.campos,
        [None, None],
        "com mapa e sem campos, nada sugerido"
    );
    p.campos = Some(vec![None, Some("plano".into())]);
    let s = importacao::simular(&b, &p, &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(s.campos, [None, Some("plano".to_string())]);
    assert_eq!(s.criar, 1);
    let erro = |p: &PedidoImportacao| {
        let b = b.clone();
        let p = p.clone();
        async move { campos(importacao::simular(&b, &p, &Autor::sistema()).await) }
    };
    p.campos = Some(vec![None]);
    assert_eq!(
        erro(&p).await,
        [("campos".to_string(), "importacao.mapa_invalido")]
    );
    p.campos = Some(vec![Some("renda".into()), Some("renda".into())]);
    p.mapa = Some(vec![None, None]);
    assert_eq!(
        erro(&p).await,
        [("campos".to_string(), "importacao.campo_repetido")]
    );
    p.mapa = Some(vec![Some(CampoPlanilha::Nome), None]);
    p.campos = Some(vec![Some("plano".into()), None]);
    assert_eq!(
        erro(&p).await,
        [("campos".to_string(), "importacao.coluna_em_dois")]
    );
    p.campos = Some(vec![None, Some("xyz".into())]);
    assert_eq!(
        erro(&p).await,
        [("campos".to_string(), "campo.desconhecido")]
    );
}

// ------------------------------------------------------------------ exportacao

#[tokio::test]
async fn a_exportacao_leva_os_campos_ativos_e_volta_pela_importacao() {
    let b = banco().await;
    criar(&b, "Renda", TipoCampo::Moeda, &[]).await;
    criar(&b, "Canal", TipoCampo::Opcao, &["Site", "Loja"]).await;
    let velho = criar(&b, "Velho", TipoCampo::Texto, &[]).await;
    salvar(
        &b,
        "Ana",
        &[("renda", "2.800"), ("canal", "loja"), ("velho", "x")],
    )
    .await;
    mudar(&b, velho, |a| a.ativo = false).await;
    let csv = importacao::exportar(&b, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    let mut linhas = csv.trim_start_matches('\u{FEFF}').lines();
    let cab = linhas.next().unwrap();
    assert!(
        cab.ends_with(";Criado em;Renda;campo:canal"),
        "o rotulo, e campo:<chave> no que colide com sinonimo: {cab}"
    );
    assert!(!cab.contains("Velho"), "desativado nao sai");
    let ana = linhas.next().unwrap();
    assert!(ana.ends_with(";2.800,00;loja"), "{ana}");

    // a mesma planilha num banco com os mesmos campos volta inteira
    let outro = banco().await;
    criar(&outro, "Renda", TipoCampo::Moeda, &[]).await;
    criar(&outro, "Canal", TipoCampo::Opcao, &["Site", "Loja"]).await;
    let s = importacao::simular(&outro, &pedido(&csv), &Autor::sistema())
        .await
        .unwrap();
    let n = s.cabecalho.len();
    assert_eq!(
        &s.campos[n - 2..],
        [Some("renda".to_string()), Some("canal".to_string())]
    );
    assert_eq!(s.mapa[n - 2..], [None, None]);
    importacao::importar(&outro, &pedido(&csv), &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    let id: i64 = sqlx::query_scalar("SELECT id FROM pessoa WHERE nome = 'Ana'")
        .fetch_one(outro.pool())
        .await
        .unwrap();
    let f = pessoa::ficha(&outro, id, VE, tempo::agora()).await.unwrap();
    let v: Vec<(&str, &str)> = f
        .campos
        .iter()
        .map(|c| (c.chave.as_str(), c.valor.as_str()))
        .collect();
    assert_eq!(v, [("renda", "2.800,00"), ("canal", "loja")]);
}
