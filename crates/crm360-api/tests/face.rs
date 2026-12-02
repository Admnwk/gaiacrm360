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
// As variantes comprimidas sao so' marcas: o servidor escolhe e devolve os bytes, nao comprime nada.
const SCRIPT_GZ: &[u8] = b"<gzip do script>";
const SCRIPT_BR: &[u8] = b"<br do script>";

static FACE: &[Arquivo] = &[
    Arquivo {
        caminho: "/index.html",
        bytes: INDICE,
        gzip: None,
        br: None,
        etag: "i1",
    },
    Arquivo {
        caminho: "/assets/app-dxh12.js",
        bytes: SCRIPT,
        gzip: Some(SCRIPT_GZ),
        br: Some(SCRIPT_BR),
        etag: "s1",
    },
];

/// So' o gzip (o brotli nao ganhou do original).
static SO_GZIP: &[Arquivo] = &[Arquivo {
    caminho: "/assets/app-dxh12.js",
    bytes: SCRIPT,
    gzip: Some(SCRIPT_GZ),
    br: None,
    etag: "s1",
}];

async fn app(face: &'static [Arquivo]) -> Router {
    let banco = Banco::em_memoria().await.unwrap();
    roteador(Estado::novo(banco, Config::default()).com_face(face))
}

async fn pedir(
    app: &Router,
    metodo: &str,
    uri: &str,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    pedir_com(app, metodo, uri, &[]).await
}

async fn pedir_com(
    app: &Router,
    metodo: &str,
    uri: &str,
    cabecalhos: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut req = Request::builder().method(metodo).uri(uri);
    for (n, v) in cabecalhos {
        req = req.header(*n, *v);
    }
    let req = req.body(Body::empty()).unwrap();
    let r = app.clone().oneshot(req).await.unwrap();
    let st = r.status();
    let h = r.headers().clone();
    let b = r.into_body().collect().await.unwrap().to_bytes().to_vec();
    (st, h, b)
}

