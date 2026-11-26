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

use crate::erro::ErroHttp;
use crate::Estado;

/// O nome do cookie da sessao.
pub const COOKIE_SESSAO: &str = "crm360_sessao";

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

pub(crate) fn token(h: &HeaderMap) -> Option<Token> {
    if let Some(v) = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(t) = v.strip_prefix("Bearer ") {
            return Some(Token::Portador(t.trim().to_string()));
        }
    }
    for v in h.get_all(header::COOKIE) {
        let Ok(v) = v.to_str() else { continue };
        for par in v.split(';') {
            if let Some((nome, valor)) = par.trim().split_once('=') {
                if nome == COOKIE_SESSAO && !valor.is_empty() {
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
        let Some(t) = token(&parts.headers) else {
            return Err(ErroHttp(Erro::NaoAutenticado("sessao.expirada")));
        };
        let muda = !matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS);
        if muda && matches!(t, Token::Cookie(_)) && !mesma_origem(&parts.headers) {
            return Err(ErroHttp(Erro::SemPermissao));
        }
        let s = sessao::validar(&estado.banco, t.texto(), crm360_core::tempo::agora()).await?;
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
    let seguro = if seguro { "; Secure" } else { "" };
    format!("{COOKIE_SESSAO}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={idade}{seguro}")
}
