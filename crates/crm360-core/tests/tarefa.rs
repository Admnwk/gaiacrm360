// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tarefas, a tela "Hoje" e reprogramar em lote, cada teste num banco novo em memoria.

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::{self, Autor};
use crm360_core::tarefa::{self, atrasada, Alcance, LOTE_MAX};
use crm360_core::{funil, negocio, pessoa, tempo};
use crm360_tipos::negocio::{BuscaQuadro, NovoNegocio};
use crm360_tipos::pessoa::{GrupoEvento, PessoaEntrada};
use crm360_tipos::tarefa::{
    AlteraTarefa, BuscaHoje, Concluir, EstadoTarefa, ItemLote, NovaTarefa, Reprogramar, TipoTarefa,
};
use time::macros::{date, datetime, time as hora};
use time::{Duration, OffsetDateTime};

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn agora() -> OffsetDateTime {
    tempo::agora()
}

/// Hoje no fuso da organizacao, mais `n` dias, como texto.
fn dia(b: &Banco, n: i64) -> String {
    (tempo::data_local(agora(), b.fuso()) + Duration::days(n)).to_string()
}

async fn usuario(b: &Banco, login: &str) -> i64 {
    b.criar_usuario_para_teste(login, true).await.unwrap()
}

fn de(u: i64) -> Alcance {
    Alcance::usuario(u, false)
}

fn gestor(u: i64) -> Alcance {
    Alcance::usuario(u, true)
}

async fn pessoa(b: &Banco, nome: &str, responsavel: Option<i64>) -> i64 {
    let e = PessoaEntrada {
        nome: nome.into(),
        responsavel_id: responsavel,
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

async fn negocio(b: &Banco, pessoa_id: i64, titulo: &str, responsavel: Option<i64>) -> i64 {
    let n = NovoNegocio {
        pessoa_id,
        titulo: titulo.into(),
        responsavel_id: responsavel,
        ..Default::default()
    };
    negocio::criar(b, &n, &Autor::sistema()).await.unwrap().id
}

fn nova(titulo: &str, dia: &str) -> NovaTarefa {
    NovaTarefa {
        titulo: titulo.into(),
        dia: dia.into(),
        ..Default::default()
    }
}

async fn criar(b: &Banco, n: NovaTarefa, a: &Alcance) -> i64 {
    tarefa::criar(b, &n, a).await.unwrap().id
}

/// Grava o dia direto no banco (tarefa "antiga", que a regra de criar nao aceitaria).
async fn mudar_dia(b: &Banco, id: i64, dia: &str) {
    sqlx::query("UPDATE tarefa SET dia = ? WHERE id = ?")
        .bind(dia)
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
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

fn sem_permissao(r: Result<impl std::fmt::Debug, Erro>) {
    match r {
        Err(Erro::SemPermissao) => {}
        outro => panic!("esperava sem permissao, veio {outro:?}"),
    }
}

async fn rev(b: &Banco, id: i64) -> i64 {
    tarefa::por_id(b, id, agora()).await.unwrap().rev
}

async fn tipos_do_alvo(b: &Banco, id: i64) -> Vec<String> {
    evento::do_alvo(b, "tarefa", id, None, 50)
        .await
        .unwrap()
        .itens
        .into_iter()
        .map(|e| e.tipo)
        .rev()
        .collect()
}

fn ids(v: &[crm360_tipos::tarefa::Tarefa]) -> Vec<i64> {
    v.iter().map(|t| t.id).collect()
}

// ------------------------------------------------------------------ atrasada (regra pura)

#[test]
fn atrasada_pelo_dia_e_pela_hora_quando_tem_hora() {
    let hoje = date!(2026 - 11 - 26);
    let agora = hora!(14:30);
    assert!(atrasada("2026-11-25", "", hoje, agora));
    // gravada antes de o ano ter faixa: conta como a lista (SQL) conta
    assert!(atrasada("1400-01-01", "", hoje, agora));
    assert!(atrasada("2026-11-25", "23:59", hoje, agora));
    // o dia todo so' atrasa quando o dia passa
    assert!(!atrasada("2026-11-26", "", hoje, agora));
    assert!(atrasada("2026-11-26", "14:29", hoje, agora));
    // na hora marcada ainda nao atrasou
    assert!(!atrasada("2026-11-26", "14:30", hoje, agora));
    // o minuto marcado inteiro ainda e' a hora dela, com os segundos correndo
    assert!(!atrasada("2026-11-26", "14:30", hoje, hora!(14:30:59)));
    assert!(atrasada("2026-11-26", "14:30", hoje, hora!(14:31)));
    assert!(!atrasada("2026-11-27", "08:00", hoje, agora));
}

// ------------------------------------------------------------------ criar

#[tokio::test]
async fn criar_confere_titulo_dia_e_hora() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let r = tarefa::criar(&b, &nova("  ", ""), &de(u)).await;
    assert_eq!(
        campos(r),
        [
            ("titulo".to_string(), "geral.obrigatorio"),
            ("dia".to_string(), "tarefa.dia_invalido")
        ]
    );
    let longo = "a".repeat(201);
    let r = tarefa::criar(&b, &nova(&longo, &dia(&b, 0)), &de(u)).await;
    assert_eq!(campos(r), [("titulo".to_string(), "geral.muito_longo")]);
    // 200 caracteres com acento cabem (conta caractere, nao byte)
    let cabe = "é".repeat(200);
    assert!(tarefa::criar(&b, &nova(&cabe, &dia(&b, 0)), &de(u))
        .await
        .is_ok());
    for ruim in ["24:00", "12:60", "1200", "12h", "ab:cd"] {
        let mut n = nova("Ligar", &dia(&b, 0));
        n.hora = ruim.into();
        let r = tarefa::criar(&b, &n, &de(u)).await;
        assert_eq!(
            campos(r),
            [("hora".to_string(), "tarefa.hora_invalida")],
            "{ruim}"
        );
    }
    // "9:05" vira "09:05"
    let mut n = nova("Ligar", &dia(&b, 0));
    n.hora = "9:05".into();
    let id = criar(&b, n, &de(u)).await;
    assert_eq!(tarefa::por_id(&b, id, agora()).await.unwrap().hora, "09:05");
}

#[tokio::test]
async fn nao_se_cria_tarefa_para_dia_que_ja_passou() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let r = tarefa::criar(&b, &nova("Ligar", &dia(&b, -1)), &de(u)).await;
    assert_eq!(campos(r), [("dia".to_string(), "tarefa.dia_passado")]);
    // nem para daqui a mais de 10 anos (data digitada errado)
    let r = tarefa::criar(&b, &nova("Ligar", &dia(&b, 3700)), &de(u)).await;
    assert_eq!(campos(r), [("dia".to_string(), "tarefa.dia_invalido")]);
    assert!(tarefa::criar(&b, &nova("Ligar", &dia(&b, 0)), &de(u))
        .await
        .is_ok());
}

#[tokio::test]
async fn sem_responsavel_a_tarefa_e_de_quem_cria() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let id = criar(&b, nova("Ligar", &dia(&b, 0)), &de(u)).await;
    let t = tarefa::por_id(&b, id, agora()).await.unwrap();
    assert_eq!(t.responsavel_id, u);
    assert_eq!(t.responsavel_nome, "ana");
    assert_eq!(t.criado_por, Some(u));
    assert_eq!(t.estado, EstadoTarefa::Aberta);
    assert_eq!(t.rev, 1);
    // o sistema nao tem de quem ser
    let r = tarefa::criar(&b, &nova("Ligar", &dia(&b, 0)), &Alcance::sistema()).await;
    assert_eq!(
        campos(r),
        [(
            "responsavel_id".to_string(),
            "tarefa.responsavel_obrigatorio"
        )]
    );
}

