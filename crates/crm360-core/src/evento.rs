// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A linha do tempo e a trilha de auditoria: a mesma tabela, so' de insercao.
//!
//! Todo modulo grava aqui, DENTRO da transacao da propria mudanca: se o evento falha, a mudanca nao fica, e o
//! autor vai junto na mesma linha (nada de carimbar o autor depois). O banco recusa alterar ou apagar um evento
//! (trigger `evento_nao_se_altera`); a unica alteracao aceita e' a anonimizacao, que esvazia `dados`.
//!
//! `dados` leva os valores do evento sem repetir dado pessoal que ja' esta na ficha: a alteracao registra o NOME
//! dos campos que mudaram, nao o valor antigo nem o novo.

use crm360_tipos::pessoa::Evento;
use serde_json::Value;
use sqlx::SqliteConnection;

use crate::erro::Resultado;
use crate::mensagens::Codigo;

/// Quem fez.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Autor {
    /// O usuario, quando foi uma pessoa logada.
    pub usuario_id: Option<i64>,
    /// Por onde veio.
    pub origem: Origem,
}

impl Autor {
    /// O proprio sistema (rotina, migracao, dados de exemplo).
    pub fn sistema() -> Self {
        Self {
            usuario_id: None,
            origem: Origem::Sistema,
        }
    }

    /// Um usuario pela interface.
    pub fn usuario(id: i64) -> Self {
        Self {
            usuario_id: Some(id),
            origem: Origem::Humano,
        }
    }
}

/// Por onde a mudanca veio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origem {
    /// Uma pessoa, pela interface.
    Humano,
    /// O proprio sistema.
    Sistema,
    /// Importacao de planilha.
    Importacao,
    /// Outro programa, pela API.
    Api,
}

impl Origem {
    /// O codigo gravado.
    pub fn codigo(self) -> &'static str {
        match self {
            Origem::Humano => "humano",
            Origem::Sistema => "sistema",
            Origem::Importacao => "importacao",
            Origem::Api => "api",
        }
    }
}

