// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dados de exemplo: carregar e remover num passo so', sem tocar no dado real. A marca e' uma coluna (`exemplo`),
//! nunca o nome; o que nasce numa ficha de exemplo herda a marca; o que sai do sistema (planilha, aviso para outro
//! sistema), a foto diaria do funil e os primeiros passos nao contam exemplo.

use std::path::{Path, PathBuf};

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::tarefa::Alcance;
use crm360_core::{
    entrada, exemplo, funil, importacao, mescla, negocio, painel, passos, pessoa, saida, tarefa,
    tempo,
};
use crm360_tipos::entrada::{AlteraOrigem, Envio, Juntar, NovaOrigem, TipoOrigem};
use crm360_tipos::exemplo::RemoverExemplos;
use crm360_tipos::mescla::PedidoMescla;
use crm360_tipos::negocio::NovoNegocio;
use crm360_tipos::pessoa::{Contato, PessoaEntrada, TipoContato};
use crm360_tipos::saida::{AlteraDestino, NovoDestino};
use crm360_tipos::tarefa::{NovaTarefa, TipoTarefa};
use sqlx::Row;
use time::{Duration, OffsetDateTime};

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

async fn admin(b: &Banco) -> Autor {
    Autor::usuario(b.criar_usuario_para_teste("admin", true).await.unwrap())
}

fn agora() -> OffsetDateTime {
    tempo::agora()
}