#[tokio::test]
async fn dar_tarefa_a_outro_exige_a_permissao_e_usuario_ativo() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let bia = usuario(&b, "bia").await;
    let saiu = b.criar_usuario_para_teste("saiu", false).await.unwrap();
    let mut n = nova("Ligar", &dia(&b, 0));
    n.responsavel_id = Some(bia);
    sem_permissao(tarefa::criar(&b, &n, &de(ana)).await);
    // dar a si mesmo pelo campo e' o mesmo que deixar vazio
    n.responsavel_id = Some(ana);
    assert!(tarefa::criar(&b, &n, &de(ana)).await.is_ok());
    n.responsavel_id = Some(bia);
    let id = criar(&b, n.clone(), &gestor(ana)).await;
    assert_eq!(
        tarefa::por_id(&b, id, agora())
            .await
            .unwrap()
            .responsavel_id,
        bia
    );
    n.responsavel_id = Some(saiu);
    let r = tarefa::criar(&b, &n, &gestor(ana)).await;
    assert_eq!(
        campos(r),
        [("responsavel_id".to_string(), "pessoa.responsavel_invalido")]
    );
}

#[tokio::test]
async fn o_negocio_traz_a_pessoa_e_os_dois_tem_de_bater() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let helena = pessoa(&b, "Helena", None).await;
    let caio = pessoa(&b, "Caio", None).await;
    let kit = negocio(&b, helena, "Kit", None).await;
    let mut n = nova("Retornar orçamento", &dia(&b, 0));
    n.negocio_id = Some(kit);
    let id = criar(&b, n.clone(), &de(u)).await;
    let t = tarefa::por_id(&b, id, agora()).await.unwrap();
    assert_eq!(t.pessoa_id, Some(helena));
    assert_eq!(t.pessoa_nome, "Helena");
    assert_eq!(t.negocio_titulo, "Kit");
    n.pessoa_id = Some(caio);
    let r = tarefa::criar(&b, &n, &de(u)).await;
    assert_eq!(
        campos(r),
        [("negocio_id".to_string(), "tarefa.negocio_de_outra")]
    );
    n.pessoa_id = Some(helena);
    assert!(tarefa::criar(&b, &n, &de(u)).await.is_ok());
    // negocio excluido e pessoa excluida nao recebem tarefa
    negocio::excluir(&b, kit, 1, &Autor::sistema())
        .await
        .unwrap();
    let mut n2 = nova("Ligar", &dia(&b, 0));
    n2.negocio_id = Some(kit);
    let r = tarefa::criar(&b, &n2, &de(u)).await;
    assert_eq!(
        campos(r),
        [("negocio_id".to_string(), "tarefa.negocio_invalido")]
    );
    pessoa::excluir(&b, caio, 1, &Autor::sistema())
        .await
        .unwrap();
    let mut n3 = nova("Ligar", &dia(&b, 0));
    n3.pessoa_id = Some(caio);
    let r = tarefa::criar(&b, &n3, &de(u)).await;
    assert_eq!(
        campos(r),
        [("pessoa_id".to_string(), "tarefa.pessoa_invalida")]
    );
}

