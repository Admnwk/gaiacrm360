// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Segmentos: a pergunta salva (nunca a lista), conferida ao salvar e ao rodar, rodada com a permissao e a mascara
//! de quem roda; os prontos nao se alteram; a contagem e' a da lista.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use crm360_core::banco::Banco;
use crm360_core::campo;
use crm360_core::erro::Erro;
use crm360_core::evento::{self, Autor};
use crm360_core::pessoa::{self, Visao};
use crm360_core::segmento::{self, Quem, MAX_CONDICOES, MAX_POR_USUARIO};
use crm360_core::{negocio, tarefa, tempo};
use crm360_tipos::campo::{AlteraCampo, AlvoCampo, NovoCampo, OpcaoEntrada, TipoCampo};
use crm360_tipos::negocio::NovoNegocio;
use crm360_tipos::pessoa::{BuscaPessoas, Estagio, PessoaEntrada, TipoPessoa};
use crm360_tipos::segmento::{
    AlteraSegmento, Condicao, Definicao, ModoSegmento, NovoSegmento, Segmento, TipoCondicao,
};
use crm360_tipos::tarefa::NovaTarefa;
use time::{Duration, OffsetDateTime};

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn agora() -> OffsetDateTime {
    tempo::agora()
}

async fn usuario(b: &Banco, login: &str) -> i64 {
    b.criar_usuario_para_teste(login, true).await.unwrap()
}

/// Quem ve tudo, sem poder arquivar o dos outros.
fn como(u: i64) -> Quem {
    Quem {
        usuario_id: Some(u),
        visao: Visao { ver_pii: true },
        de_todos: false,
    }
}

/// O perfil sem dado pessoal.
fn consulta(u: i64) -> Quem {
    Quem {
        visao: Visao { ver_pii: false },
        ..como(u)
    }
}

