// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tarefas, a tela "Hoje" e reprogramar em lote.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::{mascara, tarefa, tempo};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::pessoa::{Gravado, Revisao};
use crm360_tipos::tarefa::{
    AlteraTarefa, BuscaHoje, Concluir, Contagem, Hoje, Lote, NovaTarefa, Reprogramar, Tarefa,
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::Consulta;
use crate::caminho::Caminho;
use crate::erro::{Corpo, CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(tela_hoje))
        .routes(routes!(contagem_de_tarefas))
        .routes(routes!(criar_tarefa))
        .routes(routes!(reprogramar_tarefas))
        .routes(routes!(uma_tarefa, alterar_tarefa, excluir_tarefa))
        .routes(routes!(concluir_tarefa))
        .routes(routes!(reabrir_tarefa))
        .routes(routes!(tarefas_da_pessoa))
        .routes(routes!(tarefas_do_negocio))
}

/// A tela "Hoje": atrasadas, de hoje, dos proximos 7 dias, feitas hoje, negocios parados e sem proxima tarefa e
/// interessados novos. Sem `responsavel_id`, de todos.
#[utoipa::path(get, path = "/hoje", tag = "tarefas", params(BuscaHoje),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Hoje), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn tela_hoje(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(b): Consulta<BuscaHoje>,
) -> Res<Json<Hoje>> {
    s.exigir(Permissao::PessoaLer)?;
    let mut h = tarefa::hoje(&e.banco, &b, tempo::agora()).await?;
    if !s.visao().ver_pii {
        mascara::hoje(&mut h);
    }
    Ok(Json(h))
}

/// As tarefas abertas de quem pede que ja' venceram ou vencem hoje (o numero do menu).
#[utoipa::path(get, path = "/tarefas/contagem", tag = "tarefas",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Contagem), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn contagem_de_tarefas(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Contagem>> {
    s.exigir(Permissao::PessoaLer)?;
    Ok(Json(
        tarefa::contagem(&e.banco, s.eu.id, tempo::agora()).await?,
    ))
}

/// Agenda uma tarefa. Sem responsavel, e' de quem cria; para outro, so' com `tarefa_de_todos`.
#[utoipa::path(post, path = "/tarefas", tag = "tarefas", request_body = NovaTarefa,
    security(("cookie" = []), ("token" = [])),
    responses((status = 409, body = Envelope), (status = 201, body = Gravado), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_tarefa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(n): Corpo<NovaTarefa>,
) -> Res<(StatusCode, Json<Gravado>)> {
    s.exigir(Permissao::TarefaEscrever)?;
    let g = tarefa::criar(&e.banco, &n, &s.alcance()).await?;
    Ok((StatusCode::CREATED, Json(g)))
}

/// Leva as tarefas abertas para outro dia (de hoje em diante), mantendo a hora. Tudo ou nada.
#[utoipa::path(post, path = "/tarefas/reprogramar", tag = "tarefas", request_body = Reprogramar,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Lote), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn reprogramar_tarefas(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(r): Corpo<Reprogramar>,
) -> Res<Json<Lote>> {
    s.exigir(Permissao::TarefaEscrever)?;
    Ok(Json(
        tarefa::reprogramar(&e.banco, &r, &s.alcance(), tempo::agora()).await?,
    ))
}

/// A tarefa.
#[utoipa::path(get, path = "/tarefas/{id}", tag = "tarefas", params(("id" = i64, Path, description = "Id da tarefa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Tarefa), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn uma_tarefa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Tarefa>> {
    s.exigir(Permissao::PessoaLer)?;
    let mut t = tarefa::por_id(&e.banco, id, tempo::agora()).await?;
    if !s.visao().ver_pii {
        mascara::tarefa(&mut t);
    }
    Ok(Json(t))
}

fn tarefas_para(s: &crm360_core::sessao::Sessao, mut v: Vec<Tarefa>) -> Vec<Tarefa> {
    if !s.visao().ver_pii {
        v.iter_mut().for_each(mascara::tarefa);
    }
    v
}

/// Muda titulo, tipo, dia, hora e responsavel da tarefa aberta.
#[utoipa::path(put, path = "/tarefas/{id}", tag = "tarefas", request_body = AlteraTarefa,
    params(("id" = i64, Path, description = "Id da tarefa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Gravado), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_tarefa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(a): CorpoInteiro<AlteraTarefa>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::TarefaEscrever)?;
    Ok(Json(
        tarefa::alterar(&e.banco, id, &a, &s.alcance(), tempo::agora()).await?,
    ))
}

/// Exclui a tarefa (exclusao logica: a historia fica na linha do tempo).
#[utoipa::path(delete, path = "/tarefas/{id}", tag = "tarefas",
    params(("id" = i64, Path, description = "Id da tarefa"), Revisao),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn excluir_tarefa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(r): Consulta<Revisao>,
) -> Res<StatusCode> {
    s.exigir(Permissao::TarefaEscrever)?;
    tarefa::excluir(&e.banco, id, r.rev, &s.alcance()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Conclui a tarefa, com o que aconteceu. Ja' feita = 409 `tarefa.feita`.
#[utoipa::path(post, path = "/tarefas/{id}/concluir", tag = "tarefas", request_body = Concluir,
    params(("id" = i64, Path, description = "Id da tarefa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Gravado), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn concluir_tarefa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(c): Corpo<Concluir>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::TarefaEscrever)?;
    Ok(Json(
        tarefa::concluir(&e.banco, id, &c, &s.alcance()).await?,
    ))
}

/// Desfaz a conclusao.
#[utoipa::path(post, path = "/tarefas/{id}/reabrir", tag = "tarefas", request_body = Revisao,
    params(("id" = i64, Path, description = "Id da tarefa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Gravado), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn reabrir_tarefa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(r): Corpo<Revisao>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::TarefaEscrever)?;
    Ok(Json(
        tarefa::reabrir(&e.banco, id, r.rev, &s.alcance()).await?,
    ))
}

/// As tarefas da pessoa: as abertas primeiro, pelo dia; depois as feitas.
#[utoipa::path(get, path = "/pessoas/{id}/tarefas", tag = "tarefas",
    params(("id" = i64, Path, description = "Id da pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Tarefa>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn tarefas_da_pessoa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Vec<Tarefa>>> {
    s.exigir(Permissao::PessoaLer)?;
    let v = tarefa::da_pessoa(&e.banco, id, tempo::agora()).await?;
    Ok(Json(tarefas_para(&s, v)))
}

/// As tarefas do negocio: as abertas primeiro, pelo dia; depois as feitas.
#[utoipa::path(get, path = "/negocios/{id}/tarefas", tag = "tarefas",
    params(("id" = i64, Path, description = "Id do negocio")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Tarefa>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn tarefas_do_negocio(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Vec<Tarefa>>> {
    s.exigir(Permissao::NegocioLer)?;
    let v = tarefa::do_negocio(&e.banco, id, tempo::agora()).await?;
    Ok(Json(tarefas_para(&s, v)))
}
