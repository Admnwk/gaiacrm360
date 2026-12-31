// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O erro do nucleo. Cada variante leva um codigo do catalogo de mensagens; quem expoe o nucleo decide como cada
//! uma chega a quem pediu. O detalhe de [`Erro::Interno`] e' para o registro do servidor e nunca para a tela.

use crm360_tipos::pessoa::Parecida;

use crate::mensagens::Codigo;

/// Resultado do nucleo.
pub type Resultado<T> = Result<T, Erro>;

/// Um campo a corrigir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problema {
    /// O caminho do campo: `nome`, `contatos.1.valor`.
    pub campo: String,
    /// O codigo da mensagem.
    pub codigo: Codigo,
}

impl Problema {
    /// Atalho.
    pub fn novo(campo: impl Into<String>, codigo: Codigo) -> Self {
        Self {
            campo: campo.into(),
            codigo,
        }
    }
}

/// O que pode dar errado.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Erro {
    /// Preenchimento: todos os campos a corrigir de uma vez.
    #[error("campos a corrigir: {0:?}")]
    Campos(Vec<Problema>),
    /// O registro nao existe (ou foi excluido).
    #[error("nao encontrado")]
    NaoEncontrado,
    /// Outra gravacao chegou antes; nada foi gravado.
    #[error("conflito: {0}")]
    Conflito(Codigo),
    /// Ja' existe ficha com o mesmo telefone ou e-mail; a pessoa decide se grava assim mesmo.
    #[error("possivel duplicidade com {} ficha(s)", .0.len())]
    Duplicidade(Vec<Parecida>),
    /// Sem sessao valida.
    #[error("nao autenticado")]
    NaoAutenticado(Codigo),
    /// Com sessao, mas sem permissao para isto.
    #[error("sem permissao")]
    SemPermissao,
    /// Outra gravacao segurou o banco alem da espera. Nada foi gravado; tentar de novo em instantes resolve.
    #[error("banco ocupado: {0}")]
    Ocupado(String),
    /// O disco encheu. Nada foi gravado.
    #[error("disco cheio")]
    DiscoCheio,
    /// O arquivo do banco nao aceita gravacao.
    #[error("banco so' leitura")]
    SoLeitura,
    /// O banco esta danificado (paginas que nao se leem). O texto vai so' para o registro do servidor.
    #[error("banco danificado: {0}")]
    Danificado(String),
    /// Falha que nao e' da pessoa: banco, disco. O texto vai so' para o registro do servidor.
    #[error("interno: {0}")]
    Interno(String),
}

impl Erro {
    /// O codigo do catalogo que resume o erro.
    pub fn codigo(&self) -> Codigo {
        match self {
            Erro::Campos(_) => "geral.campos",
            Erro::NaoEncontrado => "geral.nao_encontrado",
            Erro::Conflito(c) | Erro::NaoAutenticado(c) => c,
            Erro::Duplicidade(_) => "geral.duplicidade",
            Erro::SemPermissao => "geral.sem_permissao",
            Erro::Ocupado(_) => "geral.ocupado",
            Erro::DiscoCheio => "geral.disco_cheio",
            Erro::SoLeitura => "cofre.so_leitura",
            Erro::Danificado(_) => "geral.banco_danificado",
            Erro::Interno(_) => "geral.interno",
        }
    }

    /// Um erro de um campo so'.
    pub fn campo(campo: impl Into<String>, codigo: Codigo) -> Self {
        Erro::Campos(vec![Problema::novo(campo, codigo)])
    }
}

impl From<sqlx::Error> for Erro {
    fn from(e: sqlx::Error) -> Self {
        if ocupado(&e) {
            return Erro::Ocupado(e.to_string());
        }
        match codigo_do_sqlite(&e) {
            Some(8) => Erro::SoLeitura,
            Some(11 | 26) => Erro::Danificado(e.to_string()),
            Some(13) => Erro::DiscoCheio,
            _ => Erro::Interno(e.to_string()),
        }
    }
}

/// O codigo do SQLite, sem a parte estendida (o byte de baixo).
pub(crate) fn codigo_do_sqlite(e: &sqlx::Error) -> Option<i64> {
    let c = e.as_database_error()?.code()?.parse::<i64>().ok()?;
    Some(c & 0xff)
}

/// SQLITE_BUSY (5) e SQLITE_LOCKED (6), com os codigos estendidos deles (o byte de baixo), e a espera por uma conexao.
pub(crate) fn ocupado(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::PoolTimedOut) || matches!(codigo_do_sqlite(e), Some(5 | 6))
}

impl From<sqlx::migrate::MigrateError> for Erro {
    fn from(e: sqlx::migrate::MigrateError) -> Self {
        Erro::Interno(e.to_string())
    }
}

impl From<serde_json::Error> for Erro {
    fn from(e: serde_json::Error) -> Self {
        Erro::Interno(e.to_string())
    }
}
