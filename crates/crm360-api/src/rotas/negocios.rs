// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O funil: configuracao (funis, etapas, motivos de perda), o quadro e os negocios.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::{andamento, atencao, evento, funil, mascara, negocio, tempo};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::atencao::Atencao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::negocio::{
    AlteraEtapa, AlteraFunil, AlteraNegocio, Andamento, ArquivarEtapa, BuscaNegocios, BuscaQuadro,
    Funil, ListaNegocios, MotivoEntrada, MotivoPerda, Mover, Negocio, NovaEtapa, NovoFunil,
    NovoNegocio, OrdemEtapas, Perder, Quadro,
};
use crm360_tipos::pessoa::{Evento, Gravado, Pagina, Revisao};
use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::{Consulta, Criado};
use crate::caminho::Caminho;
use crate::erro::{Corpo, CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(listar_funis, criar_funil))
        .routes(routes!(alterar_funil, arquivar_funil))
        .routes(routes!(nova_etapa))
        .routes(routes!(ordenar_etapas))
        .routes(routes!(alterar_etapa, arquivar_etapa))
        .routes(routes!(quadro))
        .routes(routes!(listar_motivos, criar_motivo))
        .routes(routes!(alterar_motivo))
        .routes(routes!(listar_negocios, criar_negocio))
        .routes(routes!(um_negocio, alterar_negocio, excluir_negocio))
        .routes(routes!(mover))
        .routes(routes!(ganhar))
        .routes(routes!(perder))
        .routes(routes!(reabrir))
        .routes(routes!(eventos_do_negocio))
        .routes(routes!(andamento_do_negocio))
        .routes(routes!(atencao_do_negocio))
        .routes(routes!(negocios_da_pessoa))
}

/// Quais funis.
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(default)]
struct BuscaFunis {
    /// `true` = tambem os funis e as etapas arquivados.
    arquivados: bool,
}

/// O cursor da historia de um negocio.
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(default)]
struct Cursor {
    /// O cursor devolvido pela pagina anterior.
    antes_de: Option<i64>,
    /// Quantos por pagina (1 a 200; 0 = 50).
    limite: i64,
}

// ------------------------------------------------------------------ configuracao

/// Os funis, na ordem, com as etapas na ordem.
#[utoipa::path(get, path = "/funis", tag = "negocios", params(BuscaFunis),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Funil>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar_funis(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(b): Consulta<BuscaFunis>,
) -> Res<Json<Vec<Funil>>> {
    s.exigir(Permissao::NegocioLer)?;
    Ok(Json(funil::funis(&e.banco, b.arquivados).await?))
}

/// Cria um funil com as etapas na ordem dada.
#[utoipa::path(post, path = "/funis", tag = "negocios", request_body = NovoFunil,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Criado), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_funil(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(f): Corpo<NovoFunil>,
) -> Res<(StatusCode, Json<Criado>)> {
    s.exigir(Permissao::FunilConfigurar)?;
    let id = funil::criar_funil(&e.banco, &f, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(Criado { id })))
}

