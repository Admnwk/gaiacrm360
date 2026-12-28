// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Campos customizados: o valor pelo tipo, a definicao do administrador (nada que a ficha gravou se perde), o valor na
//! gravacao da ficha (ausente mantem, vazio limpa), o obrigatorio que nao trava ficha antiga e a mascara.

use std::collections::BTreeMap;

use crm360_core::banco::Banco;
use crm360_core::campo::{
    self, chave_do_rotulo, ler_data, ler_moeda, ler_numero, ler_sim_nao, moeda_texto, numero_texto,
    MAX_ATIVOS, MAX_OPCOES,
};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::pessoa::{self, Visao};
use crm360_core::tempo;
use crm360_tipos::campo::{
    AlteraCampo, AlvoCampo, CampoDef, NovoCampo, OpcaoEntrada, OrdemCampos, TipoCampo, ValorCampo,
};
use crm360_tipos::pessoa::{Ficha, PessoaEntrada};
use serde_json::Value;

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

fn conflito<T: std::fmt::Debug>(r: Result<T, Erro>) -> &'static str {
    match r {
        Err(Erro::Conflito(c)) => c,
        outro => panic!("esperava conflito, veio {outro:?}"),
    }
}

async fn contar(b: &Banco, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(b.pool())
        .await
        .unwrap()
}

fn novo(rotulo: &str, tipo: TipoCampo) -> NovoCampo {
    NovoCampo {
        alvo: AlvoCampo::Pessoa,
        rotulo: rotulo.into(),
        tipo,
        ..Default::default()
    }
}

async fn criar(b: &Banco, n: NovoCampo) -> i64 {
    campo::criar(b, &n, &Autor::sistema()).await.unwrap()
}

async fn def(b: &Banco, id: i64) -> CampoDef {
    campo::listar(b, AlvoCampo::Pessoa)
        .await
        .unwrap()
        .itens
        .into_iter()
        .find(|d| d.id == id)
        .unwrap()
}

/// A alteracao com o que a definicao tem hoje (o teste muda o que quer).
fn como_esta(d: &CampoDef) -> AlteraCampo {
    AlteraCampo {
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
    }
}

fn com(pares: &[(&str, &str)]) -> BTreeMap<String, String> {
    pares
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn pessoa_com(nome: &str, pares: &[(&str, &str)]) -> PessoaEntrada {
    PessoaEntrada {
        nome: nome.into(),
        campos: com(pares),
        ignorar_parecidas: true,
        ..Default::default()
    }
}

async fn salvar(b: &Banco, e: PessoaEntrada) -> i64 {
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

async fn ficha(b: &Banco, id: i64, v: Visao) -> Ficha {
    pessoa::ficha(b, id, v, tempo::agora()).await.unwrap()
}

fn valor<'a>(f: &'a Ficha, chave: &str) -> &'a ValorCampo {
    f.campos
        .iter()
        .find(|c| c.chave == chave)
        .unwrap_or_else(|| panic!("sem o campo {chave}: {:?}", f.campos))
}