async fn real(b: &Banco, nome: &str) -> i64 {
    let e = PessoaEntrada {
        nome: nome.into(),
        contatos: vec![Contato {
            id: None,
            tipo: TipoContato::Email,
            valor: format!("{}@empresa.com.br", nome.to_lowercase().replace(' ', ".")),
            rotulo: String::new(),
            principal: true,
        }],
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

async fn um(b: &Banco, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(b.pool())
        .await
        .unwrap()
}

fn conflito(r: Result<impl std::fmt::Debug, Erro>) -> &'static str {
    match r {
        Err(Erro::Conflito(c)) => c,
        outro => panic!("esperava conflito, veio {outro:?}"),
    }
}

async fn pessoas_de_exemplo(b: &Banco) -> Vec<i64> {
    sqlx::query_scalar(
        "SELECT id FROM pessoa WHERE exemplo = 1 AND excluido_em IS NULL ORDER BY id",
    )
    .fetch_all(b.pool())
    .await
    .unwrap()
}

fn tudo(s: &crm360_tipos::exemplo::Exemplos) -> RemoverExemplos {
    RemoverExemplos {
        pessoas: s.pessoas,
        negocios: s.negocios,
        tarefas: s.tarefas,
    }
}

// ------------------------------------------------------------------ carregar

#[tokio::test]
async fn carregar_cria_os_exemplos_marcados_sem_evento_por_linha() {
    let b = banco().await;
    let eu = admin(&b).await;
    let s = exemplo::carregar(&b, &eu, agora()).await.unwrap();
    assert_eq!((s.pessoas, s.negocios, s.tarefas), (5, 4, 3));
    assert!(s.mexidos.is_empty());
    assert_eq!(
        um(&b, "SELECT count(*) FROM pessoa WHERE exemplo = 1").await,
        5
    );
    assert_eq!(
        um(&b, "SELECT count(*) FROM negocio WHERE exemplo = 1").await,
        4
    );
    assert_eq!(
        um(&b, "SELECT count(*) FROM tarefa WHERE exemplo = 1").await,
        3
    );
    assert_eq!(
        um(&b, "SELECT count(*) FROM pessoa WHERE exemplo = 0").await,
        0
    );
    assert_eq!(
        um(&b, "SELECT count(*) FROM evento WHERE pessoa_id IS NOT NULL OR alvo IN ('negocio', 'tarefa')").await,
        0,
        "exemplo nao gera evento"
    );
    assert_eq!(
        um(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'exemplos.carregados'"
        )
        .await,
        1
    );
    let dados: String =
        sqlx::query_scalar("SELECT dados FROM evento WHERE tipo = 'exemplos.carregados'")
            .fetch_one(b.pool())
            .await
            .unwrap();
    let v: serde_json::Value = serde_json::from_str(&dados).unwrap();
    assert_eq!(
        (
            v["pessoas"].as_i64(),
            v["negocios"].as_i64(),
            v["tarefas"].as_i64()
        ),
        (Some(5), Some(4), Some(3))
    );
}

#[tokio::test]
async fn exemplo_nao_tem_documento_nem_telefone_e_o_email_e_do_dominio_reservado() {
    let b = banco().await;
    let eu = admin(&b).await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    assert_eq!(
        um(
            &b,
            "SELECT count(*) FROM pessoa WHERE exemplo = 1 AND documento <> ''"
        )
        .await,
        0
    );
    assert_eq!(
        um(
            &b,
            "SELECT count(*) FROM pessoa_contato c JOIN pessoa p ON p.id = c.pessoa_id
                WHERE p.exemplo = 1 AND c.tipo <> 'email'"
        )
        .await,
        0
    );
    assert_eq!(
        um(
            &b,
            "SELECT count(*) FROM pessoa_contato c JOIN pessoa p ON p.id = c.pessoa_id
                WHERE p.exemplo = 1 AND c.valor NOT LIKE '%@example.com'"
        )
        .await,
        0
    );
    assert_eq!(
        um(
            &b,
            "SELECT count(*) FROM pessoa WHERE exemplo = 1 AND tipo = 'pj'"
        )
        .await,
        2
    );
    assert_eq!(
        um(
            &b,
            "SELECT count(*) FROM pessoa WHERE exemplo = 1 AND nome_busca = ''"
        )
        .await,
        0,
        "o nome de busca vai junto"
    );
}

#[tokio::test]
async fn negocios_cobrem_aberto_ganho_e_perdido_e_tarefas_sao_do_autor() {
    let b = banco().await;
    let eu = admin(&b).await;
    let quando = agora();
    exemplo::carregar(&b, &eu, quando).await.unwrap();
    let estados: Vec<(String, i64)> = sqlx::query_as(
        "SELECT estado, count(*) FROM negocio WHERE exemplo = 1 GROUP BY estado ORDER BY estado",
    )
    .fetch_all(b.pool())
    .await
    .unwrap();
    assert_eq!(
        estados,
        vec![
            ("aberto".into(), 2),
            ("ganho".into(), 1),
            ("perdido".into(), 1)
        ]
    );
    assert_eq!(
        um(
            &b,
            "SELECT count(DISTINCT etapa_id) FROM negocio WHERE exemplo = 1 AND estado = 'aberto'"
        )
        .await,
        2,
        "abertos em etapas diferentes"
    );
    assert_eq!(
        um(&b, "SELECT count(*) FROM negocio WHERE exemplo = 1 AND titulo_busca IS NULL OR titulo_busca = ''").await,
        0
    );
    let resp: Vec<Option<i64>> =
        sqlx::query_scalar("SELECT DISTINCT responsavel_id FROM tarefa WHERE exemplo = 1")
            .fetch_all(b.pool())
            .await
            .unwrap();
    assert_eq!(resp, vec![eu.usuario_id]);
    let hoje = quando.to_offset(b.fuso()).date();
    let dias: Vec<String> =
        sqlx::query_scalar("SELECT dia FROM tarefa WHERE exemplo = 1 ORDER BY dia")
            .fetch_all(b.pool())
            .await
            .unwrap();
    let esperado: Vec<String> = [-1, 0, 1]
        .iter()
        .map(|d| (hoje + Duration::days(*d)).to_string())
        .collect();
    assert_eq!(
        dias, esperado,
        "ontem, hoje e amanha no fuso da organizacao"
    );
}

#[tokio::test]
async fn carregar_de_novo_com_exemplo_vivo_e_conflito() {
    let b = banco().await;
    let eu = admin(&b).await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    assert_eq!(
        conflito(exemplo::carregar(&b, &eu, agora()).await),
        "exemplo.ja_carregado"
    );
    assert_eq!(
        um(&b, "SELECT count(*) FROM pessoa WHERE exemplo = 1").await,
        5
    );
}

#[tokio::test]
async fn carregar_sem_usuario_e_sem_permissao() {
    let b = banco().await;
    assert!(matches!(
        exemplo::carregar(&b, &Autor::sistema(), agora()).await,
        Err(Erro::SemPermissao)
    ));
}

#[tokio::test]
async fn sem_funil_ativo_o_da_semente_volta_por_nome() {
    let b = banco().await;
    let eu = admin(&b).await;
    // a tela nao deixa arquivar o ultimo funil; sem funil ativo so' por banco de fora (restaurado, editado)
    sqlx::query("UPDATE funil SET arquivado_em = '2026-01-01T00:00:00Z'")
        .execute(b.pool())
        .await
        .unwrap();
    assert!(funil::funis(&b, false).await.unwrap().is_empty());
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    assert_eq!(
        um(&b, "SELECT count(*) FROM negocio n JOIN etapa e ON e.id = n.etapa_id JOIN funil f ON f.id = e.funil_id
                WHERE n.exemplo = 1 AND (f.arquivado_em IS NOT NULL OR e.arquivada_em IS NOT NULL)").await,
        0,
        "negocio de exemplo so' em funil e etapa ativos"
    );
    assert_eq!(
        um(&b, "SELECT count(*) FROM funil WHERE arquivado_em IS NULL").await,
        1
    );
}

#[tokio::test]
async fn com_funil_ativo_nao_cria_outro() {
    let b = banco().await;
    let eu = admin(&b).await;
    let antes = um(&b, "SELECT count(*) FROM funil").await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    assert_eq!(um(&b, "SELECT count(*) FROM funil").await, antes);
}

// ------------------------------------------------------------------ remover

#[tokio::test]
async fn remover_tira_so_o_exemplo_e_o_real_fica() {
    let b = banco().await;
    let eu = admin(&b).await;
    let ana = real(&b, "Ana Real").await;
    let s = exemplo::carregar(&b, &eu, agora()).await.unwrap();
    exemplo::remover(&b, &tudo(&s), &eu, agora()).await.unwrap();
    assert_eq!(
        um(
            &b,
            "SELECT count(*) FROM pessoa WHERE exemplo = 1 AND excluido_em IS NULL"
        )
        .await
            + um(
                &b,
                "SELECT count(*) FROM negocio WHERE exemplo = 1 AND excluido_em IS NULL"
            )
            .await
            + um(
                &b,
                "SELECT count(*) FROM tarefa WHERE exemplo = 1 AND excluido_em IS NULL"
            )
            .await,
        0
    );
    let viva: Option<String> = sqlx::query_scalar("SELECT excluido_em FROM pessoa WHERE id = ?")
        .bind(ana)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert!(viva.is_none(), "a ficha real nao sai");
    let s = exemplo::situacao(&b).await.unwrap();
    assert_eq!((s.pessoas, s.negocios, s.tarefas), (0, 0, 0));
    assert_eq!(
        um(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'exemplos.removidos'"
        )
        .await,
        1
    );
    // depois de remover, pode carregar de novo
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
}

#[tokio::test]
async fn remover_com_a_contagem_velha_e_conflito_e_nada_sai() {
    let b = banco().await;
    let eu = admin(&b).await;
    let s = exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let mut velho = tudo(&s);
    velho.tarefas -= 1;
    assert_eq!(
        conflito(exemplo::remover(&b, &velho, &eu, agora()).await),
        "exemplo.mudou"
    );
    let mut velho = tudo(&s);
    velho.negocios += 1;
    assert_eq!(
        conflito(exemplo::remover(&b, &velho, &eu, agora()).await),
        "exemplo.mudou"
    );
    let mut velho = tudo(&s);
    velho.pessoas -= 1;
    assert_eq!(
        conflito(exemplo::remover(&b, &velho, &eu, agora()).await),
        "exemplo.mudou"
    );
    assert_eq!(pessoas_de_exemplo(&b).await.len(), 5);
}

#[tokio::test]
async fn remover_sem_exemplo_nao_registra_nada() {
    let b = banco().await;
    let eu = admin(&b).await;
    exemplo::remover(&b, &RemoverExemplos::default(), &eu, agora())
        .await
        .unwrap();
    assert_eq!(
        um(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'exemplos.removidos'"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn ficha_de_exemplo_mexida_aparece_na_previa() {
    let b = banco().await;
    let eu = admin(&b).await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let ids = pessoas_de_exemplo(&b).await;
    pessoa::nota(&b, ids[1], "liguei", &eu).await.unwrap();
    let s = exemplo::situacao(&b).await.unwrap();
    let nome: String = sqlx::query_scalar("SELECT nome FROM pessoa WHERE id = ?")
        .bind(ids[1])
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(s.mexidos, vec![nome]);
    // mexida, sai igual
    exemplo::remover(&b, &tudo(&s), &eu, agora()).await.unwrap();
    assert!(pessoas_de_exemplo(&b).await.is_empty());
}

#[tokio::test]
async fn negocio_de_exemplo_mexido_aparece_na_previa() {
    let b = banco().await;
    let eu = admin(&b).await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let (id, rev, titulo): (i64, i64, String) = sqlx::query_as(
        "SELECT id, rev, titulo FROM negocio WHERE exemplo = 1 AND estado = 'aberto' ORDER BY id LIMIT 1",
    )
    .fetch_one(b.pool())
    .await
    .unwrap();
    negocio::ganhar(&b, id, rev, &eu).await.unwrap();
    let s = exemplo::situacao(&b).await.unwrap();
    assert!(s.mexidos.contains(&titulo), "{:?}", s.mexidos);
}

// ------------------------------------------------------------------ heranca

#[tokio::test]
async fn o_que_nasce_na_ficha_de_exemplo_herda_a_marca() {
    let b = banco().await;
    let eu = admin(&b).await;
    let ana = real(&b, "Ana Real").await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let ex = pessoas_de_exemplo(&b).await[0];
    let novo = |pessoa_id| NovoNegocio {
        pessoa_id,
        titulo: "Venda nova".into(),
        ..Default::default()
    };
    let n_ex = negocio::criar(&b, &novo(ex), &eu).await.unwrap().id;
    let n_real = negocio::criar(&b, &novo(ana), &eu).await.unwrap().id;
    let tarefa = |pessoa_id, negocio_id| NovaTarefa {
        titulo: "Ligar".into(),
        tipo: TipoTarefa::Ligacao,
        dia: tempo::agora().date().to_string(),
        hora: String::new(),
        pessoa_id,
        negocio_id,
        responsavel_id: None,
        chave_pedido: String::new(),
    };
    let a = Alcance::usuario(eu.usuario_id.unwrap(), true);
    let t_ficha = tarefa::criar(&b, &tarefa(Some(ex), None), &a)
        .await
        .unwrap()
        .id;
    let t_negocio = tarefa::criar(&b, &tarefa(None, Some(n_ex)), &a)
        .await
        .unwrap()
        .id;
    let t_real = tarefa::criar(&b, &tarefa(Some(ana), Some(n_real)), &a)
        .await
        .unwrap()
        .id;
    let t_solta = tarefa::criar(&b, &tarefa(None, None), &a).await.unwrap().id;
    let marca = |tabela: &'static str, id: i64| {
        let b = b.clone();
        async move {
            let sql = format!("SELECT exemplo FROM {tabela} WHERE id = ?");
            sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql))
                .bind(id)
                .fetch_one(b.pool())
                .await
                .unwrap()
        }
    };
    assert_eq!(marca("negocio", n_ex).await, 1);
    assert_eq!(marca("negocio", n_real).await, 0);
    assert_eq!(marca("tarefa", t_ficha).await, 1);
    assert_eq!(marca("tarefa", t_negocio).await, 1);
    assert_eq!(marca("tarefa", t_real).await, 0);
    assert_eq!(marca("tarefa", t_solta).await, 0);
    // a contagem da previa inclui o herdado, e o remover leva junto
    let s = exemplo::situacao(&b).await.unwrap();
    assert_eq!((s.negocios, s.tarefas), (5, 5));
    exemplo::remover(&b, &tudo(&s), &eu, agora()).await.unwrap();
    assert_eq!(
        um(&b, "SELECT count(*) FROM tarefa WHERE excluido_em IS NULL").await,
        2,
        "a tarefa real e a solta ficam"
    );
}

/// Catraca: todo INSERT de negocio e de tarefa grava a marca (herdada ou do exemplo).
#[test]
fn todo_insert_de_negocio_e_tarefa_grava_a_marca() {
    fn fontes(dir: &Path, v: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                fontes(&p, v);
            } else if p.extension().is_some_and(|x| x == "rs") {
                v.push(p);
            }
        }
    }
    let mut arquivos = Vec::new();
    fontes(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut arquivos,
    );
    let mut achados = 0;
    let mut faltam = Vec::new();
    for arq in arquivos {
        let texto = std::fs::read_to_string(&arq).unwrap();
        for tabela in ["negocio", "tarefa"] {
            let inicio = format!("INSERT INTO {tabela} (");
            for (i, _) in texto.match_indices(&inicio) {
                let resto = &texto[i..];
                let fim = resto.find(')').unwrap_or(resto.len());
                achados += 1;
                if !resto[..fim].contains("exemplo") {
                    faltam.push(format!(
                        "{}: {}",
                        arq.display(),
                        resto.lines().next().unwrap_or("")
                    ));
                }
            }
        }
    }
    assert!(achados >= 5, "a catraca nao achou os INSERTs: {achados}");
    assert!(
        faltam.is_empty(),
        "INSERT sem a marca de exemplo: {faltam:#?}"
    );
}

