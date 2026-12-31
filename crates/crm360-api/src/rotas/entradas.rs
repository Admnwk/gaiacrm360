// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A fila de entrada, a triagem, os canais e o recebimento do envio assinado de outro sistema.
//!
//! O recebimento (`POST /entrada/webhook/{chave}`) e' a unica rota que muda algo sem sessao: quem prova quem manda e'
//! a assinatura. Ordem: limite por endereco (conta toda tentativa, ate' a de chave errada), canal ligado, corpo ate'
//! [`entrada::CORPO_MAX`] (recusado sem ler o resto), assinatura, so' entao o JSON.

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use crm360_core::erro::Erro;
use crm360_core::{entrada, tempo, visto};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::entrada::{
    Aceitar, AlteraOrigem, BuscaEntradas, ContagemEntradas, Decidida, Descartar, DescartarLote,
    Entrada, Envio, ItemEntrada, Juntar, NovaOrigem, Origem, OrigemCriada, Recebida, SegredoGirado,
    TesteCanal, TipoOrigem,
};
use crm360_tipos::erro::Envelope;
use crm360_tipos::pessoa::{Gravado, Pagina, Revisao};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::{Consulta, IpCliente};
use crate::caminho::Caminho;
use crate::erro::{Corpo, CorpoInteiro, ErroHttp, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(fila_de_entradas))
        .routes(routes!(contagem_de_entradas))
        .routes(routes!(uma_entrada))
        .routes(routes!(aceitar_entrada))
        .routes(routes!(juntar_entrada))
        .routes(routes!(descartar_entrada))
        .routes(routes!(descartar_entradas))
        .routes(routes!(reabrir_entrada))
        .routes(routes!(canais, criar_canal))
        .routes(routes!(alterar_canal))
        .routes(routes!(girar_segredo_do_canal))
        .routes(routes!(testar_canal))
        .routes(routes!(receber_webhook))
}

/// A fila: as entradas do estado pedido (sem filtro, as novas), da mais recente para a mais antiga. Nas novas, as
/// fichas parecidas e as outras entradas com o mesmo contato. Cada entrada que vem fica em "quem viu"; se o registro
/// falha, a fila nao sai.
#[utoipa::path(get, path = "/entradas", tag = "entradas", params(BuscaEntradas),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Pagina<Entrada>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn fila_de_entradas(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(b): Consulta<BuscaEntradas>,
) -> Res<Json<Pagina<Entrada>>> {
    s.exigir(Permissao::EntradaTriar)?;
    let p = entrada::listar(&e.banco, &b).await?;
    let ids: Vec<i64> = p.itens.iter().map(|x| x.id).collect();
    visto::entradas(&e.banco, s.eu.id, &ids, tempo::agora()).await?;
    Ok(Json(p))
}

/// Quantas entradas esperam decisao (o numero do menu).
#[utoipa::path(get, path = "/entradas/contagem", tag = "entradas",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ContagemEntradas), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn contagem_de_entradas(
    State(e): State<Estado>,
    Logado(s): Logado,
) -> Res<Json<ContagemEntradas>> {
    s.exigir(Permissao::EntradaTriar)?;
    Ok(Json(entrada::contagem(&e.banco).await?))
}

/// A entrada (fica em "quem viu", como a fila).
#[utoipa::path(get, path = "/entradas/{id}", tag = "entradas", params(("id" = i64, Path, description = "Id da entrada")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Entrada), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn uma_entrada(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Entrada>> {
    s.exigir(Permissao::EntradaTriar)?;
    let x = entrada::por_id(&e.banco, id).await?;
    visto::entradas(&e.banco, s.eu.id, &[x.id], tempo::agora()).await?;
    Ok(Json(x))
}

/// Aceita como ficha nova (e abre o negocio, se pedido). Ficha parecida = 409 com as parecidas, salvo
/// `ignorar_parecidas`; ja' decidida = 409 `entrada.ja_decidida`.
#[utoipa::path(post, path = "/entradas/{id}/aceitar", tag = "entradas", request_body = Aceitar,
    params(("id" = i64, Path, description = "Id da entrada")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Decidida), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn aceitar_entrada(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(a): Corpo<Aceitar>,
) -> Res<Json<Decidida>> {
    s.exigir(Permissao::EntradaTriar)?;
    s.exigir(Permissao::PessoaEscrever)?;
    if a.abrir_negocio {
        s.exigir(Permissao::NegocioEscrever)?;
    }
    Ok(Json(entrada::aceitar(&e.banco, id, &a, &s.autor()).await?))
}

