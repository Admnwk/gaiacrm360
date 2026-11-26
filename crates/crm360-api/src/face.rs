// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A interface embutida: os arquivos que o executavel leva dentro dele, servidos fora de `/api`.
//!
//! Caminho que nao e' arquivo (`/pessoas/12`) devolve o `index.html`: quem resolve a tela e' a propria interface.
//! Caminho com extensao que nao esta na tabela e' 404, e nada fora da tabela e' lido do disco.

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

/// Um arquivo da interface.
#[derive(Clone, Copy)]
pub struct Arquivo {
    /// O caminho pedido pelo navegador, com a barra inicial: `/index.html`, `/assets/app-dxh12.js`.
    pub caminho: &'static str,
    /// O conteudo (o `Content-Type` sai da extensao do caminho).
    pub bytes: &'static [u8],
}

impl std::fmt::Debug for Arquivo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Arquivo")
            .field("caminho", &self.caminho)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// A politica de conteudo das paginas da interface. O `wasm-unsafe-eval` e' o que o navegador pede para compilar o
/// WebAssembly; o `unsafe-inline` vale so' para estilo (o tema entra como `<style>`), nunca para script.
pub(crate) const CSP_DA_FACE: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
     style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; font-src 'self'; \
     base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// O `Content-Type` pela extensao do arquivo.
pub fn tipo_do_arquivo(nome: &str) -> &'static str {
    let ext = nome.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn achar(face: &'static [Arquivo], caminho: &str) -> Option<&'static Arquivo> {
    face.iter().find(|a| a.caminho == caminho)
}

/// A resposta para `caminho`, ou `None` quando nao ha arquivo (o chamador responde 404).
pub(crate) fn servir(face: &'static [Arquivo], caminho: &str) -> Option<Response> {
    let caminho = if caminho == "/" {
        "/index.html"
    } else {
        caminho
    };
    let arquivo = match achar(face, caminho) {
        Some(a) => a,
        None => {
            let ultimo = caminho.rsplit('/').next().unwrap_or("");
            if ultimo.contains('.') {
                return None;
            }
            achar(face, "/index.html")?
        }
    };
    // o nome dos arquivos de `assets` muda a cada build (leva o hash), entao podem ficar no cache para sempre; o
    // `index.html` e' quem aponta para eles e tem de ser conferido a cada carga
    let cache = if arquivo.caminho.starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    Some(
        (
            StatusCode::OK,
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static(tipo_do_arquivo(arquivo.caminho)),
                ),
                (header::CACHE_CONTROL, HeaderValue::from_static(cache)),
                (
                    header::CONTENT_SECURITY_POLICY,
                    HeaderValue::from_static(CSP_DA_FACE),
                ),
            ],
            arquivo.bytes,
        )
            .into_response(),
    )
}
