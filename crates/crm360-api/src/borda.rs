// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A borda de todo pedido: o id do pedido e os cabecalhos de seguranca.
//!
//! O id e' sempre gerado aqui (16 bytes aleatorios): o `x-request-id` que o cliente manda e' ignorado, para
//! ninguem escolher o que aparece no registro do servidor.

use axum::extract::Request;
use axum::http::{header, HeaderValue, Method, Uri};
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

/// 16 bytes aleatorios em hexadecimal. O id nao protege nada (so' liga a resposta ao registro), entao, se o
/// gerador falhar, serve a hora com um contador.
fn novo_id() -> String {
    let mut b = [0u8; 16];
    if getrandom::fill(&mut b).is_err() {
        static CONTADOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let agora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or_default();
        b[..8].copy_from_slice(&agora.to_be_bytes());
        b[8..].copy_from_slice(&n.to_be_bytes());
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub(crate) async fn borda(req: Request, next: Next) -> Response {
    let id = novo_id();
    let mut resp = ID_DO_PEDIDO.scope(id.clone(), next.run(req)).await;
    // so' o formulario publico com sites na lista pode aparecer dentro de outra pagina (o `frame-ancestors` dele diz
    // onde); todo o resto, em lugar nenhum
    let embutivel = resp
        .extensions()
        .get::<crate::formulario::Embutivel>()
        .is_some();
    let h = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&id) {
        h.insert(CABECALHO_ID, v);
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if !embutivel {
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    }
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

/// O que nenhuma rota atendeu: a interface, fora de `/api` e so' para leitura; o resto e' 404 no formato unico.
pub(crate) async fn nao_encontrado(
    axum::extract::State(e): axum::extract::State<crate::Estado>,
    metodo: Method,
    uri: Uri,
    pedido: axum::http::HeaderMap,
) -> Response {
    let caminho = uri.path();
    let da_api = caminho == "/api" || caminho.starts_with("/api/");
    if !da_api && matches!(metodo, Method::GET | Method::HEAD) {
        if let Some(r) = crate::face::servir(e.face, caminho, &pedido) {
            return r;
        }
    }
    ErroHttp(crm360_core::erro::Erro::NaoEncontrado).into_response()
}
