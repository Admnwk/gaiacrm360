// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O arquivo de linhas que vive ao lado do banco e a restauracao nao troca (a lista de supressao, o livro de
//! incidentes): acrescentar sem colar numa linha cortada e avisar do que nao se le.

use std::io::{ErrorKind, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::Path;

use serde_json::json;
use sqlx::SqliteConnection;

use crate::erro::{Erro, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::mensagens::Codigo;
use crate::tempo;

/// Acrescenta as linhas e so' volta com elas no disco. Se a ultima linha do arquivo ficou cortada (faltou luz no meio),
/// a nova comeca na linha de baixo: colada no resto, nenhuma das duas se leria.
pub(crate) fn acrescentar(arquivo: &Path, nome: &str, linhas: &[String]) -> Resultado<()> {
    if linhas.is_empty() {
        return Ok(());
    }
    let disco = |e: std::io::Error| Erro::Interno(format!("{nome}: {e}"));
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(arquivo)
        .map_err(disco)?;
    let mut texto = String::new();
    if f.metadata().map_err(disco)?.len() > 0 {
        let mut ultimo = [0u8; 1];
        f.seek(SeekFrom::End(-1)).map_err(disco)?;
        f.read_exact(&mut ultimo).map_err(disco)?;
        if ultimo != *b"\n" {
            texto.push('\n');
        }
    }
    for l in linhas {
        texto.push_str(l);
        texto.push('\n');
    }
    f.write_all(texto.as_bytes()).map_err(disco)?;
    f.sync_all().map_err(disco)?;
    Ok(())
}

/// As linhas do arquivo (nenhuma, se ele nao existe). Byte estragado nao impede a leitura: so' a linha dele nao se le. Ela
/// sai com um sinal na frente, que nenhum formato daqui aceita: so' com o byte trocado, ainda passaria por boa.
pub(crate) fn linhas(arquivo: &Path, nome: &str) -> Resultado<Vec<String>> {
    match std::fs::read(arquivo) {
        Ok(b) => Ok(b
            .split(|x| *x == b'\n')
            .map(|l| match std::str::from_utf8(l) {
                Ok(t) => t.trim_end_matches('\r').to_string(),
                Err(_) => format!("\u{FFFD}{}", String::from_utf8_lossy(l)),
            })
            .filter(|l| !l.trim().is_empty())
            .collect()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(Erro::Interno(format!("{nome}: {e}"))),
    }
}

/// Linhas que nao se leem: vao para o registro do servidor a cada abertura e para a trilha quando ha' mais do que o
/// ultimo aviso disse. O que estava nelas nao volta sozinho; quem cuida da instalacao precisa saber.
pub(crate) async fn avisar_ilegiveis(
    c: &mut SqliteConnection,
    nome: &str,
    tipo: Codigo,
    quantas: usize,
) -> Resultado<()> {
    if quantas == 0 {
        return Ok(());
    }
    tracing::error!(
        arquivo = nome,
        linhas = quantas,
        "linhas que nao se leem no arquivo ao lado do banco"
    );
    let quantas = i64::try_from(quantas).unwrap_or(i64::MAX);
    let avisadas: Option<i64> = sqlx::query_scalar(
        "SELECT json_extract(dados, '$.linhas') FROM evento WHERE tipo = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(tipo)
    .fetch_optional(&mut *c)
    .await?
    .flatten();
    if avisadas.is_some_and(|n| n >= quantas) {
        return Ok(());
    }
    evento::registrar(
        c,
        &Autor::sistema(),
        &tempo::agora_texto(),
        Novo {
            tipo,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "linhas": quantas }),
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn linha_com_byte_estragado_nao_passa_por_boa() {
        let p = std::env::temp_dir().join(format!("crm360-ao-lado-{}", std::process::id()));
        std::fs::write(
            &p,
            b"{\"banco\":\"a\"}\r\n\n{\"banco\":\"\xff\"}\n{\"banco\":\"c\"}",
        )
        .unwrap();
        let l = linhas(&p, "teste").unwrap();
        std::fs::remove_file(&p).unwrap();
        let boa = |t: &str| serde_json::from_str::<serde_json::Value>(t).is_ok();
        assert_eq!(
            l.iter().map(|x| boa(x)).collect::<Vec<_>>(),
            [true, false, true],
            "{l:?}"
        );
        assert_eq!(l[0], "{\"banco\":\"a\"}");
    }
}