// ------------------------------------------------------------------ guardas

#[tokio::test]
async fn mescla_entre_exemplo_e_real_e_recusada() {
    let b = banco().await;
    let eu = admin(&b).await;
    let ana = real(&b, "Ana Real").await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let ex = pessoas_de_exemplo(&b).await[0];
    for (ficou, saiu) in [(ana, ex), (ex, ana)] {
        let pedido = PedidoMescla {
            ficou_id: ficou,
            saiu_id: saiu,
            escolhas: Vec::new(),
            hash: String::new(),
        };
        let plano = mescla::planejar(&b, &pedido).await.unwrap();
        assert_eq!(plano.bloqueio.as_deref(), Some("mescla.exemplo"));
        let pedido = PedidoMescla {
            hash: plano.hash,
            ..pedido
        };
        assert_eq!(
            conflito(mescla::mesclar(&b, &pedido, &eu, agora()).await),
            "mescla.exemplo"
        );
    }
}

#[tokio::test]
async fn mescla_entre_dois_exemplos_segue() {
    let b = banco().await;
    let eu = admin(&b).await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let ids: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM pessoa WHERE exemplo = 1 AND tipo = 'pf' ORDER BY id")
            .fetch_all(b.pool())
            .await
            .unwrap();
    let pedido = PedidoMescla {
        ficou_id: ids[0],
        saiu_id: ids[1],
        escolhas: Vec::new(),
        hash: String::new(),
    };
    let plano = mescla::planejar(&b, &pedido).await.unwrap();
    assert_eq!(plano.bloqueio, None);
}

