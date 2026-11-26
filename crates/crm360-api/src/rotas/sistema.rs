// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Saude e catalogo de mensagens (sem sessao).

use std::collections::BTreeMap;

use axum::Json;
use crm360_core::mensagens::{codigos, texto, Idioma};
use serde::Serialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(saude))
        .routes(routes!(mensagens))
}

/// O servidor esta no ar.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub(crate) struct Saude {
    /// Sempre `true`.
    ok: bool,
    /// A versao do servidor.
    versao: &'static str,
}

/// O servidor responde.
#[utoipa::path(get, path = "/saude", tag = "sistema", responses((status = 200, body = Saude)))]
async fn saude() -> Json<Saude> {
    Json(Saude {
        ok: true,
        versao: env!("CARGO_PKG_VERSION"),
    })
}

/// O catalogo de mensagens (codigo -> texto), para a interface mostrar o texto dos eventos e dos erros.
#[utoipa::path(get, path = "/mensagens", tag = "sistema",
    responses((status = 200, body = BTreeMap<String, String>)))]
async fn mensagens() -> Json<BTreeMap<String, String>> {
    Json(
        codigos()
            .map(|c| (c.to_string(), texto(c, Idioma::PtBr).to_string()))
            .collect(),
    )
}
