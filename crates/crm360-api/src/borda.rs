// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A borda de todo pedido: o id do pedido, o panico da rota capturado e os cabecalhos de seguranca.
//!
//! O id e' sempre gerado aqui (16 bytes aleatorios): o `x-request-id` que o cliente manda e' ignorado, para
//! ninguem escolher o que aparece no registro do servidor.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::extract::Request;
use axum::http::{header, HeaderValue, Method, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use crm360_core::erro::Erro;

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

/// O futuro do pedido com o panico capturado. Sem isto, um panico na rota fecha a conexao sem resposta: o cliente
/// nao recebe o 500 no formato unico nem o id para achar o registro.
struct SemPanico<F>(Pin<Box<F>>);

impl<F: Future> Future for SemPanico<F> {
    type Output = Result<F::Output, String>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let f = &mut self.get_mut().0;
        match std::panic::catch_unwind(AssertUnwindSafe(|| f.as_mut().poll(cx))) {
            Ok(Poll::Ready(v)) => Poll::Ready(Ok(v)),
            Ok(Poll::Pending) => Poll::Pending,
            Err(p) => {
                let texto = p
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_string())
                    .or_else(|| p.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                Poll::Ready(Err(texto))
            }
        }
    }
}

pub(crate) async fn borda(req: Request, next: Next) -> Response {
    let id = novo_id();
    let pedido = SemPanico(Box::pin(ID_DO_PEDIDO.scope(id.clone(), next.run(req))));
    let mut resp = match pedido.await {
        Ok(r) => r,
        // o texto do panico vai so' para o registro do servidor (`ErroHttp` registra o erro interno com o id)
        Err(texto) => ID_DO_PEDIDO.sync_scope(id.clone(), || {
            ErroHttp(Erro::Interno(format!("panico na rota: {texto}"))).into_response()
        }),
    };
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
    ErroHttp(Erro::NaoEncontrado).into_response()
}

#[cfg(test)]
mod testes {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use axum::Router;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::{borda, CABECALHO_ID};

    async fn estoura() -> &'static str {
        let v: Vec<u8> = Vec::new();
        let i = v.len() + 3;
        if v.get(i).is_none() {
            panic!("indice fora do vetor");
        }
        "nunca"
    }

    #[tokio::test]
    async fn panico_na_rota_vira_500_no_formato_unico_com_o_id_e_o_servidor_segue() {
        let app = Router::new()
            .route("/estoura", get(estoura))
            .route("/ok", get(|| async { "ok" }))
            .layer(axum::middleware::from_fn(borda));
        let r = app
            .clone()
            .oneshot(Request::get("/estoura").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let id = r
            .headers()
            .get(CABECALHO_ID)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert_eq!(id.len(), 32);
        assert_eq!(
            r.headers().get("x-content-type-options").unwrap(),
            "nosniff",
            "a resposta do panico passa pelos cabecalhos de seguranca"
        );
        let corpo: serde_json::Value =
            serde_json::from_slice(&r.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(corpo["erro"]["codigo"], "geral.interno");
        assert_eq!(
            corpo["erro"]["id"], id,
            "o mesmo id do registro do servidor"
        );
        assert!(
            !corpo.to_string().contains("indice fora"),
            "o texto do panico nao vai para o cliente"
        );
        let r = app
            .oneshot(Request::get("/ok").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
    }
}