async fn entrada_nova(b: &Banco) -> (i64, i64) {
    let c = entrada::criar_origem(
        b,
        &NovaOrigem {
            tipo: TipoOrigem::Webhook,
            nome: "Site".into(),
            pede_marketing: false,
            sites: Vec::new(),
        },
        &Autor::sistema(),
        agora(),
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
        agora(),
    )
    .await
    .unwrap();
    let e = Envio {
        nome: "Helena Prado".into(),
        email: "helena@empresa.com.br".into(),
        ..Default::default()
    };
    let r = entrada::receber(b, o.id, "", &e, agora()).await.unwrap();
    (r.id, entrada::por_id(b, r.id).await.unwrap().rev)
}

#[tokio::test]
async fn juntar_entrada_a_ficha_de_exemplo_e_recusado() {
    let b = banco().await;
    let eu = admin(&b).await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let ex = pessoas_de_exemplo(&b).await[0];
    let (id, rev) = entrada_nova(&b).await;
    let j = Juntar {
        rev,
        pessoa_id: ex,
        abrir_negocio: false,
    };
    assert_eq!(
        conflito(entrada::juntar(&b, id, &j, &eu).await),
        "entrada.ficha_exemplo"
    );
    let ana = real(&b, "Ana Real").await;
    let j = Juntar {
        rev,
        pessoa_id: ana,
        abrir_negocio: false,
    };
    entrada::juntar(&b, id, &j, &eu).await.unwrap();
}

