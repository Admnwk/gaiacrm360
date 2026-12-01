// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A busca global: pessoas, negocios e tarefas de uma vez.
//!
//! O termo vai para a forma comparavel (sem acento, minusculo) e TODAS as palavras precisam aparecer, em qualquer
//! ordem. A ordem do achado sai do proprio SQL, sem teto antes de ordenar (um teto antes esconderia o melhor achado
//! de uma base grande): igual, comeca, palavra que comeca, contem; no empate, o mais curto e o mais antigo.
//!
//! Documento e contato acham so' pelo valor inteiro (o mesmo da lista de Pessoas), e o achado nunca os repete. O
//! grupo que o perfil nao le nem roda; o grupo que falha volta com o codigo do erro e os outros seguem.

use crm360_tipos::busca::{
    self as tipos, AchadoNegocio, AchadoPessoa, AchadoTarefa, GrupoNegocios, GrupoPessoas,
    GrupoTarefas, ResultadoBusca, POR_GRUPO,
};
use crm360_tipos::negocio::EstadoNegocio;
use crm360_tipos::pessoa::{Estagio, TipoPessoa};
use crm360_tipos::tarefa::EstadoTarefa;
use sqlx::sqlite::SqliteRow;
use sqlx::Row;

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::{documento, texto};

/// Os grupos que o perfil le.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fontes {
    /// Pessoas (quem le a lista).
    pub pessoas: bool,
    /// Negocios (quem le o funil).
    pub negocios: bool,
    /// Tarefas (quem le a lista; o mesmo de `GET /tarefas`).
    pub tarefas: bool,
}

/// O termo normalizado e as condicoes que se repetem em toda fonte. Cada condicao empilha os seus valores em
/// `binds` na hora em que e' escrita: o SQL tem que ser montado na mesma ordem do texto.
struct Termo {
    /// O termo inteiro na forma comparavel.
    inteiro: String,
    /// As palavras, ja' escapadas para o LIKE.
    palavras: Vec<String>,
}

impl Termo {
    fn de(t: &str) -> Self {
        let inteiro = texto::comparavel(t);
        let palavras = inteiro.split(' ').map(texto::escapar_like).collect();
        Self { inteiro, palavras }
    }

    /// Todas as palavras em `coluna`.
    fn todas(&self, coluna: &str, binds: &mut Vec<String>) -> String {
        let partes: Vec<String> = self
            .palavras
            .iter()
            .map(|p| {
                binds.push(format!("%{p}%"));
                format!("{coluna} LIKE ? ESCAPE char(92)")
            })
            .collect();
        format!("({})", partes.join(" AND "))
    }

    /// A ordem do achado em `coluna`: 0 igual, 1 comeca, 2 palavra que comeca, 3 contem (as palavras soltas).
    fn ordem(&self, coluna: &str, binds: &mut Vec<String>) -> String {
        let e = texto::escapar_like(&self.inteiro);
        binds.push(self.inteiro.clone());
        binds.push(format!("{e}%"));
        binds.push(format!("% {e}%"));
        format!(
            "CASE WHEN {coluna} = ? THEN 0 WHEN {coluna} LIKE ? ESCAPE char(92) THEN 1              WHEN {coluna} LIKE ? ESCAPE char(92) THEN 2 ELSE 3 END"
        )
    }
}

fn consulta<'q>(
    sql: &'q str,
    binds: &'q [String],
) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments> {
    binds
        .iter()
        .fold(sqlx::query(sqlx::AssertSqlSafe(sql)), |q, v| {
            q.bind(v.clone())
        })
}

