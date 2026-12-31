// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Campos customizados: a configuracao (so' o administrador muda). O valor vai e volta com a ficha
//! (`PessoaEntrada.campos`, `Ficha.campos`).

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::campo;
use crm360_tipos::acesso::Permissao;
use crm360_tipos::campo::{AlteraCampo, BuscaCampos, Campos, NovoCampo, OrdemCampos};
use crm360_tipos::erro::Envelope;
use crm360_tipos::pessoa::Revisao;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::{Consulta, Criado};
use crate::caminho::Caminho;
use crate::erro::{Corpo, CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(listar_campos, criar_campo))
        .routes(routes!(ordenar_campos))
        .routes(routes!(alterar_campo, apagar_campo))
}

/// Os campos do alvo: os ativos na ordem, depois os desativados, cada um com quantas fichas tem valor.
#[utoipa::path(get, path = "/campos", tag = "pessoas", params(BuscaCampos),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Campos), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar_campos(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(q): Consulta<BuscaCampos>,
) -> Res<Json<Campos>> {
    s.exigir(Permissao::PessoaLer)?;
    Ok(Json(campo::listar(&e.banco, q.alvo).await?))
}

/// Cria um campo, ativo, no fim da lista. A chave nasce do rotulo.
#[utoipa::path(post, path = "/campos", tag = "pessoas", request_body = NovoCampo,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Criado), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_campo(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(n): Corpo<NovoCampo>,
) -> Res<(StatusCode, Json<Criado>)> {
    s.exigir(Permissao::CampoConfigurar)?;
    let id = campo::criar(&e.banco, &n, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(Criado { id })))
}

/// A ordem nova dos campos ativos (todos, cada um uma vez).
#[utoipa::path(put, path = "/campos/ordem", tag = "pessoas", request_body = OrdemCampos,
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope, description = "campo.ordem_invalida; geral.conflito (a ordem mudou no meio)"),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn ordenar_campos(
    State(e): State<Estado>,
    Logado(s): Logado,
    CorpoInteiro(o): CorpoInteiro<OrdemCampos>,
) -> Res<StatusCode> {
    s.exigir(Permissao::CampoConfigurar)?;
    campo::ordenar(&e.banco, &o, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Altera o campo: rotulo, ajuda, obrigatorio, sensivel, ativo, opcoes (a opcao que sai da lista se arquiva) e o tipo
/// (so' sem valor).
#[utoipa::path(put, path = "/campos/{id}", tag = "pessoas", request_body = AlteraCampo,
    params(("id" = i64, Path, description = "Id do campo")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_campo(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(a): CorpoInteiro<AlteraCampo>,
) -> Res<StatusCode> {
    s.exigir(Permissao::CampoConfigurar)?;
    campo::alterar(&e.banco, id, &a, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Apaga o campo: so' sem valor em ficha nenhuma (com valor, desative).
#[utoipa::path(delete, path = "/campos/{id}", tag = "pessoas",
    params(("id" = i64, Path, description = "Id do campo"), Revisao),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope, description = "campo.com_valor ou geral.conflito"),
        (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn apagar_campo(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(r): Consulta<Revisao>,
) -> Res<StatusCode> {
    s.exigir(Permissao::CampoConfigurar)?;
    campo::apagar(&e.banco, id, r.rev, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}
