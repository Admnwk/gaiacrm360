// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A leitura da tabela `configuracao` (um JSON por chave). O que nunca foi gravado e' `None`, e quem chama usa o padrao;
//! o que foi gravado e nao se le e' ERRO, nunca o padrao: trocar calado desligaria um servico, apagaria backup ou
//! criaria outra autoridade sem ninguem saber.

use serde::de::DeserializeOwned;
use sqlx::SqliteConnection;

use crate::erro::{Erro, Resultado};
use crate::mensagens::Codigo;

/// O valor gravado existe e nao se le.
pub const ILEGIVEL: Codigo = "configuracao.ilegivel";

/// O erro do valor que nao se le, com o registro do servidor. O detalhe nunca leva o valor (pode ter senha).
pub(crate) fn ilegivel(chave: &str, detalhe: &str) -> Erro {
    tracing::error!(chave, detalhe, "configuracao gravada nao se le");
    Erro::Conflito(ILEGIVEL)
}

/// O valor gravado na chave; `None` = nunca foi gravado.
pub(crate) async fn ler<T: DeserializeOwned>(
    c: &mut SqliteConnection,
    chave: &str,
) -> Resultado<Option<T>> {
    let valor: Option<String> =
        sqlx::query_scalar("SELECT valor FROM configuracao WHERE chave = ?")
            .bind(chave)
            .fetch_optional(c)
            .await?;
    valor
        .map(|v| {
            // so' o tipo e o lugar do erro: o texto do serde repete o valor
            serde_json::from_str(&v)
                .map_err(|e| ilegivel(chave, &format!("{:?}, coluna {}", e.classify(), e.column())))
        })
        .transpose()
}