/// Procura `q` nas fontes que o perfil le. `q` curto (menos de 2 caracteres) = [`Erro::Campos`] em `q`.
pub async fn buscar(b: &Banco, q: &str, f: Fontes) -> Resultado<ResultadoBusca> {
    let Some(t) = tipos::termo(q) else {
        return Err(Erro::Campos(vec![Problema::novo("q", "busca.termo_curto")]));
    };
    let termo = Termo::de(&t);
    let mut r = ResultadoBusca::default();
    if f.pessoas {
        r.pessoas = Some(match pessoas(b, &t, &termo).await {
            Ok((itens, mais)) => GrupoPessoas {
                itens,
                mais,
                erro: None,
            },
            Err(e) => GrupoPessoas {
                erro: Some(e.codigo().into()),
                ..Default::default()
            },
        });
    }
    if f.negocios {
        r.negocios = Some(match negocios(b, &termo).await {
            Ok((itens, mais)) => GrupoNegocios {
                itens,
                mais,
                erro: None,
            },
            Err(e) => GrupoNegocios {
                erro: Some(e.codigo().into()),
                ..Default::default()
            },
        });
    }
    if f.tarefas {
        r.tarefas = Some(match tarefas(b, &termo).await {
            Ok((itens, mais)) => GrupoTarefas {
                itens,
                mais,
                erro: None,
            },
            Err(e) => GrupoTarefas {
                erro: Some(e.codigo().into()),
                ..Default::default()
            },
        });
    }
    Ok(r)
}

/// Corta em [`POR_GRUPO`] e diz se havia mais (a consulta pede um a mais).
fn cortar<T>(mut v: Vec<T>) -> (Vec<T>, bool) {
    let mais = v.len() > POR_GRUPO;
    v.truncate(POR_GRUPO);
    (v, mais)
}

const LIMITE: i64 = POR_GRUPO as i64 + 1;

async fn pessoas(b: &Banco, t: &str, termo: &Termo) -> Resultado<(Vec<AchadoPessoa>, bool)> {
    // o valor inteiro de documento ou contato: o achado exato, que vem primeiro
    let doc = documento::normalizar(t);
    let doc = (doc.len() >= 11).then_some(doc);
    let pais = b.pais();
    let chaves: Vec<String> = [pais.telefone_chave(t), pais.email_chave(t)]
        .into_iter()
        .flatten()
        .collect();
    let exato = |binds: &mut Vec<String>| -> String {
        let mut ou = Vec::new();
        if let Some(d) = &doc {
            ou.push("p.documento = ?".to_string());
            binds.push(d.clone());
        }
        for c in &chaves {
            ou.push(
                "EXISTS (SELECT 1 FROM pessoa_contato c WHERE c.pessoa_id = p.id AND c.chave = ?)"
                    .into(),
            );
            binds.push(c.clone());
        }
        if ou.is_empty() {
            "0".into()
        } else {
            format!("({})", ou.join(" OR "))
        }
    };
    let mut binds = Vec::new();
    let exato_ordem = exato(&mut binds);
    let ordem_nome = termo.ordem("p.nome_busca", &mut binds);
    let nome = termo.todas("p.nome_busca", &mut binds);
    let exato_onde = exato(&mut binds);
    let sql = format!(
        "SELECT p.id, p.tipo, p.nome, p.estagio, p.exemplo,
                CASE WHEN {exato_ordem} THEN 0 ELSE {ordem_nome} END AS ordem
         FROM pessoa p
         WHERE p.excluido_em IS NULL AND ({nome} OR {exato_onde})
         ORDER BY ordem, length(p.nome_busca), p.id
         LIMIT {LIMITE}"
    );
    let linhas = consulta(&sql, &binds).fetch_all(b.pool()).await?;
    let v = linhas
        .iter()
        .map(|l: &SqliteRow| -> Resultado<AchadoPessoa> {
            let tipo: String = l.try_get("tipo")?;
            let estagio: String = l.try_get("estagio")?;
            Ok(AchadoPessoa {
                id: l.try_get("id")?,
                tipo: TipoPessoa::do_codigo(&tipo)
                    .ok_or_else(|| Erro::Interno(format!("tipo de pessoa {tipo}")))?,
                nome: l.try_get("nome")?,
                estagio: Estagio::do_codigo(&estagio)
                    .ok_or_else(|| Erro::Interno(format!("estagio {estagio}")))?,
                exemplo: l.try_get::<i64, _>("exemplo")? != 0,
            })
        })
        .collect::<Resultado<Vec<_>>>()?;
    Ok(cortar(v))
}