fn admin(u: i64) -> Quem {
    Quem {
        de_todos: true,
        ..como(u)
    }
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

fn c(tipo: TipoCondicao) -> Condicao {
    Condicao {
        tipo,
        ..Default::default()
    }
}

fn com_valor(tipo: TipoCondicao, valor: &str) -> Condicao {
    Condicao {
        tipo,
        valor: valor.into(),
        ..Default::default()
    }
}

fn dias(tipo: TipoCondicao, n: i64) -> Condicao {
    Condicao {
        tipo,
        dias: n,
        ..Default::default()
    }
}

fn nao(mut x: Condicao) -> Condicao {
    x.nao = true;
    x
}

fn todas(condicoes: Vec<Condicao>) -> Definicao {
    Definicao {
        modo: ModoSegmento::Todos,
        condicoes,
    }
}

fn alguma(condicoes: Vec<Condicao>) -> Definicao {
    Definicao {
        modo: ModoSegmento::Algum,
        condicoes,
    }
}

fn novo(nome: &str, d: Definicao) -> NovoSegmento {
    NovoSegmento {
        nome: nome.into(),
        compartilhado: false,
        definicao: d,
    }
}

async fn criar(b: &Banco, q: &Quem, n: NovoSegmento) -> i64 {
    segmento::criar(b, &n, q, &Autor::usuario(q.usuario_id.unwrap()))
        .await
        .unwrap()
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

/// Muda o cadastro direto no banco (ficha "antiga").
async fn criada_ha(b: &Banco, id: i64, dias: i64) {
    let em = tempo::texto(agora() - Duration::days(dias));
    sqlx::query("UPDATE pessoa SET criado_em = ? WHERE id = ?")
        .bind(em)
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
}

/// Os nomes de quem atende o segmento, como a lista mostra.
async fn rodar(b: &Banco, id: i64, q: &Quem) -> Result<Vec<String>, Erro> {
    let busca = BuscaPessoas {
        segmento_id: Some(id),
        limite: 200,
        ..Default::default()
    };
    let mut n: Vec<String> = pessoa::listar_de(b, &busca, q, agora())
        .await?
        .itens
        .into_iter()
        .map(|p| p.nome)
        .collect();
    n.sort();
    Ok(n)
}

/// Os nomes de quem atende a definicao (salva num segmento novo, rodada e conferida contra a contagem).
async fn quem_atende(b: &Banco, q: &Quem, d: Definicao) -> Vec<String> {
    let total = segmento::contar(b, &d, q, agora()).await.unwrap();
    let nome = format!("t{}", SEQUENCIA.fetch_add(1, Ordering::Relaxed));
    let id = criar(b, q, novo(&nome, d)).await;
    let v = rodar(b, id, q).await.unwrap();
    assert_eq!(v.len() as i64, total, "a contagem e' a da lista");
    v
}

/// Nomes distintos para os segmentos de teste.
static SEQUENCIA: AtomicUsize = AtomicUsize::new(0);

async fn listar(b: &Banco, q: &Quem) -> Vec<Segmento> {
    segmento::listar(b, q, agora()).await.unwrap().itens
}

async fn achar(b: &Banco, q: &Quem, id: i64) -> Option<Segmento> {
    listar(b, q).await.into_iter().find(|s| s.id == id)
}

fn altera(s: &Segmento) -> AlteraSegmento {
    AlteraSegmento {
        nome: s.nome.clone(),
        compartilhado: s.compartilhado,
        definicao: s.definicao.clone(),
        rev: s.rev,
    }
}

async fn campo_opcao(b: &Banco, rotulo: &str, opcoes: &[&str]) -> i64 {
    campo::criar(
        b,
        &NovoCampo {
            alvo: AlvoCampo::Pessoa,
            rotulo: rotulo.into(),
            tipo: TipoCampo::Opcao,
            opcoes: opcoes.iter().map(|o| o.to_string()).collect(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap()
}

async fn mudar_campo(b: &Banco, id: i64, f: impl FnOnce(&mut AlteraCampo)) {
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

fn por_campo(chave: &str, valor: &str) -> Condicao {
    Condicao {
        tipo: TipoCondicao::Campo,
        chave: chave.into(),
        valor: valor.into(),
        ..Default::default()
    }
}

// ------------------------------------------------------------------ os prontos

#[tokio::test]
async fn os_prontos_existem_e_nao_se_alteram_nem_se_arquivam() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let prontos: Vec<Segmento> = listar(&b, &como(u))
        .await
        .into_iter()
        .filter(|s| s.pronto)
        .collect();
    let nomes: Vec<&str> = prontos.iter().map(|s| s.nome.as_str()).collect();
    assert_eq!(
        nomes,
        [
            "Minhas pessoas",
            "Sem contato há 30 dias",
            "Com tarefa atrasada",
            "Interessados da semana",
            "Sem responsável"
        ]
    );
    assert!(prontos
        .iter()
        .all(|s| s.compartilhado && !s.meu && s.pessoas == Some(0)));
    let p = &prontos[0];
    let r = segmento::alterar(&b, p.id, &altera(p), &admin(u), &Autor::usuario(u)).await;
    assert_eq!(conflito(r), "segmento.pronto");
    let r = segmento::arquivar(&b, p.id, p.rev, &admin(u), &Autor::usuario(u)).await;
    assert_eq!(conflito(r), "segmento.pronto");
    // nem por fora da regra
    let r = sqlx::query("UPDATE segmento SET nome = 'x' WHERE id = ?")
        .bind(p.id)
        .execute(b.pool())
        .await;
    assert!(r.is_err(), "trigger segura o pronto");
    let r = sqlx::query("DELETE FROM segmento WHERE id = ?")
        .bind(p.id)
        .execute(b.pool())
        .await;
    assert!(r.is_err(), "nada se apaga");
}

#[tokio::test]
async fn minhas_pessoas_e_de_quem_roda() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let bia = usuario(&b, "bia").await;
    pessoa(&b, "Da Ana", |e| e.responsavel_id = Some(ana)).await;
    pessoa(&b, "Da Bia", |e| e.responsavel_id = Some(bia)).await;
    pessoa(&b, "De ninguem", |_| {}).await;
    let minhas = listar(&b, &como(ana))
        .await
        .into_iter()
        .find(|s| s.nome == "Minhas pessoas")
        .unwrap();
    assert_eq!(rodar(&b, minhas.id, &como(ana)).await.unwrap(), ["Da Ana"]);
    assert_eq!(rodar(&b, minhas.id, &como(bia)).await.unwrap(), ["Da Bia"]);
    let sem = Quem {
        usuario_id: None,
        ..como(ana)
    };
    assert!(
        rodar(&b, minhas.id, &sem).await.unwrap().is_empty(),
        "sem usuario, ninguem e' meu (nem a ficha sem responsavel)"
    );
    let sem_resp = listar(&b, &como(ana))
        .await
        .into_iter()
        .find(|s| s.nome == "Sem responsável")
        .unwrap();
    assert_eq!(sem_resp.pessoas, Some(1));
    assert_eq!(
        rodar(&b, sem_resp.id, &como(ana)).await.unwrap(),
        ["De ninguem"]
    );
}

// ------------------------------------------------------------------ salvar confere

#[tokio::test]
async fn salvar_confere_nome_e_recusa_pergunta_vazia() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let a = Autor::usuario(u);
    let est = || todas(vec![com_valor(TipoCondicao::Estagio, "cliente")]);
    let r = segmento::criar(&b, &novo("  ", est()), &q, &a).await;
    assert_eq!(campos(r), [("nome".to_string(), "geral.obrigatorio")]);
    let r = segmento::criar(&b, &novo(&"a".repeat(61), est()), &q, &a).await;
    assert_eq!(campos(r), [("nome".to_string(), "geral.muito_longo")]);
    assert!(segmento::criar(&b, &novo(&"a".repeat(60), est()), &q, &a)
        .await
        .is_ok());
    // D10: sem condicao pegaria todo mundo
    let r = segmento::criar(&b, &novo("Vazio", todas(vec![])), &q, &a).await;
    assert_eq!(
        campos(r),
        [("condicoes".to_string(), "segmento.sem_condicao")]
    );
    let muitas = todas(vec![c(TipoCondicao::NegocioAberto); MAX_CONDICOES + 1]);
    let r = segmento::criar(&b, &novo("Muitas", muitas), &q, &a).await;
    assert_eq!(
        campos(r),
        [("condicoes".to_string(), "segmento.condicoes_demais")]
    );
    let cabem = todas(vec![c(TipoCondicao::NegocioAberto); MAX_CONDICOES]);
    assert!(segmento::criar(&b, &novo("Cabem", cabem), &q, &a)
        .await
        .is_ok());
    // nome unico entre os meus, sem acento nem maiuscula
    criar(&b, &q, novo("Clientes São Paulo", est())).await;
    let r = segmento::criar(&b, &novo("  clientes   sao PAULO ", est()), &q, &a).await;
    assert_eq!(campos(r), [("nome".to_string(), "segmento.nome_repetido")]);
    // o de outro usuario pode ter o mesmo nome
    let bia = usuario(&b, "bia").await;
    assert!(segmento::criar(
        &b,
        &novo("Clientes São Paulo", est()),
        &como(bia),
        &Autor::usuario(bia)
    )
    .await
    .is_ok());
}

#[tokio::test]
async fn cada_condicao_confere_o_que_usa_e_o_resto_vem_vazio() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let erro = |x: Condicao| {
        let b = &b;
        async move { campos(segmento::contar(b, &todas(vec![x]), &q, agora()).await) }
    };
    let p = |campo: &str, codigo| vec![(format!("condicoes.0.{campo}"), codigo)];
    // D10: valor vazio nao vira "todos"
    assert_eq!(
        erro(c(TipoCondicao::Estagio)).await,
        p("valor", "geral.obrigatorio")
    );
    assert_eq!(
        erro(com_valor(TipoCondicao::Estagio, "rico")).await,
        p("valor", "segmento.valor_invalido")
    );
    assert_eq!(
        erro(com_valor(TipoCondicao::TipoPessoa, "robo")).await,
        p("valor", "segmento.valor_invalido")
    );
    assert_eq!(
        erro(com_valor(TipoCondicao::Etiqueta, "   ")).await,
        p("valor", "geral.obrigatorio")
    );
    assert_eq!(
        erro(com_valor(TipoCondicao::Etiqueta, &"x".repeat(41))).await,
        p("valor", "geral.muito_longo")
    );
    // o que o tipo nao usa tem de vir vazio
    let mut sobra = com_valor(TipoCondicao::NegocioAberto, "x");
    assert_eq!(
        erro(sobra.clone()).await,
        p("valor", "segmento.condicao_invalida")
    );
    sobra = c(TipoCondicao::TarefaAtrasada);
    sobra.dias = 3;
    assert_eq!(erro(sobra).await, p("dias", "segmento.condicao_invalida"));
    sobra = com_valor(TipoCondicao::Estagio, "cliente");
    sobra.usuario_id = Some(u);
    assert_eq!(
        erro(sobra).await,
        p("usuario_id", "segmento.condicao_invalida")
    );
    sobra = com_valor(TipoCondicao::Estagio, "cliente");
    sobra.chave = "x".into();
    assert_eq!(erro(sobra).await, p("chave", "segmento.condicao_invalida"));
    sobra = dias(TipoCondicao::Criada, 3);
    sobra.vazio = Some(true);
    assert_eq!(erro(sobra).await, p("vazio", "segmento.condicao_invalida"));
    sobra = c(TipoCondicao::ResponsavelEu);
    sobra.de = "1".into();
    assert_eq!(erro(sobra).await, p("de", "segmento.condicao_invalida"));
    // dias de 1 a 3650
    for n in [0, -1, 3651] {
        assert_eq!(
            erro(dias(TipoCondicao::SemContato, n)).await,
            p("dias", "segmento.dias_invalido")
        );
        assert_eq!(
            erro(dias(TipoCondicao::Criada, n)).await,
            p("dias", "segmento.dias_invalido")
        );
    }
    // usuario que nao existe
    let mut r = c(TipoCondicao::Responsavel);
    r.usuario_id = Some(9999);
    assert_eq!(erro(r).await, p("usuario_id", "segmento.usuario_invalido"));
    // campo: a mesma regra do filtro da lista, com o lugar da condicao
    assert_eq!(
        erro(c(TipoCondicao::Campo)).await,
        p("chave", "geral.obrigatorio")
    );
    assert_eq!(
        erro(por_campo("nada", "x")).await,
        p("chave", "campo.desconhecido")
    );
    campo_opcao(&b, "Plano", &["Ouro"]).await;
    assert_eq!(
        erro(por_campo("plano", "bronze")).await,
        p("valor", "campo.opcao_invalida")
    );
    let mut faixa = por_campo("plano", "");
    faixa.de = "1".into();
    assert_eq!(erro(faixa).await, p("de", "campo.filtro_invalido"));
    // todos os problemas de uma vez, cada um no seu lugar
    let v = campos(
        segmento::contar(
            &b,
            &todas(vec![
                com_valor(TipoCondicao::Estagio, "cliente"),
                c(TipoCondicao::Etiqueta),
                dias(TipoCondicao::Criada, 0),
            ]),
            &q,
            agora(),
        )
        .await,
    );
    assert_eq!(
        v,
        [
            ("condicoes.1.valor".to_string(), "geral.obrigatorio"),
            ("condicoes.2.dias".to_string(), "segmento.dias_invalido"),
        ]
    );
}

#[tokio::test]
async fn cada_usuario_tem_ate_50_e_arquivar_libera_o_nome_e_a_vaga() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let a = Autor::usuario(u);
    let d = || todas(vec![c(TipoCondicao::NegocioAberto)]);
    let mut ids = Vec::new();
    for i in 0..MAX_POR_USUARIO {
        ids.push(criar(&b, &q, novo(&format!("S{i}"), d())).await);
    }
    let r = segmento::criar(&b, &novo("Mais um", d()), &q, &a).await;
    assert_eq!(conflito(r), "segmento.limite");
    // o de outro usuario nao conta
    let bia = usuario(&b, "bia").await;
    assert!(
        segmento::criar(&b, &novo("Mais um", d()), &como(bia), &Autor::usuario(bia))
            .await
            .is_ok()
    );
    let s0 = achar(&b, &q, ids[0]).await.unwrap();
    segmento::arquivar(&b, s0.id, s0.rev, &q, &a).await.unwrap();
    assert!(
        achar(&b, &q, s0.id).await.is_none(),
        "arquivado sai da lista"
    );
    assert!(
        segmento::criar(&b, &novo("S0", d()), &q, &a).await.is_ok(),
        "o nome e a vaga voltam"
    );
    let r = rodar(&b, s0.id, &q).await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)), "arquivado nao roda");
}