// ------------------------------------------------------------------ o que nao conta

#[tokio::test]
async fn planilha_exportada_nao_leva_exemplo() {
    let b = banco().await;
    let eu = admin(&b).await;
    real(&b, "Ana Real").await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let csv = importacao::exportar(&b, &eu, agora()).await.unwrap();
    assert_eq!(csv.lines().count(), 2, "cabecalho + a ficha real: {csv}");
    assert!(csv.contains("Ana Real"));
}

#[tokio::test]
async fn primeiros_passos_nao_contam_exemplo() {
    let b = banco().await;
    let eu = admin(&b).await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let p = passos::situacao(&b).await.unwrap();
    assert!(!p.pessoas && !p.negocios, "{p:?}");
    assert_eq!(p.exemplos, 5);
    let ana = real(&b, "Ana Real").await;
    negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: ana,
            titulo: "Venda".into(),
            ..Default::default()
        },
        &eu,
    )
    .await
    .unwrap();
    let p = passos::situacao(&b).await.unwrap();
    assert!(p.pessoas && p.negocios, "{p:?}");
    assert_eq!(p.exemplos, 5, "a ficha real nao entra na conta de exemplos");
}

#[tokio::test]
async fn foto_diaria_nao_conta_exemplo() {
    let b = banco().await;
    let eu = admin(&b).await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    painel::fotografar(&b, agora()).await.unwrap();
    assert_eq!(
        um(&b, "SELECT COALESCE(SUM(abertos), 0) FROM painel_dia").await,
        0
    );
}

