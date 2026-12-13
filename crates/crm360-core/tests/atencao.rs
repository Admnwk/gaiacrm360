// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A faixa "Atencao agora" do negocio e da ficha, lida do banco: as tarefas certas, os negocios abertos, o contato
//! real (o da ficha absorvida na mescla tambem) e o que fica de fora.

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::{atencao, funil, pessoa};
use crm360_tipos::atencao::{AvisoAtencao, MotivoAtencao};
use crm360_tipos::pessoa::PessoaEntrada;
use serde_json::{json, Value};
use time::macros::datetime;
use time::OffsetDateTime;

/// Segunda, 30/11/2026, 12:00 em Brasilia.
const AGORA: OffsetDateTime = datetime!(2026-11-30 15:00 UTC);

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

async fn executar(b: &Banco, comando: &str, binds: &[Value]) {
    let mut q = sqlx::query(sqlx::AssertSqlSafe(comando.to_string()));
    for v in binds {
        q = match v {
            Value::Null => q.bind(None::<i64>),
            Value::Number(n) => q.bind(n.as_i64().unwrap()),
            Value::String(s) => q.bind(s.clone()),
            outro => q.bind(outro.to_string()),
        };
    }
    q.execute(b.pool()).await.unwrap();
}

/// Uma pessoa cadastrada em `criado_em`.
async fn pessoa(b: &Banco, nome: &str, criado_em: &str) -> i64 {
    let id = pessoa::salvar(
        b,
        None,
        PessoaEntrada {
            nome: nome.into(),
            ignorar_parecidas: true,
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap()
    .id;
    executar(
        b,
        "UPDATE pessoa SET criado_em = ?1 WHERE id = ?2",
        &[json!(criado_em), json!(id)],
    )
    .await;
    id
}

/// A primeira etapa do funil padrao, com o limite de dias `parado`.
async fn etapa(b: &Banco, parado: i64) -> i64 {
    let id = funil::funis(b, false).await.unwrap()[0].etapas[0].id;
    executar(
        b,
        "UPDATE etapa SET dias_parado = ?1 WHERE id = ?2",
        &[json!(parado), json!(id)],
    )
    .await;
    id
}

/// Um negocio aberto na etapa desde `desde`, com a previsao `previsao`.
async fn negocio(b: &Banco, pessoa_id: i64, etapa_id: i64, desde: &str, previsao: &str) -> i64 {
    executar(
        b,
        "INSERT INTO negocio (pessoa_id, etapa_id, titulo, titulo_busca, valor_centavos, previsao, etapa_desde,
                              criado_em, atualizado_em)
         VALUES (?1, ?2, 'Proposta', 'proposta', 100, ?3, ?4, ?4, ?4)",
        &[json!(pessoa_id), json!(etapa_id), json!(previsao), json!(desde)],
    )
    .await;
    sqlx::query_scalar("SELECT MAX(id) FROM negocio")
        .fetch_one(b.pool())
        .await
        .unwrap()
}

/// Uma tarefa aberta do dia `dia` (sem hora), da pessoa e, se der, do negocio.
async fn tarefa(b: &Banco, pessoa_id: i64, negocio_id: Option<i64>, dia: &str) {
    let ja: Option<i64> = sqlx::query_scalar("SELECT id FROM usuario WHERE login = 'ana'")
        .fetch_optional(b.pool())
        .await
        .unwrap();
    let u = match ja {
        Some(u) => u,
        None => b.criar_usuario_para_teste("ana", true).await.unwrap(),
    };
    executar(
        b,
        "INSERT INTO tarefa (titulo, tipo, dia, pessoa_id, negocio_id, responsavel_id, criado_em, atualizado_em)
         VALUES ('Ligar', 'ligacao', ?1, ?2, ?3, ?4, '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
        &[json!(dia), json!(pessoa_id), json!(negocio_id), json!(u)],
    )
    .await;
}

/// Um contato real (nota) com a pessoa em `em`.
async fn nota(b: &Banco, pessoa_id: i64, em: &str) {
    executar(
        b,
        "INSERT INTO evento (em, tipo, pessoa_id, alvo, alvo_id, dados) VALUES (?1, 'pessoa.nota', ?2, 'pessoa', ?2, '{}')",
        &[json!(em), json!(pessoa_id)],
    )
    .await;
}

fn aviso(
    motivo: MotivoAtencao,
    quantidade: i64,
    dias: Option<i64>,
    negocio_id: Option<i64>,
) -> AvisoAtencao {
    AvisoAtencao {
        motivo,
        quantidade,
        dias,
        negocio_id,
    }
}

#[tokio::test]
async fn o_negocio_junta_as_tarefas_dele_a_previsao_o_parado_e_o_contato() {
    let b = banco().await;
    let p = pessoa(&b, "Clara", "2026-09-01T12:00:00Z").await;
    let e = etapa(&b, 10).await;
    let n = negocio(&b, p, e, "2026-11-15T12:00:00Z", "2026-11-27").await;
    tarefa(&b, p, Some(n), "2026-11-28").await;
    // a tarefa da pessoa sem o negocio nao e' do negocio
    tarefa(&b, p, None, "2026-11-20").await;
    // a de hoje sem hora ainda nao atrasou
    tarefa(&b, p, Some(n), "2026-11-30").await;
    nota(&b, p, "2026-10-20T12:00:00Z").await;

    let a = atencao::do_negocio(&b, n, AGORA).await.unwrap();
    assert_eq!(
        a.avisos,
        vec![
            aviso(MotivoAtencao::TarefaAtrasada, 1, Some(2), None),
            aviso(MotivoAtencao::PrevisaoVencida, 1, Some(3), Some(n)),
            aviso(MotivoAtencao::Parado, 1, Some(15), Some(n)),
            aviso(MotivoAtencao::SemContato, 1, Some(41), None),
        ]
    );
}

#[tokio::test]
async fn a_ficha_conta_todas_as_tarefas_e_so_os_negocios_abertos() {
    let b = banco().await;
    let p = pessoa(&b, "Clara", "2026-11-25T12:00:00Z").await;
    let e = etapa(&b, 10).await;
    let aberto = negocio(&b, p, e, "2026-11-01T12:00:00Z", "2026-11-29").await;
    let ganho = negocio(&b, p, e, "2026-10-01T12:00:00Z", "2026-10-02").await;
    executar(
        &b,
        "UPDATE negocio SET estado = 'ganho', fechado_em = '2026-10-05T12:00:00Z' WHERE id = ?1",
        &[json!(ganho)],
    )
    .await;
    tarefa(&b, p, Some(aberto), "2026-11-28").await;
    tarefa(&b, p, None, "2026-11-20").await;

    let a = atencao::da_pessoa(&b, p, AGORA, true).await.unwrap();
    // cadastrada ha' 5 dias e sem contato: ainda nao pede contato
    assert_eq!(
        a.avisos,
        vec![
            aviso(MotivoAtencao::TarefaAtrasada, 2, Some(10), None),
            aviso(MotivoAtencao::PrevisaoVencida, 1, Some(1), Some(aberto)),
            aviso(MotivoAtencao::Parado, 1, Some(29), Some(aberto)),
        ]
    );

    // quem nao le negocios ve so' as tarefas e o contato
    let a = atencao::da_pessoa(&b, p, AGORA, false).await.unwrap();
    assert_eq!(
        a.avisos,
        vec![aviso(MotivoAtencao::TarefaAtrasada, 2, Some(10), None)]
    );
}

#[tokio::test]
async fn o_negocio_fechado_nao_pede_atencao() {
    let b = banco().await;
    let p = pessoa(&b, "Clara", "2026-01-01T12:00:00Z").await;
    let e = etapa(&b, 10).await;
    let n = negocio(&b, p, e, "2026-10-01T12:00:00Z", "2026-10-02").await;
    tarefa(&b, p, Some(n), "2026-11-01").await;
    executar(
        &b,
        "UPDATE negocio SET estado = 'ganho', fechado_em = '2026-10-05T12:00:00Z' WHERE id = ?1",
        &[json!(n)],
    )
    .await;
    assert!(atencao::do_negocio(&b, n, AGORA)
        .await
        .unwrap()
        .avisos
        .is_empty());
}

#[tokio::test]
async fn nunca_contatada_conta_do_cadastro_e_inativa_nao_pede() {
    let b = banco().await;
    let p = pessoa(&b, "Clara", "2026-10-31T12:00:00Z").await;
    assert_eq!(
        atencao::da_pessoa(&b, p, AGORA, true).await.unwrap().avisos,
        vec![aviso(MotivoAtencao::SemContato, 1, None, None)]
    );
    executar(
        &b,
        "UPDATE pessoa SET criado_em = '2026-11-01T12:00:00Z' WHERE id = ?1",
        &[json!(p)],
    )
    .await;
    assert!(atencao::da_pessoa(&b, p, AGORA, true)
        .await
        .unwrap()
        .avisos
        .is_empty());

    executar(
        &b,
        "UPDATE pessoa SET criado_em = '2026-01-01T12:00:00Z', estagio = 'inativo' WHERE id = ?1",
        &[json!(p)],
    )
    .await;
    assert!(atencao::da_pessoa(&b, p, AGORA, true)
        .await
        .unwrap()
        .avisos
        .is_empty());
}

#[tokio::test]
async fn o_contato_na_ficha_absorvida_conta() {
    let b = banco().await;
    let ficou = pessoa(&b, "Clara", "2026-01-01T12:00:00Z").await;
    let saiu = pessoa(&b, "Clara S.", "2026-01-01T12:00:00Z").await;
    nota(&b, saiu, "2026-11-29T12:00:00Z").await;
    executar(
        &b,
        "INSERT INTO mescla (ficou_id, saiu_id, registro, feita_em) VALUES (?1, ?2, '{}', '2026-11-29T13:00:00Z')",
        &[json!(ficou), json!(saiu)],
    )
    .await;
    assert!(atencao::da_pessoa(&b, ficou, AGORA, true)
        .await
        .unwrap()
        .avisos
        .is_empty());
}

#[tokio::test]
async fn ficha_excluida_nao_existe() {
    let b = banco().await;
    let p = pessoa(&b, "Clara", "2026-01-01T12:00:00Z").await;
    executar(
        &b,
        "UPDATE pessoa SET excluido_em = '2026-11-29T12:00:00Z' WHERE id = ?1",
        &[json!(p)],
    )
    .await;
    assert!(matches!(
        atencao::da_pessoa(&b, p, AGORA, true).await,
        Err(Erro::NaoEncontrado)
    ));
}