async fn negocios(b: &Banco, termo: &Termo) -> Resultado<(Vec<AchadoNegocio>, bool)> {
    let mut binds = Vec::new();
    let ordem = termo.ordem("n.titulo_busca", &mut binds);
    let titulo = termo.todas("n.titulo_busca", &mut binds);
    let nome = termo.todas("p.nome_busca", &mut binds);
    // o titulo casa de novo dentro da ordem: so' pelo nome da pessoa = 4
    let titulo_de_novo = termo.todas("n.titulo_busca", &mut binds);
    let sql = format!(
        "SELECT n.id, n.titulo, n.pessoa_id, p.nome AS pessoa, n.estado, n.valor_centavos, n.exemplo,
                {ordem} AS ordem_titulo
         FROM negocio n JOIN pessoa p ON p.id = n.pessoa_id
         WHERE n.excluido_em IS NULL AND p.excluido_em IS NULL AND ({titulo} OR {nome})
         ORDER BY CASE WHEN {titulo_de_novo} THEN ordem_titulo ELSE 4 END,
                  n.estado <> 'aberto', length(n.titulo_busca), n.id
         LIMIT {LIMITE}"
    );
    let linhas = consulta(&sql, &binds).fetch_all(b.pool()).await?;
    let v = linhas
        .iter()
        .map(|l: &SqliteRow| -> Resultado<AchadoNegocio> {
            let estado: String = l.try_get("estado")?;
            Ok(AchadoNegocio {
                id: l.try_get("id")?,
                titulo: l.try_get("titulo")?,
                pessoa_id: l.try_get("pessoa_id")?,
                pessoa: l.try_get("pessoa")?,
                estado: EstadoNegocio::do_codigo(&estado)
                    .ok_or_else(|| Erro::Interno(format!("estado de negocio {estado}")))?,
                valor_centavos: l.try_get("valor_centavos")?,
                exemplo: l.try_get::<i64, _>("exemplo")? != 0,
            })
        })
        .collect::<Resultado<Vec<_>>>()?;
    Ok(cortar(v))
}

async fn tarefas(b: &Banco, termo: &Termo) -> Resultado<(Vec<AchadoTarefa>, bool)> {
    let mut binds = Vec::new();
    let titulo = termo.todas("t.titulo_busca", &mut binds);
    let ordem = termo.ordem("t.titulo_busca", &mut binds);
    let sql = format!(
        "SELECT t.id, t.titulo, t.dia, t.estado, t.pessoa_id, t.negocio_id, t.exemplo
         FROM tarefa t
         WHERE t.excluido_em IS NULL AND {titulo}
         ORDER BY t.estado <> 'aberta', {ordem}, length(t.titulo_busca), t.dia, t.id
         LIMIT {LIMITE}"
    );
    let linhas = consulta(&sql, &binds).fetch_all(b.pool()).await?;
    let v = linhas
        .iter()
        .map(|l: &SqliteRow| -> Resultado<AchadoTarefa> {
            let estado: String = l.try_get("estado")?;
            Ok(AchadoTarefa {
                id: l.try_get("id")?,
                titulo: l.try_get("titulo")?,
                dia: l.try_get("dia")?,
                estado: EstadoTarefa::do_codigo(&estado)
                    .ok_or_else(|| Erro::Interno(format!("estado de tarefa {estado}")))?,
                pessoa_id: l.try_get("pessoa_id")?,
                negocio_id: l.try_get("negocio_id")?,
                exemplo: l.try_get::<i64, _>("exemplo")? != 0,
            })
        })
        .collect::<Resultado<Vec<_>>>()?;
    Ok(cortar(v))
}

/// Preenche o `titulo_busca` que falta (NULL: linha de antes da migracao 20). Roda ao abrir o banco; devolve quantas
/// linhas preencheu.
pub async fn preencher(b: &Banco) -> Resultado<u64> {
    preencher_pool(b.pool()).await
}

pub(crate) async fn preencher_pool(pool: &sqlx::SqlitePool) -> Resultado<u64> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let mut feitas = 0;
    for tabela in ["negocio", "tarefa"] {
        let linhas: Vec<(i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT id, titulo FROM {tabela} WHERE titulo_busca IS NULL"
        )))
        .fetch_all(&mut *tx)
        .await?;
        for (id, titulo) in linhas {
            feitas += sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {tabela} SET titulo_busca = ? WHERE id = ?"
            )))
            .bind(texto::comparavel(&titulo))
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
    }
    tx.commit().await?;
    Ok(feitas)
}