#[tokio::test]
async fn aviso_para_outro_sistema_nao_sai_de_exemplo() {
    let b = banco().await;
    let eu = admin(&b).await;
    let d = saida::criar(
        &b,
        &NovoDestino {
            nome: "ERP".into(),
            url: "https://erp.exemplo.com.br/avisos".into(),
            eventos: vec!["negocio.ganho".into(), "pessoa.estagio".into()],
            com_contato: false,
            rede_interna: false,
        },
        &Autor::sistema(),
        agora(),
    )
    .await
    .unwrap()
    .destino;
    saida::alterar(
        &b,
        d.id,
        &AlteraDestino {
            nome: d.nome.clone(),
            url: d.url.clone(),
            eventos: d.eventos.clone(),
            com_contato: false,
            rede_interna: false,
            ativo: true,
            rev: d.rev,
        },
        &Autor::sistema(),
        agora(),
    )
    .await
    .unwrap();
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let (id, rev): (i64, i64) = sqlx::query_as(
        "SELECT id, rev FROM negocio WHERE exemplo = 1 AND estado = 'aberto' ORDER BY id LIMIT 1",
    )
    .fetch_one(b.pool())
    .await
    .unwrap();
    negocio::ganhar(&b, id, rev, &eu).await.unwrap();
    assert!(
        um(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'pessoa.estagio' AND alvo = ''"
        )
        .await
            >= 1,
        "o ganho mudou o estagio da ficha de exemplo (evento so' da ficha)"
    );
    assert_eq!(
        saida::enfileirar(&b, agora()).await.unwrap(),
        0,
        "ganho e estagio de exemplo nao saem"
    );
    let antes = um(&b, "SELECT MAX(id) FROM evento").await;
    let ana = real(&b, "Ana Real").await;
    let g = negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: ana,
            titulo: "Venda".into(),
            ..Default::default()
        },
        &eu,
    )
    .await
    .unwrap();
    negocio::ganhar(&b, g.id, g.rev, &eu).await.unwrap();
    let reais = um(
        &b,
        &format!(
            "SELECT count(*) FROM evento WHERE id > {antes} AND tipo IN ('negocio.ganho', 'pessoa.estagio')"
        ),
    )
    .await;
    assert!(reais >= 2, "ganho e estagio da ficha real: {reais}");
    assert_eq!(
        saida::enfileirar(&b, agora()).await.unwrap() as i64,
        reais,
        "o real sai inteiro"
    );
    let r = sqlx::query("SELECT ultimo_evento FROM saida_destino WHERE id = ?")
        .bind(d.id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    let cursor: i64 = r.get(0);
    assert_eq!(
        cursor,
        um(&b, "SELECT MAX(id) FROM evento").await,
        "o cursor anda igual"
    );
}