// ------------------------------------------------------------------ quem ve, quem muda

#[tokio::test]
async fn o_pessoal_e_so_de_quem_criou_e_o_compartilhado_todos_rodam() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let bia = usuario(&b, "bia").await;
    let carla = usuario(&b, "carla").await;
    pessoa(&b, "Cliente", |e| e.estagio = Estagio::Cliente).await;
    let d = || todas(vec![com_valor(TipoCondicao::Estagio, "cliente")]);
    let pessoal = criar(&b, &como(ana), novo("Meus clientes", d())).await;
    let mut n = novo("Clientes do time", d());
    n.compartilhado = true;
    let time = criar(&b, &como(ana), n).await;
    // a Bia ve so' o compartilhado, com o nome de quem criou
    assert!(achar(&b, &como(bia), pessoal).await.is_none());
    assert!(matches!(
        rodar(&b, pessoal, &como(bia)).await,
        Err(Erro::NaoEncontrado)
    ));
    let s = achar(&b, &como(bia), time).await.unwrap();
    assert!(!s.meu && s.compartilhado && s.autor == "ana");
    assert_eq!(s.pessoas, Some(1));
    assert_eq!(rodar(&b, time, &como(bia)).await.unwrap(), ["Cliente"]);
    // so' quem criou altera; nem o administrador muda a pergunta do outro
    let r = segmento::alterar(&b, time, &altera(&s), &admin(bia), &Autor::usuario(bia)).await;
    assert!(matches!(r, Err(Erro::SemPermissao)));
    let r = segmento::arquivar(&b, time, s.rev, &como(bia), &Autor::usuario(bia)).await;
    assert!(matches!(r, Err(Erro::SemPermissao)));
    // o administrador arquiva o compartilhado de outro
    segmento::arquivar(&b, time, s.rev, &admin(carla), &Autor::usuario(carla))
        .await
        .unwrap();
    assert!(achar(&b, &como(ana), time).await.is_none());
    // o pessoal do outro nem o administrador encontra
    let r = segmento::arquivar(&b, pessoal, 1, &admin(carla), &Autor::usuario(carla)).await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)));
    // quem criou muda e confere a versao
    let mut s = achar(&b, &como(ana), pessoal).await.unwrap();
    let mut a = altera(&s);
    a.nome = "Clientes (todos)".into();
    a.compartilhado = true;
    segmento::alterar(&b, pessoal, &a, &como(ana), &Autor::usuario(ana))
        .await
        .unwrap();
    let r = segmento::alterar(&b, pessoal, &a, &como(ana), &Autor::usuario(ana)).await;
    assert_eq!(conflito(r), "geral.conflito");
    s = achar(&b, &como(bia), pessoal).await.unwrap();
    assert_eq!(s.nome, "Clientes (todos)");
    assert_eq!(s.rev, 2);
    let r = segmento::arquivar(&b, pessoal, 1, &como(ana), &Autor::usuario(ana)).await;
    assert_eq!(conflito(r), "geral.conflito");
}

