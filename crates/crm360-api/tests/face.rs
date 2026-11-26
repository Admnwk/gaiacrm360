// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A interface embutida: arquivo da tabela, volta ao `index.html` nas telas, 404 no resto e a API intacta.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use crm360_api::{roteador, tipo_do_arquivo, Arquivo, Config, Estado};
use crm360_core::banco::Banco;
use http_body_util::BodyExt;
use tower::ServiceExt;

const INDICE: &[u8] = b"<!doctype html><div id=main></div>";
const SCRIPT: &[u8] = b"console.log(1)";

static FACE: &[Arquivo] = &[
    Arquivo {
        caminho: "/index.html",
        bytes: INDICE,
    },
    Arquivo {
        caminho: "/assets/app-dxh12.js",
        bytes: SCRIPT,
    },
];

async fn app(face: &'static [Arquivo]) -> Router {
    let banco = Banco::em_memoria().await.unwrap();
    roteador(Estado::novo(banco, Config::default()).com_face(face))
}

async fn pedir(
    app: &Router,
    metodo: &str,
    uri: &str,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let req = Request::builder()
        .method(metodo)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let r = app.clone().oneshot(req).await.unwrap();
    let st = r.status();
    let h = r.headers().clone();
    let b = r.into_body().collect().await.unwrap().to_bytes().to_vec();
    (st, h, b)
}

fn cab<'a>(h: &'a axum::http::HeaderMap, nome: header::HeaderName) -> &'a str {
    h.get(nome).and_then(|v| v.to_str().ok()).unwrap_or("")
}

#[tokio::test]
async fn a_raiz_e_as_telas_devolvem_o_indice_sem_cache() {
    let app = app(FACE).await;
    for uri in ["/", "/pessoas", "/pessoas/12", "/entrar?volta=%2Fpessoas"] {
        let (st, h, b) = pedir(&app, "GET", uri).await;
        assert_eq!(st, StatusCode::OK, "{uri}");
        assert_eq!(b, INDICE, "{uri}");
        assert_eq!(
            cab(&h, header::CONTENT_TYPE),
            "text/html; charset=utf-8",
            "{uri}"
        );
        assert_eq!(cab(&h, header::CACHE_CONTROL), "no-cache", "{uri}");
    }
}

#[tokio::test]
async fn o_arquivo_com_hash_fica_no_cache_para_sempre() {
    let app = app(FACE).await;
    let (st, h, b) = pedir(&app, "GET", "/assets/app-dxh12.js").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(b, SCRIPT);
    assert_eq!(
        cab(&h, header::CONTENT_TYPE),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        cab(&h, header::CACHE_CONTROL),
        "public, max-age=31536000, immutable"
    );
    assert_eq!(cab(&h, header::X_CONTENT_TYPE_OPTIONS), "nosniff");
}

#[tokio::test]
async fn a_pagina_deixa_rodar_o_wasm_mas_nao_script_de_fora_nem_moldura() {
    let app = app(FACE).await;
    let (_, h, _) = pedir(&app, "GET", "/").await;
    let csp = cab(&h, header::CONTENT_SECURITY_POLICY);
    assert!(
        csp.contains("script-src 'self' 'wasm-unsafe-eval';"),
        "{csp}"
    );
    assert!(!csp.contains("unsafe-eval'") || csp.contains("'wasm-unsafe-eval'"));
    assert!(!csp.contains("script-src 'self' 'unsafe-inline'"), "{csp}");
    assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
    assert!(csp.contains("connect-src 'self'"), "{csp}");
    assert_eq!(cab(&h, header::X_FRAME_OPTIONS), "DENY");
}

#[tokio::test]
async fn arquivo_que_nao_esta_na_tabela_e_404_e_nao_vira_indice() {
    let app = app(FACE).await;
    for uri in [
        "/assets/outro.js",
        "/favicon.ico",
        "/../Cargo.toml",
        "/assets/../index.html.bak",
    ] {
        let (st, _, b) = pedir(&app, "GET", uri).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{uri}");
        assert_ne!(b, INDICE, "{uri}");
    }
}

#[tokio::test]
async fn a_api_continua_com_o_erro_no_formato_unico() {
    let app = app(FACE).await;
    for uri in ["/api/v1/nao-existe", "/api", "/api/qualquer"] {
        let (st, h, b) = pedir(&app, "GET", uri).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{uri}");
        let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(v["erro"]["codigo"], "geral.nao_encontrado", "{uri}");
        assert_eq!(
            cab(&h, header::CONTENT_SECURITY_POLICY),
            "default-src 'none'; frame-ancestors 'none'",
            "{uri}"
        );
    }
    let (st, _, _) = pedir(&app, "GET", "/api/v1/saude").await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn so_leitura_chega_na_interface() {
    let app = app(FACE).await;
    let (st, _, b) = pedir(&app, "POST", "/pessoas").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_ne!(b, INDICE);
    let (st, _, _) = pedir(&app, "HEAD", "/pessoas").await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn sem_interface_o_que_nao_e_api_e_404() {
    let app = app(&[]).await;
    let (st, _, b) = pedir(&app, "GET", "/").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(v["erro"]["codigo"], "geral.nao_encontrado");
}

#[test]
fn o_tipo_sai_da_extensao() {
    assert_eq!(tipo_do_arquivo("a.wasm"), "application/wasm");
    assert_eq!(
        tipo_do_arquivo("x/y/APP.JS"),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(tipo_do_arquivo("index.html"), "text/html; charset=utf-8");
    assert_eq!(tipo_do_arquivo("sem_extensao"), "application/octet-stream");
}
