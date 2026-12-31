// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mescla de duas fichas da mesma pessoa: plano, mescla, as mesclas da ficha e desfazer.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::{mescla, tempo};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::mescla::{Mescla, MesclaDesfeita, PedidoMescla, PlanoMescla};
use crm360_tipos::pessoa::Revisao;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::Criado;
use crate::caminho::Caminho;
use crate::erro::{Corpo, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(plano_da_mescla))
        .routes(routes!(mesclar_fichas))
        .routes(routes!(mesclas_da_ficha))
        .routes(routes!(desfazer_mescla))
}

/// O plano: os campos que diferem (com o sugerido ou a escolha enviada), o que passa de uma ficha para a outra e,
/// se nao da' para mesclar, por que. O `hash` vai junto na mescla.
#[utoipa::path(post, path = "/mescla/plano", tag = "pessoas", request_body = PedidoMescla,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = PlanoMescla), (status = 404, body = Envelope), (status = 422, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn plano_da_mescla(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(p): Corpo<PedidoMescla>,
) -> Res<Json<PlanoMescla>> {
    s.exigir(Permissao::PessoaMesclar)?;
    Ok(Json(mescla::planejar(&e.banco, &p).await?))
}

/// Mescla conforme o plano visto (`hash`): a ficha que sai e' excluida e o que era dela passa para a que fica.
/// Fichas que mudaram no meio = 409 `mescla.plano_mudou`; documentos ou tipos diferentes = 409.
#[utoipa::path(post, path = "/mescla", tag = "pessoas", request_body = PedidoMescla,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Criado), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn mesclar_fichas(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(p): Corpo<PedidoMescla>,
) -> Res<(StatusCode, Json<Criado>)> {
    s.exigir(Permissao::PessoaMesclar)?;
    let id = mescla::mesclar(&e.banco, &p, &s.autor(), tempo::agora()).await?;
    Ok((StatusCode::CREATED, Json(Criado { id })))
}

/// As mesclas em que a ficha ficou, da mais recente (as desfeitas tambem).
#[utoipa::path(get, path = "/pessoas/{id}/mesclas", tag = "pessoas",
    params(("id" = i64, Path, description = "Id da pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Mescla>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn mesclas_da_ficha(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Vec<Mescla>>> {
    s.exigir(Permissao::PessoaLer)?;
    Ok(Json(mescla::da_ficha(&e.banco, id).await?))
}

/// Desfaz a mescla: a ficha que saiu volta com o que ainda esta na que ficou; campos que mudaram depois ficam e
/// voltam na resposta.
#[utoipa::path(post, path = "/mescla/{id}/desfazer", tag = "pessoas", request_body = Revisao,
    params(("id" = i64, Path, description = "Id da mescla")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = MesclaDesfeita), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn desfazer_mescla(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(r): Corpo<Revisao>,
) -> Res<Json<MesclaDesfeita>> {
    s.exigir(Permissao::PessoaMesclar)?;
    Ok(Json(
        mescla::desfazer(&e.banco, id, r.rev, &s.autor(), tempo::agora()).await?,
    ))
}