#[tokio::test]
async fn a_lista_traz_os_prontos_os_meus_e_os_dos_outros_pelo_nome() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let bia = usuario(&b, "bia").await;
    let d = || todas(vec![c(TipoCondicao::NegocioAberto)]);
    let mut n = novo("Zeta do time", d());
    n.compartilhado = true;
    criar(&b, &como(bia), n).await;
    criar(&b, &como(bia), novo("Alfa da Bia", d())).await;
    criar(&b, &como(ana), novo("beta", d())).await;
    criar(&b, &como(ana), novo("Álamo", d())).await;
    let v = listar(&b, &como(ana)).await;
    let nomes: Vec<&str> = v.iter().skip(5).map(|s| s.nome.as_str()).collect();
    assert_eq!(nomes, ["Álamo", "beta", "Zeta do time"]);
    assert!(v[5].meu && v[6].meu && !v[7].meu);
}

#[tokio::test]
async fn configurar_fica_na_trilha_sem_a_pergunta() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let id = criar(
        &b,
        &q,
        novo(
            "Os especiais",
            todas(vec![com_valor(TipoCondicao::Etiqueta, "vip")]),
        ),
    )
    .await;
    let s = achar(&b, &q, id).await.unwrap();
    let mut a = altera(&s);
    a.compartilhado = true;
    segmento::alterar(&b, id, &a, &q, &Autor::usuario(u))
        .await
        .unwrap();
    segmento::arquivar(&b, id, 2, &q, &Autor::usuario(u))
        .await
        .unwrap();
    let ev = evento::do_alvo(&b, "segmento", id, None, 50)
        .await
        .unwrap()
        .itens;
    let acoes: Vec<String> = ev
        .iter()
        .rev()
        .map(|e| e.dados["acao"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(acoes, ["criado", "alterado", "arquivado"]);
    assert!(ev.iter().all(|e| e.tipo == "segmento.configurado"));
    assert!(ev.iter().all(|e| e.dados.get("definicao").is_none()));
    assert!(ev.iter().all(|e| !e.dados.to_string().contains("vip")));
    assert_eq!(ev[0].dados["compartilhado"], true);
}

// ------------------------------------------------------------------ rodar

#[tokio::test]
async fn etiqueta_atende_com_o_acento_junto_ou_separado_da_letra() {
    let b = banco().await;
    let q = como(usuario(&b, "ana").await);
    pessoa(&b, "Bia Acento", |e| e.tags = vec!["fam\u{ed}lia".into()]).await;
    pessoa(&b, "Sem nada", |_| {}).await;
    for t in ["Fam\u{ed}lia", "Fami\u{301}lia"] {
        assert_eq!(
            quem_atende(&b, &q, todas(vec![com_valor(TipoCondicao::Etiqueta, t)])).await,
            ["Bia Acento"],
            "{t:?}"
        );
    }
}

#[tokio::test]
async fn estagio_tipo_etiqueta_e_responsavel_com_nao_e_alguma() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let outro = usuario(&b, "bia").await;
    let q = como(u);
    pessoa(&b, "Ana Cliente", |e| {
        e.estagio = Estagio::Cliente;
        e.tags = vec!["VIP".into()];
        e.responsavel_id = Some(u);
    })
    .await;
    pessoa(&b, "Empresa X", |e| {
        e.tipo = TipoPessoa::Juridica;
        e.estagio = Estagio::Interessado;
        e.responsavel_id = Some(outro);
    })
    .await;
    pessoa(&b, "Sem nada", |_| {}).await;
    let excluida = pessoa(&b, "Excluida", |e| e.estagio = Estagio::Cliente).await;
    pessoa::excluir(&b, excluida, 1, &Autor::sistema())
        .await
        .unwrap();
    let clientes = || com_valor(TipoCondicao::Estagio, "cliente");
    assert_eq!(
        quem_atende(&b, &q, todas(vec![clientes()])).await,
        ["Ana Cliente"]
    );
    assert_eq!(
        quem_atende(&b, &q, todas(vec![nao(clientes())])).await,
        ["Empresa X", "Sem nada"],
        "excluida nunca entra, nem pelo nao"
    );
    assert_eq!(
        quem_atende(
            &b,
            &q,
            todas(vec![com_valor(TipoCondicao::TipoPessoa, "pj")])
        )
        .await,
        ["Empresa X"]
    );
    assert_eq!(
        quem_atende(
            &b,
            &q,
            todas(vec![com_valor(TipoCondicao::Etiqueta, " VIP ")])
        )
        .await,
        ["Ana Cliente"],
        "etiqueta como a lista grava"
    );
    let mut de_outro = c(TipoCondicao::Responsavel);
    de_outro.usuario_id = Some(outro);
    assert_eq!(
        quem_atende(&b, &q, todas(vec![de_outro.clone()])).await,
        ["Empresa X"]
    );
    assert_eq!(
        quem_atende(&b, &q, todas(vec![nao(de_outro)])).await,
        ["Ana Cliente", "Sem nada"],
        "o nao do responsavel inclui a ficha sem responsavel"
    );
    assert_eq!(
        quem_atende(&b, &q, todas(vec![nao(c(TipoCondicao::Responsavel))])).await,
        ["Ana Cliente", "Empresa X"],
        "com responsavel"
    );
    assert_eq!(
        quem_atende(
            &b,
            &q,
            alguma(vec![clientes(), com_valor(TipoCondicao::TipoPessoa, "pj")])
        )
        .await,
        ["Ana Cliente", "Empresa X"]
    );
    assert_eq!(
        quem_atende(
            &b,
            &q,
            todas(vec![clientes(), com_valor(TipoCondicao::TipoPessoa, "pj")])
        )
        .await,
        Vec::<String>::new()
    );
    assert_eq!(
        quem_atende(&b, &q, todas(vec![c(TipoCondicao::ResponsavelEu)])).await,
        ["Ana Cliente"]
    );
}

