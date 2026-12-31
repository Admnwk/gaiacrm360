// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Importacao de planilha (simular, importar, lotes, desfazer) e exportacao das pessoas.
//!
//! O arquivo chega em base64 dentro do JSON; estas rotas aceitam corpo maior que as outras (o arquivo vai ate'
//! 10 MB, que em base64 passa de 13 MB).

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use crm360_core::{importacao, tempo};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::importacao::{Desfeita, Importacao, Importada, PedidoImportacao, Simulacao};
use crm360_tipos::pessoa::Revisao;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::caminho::Caminho;
use crate::erro::{Corpo, Res};
use crate::logado::Logado;
use crate::Estado;

/// O maior corpo das rotas de importacao: o arquivo de 10 MB em base64 e o resto do JSON.
const CORPO_MAX: usize = 15 * 1024 * 1024;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    let grandes = OpenApiRouter::new()
        .routes(routes!(simular_importacao))
        .routes(routes!(lotes_importados, importar_planilha))
        .layer(DefaultBodyLimit::max(CORPO_MAX));
    OpenApiRouter::new()
        .merge(grandes)
        .routes(routes!(desfazer_importacao))
        .routes(routes!(exportar_pessoas))
}

/// Simula a importacao: a mesma conta de importar (cada linha vira ficha, e' duplicada ou tem erro), sem gravar
/// nada. Sem `mapa`, o campo de cada coluna e' sugerido pelo cabecalho.
#[utoipa::path(post, path = "/importacoes/simular", tag = "importacao", request_body = PedidoImportacao,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Simulacao), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn simular_importacao(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(p): Corpo<PedidoImportacao>,
) -> Res<Json<Simulacao>> {
    s.exigir(Permissao::PessoaImportar)?;
    Ok(Json(importacao::simular(&e.banco, &p, &s.autor()).await?))
}

/// Importa: grava as linhas boas numa transacao so' e registra o lote (que pode ser desfeito).
#[utoipa::path(post, path = "/importacoes", tag = "importacao", request_body = PedidoImportacao,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Importada), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn importar_planilha(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(p): Corpo<PedidoImportacao>,
) -> Res<(StatusCode, Json<Importada>)> {
    s.exigir(Permissao::PessoaImportar)?;
    let (id, conta) = importacao::importar(&e.banco, &p, &s.autor(), tempo::agora()).await?;
    let lote = importacao::lote(&e.banco, id).await?;
    Ok((StatusCode::CREATED, Json(Importada { lote, conta })))
}

/// Os lotes importados, do mais recente.
#[utoipa::path(get, path = "/importacoes", tag = "importacao",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Importacao>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn lotes_importados(
    State(e): State<Estado>,
    Logado(s): Logado,
) -> Res<Json<Vec<Importacao>>> {
    s.exigir(Permissao::PessoaImportar)?;
    Ok(Json(importacao::lotes(&e.banco).await?))
}

/// Desfaz o lote: exclui as fichas dele sem movimento depois da importacao; as com movimento ficam e voltam na
/// resposta.
#[utoipa::path(post, path = "/importacoes/{id}/desfazer", tag = "importacao", request_body = Revisao,
    params(("id" = i64, Path, description = "Id do lote")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Desfeita), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn desfazer_importacao(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(r): Corpo<Revisao>,
) -> Res<Json<Desfeita>> {
    s.exigir(Permissao::PessoaImportar)?;
    Ok(Json(
        importacao::desfazer(&e.banco, id, r.rev, &s.autor(), tempo::agora()).await?,
    ))
}

/// As pessoas em planilha CSV (`;`, UTF-8 com BOM), com o dado pessoal sem mascara. Fica na trilha.
#[utoipa::path(get, path = "/pessoas/exportar", tag = "importacao",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, description = "CSV", content_type = "text/csv"), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn exportar_pessoas(State(e): State<Estado>, Logado(s): Logado) -> Res<Response> {
    s.exigir(Permissao::PessoaExportar)?;
    s.exigir(Permissao::DadoPessoalVer)?;
    let csv = importacao::exportar(&e.banco, &s.autor(), tempo::agora()).await?;
    let mut r = csv.into_response();
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"pessoas.csv\""),
    );
    Ok(r)
}
