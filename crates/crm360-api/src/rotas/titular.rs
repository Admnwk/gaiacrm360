// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Direitos do titular: os pedidos com prazo, a exportacao de tudo o que o sistema tem da pessoa e a anonimizacao
//! (previa e confirmacao).

use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use crm360_core::{tempo, titular};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::titular::{
    Anonimizacao, BuscaExportacao, BuscaPedidos, FormatoExportacao, NovoPedido, Pedido,
    PedidoAnonimizacao, Pedidos, PrazoTitular, PreviaAnonimizacao, RespostaPedido,
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::erro::{Corpo, CorpoInteiro, Res};
use crate::logado::Logado;
use crate::rotas::Consulta;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(listar_pedidos))
        .routes(routes!(ler_prazo, salvar_prazo))
        .routes(routes!(pedidos_da_pessoa, abrir_pedido))
        .routes(routes!(responder_pedido))
        .routes(routes!(exportar_pessoa))
        .routes(routes!(previa_anonimizacao, anonimizar_pessoa))
}

/// Os pedidos do titular num estado (abertos, sem filtro: do prazo mais curto ao mais longo), com quantos estao
/// abertos e atrasados.
#[utoipa::path(get, path = "/titular/pedidos", tag = "titular", params(BuscaPedidos),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Pedidos), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar_pedidos(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(b): Consulta<BuscaPedidos>,
) -> Res<Json<Pedidos>> {
    s.exigir(Permissao::TitularAtender)?;
    Ok(Json(
        titular::pedidos(&e.banco, b.estado.unwrap_or_default(), tempo::agora()).await?,
    ))
}

/// Quantos dias corridos a organizacao tem para responder (15 se ninguem mudou).
#[utoipa::path(get, path = "/titular/prazo", tag = "titular",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = PrazoTitular), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn ler_prazo(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<PrazoTitular>> {
    s.exigir(Permissao::TitularAtender)?;
    Ok(Json(titular::prazo(&e.banco).await?))
}

/// Muda o prazo (1 a 30 dias). Vale para os pedidos registrados depois; os abertos guardam o prazo deles.
#[utoipa::path(put, path = "/titular/prazo", tag = "titular", request_body = PrazoTitular,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = PrazoTitular), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn salvar_prazo(
    State(e): State<Estado>,
    Logado(s): Logado,
    CorpoInteiro(p): CorpoInteiro<PrazoTitular>,
) -> Res<Json<PrazoTitular>> {
    s.exigir(Permissao::TitularAtender)?;
    Ok(Json(titular::salvar_prazo(&e.banco, p, &s.autor()).await?))
}

/// Os pedidos da pessoa (de todas as fichas dela, inclusive as mescladas), do mais novo ao mais velho.
#[utoipa::path(get, path = "/pessoas/{id}/pedidos", tag = "titular",
    params(("id" = i64, Path, description = "A pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Pedido>), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn pedidos_da_pessoa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Path(id): Path<i64>,
) -> Res<Json<Vec<Pedido>>> {
    s.exigir(Permissao::TitularAtender)?;
    Ok(Json(
        titular::da_pessoa(&e.banco, id, tempo::agora()).await?,
    ))
}

/// Registra um pedido do titular. O prazo conta do dia em que o pedido chegou (vazio = hoje).
#[utoipa::path(post, path = "/pessoas/{id}/pedidos", tag = "titular", request_body = NovoPedido,
    params(("id" = i64, Path, description = "A pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Pedido), (status = 404, body = Envelope), (status = 409, body = Envelope),
        (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn abrir_pedido(
    State(e): State<Estado>,
    Logado(s): Logado,
    Path(id): Path<i64>,
    Corpo(n): Corpo<NovoPedido>,
) -> Res<(StatusCode, Json<Pedido>)> {
    s.exigir(Permissao::TitularAtender)?;
    let p = titular::abrir_pedido(&e.banco, id, &n, &s.autor(), tempo::agora()).await?;
    Ok((StatusCode::CREATED, Json(p)))
}

/// Atende ou recusa (com o motivo) o pedido aberto. A eliminacao so' se atende pela anonimizacao (409).
#[utoipa::path(post, path = "/titular/pedidos/{id}/resposta", tag = "titular", request_body = RespostaPedido,
    params(("id" = i64, Path, description = "O pedido")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Pedido), (status = 404, body = Envelope), (status = 409, body = Envelope),
        (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn responder_pedido(
    State(e): State<Estado>,
    Logado(s): Logado,
    Path(id): Path<i64>,
    Corpo(r): Corpo<RespostaPedido>,
) -> Res<Json<Pedido>> {
    s.exigir(Permissao::TitularAtender)?;
    Ok(Json(
        titular::responder(&e.banco, id, &r, &s.autor(), tempo::agora()).await?,
    ))
}

/// Tudo o que o sistema tem da pessoa (todas as fichas dela), para entregar a ela: JSON por tabela (portabilidade)
/// ou planilha com uma linha por campo. Leva o dado pessoal sem mascara e fica na trilha.
#[utoipa::path(get, path = "/pessoas/{id}/exportacao", tag = "titular", params(BuscaExportacao,
        ("id" = i64, Path, description = "A pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, description = "JSON (`formato=json`) ou CSV (`formato=csv`)",
            content_type = "application/json"),
        (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn exportar_pessoa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Path(id): Path<i64>,
    Consulta(b): Consulta<BuscaExportacao>,
) -> Res<Response> {
    s.exigir(Permissao::TitularAtender)?;
    s.exigir(Permissao::DadoPessoalVer)?;
    let formato = b.formato.unwrap_or_default();
    let texto = titular::exportar(&e.banco, id, formato, &s.autor(), tempo::agora()).await?;
    let (tipo, extensao) = match formato {
        FormatoExportacao::Json => ("application/json; charset=utf-8", "json"),
        FormatoExportacao::Csv => ("text/csv; charset=utf-8", "csv"),
    };
    let mut r = texto.into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(tipo));
    if let Ok(v) =
        HeaderValue::from_str(&format!("attachment; filename=\"pessoa-{id}.{extensao}\""))
    {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok(r)
}

/// O que a anonimizacao da pessoa vai fazer: o que some, o que fica sem identificar e o que fica guardado. Nada e'
/// gravado.
#[utoipa::path(get, path = "/pessoas/{id}/anonimizacao", tag = "titular",
    params(("id" = i64, Path, description = "A pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = PreviaAnonimizacao), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn previa_anonimizacao(
    State(e): State<Estado>,
    Logado(s): Logado,
    Path(id): Path<i64>,
) -> Res<Json<PreviaAnonimizacao>> {
    s.exigir(Permissao::TitularAnonimizar)?;
    Ok(Json(titular::previa(&e.banco, id).await?))
}

/// Anonimiza a pessoa para atender o pedido de eliminacao aberto, conforme a previa vista (`hash`). Nao tem volta.
#[utoipa::path(post, path = "/pessoas/{id}/anonimizacao", tag = "titular", request_body = PedidoAnonimizacao,
    params(("id" = i64, Path, description = "A pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Anonimizacao), (status = 404, body = Envelope), (status = 409, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn anonimizar_pessoa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Path(id): Path<i64>,
    Corpo(p): Corpo<PedidoAnonimizacao>,
) -> Res<Json<Anonimizacao>> {
    s.exigir(Permissao::TitularAnonimizar)?;
    Ok(Json(
        titular::anonimizar(&e.banco, id, &p, &s.autor(), tempo::agora()).await?,
    ))
}
