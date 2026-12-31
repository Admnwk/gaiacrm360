// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Anexos da ficha: o arquivo guardado junto do cadastro.
//!
//! Regras:
//! * o arquivo fica dentro do banco (cifrado, vai no backup, volta inteiro na restauracao);
//! * o tipo e' conferido pelos BYTES: PDF, PNG, JPEG e WebP; o resto (inclusive SVG, HTML, executavel e arquivo com
//!   a extensao trocada) e' recusado com o motivo;
//! * arquivo vazio e arquivo acima de [`TETO_BYTES`] sao recusados; uma ficha guarda ate' [`POR_FICHA`], contados na
//!   mesma transacao que grava (dois envios juntos nao passam do teto);
//! * o mesmo arquivo na mesma ficha entra uma vez: anexar de novo devolve o que ja' existe e nao grava nada;
//! * o nome e' so' para mostrar: sem caminho, sem caractere de controle nem de inversao de texto, sem `:` e os outros
//!   que o Windows recusa, sem nome reservado do Windows, ate' [`NOME_MAX`] caracteres com a extensao mantida;
//! * baixar pede quem pode ver dado pessoal (o arquivo e' documento da pessoa); para os outros a lista mostra que ha'
//!   anexo, sem o nome;
//! * o evento guarda o tipo e o tamanho, nunca o nome: nome de arquivo costuma levar o nome da pessoa;
//! * ficha excluida nao recebe, nao lista, nao entrega e nao perde anexo.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_tipos::anexo::{Anexado, Anexo, Anexos, NovoAnexo, TipoAnexo};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::mensagens::Codigo;
use crate::pessoa::Visao;
use crate::{acaso, mescla, tempo};

/// Tipos de evento do anexo.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Arquivo anexado a ficha; `dados`: `tipo`, `bytes`.
    pub const ADICIONADO: Codigo = "anexo.adicionado";
    /// Anexo removido da ficha; `dados`: `tipo`, `bytes`.
    pub const REMOVIDO: Codigo = "anexo.removido";
}

/// O maior arquivo aceito: 10 MB.
pub const TETO_BYTES: usize = 10 * 1024 * 1024;

/// Quantos anexos cabem numa ficha.
pub const POR_FICHA: i64 = 25;

/// O maior nome, em caracteres.
pub const NOME_MAX: usize = 200;

/// O arquivo para quem baixa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Baixado {
    /// A ficha dona (para o registro de quem viu).
    pub pessoa_id: i64,
    /// O nome para mostrar.
    pub nome: String,
    /// O tipo.
    pub tipo: TipoAnexo,
    /// Os bytes.
    pub dados: Vec<u8>,
}

// ------------------------------------------------------------------ regras puras

/// O tipo do arquivo pelos primeiros bytes, ou `None` se nao e' um dos aceitos.
pub fn tipo_pelos_bytes(b: &[u8]) -> Option<TipoAnexo> {
    if b.starts_with(b"%PDF-") {
        Some(TipoAnexo::Pdf)
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(TipoAnexo::Png)
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(TipoAnexo::Jpeg)
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some(TipoAnexo::Webp)
    } else {
        None
    }
}

/// Caractere que inverte ou embaralha a direcao do texto (troca `fatura<RLO>fdp.exe` por "fatura.pdf" na tela).
fn inverte_texto(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Nome que o Windows reserva (`CON`, `NUL`, `COM1`...), com ou sem extensao.
fn reservado(nome: &str) -> bool {
    let base = nome
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    match base.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        b if b.len() == 4 && (b.starts_with("COM") || b.starts_with("LPT")) => {
            matches!(b.as_bytes()[3], b'1'..=b'9')
        }
        _ => false,
    }
}

/// Corta em `max` caracteres mantendo a extensao curta (ate' 10), se houver.
fn cortar(nome: &str, max: usize) -> String {
    if nome.chars().count() <= max {
        return nome.to_string();
    }
    if let Some((base, ext)) = nome.rsplit_once('.') {
        let n_ext = ext.chars().count();
        if !base.is_empty() && (1..=10).contains(&n_ext) {
            let resto = max - n_ext - 1;
            let base: String = base.chars().take(resto).collect();
            return format!("{}.{ext}", base.trim_end());
        }
    }
    nome.chars().take(max).collect()
}