#[tokio::test]
async fn criar_grava_o_evento_na_linha_do_tempo_da_pessoa_e_agendar_nao_e_contato() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let helena = pessoa(&b, "Helena", None).await;
    let mut n = nova("Ligar", &dia(&b, 0));
    n.pessoa_id = Some(helena);
    let id = criar(&b, n, &de(u)).await;
    assert_eq!(tipos_do_alvo(&b, id).await, ["tarefa.criada"]);
    let g = pessoa::eventos_do_grupo(
        &b,
        helena,
        Some(GrupoEvento::Tarefas),
        None,
        50,
        pessoa::Visao { ver_pii: true },
    )
    .await
    .unwrap();
    assert_eq!(g.itens.len(), 1);
    assert_eq!(g.itens[0].dados["titulo"], "Ligar");
    let f = pessoa::ficha(&b, helena, pessoa::Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert_eq!(f.resumo.dias_sem_contato, None);
    // tarefa pessoal: evento sem pessoa
    let id = criar(&b, nova("Conferir agenda", &dia(&b, 0)), &de(u)).await;
    let e = evento::do_alvo(&b, "tarefa", id, None, 5).await.unwrap();
    assert_eq!(e.itens[0].pessoa_id, None);
}

// ------------------------------------------------------------------ concluir e reabrir

#[tokio::test]
async fn concluir_a_ligacao_conta_como_contato_e_a_outra_nao() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let helena = pessoa(&b, "Helena", None).await;
    let caio = pessoa(&b, "Caio", None).await;
    let mut n = nova("Ligar", &dia(&b, 0));
    n.pessoa_id = Some(helena);
    let ligar = criar(&b, n, &de(u)).await;
    let mut n = nova("Preparar proposta", &dia(&b, 0));
    n.pessoa_id = Some(caio);
    n.tipo = TipoTarefa::Outra;
    let preparar = criar(&b, n, &de(u)).await;
    let c = Concluir {
        rev: 1,
        resultado: "  Pediu retorno na sexta ".into(),
    };
    tarefa::concluir(&b, ligar, &c, &de(u)).await.unwrap();
    tarefa::concluir(
        &b,
        preparar,
        &Concluir {
            rev: 1,
            ..Default::default()
        },
        &de(u),
    )
    .await
    .unwrap();
    let t = tarefa::por_id(&b, ligar, agora()).await.unwrap();
    assert_eq!(t.estado, EstadoTarefa::Feita);
    assert_eq!(t.resultado, "Pediu retorno na sexta");
    assert!(t.concluida_em.is_some());
    assert!(!t.atrasada);
    assert_eq!(
        tipos_do_alvo(&b, ligar).await,
        ["tarefa.criada", "tarefa.feita"]
    );
    assert_eq!(
        tipos_do_alvo(&b, preparar).await,
        ["tarefa.criada", "tarefa.concluida"]
    );
    let visao = pessoa::Visao { ver_pii: true };
    let f = pessoa::ficha(&b, helena, visao, agora()).await.unwrap();
    assert_eq!(f.resumo.dias_sem_contato, Some(0));
    let f = pessoa::ficha(&b, caio, visao, agora()).await.unwrap();
    assert_eq!(f.resumo.dias_sem_contato, None);
}

#[tokio::test]
async fn concluir_duas_vezes_e_conflito_e_grava_um_evento_so() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let id = criar(&b, nova("Ligar", &dia(&b, 0)), &de(u)).await;
    let c = Concluir {
        rev: 1,
        ..Default::default()
    };
    tarefa::concluir(&b, id, &c, &de(u)).await.unwrap();
    assert_eq!(
        conflito(tarefa::concluir(&b, id, &c, &de(u)).await),
        "geral.conflito"
    );
    // mesmo com a revisao nova: ja' esta feita
    let c2 = Concluir {
        rev: 2,
        ..Default::default()
    };
    assert_eq!(
        conflito(tarefa::concluir(&b, id, &c2, &de(u)).await),
        "tarefa.feita"
    );
    assert_eq!(
        tipos_do_alvo(&b, id).await,
        ["tarefa.criada", "tarefa.feita"]
    );
}

#[tokio::test]
async fn o_resultado_tem_limite_em_caracteres() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let id = criar(&b, nova("Ligar", &dia(&b, 0)), &de(u)).await;
    let c = Concluir {
        rev: 1,
        resultado: "é".repeat(1001),
    };
    assert_eq!(
        campos(tarefa::concluir(&b, id, &c, &de(u)).await),
        [("resultado".to_string(), "geral.muito_longo")]
    );
    let c = Concluir {
        rev: 1,
        resultado: "é".repeat(1000),
    };
    assert!(tarefa::concluir(&b, id, &c, &de(u)).await.is_ok());
}

#[tokio::test]
async fn reabrir_desfaz_o_concluir() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let id = criar(&b, nova("Ligar", &dia(&b, 0)), &de(u)).await;
    assert_eq!(
        conflito(tarefa::reabrir(&b, id, 1, &de(u)).await),
        "tarefa.aberta"
    );
    let c = Concluir {
        rev: 1,
        resultado: "Atendeu".into(),
    };
    tarefa::concluir(&b, id, &c, &de(u)).await.unwrap();
    tarefa::reabrir(&b, id, 2, &de(u)).await.unwrap();
    let t = tarefa::por_id(&b, id, agora()).await.unwrap();
    assert_eq!(t.estado, EstadoTarefa::Aberta);
    assert_eq!(t.concluida_em, None);
    assert_eq!(t.resultado, "");
    assert_eq!(t.rev, 3);
    assert_eq!(
        tipos_do_alvo(&b, id).await,
        ["tarefa.criada", "tarefa.feita", "tarefa.reaberta"]
    );
}