// ------------------------------------------------------------------ a marca nas leituras

#[tokio::test]
async fn leituras_trazem_a_marca_para_o_selo() {
    use crm360_core::busca::{self, Fontes};
    use crm360_core::pessoa::Visao;
    use crm360_tipos::negocio::{BuscaNegocios, BuscaQuadro};
    let b = banco().await;
    let eu = admin(&b).await;
    let ana = real(&b, "Ana Real").await;
    let nr = negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: ana,
            titulo: "Consultoria real".into(),
            ..Default::default()
        },
        &eu,
    )
    .await
    .unwrap()
    .id;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let ex = pessoas_de_exemplo(&b).await[0];
    let visao = Visao { ver_pii: true };
    assert!(
        pessoa::ficha(&b, ex, visao, agora())
            .await
            .unwrap()
            .pessoa
            .exemplo
    );
    assert!(
        !pessoa::ficha(&b, ana, visao, agora())
            .await
            .unwrap()
            .pessoa
            .exemplo
    );

    let q = funil::quadro(&b, None, &BuscaQuadro::default(), agora())
        .await
        .unwrap();
    let cartoes: Vec<(i64, bool)> = q
        .colunas
        .iter()
        .flat_map(|c| c.cartoes.iter().map(|k| (k.id, k.exemplo)))
        .collect();
    assert_eq!(cartoes.iter().filter(|(_, e)| *e).count(), 2, "{cartoes:?}");
    assert!(cartoes.contains(&(nr, false)));

    let l = negocio::listar(&b, &BuscaNegocios::default(), agora())
        .await
        .unwrap();
    assert_eq!(l.itens.iter().filter(|n| n.exemplo).count(), 4);
    assert!(l.itens.iter().any(|n| n.id == nr && !n.exemplo));
    let ne: i64 =
        sqlx::query_scalar("SELECT id FROM negocio WHERE exemplo = 1 ORDER BY id LIMIT 1")
            .fetch_one(b.pool())
            .await
            .unwrap();
    assert!(negocio::por_id(&b, ne, agora()).await.unwrap().exemplo);
    assert!(!negocio::por_id(&b, nr, agora()).await.unwrap().exemplo);

    let te: i64 = sqlx::query_scalar("SELECT id FROM tarefa WHERE exemplo = 1 ORDER BY id LIMIT 1")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert!(tarefa::por_id(&b, te, agora()).await.unwrap().exemplo);

    let todas = Fontes {
        pessoas: true,
        negocios: true,
        tarefas: true,
    };
    let r = busca::buscar(&b, "consultoria", todas).await.unwrap();
    let negs = r.negocios.unwrap().itens;
    assert_eq!(
        negs.iter()
            .map(|n| (n.id == nr, n.exemplo))
            .collect::<Vec<_>>()
            .len(),
        2
    );
    assert!(negs.iter().any(|n| n.id == nr && !n.exemplo));
    assert!(negs.iter().any(|n| n.id != nr && n.exemplo));
    let r = busca::buscar(&b, "mariana", todas).await.unwrap();
    assert!(r.pessoas.unwrap().itens.iter().all(|p| p.exemplo));
    let r = busca::buscar(&b, "confirmar a reuniao", todas)
        .await
        .unwrap();
    let ts = r.tarefas.unwrap().itens;
    assert_eq!(ts.len(), 1);
    assert!(ts[0].exemplo);
}

