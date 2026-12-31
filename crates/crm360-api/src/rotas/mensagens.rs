// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mensagem pelo WhatsApp: os modelos (gestor e administrador mudam) e, na ficha, a previa, abrir a conversa e
//! marcar como enviada. O servidor nao envia nada: devolve o link `wa.me` depois de registrar.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::{mensagem, tempo, visto};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::mensagem::{
    AbrirConversa, AlteraModelo, BuscaPrevia, ConversaAberta, Modelos, NovoModelo, Previa,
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
        .routes(routes!(listar_modelos, criar_modelo))
        .routes(routes!(alterar_modelo))
        .routes(routes!(previa, abrir))
        .routes(routes!(enviada))
}

/// Os modelos de mensagem e as variaveis aceitas. Quem gere os modelos ve tambem os desativados.
#[utoipa::path(get, path = "/modelos", tag = "pessoas",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Modelos), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar_modelos(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Modelos>> {
    s.exigir(Permissao::PessoaLer)?;
    let todos = s.eu.perfil.pode(Permissao::ModeloGerir);
    Ok(Json(mensagem::modelos(&e.banco, todos).await?))
}

/// Cria um modelo, ativo. O texto so' aceita as variaveis da lista.
#[utoipa::path(post, path = "/modelos", tag = "pessoas", request_body = NovoModelo,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Criado), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_modelo(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(n): Corpo<NovoModelo>,
) -> Res<(StatusCode, Json<Criado>)> {
    s.exigir(Permissao::ModeloGerir)?;
    let id = mensagem::criar_modelo(&e.banco, &n, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(Criado { id })))
}

/// Altera o modelo inteiro (nome, finalidade, texto, ativo), conferindo a versao lida.
#[utoipa::path(put, path = "/modelos/{id}", tag = "pessoas", request_body = AlteraModelo,
    params(("id" = i64, Path, description = "Id do modelo")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_modelo(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(a): CorpoInteiro<AlteraModelo>,
) -> Res<StatusCode> {
    s.exigir(Permissao::ModeloGerir)?;
    mensagem::alterar_modelo(&e.banco, id, &a, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Antes de abrir a conversa: os numeros da ficha que abrem WhatsApp, os modelos com o bloqueio de cada um e o texto
/// do modelo escolhido. Leva o numero e o nome: so' para quem escreve na ficha e ve dado pessoal (fica em quem viu).
#[utoipa::path(get, path = "/pessoas/{id}/whatsapp", tag = "pessoas",
    params(("id" = i64, Path, description = "Id da pessoa"), BuscaPrevia),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Previa), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn previa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(q): Consulta<BuscaPrevia>,
) -> Res<Json<Previa>> {
    s.exigir(Permissao::PessoaEscrever)?;
    s.exigir(Permissao::DadoPessoalVer)?;
    let p = mensagem::previa(&e.banco, id, q.modelo, &s.autor()).await?;
    visto::ficha(&e.banco, s.eu.id, id, tempo::agora()).await?;
    Ok(Json(p))
}

/// Abre a conversa: confere o numero, o modelo, o consentimento da finalidade e o texto, registra na linha do tempo
/// (sem o texto nem o numero) e so' entao devolve o link `wa.me`.
#[utoipa::path(post, path = "/pessoas/{id}/whatsapp", tag = "pessoas", request_body = AbrirConversa,
    params(("id" = i64, Path, description = "Id da pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = ConversaAberta),
        (status = 409, body = Envelope, description = "mensagem.sem_consentimento"),
        (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn abrir(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(a): Corpo<AbrirConversa>,
) -> Res<(StatusCode, Json<ConversaAberta>)> {
    s.exigir(Permissao::PessoaEscrever)?;
    s.exigir(Permissao::DadoPessoalVer)?;
    let r = mensagem::abrir(&e.banco, id, &a, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(r)))
}

/// Marca que a mensagem da conversa aberta foi enviada: conta como contato com a pessoa, uma vez por conversa.
#[utoipa::path(post, path = "/pessoas/{id}/whatsapp/{evento}/enviada", tag = "pessoas",
    params(("id" = i64, Path, description = "Id da pessoa"),
        ("evento" = i64, Path, description = "Id do evento da conversa aberta")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Criado), (status = 409, body = Envelope, description = "mensagem.ja_enviada"),
        (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn enviada(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho((id, evento)): Caminho<(i64, i64)>,
) -> Res<(StatusCode, Json<Criado>)> {
    s.exigir(Permissao::PessoaEscrever)?;
    let r = mensagem::marcar_enviada(&e.banco, id, evento, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(Criado { id: r })))
}
