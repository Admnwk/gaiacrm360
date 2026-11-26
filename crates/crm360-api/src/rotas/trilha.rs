// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A trilha de auditoria (administrador e gestor).

use axum::extract::State;
use axum::Json;
use crm360_core::evento;
use crm360_tipos::acesso::{BuscaTrilha, Permissao};
use crm360_tipos::erro::Envelope;
use crm360_tipos::pessoa::{Evento, Pagina};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::Consulta;
use crate::erro::Res;
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new().routes(routes!(trilha))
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
