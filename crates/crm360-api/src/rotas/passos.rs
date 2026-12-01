// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os primeiros passos de quem configura o sistema e os dados de exemplo.

use axum::extract::State;
use axum::Json;
use crm360_core::{exemplo, passos, tempo};
use crm360_tipos::acesso::{Permissao, PrimeirosPassos};
use crm360_tipos::erro::Envelope;
use crm360_tipos::exemplo::{Exemplos, RemoverExemplos};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::erro::{Corpo, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(primeiros_passos))
        .routes(routes!(exemplos, carregar_exemplos))
        .routes(routes!(remover_exemplos))
}

/// O que ja' foi feito dos primeiros passos (equipe, pessoas, negocios), tirado do banco. So' para quem gere usuarios.
#[utoipa::path(get, path = "/primeiros-passos", tag = "usuarios",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = PrimeirosPassos), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn primeiros_passos(
    State(e): State<Estado>,
    Logado(s): Logado,
) -> Res<Json<PrimeirosPassos>> {
    s.exigir(Permissao::UsuarioGerir)?;
    Ok(Json(passos::situacao(&e.banco).await?))
}

/// Quantos dados de exemplo estao no sistema e quais ja' foram mexidos (a previa de "Remover exemplos").
#[utoipa::path(get, path = "/exemplos", tag = "usuarios",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Exemplos), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn exemplos(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Exemplos>> {
    s.exigir(Permissao::ExemploGerir)?;
    Ok(Json(exemplo::situacao(&e.banco).await?))
}

/// Carrega os dados de exemplo (fichas, negocios e tarefas ficticios, marcados) numa transacao; as tarefas ficam
/// com quem carregou. Ja' carregados: `exemplo.ja_carregado`.
#[utoipa::path(post, path = "/exemplos", tag = "usuarios",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Exemplos),
        (status = 409, body = Envelope, description = "exemplo.ja_carregado"),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn carregar_exemplos(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Exemplos>> {
    s.exigir(Permissao::ExemploGerir)?;
    Ok(Json(
        exemplo::carregar(&e.banco, &s.autor(), tempo::agora()).await?,
    ))
}

/// Remove os dados de exemplo (exclusao logica, numa transacao) com as contagens que a confirmacao mostrou; se
/// mudaram, nada sai (`exemplo.mudou`). O dado real nao e' tocado.
#[utoipa::path(post, path = "/exemplos/remover", tag = "usuarios", request_body = RemoverExemplos,
    security(("cookie" = []), ("token" = [])),
    responses((status = 204),
        (status = 409, body = Envelope, description = "exemplo.mudou"),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn remover_exemplos(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(r): Corpo<RemoverExemplos>,
) -> Res<axum::http::StatusCode> {
    s.exigir(Permissao::ExemploGerir)?;
    exemplo::remover(&e.banco, &r, &s.autor(), tempo::agora()).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}
