// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que vem no proprio endereco (`/pessoas/{id}`).

use axum::extract::{FromRequestParts, Path};
use axum::http::request::Parts;
use crm360_core::erro::Erro;
use serde::de::DeserializeOwned;

use crate::erro::ErroHttp;

/// Como o `Path` do axum, mas o endereco que nao se le (`/pessoas/abc`) e' o 404 de sempre, no formato dos outros erros: o do
/// axum responde um texto solto, em ingles.
pub(crate) struct Caminho<T>(pub(crate) T);

impl<T, S> FromRequestParts<S> for Caminho<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ErroHttp;

    async fn from_request_parts(parts: &mut Parts, s: &S) -> Result<Self, Self::Rejection> {
        match Path::<T>::from_request_parts(parts, s).await {
            Ok(Path(v)) => Ok(Caminho(v)),
            Err(_) => Err(ErroHttp(Erro::NaoEncontrado)),
        }
    }
}