/// Edita a ficha mandando so' os campos dados (o resto como esta).
async fn editar(b: &Banco, id: i64, pares: &[(&str, &str)]) -> Result<i64, Erro> {
    let f = ficha(b, id, VE).await;
    let e = PessoaEntrada {
        nome: f.pessoa.nome.clone(),
        rev: f.pessoa.rev,
        campos: com(pares),
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(b, Some(id), e, &Autor::sistema())
        .await
        .map(|g| g.rev)
}

// ------------------------------------------------------------------ regras puras

#[test]
fn o_numero_tem_virgula_decimal_e_o_milhar_sem_virgula_e_ambiguo() {
    for (t, esperado) in [
        ("12", Ok(12.0)),
        ("-3", Ok(-3.0)),
        ("12,5", Ok(12.5)),
        ("1.234,5", Ok(1234.5)),
        ("1234,5", Ok(1234.5)),
        ("12.345.678,9", Ok(12_345_678.9)),
        (" 0,25 ", Ok(0.25)),
        // o ponto decimal sozinho (sem grupo de 3 depois) nao e' ambiguo
        ("12.5", Ok(12.5)),
        ("1.2345", Ok(1.2345)),
        // milhar ou decimal? recusa em vez de gravar mil vezes menos (ou mais)
        ("1.234", Err("campo.numero_ambiguo")),
        ("12.345.678", Err("campo.numero_ambiguo")),
        ("-1.234", Err("campo.numero_ambiguo")),
        ("1e3", Err("campo.numero_invalido")),
        ("1,2,3", Err("campo.numero_invalido")),
        ("12,", Err("campo.numero_invalido")),
        (",5", Err("campo.numero_invalido")),
        ("12.", Err("campo.numero_invalido")),
        ("1.23,4", Err("campo.numero_invalido")),
        ("doze", Err("campo.numero_invalido")),
        ("inf", Err("campo.numero_invalido")),
        ("1234567890123456", Err("campo.numero_invalido")),
    ] {
        assert_eq!(ler_numero(t), esperado, "{t:?}");
    }
    assert_eq!(numero_texto(1234.5), "1234,5");
    assert_eq!(numero_texto(12.0), "12");
    assert_eq!(numero_texto(-0.0), "0");
    assert_eq!(ler_numero(&numero_texto(0.1)), Ok(0.1));
}

#[test]
fn a_moeda_segue_a_regra_do_valor_do_negocio() {
    for (t, esperado) in [
        ("2800", Some(280_000)),
        ("2.800", Some(280_000)),
        ("2.800,5", Some(280_050)),
        ("2800,50", Some(280_050)),
        ("R$ 1.234.567,89", Some(123_456_789)),
        ("2.80", None),
        ("28.00,00", None),
        (".800", None),
        ("2800,505", None),
        ("-10", None),
        ("dez", None),
        ("99999999999999999999", None),
    ] {
        assert_eq!(ler_moeda(t), esperado, "{t:?}");
    }
    assert_eq!(moeda_texto(280_050), "2.800,50");
    assert_eq!(moeda_texto(5), "0,05");
    assert_eq!(moeda_texto(-5), "-0,05");
    assert_eq!(moeda_texto(-280_050), "-2.800,50");
    assert_eq!(ler_moeda(&moeda_texto(123_456_789)), Some(123_456_789));
}

#[test]
fn data_sim_nao_e_chave() {
    let d = |t: &str| ler_data(t).map(tempo::data_texto);
    assert_eq!(d("2026-12-10").as_deref(), Some("2026-12-10"));
    assert_eq!(d("10/12/2026").as_deref(), Some("2026-12-10"));
    assert_eq!(d("31/02/2026"), None);
    assert_eq!(d("2026-13-01"), None);
    // o fim do calendario: somar um dia ou trocar o fuso passaria dele
    for fora in ["9999-12-31", "31/12/9999", "0001-01-01", "01/01/0001"] {
        assert_eq!(d(fora), None, "{fora}");
    }
    assert_eq!(d("10/12/26"), None);
    for t in ["sim", "Sim", "S", "1", "true"] {
        assert_eq!(ler_sim_nao(t), Some(true), "{t}");
    }
    for t in ["nao", "NÃO", "n", "0", "false"] {
        assert_eq!(ler_sim_nao(t), Some(false), "{t}");
    }
    assert_eq!(ler_sim_nao("talvez"), None);
    assert_eq!(chave_do_rotulo("Religião / Crença"), "religiao_crenca");
    assert_eq!(chave_do_rotulo("  Área (m²) "), "area_m");
    assert_eq!(chave_do_rotulo("2 contato"), "c_2_contato");
    assert_eq!(chave_do_rotulo("!!!"), "campo");
    assert_eq!(chave_do_rotulo(&"a".repeat(50)).len(), 40);
}

// ------------------------------------------------------------------ definicao

#[tokio::test]
async fn criar_tira_a_chave_do_rotulo_e_o_rotulo_e_unico_sem_acento() {
    let b = banco().await;
    let id = criar(&b, novo("Religião", TipoCampo::Texto)).await;
    let d = def(&b, id).await;
    assert_eq!(
        (d.chave.as_str(), d.ativo, d.valores),
        ("religiao", true, 0)
    );
    let r = campo::criar(&b, &novo("RELIGIAO", TipoCampo::Texto), &Autor::sistema()).await;
    assert_eq!(campos(r), vec![("rotulo".into(), "campo.rotulo_repetido")]);
    // desativado, o rotulo fica livre; a chave nao repete
    let mut a = como_esta(&d);
    a.ativo = false;
    campo::alterar(&b, id, &a, &Autor::sistema()).await.unwrap();
    let r = campo::criar(
        &b,
        &NovoCampo {
            opcoes: vec!["Católica".into()],
            ..novo("Religião", TipoCampo::Opcao)
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!(def(&b, r).await.chave, "religiao_2");
    // o evento guarda a chave e o rotulo
    let dados: String = sqlx::query_scalar(
        "SELECT dados FROM evento WHERE tipo = 'campo.configurado' AND alvo_id = ? ORDER BY id LIMIT 1",
    )
    .bind(id)
    .fetch_one(b.pool())
    .await
    .unwrap();
    let dados: Value = serde_json::from_str(&dados).unwrap();
    assert_eq!(dados["acao"], "criado");
    assert_eq!(dados["chave"], "religiao");
    assert_eq!(dados["rotulo"], "Religião");
}

#[tokio::test]
async fn campo_de_opcao_pede_opcao_sem_repetir_e_ate_o_teto() {
    let b = banco().await;
    let r = campo::criar(&b, &novo("Plano", TipoCampo::Opcao), &Autor::sistema()).await;
    assert_eq!(campos(r), vec![("opcoes".into(), "campo.sem_opcoes")]);
    let r = campo::criar(
        &b,
        &NovoCampo {
            opcoes: vec!["Ouro".into(), "ouro ".into(), "".into()],
            ..novo("Plano", TipoCampo::Opcao)
        },
        &Autor::sistema(),
    )
    .await;
    assert_eq!(
        campos(r),
        vec![
            ("opcoes.1".into(), "campo.opcao_repetida"),
            ("opcoes.2".into(), "geral.obrigatorio")
        ]
    );
    let muitas: Vec<String> = (0..=MAX_OPCOES).map(|i| format!("Opção {i}")).collect();
    let r = campo::criar(
        &b,
        &NovoCampo {
            opcoes: muitas,
            ..novo("Plano", TipoCampo::Opcao)
        },
        &Autor::sistema(),
    )
    .await;
    assert_eq!(campos(r), vec![("opcoes".into(), "campo.opcoes_limite")]);
    let id = criar(
        &b,
        NovoCampo {
            opcoes: vec!["Ouro".into(), "Prata".into()],
            ..novo("Plano", TipoCampo::Opcao)
        },
    )
    .await;
    let d = def(&b, id).await;
    let chaves: Vec<&str> = d.opcoes.iter().map(|o| o.chave.as_str()).collect();
    assert_eq!(chaves, ["ouro", "prata"]);
}

#[tokio::test]
async fn cabem_30_campos_ativos() {
    let b = banco().await;
    for i in 0..MAX_ATIVOS {
        criar(&b, novo(&format!("Campo {i}"), TipoCampo::Texto)).await;
    }
    let r = campo::criar(&b, &novo("Mais um", TipoCampo::Texto), &Autor::sistema()).await;
    assert_eq!(campos(r), vec![("rotulo".into(), "campo.limite")]);
}

#[tokio::test]
async fn renomear_a_opcao_nao_mexe_no_valor_e_a_que_sai_da_lista_se_arquiva() {
    let b = banco().await;
    let id = criar(
        &b,
        NovoCampo {
            opcoes: vec!["Ouro".into(), "Prata".into()],
            ..novo("Plano", TipoCampo::Opcao)
        },
    )
    .await;
    let p = salvar(&b, pessoa_com("Ana", &[("plano", "prata")])).await;
    let d = def(&b, id).await;
    let mut a = como_esta(&d);
    // Prata vira "Prata plus" e Ouro sai da lista
    a.opcoes = vec![OpcaoEntrada {
        chave: "prata".into(),
        rotulo: "Prata plus".into(),
        ativa: true,
    }];
    campo::alterar(&b, id, &a, &Autor::sistema()).await.unwrap();
    let d = def(&b, id).await;
    let opcoes: Vec<(&str, &str, bool)> = d
        .opcoes
        .iter()
        .map(|o| (o.chave.as_str(), o.rotulo.as_str(), o.ativa))
        .collect();
    assert_eq!(
        opcoes,
        [("prata", "Prata plus", true), ("ouro", "Ouro", false)]
    );
    let f = ficha(&b, p, VE).await;
    assert_eq!(valor(&f, "plano").valor, "prata");
    // a arquivada nao se escolhe
    assert_eq!(
        campos(editar(&b, p, &[("plano", "Ouro")]).await),
        vec![("campos.plano".into(), "campo.opcao_invalida")]
    );
    // chave de opcao que nao existe no campo
    let mut a = como_esta(&d);
    a.opcoes.push(OpcaoEntrada {
        chave: "bronze".into(),
        rotulo: "Bronze".into(),
        ativa: true,
    });
    assert_eq!(
        campos(campo::alterar(&b, id, &a, &Autor::sistema()).await),
        vec![("opcoes.2".into(), "campo.opcao_invalida")]
    );
}

#[tokio::test]
async fn a_opcao_arquivada_que_a_ficha_usa_continua_aparecendo_nela() {
    let b = banco().await;
    let id = criar(
        &b,
        NovoCampo {
            opcoes: vec!["Ouro".into(), "Prata".into()],
            ..novo("Plano", TipoCampo::Opcao)
        },
    )
    .await;
    let p = salvar(&b, pessoa_com("Ana", &[("plano", "ouro")])).await;
    let mut a = como_esta(&def(&b, id).await);
    a.opcoes[0].ativa = false;
    campo::alterar(&b, id, &a, &Autor::sistema()).await.unwrap();
    let f = ficha(&b, p, VE).await;
    let v = valor(&f, "plano");
    assert_eq!(v.valor, "ouro");
    assert!(
        v.opcoes.iter().any(|o| o.chave == "ouro" && !o.ativa),
        "{v:?}"
    );
    // mandar o mesmo valor de volta nao e' erro nem mudanca
    let rev = f.pessoa.rev;
    assert_eq!(editar(&b, p, &[("plano", "ouro")]).await.unwrap(), rev);
    // outra ficha nao ve a arquivada na lista
    let q = salvar(&b, pessoa_com("Bia", &[])).await;
    let f = ficha(&b, q, VE).await;
    let chaves: Vec<&str> = valor(&f, "plano")
        .opcoes
        .iter()
        .map(|o| o.chave.as_str())
        .collect();
    assert_eq!(chaves, ["prata"]);
}

#[tokio::test]
async fn o_tipo_so_muda_sem_valor_e_sem_mudanca_nao_grava() {
    let b = banco().await;
    let id = criar(&b, novo("Área", TipoCampo::Texto)).await;
    let d = def(&b, id).await;
    let eventos = contar(&b, "SELECT count(*) FROM evento").await;
    campo::alterar(&b, id, &como_esta(&d), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(contar(&b, "SELECT count(*) FROM evento").await, eventos);
    assert_eq!(def(&b, id).await.rev, d.rev);
    let mut a = como_esta(&d);
    a.tipo = TipoCampo::Numero;
    campo::alterar(&b, id, &a, &Autor::sistema()).await.unwrap();
    let p = salvar(&b, pessoa_com("Ana", &[("area", "12,5")])).await;
    let _ = p;
    let d = def(&b, id).await;
    assert_eq!((d.tipo, d.valores), (TipoCampo::Numero, 1));
    let mut a = como_esta(&d);
    a.tipo = TipoCampo::Texto;
    assert_eq!(
        campos(campo::alterar(&b, id, &a, &Autor::sistema()).await),
        vec![("tipo".into(), "campo.tipo_com_valor")]
    );
    // revisao velha
    let mut velha = como_esta(&d);
    velha.rev -= 1;
    velha.rotulo = "Área útil".into();
    assert_eq!(
        conflito(campo::alterar(&b, id, &velha, &Autor::sistema()).await),
        "geral.conflito"
    );
}

#[tokio::test]
async fn desativar_esconde_e_guarda_o_valor_e_reativar_devolve() {
    let b = banco().await;
    let cor = criar(&b, novo("Cor preferida", TipoCampo::Texto)).await;
    criar(&b, novo("Time", TipoCampo::Texto)).await;
    let p = salvar(&b, pessoa_com("Ana", &[("cor_preferida", "azul")])).await;
    let mut a = como_esta(&def(&b, cor).await);
    a.ativo = false;
    campo::alterar(&b, cor, &a, &Autor::sistema())
        .await
        .unwrap();
    let f = ficha(&b, p, VE).await;
    assert!(
        f.campos.iter().all(|c| c.chave != "cor_preferida"),
        "{:?}",
        f.campos
    );
    assert_eq!(
        contar(&b, "SELECT count(*) FROM campo_valor").await,
        1,
        "o valor fica"
    );
    assert_eq!(
        campos(editar(&b, p, &[("cor_preferida", "verde")]).await),
        vec![("campos.cor_preferida".into(), "campo.desconhecido")]
    );
    let mut a = como_esta(&def(&b, cor).await);
    a.ativo = true;
    campo::alterar(&b, cor, &a, &Autor::sistema())
        .await
        .unwrap();
    let f = ficha(&b, p, VE).await;
    let ordem: Vec<&str> = f.campos.iter().map(|c| c.chave.as_str()).collect();
    assert_eq!(ordem, ["time", "cor_preferida"], "reativado vai para o fim");
    assert_eq!(valor(&f, "cor_preferida").valor, "azul");
}

#[tokio::test]
async fn apagar_so_sem_valor() {
    let b = banco().await;
    let id = criar(&b, novo("Time", TipoCampo::Texto)).await;
    let p = salvar(&b, pessoa_com("Ana", &[("time", "Galo")])).await;
    let d = def(&b, id).await;
    assert_eq!(
        conflito(campo::apagar(&b, id, d.rev, &Autor::sistema()).await),
        "campo.com_valor"
    );
    editar(&b, p, &[("time", "")]).await.unwrap();
    assert_eq!(
        conflito(campo::apagar(&b, id, d.rev - 1, &Autor::sistema()).await),
        "geral.conflito"
    );
    campo::apagar(&b, id, d.rev, &Autor::sistema())
        .await
        .unwrap();
    assert!(campo::listar(&b, AlvoCampo::Pessoa)
        .await
        .unwrap()
        .itens
        .is_empty());
    let r = campo::apagar(&b, id, d.rev, &Autor::sistema()).await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)), "{r:?}");
}

#[tokio::test]
async fn ordenar_pede_cada_ativo_uma_vez() {
    let b = banco().await;
    let a = criar(&b, novo("A", TipoCampo::Texto)).await;
    let c = criar(&b, novo("C", TipoCampo::Texto)).await;
    let ordem = |campos: Vec<i64>| OrdemCampos {
        alvo: AlvoCampo::Pessoa,
        antes: vec![a, c],
        campos,
    };
    assert_eq!(
        conflito(campo::ordenar(&b, &ordem(vec![c]), &Autor::sistema()).await),
        "campo.ordem_invalida"
    );
    assert_eq!(
        conflito(campo::ordenar(&b, &ordem(vec![c, a, a]), &Autor::sistema()).await),
        "campo.ordem_invalida"
    );
    campo::ordenar(&b, &ordem(vec![c, a]), &Autor::sistema())
        .await
        .unwrap();
    let p = salvar(&b, pessoa_com("Ana", &[])).await;
    let f = ficha(&b, p, VE).await;
    let chaves: Vec<&str> = f.campos.iter().map(|x| x.chave.as_str()).collect();
    assert_eq!(chaves, ["c", "a"]);
}

// ------------------------------------------------------------------ valor na ficha

async fn um_de_cada(b: &Banco) {
    criar(b, novo("Apelido", TipoCampo::Texto)).await;
    criar(b, novo("Área", TipoCampo::Numero)).await;
    criar(b, novo("Renda", TipoCampo::Moeda)).await;
    criar(b, novo("Primeira compra", TipoCampo::Data)).await;
    criar(b, novo("Tem pet", TipoCampo::SimNao)).await;
    criar(
        b,
        NovoCampo {
            opcoes: vec!["Ouro".into(), "Prata".into()],
            ..novo("Plano", TipoCampo::Opcao)
        },
    )
    .await;
}

#[tokio::test]
async fn cada_tipo_grava_na_sua_coluna_e_volta_na_forma_de_editar() {
    let b = banco().await;
    um_de_cada(&b).await;
    let p = salvar(
        &b,
        pessoa_com(
            "Ana",
            &[
                ("apelido", "  Aninha "),
                ("area", "1.234,5"),
                ("renda", "R$ 2.800"),
                ("primeira_compra", "10/12/2026"),
                ("tem_pet", "Não"),
                ("plano", "OURO"),
            ],
        ),
    )
    .await;
    let f = ficha(&b, p, VE).await;
    let vistos: Vec<(&str, &str)> = f
        .campos
        .iter()
        .map(|c| (c.chave.as_str(), c.valor.as_str()))
        .collect();
    assert_eq!(
        vistos,
        [
            ("apelido", "Aninha"),
            ("area", "1234,5"),
            ("renda", "2.800,00"),
            ("primeira_compra", "2026-12-10"),
            ("tem_pet", "nao"),
            ("plano", "ouro"),
        ]
    );
    type Colunas = (String, Option<String>, Option<i64>, Option<f64>);
    let colunas: Vec<Colunas> = sqlx::query_as(
        "SELECT d.chave, v.texto, v.inteiro, v.numero FROM campo_valor v JOIN campo_def d ON d.id = v.campo_id
         ORDER BY d.posicao",
    )
    .fetch_all(b.pool())
    .await
    .unwrap();
    assert_eq!(
        colunas,
        vec![
            ("apelido".into(), Some("Aninha".into()), None, None),
            ("area".into(), None, None, Some(1234.5)),
            ("renda".into(), None, Some(280_000), None),
            (
                "primeira_compra".into(),
                Some("2026-12-10".into()),
                None,
                None
            ),
            ("tem_pet".into(), None, Some(0), None),
            ("plano".into(), Some("ouro".into()), None, None),
        ]
    );
}

#[tokio::test]
async fn todos_os_erros_voltam_juntos_com_o_caminho_do_campo() {
    let b = banco().await;
    um_de_cada(&b).await;
    let e = PessoaEntrada {
        nome: String::new(),
        campos: com(&[
            ("apelido", &"x".repeat(501)),
            ("area", "1.234"),
            ("renda", "dez reais"),
            ("primeira_compra", "31/02/2026"),
            ("tem_pet", "talvez"),
            ("plano", "Bronze"),
            ("inventado", "x"),
        ]),
        ..Default::default()
    };
    let mut r = campos(pessoa::salvar(&b, None, e, &Autor::sistema()).await);
    r.sort();
    assert_eq!(
        r,
        vec![
            ("campos.apelido".into(), "geral.muito_longo"),
            ("campos.area".into(), "campo.numero_ambiguo"),
            ("campos.inventado".into(), "campo.desconhecido"),
            ("campos.plano".into(), "campo.opcao_invalida"),
            ("campos.primeira_compra".into(), "campo.data_invalida"),
            ("campos.renda".into(), "campo.moeda_invalida"),
            ("campos.tem_pet".into(), "campo.sim_nao_invalido"),
            ("nome".into(), "geral.obrigatorio"),
        ]
    );
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa").await, 0);
}

#[tokio::test]
async fn chave_ausente_mantem_vazia_limpa_e_o_mesmo_valor_nao_grava() {
    let b = banco().await;
    um_de_cada(&b).await;
    let p = salvar(
        &b,
        pessoa_com("Ana", &[("apelido", "Aninha"), ("area", "12")]),
    )
    .await;
    let rev = ficha(&b, p, VE).await.pessoa.rev;
    // nada mandado: nada muda
    assert_eq!(editar(&b, p, &[]).await.unwrap(), rev);
    // o mesmo valor escrito de outro jeito: nada muda
    assert_eq!(editar(&b, p, &[("area", "12,0")]).await.unwrap(), rev);
    let eventos = contar(&b, "SELECT count(*) FROM evento").await;
    let rev2 = editar(&b, p, &[("apelido", "")]).await.unwrap();
    assert_eq!(rev2, rev + 1);
    let f = ficha(&b, p, VE).await;
    assert_eq!(valor(&f, "apelido").valor, "");
    assert_eq!(valor(&f, "area").valor, "12", "o que nao veio fica");
    assert_eq!(contar(&b, "SELECT count(*) FROM evento").await, eventos + 1);
    let dados: String = sqlx::query_scalar(
        "SELECT dados FROM evento WHERE tipo = 'pessoa.alterada' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(b.pool())
    .await
    .unwrap();
    let dados: Value = serde_json::from_str(&dados).unwrap();
    assert_eq!(dados["campos"], serde_json::json!(["campo:apelido"]));
    assert!(
        !dados.to_string().contains("Aninha"),
        "o valor nao vai ao evento"
    );
}

#[tokio::test]
async fn o_obrigatorio_barra_a_ficha_nova_e_nao_trava_a_antiga() {
    let b = banco().await;
    let antiga = salvar(&b, pessoa_com("Ana", &[])).await;
    criar(
        &b,
        NovoCampo {
            obrigatorio: true,
            ..novo("Indicação", TipoCampo::Texto)
        },
    )
    .await;
    let r = pessoa::salvar(&b, None, pessoa_com("Bia", &[]), &Autor::sistema()).await;
    assert_eq!(
        campos(r),
        vec![("campos.indicacao".into(), "geral.obrigatorio")]
    );
    let r = pessoa::salvar(
        &b,
        None,
        pessoa_com("Bia", &[("indicacao", "  ")]),
        &Autor::sistema(),
    )
    .await;
    assert_eq!(
        campos(r),
        vec![("campos.indicacao".into(), "geral.obrigatorio")]
    );
    let bia = salvar(&b, pessoa_com("Bia", &[("indicacao", "Ana")])).await;
    // a antiga mostra pendente e grava o resto
    let f = ficha(&b, antiga, VE).await;
    assert!(valor(&f, "indicacao").pendente);
    let mut e = PessoaEntrada {
        nome: "Ana Souza".into(),
        rev: f.pessoa.rev,
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(&b, Some(antiga), e.clone(), &Autor::sistema())
        .await
        .unwrap();
    // mandar vazio na antiga sem valor tambem passa (nao ha' o que limpar)
    e.rev += 1;
    e.campos = com(&[("indicacao", "")]);
    pessoa::salvar(&b, Some(antiga), e, &Autor::sistema())
        .await
        .unwrap();
    // limpar o que existe, nao
    assert_eq!(
        campos(editar(&b, bia, &[("indicacao", "")]).await),
        vec![("campos.indicacao".into(), "geral.obrigatorio")]
    );
    assert!(!valor(&ficha(&b, bia, VE).await, "indicacao").pendente);
}

#[tokio::test]
async fn sem_dado_pessoal_o_sensivel_e_o_texto_nao_aparecem() {
    let b = banco().await;
    criar(&b, novo("Apelido", TipoCampo::Texto)).await;
    criar(
        &b,
        NovoCampo {
            sensivel: true,
            ..novo("Renda", TipoCampo::Moeda)
        },
    )
    .await;
    criar(
        &b,
        NovoCampo {
            sensivel: true,
            opcoes: vec!["Católica".into(), "Evangélica".into()],
            ..novo("Religião", TipoCampo::Opcao)
        },
    )
    .await;
    criar(&b, novo("Tem pet", TipoCampo::SimNao)).await;
    criar(&b, novo("Time", TipoCampo::Texto)).await;
    let mut ana = pessoa_com(
        "Ana",
        &[
            ("apelido", "Aninha"),
            ("renda", "5.000"),
            ("religiao", "catolica"),
            ("tem_pet", "sim"),
        ],
    );
    ana.ignorar_parecidas = true;
    let p = salvar(&b, ana).await;
    let f = ficha(&b, p, NAO_VE).await;
    let vistos: Vec<(&str, &str, bool)> = f
        .campos
        .iter()
        .map(|c| (c.chave.as_str(), c.valor.as_str(), c.oculto))
        .collect();
    assert_eq!(
        vistos,
        [
            ("apelido", "", true),
            ("renda", "", true),
            ("religiao", "", true),
            ("tem_pet", "sim", false),
            ("time", "", false),
        ]
    );
    // a lista de opcoes nao entrega qual era (so' as ativas, todas)
    assert_eq!(valor(&f, "religiao").opcoes.len(), 2);
    let json = serde_json::to_string(&f.campos).unwrap();
    for segredo in ["Aninha", "500000", "5.000"] {
        assert!(!json.contains(segredo), "{segredo} vazou: {json}");
    }
    // quem ve, ve
    let f = ficha(&b, p, VE).await;
    assert_eq!(valor(&f, "religiao").valor, "catolica");
    assert!(!valor(&f, "religiao").oculto);
}
