// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A trilha de auditoria e quem viu dado pessoal sem mascara (administrador e gestor).

use axum::extract::State;
use axum::Json;
use crm360_core::{evento, visto};
use crm360_tipos::acesso::{BuscaTrilha, BuscaVistos, Permissao, Vistos};
use crm360_tipos::erro::Envelope;
use crm360_tipos::pessoa::{Evento, Pagina};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::Consulta;
use crate::erro::Res;
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(trilha))
        .routes(routes!(vistos))
}

/// Todos os eventos, do mais novo para o mais antigo: acessos, mudancas de usuario e de fichas.
#[utoipa::path(get, path = "/trilha", tag = "trilha", params(BuscaTrilha),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Pagina<Evento>), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn trilha(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(b): Consulta<BuscaTrilha>,
) -> Res<Json<Pagina<Evento>>> {
    s.exigir(Permissao::TrilhaLer)?;
    Ok(Json(evento::trilha(&e.banco, &b).await?))
}

/// Quem abriu ficha e lista de pessoas com o dado pessoal sem mascara, por usuario e dia, do dia mais novo para o
/// mais antigo (ate' 500 linhas de cada; `cortado` pede filtro mais estreito). Guarda de um ano.
#[utoipa::path(get, path = "/trilha/vistos", tag = "trilha", params(BuscaVistos),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vistos), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn vistos(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(b): Consulta<BuscaVistos>,
) -> Res<Json<Vistos>> {
    s.exigir(Permissao::TrilhaLer)?;
    Ok(Json(visto::relatorio(&e.banco, &b).await?))
}
