// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Acao em lote sobre a lista de pessoas: a selecao e' o filtro da lista (`BuscaPessoas`, com o segmento), nunca
//! uma lista de ids. A previa conta; o lote confere a contagem e muda tudo ou nada.

use axum::extract::State;
use axum::Json;
use crm360_core::lote::{self, Quem};
use crm360_core::sessao::Sessao;
use crm360_core::tempo;
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::lote::{AcaoLote, LoteFeito, PedidoLote, PreviaLote, TipoAcaoLote};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::erro::{Corpo, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(previa_lote))
        .routes(routes!(aplicar_lote))
}

/// A permissao da acao: etiqueta e responsavel mexem na ficha; tarefa, na agenda.
fn exigir(s: &Sessao, a: &AcaoLote) -> Res<()> {
    s.exigir(match a.acao {
        TipoAcaoLote::Tarefa => Permissao::TarefaEscrever,
        _ => Permissao::PessoaEscrever,
    })?;
    Ok(())
}

fn quem(s: &Sessao) -> Quem {
    Quem {
        leitor: s.quem(),
        alcance: s.alcance(),
    }
}

/// Quantas pessoas a selecao pega agora (o filtro da lista; cursor, limite e colunas nao contam), com a permissao da
/// acao. Acima de `teto`, o lote recusa.
#[utoipa::path(post, path = "/pessoas/lote/previa", tag = "pessoas", request_body = PedidoLote,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = PreviaLote),
        (status = 409, body = Envelope, description = "segmento.orfao ou segmento.oculto"),
        (status = 404, body = Envelope, description = "segmento de outro usuario"),
        (status = 422, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn previa_lote(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(p): Corpo<PedidoLote>,
) -> Res<Json<PreviaLote>> {
    exigir(&s, &p.acao)?;
    Ok(Json(
        lote::previa(&e.banco, &p.busca, &quem(&s), tempo::agora()).await?,
    ))
}

/// Aplica a acao em todas as pessoas da selecao, numa transacao: poe ou tira uma etiqueta, troca o responsavel ou
/// agenda uma tarefa. `total` e' a contagem que a previa mostrou: se a lista mudou, nada muda (`lote.mudou`). Quem
/// ja' esta como o lote deixaria nao ganha revisao nem evento.
#[utoipa::path(post, path = "/pessoas/lote", tag = "pessoas", request_body = PedidoLote,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = LoteFeito),
        (status = 409, body = Envelope, description = "lote.mudou, segmento.orfao ou segmento.oculto"),
        (status = 404, body = Envelope, description = "segmento de outro usuario"),
        (status = 422, body = Envelope, description = "lote.vazio, lote.demais, lote.acao_invalida e os campos"),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn aplicar_lote(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(p): Corpo<PedidoLote>,
) -> Res<Json<LoteFeito>> {
    exigir(&s, &p.acao)?;
    Ok(Json(
        lote::aplicar(&e.banco, &p, &quem(&s), tempo::agora()).await?,
    ))
}