/// Renomeia o funil.
#[utoipa::path(put, path = "/funis/{id}", tag = "negocios", request_body = AlteraFunil,
    params(("id" = i64, Path, description = "Id do funil")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_funil(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(f): CorpoInteiro<AlteraFunil>,
) -> Res<StatusCode> {
    s.exigir(Permissao::FunilConfigurar)?;
    funil::alterar_funil(&e.banco, id, &f, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Arquiva o funil (sem negocio aberto, e sobrando outro funil ativo).
#[utoipa::path(delete, path = "/funis/{id}", tag = "negocios",
    params(("id" = i64, Path, description = "Id do funil"), Revisao),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn arquivar_funil(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(r): Consulta<Revisao>,
) -> Res<StatusCode> {
    s.exigir(Permissao::FunilConfigurar)?;
    funil::arquivar_funil(&e.banco, id, r.rev, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Etapa nova, no fim do funil.
#[utoipa::path(post, path = "/funis/{id}/etapas", tag = "negocios", request_body = NovaEtapa,
    params(("id" = i64, Path, description = "Id do funil")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Criado), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn nova_etapa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(n): Corpo<NovaEtapa>,
) -> Res<(StatusCode, Json<Criado>)> {
    s.exigir(Permissao::FunilConfigurar)?;
    let id = funil::nova_etapa(&e.banco, id, &n, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(Criado { id })))
}

/// A ordem nova das etapas ativas (todas, cada uma uma vez).
#[utoipa::path(put, path = "/funis/{id}/ordem", tag = "negocios", request_body = OrdemEtapas,
    params(("id" = i64, Path, description = "Id do funil")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn ordenar_etapas(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(o): CorpoInteiro<OrdemEtapas>,
) -> Res<StatusCode> {
    s.exigir(Permissao::FunilConfigurar)?;
    funil::ordenar_etapas(&e.banco, id, &o, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Renomeia a etapa e muda o limite de "parado".
#[utoipa::path(put, path = "/etapas/{id}", tag = "negocios", request_body = AlteraEtapa,
    params(("id" = i64, Path, description = "Id da etapa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_etapa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(a): CorpoInteiro<AlteraEtapa>,
) -> Res<StatusCode> {
    s.exigir(Permissao::FunilConfigurar)?;
    funil::alterar_etapa(&e.banco, id, &a, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Arquiva a etapa. Com negocio aberto nela, `destino` diz para qual etapa eles vao.
#[utoipa::path(delete, path = "/etapas/{id}", tag = "negocios",
    params(("id" = i64, Path, description = "Id da etapa"), ArquivarEtapa),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn arquivar_etapa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(a): Consulta<ArquivarEtapa>,
) -> Res<StatusCode> {
    s.exigir(Permissao::FunilConfigurar)?;
    funil::arquivar_etapa(&e.banco, id, &a, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// O quadro do funil: uma coluna por etapa ativa, com os negocios abertos.
#[utoipa::path(get, path = "/funis/{id}/quadro", tag = "negocios",
    params(("id" = i64, Path, description = "Id do funil"), BuscaQuadro),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Quadro), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn quadro(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(b): Consulta<BuscaQuadro>,
) -> Res<Json<Quadro>> {
    s.exigir(Permissao::NegocioLer)?;
    Ok(Json(
        funil::quadro(&e.banco, Some(id), &b, tempo::agora()).await?,
    ))
}

/// Os motivos de perda, na ordem (inclusive os inativos).
#[utoipa::path(get, path = "/motivos-perda", tag = "negocios",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<MotivoPerda>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar_motivos(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Vec<MotivoPerda>>> {
    s.exigir(Permissao::NegocioLer)?;
    Ok(Json(funil::motivos(&e.banco).await?))
}

/// Motivo de perda novo, no fim da lista.
#[utoipa::path(post, path = "/motivos-perda", tag = "negocios", request_body = MotivoEntrada,
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Criado), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_motivo(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(m): Corpo<MotivoEntrada>,
) -> Res<(StatusCode, Json<Criado>)> {
    s.exigir(Permissao::FunilConfigurar)?;
    let id = funil::criar_motivo(&e.banco, &m, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(Criado { id })))
}

/// Altera o motivo (nome, "pede texto", ativo).
#[utoipa::path(put, path = "/motivos-perda/{id}", tag = "negocios", request_body = MotivoEntrada,
    params(("id" = i64, Path, description = "Id do motivo")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 422, body = Envelope), (status = 404, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn alterar_motivo(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(m): CorpoInteiro<MotivoEntrada>,
) -> Res<StatusCode> {
    s.exigir(Permissao::FunilConfigurar)?;
    funil::alterar_motivo(&e.banco, id, &m, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------------ negocios

/// A lista de negocios (abertos e fechados), do mais novo para o mais antigo, com o filtro dos cartoes do painel.
/// `quantidade` e `total_centavos` contam tudo que o filtro pega, nao so' a pagina.
#[utoipa::path(get, path = "/negocios", tag = "negocios", params(BuscaNegocios),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ListaNegocios),
        (status = 422, body = Envelope, description = "negocio.data_invalida, .periodo_invertido, .responsavel_duplo"),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar_negocios(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(b): Consulta<BuscaNegocios>,
) -> Res<Json<ListaNegocios>> {
    s.exigir(Permissao::NegocioLer)?;
    Ok(Json(negocio::listar(&e.banco, &b, tempo::agora()).await?))
}

/// Abre um negocio. Sem etapa, nasce na primeira etapa do primeiro funil.
#[utoipa::path(post, path = "/negocios", tag = "negocios", request_body = NovoNegocio,
    security(("cookie" = []), ("token" = [])),
    responses((status = 409, body = Envelope), (status = 201, body = Gravado), (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_negocio(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(n): Corpo<NovoNegocio>,
) -> Res<(StatusCode, Json<Gravado>)> {
    s.exigir(Permissao::NegocioEscrever)?;
    let g = negocio::criar(&e.banco, &n, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(g)))
}

/// O negocio.
#[utoipa::path(get, path = "/negocios/{id}", tag = "negocios", params(("id" = i64, Path, description = "Id do negocio")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Negocio), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn um_negocio(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Negocio>> {
    s.exigir(Permissao::NegocioLer)?;
    let mut n = negocio::por_id(&e.banco, id, tempo::agora()).await?;
    if !s.visao().ver_pii {
        mascara::negocio(&mut n);
    }
    Ok(Json(n))
}

/// Altera titulo, valor, previsao e responsavel.
#[utoipa::path(put, path = "/negocios/{id}", tag = "negocios", request_body = AlteraNegocio,
    params(("id" = i64, Path, description = "Id do negocio")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Gravado), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_negocio(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(a): CorpoInteiro<AlteraNegocio>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::NegocioEscrever)?;
    Ok(Json(negocio::alterar(&e.banco, id, &a, &s.autor()).await?))
}

/// Exclui o negocio (exclusao logica: a historia fica na linha do tempo).
#[utoipa::path(delete, path = "/negocios/{id}", tag = "negocios",
    params(("id" = i64, Path, description = "Id do negocio"), Revisao),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn excluir_negocio(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(r): Consulta<Revisao>,
) -> Res<StatusCode> {
    s.exigir(Permissao::NegocioExcluir)?;
    negocio::excluir(&e.banco, id, r.rev, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Muda o negocio aberto de etapa (pode ser de outro funil). Fechado = 409 `negocio.fechado`.
#[utoipa::path(post, path = "/negocios/{id}/mover", tag = "negocios", request_body = Mover,
    params(("id" = i64, Path, description = "Id do negocio")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Gravado), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn mover(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(m): Corpo<Mover>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::NegocioEscrever)?;
    Ok(Json(negocio::mover(&e.banco, id, &m, &s.autor()).await?))
}

/// Fecha o negocio com venda; a pessoa vira cliente.
#[utoipa::path(post, path = "/negocios/{id}/ganhar", tag = "negocios", request_body = Revisao,
    params(("id" = i64, Path, description = "Id do negocio")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Gravado), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn ganhar(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(r): Corpo<Revisao>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::NegocioEscrever)?;
    Ok(Json(
        negocio::ganhar(&e.banco, id, r.rev, &s.autor()).await?,
    ))
}

/// Fecha o negocio sem venda, com um motivo ativo (e o texto, quando o motivo pede).
#[utoipa::path(post, path = "/negocios/{id}/perder", tag = "negocios", request_body = Perder,
    params(("id" = i64, Path, description = "Id do negocio")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Gravado), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn perder(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(p): Corpo<Perder>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::NegocioEscrever)?;
    Ok(Json(negocio::perder(&e.banco, id, &p, &s.autor()).await?))
}

/// Reabre o negocio ganho ou perdido, na etapa em que estava.
#[utoipa::path(post, path = "/negocios/{id}/reabrir", tag = "negocios", request_body = Revisao,
    params(("id" = i64, Path, description = "Id do negocio")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Gravado), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn reabrir(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(r): Corpo<Revisao>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::NegocioEscrever)?;
    Ok(Json(
        negocio::reabrir(&e.banco, id, r.rev, &s.autor()).await?,
    ))
}

/// A historia do negocio, do mais novo para o mais antigo, por cursor.
#[utoipa::path(get, path = "/negocios/{id}/eventos", tag = "negocios",
    params(("id" = i64, Path, description = "Id do negocio"), Cursor),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Pagina<Evento>), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn eventos_do_negocio(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(c): Consulta<Cursor>,
) -> Res<Json<Pagina<Evento>>> {
    s.exigir(Permissao::NegocioLer)?;
    // o negocio tem de existir para quem pede: o de ficha excluida nao conta a historia aqui
    negocio::por_id(&e.banco, id, tempo::agora()).await?;
    let limite = if c.limite <= 0 { 50 } else { c.limite };
    let mut p = evento::do_alvo(&e.banco, "negocio", id, c.antes_de, limite).await?;
    if !s.visao().ver_pii {
        p.itens.iter_mut().for_each(mascara::evento);
    }
    Ok(Json(p))
}

/// Por onde o negocio passou: as etapas do funil dele, na ordem, com as passagens, o tempo e o prazo da atual.
#[utoipa::path(get, path = "/negocios/{id}/andamento", tag = "negocios",
    params(("id" = i64, Path, description = "Id do negocio")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Andamento), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn andamento_do_negocio(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Andamento>> {
    s.exigir(Permissao::NegocioLer)?;
    Ok(Json(
        andamento::do_negocio(&e.banco, id, tempo::agora()).await?,
    ))
}

/// "Atencao agora" do negocio: tarefa dele atrasada, previsao vencida, parado na etapa e a pessoa sem contato ha'
/// 30 dias ou mais. Negocio fechado = vazia.
#[utoipa::path(get, path = "/negocios/{id}/atencao", tag = "negocios",
    params(("id" = i64, Path, description = "Id do negocio")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Atencao), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn atencao_do_negocio(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Atencao>> {
    s.exigir(Permissao::NegocioLer)?;
    Ok(Json(
        atencao::do_negocio(&e.banco, id, tempo::agora()).await?,
    ))
}

/// Os negocios da pessoa: os abertos primeiro, depois os fechados.
#[utoipa::path(get, path = "/pessoas/{id}/negocios", tag = "negocios",
    params(("id" = i64, Path, description = "Id da pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Negocio>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn negocios_da_pessoa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Vec<Negocio>>> {
    s.exigir(Permissao::NegocioLer)?;
    let mut v = negocio::da_pessoa(&e.banco, id, tempo::agora()).await?;
    if !s.visao().ver_pii {
        v.iter_mut().for_each(mascara::negocio);
    }
    Ok(Json(v))
}
