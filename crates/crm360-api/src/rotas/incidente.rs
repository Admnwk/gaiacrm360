// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Livro de incidentes de seguranca: registrar, acrescentar os passos, ver os prazos e montar os 12 itens do
//! comunicado a ANPD; e os dados do controlador que entram nele.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::{incidente, tempo};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::incidente::{
    ConfigIncidente, FormularioAnpd, Incidente, Incidentes, NovoIncidente, NovoPasso,
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::caminho::Caminho;
use crate::erro::{Corpo, CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(listar, registrar))
        .routes(routes!(ler))
        .routes(routes!(acrescentar))
        .routes(routes!(formulario))
        .routes(routes!(ler_controlador, salvar_controlador))
}

/// O livro: todo incidente registrado, os abertos primeiro, com o que falta e o proximo prazo.
#[utoipa::path(get, path = "/incidentes", tag = "incidente",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Incidentes), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Incidentes>> {
    s.exigir(Permissao::IncidenteGerir)?;
    Ok(Json(incidente::listar(&e.banco, tempo::agora()).await?))
}

/// Registra um incidente. Os prazos contam do dia do conhecimento; o pequeno porte e' o declarado agora.
#[utoipa::path(post, path = "/incidentes", tag = "incidente", request_body = NovoIncidente,
    security(("cookie" = []), ("token" = [])),
    responses((status = 409, body = Envelope), (status = 201, body = Incidente), (status = 422, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn registrar(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(n): Corpo<NovoIncidente>,
) -> Res<(StatusCode, Json<Incidente>)> {
    s.exigir(Permissao::IncidenteGerir)?;
    let i = incidente::registrar(&e.banco, &n, &s.autor(), tempo::agora()).await?;
    Ok((StatusCode::CREATED, Json(i)))
}

/// Um incidente, com a historia inteira, os prazos e as pendencias.
#[utoipa::path(get, path = "/incidentes/{id}", tag = "incidente",
    params(("id" = i64, Path, description = "O incidente")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Incidente), (status = 404, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn ler(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Incidente>> {
    s.exigir(Permissao::IncidenteGerir)?;
    Ok(Json(incidente::ler(&e.banco, id).await?))
}

/// Acrescenta um passo (avaliacao, comunicados, declaracao, complemento, nao comunicar, encerrar). Nada se apaga:
/// a avaliacao nova vale e a anterior fica na historia. `rev` velha = conflito (409).
#[utoipa::path(post, path = "/incidentes/{id}/passos", tag = "incidente", request_body = NovoPasso,
    params(("id" = i64, Path, description = "O incidente")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Incidente), (status = 404, body = Envelope), (status = 409, body = Envelope),
        (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn acrescentar(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(n): Corpo<NovoPasso>,
) -> Res<Json<Incidente>> {
    s.exigir(Permissao::IncidenteGerir)?;
    Ok(Json(
        incidente::acrescentar(&e.banco, id, &n, &s.autor(), tempo::agora()).await?,
    ))
}

/// Os 12 itens do comunicado a ANPD, montados do livro, com o que falta. Nao envia nada: o envio e' pelo formulario
/// da ANPD.
#[utoipa::path(get, path = "/incidentes/{id}/formulario", tag = "incidente",
    params(("id" = i64, Path, description = "O incidente")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = FormularioAnpd), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn formulario(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<FormularioAnpd>> {
    s.exigir(Permissao::IncidenteGerir)?;
    Ok(Json(
        incidente::formulario(&e.banco, id, tempo::agora()).await?,
    ))
}

/// Os dados do controlador que entram no comunicado e o calendario dos prazos (feriados locais).
#[utoipa::path(get, path = "/controlador", tag = "incidente",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ConfigIncidente), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn ler_controlador(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<ConfigIncidente>> {
    s.exigir(Permissao::IncidenteGerir)?;
    Ok(Json(incidente::config(&e.banco).await?))
}

/// Grava os dados do controlador e os feriados locais. O pequeno porte vale para os incidentes registrados depois.
#[utoipa::path(put, path = "/controlador", tag = "incidente", request_body = ConfigIncidente,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ConfigIncidente), (status = 409, body = Envelope), (status = 422, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn salvar_controlador(
    State(e): State<Estado>,
    Logado(s): Logado,
    CorpoInteiro(c): CorpoInteiro<ConfigIncidente>,
) -> Res<Json<ConfigIncidente>> {
    s.exigir(Permissao::IncidenteGerir)?;
    Ok(Json(
        incidente::salvar_config(&e.banco, &c, &s.autor()).await?,
    ))
}
