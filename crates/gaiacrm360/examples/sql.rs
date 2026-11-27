// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ferramenta de desenvolvimento: roda UM comando SQL no banco cifrado, com o segredo do cofre.
//!
//! ```text
//! cargo run -p gaiacrm360 --example sql -- --banco ARQUIVO --segredo ARQUIVO "SQL" [VALOR ...]
//! ```
//!
//! Os valores entram como parametros (`?`), em texto. Uma consulta imprime as linhas, uma coluna por tabulacao. Serve
//! a teste e a suporte de desenvolvimento (por exemplo, pôr no passado o dia de uma tarefa, o que a regra nao deixa
//! fazer pela API); nao vai no executavel. Mexer no banco por fora passa por cima das regras e da trilha.

use std::path::PathBuf;
use std::process::ExitCode;

use crm360_core::banco::Banco;
use crm360_core::cofre::{self, Segredo};
use sqlx::{AssertSqlSafe, Column as _, Row as _, ValueRef as _};

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut banco = None;
    let mut segredo = None;
    let mut resto = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--banco" if i + 1 < args.len() => {
                banco = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--segredo" if i + 1 < args.len() => {
                segredo = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            outro => resto.push(outro.to_string()),
        }
        i += 1;
    }
    let (Some(banco), Some(segredo), Some(sql)) = (banco, segredo, resto.first().cloned()) else {
        eprintln!("uso: sql --banco ARQUIVO --segredo ARQUIVO \"SQL\" [VALOR ...]");
        return ExitCode::from(2);
    };
    match rodar(&banco, &segredo, sql, &resto[1..]).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erro: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn rodar(
    banco: &std::path::Path,
    segredo: &std::path::Path,
    sql: String,
    valores: &[String],
) -> Result<(), String> {
    let s = Segredo::de_arquivo(segredo).map_err(|e| e.to_string())?;
    let chave = cofre::abrir(banco, &s).map_err(|e| e.to_string())?;
    let b = Banco::abrir_cifrado(banco, &chave)
        .await
        .map_err(|e| e.to_string())?;
    let mut q = sqlx::query(AssertSqlSafe(sql));
    for v in valores {
        q = q.bind(v.clone());
    }
    let r = q.fetch_all(b.pool()).await;
    b.fechar().await;
    for linha in r.map_err(|e| e.to_string())? {
        let mut campos = Vec::new();
        for c in linha.columns() {
            let bruto = linha.try_get_raw(c.ordinal()).map_err(|e| e.to_string())?;
            campos.push(if bruto.is_null() {
                String::new()
            } else {
                linha
                    .try_get::<String, _>(c.ordinal())
                    .or_else(|_| linha.try_get::<i64, _>(c.ordinal()).map(|n| n.to_string()))
                    .unwrap_or_else(|_| "?".to_string())
            });
        }
        println!("{}", campos.join("\t"));
    }
    Ok(())
}