#[tokio::test]
async fn o_vendedor_so_mexe_na_tarefa_que_e_dele_ou_que_criou() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let bia = usuario(&b, "bia").await;
    let gil = usuario(&b, "gil").await;
    // o gestor (gil) da' a tarefa para a bia
    let mut n = nova("Ligar", &dia(&b, 0));
    n.responsavel_id = Some(bia);
    let id = criar(&b, n, &gestor(gil)).await;
    let c = Concluir {
        rev: 1,
        ..Default::default()
    };
    sem_permissao(tarefa::concluir(&b, id, &c, &de(ana)).await);
    sem_permissao(tarefa::excluir(&b, id, 1, &de(ana)).await);
    let lote = Reprogramar {
        itens: vec![ItemLote { id, rev: 1 }],
        dia: dia(&b, 1),
    };
    sem_permissao(tarefa::reprogramar(&b, &lote, &de(ana), agora()).await);
    // a responsavel pode
    tarefa::concluir(&b, id, &c, &de(bia)).await.unwrap();
    // quem criou (sem ser gestor) tambem pode: a ana cria para si e depois o gestor passa para a bia
    let id2 = criar(&b, nova("Visitar", &dia(&b, 0)), &de(ana)).await;
    let a = AlteraTarefa {
        rev: 1,
        titulo: "Visitar".into(),
        tipo: TipoTarefa::Visita,
        dia: dia(&b, 0),
        hora: String::new(),
        responsavel_id: bia,
    };
    tarefa::alterar(&b, id2, &a, &gestor(gil), agora())
        .await
        .unwrap();
    tarefa::reabrir(&b, id, 2, &de(bia)).await.unwrap();
    // a bia (vendedora) nao passa a propria tarefa para a ana
    let mut passa = a.clone();
    passa.rev = 3;
    passa.titulo = "Ligar".into();
    passa.tipo = TipoTarefa::Ligacao;
    passa.responsavel_id = ana;
    sem_permissao(tarefa::alterar(&b, id, &passa, &de(bia), agora()).await);
    let c2 = Concluir {
        rev: 2,
        ..Default::default()
    };
    tarefa::concluir(&b, id2, &c2, &de(ana)).await.unwrap();
}

// ------------------------------------------------------------------ alterar e excluir

#[tokio::test]
async fn alterar_grava_os_nomes_dos_campos_e_sem_mudanca_nao_grava() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let id = criar(&b, nova("Ligar", &dia(&b, 0)), &de(u)).await;
    let mut a = AlteraTarefa {
        rev: 1,
        titulo: "Ligar".into(),
        tipo: TipoTarefa::Ligacao,
        dia: dia(&b, 0),
        hora: String::new(),
        responsavel_id: u,
    };
    let g = tarefa::alterar(&b, id, &a, &de(u), agora()).await.unwrap();
    assert_eq!(g.rev, 1);
    assert_eq!(tipos_do_alvo(&b, id).await, ["tarefa.criada"]);
    a.titulo = "Ligar para confirmar".into();
    a.hora = "10:00".into();
    let g = tarefa::alterar(&b, id, &a, &de(u), agora()).await.unwrap();
    assert_eq!(g.rev, 2);
    let e = evento::do_alvo(&b, "tarefa", id, None, 5).await.unwrap();
    assert_eq!(e.itens[0].tipo, "tarefa.alterada");
    assert_eq!(
        e.itens[0].dados["campos"],
        serde_json::json!(["titulo", "hora"])
    );
    // revisao velha
    assert_eq!(
        conflito(tarefa::alterar(&b, id, &a, &de(u), agora()).await),
        "geral.conflito"
    );
}

#[tokio::test]
async fn tarefa_atrasada_se_edita_sem_mudar_o_dia_mas_nao_vai_para_o_passado() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let id = criar(&b, nova("Ligar", &dia(&b, 0)), &de(u)).await;
    mudar_dia(&b, id, &dia(&b, -3)).await;
    let mut a = AlteraTarefa {
        rev: 1,
        titulo: "Ligar de novo".into(),
        tipo: TipoTarefa::Ligacao,
        dia: dia(&b, -3),
        hora: String::new(),
        responsavel_id: u,
    };
    let g = tarefa::alterar(&b, id, &a, &de(u), agora()).await.unwrap();
    a.rev = g.rev;
    a.dia = dia(&b, -2);
    assert_eq!(
        campos(tarefa::alterar(&b, id, &a, &de(u), agora()).await),
        [("dia".to_string(), "tarefa.dia_passado")]
    );
}

#[tokio::test]
async fn o_responsavel_que_saiu_nao_trava_a_edicao_do_resto() {
    let b = banco().await;
    let gil = usuario(&b, "gil").await;
    let saiu = usuario(&b, "saiu").await;
    let mut n = nova("Ligar", &dia(&b, 0));
    n.responsavel_id = Some(saiu);
    let id = criar(&b, n, &gestor(gil)).await;
    sqlx::query("UPDATE usuario SET ativo = 0 WHERE id = ?")
        .bind(saiu)
        .execute(b.pool())
        .await
        .unwrap();
    let a = AlteraTarefa {
        rev: 1,
        titulo: "Ligar amanhã".into(),
        tipo: TipoTarefa::Ligacao,
        dia: dia(&b, 1),
        hora: String::new(),
        responsavel_id: saiu,
    };
    assert!(tarefa::alterar(&b, id, &a, &gestor(gil), agora())
        .await
        .is_ok());
}