fn cab(h: &axum::http::HeaderMap, nome: header::HeaderName) -> &str {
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
        // dentro de `assets` so' ha' arquivo: o que nao esta na tabela nunca vira tela, com ou sem extensao
        "/assets/sem-extensao",
        "/assets/",
        "/assets",
        "/assets/sub/pasta",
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

/// A variante que sai para cada `Accept-Encoding`: (pedido, bytes, `Content-Encoding`, `ETag`).
#[tokio::test]
async fn a_variante_sai_pelo_accept_encoding() {
    let app = app(FACE).await;
    let casos: &[(&str, &[u8], &str, &str)] = &[
        ("", SCRIPT, "", "\"s1\""),
        ("gzip", SCRIPT_GZ, "gzip", "\"s1-gz\""),
        ("GZip", SCRIPT_GZ, "gzip", "\"s1-gz\""),
        ("gzip, deflate, br", SCRIPT_BR, "br", "\"s1-br\""),
        ("gzip, deflate, br, zstd", SCRIPT_BR, "br", "\"s1-br\""),
        ("br;q=0, gzip", SCRIPT_GZ, "gzip", "\"s1-gz\""),
        ("br;q=0.4, gzip;q=0.5", SCRIPT_GZ, "gzip", "\"s1-gz\""),
        ("gzip;q=0.5, br;q=0.5", SCRIPT_BR, "br", "\"s1-br\""),
        ("gzip ; q=1.0 , br ; q=0.9", SCRIPT_GZ, "gzip", "\"s1-gz\""),
        ("*", SCRIPT_BR, "br", "\"s1-br\""),
        ("*;q=0, gzip", SCRIPT_GZ, "gzip", "\"s1-gz\""),
        ("br;q=0, *", SCRIPT_GZ, "gzip", "\"s1-gz\""),
        ("identity", SCRIPT, "", "\"s1\""),
        ("gzip;q=0", SCRIPT, "", "\"s1\""),
        ("gzip;q=0.000, br;q=0", SCRIPT, "", "\"s1\""),
        ("deflate, zstd", SCRIPT, "", "\"s1\""),
        // q ilegivel nao vale como aceite
        ("br;q=abc, gzip", SCRIPT_GZ, "gzip", "\"s1-gz\""),
        ("br;q=2, gzip", SCRIPT_GZ, "gzip", "\"s1-gz\""),
        ("br;q=-1, gzip", SCRIPT_GZ, "gzip", "\"s1-gz\""),
        // identidade preferida acima das outras
        ("identity;q=1, gzip;q=0.5", SCRIPT, "", "\"s1\""),
    ];
    for (pedido, bytes, codif, etag) in casos {
        let cabs: Vec<(&str, &str)> = if pedido.is_empty() {
            vec![]
        } else {
            vec![("accept-encoding", pedido)]
        };
        let (st, h, b) = pedir_com(&app, "GET", "/assets/app-dxh12.js", &cabs).await;
        assert_eq!(st, StatusCode::OK, "{pedido}");
        assert_eq!(b, *bytes, "{pedido}");
        assert_eq!(cab(&h, header::CONTENT_ENCODING), *codif, "{pedido}");
        assert_eq!(cab(&h, header::ETAG), *etag, "{pedido}");
        assert_eq!(cab(&h, header::VARY), "accept-encoding", "{pedido}");
        assert_eq!(
            cab(&h, header::CONTENT_TYPE),
            "text/javascript; charset=utf-8",
            "{pedido}"
        );
        assert_eq!(
            cab(&h, header::CONTENT_LENGTH),
            bytes.len().to_string(),
            "{pedido}"
        );
    }
}

#[tokio::test]
async fn sem_a_variante_pedida_sai_a_que_existe() {
    let app = app(SO_GZIP).await;
    let (_, h, b) = pedir_com(
        &app,
        "GET",
        "/assets/app-dxh12.js",
        &[("accept-encoding", "br")],
    )
    .await;
    assert_eq!(b, SCRIPT);
    assert_eq!(cab(&h, header::CONTENT_ENCODING), "");
    let (_, h, b) = pedir_com(
        &app,
        "GET",
        "/assets/app-dxh12.js",
        &[("accept-encoding", "br, gzip;q=0.1")],
    )
    .await;
    assert_eq!(b, SCRIPT_GZ);
    assert_eq!(cab(&h, header::CONTENT_ENCODING), "gzip");
    // o indice nao tem variante: sai inteiro, mas o cache intermediario ainda tem de saber que podia variar
    let app = app_face().await;
    let (_, h, b) = pedir_com(&app, "GET", "/", &[("accept-encoding", "gzip, br")]).await;
    assert_eq!(b, INDICE);
    assert_eq!(cab(&h, header::CONTENT_ENCODING), "");
    assert_eq!(cab(&h, header::VARY), "accept-encoding");
    assert_eq!(cab(&h, header::ETAG), "\"i1\"");
}

async fn app_face() -> Router {
    app(FACE).await
}

/// `If-None-Match` igual ao `ETag` da variante que sairia: 304 sem corpo, com os mesmos cabecalhos de cache.
#[tokio::test]
async fn o_mesmo_etag_da_304_sem_corpo() {
    let app = app(FACE).await;
    let casos: &[(&str, &str, &str, StatusCode)] = &[
        (
            "/assets/app-dxh12.js",
            "",
            "\"s1\"",
            StatusCode::NOT_MODIFIED,
        ),
        (
            "/assets/app-dxh12.js",
            "gzip",
            "\"s1-gz\"",
            StatusCode::NOT_MODIFIED,
        ),
        (
            "/assets/app-dxh12.js",
            "br",
            "\"s1-br\"",
            StatusCode::NOT_MODIFIED,
        ),
        // a comparacao do If-None-Match e' a fraca
        (
            "/assets/app-dxh12.js",
            "gzip",
            "W/\"s1-gz\"",
            StatusCode::NOT_MODIFIED,
        ),
        (
            "/assets/app-dxh12.js",
            "gzip",
            "\"x\", \"s1-gz\"",
            StatusCode::NOT_MODIFIED,
        ),
        (
            "/assets/app-dxh12.js",
            "gzip",
            "\"x\",\"s1-gz\"",
            StatusCode::NOT_MODIFIED,
        ),
        (
            "/assets/app-dxh12.js",
            "gzip",
            "*",
            StatusCode::NOT_MODIFIED,
        ),
        // o ETag de outra codificacao nao vale: o navegador tem outra representacao
        ("/assets/app-dxh12.js", "gzip", "\"s1\"", StatusCode::OK),
        ("/assets/app-dxh12.js", "br", "\"s1-gz\"", StatusCode::OK),
        ("/assets/app-dxh12.js", "", "\"s1-br\"", StatusCode::OK),
        ("/assets/app-dxh12.js", "", "\"s2\"", StatusCode::OK),
        // sem aspas nao e' ETag
        ("/assets/app-dxh12.js", "", "s1", StatusCode::OK),
        ("/assets/app-dxh12.js", "", "", StatusCode::OK),
        // a tela (volta ao indice) tambem: e' o pedido que o navegador repete a cada carga
        ("/pessoas/12", "", "\"i1\"", StatusCode::NOT_MODIFIED),
        ("/", "gzip", "\"i1\"", StatusCode::NOT_MODIFIED),
    ];
    for (uri, codif, inm, esperado) in casos {
        let mut cabs = vec![];
        if !codif.is_empty() {
            cabs.push(("accept-encoding", *codif));
        }
        if !inm.is_empty() {
            cabs.push(("if-none-match", *inm));
        }
        let (st, h, b) = pedir_com(&app, "GET", uri, &cabs).await;
        assert_eq!(st, *esperado, "{uri} {codif} {inm}");
        if st == StatusCode::NOT_MODIFIED {
            assert!(b.is_empty(), "{uri} {inm}");
            assert!(!cab(&h, header::ETAG).is_empty(), "{uri} {inm}");
            assert_eq!(cab(&h, header::VARY), "accept-encoding", "{uri}");
            assert!(!cab(&h, header::CACHE_CONTROL).is_empty(), "{uri}");
            assert_eq!(cab(&h, header::CONTENT_ENCODING), "", "{uri}");
        } else {
            assert!(!b.is_empty(), "{uri} {inm}");
        }
    }
    let (st, _, b) = pedir_com(
        &app,
        "HEAD",
        "/assets/app-dxh12.js",
        &[("accept-encoding", "gzip"), ("if-none-match", "\"s1-gz\"")],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_MODIFIED);
    assert!(b.is_empty());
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
