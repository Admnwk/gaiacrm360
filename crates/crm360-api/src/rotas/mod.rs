// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As rotas de `/api/v1`, por assunto, e os leitores que todas usam.

use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use crm360_core::erro::Erro;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::erro::ErroHttp;

pub(crate) mod negocios;
pub(crate) mod pessoas;
pub(crate) mod sessao;
pub(crate) mod sistema;
pub(crate) mod tarefas;
pub(crate) mod trilha;
pub(crate) mod usuarios;

/// Parametros da URL, com o caminho do parametro errado na resposta e sem repetir o valor.
pub(crate) struct Consulta<T>(pub(crate) T);

impl<T, S> FromRequestParts<S> for Consulta<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ErroHttp;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let q = parts.uri.query().unwrap_or("");
        let de = serde_urlencoded::Deserializer::new(form_urlencoded::parse(q.as_bytes()));
        serde_path_to_error::deserialize(de)
            .map(Consulta)
            .map_err(|e| {
                ErroHttp(Erro::campo(
                    e.path().to_string(),
                    "geral.requisicao_invalida",
                ))
            })
    }
}

/// O endereco de quem pediu, quando o servidor sabe (no teste sem rede, nao sabe).
pub(crate) struct Ip(pub(crate) Option<IpAddr>);

impl<S: Send + Sync> FromRequestParts<S> for Ip {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(Ip(parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip())))
    }
}

/// O id de um registro criado.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub(crate) struct Criado {
    /// O id.
    pub(crate) id: i64,
}
