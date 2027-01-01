// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Avisos para outro sistema (webhook de saida): destinos, segredo, Testar, tentativas e reenvio. So' o
//! administrador. O endereco e' conferido aqui antes de gravar (a rede segura da borda) e de novo a cada envio.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::erro::Erro;
use crm360_core::mensagens::{self, Idioma};
use crm360_core::saida::{self, Desfecho};
use crm360_core::{evento, tempo};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::entrada::SegredoGirado;
use crm360_tipos::erro::Envelope;
use crm360_tipos::pessoa::Revisao;
use crm360_tipos::saida::{
    AlteraDestino, Destino, DestinoCriado, EventoAssinavel, NovoDestino, Reenviadas, Tentativa,
    TesteSaida,
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::Consulta;
use crate::caminho::Caminho;
use crate::erro::{Corpo, CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(destinos, criar_destino))
        .routes(routes!(eventos_assinaveis))
        .routes(routes!(um_destino, alterar_destino, excluir_destino))
        .routes(routes!(girar_segredo_do_destino))
        .routes(routes!(testar_destino))
        .routes(routes!(tentativas_do_destino))
        .routes(routes!(reenviar_entrega))
        .routes(routes!(reenviar_todas_do_destino))
}

fn conferir(e: &Estado, url: &str, rede_interna: bool) -> Result<(), Erro> {
    let local = e.saida.as_ref().is_some_and(|s| s.local());
    crm360_saida::rede::conferir_url(url, rede_interna, local)
        .map(|_| ())
        .map_err(|c| Erro::campo("url", c))
}

/// Os destinos.
#[utoipa::path(get, path = "/saidas", tag = "saida",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Destino>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn destinos(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Vec<Destino>>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    Ok(Json(saida::listar(&e.banco, tempo::agora()).await?))
}

/// Os tipos de evento que um destino pode assinar, com o texto da tela.
#[utoipa::path(get, path = "/saidas/eventos", tag = "saida",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<EventoAssinavel>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn eventos_assinaveis(Logado(s): Logado) -> Res<Json<Vec<EventoAssinavel>>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    Ok(Json(
        saida::TIPOS
            .iter()
            .map(|t| EventoAssinavel {
                tipo: (*t).to_string(),
                texto: mensagens::texto(&evento::codigo_do_texto(t), Idioma::PtBr).to_string(),
            })
            .collect(),
    ))
}

/// Cria um destino, DESLIGADO. O segredo de assinatura vem nesta resposta e nao aparece de novo.
#[utoipa::path(post, path = "/saidas", tag = "saida", request_body = NovoDestino,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = DestinoCriado), (status = 409, body = Envelope), (status = 422, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_destino(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(n): Corpo<NovoDestino>,
) -> Res<(StatusCode, Json<DestinoCriado>)> {
    s.exigir(Permissao::IntegracaoGerir)?;
    conferir(&e, &n.url, n.rede_interna)?;
    let c = saida::criar(&e.banco, &n, &s.autor(), tempo::agora()).await?;
    Ok((StatusCode::CREATED, Json(c)))
}

/// Um destino.
#[utoipa::path(get, path = "/saidas/{id}", tag = "saida",
    params(("id" = i64, Path, description = "Id do destino")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Destino), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn um_destino(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Destino>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    Ok(Json(saida::por_id(&e.banco, id, tempo::agora()).await?))
}

/// Muda o destino. Ligar de novo zera as falhas e comeca do evento mais novo; desligar cancela o que esperava.
#[utoipa::path(put, path = "/saidas/{id}", tag = "saida", request_body = AlteraDestino,
    params(("id" = i64, Path, description = "Id do destino")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Destino), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_destino(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(a): CorpoInteiro<AlteraDestino>,
) -> Res<Json<Destino>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    conferir(&e, &a.url, a.rede_interna)?;
    Ok(Json(
        saida::alterar(&e.banco, id, &a, &s.autor(), tempo::agora()).await?,
    ))
}

/// Exclui o destino e cancela o que esperava.
#[utoipa::path(delete, path = "/saidas/{id}", tag = "saida",
    params(("id" = i64, Path, description = "Id do destino"), Revisao),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn excluir_destino(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(r): Consulta<Revisao>,
) -> Res<StatusCode> {
    s.exigir(Permissao::IntegracaoGerir)?;
    saida::excluir(&e.banco, id, r.rev, &s.autor(), tempo::agora()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Gira o segredo: o novo vem nesta resposta; o anterior ainda assina junto por 24 horas.
#[utoipa::path(post, path = "/saidas/{id}/segredo", tag = "saida", request_body = Revisao,
    params(("id" = i64, Path, description = "Id do destino")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = SegredoGirado), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn girar_segredo_do_destino(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(r): Corpo<Revisao>,
) -> Res<Json<SegredoGirado>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    Ok(Json(
        saida::girar_segredo(&e.banco, id, r.rev, &s.autor(), tempo::agora()).await?,
    ))
}

/// O botao Testar: envia agora um aviso `teste` de verdade, assinado, uma tentativa so' (mesmo com o destino
/// desligado). A tentativa fica no registro do destino.
#[utoipa::path(post, path = "/saidas/{id}/testar", tag = "saida",
    params(("id" = i64, Path, description = "Id do destino")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = TesteSaida), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn testar_destino(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<TesteSaida>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    let envio = e.saida.as_ref().ok_or(Erro::Conflito("saida.sem_rede"))?;
    let (d, t) = crm360_saida::testar(&e.banco, envio, id).await?;
    Ok(Json(TesteSaida {
        ok: d == Desfecho::Entregue,
        resposta: t.resposta.map(i64::from),
        codigo: t.codigo.to_string(),
        duracao_ms: t.duracao_ms,
    }))
}

/// As tentativas mais novas do destino (as 200 que o registro guarda, no maximo).
#[utoipa::path(get, path = "/saidas/{id}/tentativas", tag = "saida",
    params(("id" = i64, Path, description = "Id do destino")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Tentativa>), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn tentativas_do_destino(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Vec<Tentativa>>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    saida::por_id(&e.banco, id, tempo::agora()).await?;
    Ok(Json(
        saida::tentativas(&e.banco, id, saida::REGISTRO_MAX).await?,
    ))
}

/// Poe de novo na fila uma entrega que falhou ou foi cancelada (o mesmo id de mensagem: o outro sistema descarta a
/// repetida). So' com o destino ligado.
#[utoipa::path(post, path = "/saidas/entregas/{id}/reenviar", tag = "saida",
    params(("id" = i64, Path, description = "Id da entrega")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn reenviar_entrega(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<StatusCode> {
    s.exigir(Permissao::IntegracaoGerir)?;
    saida::reenviar(&e.banco, id, tempo::agora()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Poe na fila, para ja', tudo o que nao chegou a este destino nos ultimos 30 dias (os mesmos ids de mensagem). So' com
/// o destino ligado.
#[utoipa::path(post, path = "/saidas/{id}/reenviar", tag = "saida",
    params(("id" = i64, Path, description = "Id do destino")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Reenviadas), (status = 404, body = Envelope), (status = 409, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn reenviar_todas_do_destino(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Reenviadas>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    let entregas = saida::reenviar_todas(&e.banco, id, &s.autor(), tempo::agora()).await?;
    Ok(Json(Reenviadas { entregas }))
}