#[tokio::test]
async fn sem_contato_nao_pega_a_ficha_nova_e_pega_a_nunca_contatada() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let antiga = pessoa(&b, "Antiga sem contato", |_| {}).await;
    criada_ha(&b, antiga, 40).await;
    pessoa(&b, "Nova sem contato", |_| {}).await;
    let falou = pessoa(&b, "Falou ontem", |_| {}).await;
    criada_ha(&b, falou, 40).await;
    b.registrar_nota_em_para_teste(falou, &tempo::texto(agora() - Duration::days(1)))
        .await
        .unwrap();
    let velho = pessoa(&b, "Falou faz tempo", |_| {}).await;
    criada_ha(&b, velho, 90).await;
    b.registrar_nota_em_para_teste(velho, &tempo::texto(agora() - Duration::days(45)))
        .await
        .unwrap();
    assert_eq!(
        quem_atende(&b, &q, todas(vec![dias(TipoCondicao::SemContato, 30)])).await,
        ["Antiga sem contato", "Falou faz tempo"]
    );
    assert_eq!(
        quem_atende(&b, &q, todas(vec![dias(TipoCondicao::SemContato, 60)])).await,
        Vec::<String>::new(),
        "a antiga tem 40 dias: ainda nao chegou a 60"
    );
    assert_eq!(
        quem_atende(&b, &q, todas(vec![nao(dias(TipoCondicao::SemContato, 30))])).await,
        ["Falou ontem", "Nova sem contato"]
    );
}