#[tokio::test]
async fn tarefa_do_lote_na_ficha_de_exemplo_herda_a_marca() {
    use crm360_core::lote::{self, Quem};
    use crm360_core::pessoa::Visao;
    use crm360_core::segmento;
    use crm360_tipos::lote::{AcaoLote, PedidoLote, TipoAcaoLote};
    use crm360_tipos::pessoa::BuscaPessoas;
    let b = banco().await;
    let eu = admin(&b).await;
    let u = eu.usuario_id.unwrap();
    real(&b, "Ana Real").await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let q = Quem {
        leitor: segmento::Quem {
            usuario_id: Some(u),
            visao: Visao { ver_pii: true },
            de_todos: false,
        },
        alcance: Alcance::usuario(u, true),
    };
    let acao = AcaoLote {
        acao: TipoAcaoLote::Tarefa,
        titulo: "Ligar".into(),
        tipo_tarefa: Some(TipoTarefa::Ligacao),
        dia: (tempo::data_local(agora(), b.fuso()) + Duration::days(2)).to_string(),
        ..Default::default()
    };
    let busca = BuscaPessoas::default();
    let total = lote::previa(&b, &busca, &q, agora()).await.unwrap().total;
    assert_eq!(total, 6);
    lote::aplicar(
        &b,
        &PedidoLote {
            busca,
            acao,
            total,
            chave_pedido: String::new(),
        },
        &q,
        agora(),
    )
    .await
    .unwrap();
    let marcas: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT p.exemplo, t.exemplo FROM tarefa t JOIN pessoa p ON p.id = t.pessoa_id WHERE t.titulo = 'Ligar'",
    )
    .fetch_all(b.pool())
    .await
    .unwrap();
    assert_eq!(marcas.len(), 6);
    assert!(marcas.iter().all(|(p, t)| p == t), "{marcas:?}");
}

#[tokio::test]
async fn tarefa_de_exemplo_feita_aparece_na_previa() {
    use crm360_tipos::tarefa::Concluir;
    let b = banco().await;
    let eu = admin(&b).await;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    let (id, rev, titulo): (i64, i64, String) = sqlx::query_as(
        "SELECT id, rev, titulo FROM tarefa WHERE exemplo = 1 AND pessoa_id = (SELECT max(id) FROM pessoa)",
    )
    .fetch_one(b.pool())
    .await
    .unwrap();
    tarefa::concluir(
        &b,
        id,
        &Concluir {
            rev,
            resultado: "feito".into(),
        },
        &Alcance::usuario(eu.usuario_id.unwrap(), true),
    )
    .await
    .unwrap();
    let s = exemplo::situacao(&b).await.unwrap();
    assert!(s.mexidos.contains(&titulo), "{:?}", s.mexidos);
}

#[tokio::test]
async fn hoje_traz_a_marca_nos_negocios_e_nas_pessoas() {
    use crm360_tipos::tarefa::BuscaHoje;
    let b = banco().await;
    let eu = admin(&b).await;
    let ana = real(&b, "Ana Real").await;
    let bia = real(&b, "Bia Real").await;
    let nr = negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: ana,
            titulo: "Consultoria real".into(),
            ..Default::default()
        },
        &eu,
    )
    .await
    .unwrap()
    .id;
    exemplo::carregar(&b, &eu, agora()).await.unwrap();
    // abrir negocio leva a ficha para "em negociacao": o negocio novo vai na 1a ficha de exemplo, e a 4a (interessada,
    // sem tarefa nem negocio) fica para o bloco dos interessados
    let exemplos = pessoas_de_exemplo(&b).await;
    let quarta = exemplos[3];
    let ne = negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: exemplos[0],
            titulo: "Negocio novo no exemplo".into(),
            ..Default::default()
        },
        &eu,
    )
    .await
    .unwrap()
    .id;
    let h = tarefa::hoje(&b, &BuscaHoje::default(), agora())
        .await
        .unwrap();
    let sem: Vec<(i64, bool)> = h
        .negocios_sem_tarefa
        .itens
        .iter()
        .map(|n| (n.id, n.exemplo))
        .collect();
    assert!(sem.contains(&(nr, false)), "{sem:?}");
    assert!(sem.contains(&(ne, true)), "{sem:?}");
    let pessoas: Vec<(i64, bool)> = h
        .interessados_novos
        .itens
        .iter()
        .map(|p| (p.id, p.exemplo))
        .collect();
    assert!(pessoas.contains(&(bia, false)), "{pessoas:?}");
    assert!(pessoas.contains(&(quarta, true)), "{pessoas:?}");
    let tarefas: Vec<bool> = h
        .atrasadas
        .itens
        .iter()
        .chain(&h.para_hoje.itens)
        .chain(&h.proximas.itens)
        .map(|t| t.exemplo)
        .collect();
    assert_eq!(tarefas, [true, true, true]);
}