#[tokio::test]
async fn excluir_tira_a_tarefa_de_tudo_e_guarda_o_evento() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let id = criar(&b, nova("Ligar", &dia(&b, 0)), &de(u)).await;
    tarefa::excluir(&b, id, 1, &de(u)).await.unwrap();
    assert!(matches!(
        tarefa::por_id(&b, id, agora()).await,
        Err(Erro::NaoEncontrado)
    ));
    let h = tarefa::hoje(&b, &BuscaHoje::default(), agora())
        .await
        .unwrap();
    assert_eq!(h.para_hoje.total, 0);
    assert_eq!(
        tipos_do_alvo(&b, id).await,
        ["tarefa.criada", "tarefa.excluida"]
    );
}

// ------------------------------------------------------------------ reprogramar em lote

#[tokio::test]
async fn reprogramar_leva_o_lote_inteiro_e_guarda_de_onde_veio() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let a1 = criar(&b, nova("Um", &dia(&b, 0)), &de(u)).await;
    let mut n = nova("Dois", &dia(&b, 0));
    n.hora = "15:00".into();
    let a2 = criar(&b, n, &de(u)).await;
    mudar_dia(&b, a1, &dia(&b, -4)).await;
    let r = Reprogramar {
        itens: vec![ItemLote { id: a1, rev: 1 }, ItemLote { id: a2, rev: 1 }],
        dia: dia(&b, 2),
    };
    let lote = tarefa::reprogramar(&b, &r, &de(u), agora()).await.unwrap();
    assert_eq!(
        lote.itens,
        [ItemLote { id: a1, rev: 2 }, ItemLote { id: a2, rev: 2 }]
    );
    let t2 = tarefa::por_id(&b, a2, agora()).await.unwrap();
    assert_eq!(
        (t2.dia.as_str(), t2.hora.as_str()),
        (dia(&b, 2).as_str(), "15:00")
    );
    let e = evento::do_alvo(&b, "tarefa", a1, None, 5).await.unwrap();
    assert_eq!(e.itens[0].tipo, "tarefa.reprogramada");
    assert_eq!(e.itens[0].dados["de"], dia(&b, -4));
    assert_eq!(e.itens[0].dados["para"], dia(&b, 2));
}

#[tokio::test]
async fn reprogramar_e_tudo_ou_nada() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let a1 = criar(&b, nova("Um", &dia(&b, 0)), &de(u)).await;
    let a2 = criar(&b, nova("Dois", &dia(&b, 0)), &de(u)).await;
    let a3 = criar(&b, nova("Tres", &dia(&b, 0)), &de(u)).await;
    tarefa::concluir(
        &b,
        a3,
        &Concluir {
            rev: 1,
            ..Default::default()
        },
        &de(u),
    )
    .await
    .unwrap();
    // revisao velha na segunda: a primeira tambem nao muda
    let r = Reprogramar {
        itens: vec![ItemLote { id: a1, rev: 1 }, ItemLote { id: a2, rev: 9 }],
        dia: dia(&b, 1),
    };
    assert_eq!(
        conflito(tarefa::reprogramar(&b, &r, &de(u), agora()).await),
        "geral.conflito"
    );
    assert_eq!(rev(&b, a1).await, 1);
    // tarefa feita no lote
    let r = Reprogramar {
        itens: vec![ItemLote { id: a1, rev: 1 }, ItemLote { id: a3, rev: 2 }],
        dia: dia(&b, 1),
    };
    assert_eq!(
        conflito(tarefa::reprogramar(&b, &r, &de(u), agora()).await),
        "tarefa.feita"
    );
    assert_eq!(rev(&b, a1).await, 1);
    assert_eq!(tipos_do_alvo(&b, a1).await, ["tarefa.criada"]);
}

#[tokio::test]
async fn reprogramar_nao_leva_para_o_passado_nem_aceita_lote_vazio_repetido_ou_grande() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let a1 = criar(&b, nova("Um", &dia(&b, 0)), &de(u)).await;
    let um = vec![ItemLote { id: a1, rev: 1 }];
    let r = Reprogramar {
        itens: um.clone(),
        dia: dia(&b, -1),
    };
    assert_eq!(
        campos(tarefa::reprogramar(&b, &r, &de(u), agora()).await),
        [("dia".to_string(), "tarefa.dia_passado")]
    );
    let r = Reprogramar {
        itens: um.clone(),
        dia: "amanha".into(),
    };
    assert_eq!(
        campos(tarefa::reprogramar(&b, &r, &de(u), agora()).await),
        [("dia".to_string(), "tarefa.dia_invalido")]
    );
    let r = Reprogramar {
        itens: vec![],
        dia: dia(&b, 1),
    };
    assert_eq!(
        campos(tarefa::reprogramar(&b, &r, &de(u), agora()).await),
        [("itens".to_string(), "tarefa.lote_invalido")]
    );
    let r = Reprogramar {
        itens: vec![ItemLote { id: a1, rev: 1 }, ItemLote { id: a1, rev: 1 }],
        dia: dia(&b, 1),
    };
    assert_eq!(
        campos(tarefa::reprogramar(&b, &r, &de(u), agora()).await),
        [("itens".to_string(), "tarefa.lote_invalido")]
    );
    let grande = (1..=LOTE_MAX as i64 + 1)
        .map(|id| ItemLote { id, rev: 1 })
        .collect();
    let r = Reprogramar {
        itens: grande,
        dia: dia(&b, 1),
    };
    assert_eq!(
        campos(tarefa::reprogramar(&b, &r, &de(u), agora()).await),
        [("itens".to_string(), "tarefa.lote_invalido")]
    );
    // hoje vale (tirar do atraso)
    let r = Reprogramar {
        itens: um,
        dia: dia(&b, 0),
    };
    assert!(tarefa::reprogramar(&b, &r, &de(u), agora()).await.is_ok());
}