#[tokio::test]
async fn sem_contato_conta_os_dias_como_a_lista() {
    // a lista diz "N dias sem contato" pela data no fuso; o segmento de N dias pega exatamente quem tem N ou mais
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let id = pessoa(&b, "Ana", |_| {}).await;
    criada_ha(&b, id, 100).await;
    b.registrar_nota_em_para_teste(id, &tempo::texto(agora() - Duration::days(10)))
        .await
        .unwrap();
    let na_lista = pessoa::listar(
        &b,
        &BuscaPessoas::default(),
        Visao { ver_pii: true },
        agora(),
    )
    .await
    .unwrap()
    .itens[0]
        .dias_sem_contato
        .unwrap();
    assert_eq!(na_lista, 10);
    for (d, esperado) in [(na_lista, 1), (na_lista + 1, 0)] {
        let def = todas(vec![dias(TipoCondicao::SemContato, d)]);
        assert_eq!(
            segmento::contar(&b, &def, &q, agora()).await.unwrap(),
            esperado
        );
    }
}

#[tokio::test]
async fn criada_nos_ultimos_dias_com_hoje() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    pessoa(&b, "Hoje", |_| {}).await;
    let semana = pessoa(&b, "Seis dias", |_| {}).await;
    criada_ha(&b, semana, 6).await;
    let velha = pessoa(&b, "Oito dias", |_| {}).await;
    criada_ha(&b, velha, 8).await;
    assert_eq!(
        quem_atende(&b, &q, todas(vec![dias(TipoCondicao::Criada, 7)])).await,
        ["Hoje", "Seis dias"]
    );
    assert_eq!(
        quem_atende(&b, &q, todas(vec![dias(TipoCondicao::Criada, 1)])).await,
        ["Hoje"]
    );
}

#[tokio::test]
async fn negocio_aberto_e_tarefa_atrasada() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let com_negocio = pessoa(&b, "Com negocio", |_| {}).await;
    negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: com_negocio,
            titulo: "Venda".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    // o negocio ganho ja' fechou: nao conta como aberto
    let ganhou = pessoa(&b, "Ganhou", |_| {}).await;
    let g = negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: ganhou,
            titulo: "Venda fechada".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    negocio::ganhar(&b, g.id, g.rev, &Autor::sistema())
        .await
        .unwrap();
    let atrasada = pessoa(&b, "Atrasada", |_| {}).await;
    let em_dia = pessoa(&b, "Em dia", |_| {}).await;
    let hoje = tempo::data_local(agora(), b.fuso());
    for (p, titulo) in [(atrasada, "Ligar"), (em_dia, "Ligar")] {
        tarefa::criar(
            &b,
            &NovaTarefa {
                titulo: titulo.into(),
                dia: hoje.to_string(),
                pessoa_id: Some(p),
                ..Default::default()
            },
            &tarefa::Alcance::usuario(u, true),
        )
        .await
        .unwrap();
    }
    sqlx::query("UPDATE tarefa SET dia = ? WHERE pessoa_id = ?")
        .bind((hoje - Duration::days(1)).to_string())
        .bind(atrasada)
        .execute(b.pool())
        .await
        .unwrap();
    assert_eq!(
        quem_atende(&b, &q, todas(vec![c(TipoCondicao::NegocioAberto)])).await,
        ["Com negocio"]
    );
    assert_eq!(
        quem_atende(&b, &q, todas(vec![c(TipoCondicao::TarefaAtrasada)])).await,
        ["Atrasada"]
    );
}

