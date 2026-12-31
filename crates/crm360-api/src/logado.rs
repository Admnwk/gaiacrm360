// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A sessao do pedido: pelo cookie `HttpOnly` (navegador) ou por `Authorization: Bearer` (outro programa).
//!
//! Pedido que muda algo (`POST`, `PUT`, `PATCH`, `DELETE`) autenticado pelo cookie tem de vir da propria origem:
//! o cookie ja' e' `SameSite=Strict`, e a borda confere tambem `Origin` e `Sec-Fetch-Site`, que o navegador
//! manda e a pagina nao consegue forjar.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, Method};
use crm360_core::erro::Erro;
use crm360_core::sessao::{self, Sessao};
use crm360_tipos::acesso::CABECALHO_SEM_USO;

use crate::erro::ErroHttp;
use crate::Estado;

/// O nome do cookie da sessao sem `Secure` (rede local em http).
pub const COOKIE_SESSAO: &str = "crm360_sessao";
/// O nome com `Secure` (https, o padrao): o prefixo `__Host-` faz o navegador so' aceitar o cookie vindo de https, com
/// `Path=/` e sem `Domain`, entao outro site do mesmo dominio nao consegue plantar uma sessao nele.
pub const COOKIE_SESSAO_SEGURO: &str = "__Host-crm360_sessao";

/// O nome do cookie para a configuracao do servidor.
pub(crate) fn nome_do_cookie(seguro: bool) -> &'static str {
    if seguro {
        COOKIE_SESSAO_SEGURO
    } else {
        COOKIE_SESSAO
    }
}

/// O token do pedido e de onde veio.
pub(crate) enum Token {
    Cookie(String),
    Portador(String),
}

impl Token {
    pub(crate) fn texto(&self) -> &str {
        match self {
            Token::Cookie(t) | Token::Portador(t) => t,
        }
    }
}

/// O token do pedido. Com `seguro`, so' o cookie `__Host-`: o de nome sem prefixo pode ter sido plantado.
pub(crate) fn token(h: &HeaderMap, seguro: bool) -> Option<Token> {
    if let Some(v) = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        // o esquema nao diferencia maiusculas (RFC 9110, 11.1)
        if let Some((esquema, t)) = v.trim_start().split_once(' ') {
            if esquema.eq_ignore_ascii_case("bearer") {
                return Some(Token::Portador(t.trim().to_string()));
            }
        }
    }
    let cookie = nome_do_cookie(seguro);
    for v in h.get_all(header::COOKIE) {
        let Ok(v) = v.to_str() else { continue };
        for par in v.split(';') {
            if let Some((nome, valor)) = par.trim().split_once('=') {
                if nome == cookie && !valor.is_empty() {
                    return Some(Token::Cookie(valor.to_string()));
                }
            }
        }
    }
    None
}

/// `true` se o pedido veio da propria origem (ou o navegador nao disse de onde veio, como faz quem nao e'
/// navegador).
fn mesma_origem(h: &HeaderMap) -> bool {
    if let Some(site) = h.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        if !matches!(site, "same-origin" | "none") {
            return false;
        }
    }
    match (
        h.get(header::ORIGIN).and_then(|v| v.to_str().ok()),
        h.get(header::HOST).and_then(|v| v.to_str().ok()),
    ) {
        (None, _) => true,
        (Some(origem), Some(host)) => {
            let sem_esquema = origem
                .strip_prefix("https://")
                .or_else(|| origem.strip_prefix("http://"))
                .unwrap_or("");
            sem_esquema == host
        }
        (Some(_), None) => false,
    }
}

/// A sessao valida do pedido.
pub(crate) struct Logado(pub(crate) Sessao);

impl FromRequestParts<Estado> for Logado {
    type Rejection = ErroHttp;

    async fn from_request_parts(
        parts: &mut Parts,
        estado: &Estado,
    ) -> Result<Self, Self::Rejection> {
        let Some(t) = token(&parts.headers, estado.config.cookie_seguro) else {
            return Err(ErroHttp(Erro::NaoAutenticado("sessao.expirada")));
        };
        let muda = !matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS);
        if muda && matches!(t, Token::Cookie(_)) && !mesma_origem(&parts.headers) {
            return Err(ErroHttp(Erro::SemPermissao));
        }
        let agora = crm360_core::tempo::agora();
        let s = if parts.headers.contains_key(CABECALHO_SEM_USO) {
            sessao::validar_sem_uso(&estado.banco, t.texto(), agora).await?
        } else {
            sessao::validar(&estado.banco, t.texto(), agora).await?
        };
        Ok(Logado(s))
    }
}

/// O cabecalho `Set-Cookie` que grava (ou apaga, com `token` vazio) a sessao.
pub(crate) fn cookie(token: &str, seguro: bool) -> String {
    let idade = if token.is_empty() {
        0
    } else {
        sessao::DURACAO_MAXIMA.whole_seconds()
    };
    let nome = nome_do_cookie(seguro);
    let seguro = if seguro { "; Secure" } else { "" };
    format!("{nome}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={idade}{seguro}")
}
