// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os primeiros passos de quem configura o sistema. Nada e' guardado: cada passo sai do que o banco ja' tem, entao
//! fazer o passo por qualquer caminho (tela, importacao, outro usuario) ja' o marca.

use crm360_tipos::acesso::PrimeirosPassos;

use crate::banco::Banco;
use crate::erro::Resultado;

/// A situacao agora. A ficha excluida (e a anonimizada, que tambem fica excluida) nao conta.
pub async fn situacao(b: &Banco) -> Resultado<PrimeirosPassos> {
    let (equipe, pessoas, negocios): (bool, bool, bool) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM usuario WHERE ativo = 1) > 1,
                EXISTS (SELECT 1 FROM pessoa WHERE excluido_em IS NULL),
                EXISTS (SELECT 1 FROM negocio WHERE excluido_em IS NULL)",
    )
    .fetch_one(b.pool())
    .await?;
    Ok(PrimeirosPassos {
        equipe,
        pessoas,
        negocios,
    })
}