// ------------------------------------------------------------------ Hoje

#[tokio::test]
async fn hoje_separa_atrasadas_de_hoje_e_proximas_na_ordem_certa() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let mk = |t: &str, d: &str, h: &str| {
        let mut n = nova(t, d);
        n.hora = h.into();
        n
    };
    let antiga = criar(&b, mk("Antiga", &dia(&b, 0), ""), &de(u)).await;
    let ontem = criar(&b, mk("Ontem", &dia(&b, 0), "09:00"), &de(u)).await;
    mudar_dia(&b, antiga, &dia(&b, -5)).await;
    mudar_dia(&b, ontem, &dia(&b, -1)).await;
    let dia_todo = criar(&b, mk("Dia todo", &dia(&b, 0), ""), &de(u)).await;
    let tarde = criar(&b, mk("Tarde", &dia(&b, 0), "16:00"), &de(u)).await;
    let cedo = criar(&b, mk("Cedo", &dia(&b, 0), "08:00"), &de(u)).await;
    let em7 = criar(&b, mk("Em 7", &dia(&b, 7), ""), &de(u)).await;
    let em1 = criar(&b, mk("Em 1", &dia(&b, 1), ""), &de(u)).await;
    criar(&b, mk("Em 8", &dia(&b, 8), ""), &de(u)).await;
    let feita = criar(&b, mk("Feita", &dia(&b, 0), ""), &de(u)).await;
    tarefa::concluir(
        &b,
        feita,
        &Concluir {
            rev: 1,
            ..Default::default()
        },
        &de(u),
    )
    .await
    .unwrap();
    // as 7h de hoje: nenhuma hora marcada passou, seja qual for a hora em que o teste roda
    let as_7 = agora().to_offset(b.fuso()).replace_time(hora!(7:00));
    let h = tarefa::hoje(&b, &BuscaHoje::default(), as_7).await.unwrap();
    assert_eq!(h.dia, dia(&b, 0));
    // a mais atrasada primeiro: e' a que mais precisa de atencao
    assert_eq!(ids(&h.atrasadas.itens), [antiga, ontem]);
    assert_eq!(h.atrasadas.total, 2);
    assert!(h.atrasadas.itens.iter().all(|t| t.atrasada));
    assert_eq!(ids(&h.para_hoje.itens), [cedo, tarde, dia_todo]);
    assert_eq!(ids(&h.proximas.itens), [em1, em7]);
    assert_eq!(ids(&h.feitas_hoje.itens), [feita]);
}

#[tokio::test]
async fn hoje_e_o_dia_do_fuso_da_organizacao_nao_o_de_utc() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let id = criar(&b, nova("Ligar", &dia(&b, 0)), &de(u)).await;
    mudar_dia(&b, id, "2026-11-26").await;
    // 02:00 em UTC do dia 27 = 23:00 do dia 26 em Brasilia
    let h = tarefa::hoje(&b, &BuscaHoje::default(), datetime!(2026-11-27 02:00 UTC))
        .await
        .unwrap();
    assert_eq!(h.dia, "2026-11-26");
    assert_eq!(ids(&h.para_hoje.itens), [id]);
    assert_eq!(h.atrasadas.total, 0);
    let h = tarefa::hoje(&b, &BuscaHoje::default(), datetime!(2026-11-27 03:00 UTC))
        .await
        .unwrap();
    assert_eq!(ids(&h.atrasadas.itens), [id]);
    let c = tarefa::contagem(&b, u, datetime!(2026-11-27 02:00 UTC))
        .await
        .unwrap();
    assert_eq!((c.atrasadas, c.hoje), (0, 1));
}

#[tokio::test]
async fn hoje_menu_e_ficha_dizem_a_mesma_coisa_da_tarefa_de_hoje_cuja_hora_passou() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let mut n = nova("Ligar", &dia(&b, 0));
    n.hora = "10:00".into();
    let id = criar(&b, n, &de(u)).await;
    mudar_dia(&b, id, "2026-11-26").await;
    // 13:30 UTC = 10:30 em Brasilia
    for (quando, atrasadas, hoje) in [
        (datetime!(2026-11-26 13:30 UTC), 1, 0),
        (datetime!(2026-11-26 13:00:59 UTC), 0, 1),
        (datetime!(2026-11-26 12:30 UTC), 0, 1),
    ] {
        let h = tarefa::hoje(&b, &BuscaHoje::default(), quando)
            .await
            .unwrap();
        assert_eq!(
            (h.atrasadas.total, h.para_hoje.total),
            (atrasadas, hoje),
            "{quando}"
        );
        let c = tarefa::contagem(&b, u, quando).await.unwrap();
        assert_eq!((c.atrasadas, c.hoje), (atrasadas, hoje), "{quando}");
        let t = tarefa::por_id(&b, id, quando).await.unwrap();
        assert_eq!(t.atrasada, atrasadas == 1, "{quando}");
    }
}