/// Junta a uma ficha que ja' existe: acrescenta o telefone, o e-mail e o documento que faltam. Documento diferente do
/// da ficha = 409 `entrada.documento_divergente`.
#[utoipa::path(post, path = "/entradas/{id}/juntar", tag = "entradas", request_body = Juntar,
    params(("id" = i64, Path, description = "Id da entrada")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Decidida), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn juntar_entrada(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(j): Corpo<Juntar>,
) -> Res<Json<Decidida>> {
    s.exigir(Permissao::EntradaTriar)?;
    s.exigir(Permissao::PessoaEscrever)?;
    if j.abrir_negocio {
        s.exigir(Permissao::NegocioEscrever)?;
    }
    Ok(Json(entrada::juntar(&e.banco, id, &j, &s.autor()).await?))
}

/// Descarta com motivo ("outro" pede texto). Pode ser reaberta.
#[utoipa::path(post, path = "/entradas/{id}/descartar", tag = "entradas", request_body = Descartar,
    params(("id" = i64, Path, description = "Id da entrada")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Decidida), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn descartar_entrada(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(d): Corpo<Descartar>,
) -> Res<Json<Decidida>> {
    s.exigir(Permissao::EntradaTriar)?;
    Ok(Json(
        entrada::descartar(&e.banco, id, &d, &s.autor()).await?,
    ))
}

/// Descarta varias com o mesmo motivo: todas ou nenhuma.
#[utoipa::path(post, path = "/entradas/descartar", tag = "entradas", request_body = DescartarLote,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<ItemEntrada>), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn descartar_entradas(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(d): Corpo<DescartarLote>,
) -> Res<Json<Vec<ItemEntrada>>> {
    s.exigir(Permissao::EntradaTriar)?;
    Ok(Json(
        entrada::descartar_lote(&e.banco, &d, &s.autor()).await?,
    ))
}

/// Reabre uma descartada: volta para a fila.
#[utoipa::path(post, path = "/entradas/{id}/reabrir", tag = "entradas", request_body = Revisao,
    params(("id" = i64, Path, description = "Id da entrada")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Decidida), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn reabrir_entrada(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(r): Corpo<Revisao>,
) -> Res<Json<Decidida>> {
    s.exigir(Permissao::EntradaTriar)?;
    Ok(Json(
        entrada::reabrir(&e.banco, id, r.rev, &s.autor()).await?,
    ))
}

/// Os canais de entrada.
#[utoipa::path(get, path = "/canais", tag = "entradas",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Origem>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn canais(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Vec<Origem>>> {
    s.exigir(Permissao::EntradaConfigurar)?;
    Ok(Json(entrada::origens(&e.banco, tempo::agora()).await?))
}

/// Cria um canal, DESLIGADO. No webhook, o segredo de assinatura vem nesta resposta e nao aparece de novo.
#[utoipa::path(post, path = "/canais", tag = "entradas", request_body = NovaOrigem,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = OrigemCriada), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_canal(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(n): Corpo<NovaOrigem>,
) -> Res<(StatusCode, Json<OrigemCriada>)> {
    s.exigir(Permissao::EntradaConfigurar)?;
    let c = entrada::criar_origem(&e.banco, &n, &s.autor(), tempo::agora()).await?;
    Ok((StatusCode::CREATED, Json(c)))
}

/// Muda nome, ligado e texto do consentimento (mudar o texto sobe a versao).
#[utoipa::path(put, path = "/canais/{id}", tag = "entradas", request_body = AlteraOrigem,
    params(("id" = i64, Path, description = "Id do canal")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Gravado), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_canal(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(a): CorpoInteiro<AlteraOrigem>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::EntradaConfigurar)?;
    Ok(Json(
        entrada::alterar_origem(&e.banco, id, &a, &s.autor(), tempo::agora()).await?,
    ))
}

/// Gira o segredo do webhook: o novo vem nesta resposta; o anterior ainda vale 24 horas.
#[utoipa::path(post, path = "/canais/{id}/segredo", tag = "entradas", request_body = Revisao,
    params(("id" = i64, Path, description = "Id do canal")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = SegredoGirado), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn girar_segredo_do_canal(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(r): Corpo<Revisao>,
) -> Res<Json<SegredoGirado>> {
    s.exigir(Permissao::EntradaConfigurar)?;
    Ok(Json(
        entrada::girar_segredo(&e.banco, id, r.rev, &s.autor(), tempo::agora()).await?,
    ))
}

