// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A busca global do topo: pessoas, negocios e tarefas de uma vez, cada grupo so' para quem o le. Para quem ve dado
//! pessoal, os achados de pessoas ficam na trilha de quem viu, como uma pagina da lista.

use axum::extract::State;
use axum::Json;
use crm360_core::busca::{self, Fontes};
use crm360_core::{tempo, visto};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::busca::{termo, BuscaGlobal, ResultadoBusca};
use crm360_tipos::erro::Envelope;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::{limitar_busca_inteira, Consulta};
use crate::erro::ResLimitada;
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new().routes(routes!(buscar))
}

/// Procura `q` (2 a 80 caracteres) em pessoas (nome, documento inteiro, contato inteiro), negocios (titulo ou nome
/// da pessoa) e tarefas (titulo). Ate' 5 por grupo, do melhor achado para o pior. Grupo ausente = o perfil nao o le;
/// grupo com `erro` = aquela busca falhou e as outras seguiram.
#[utoipa::path(get, path = "/busca", tag = "busca", params(BuscaGlobal),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ResultadoBusca),
        (status = 422, body = Envelope, description = "busca.termo_curto"),
        (status = 429, body = Envelope, description = "pessoa.muitas_buscas"),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn buscar(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(b): Consulta<BuscaGlobal>,
) -> ResLimitada<Json<ResultadoBusca>> {
    s.exigir_senha_propria()?;
    // o que a busca vai mesmo procurar, ja' cortado
    if let Some(procurado) = termo(&b.q) {
        limitar_busca_inteira(&e, &s, &procurado)?;
    }
    let perfil = s.eu.perfil;
    let fontes = Fontes {
        pessoas: perfil.pode(Permissao::PessoaLer),
        negocios: perfil.pode(Permissao::NegocioLer),
        tarefas: perfil.pode(Permissao::PessoaLer),
    };
    let agora = tempo::agora();
    let r = busca::buscar(&e.banco, &b.q, fontes).await?;
    for (fonte, erro) in [
        (
            "pessoas",
            r.pessoas.as_ref().and_then(|g| g.erro.as_deref()),
        ),
        (
            "negocios",
            r.negocios.as_ref().and_then(|g| g.erro.as_deref()),
        ),
        (
            "tarefas",
            r.tarefas.as_ref().and_then(|g| g.erro.as_deref()),
        ),
    ] {
        if let Some(codigo) = erro {
            // o termo nao vai para o registro: pode ser um CPF
            tracing::error!(fonte, codigo, "busca global: grupo falhou");
        }
    }
    if let Some(g) = &r.pessoas {
        if s.visao().ver_pii && g.erro.is_none() {
            visto::lista(&e.banco, s.eu.id, g.itens.len() as i64, agora).await?;
        }
    }
    Ok(Json(r))
}
