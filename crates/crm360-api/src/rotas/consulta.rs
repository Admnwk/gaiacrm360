// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Consulta de CNPJ e CEP num servico publico: quem cadastra consulta (com limite por usuario); o administrador liga,
//! escolhe os servicos e testa. A consulta nao grava nada no cadastro.

use axum::extract::State;
use axum::Json;
use crm360_core::consulta;
use crm360_core::erro::Erro;
use crm360_tipos::acesso::Permissao;
use crm360_tipos::consulta::{
    ConfigConsulta, ConsultaCep, ConsultaCnpj, EstadoConsulta, PedidoConsulta, ProvedorConsulta,
    TesteConsulta,
};
use crm360_tipos::erro::Envelope;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::erro::{Corpo, CorpoInteiro, Recusa, Res, ResLimitada};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(estado_da_consulta))
        .routes(routes!(consultar_cnpj))
        .routes(routes!(consultar_cep))
        .routes(routes!(config_da_consulta, salvar_config_da_consulta))
        .routes(routes!(provedores_da_consulta))
        .routes(routes!(testar_consulta))
}

fn envio(e: &Estado) -> Result<&crm360_saida::consulta::Consulta, Erro> {
    e.consulta
        .as_deref()
        .ok_or(Erro::Conflito("consulta.sem_rede"))
}

fn conferir_limite(e: &Estado, usuario: Option<i64>) -> Result<(), Recusa> {
    e.limite_de_consulta
        .tentar(usuario.unwrap_or(0), std::time::Instant::now())
        .map_err(|falta| Recusa::Limite(Erro::Conflito("consulta.limite_local"), falta))
}

/// Se a consulta esta ligada (a tela de cadastro so' mostra o botao quando esta).
#[utoipa::path(get, path = "/consulta", tag = "consulta",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = EstadoConsulta), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn estado_da_consulta(
    State(e): State<Estado>,
    Logado(s): Logado,
) -> Res<Json<EstadoConsulta>> {
    s.exigir(Permissao::PessoaEscrever)?;
    let mut r = consulta::estado(&e.banco).await?;
    r.ativa &= e.consulta.is_some();
    Ok(Json(r))
}

/// Consulta um CNPJ (numerico ou alfanumerico, com digito verificador valido; CPF nunca). Devolve o que o servico
/// achou para a tela mostrar e a pessoa escolher usar; "nao encontrado", "limite" e "indisponivel" vem com 200.
#[utoipa::path(post, path = "/consulta/cnpj", tag = "consulta", request_body = PedidoConsulta,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ConsultaCnpj), (status = 409, body = Envelope), (status = 422, body = Envelope),
        (status = 429, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn consultar_cnpj(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(p): Corpo<PedidoConsulta>,
) -> ResLimitada<Json<ConsultaCnpj>> {
    s.exigir(Permissao::PessoaEscrever)?;
    consulta::chave_cnpj(&p.valor)?;
    let c = envio(&e)?;
    conferir_limite(&e, s.autor().usuario_id)?;
    Ok(Json(c.cnpj(&e.banco, &p.valor).await?))
}

/// Consulta um CEP (dentro da faixa de um estado).
#[utoipa::path(post, path = "/consulta/cep", tag = "consulta", request_body = PedidoConsulta,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ConsultaCep), (status = 409, body = Envelope), (status = 422, body = Envelope),
        (status = 429, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn consultar_cep(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(p): Corpo<PedidoConsulta>,
) -> ResLimitada<Json<ConsultaCep>> {
    s.exigir(Permissao::PessoaEscrever)?;
    consulta::chave_cep(&e.banco, &p.valor)?;
    let c = envio(&e)?;
    conferir_limite(&e, s.autor().usuario_id)?;
    Ok(Json(c.cep(&e.banco, &p.valor).await?))
}

/// A configuracao da consulta.
#[utoipa::path(get, path = "/consulta/config", tag = "consulta",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ConfigConsulta), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn config_da_consulta(
    State(e): State<Estado>,
    Logado(s): Logado,
) -> Res<Json<ConfigConsulta>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    Ok(Json(consulta::config(&e.banco).await?))
}

/// Liga ou desliga a consulta e escolhe os servicos, na ordem em que sao tentados.
#[utoipa::path(put, path = "/consulta/config", tag = "consulta", request_body = ConfigConsulta,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ConfigConsulta), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn salvar_config_da_consulta(
    State(e): State<Estado>,
    Logado(s): Logado,
    CorpoInteiro(c): CorpoInteiro<ConfigConsulta>,
) -> Res<Json<ConfigConsulta>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    Ok(Json(
        consulta::salvar_config(&e.banco, &c, &s.autor()).await?,
    ))
}

/// Os servicos que a consulta sabe usar, com o endereco de cada um.
#[utoipa::path(get, path = "/consulta/provedores", tag = "consulta",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<ProvedorConsulta>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn provedores_da_consulta(Logado(s): Logado) -> Res<Json<Vec<ProvedorConsulta>>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    Ok(Json(consulta::provedores()))
}

/// O botao Testar: consulta agora um CNPJ e um CEP publicos pelos servicos escolhidos (ligada ou nao, sem a memoria
/// local).
#[utoipa::path(post, path = "/consulta/testar", tag = "consulta",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = TesteConsulta), (status = 409, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn testar_consulta(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<TesteConsulta>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    let c = envio(&e)?;
    Ok(Json(c.testar(&e.banco).await?))
}