/// O botao Testar: um envio de exemplo pelo mesmo caminho de um de verdade (assinatura do webhook, carimbo do
/// formulario), sem gravar nada. `ok` = um envio agora entraria; `codigo` explica.
#[utoipa::path(post, path = "/canais/{id}/testar", tag = "entradas",
    params(("id" = i64, Path, description = "Id do canal")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = TesteCanal), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn testar_canal(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<TesteCanal>> {
    s.exigir(Permissao::EntradaConfigurar)?;
    Ok(Json(entrada::testar(&e.banco, id, tempo::agora()).await?))
}

fn cabecalho<'a>(h: &'a HeaderMap, nome: &str) -> &'a str {
    h.get(nome).and_then(|v| v.to_str().ok()).unwrap_or("")
}

/// O erro com outro status (corpo grande demais).
fn com_status(e: Erro, st: StatusCode) -> Response {
    let mut r = ErroHttp(e).into_response();
    *r.status_mut() = st;
    r
}

/// Recebe o envio de outro sistema, assinado no padrao Standard Webhooks: cabecalhos `webhook-id`,
/// `webhook-timestamp` (segundos) e `webhook-signature` (`v1,<base64 do HMAC-SHA256 de id.timestamp.corpo>`). O
/// canal tem de estar ligado. O mesmo `webhook-id` entra uma vez so': repetido devolve 200 com a mesma entrada.
#[utoipa::path(post, path = "/entrada/webhook/{chave}", tag = "entradas", request_body = Envio,
    params(("chave" = String, Path, description = "Chave publica do canal"),
        ("webhook-id" = String, Header, description = "Id unico do envio"),
        ("webhook-timestamp" = i64, Header, description = "Horario do envio, segundos desde 1970 (UTC)"),
        ("webhook-signature" = String, Header, description = "Uma ou mais `v1,<base64>` separadas por espaco")),
    responses((status = 202, body = Recebida), (status = 200, body = Recebida, description = "Envio repetido"),
        (status = 401, body = Envelope), (status = 404, body = Envelope), (status = 413, body = Envelope),
        (status = 422, body = Envelope), (status = 429, body = Envelope)))]
async fn receber_webhook(
    State(e): State<Estado>,
    IpCliente(ip): IpCliente,
    Caminho(chave): Caminho<String>,
    h: HeaderMap,
    corpo: Body,
) -> Response {
    let agora = tempo::agora();
    if let Err(falta) = e
        .limite_de_envio
        .tentar(crate::limite::chave(ip), std::time::Instant::now())
    {
        return crate::limite::com_espera(
            ErroHttp(Erro::NaoAutenticado("entrada.muitos_envios")).into_response(),
            falta,
        );
    }
    let origem = match entrada::origem_publica(&e.banco, &chave, agora).await {
        Ok(Some(o)) if o.tipo == TipoOrigem::Webhook => o,
        Ok(_) => return ErroHttp(Erro::NaoEncontrado).into_response(),
        Err(x) => return ErroHttp(x).into_response(),
    };
    let declarado = cabecalho(&h, "content-length")
        .parse::<usize>()
        .unwrap_or(0);
    if declarado > entrada::CORPO_MAX {
        return com_status(
            Erro::campo("", "entrada.corpo_grande"),
            StatusCode::PAYLOAD_TOO_LARGE,
        );
    }
    let Ok(bytes) = axum::body::to_bytes(corpo, entrada::CORPO_MAX).await else {
        return com_status(
            Erro::campo("", "entrada.corpo_grande"),
            StatusCode::PAYLOAD_TOO_LARGE,
        );
    };
    let id = cabecalho(&h, "webhook-id");
    if let Err(c) = entrada::conferir_assinatura(
        &origem.segredos(),
        id,
        cabecalho(&h, "webhook-timestamp"),
        &bytes,
        cabecalho(&h, "webhook-signature"),
        agora,
    ) {
        return ErroHttp(Erro::NaoAutenticado(c)).into_response();
    }
    let mut de = serde_json::Deserializer::from_slice(&bytes);
    let envio: Envio = match serde_path_to_error::deserialize(&mut de) {
        Ok(v) => v,
        Err(x) => {
            let caminho = x.path().to_string();
            let caminho = if caminho == "." {
                String::new()
            } else {
                caminho
            };
            return ErroHttp(Erro::campo(caminho, "geral.requisicao_invalida")).into_response();
        }
    };
    match entrada::receber(&e.banco, origem.id, id, &envio, agora).await {
        Ok(r) if r.repetida => (StatusCode::OK, Json(r)).into_response(),
        Ok(r) => (StatusCode::ACCEPTED, Json(r)).into_response(),
        Err(x) => ErroHttp(x).into_response(),
    }
}
