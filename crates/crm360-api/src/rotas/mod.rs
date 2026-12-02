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

pub(crate) mod anexos;
pub(crate) mod backup;
pub(crate) mod busca;
pub(crate) mod campos;
pub(crate) mod consentimento;
pub(crate) mod consulta;
pub(crate) mod email;
pub(crate) mod entradas;
pub(crate) mod importacao;
pub(crate) mod incidente;
pub(crate) mod lote;
pub(crate) mod mensagens;
pub(crate) mod mescla;
pub(crate) mod negocios;
pub(crate) mod painel;
pub(crate) mod passos;
pub(crate) mod pessoas;
pub(crate) mod rede;
pub(crate) mod saidas;
pub(crate) mod segmentos;
pub(crate) mod sessao;
pub(crate) mod sistema;
pub(crate) mod tarefas;
pub(crate) mod titular;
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

/// O endereco do cliente para o limite por endereco. Atras do tunel local (o par e' o proprio computador), o endereco
/// verdadeiro vem do cabecalho `CF-Connecting-IP`, que o tunel escreve; de qualquer outro par, o cabecalho e'
/// ignorado (quem fala direto com o servidor nao escolhe o proprio endereco). Nunca o `X-Forwarded-For`: o primeiro
/// valor dele e' o que o cliente quiser.
pub(crate) struct IpCliente(pub(crate) Option<IpAddr>);

pub(crate) fn ip_do_cliente(par: Option<IpAddr>, cf: Option<&str>) -> Option<IpAddr> {
    match par {
        Some(p) if p.is_loopback() => cf.and_then(|v| v.trim().parse::<IpAddr>().ok()).or(Some(p)),
        outro => outro,
    }
}

impl<S: Send + Sync> FromRequestParts<S> for IpCliente {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, s: &S) -> Result<Self, Self::Rejection> {
        let Ok(Ip(par)) = Ip::from_request_parts(parts, s).await;
        let cf = parts
            .headers
            .get("cf-connecting-ip")
            .and_then(|v| v.to_str().ok());
        Ok(IpCliente(ip_do_cliente(par, cf)))
    }
}

/// O id de um registro criado.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub(crate) struct Criado {
    /// O id.
    pub(crate) id: i64,
}