/// O nome para mostrar, a partir do que veio, ou `None` se nao sobra nome.
pub fn nome_para_exibir(nome: &str) -> Option<String> {
    let ultimo = nome.rsplit(['/', '\\']).next().unwrap_or("");
    let limpo: String = ultimo
        .chars()
        .filter(|c| !c.is_control() && !inverte_texto(*c))
        .map(|c| {
            if matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    // o Windows tira ponto e espaco do fim: `a.pdf.` e `a.pdf ` seriam o mesmo arquivo
    let limpo = limpo.trim().trim_end_matches(['.', ' ']).trim();
    if limpo.is_empty() {
        return None;
    }
    let limpo = if reservado(limpo) {
        format!("_{limpo}")
    } else {
        limpo.to_string()
    };
    Some(cortar(&limpo, NOME_MAX))
}

/// Os bytes do conteudo em base64, conferidos (tamanho e vazio).
fn ler_conteudo(conteudo: &str) -> Result<Vec<u8>, Codigo> {
    let t = conteudo.trim();
    // base64 de 10 MB = 13,4 MB de texto: acima disso nem decodifica
    if t.len() > TETO_BYTES.div_ceil(3) * 4 {
        return Err("anexo.grande");
    }
    let dados = BASE64.decode(t).map_err(|_| "anexo.conteudo_invalido")?;
    if dados.is_empty() {
        return Err("anexo.vazio");
    }
    if dados.len() > TETO_BYTES {
        return Err("anexo.grande");
    }
    Ok(dados)
}

// ------------------------------------------------------------------ gravacao

async fn ficha_viva(c: &mut SqliteConnection, pessoa_id: i64) -> Resultado<()> {
    let viva: Option<i64> =
        sqlx::query_scalar("SELECT id FROM pessoa WHERE id = ? AND excluido_em IS NULL")
            .bind(pessoa_id)
            .fetch_optional(c)
            .await?;
    viva.map(|_| ()).ok_or(Erro::NaoEncontrado)
}

/// Anexa o arquivo a ficha `pessoa_id`. Devolve o id do anexo (o que ja' existia, se o arquivo e' o mesmo).
pub async fn anexar(
    b: &Banco,
    pessoa_id: i64,
    novo: &NovoAnexo,
    autor: &Autor,
) -> Resultado<Anexado> {
    let nome = nome_para_exibir(&novo.nome);
    let lido = ler_conteudo(&novo.conteudo)
        .and_then(|d| tipo_pelos_bytes(&d).map(|t| (d, t)).ok_or("anexo.tipo"));
    let mut problemas = Vec::new();
    if nome.is_none() {
        problemas.push(Problema::novo("nome", "anexo.nome"));
    }
    if let Err(codigo) = &lido {
        problemas.push(Problema::novo("conteudo", codigo));
    }
    let (Some(nome), Ok((dados, tipo_arquivo))) = (nome, lido) else {
        return Err(Erro::Campos(problemas));
    };
    let hash = acaso::hex(&Sha256::digest(&dados));
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    ficha_viva(&mut tx, pessoa_id).await?;
    let ja: Option<i64> =
        sqlx::query_scalar("SELECT id FROM anexo WHERE pessoa_id = ? AND sha256 = ?")
            .bind(pessoa_id)
            .bind(&hash)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(id) = ja {
        return Ok(Anexado { id, repetido: true });
    }
    let quantos: i64 = sqlx::query_scalar("SELECT count(*) FROM anexo WHERE pessoa_id = ?")
        .bind(pessoa_id)
        .fetch_one(&mut *tx)
        .await?;
    if quantos >= POR_FICHA {
        return Err(Erro::Conflito("anexo.limite"));
    }
    if b.teto_de_anexos() > 0 {
        let ocupados: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(bytes), 0) FROM anexo")
            .fetch_one(&mut *tx)
            .await?;
        if ocupados.saturating_add(dados.len() as i64) > b.teto_de_anexos() {
            return Err(Erro::Conflito("anexo.sem_espaco"));
        }
    }
    // o banco reaproveita o maior id apagado; a trilha guarda todos os que existiram. O id de um anexo removido nunca
    // vira outro arquivo: a tela velha e o desfazer da mescla acertariam o arquivo de outra ficha
    let id: i64 = sqlx::query_scalar(
        "SELECT 1 + max(COALESCE((SELECT max(id) FROM anexo), 0),
                        COALESCE((SELECT max(alvo_id) FROM evento WHERE alvo = 'anexo'), 0))",
    )
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO anexo (id, pessoa_id, nome, tipo, bytes, sha256, criado_em, criado_por)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(pessoa_id)
    .bind(&nome)
    .bind(tipo_arquivo.codigo())
    .bind(dados.len() as i64)
    .bind(&hash)
    .bind(&em)
    .bind(autor.usuario_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO anexo_conteudo (anexo_id, dados) VALUES (?, ?)")
        .bind(id)
        .bind(&dados)
        .execute(&mut *tx)
        .await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::ADICIONADO,
            pessoa_id: Some(pessoa_id),
            alvo: "anexo",
            alvo_id: Some(id),
            dados: json!({ "tipo": tipo_arquivo.codigo(), "bytes": dados.len() }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Anexado {
        id,
        repetido: false,
    })
}

/// Remove o anexo: a linha e os bytes somem; o evento guarda o tipo e o tamanho.
pub async fn remover(b: &Banco, id: i64, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let achou: Option<(i64, String, i64)> = sqlx::query_as(
        "SELECT a.pessoa_id, a.tipo, a.bytes FROM anexo a JOIN pessoa p ON p.id = a.pessoa_id
         WHERE a.id = ? AND p.excluido_em IS NULL",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (pessoa_id, tipo_arquivo, bytes) = achou.ok_or(Erro::NaoEncontrado)?;
    sqlx::query("DELETE FROM anexo_conteudo WHERE anexo_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM anexo WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    mescla::esquecer(&mut tx, pessoa_id, "anexos", id).await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::REMOVIDO,
            pessoa_id: Some(pessoa_id),
            alvo: "anexo",
            alvo_id: Some(id),
            dados: json!({ "tipo": tipo_arquivo, "bytes": bytes }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// ------------------------------------------------------------------ leitura

/// Os anexos da ficha, do mais novo. Sem dado pessoal, os nomes saem vazios.
pub async fn listar(b: &Banco, pessoa_id: i64, visao: Visao) -> Resultado<Anexos> {
    let mut c = b.pool().acquire().await?;
    ficha_viva(&mut c, pessoa_id).await?;
    let linhas: Vec<(i64, String, String, i64, String, String)> = sqlx::query_as(
        "SELECT a.id, a.nome, a.tipo, a.bytes, a.criado_em, COALESCE(u.nome, '')
         FROM anexo a LEFT JOIN usuario u ON u.id = a.criado_por
         WHERE a.pessoa_id = ? ORDER BY a.id DESC",
    )
    .bind(pessoa_id)
    .fetch_all(&mut *c)
    .await?;
    let itens = linhas
        .into_iter()
        .map(|(id, nome, t, bytes, criado_em, criado_por_nome)| Anexo {
            id,
            nome: if visao.ver_pii { nome } else { String::new() },
            tipo: TipoAnexo::do_codigo(&t).unwrap_or_default(),
            bytes,
            criado_em,
            criado_por_nome,
        })
        .collect();
    Ok(Anexos {
        itens,
        mascarado: !visao.ver_pii,
        teto_bytes: TETO_BYTES as i64,
        por_ficha: POR_FICHA,
    })
}

/// O arquivo, para baixar. So' para quem ve dado pessoal.
pub async fn baixar(b: &Banco, id: i64, visao: Visao) -> Resultado<Baixado> {
    if !visao.ver_pii {
        return Err(Erro::SemPermissao);
    }
    let achou: Option<(i64, String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT a.pessoa_id, a.nome, a.tipo, c.dados
         FROM anexo a JOIN anexo_conteudo c ON c.anexo_id = a.id JOIN pessoa p ON p.id = a.pessoa_id
         WHERE a.id = ? AND p.excluido_em IS NULL",
    )
    .bind(id)
    .fetch_optional(b.pool())
    .await?;
    let (pessoa_id, nome, t, dados) = achou.ok_or(Erro::NaoEncontrado)?;
    Ok(Baixado {
        pessoa_id,
        nome,
        tipo: TipoAnexo::do_codigo(&t).unwrap_or_default(),
        dados,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn base64_acima_do_teto_nem_decodifica() {
        let grande = "A".repeat(TETO_BYTES.div_ceil(3) * 4 + 4);
        assert_eq!(ler_conteudo(&grande), Err("anexo.grande"));
    }
}
