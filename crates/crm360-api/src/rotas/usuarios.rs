// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Usuarios (so' o perfil administrador).

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::usuario;
use crm360_tipos::acesso::{
    AlteraUsuario, NovoUsuario, Permissao, SenhaProvisoria, Usuario, UsuarioCriado,
};
use crm360_tipos::erro::Envelope;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::caminho::Caminho;
use crate::erro::{Corpo, CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(listar_usuarios, criar_usuario))
        .routes(routes!(um_usuario, alterar_usuario))
        .routes(routes!(redefinir_senha))
        .routes(routes!(desbloquear))
}

/// Todos os usuarios.
#[utoipa::path(get, path = "/usuarios", tag = "usuarios",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Usuario>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar_usuarios(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Vec<Usuario>>> {
    s.exigir(Permissao::UsuarioGerir)?;
    Ok(Json(usuario::listar(&e.banco).await?))
}

/// Cria o usuario com senha provisoria: ele troca no primeiro acesso. Sem `senha`, o sistema sorteia e a devolve
/// UMA vez na resposta; com `senha`, a resposta nao a repete.
#[utoipa::path(post, path = "/usuarios", tag = "usuarios", request_body = NovoUsuario,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = UsuarioCriado), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_usuario(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(novo): Corpo<NovoUsuario>,
) -> Res<(StatusCode, Json<UsuarioCriado>)> {
    s.exigir(Permissao::UsuarioGerir)?;
    let criado = if novo.senha.is_empty() {
        let (id, senha) = usuario::criar_sorteando(
            &e.banco,
            &novo.login,
            &novo.nome,
            novo.perfil,
            &novo.email,
            &s.autor(),
        )
        .await?;
        UsuarioCriado {
            id,
            senha: Some(senha),
        }
    } else {
        let id = usuario::criar(&e.banco, novo, &s.autor()).await?;
        UsuarioCriado { id, senha: None }
    };
    Ok((StatusCode::CREATED, Json(criado)))
}

/// Um usuario.
#[utoipa::path(get, path = "/usuarios/{id}", tag = "usuarios", params(("id" = i64, Path, description = "Id do usuario")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Usuario), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn um_usuario(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Usuario>> {
    s.exigir(Permissao::UsuarioGerir)?;
    Ok(Json(usuario::por_id(&e.banco, id).await?))
}

/// Altera nome, perfil e situacao. Desativar ou mudar o perfil encerra as sessoes do usuario.
#[utoipa::path(put, path = "/usuarios/{id}", tag = "usuarios", request_body = AlteraUsuario,
    params(("id" = i64, Path, description = "Id do usuario")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 422, body = Envelope),
        (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_usuario(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(alt): CorpoInteiro<AlteraUsuario>,
) -> Res<StatusCode> {
    s.exigir(Permissao::UsuarioGerir)?;
    usuario::alterar(&e.banco, id, alt, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Sorteia uma senha provisoria (devolvida so' nesta resposta), encerra as sessoes e tira o bloqueio.
#[utoipa::path(post, path = "/usuarios/{id}/senha", tag = "usuarios",
    params(("id" = i64, Path, description = "Id do usuario")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = SenhaProvisoria), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn redefinir_senha(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<SenhaProvisoria>> {
    s.exigir(Permissao::UsuarioGerir)?;
    let senha = usuario::redefinir_senha(&e.banco, id, &s.autor()).await?;
    Ok(Json(SenhaProvisoria { senha }))
}

/// Tira o bloqueio por senha errada.
#[utoipa::path(post, path = "/usuarios/{id}/desbloqueio", tag = "usuarios",
    params(("id" = i64, Path, description = "Id do usuario")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn desbloquear(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<StatusCode> {
    s.exigir(Permissao::UsuarioGerir)?;
    usuario::desbloquear(&e.banco, id, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}
