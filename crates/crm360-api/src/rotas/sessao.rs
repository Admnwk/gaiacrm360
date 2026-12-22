// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Entrar, sair, quem sou eu e a troca da propria senha.

use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{AppendHeaders, IntoResponse};
use axum::Json;
use crm360_core::erro::Erro;
use crm360_core::{sessao, tempo, usuario};
use crm360_tipos::acesso::{AvisoEntrada, Entrar, Eu, SessaoAberta, TrocaSenha};
use crm360_tipos::erro::Envelope;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::IpCliente;
use crate::erro::{Corpo, CorpoInteiro, Recusa, Res, ResLimitada};
use crate::logado::{cookie, token, Logado};
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(entrar, sair))
        .routes(routes!(eu))
        .routes(routes!(trocar_senha))
        .routes(routes!(aviso))
}

/// Entra com login e senha. Grava o cookie da sessao e devolve tambem o token (para quem nao usa cookie).
/// Senha errada, login inexistente, usuario inativo e bloqueado dao a mesma resposta. O limite de tentativas conta
/// pelo endereco do cliente (atras do tunel local, o que o tunel informa), nao pelo par da conexao.
#[utoipa::path(post, path = "/sessao", tag = "sessao", request_body = Entrar,
    responses(
        (status = 200, body = SessaoAberta),
        (status = 401, body = Envelope, description = "sessao.credenciais"),
        (status = 429, body = Envelope, description = "sessao.muitas_tentativas"),
        (status = 422, body = Envelope)))]
async fn entrar(
    State(e): State<Estado>,
    IpCliente(ip): IpCliente,
    Corpo(pedido): Corpo<Entrar>,
) -> ResLimitada<impl IntoResponse> {
    if let Err(falta) = e
        .limite_de_entrada
        .tentar(crate::limite::chave(ip), std::time::Instant::now())
    {
        return Err(Recusa::Limite(
            Erro::NaoAutenticado("sessao.muitas_tentativas"),
            falta,
        ));
    }
    let aberta = sessao::entrar(&e.banco, &pedido, tempo::agora()).await?;
    Ok((
        AppendHeaders([(
            header::SET_COOKIE,
            cookie(&aberta.token, e.config.cookie_seguro),
        )]),
        Json(SessaoAberta {
            eu: aberta.eu,
            token: aberta.token,
        }),
    ))
}

/// Sai: encerra a sessao do pedido e apaga o cookie. Sem sessao, nao e' erro.
#[utoipa::path(delete, path = "/sessao", tag = "sessao", responses((status = 204)))]
async fn sair(State(e): State<Estado>, h: HeaderMap) -> Res<impl IntoResponse> {
    if let Some(t) = token(&h, e.config.cookie_seguro) {
        sessao::sair(&e.banco, t.texto()).await?;
    }
    Ok((
        StatusCode::NO_CONTENT,
        AppendHeaders([(header::SET_COOKIE, cookie("", e.config.cookie_seguro))]),
    ))
}

/// Quem esta logado. Responde tambem com senha provisoria (a interface leva para a troca).
#[utoipa::path(get, path = "/eu", tag = "sessao",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Eu), (status = 401, body = Envelope)))]
async fn eu(Logado(s): Logado) -> Json<Eu> {
    Json(s.eu)
}

/// Troca a propria senha. Encerra as outras sessoes do usuario; a deste pedido continua.
#[utoipa::path(put, path = "/eu/senha", tag = "sessao", request_body = TrocaSenha,
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 401, body = Envelope), (status = 422, body = Envelope)))]
async fn trocar_senha(
    State(e): State<Estado>,
    Logado(s): Logado,
    CorpoInteiro(troca): CorpoInteiro<TrocaSenha>,
) -> Res<StatusCode> {
    usuario::trocar_senha(&e.banco, &s, &troca).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// O aviso da tela de entrar, sem sessao. `senha_na_janela` so' e' `true` para quem esta no proprio computador do
/// servidor (pelo tunel, o endereco e' o do cliente, nao o local) e enquanto houver administrador com a senha
/// provisoria: quem chega pela rede nao fica sabendo nem que ela existe.
#[utoipa::path(get, path = "/sessao/aviso", tag = "sessao", responses((status = 200, body = AvisoEntrada)))]
async fn aviso(State(e): State<Estado>, IpCliente(ip): IpCliente) -> Res<Json<AvisoEntrada>> {
    let local = ip.is_some_and(|i| i.is_loopback());
    let senha_na_janela = local && usuario::admin_com_senha_provisoria(&e.banco).await?;
    Ok(Json(AvisoEntrada { senha_na_janela }))
}
