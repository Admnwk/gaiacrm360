// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O uso pela equipe a partir de outros computadores da rede: o administrador liga e escolhe a porta (vale ao abrir o
//! programa de novo) e ve os enderecos para a equipe; o certificado da autoridade desta instalacao e' aberto (nao e'
//! segredo) para o computador da equipe baixar e instalar.

use axum::extract::State;
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::Json;
use crm360_core::erro::Erro;
use crm360_core::rede;
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::rede::{ConfigRede, EstadoRede};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::erro::{CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(estado_da_rede, salvar_rede))
        .routes(routes!(autoridade))
}

async fn estado(e: &Estado) -> Result<EstadoRede, Erro> {
    let config = rede::config(&e.banco).await?;
    let impressao = rede::autoridade(&e.banco)
        .await?
        .map(|d| rede::impressao(&d))
        .unwrap_or_default();
    let (em_uso, enderecos, porta_em_uso) = match &e.rede {
        Some(r) => (true, r.enderecos.clone(), Some(r.porta)),
        None => (false, Vec::new(), None),
    };
    let valendo = porta_em_uso.map_or(!config.ligado, |p| config.ligado && config.porta == p);
    Ok(EstadoRede {
        config,
        em_uso,
        enderecos,
        impressao,
        reiniciar: !valendo,
    })
}

/// O uso pela rede: o gravado, o que esta valendo, os enderecos e a impressao digital da autoridade.
#[utoipa::path(get, path = "/rede", tag = "rede",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = EstadoRede), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn estado_da_rede(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<EstadoRede>> {
    s.exigir(Permissao::UsuarioGerir)?;
    Ok(Json(estado(&e).await?))
}

/// Liga ou desliga o uso pela rede e escolhe a porta. Vale ao fechar e abrir o programa.
#[utoipa::path(put, path = "/rede", tag = "rede", request_body = ConfigRede,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = EstadoRede), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn salvar_rede(
    State(e): State<Estado>,
    Logado(s): Logado,
    CorpoInteiro(c): CorpoInteiro<ConfigRede>,
) -> Res<Json<EstadoRede>> {
    s.exigir(Permissao::UsuarioGerir)?;
    rede::salvar_config(&e.banco, &c, &s.autor()).await?;
    Ok(Json(estado(&e).await?))
}

/// O certificado da autoridade desta instalacao (`gaiacrm360-autoridade.crt`), para instalar nos computadores da
/// equipe. Aberto: o certificado nao e' segredo (a chave fica no banco). 404 antes de o uso pela rede ser ligado a
/// primeira vez.
#[utoipa::path(get, path = "/rede/autoridade.crt", tag = "rede",
    responses((status = 200, description = "O certificado, em PEM", content_type = "application/x-x509-ca-cert"),
        (status = 404, body = Envelope)))]
async fn autoridade(State(e): State<Estado>) -> Res<Response> {
    let der = rede::autoridade(&e.banco)
        .await?
        .ok_or(Erro::NaoEncontrado)?;
    let mut r = rede::pem(&der).into_response();
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/x-x509-ca-cert"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"gaiacrm360-autoridade.crt\""),
    );
    Ok(r)
}
