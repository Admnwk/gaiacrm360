// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Erro do nucleo -> resposta HTTP no formato unico, e o leitor de corpo JSON que nao ecoa o valor recebido.

use axum::body::Bytes;
use axum::extract::{FromRequest, Request};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use crm360_core::erro::Erro;
use crm360_core::mensagens::{texto, Idioma};
use crm360_tipos::erro::{CorpoErro, Envelope, ErroCampo};
use serde::de::DeserializeOwned;

use crate::borda::id_do_pedido;

/// O erro como resposta.
#[derive(Debug)]
pub(crate) struct ErroHttp(pub(crate) Erro);

impl From<Erro> for ErroHttp {
    fn from(e: Erro) -> Self {
        Self(e)
    }
}

/// O resultado de uma rota.
pub(crate) type Res<T> = Result<T, ErroHttp>;

/// O erro de uma rota com limite de taxa: o erro comum, ou a recusa do limite (429 com `Retry-After`).
#[derive(Debug)]
pub(crate) enum Recusa {
    Erro(Erro),
    Limite(Erro, std::time::Duration),
}

impl From<Erro> for Recusa {
    fn from(e: Erro) -> Self {
        Self::Erro(e)
    }
}

impl From<ErroHttp> for Recusa {
    fn from(e: ErroHttp) -> Self {
        Self::Erro(e.0)
    }
}

impl IntoResponse for Recusa {
    fn into_response(self) -> Response {
        match self {
            Self::Erro(e) => ErroHttp(e).into_response(),
            Self::Limite(e, falta) => crate::limite::com_espera(ErroHttp(e).into_response(), falta),
        }
    }
}

/// O resultado de uma rota com limite de taxa.
pub(crate) type ResLimitada<T> = Result<T, Recusa>;

fn status(e: &Erro) -> StatusCode {
    match e {
        Erro::Campos(_) => StatusCode::UNPROCESSABLE_ENTITY,
        Erro::NaoEncontrado => StatusCode::NOT_FOUND,
        Erro::Conflito("consulta.limite_local") => StatusCode::TOO_MANY_REQUESTS,
        Erro::Conflito("geral.corpo_grande") => StatusCode::PAYLOAD_TOO_LARGE,
        Erro::Conflito(_) | Erro::Duplicidade(_) => StatusCode::CONFLICT,
        Erro::NaoAutenticado("sessao.senha_provisoria") | Erro::SemPermissao => {
            StatusCode::FORBIDDEN
        }
        Erro::NaoAutenticado("sessao.muitas_tentativas" | "entrada.muitos_envios") => {
            StatusCode::TOO_MANY_REQUESTS
        }
        Erro::NaoAutenticado(_) => StatusCode::UNAUTHORIZED,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

impl IntoResponse for ErroHttp {
    fn into_response(self) -> Response {
        let e = self.0;
        let id = id_do_pedido();
        let st = status(&e);
        if st == StatusCode::INTERNAL_SERVER_ERROR {
            // o detalhe vai so' para o registro do servidor, com o mesmo id da resposta
            tracing::error!(pedido = %id, erro = %e, "erro interno");
        }
        let codigo = e.codigo();
        let mut corpo = CorpoErro {
            codigo: codigo.to_string(),
            mensagem: texto(codigo, Idioma::PtBr).to_string(),
            id,
            campos: Vec::new(),
            parecidas: Vec::new(),
        };
        match e {
            Erro::Campos(ps) => {
                corpo.campos = ps
                    .into_iter()
                    .map(|p| ErroCampo {
                        mensagem: texto(p.codigo, Idioma::PtBr).to_string(),
                        campo: p.campo,
                        codigo: p.codigo.to_string(),
                    })
                    .collect();
            }
            Erro::Duplicidade(ps) => corpo.parecidas = ps,
            _ => {}
        }
        (st, Json(Envelope { erro: corpo })).into_response()
    }
}

/// Corpo JSON lido com o caminho do campo errado na resposta, sem repetir o valor que veio (o texto do serde
/// ecoa a entrada: "invalid type: string \"...\"").
pub(crate) struct Corpo<T>(pub(crate) T);

impl<T, S> FromRequest<S> for Corpo<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ErroHttp;

    async fn from_request(req: Request, estado: &S) -> Result<Self, Self::Rejection> {
        let tipo_ok = req
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("application/json"));
        if !tipo_ok {
            return Err(ErroHttp(Erro::campo("", "geral.requisicao_invalida")));
        }
        let bytes = Bytes::from_request(req, estado).await.map_err(|r| {
            // acima do teto da rota: 413 no formato unico, com o motivo certo
            if r.status() == StatusCode::PAYLOAD_TOO_LARGE {
                ErroHttp(Erro::Conflito("geral.corpo_grande"))
            } else {
                ErroHttp(Erro::campo("", "geral.requisicao_invalida"))
            }
        })?;
        let mut de = serde_json::Deserializer::from_slice(&bytes);
        match serde_path_to_error::deserialize(&mut de) {
            Ok(v) => Ok(Corpo(v)),
            Err(e) => {
                let caminho = e.path().to_string();
                let caminho = if caminho == "." {
                    String::new()
                } else {
                    caminho
                };
                Err(ErroHttp(Erro::campo(caminho, "geral.requisicao_invalida")))
            }
        }
    }
}
