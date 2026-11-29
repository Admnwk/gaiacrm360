// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os primeiros passos de quem configura o sistema.

use axum::extract::State;
use axum::Json;
use crm360_core::passos;
use crm360_tipos::acesso::{Permissao, PrimeirosPassos};
use crm360_tipos::erro::Envelope;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::erro::Res;
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new().routes(routes!(primeiros_passos))
}

/// O que ja' foi feito dos primeiros passos (equipe, pessoas, negocios), tirado do banco. So' para quem gere usuarios.
#[utoipa::path(get, path = "/primeiros-passos", tag = "usuarios",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = PrimeirosPassos), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn primeiros_passos(
    State(e): State<Estado>,
    Logado(s): Logado,
) -> Res<Json<PrimeirosPassos>> {
    s.exigir(Permissao::UsuarioGerir)?;
    Ok(Json(passos::situacao(&e.banco).await?))
}
