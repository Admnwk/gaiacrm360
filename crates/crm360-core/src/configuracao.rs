// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A leitura da tabela `configuracao` (um JSON por chave). O que nunca foi gravado e' `None`, e quem chama usa o padrao;
//! o que foi gravado e nao se le e' ERRO, nunca o padrao: trocar calado desligaria um servico, apagaria backup ou
//! criaria outra autoridade sem ninguem saber.

//!
//! A revisao de uma configuracao sai do proprio valor gravado ([`ler_com_rev`]): quem salva devolve a que leu, e se o
//! gravado mudou no meio a gravacao e' recusada ([`conferir_rev`]), em vez de o ultimo apagar o do outro calado.

use serde::de::DeserializeOwned;
use serde::Serialize;
use sqlx::SqliteConnection;

use crate::acaso;
use crate::banco::Banco;
use crate::erro::{Erro, Resultado};
use crate::mensagens::Codigo;

/// O valor gravado existe e nao se le.
pub const ILEGIVEL: Codigo = "configuracao.ilegivel";

/// O erro do valor que nao se le, com o registro do servidor. O detalhe nunca leva o valor (pode ter senha).
pub(crate) fn ilegivel(chave: &str, detalhe: &str) -> Erro {
    tracing::error!(chave, detalhe, "configuracao gravada nao se le");
    Erro::Conflito(ILEGIVEL)
}

async fn texto(c: &mut SqliteConnection, chave: &str) -> Resultado<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT valor FROM configuracao WHERE chave = ?")
            .bind(chave)
            .fetch_optional(c)
            .await?,
    )
}

fn abrir<T: DeserializeOwned>(chave: &str, valor: &str) -> Resultado<T> {
    // so' o tipo e o lugar do erro: o texto do serde repete o valor
    serde_json::from_str(valor)
        .map_err(|e| ilegivel(chave, &format!("{:?}, coluna {}", e.classify(), e.column())))
}

/// O valor gravado na chave; `None` = nunca foi gravado.
pub(crate) async fn ler<T: DeserializeOwned>(
    c: &mut SqliteConnection,
    chave: &str,
) -> Resultado<Option<T>> {
    match texto(c, chave).await? {
        Some(v) => abrir(chave, &v).map(Some),
        None => Ok(None),
    }
}

/// A revisao do valor gravado (0 = nunca foi gravado): 48 bits (cabem num numero do JSON) de um HMAC com a chave do
/// banco. O valor pode ter senha, e um resumo sem chave deixaria testar palpites dela.
fn revisao(b: &Banco, chave: &str, valor: Option<&str>) -> i64 {
    let Some(v) = valor else { return 0 };
    let h = acaso::hmac(
        b.chave_supressao(),
        format!("configuracao\n{chave}\n{v}").as_bytes(),
    );
    h[..6]
        .iter()
        .fold(0_i64, |n, x| (n << 8) | i64::from(*x))
        .max(1)
}

/// O valor gravado e a revisao dele, que quem salva devolve.
pub(crate) async fn ler_com_rev<T: DeserializeOwned>(
    b: &Banco,
    c: &mut SqliteConnection,
    chave: &str,
) -> Resultado<(Option<T>, i64)> {
    let v = texto(c, chave).await?;
    let rev = revisao(b, chave, v.as_deref());
    let valor = v.map(|v| abrir(chave, &v)).transpose()?;
    Ok((valor, rev))
}

/// Dentro da transacao de quem grava: o gravado ainda e' o da revisao `rev`. O que nao se le (ou nao passa em `valido`)
/// nao tem revisao para a tela devolver, e gravar por cima e' o conserto: passa.
pub(crate) async fn conferir_rev<T: DeserializeOwned>(
    b: &Banco,
    c: &mut SqliteConnection,
    chave: &str,
    rev: i64,
    valido: fn(&T) -> bool,
) -> Resultado<()> {
    let v = texto(c, chave).await?;
    let estragado = v
        .as_deref()
        .is_some_and(|v| !serde_json::from_str::<T>(v).is_ok_and(|x| valido(&x)));
    if estragado || revisao(b, chave, v.as_deref()) == rev {
        return Ok(());
    }
    Err(Erro::Conflito("geral.conflito"))
}

/// Grava o valor (sem o campo `rev`, que nao e' da configuracao) e devolve a revisao nova.
pub(crate) async fn gravar<T: Serialize>(
    b: &Banco,
    c: &mut SqliteConnection,
    chave: &str,
    valor: &T,
    em: &str,
    usuario_id: Option<i64>,
) -> Resultado<i64> {
    let mut v = serde_json::to_value(valor)?;
    if let Some(o) = v.as_object_mut() {
        o.remove("rev");
    }
    let v = v.to_string();
    sqlx::query(
        "INSERT INTO configuracao (chave, valor, atualizado_em, atualizado_por) VALUES (?, ?, ?, ?)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor, atualizado_em = excluded.atualizado_em,
             atualizado_por = excluded.atualizado_por",
    )
    .bind(chave)
    .bind(&v)
    .bind(em)
    .bind(usuario_id)
    .execute(c)
    .await?;
    Ok(revisao(b, chave, Some(&v)))
}
