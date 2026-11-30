// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O painel: os numeros do funil, das tarefas e das pessoas num periodo, comparados com o anterior. Quem le pessoas
//! e negocios ve os numeros de todos (como no Hoje e no quadro); os de cada pessoa da equipe, lado a lado, so' quem
//! gerencia.

use axum::extract::State;
use axum::Json;
use crm360_core::{painel, tempo};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::painel::{BuscaPainel, Painel};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::Consulta;
use crate::erro::Res;
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new().routes(routes!(ver_painel))
}

/// O painel do periodo (sem periodo, os ultimos 30 dias). `equipe` so' vem para quem gerencia
/// (`equipe_visivel`).
#[utoipa::path(get, path = "/painel", tag = "painel", params(BuscaPainel),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Painel),
        (status = 422, body = Envelope, description = "painel.periodo_invertido, .periodo_longo, .periodo_futuro, .data_invalida, .datas_so_personalizado"),
        (status = 404, body = Envelope, description = "funil pedido que nao existe"),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn ver_painel(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(b): Consulta<BuscaPainel>,
) -> Res<Json<Painel>> {
    s.exigir(Permissao::PessoaLer)?;
    s.exigir(Permissao::NegocioLer)?;
    let equipe = s.eu.perfil.pode(Permissao::PainelEquipe);
    Ok(Json(
        painel::ler(&e.banco, &b, equipe, tempo::agora()).await?,
    ))
}