#[tokio::test]
async fn hoje_filtra_pelo_responsavel_e_esconde_ficha_excluida() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let bia = usuario(&b, "bia").await;
    let helena = pessoa(&b, "Helena", None).await;
    let minha = criar(&b, nova("Minha", &dia(&b, 0)), &de(ana)).await;
    let dela = criar(&b, nova("Dela", &dia(&b, 0)), &de(bia)).await;
    let mut n = nova("Da Helena", &dia(&b, 0));
    n.pessoa_id = Some(helena);
    criar(&b, n, &de(ana)).await;
    pessoa::excluir(&b, helena, 1, &Autor::sistema())
        .await
        .unwrap();
    let so_ana = BuscaHoje {
        responsavel_id: Some(ana),
    };
    let h = tarefa::hoje(&b, &so_ana, agora()).await.unwrap();
    assert_eq!(ids(&h.para_hoje.itens), [minha]);
    let h = tarefa::hoje(&b, &BuscaHoje::default(), agora())
        .await
        .unwrap();
    assert_eq!(ids(&h.para_hoje.itens), [minha, dela]);
    let c = tarefa::contagem(&b, ana, agora()).await.unwrap();
    assert_eq!((c.atrasadas, c.hoje), (0, 1));
}

#[tokio::test]
async fn cada_bloco_conta_todos_e_traz_os_primeiros() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    for i in 0..(tarefa::ITENS_POR_BLOCO + 2) {
        criar(&b, nova(&format!("T{i}"), &dia(&b, 0)), &de(u)).await;
    }
    let h = tarefa::hoje(&b, &BuscaHoje::default(), agora())
        .await
        .unwrap();
    assert_eq!(h.para_hoje.total, tarefa::ITENS_POR_BLOCO as i64 + 2);
    assert_eq!(h.para_hoje.itens.len(), tarefa::ITENS_POR_BLOCO);
}

#[tokio::test]
async fn hoje_traz_os_negocios_parados_e_os_sem_proxima_tarefa_do_responsavel() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let bia = usuario(&b, "bia").await;
    let helena = pessoa(&b, "Helena", None).await;
    let com_tarefa = negocio(&b, helena, "Com tarefa", Some(ana)).await;
    let sem_tarefa = negocio(&b, helena, "Sem tarefa", Some(ana)).await;
    let feita = negocio(&b, helena, "Tarefa feita", Some(ana)).await;
    let da_bia = negocio(&b, helena, "Da Bia", Some(bia)).await;
    let ganho = negocio(&b, helena, "Ganho", Some(ana)).await;
    negocio::ganhar(&b, ganho, 1, &Autor::sistema())
        .await
        .unwrap();
    for (neg, concluir) in [(com_tarefa, false), (feita, true)] {
        let mut n = nova("Retornar", &dia(&b, 0));
        n.negocio_id = Some(neg);
        let t = criar(&b, n, &de(ana)).await;
        if concluir {
            tarefa::concluir(
                &b,
                t,
                &Concluir {
                    rev: 1,
                    ..Default::default()
                },
                &de(ana),
            )
            .await
            .unwrap();
        }
    }
    // o "Sem tarefa" esta na etapa ha' 20 dias (a primeira etapa para em 3)
    let ha_20 = tempo::texto(agora() - Duration::days(20));
    sqlx::query("UPDATE negocio SET etapa_desde = ? WHERE id = ?")
        .bind(&ha_20)
        .bind(sem_tarefa)
        .execute(b.pool())
        .await
        .unwrap();
    let so_ana = BuscaHoje {
        responsavel_id: Some(ana),
    };
    let h = tarefa::hoje(&b, &so_ana, agora()).await.unwrap();
    let titulos = |v: &[crm360_tipos::tarefa::NegocioDoDia]| {
        v.iter().map(|n| n.titulo.clone()).collect::<Vec<_>>()
    };
    assert_eq!(
        titulos(&h.negocios_sem_tarefa.itens),
        ["Sem tarefa", "Tarefa feita"]
    );
    assert_eq!(h.negocios_sem_tarefa.total, 2);
    assert_eq!(titulos(&h.negocios_parados.itens), ["Sem tarefa"]);
    assert_eq!(h.negocios_parados.itens[0].dias_na_etapa, 20);
    let h = tarefa::hoje(&b, &BuscaHoje::default(), agora())
        .await
        .unwrap();
    assert_eq!(h.negocios_sem_tarefa.total, 3);
    let _ = da_bia;
}

