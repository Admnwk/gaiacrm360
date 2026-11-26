// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A borda de todo pedido: o id do pedido e os cabecalhos de seguranca.
//!
//! O id e' sempre gerado aqui (16 bytes aleatorios): o `x-request-id` que o cliente manda e' ignorado, para
//! ninguem escolher o que aparece no registro do servidor.

use axum::extract::Request;
use axum::http::{header, HeaderValue};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::erro::ErroHttp;

/// O cabecalho com o id do pedido.
pub const CABECALHO_ID: &str = "x-request-id";

tokio::task_local! {
    pub(crate) static ID_DO_PEDIDO: String;
}

/// O id do pedido em andamento (vazio fora de um pedido).
pub(crate) fn id_do_pedido() -> String {
    ID_DO_PEDIDO.try_with(Clone::clone).unwrap_or_default()
}

fn novo_id() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("gerador aleatorio do sistema operacional");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub(crate) async fn borda(req: Request, next: Next) -> Response {
    let id = novo_id();
    let mut resp = ID_DO_PEDIDO.scope(id.clone(), next.run(req)).await;
    let h = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&id) {
        h.insert(CABECALHO_ID, v);
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    h.entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(
            "default-src 'none'; frame-ancestors 'none'",
        ));
    resp
}

pub(crate) async fn nao_encontrado() -> Response {
    ErroHttp(crm360_core::erro::Erro::NaoEncontrado).into_response()
}