/// Tipos de evento de pessoa. O texto de cada um esta no catalogo, com o prefixo `evento.`.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Ficha criada.
    pub const PESSOA_CADASTRADA: Codigo = "pessoa.cadastrada";
    /// Ficha alterada; `dados.campos` = nomes dos campos.
    pub const PESSOA_ALTERADA: Codigo = "pessoa.alterada";
    /// Estagio mudou; `dados.de` e `dados.para`.
    pub const PESSOA_ESTAGIO: Codigo = "pessoa.estagio";
    /// Ficha excluida (exclusao logica).
    pub const PESSOA_EXCLUIDA: Codigo = "pessoa.excluida";
    /// Nota; `dados.texto`.
    pub const PESSOA_NOTA: Codigo = "pessoa.nota";

    /// Os tipos que contam como contato real com a pessoa (para "dias sem contato"). Cadastro, alteracao e mudanca
    /// de estagio nao contam: nao sao conversa com ela.
    pub const CONTATO_REAL: &[Codigo] = &[PESSOA_NOTA];

    /// O grupo "notas" da linha do tempo.
    pub const NOTAS: &[Codigo] = &[PESSOA_NOTA];

    /// O grupo "mudancas" da linha do tempo: o que mudou na ficha.
    pub const MUDANCAS: &[Codigo] = &[
        PESSOA_CADASTRADA,
        PESSOA_ALTERADA,
        PESSOA_ESTAGIO,
        PESSOA_EXCLUIDA,
    ];

    /// Os tipos de um grupo da linha do tempo.
    pub fn do_grupo(g: crm360_tipos::pessoa::GrupoEvento) -> &'static [Codigo] {
        match g {
            crm360_tipos::pessoa::GrupoEvento::Notas => NOTAS,
            crm360_tipos::pessoa::GrupoEvento::Mudancas => MUDANCAS,
        }
    }

    /// Os tipos como lista de literais SQL (`'a', 'b'`). So' para constantes do codigo, nunca texto de quem pede.
    pub(crate) fn literais(tipos: &[Codigo]) -> String {
        tipos
            .iter()
            .map(|t| format!("'{t}'"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Todos os tipos (o teste do catalogo confere o texto de cada um).
    pub const TODOS: &[Codigo] = &[
        PESSOA_CADASTRADA,
        PESSOA_ALTERADA,
        PESSOA_ESTAGIO,
        PESSOA_EXCLUIDA,
        PESSOA_NOTA,
        crate::sessao::tipo::ENTRADA,
        crate::sessao::tipo::FALHA,
        crate::sessao::tipo::SAIDA,
        crate::usuario::tipo::CRIADO,
        crate::usuario::tipo::ALTERADO,
        crate::usuario::tipo::SENHA_TROCADA,
        crate::usuario::tipo::SENHA_REDEFINIDA,
        crate::usuario::tipo::DESBLOQUEADO,
    ];
}

/// Um evento a gravar.
#[derive(Debug, Clone)]
pub struct Novo<'a> {
    /// O tipo.
    pub tipo: Codigo,
    /// A pessoa, se for de uma pessoa.
    pub pessoa_id: Option<i64>,
    /// A tabela do registro alvo, quando nao e' a propria pessoa.
    pub alvo: &'a str,
    /// O id do registro alvo.
    pub alvo_id: Option<i64>,
    /// Os valores.
    pub dados: Value,
}

impl<'a> Novo<'a> {
    /// Evento de uma pessoa.
    pub fn de_pessoa(tipo: Codigo, pessoa_id: i64, dados: Value) -> Self {
        Self {
            tipo,
            pessoa_id: Some(pessoa_id),
            alvo: "",
            alvo_id: None,
            dados,
        }
    }
}

/// Grava o evento na conexao (ou transacao) de quem chama e devolve o id.
pub async fn registrar(
    conexao: &mut SqliteConnection,
    autor: &Autor,
    em: &str,
    novo: Novo<'_>,
) -> Resultado<i64> {
    Ok(sqlx::query(
        "INSERT INTO evento (em, tipo, pessoa_id, usuario_id, alvo, alvo_id, dados, origem)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(em)
    .bind(novo.tipo)
    .bind(novo.pessoa_id)
    .bind(autor.usuario_id)
    .bind(novo.alvo)
    .bind(novo.alvo_id)
    .bind(novo.dados.to_string())
    .bind(autor.origem.codigo())
    .execute(conexao)
    .await?
    .last_insert_rowid())
}

#[derive(sqlx::FromRow)]
pub(crate) struct Linha {
    id: i64,
    em: String,
    tipo: String,
    pessoa_id: Option<i64>,
    usuario_id: Option<i64>,
    dados: String,
    origem: String,
    anonimizado: i64,
    autor: String,
}

/// As colunas de [`Linha`], para `SELECT ... FROM evento`.
pub(crate) const COLUNAS: &str = "id, em, tipo, pessoa_id, usuario_id, dados, origem, anonimizado,
    COALESCE((SELECT u.nome FROM usuario u WHERE u.id = evento.usuario_id), '') AS autor";

impl Linha {
    pub(crate) fn evento(self) -> Evento {
        Evento {
            id: self.id,
            em: self.em,
            tipo: self.tipo,
            pessoa_id: self.pessoa_id,
            usuario_id: self.usuario_id,
            autor: self.autor,
            dados: serde_json::from_str(&self.dados).unwrap_or(Value::Null),
            origem: self.origem,
            anonimizado: self.anonimizado == 1,
        }
    }
}

/// A trilha de auditoria: todos os eventos, do mais novo para o mais antigo, com filtro e cursor.
pub async fn trilha(
    b: &crate::banco::Banco,
    busca: &crm360_tipos::acesso::BuscaTrilha,
) -> Resultado<crm360_tipos::pessoa::Pagina<Evento>> {
    let limite = if busca.limite <= 0 {
        50
    } else {
        busca.limite.min(200)
    };
    let alvo = match busca.alvo.as_deref() {
        None | Some("") => "",
        Some("usuario") => "AND alvo = 'usuario'",
        Some("pessoa") => "AND pessoa_id IS NOT NULL",
        Some(_) => {
            return Err(crate::erro::Erro::campo(
                "alvo",
                "geral.requisicao_invalida",
            ))
        }
    };
    let sql = format!(
        "SELECT {COLUNAS} FROM evento WHERE (?1 IS NULL OR usuario_id = ?1) AND (?2 IS NULL OR id < ?2) {alvo}
         ORDER BY id DESC LIMIT ?3"
    );
    let mut linhas: Vec<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(busca.usuario_id)
        .bind(busca.antes_de)
        .bind(limite + 1)
        .fetch_all(b.pool())
        .await?;
    let mais = linhas.len() as i64 > limite;
    linhas.truncate(limite as usize);
    let itens: Vec<Evento> = linhas.into_iter().map(Linha::evento).collect();
    let proxima = if mais {
        itens.last().map(|e| e.id)
    } else {
        None
    };
    Ok(crm360_tipos::pessoa::Pagina { itens, proxima })
}

/// O texto de catalogo de um tipo de evento.
pub fn codigo_do_texto(tipo: &str) -> String {
    format!("evento.{tipo}")
}