#[tokio::test]
async fn interessados_novos_sao_os_da_semana_sem_tarefa_e_do_responsavel() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let bia = usuario(&b, "bia").await;
    let novo = pessoa(&b, "Novo", Some(ana)).await;
    let com_tarefa = pessoa(&b, "Com tarefa", Some(ana)).await;
    let antigo = pessoa(&b, "Antigo", Some(ana)).await;
    let da_bia = pessoa(&b, "Da Bia", Some(bia)).await;
    let cliente = pessoa(&b, "Cliente", Some(ana)).await;
    // a semana e' de 7 dias com hoje, como o segmento "criada nos ultimos 7 dias": o de 7 dias atras ja' saiu
    let ha_7 = tempo::texto(agora() - Duration::days(7));
    sqlx::query("UPDATE pessoa SET criado_em = ? WHERE id = ?")
        .bind(&ha_7)
        .bind(antigo)
        .execute(b.pool())
        .await
        .unwrap();
    let kit = negocio(&b, cliente, "Kit", Some(ana)).await;
    negocio::ganhar(&b, kit, 1, &Autor::sistema())
        .await
        .unwrap();
    let mut n = nova("Primeiro contato", &dia(&b, 0));
    n.pessoa_id = Some(com_tarefa);
    criar(&b, n, &de(ana)).await;
    let so_ana = BuscaHoje {
        responsavel_id: Some(ana),
    };
    let h = tarefa::hoje(&b, &so_ana, agora()).await.unwrap();
    let ids_p: Vec<i64> = h.interessados_novos.itens.iter().map(|p| p.id).collect();
    assert_eq!(ids_p, [novo]);
    let h = tarefa::hoje(&b, &BuscaHoje::default(), agora())
        .await
        .unwrap();
    let ids_p: Vec<i64> = h.interessados_novos.itens.iter().map(|p| p.id).collect();
    assert_eq!(ids_p, [novo, da_bia]);
}

// ------------------------------------------------------------------ da pessoa e do negocio

#[tokio::test]
async fn tarefas_da_pessoa_abertas_primeiro_pelo_dia_depois_as_feitas() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let helena = pessoa(&b, "Helena", None).await;
    let mk = |t: &str, d: String| {
        let mut n = nova(t, &d);
        n.pessoa_id = Some(helena);
        n
    };
    let depois = criar(&b, mk("Depois", dia(&b, 3)), &de(u)).await;
    let antes = criar(&b, mk("Antes", dia(&b, 1)), &de(u)).await;
    let feita = criar(&b, mk("Feita", dia(&b, 0)), &de(u)).await;
    tarefa::concluir(
        &b,
        feita,
        &Concluir {
            rev: 1,
            ..Default::default()
        },
        &de(u),
    )
    .await
    .unwrap();
    criar(&b, nova("Pessoal", &dia(&b, 0)), &de(u)).await;
    let v = tarefa::da_pessoa(&b, helena, agora()).await.unwrap();
    assert_eq!(ids(&v), [antes, depois, feita]);
}

// ------------------------------------------------------------------ ficha e quadro

#[tokio::test]
async fn a_ficha_mostra_a_proxima_tarefa_e_conta_os_eventos_de_tarefa() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let helena = pessoa(&b, "Helena", None).await;
    let visao = pessoa::Visao { ver_pii: true };
    let f = pessoa::ficha(&b, helena, visao, agora()).await.unwrap();
    assert_eq!((f.resumo.tarefas, f.resumo.proxima_tarefa), (0, None));
    let mk = |t: &str, d: String, h: &str| {
        let mut n = nova(t, &d);
        n.pessoa_id = Some(helena);
        n.hora = h.into();
        n
    };
    criar(&b, mk("Amanha", dia(&b, 1), "08:00"), &de(u)).await;
    criar(&b, mk("Hoje dia todo", dia(&b, 0), ""), &de(u)).await;
    let as_dez = criar(&b, mk("Hoje as dez", dia(&b, 0), "10:00"), &de(u)).await;
    criar(&b, nova("De outra pessoa", &dia(&b, 0)), &de(u)).await;
    let f = pessoa::ficha(&b, helena, visao, agora()).await.unwrap();
    assert_eq!(f.resumo.proxima_tarefa.map(|t| t.id), Some(as_dez));
    assert_eq!(f.resumo.tarefas, 3);
    // a atrasada passa na frente; a feita nao conta
    let velha = criar(&b, mk("Velha", dia(&b, 0), ""), &de(u)).await;
    mudar_dia(&b, velha, &dia(&b, -2)).await;
    let f = pessoa::ficha(&b, helena, visao, agora()).await.unwrap();
    let p = f.resumo.proxima_tarefa.unwrap();
    assert_eq!((p.id, p.atrasada), (velha, true));
    tarefa::concluir(
        &b,
        velha,
        &Concluir {
            rev: 1,
            ..Default::default()
        },
        &de(u),
    )
    .await
    .unwrap();
    let f = pessoa::ficha(&b, helena, visao, agora()).await.unwrap();
    assert_eq!(f.resumo.proxima_tarefa.map(|t| t.id), Some(as_dez));
    assert_eq!(f.resumo.tarefas, 5);
}

#[tokio::test]
async fn o_cartao_do_quadro_diz_quando_falta_a_proxima_tarefa() {
    let b = banco().await;
    let u = usuario(&b, "ana").await;
    let helena = pessoa(&b, "Helena", None).await;
    let com = negocio(&b, helena, "Com tarefa", None).await;
    let sem = negocio(&b, helena, "Sem tarefa", None).await;
    let feita = negocio(&b, helena, "So feita", None).await;
    for (neg, concluir) in [(com, false), (feita, true)] {
        let mut n = nova("Retornar", &dia(&b, 0));
        n.negocio_id = Some(neg);
        let t = criar(&b, n, &de(u)).await;
        if concluir {
            tarefa::concluir(
                &b,
                t,
                &Concluir {
                    rev: 1,
                    ..Default::default()
                },
                &de(u),
            )
            .await
            .unwrap();
        }
    }
    let q = funil::quadro(&b, None, &BuscaQuadro::default(), agora())
        .await
        .unwrap();
    let sem_tarefa = |id: i64| {
        q.colunas[0]
            .cartoes
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .sem_tarefa
    };
    assert!(!sem_tarefa(com));
    assert!(sem_tarefa(sem));
    assert!(sem_tarefa(feita));
}
