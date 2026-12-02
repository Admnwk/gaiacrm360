// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A interface embutida: os arquivos que o executavel leva dentro dele, servidos fora de `/api`.
//!
//! Caminho que nao e' arquivo (`/pessoas/12`) devolve o `index.html`: quem resolve a tela e' a propria interface.
//! Caminho com extensao que nao esta na tabela e' 404, e nada fora da tabela e' lido do disco.

use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

/// Um arquivo da interface.
#[derive(Clone, Copy)]
pub struct Arquivo {
    /// O caminho pedido pelo navegador, com a barra inicial: `/index.html`, `/assets/app-dxh12.js`.
    pub caminho: &'static str,
    /// O conteudo (o `Content-Type` sai da extensao do caminho).
    pub bytes: &'static [u8],
    /// O mesmo conteudo comprimido em gzip, quando ficou menor.
    pub gzip: Option<&'static [u8]>,
    /// O mesmo conteudo comprimido em brotli, quando ficou menor.
    pub br: Option<&'static [u8]>,
    /// A marca do conteudo (sem aspas), igual enquanto os bytes forem os mesmos; cada codificacao acrescenta a sua.
    pub etag: &'static str,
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

/// Uma codificacao que o arquivo pode ter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Codificacao {
    Br,
    Gzip,
    Identidade,
}

impl Codificacao {
    /// O nome no `Accept-Encoding`/`Content-Encoding`.
    fn nome(self) -> &'static str {
        match self {
            Codificacao::Br => "br",
            Codificacao::Gzip => "gzip",
            Codificacao::Identidade => "identity",
        }
    }

    /// O sufixo do `ETag`: cada codificacao e' uma representacao diferente (RFC 9110, 8.8.3).
    fn sufixo(self) -> &'static str {
        match self {
            Codificacao::Br => "-br",
            Codificacao::Gzip => "-gz",
            Codificacao::Identidade => "",
        }
    }
}

/// O peso (q) que o pedido da' a `nome`, em milesimos: `None` quando o pedido nao fala dela nem tem `*`.
fn peso(aceita: &str, nome: &str) -> Option<u16> {
    let mut coringa = None;
    for item in aceita.split(',') {
        let mut partes = item.split(';');
        let codif = partes.next().unwrap_or("").trim();
        if codif.is_empty() {
            continue;
        }
        let mut q = Some(1000u16);
        for p in partes {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            if k.trim().eq_ignore_ascii_case("q") {
                q = ler_q(v.trim());
            }
        }
        // q ilegivel: o item nao vale, nem como aceite nem como recusa
        let Some(q) = q else { continue };
        if codif.eq_ignore_ascii_case(nome) {
            return Some(q);
        }
        if codif == "*" {
            coringa = Some(q);
        }
    }
    coringa
}

/// `q` de 0 a 1 com ate' 3 casas (RFC 9110, 12.4.2), em milesimos.
fn ler_q(v: &str) -> Option<u16> {
    let (int, frac) = v.split_once('.').unwrap_or((v, ""));
    if frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match int {
        "0" => Some(
            frac.bytes()
                .chain(std::iter::repeat(b'0'))
                .take(3)
                .fold(0u16, |a, b| a * 10 + u16::from(b - b'0')),
        ),
        "1" if frac.bytes().all(|b| b == b'0') => Some(1000),
        _ => None,
    }
}

/// A codificacao que sai: a de maior peso entre as que o arquivo tem; no empate, br > gzip > identidade. Sem
/// `Accept-Encoding`, sai o original. A identidade e' sempre aceitavel, mas so' disputa a preferencia quando o pedido
/// lhe da' peso (pelo nome ou por `*`); sem isso, e' so' o que sobra.
fn escolher(arquivo: &Arquivo, aceita: Option<&str>) -> Codificacao {
    let Some(aceita) = aceita else {
        return Codificacao::Identidade;
    };
    let mut melhor = (
        Codificacao::Identidade,
        peso(aceita, "identity").unwrap_or(0),
    );
    let opcoes = [
        (Codificacao::Br, arquivo.br.is_some()),
        (Codificacao::Gzip, arquivo.gzip.is_some()),
    ];
    for (c, tem) in opcoes {
        if !tem {
            continue;
        }
        let q = peso(aceita, c.nome()).unwrap_or(0);
        // ganha com peso positivo e maior; no empate so' tira a identidade (a lista ja' esta na ordem da preferencia)
        if q > 0 && (q > melhor.1 || (q == melhor.1 && melhor.0 == Codificacao::Identidade)) {
            melhor = (c, q);
        }
    }
    melhor.0
}

/// O `If-None-Match` traz o `etag` (comparacao fraca: `W/` nao conta; `*` casa com qualquer um)?
fn ja_tem(if_none_match: &str, etag: &str) -> bool {
    if_none_match
        .split(',')
        .map(str::trim)
        .any(|e| e == "*" || e.strip_prefix("W/").unwrap_or(e) == etag)
}

/// A resposta para `caminho`, ou `None` quando nao ha arquivo (o chamador responde 404).
///
/// A variante sai pelo `Accept-Encoding` (o servidor nao comprime: escolhe a pronta) e o `If-None-Match` com a marca
/// da variante que sairia devolve 304 sem corpo.
pub(crate) fn servir(
    face: &'static [Arquivo],
    caminho: &str,
    pedido: &HeaderMap,
) -> Option<Response> {
    let caminho = if caminho == "/" {
        "/index.html"
    } else {
        caminho
    };
    let arquivo = match achar(face, caminho) {
        Some(a) => a,
        None => {
            // em `assets` so' ha' arquivo; fora dele, caminho com extensao tambem nao e' tela
            let ultimo = caminho.rsplit('/').next().unwrap_or("");
            if ultimo.contains('.') || caminho == "/assets" || caminho.starts_with("/assets/") {
                return None;
            }
            achar(face, "/index.html")?
        }
    };
    let texto = |n: header::HeaderName| pedido.get(n).and_then(|v| v.to_str().ok());
    let codif = escolher(arquivo, texto(header::ACCEPT_ENCODING));
    let corpo = match codif {
        Codificacao::Br => arquivo.br.unwrap_or(arquivo.bytes),
        Codificacao::Gzip => arquivo.gzip.unwrap_or(arquivo.bytes),
        Codificacao::Identidade => arquivo.bytes,
    };
    // o nome dos arquivos de `assets` muda a cada build (leva o hash), entao podem ficar no cache para sempre; o
    // `index.html` e' quem aponta para eles e tem de ser conferido a cada carga
    let cache = if arquivo.caminho.starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut h = HeaderMap::new();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(tipo_do_arquivo(arquivo.caminho)),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP_DA_FACE),
    );
    h.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    let etag = (!arquivo.etag.is_empty())
        .then(|| format!("\"{}{}\"", arquivo.etag, codif.sufixo()))
        .and_then(|e| HeaderValue::from_str(&e).ok());
    if let Some(e) = etag {
        let igual = texto(header::IF_NONE_MATCH)
            .is_some_and(|inm| e.to_str().is_ok_and(|e| ja_tem(inm, e)));
        h.insert(header::ETAG, e);
        if igual {
            h.remove(header::CONTENT_TYPE);
            return Some((StatusCode::NOT_MODIFIED, h).into_response());
        }
    }
    if codif != Codificacao::Identidade {
        h.insert(
            header::CONTENT_ENCODING,
            HeaderValue::from_static(codif.nome()),
        );
    }
    Some((StatusCode::OK, h, corpo).into_response())
}