#[tokio::test]
async fn tarefa_de_hoje_atrasa_depois_da_hora_como_na_regra() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let p = pessoa(&b, "Ana", |_| {}).await;
    let fuso = b.fuso();
    let local = agora().to_offset(fuso);
    let hoje = local.date();
    tarefa::criar(
        &b,
        &NovaTarefa {
            titulo: "Ligar".into(),
            dia: hoje.to_string(),
            pessoa_id: Some(p),
            ..Default::default()
        },
        &tarefa::Alcance::usuario(u, true),
    )
    .await
    .unwrap();
    // a hora marcada e' a de agora: no minuto cheio ainda nao atrasou; no minuto seguinte, atrasou
    let hora = format!("{:02}:{:02}", local.hour(), local.minute());
    sqlx::query("UPDATE tarefa SET hora = ? WHERE pessoa_id = ?")
        .bind(&hora)
        .bind(p)
        .execute(b.pool())
        .await
        .unwrap();
    let marcada = local
        .replace_second(0)
        .unwrap()
        .replace_nanosecond(0)
        .unwrap();
    let d = todas(vec![c(TipoCondicao::TarefaAtrasada)]);
    let n = |t: OffsetDateTime| segmento::contar(&b, &d, &q, t);
    let regra = |t: OffsetDateTime| tarefa::atrasada(&hoje.to_string(), &hora, hoje, t.time());
    for t in [marcada, marcada + Duration::seconds(59)] {
        assert_eq!(n(t).await.unwrap() == 1, regra(t), "em {t}");
    }
    assert_eq!(n(marcada).await.unwrap(), 0);
    assert_eq!(n(marcada + Duration::seconds(60)).await.unwrap(), 1);
}

#[tokio::test]
async fn o_segmento_junta_com_o_resto_do_filtro_da_lista() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    pessoa(&b, "Ana Cliente", |e| {
        e.estagio = Estagio::Cliente;
        e.tags = vec!["vip".into()];
    })
    .await;
    pessoa(&b, "Bia Cliente", |e| e.estagio = Estagio::Cliente).await;
    pessoa(&b, "Ana Interessada", |e| e.tags = vec!["vip".into()]).await;
    let id = criar(
        &b,
        &q,
        novo("VIP", todas(vec![com_valor(TipoCondicao::Etiqueta, "vip")])),
    )
    .await;
    let busca = BuscaPessoas {
        segmento_id: Some(id),
        texto: "ana".into(),
        estagio: Some(Estagio::Cliente),
        ..Default::default()
    };
    let v: Vec<String> = pessoa::listar_de(&b, &busca, &q, agora())
        .await
        .unwrap()
        .itens
        .into_iter()
        .map(|p| p.nome)
        .collect();
    assert_eq!(v, ["Ana Cliente"]);
    let r = pessoa::listar_de(
        &b,
        &BuscaPessoas {
            segmento_id: Some(9999),
            ..Default::default()
        },
        &q,
        agora(),
    )
    .await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)));
}

// ------------------------------------------------------------------ orfao e oculto

#[tokio::test]
async fn campo_desativado_deixa_o_segmento_orfao_com_a_condicao() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let plano = campo_opcao(&b, "Plano", &["Ouro", "Prata"]).await;
    let mut campos_ = BTreeMap::new();
    campos_.insert("plano".to_string(), "ouro".to_string());
    pessoa(&b, "Ouro", |e| e.campos = campos_).await;
    pessoa(&b, "Nada", |_| {}).await;
    let id = criar(
        &b,
        &q,
        novo(
            "Plano ouro",
            todas(vec![
                c(TipoCondicao::NegocioAberto),
                por_campo("plano", "Ouro"),
            ]),
        ),
    )
    .await;
    let mut d = achar(&b, &q, id).await.unwrap().definicao;
    d.condicoes.remove(0);
    assert_eq!(
        quem_atende(&b, &q, d).await,
        ["Ouro"],
        "pelo rotulo, sem acento"
    );
    mudar_campo(&b, plano, |a| a.ativo = false).await;
    let s = achar(&b, &q, id).await.unwrap();
    assert_eq!(s.problema, "segmento.orfao");
    assert_eq!(s.problema_em, "condicoes.1.chave");
    assert!(!s.motivo.is_empty());
    assert_eq!(s.pessoas, None);
    assert_eq!(conflito(rodar(&b, id, &q).await), "segmento.orfao");
    // reativado, volta a rodar
    mudar_campo(&b, plano, |a| a.ativo = true).await;
    let s = achar(&b, &q, id).await.unwrap();
    assert_eq!((s.problema.as_str(), s.pessoas), ("", Some(0)));
}

