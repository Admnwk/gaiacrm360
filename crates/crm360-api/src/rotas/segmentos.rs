// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Segmentos: a pergunta salva sobre as pessoas. Quem le a lista de pessoas cria os seus e roda os prontos e os
//! compartilhados; so' quem criou altera; o administrador arquiva o compartilhado de outro. A lista do segmento e'
//! `GET /pessoas?segmento_id=`.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::{segmento, tempo};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::pessoa::Revisao;
use crm360_tipos::segmento::{
    AlteraSegmento, ContagemSegmento, Definicao, NovoSegmento, Segmentos,
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::{Consulta, Criado};
use crate::caminho::Caminho;
use crate::erro::{Corpo, CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(listar_segmentos, criar_segmento))
        .routes(routes!(contar))
        .routes(routes!(alterar_segmento, arquivar_segmento))
}

/// Os segmentos que quem pede ve (os prontos, os seus e os compartilhados), cada um com quantas pessoas atendem
/// agora, com a permissao e a mascara de quem pede. O que nao roda vem sem a contagem e com o problema.
#[utoipa::path(get, path = "/segmentos", tag = "pessoas",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Segmentos), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar_segmentos(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Segmentos>> {
    s.exigir(Permissao::PessoaLer)?;
    Ok(Json(
        segmento::listar(&e.banco, &s.quem(), tempo::agora()).await?,
    ))
}

/// Cria um segmento de quem pede (pessoal, ou para todos com `compartilhado`).
#[utoipa::path(post, path = "/segmentos", tag = "pessoas", request_body = NovoSegmento,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Criado), (status = 409, body = Envelope, description = "segmento.limite"),
        (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_segmento(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(n): Corpo<NovoSegmento>,
) -> Res<(StatusCode, Json<Criado>)> {
    s.exigir(Permissao::PessoaLer)?;
    let id = segmento::criar(&e.banco, &n, &s.quem(), &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(Criado { id })))
}

/// Quantas pessoas atendem a pergunta em edicao, sem salvar (a mesma conferencia de salvar).
#[utoipa::path(post, path = "/segmentos/contagem", tag = "pessoas", request_body = Definicao,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ContagemSegmento), (status = 422, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn contar(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(d): Corpo<Definicao>,
) -> Res<Json<ContagemSegmento>> {
    s.exigir(Permissao::PessoaLer)?;
    let pessoas = segmento::contar(&e.banco, &d, &s.quem(), tempo::agora()).await?;
    Ok(Json(ContagemSegmento { pessoas }))
}

/// Altera o segmento inteiro (so' quem criou), conferindo a versao lida. O pronto nao se altera.
#[utoipa::path(put, path = "/segmentos/{id}", tag = "pessoas", request_body = AlteraSegmento,
    params(("id" = i64, Path, description = "Id do segmento")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204),
        (status = 409, body = Envelope, description = "geral.conflito ou segmento.pronto"),
        (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_segmento(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(a): CorpoInteiro<AlteraSegmento>,
) -> Res<StatusCode> {
    s.exigir(Permissao::PessoaLer)?;
    segmento::alterar(&e.banco, id, &a, &s.quem(), &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Arquiva o segmento (some da lista e libera o nome): quem criou, ou o administrador no compartilhado de outro.
#[utoipa::path(delete, path = "/segmentos/{id}", tag = "pessoas",
    params(("id" = i64, Path, description = "Id do segmento"), Revisao),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204),
        (status = 409, body = Envelope, description = "geral.conflito ou segmento.pronto"),
        (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn arquivar_segmento(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(r): Consulta<Revisao>,
) -> Res<StatusCode> {
    s.exigir(Permissao::PessoaLer)?;
    segmento::arquivar(&e.banco, id, r.rev, &s.quem(), &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}
