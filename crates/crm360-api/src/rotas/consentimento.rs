// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Finalidades (base legal e registro da operacao), o texto de cada uma e o consentimento da pessoa.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::consentimento;
use crm360_tipos::acesso::Permissao;
use crm360_tipos::consentimento::{
    AlteraFinalidade, ConsentimentosDaPessoa, Finalidade, NovaFinalidade, NovoConsentimento,
    NovoTermo, Registro, Termo,
};
use crm360_tipos::erro::Envelope;
use crm360_tipos::pessoa::Gravado;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::caminho::Caminho;
use crate::erro::{Corpo, CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(listar_finalidades, criar_finalidade))
        .routes(routes!(alterar_finalidade))
        .routes(routes!(termos_da_finalidade, publicar_termo))
        .routes(routes!(consentimentos_da_pessoa, registrar_consentimento))
}

/// As finalidades, com a base legal, o registro da operacao (LGPD art. 37) e o texto vigente de cada uma.
#[utoipa::path(get, path = "/finalidades", tag = "consentimento",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Finalidade>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar_finalidades(
    State(e): State<Estado>,
    Logado(s): Logado,
) -> Res<Json<Vec<Finalidade>>> {
    s.exigir(Permissao::PessoaLer)?;
    Ok(Json(consentimento::finalidades(&e.banco).await?))
}

/// Cria uma finalidade da organizacao.
#[utoipa::path(post, path = "/finalidades", tag = "consentimento", request_body = NovaFinalidade,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Finalidade), (status = 422, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_finalidade(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(n): Corpo<NovaFinalidade>,
) -> Res<(StatusCode, Json<Finalidade>)> {
    s.exigir(Permissao::FinalidadeGerir)?;
    let f = consentimento::criar_finalidade(&e.banco, &n, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(f)))
}

/// Muda uma finalidade. As da instalacao nao se desligam; o marketing e' sempre por consentimento.
#[utoipa::path(put, path = "/finalidades/{id}", tag = "consentimento", request_body = AlteraFinalidade,
    params(("id" = i64, Path, description = "A finalidade")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Gravado), (status = 404, body = Envelope), (status = 409, body = Envelope),
        (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_finalidade(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(a): CorpoInteiro<AlteraFinalidade>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::FinalidadeGerir)?;
    Ok(Json(
        consentimento::alterar_finalidade(&e.banco, id, &a, &s.autor()).await?,
    ))
}

/// Todas as versoes do texto da finalidade, da mais nova a mais velha, com a impressao SHA-256 de cada uma.
#[utoipa::path(get, path = "/finalidades/{id}/termos", tag = "consentimento",
    params(("id" = i64, Path, description = "A finalidade")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Termo>), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn termos_da_finalidade(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Vec<Termo>>> {
    s.exigir(Permissao::PessoaLer)?;
    Ok(Json(consentimento::termos(&e.banco, id).await?))
}

/// Publica uma versao nova do texto. A versao anterior fica guardada para sempre; `versao_atual` diferente da
/// vigente = 409.
#[utoipa::path(post, path = "/finalidades/{id}/termos", tag = "consentimento", request_body = NovoTermo,
    params(("id" = i64, Path, description = "A finalidade")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Termo), (status = 404, body = Envelope), (status = 409, body = Envelope),
        (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn publicar_termo(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(n): Corpo<NovoTermo>,
) -> Res<(StatusCode, Json<Termo>)> {
    s.exigir(Permissao::FinalidadeGerir)?;
    let t = consentimento::publicar_termo(&e.banco, id, &n, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(t)))
}

/// O consentimento da pessoa em cada finalidade que depende dele, e o historico.
#[utoipa::path(get, path = "/pessoas/{id}/consentimentos", tag = "consentimento",
    params(("id" = i64, Path, description = "A pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ConsentimentosDaPessoa), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn consentimentos_da_pessoa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<ConsentimentosDaPessoa>> {
    s.exigir(Permissao::PessoaLer)?;
    Ok(Json(consentimento::da_pessoa(&e.banco, id).await?))
}

/// Registra que a pessoa consentiu (com o texto vigente que ouviu ou leu) ou revogou (com o motivo).
#[utoipa::path(post, path = "/pessoas/{id}/consentimentos", tag = "consentimento", request_body = NovoConsentimento,
    params(("id" = i64, Path, description = "A pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Registro), (status = 404, body = Envelope), (status = 409, body = Envelope),
        (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn registrar_consentimento(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(n): Corpo<NovoConsentimento>,
) -> Res<(StatusCode, Json<Registro>)> {
    s.exigir(Permissao::PessoaEscrever)?;
    let r = consentimento::registrar(&e.banco, id, &n, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(r)))
}
