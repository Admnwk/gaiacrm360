// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O fuso horario da organizacao, que o administrador escolhe.

use axum::extract::State;
use axum::Json;
use crm360_core::fuso;
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::fuso::FusoDaOrganizacao;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::erro::{CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new().routes(routes!(ler_fuso, salvar_fuso))
}

/// O fuso da organizacao (-180, o de Brasilia, se ninguem mudou).
#[utoipa::path(get, path = "/fuso", tag = "sistema",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = FusoDaOrganizacao), (status = 409, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn ler_fuso(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<FusoDaOrganizacao>> {
    s.exigir(Permissao::UsuarioGerir)?;
    Ok(Json(fuso::ler(&e.banco).await?))
}

/// Muda o fuso da organizacao. Vale na hora, para todos; o que esta' gravado nao muda.
#[utoipa::path(put, path = "/fuso", tag = "sistema", request_body = FusoDaOrganizacao,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = FusoDaOrganizacao), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn salvar_fuso(
    State(e): State<Estado>,
    Logado(s): Logado,
    CorpoInteiro(f): CorpoInteiro<FusoDaOrganizacao>,
) -> Res<Json<FusoDaOrganizacao>> {
    s.exigir(Permissao::UsuarioGerir)?;
    Ok(Json(fuso::salvar(&e.banco, f, &s.autor()).await?))
}