#[tokio::test]
async fn sem_dado_pessoal_o_valor_do_campo_sensivel_nao_roda() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let plano = campo_opcao(&b, "Plano", &["Ouro"]).await;
    mudar_campo(&b, plano, |a| a.sensivel = true).await;
    let mut campos_ = BTreeMap::new();
    campos_.insert("plano".to_string(), "ouro".to_string());
    pessoa(&b, "Ouro", |e| e.campos = campos_).await;
    let mut n = novo("Ouro", todas(vec![por_campo("plano", "ouro")]));
    n.compartilhado = true;
    let pelo_valor = criar(&b, &como(u), n).await;
    let mut tem = por_campo("plano", "");
    tem.vazio = Some(false);
    let mut n = novo("Tem plano", todas(vec![tem]));
    n.compartilhado = true;
    let por_ter = criar(&b, &como(u), n).await;
    let leitor = usuario(&b, "leitor").await;
    let s = achar(&b, &consulta(leitor), pelo_valor).await.unwrap();
    assert_eq!(s.problema, "segmento.oculto");
    assert_eq!(s.problema_em, "condicoes.0.valor");
    assert_eq!(s.pessoas, None, "a contagem diria o valor escondido");
    assert_eq!(
        conflito(rodar(&b, pelo_valor, &consulta(leitor)).await),
        "segmento.oculto"
    );
    let r = segmento::contar(
        &b,
        &todas(vec![por_campo("plano", "ouro")]),
        &consulta(leitor),
        agora(),
    )
    .await;
    assert_eq!(
        campos(r),
        [("condicoes.0.valor".to_string(), "campo.filtro_oculto")]
    );
    // ter ou nao ter valor o perfil ja' ve (o `oculto` da coluna diz)
    assert_eq!(
        achar(&b, &consulta(leitor), por_ter).await.unwrap().pessoas,
        Some(1)
    );
    assert_eq!(
        rodar(&b, por_ter, &consulta(leitor)).await.unwrap(),
        ["Ouro"]
    );
    // quem ve dado pessoal roda
    assert_eq!(
        rodar(&b, pelo_valor, &como(leitor)).await.unwrap(),
        ["Ouro"]
    );
}

#[tokio::test]
async fn o_contato_da_ficha_mesclada_conta_para_a_que_ficou() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let ficou = pessoa(&b, "Ana Souza", |_| {}).await;
    criada_ha(&b, ficou, 60).await;
    let saiu = pessoa(&b, "Ana S.", |_| {}).await;
    b.registrar_nota_em_para_teste(saiu, &tempo::texto(agora() - Duration::days(2)))
        .await
        .unwrap();
    let d = || todas(vec![dias(TipoCondicao::SemContato, 30)]);
    assert_eq!(segmento::contar(&b, &d(), &q, agora()).await.unwrap(), 1);
    let mut p = crm360_tipos::mescla::PedidoMescla {
        ficou_id: ficou,
        saiu_id: saiu,
        ..Default::default()
    };
    p.hash = crm360_core::mescla::planejar(&b, &p).await.unwrap().hash;
    crm360_core::mescla::mesclar(&b, &p, &Autor::sistema(), agora())
        .await
        .unwrap();
    assert_eq!(
        segmento::contar(&b, &d(), &q, agora()).await.unwrap(),
        0,
        "a nota da que saiu e' contato da que ficou, como na lista"
    );
}

/// A ficha nova que absorveu uma antiga, sem contato ha' tempo, esfriou: a lista, a faixa da ficha e o segmento dizem igual.
#[tokio::test]
async fn a_ficha_nova_com_o_ultimo_contato_antigo_da_que_saiu_esta_sem_contato() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let q = como(u);
    let antiga = pessoa(&b, "Ana S.", |_| {}).await;
    b.registrar_nota_em_para_teste(antiga, &tempo::texto(agora() - Duration::days(40)))
        .await
        .unwrap();
    let mut ficou = antiga;
    for nome in ["Ana Souza", "Ana Souza Lima"] {
        let nova = pessoa(&b, nome, |_| {}).await;
        let mut p = crm360_tipos::mescla::PedidoMescla {
            ficou_id: nova,
            saiu_id: ficou,
            ..Default::default()
        };
        p.hash = crm360_core::mescla::planejar(&b, &p).await.unwrap().hash;
        crm360_core::mescla::mesclar(&b, &p, &Autor::sistema(), agora())
            .await
            .unwrap();
        ficou = nova;
        for (n, quantas) in [(30, 1), (40, 1), (41, 0)] {
            let d = todas(vec![dias(TipoCondicao::SemContato, n)]);
            assert_eq!(
                segmento::contar(&b, &d, &q, agora()).await.unwrap(),
                quantas,
                "{nome}: {n} dias"
            );
        }
    }
}
