// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dados de exemplo: um punhado de fichas, negocios e tarefas ficticios para ver o sistema funcionando antes do
//! primeiro cadastro real, e um passo so' para tirar tudo.
//!
//! Regras:
//! * a marca e' a coluna `exemplo`, nunca o nome; o que nasce depois numa ficha (ou negocio) de exemplo herda a
//!   marca ([`marca_de`]), entao sai junto;
//! * carregar nao grava evento por linha (o exemplo nao tem historia); a trilha leva uma linha com as contagens;
//! * sem documento e sem telefone; o e-mail e' do dominio reservado `example.com` (RFC 2606): nada que um cadastro
//!   real repita e que a busca de duplicidade confunda;
//! * remover e' a exclusao logica de sempre: o que foi registrado sobre um exemplo mexido fica na linha do tempo.
//!   Quem remove confirma as contagens que viu; se mudaram no meio, nada sai.

use crm360_tipos::exemplo::{Exemplos, RemoverExemplos, MEXIDOS_MAX};
use crm360_tipos::tarefa::TipoTarefa;
use serde_json::json;
use sqlx::SqliteConnection;
use time::{Duration, OffsetDateTime};

use crate::banco::Banco;
use crate::erro::{Erro, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::mensagens::{texto as msg, Idioma};
use crate::{funil, tempo, texto};

/// Tipos de evento (trilha).
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Exemplos carregados; `dados`: `pessoas`, `negocios`, `tarefas`.
    pub const CARREGADOS: Codigo = "exemplos.carregados";
    /// Exemplos removidos; `dados`: `pessoas`, `negocios`, `tarefas`.
    pub const REMOVIDOS: Codigo = "exemplos.removidos";
}

/// A marca de exemplo de um negocio ou tarefa novo: 1 quando a ficha ou o negocio a que ele pertence e' de exemplo.
pub(crate) async fn marca_de(
    c: &mut SqliteConnection,
    pessoa_id: Option<i64>,
    negocio_id: Option<i64>,
) -> Resultado<i64> {
    let m: i64 = sqlx::query_scalar(
        "SELECT COALESCE((SELECT exemplo FROM pessoa WHERE id = ?1), 0)
              | COALESCE((SELECT exemplo FROM negocio WHERE id = ?2), 0)",
    )
    .bind(pessoa_id)
    .bind(negocio_id)
    .fetch_one(&mut *c)
    .await?;
    Ok(m)
}

async fn contagens(c: &mut SqliteConnection) -> Resultado<RemoverExemplos> {
    let (pessoas, negocios, tarefas): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM pessoa WHERE exemplo = 1 AND excluido_em IS NULL),
                (SELECT count(*) FROM negocio WHERE exemplo = 1 AND excluido_em IS NULL),
                (SELECT count(*) FROM tarefa WHERE exemplo = 1 AND excluido_em IS NULL)",
    )
    .fetch_one(&mut *c)
    .await?;
    Ok(RemoverExemplos {
        pessoas,
        negocios,
        tarefas,
    })
}

async fn situacao_em(c: &mut SqliteConnection) -> Resultado<Exemplos> {
    let n = contagens(&mut *c).await?;
    let mexidos: Vec<String> = sqlx::query_scalar(
        "SELECT nome FROM (
            SELECT 1 AS o, p.id AS i, p.nome AS nome FROM pessoa p
             WHERE p.exemplo = 1 AND p.excluido_em IS NULL
               AND (p.rev > 1 OR EXISTS (SELECT 1 FROM evento e WHERE e.pessoa_id = p.id))
            UNION ALL
            SELECT 2, n.id, n.titulo FROM negocio n
             WHERE n.exemplo = 1 AND n.excluido_em IS NULL
               AND (n.rev > 1 OR EXISTS (SELECT 1 FROM evento e WHERE e.alvo = 'negocio' AND e.alvo_id = n.id))
            UNION ALL
            SELECT 3, t.id, t.titulo FROM tarefa t
             WHERE t.exemplo = 1 AND t.excluido_em IS NULL
               AND (t.rev > 1 OR EXISTS (SELECT 1 FROM evento e WHERE e.alvo = 'tarefa' AND e.alvo_id = t.id))
         ) ORDER BY o, i LIMIT ?",
    )
    .bind(MEXIDOS_MAX as i64)
    .fetch_all(&mut *c)
    .await?;
    Ok(Exemplos {
        pessoas: n.pessoas,
        negocios: n.negocios,
        tarefas: n.tarefas,
        mexidos,
    })
}

/// Quantos exemplos estao no sistema e quais ja' foram mexidos.
pub async fn situacao(b: &Banco) -> Resultado<Exemplos> {
    let mut c = b.pool().acquire().await?;
    situacao_em(&mut c).await
}

/// As etapas ativas (na ordem) do primeiro funil ativo que tem etapa; sem nenhum, cria o funil da semente.
async fn etapas_para_exemplo(c: &mut SqliteConnection, em: &str) -> Resultado<Vec<i64>> {
    let funil_id: Option<i64> = sqlx::query_scalar(
        "SELECT f.id FROM funil f
         WHERE f.arquivado_em IS NULL
           AND EXISTS (SELECT 1 FROM etapa e WHERE e.funil_id = f.id AND e.arquivada_em IS NULL)
         ORDER BY f.posicao, f.id LIMIT 1",
    )
    .fetch_optional(&mut *c)
    .await?;
    let funil_id = match funil_id {
        Some(id) => id,
        None => funil::criar_da_semente(&mut *c, em).await?,
    };
    let etapas: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM etapa WHERE funil_id = ? AND arquivada_em IS NULL ORDER BY posicao, id",
    )
    .bind(funil_id)
    .fetch_all(&mut *c)
    .await?;
    if etapas.is_empty() {
        return Err(Erro::Interno("funil do exemplo sem etapa".into()));
    }
    Ok(etapas)
}

/// Uma ficha de exemplo.
struct FichaEx {
    tipo: &'static str,
    nome: &'static str,
    fantasia: &'static str,
    email: &'static str,
    estagio: &'static str,
    origem: &'static str,
}

const FICHAS: [FichaEx; 5] = [
    FichaEx {
        tipo: "pf",
        nome: "exemplo.pessoa.1",
        fantasia: "",
        email: "mariana@example.com",
        estagio: "em_negociacao",
        origem: "exemplo.origem.site",
    },
    FichaEx {
        tipo: "pj",
        nome: "exemplo.pessoa.2",
        fantasia: "exemplo.fantasia.2",
        email: "compras@example.com",
        estagio: "em_negociacao",
        origem: "exemplo.origem.indicacao",
    },
    FichaEx {
        tipo: "pf",
        nome: "exemplo.pessoa.3",
        fantasia: "",
        email: "rafael@example.com",
        estagio: "cliente",
        origem: "exemplo.origem.indicacao",
    },
    FichaEx {
        tipo: "pj",
        nome: "exemplo.pessoa.4",
        fantasia: "exemplo.fantasia.4",
        email: "contato@example.com",
        estagio: "interessado",
        origem: "exemplo.origem.site",
    },
    FichaEx {
        tipo: "pf",
        nome: "exemplo.pessoa.5",
        fantasia: "",
        email: "juliana@example.com",
        estagio: "interessado",
        origem: "exemplo.origem.evento",
    },
];

/// Um negocio de exemplo: a ficha (indice em [`FICHAS`]), o titulo, o valor, o estado e a etapa (indice nas etapas
/// ativas, cortado na ultima).
struct NegocioEx {
    ficha: usize,
    titulo: &'static str,
    valor_centavos: i64,
    estado: &'static str,
    etapa: usize,
}

const NEGOCIOS: [NegocioEx; 4] = [
    NegocioEx {
        ficha: 0,
        titulo: "exemplo.negocio.1",
        valor_centavos: 150_000,
        estado: "aberto",
        etapa: 0,
    },
    NegocioEx {
        ficha: 1,
        titulo: "exemplo.negocio.2",
        valor_centavos: 480_000,
        estado: "aberto",
        etapa: 2,
    },
    NegocioEx {
        ficha: 2,
        titulo: "exemplo.negocio.3",
        valor_centavos: 90_000,
        estado: "ganho",
        etapa: 3,
    },
    NegocioEx {
        ficha: 3,
        titulo: "exemplo.negocio.4",
        valor_centavos: 220_000,
        estado: "perdido",
        etapa: 1,
    },
];

/// Uma tarefa de exemplo: o titulo, o tipo, o dia (relativo a hoje), a ficha e o negocio (indices).
struct TarefaEx {
    titulo: &'static str,
    tipo: TipoTarefa,
    dias: i64,
    ficha: usize,
    negocio: Option<usize>,
}

const TAREFAS: [TarefaEx; 3] = [
    TarefaEx {
        titulo: "exemplo.tarefa.1",
        tipo: TipoTarefa::Ligacao,
        dias: -1,
        ficha: 0,
        negocio: Some(0),
    },
    TarefaEx {
        titulo: "exemplo.tarefa.2",
        tipo: TipoTarefa::Email,
        dias: 0,
        ficha: 1,
        negocio: Some(1),
    },
    TarefaEx {
        titulo: "exemplo.tarefa.3",
        tipo: TipoTarefa::Visita,
        dias: 1,
        ficha: 4,
        negocio: None,
    },
];

/// Carrega os exemplos numa transacao. Recusa se ja' ha' exemplo no sistema. As tarefas ficam com quem carregou.
pub async fn carregar(b: &Banco, autor: &Autor, agora: OffsetDateTime) -> Resultado<Exemplos> {
    let Some(usuario) = autor.usuario_id else {
        return Err(Erro::SemPermissao);
    };
    let em = tempo::texto(agora);
    let hoje = agora.to_offset(b.fuso()).date();
    let t = |c: &str| msg(c, Idioma::PtBr).to_string();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let ja = contagens(&mut tx).await?;
    if ja.pessoas + ja.negocios + ja.tarefas > 0 {
        return Err(Erro::Conflito("exemplo.ja_carregado"));
    }
    let etapas = etapas_para_exemplo(&mut tx, &em).await?;
    let motivo: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM motivo_perda WHERE ativo = 1 ORDER BY posicao, id LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await?;

    let mut fichas = Vec::with_capacity(FICHAS.len());
    for f in &FICHAS {
        let nome = t(f.nome);
        let fantasia = if f.fantasia.is_empty() {
            String::new()
        } else {
            t(f.fantasia)
        };
        let id = sqlx::query(
            "INSERT INTO pessoa (tipo, nome, nome_busca, fantasia, estagio, origem, responsavel_id, criado_em,
                                 criado_por, atualizado_em, exemplo)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)",
        )
        .bind(f.tipo)
        .bind(&nome)
        .bind(texto::comparavel(&nome))
        .bind(&fantasia)
        .bind(f.estagio)
        .bind(t(f.origem))
        .bind(usuario)
        .bind(&em)
        .bind(usuario)
        .bind(&em)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        sqlx::query(
            "INSERT INTO pessoa_contato (pessoa_id, tipo, valor, chave, principal) VALUES (?, 'email', ?, ?, 1)",
        )
        .bind(id)
        .bind(f.email)
        .bind(f.email)
        .execute(&mut *tx)
        .await?;
        fichas.push(id);
    }

    let mut negocios = Vec::with_capacity(NEGOCIOS.len());
    for n in &NEGOCIOS {
        let titulo = t(n.titulo);
        let etapa = etapas[n.etapa.min(etapas.len() - 1)];
        let (motivo_id, fechado) = match n.estado {
            "aberto" => (None, None),
            "perdido" => (motivo, Some(em.as_str())),
            _ => (None, Some(em.as_str())),
        };
        // perdido sem motivo ativo nenhum: fica aberto (o banco exige motivo no perdido)
        let (estado, fechado) = if n.estado == "perdido" && motivo_id.is_none() {
            ("aberto", None)
        } else {
            (n.estado, fechado)
        };
        let id = sqlx::query(
            "INSERT INTO negocio (pessoa_id, etapa_id, titulo, titulo_busca, valor_centavos, responsavel_id, estado,
                                  motivo_perda_id, fechado_em, etapa_desde, criado_em, criado_por, atualizado_em,
                                  exemplo)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)",
        )
        .bind(fichas[n.ficha])
        .bind(etapa)
        .bind(&titulo)
        .bind(texto::comparavel(&titulo))
        .bind(n.valor_centavos)
        .bind(usuario)
        .bind(estado)
        .bind(motivo_id)
        .bind(fechado)
        .bind(&em)
        .bind(&em)
        .bind(usuario)
        .bind(&em)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        negocios.push(id);
    }

    for x in &TAREFAS {
        let titulo = t(x.titulo);
        let dia = tempo::data_texto(hoje + Duration::days(x.dias));
        sqlx::query(
            "INSERT INTO tarefa (titulo, titulo_busca, tipo, dia, hora, pessoa_id, negocio_id, responsavel_id,
                                 criado_em, criado_por, atualizado_em, exemplo)
             VALUES (?, ?, ?, ?, '', ?, ?, ?, ?, ?, ?, 1)",
        )
        .bind(&titulo)
        .bind(texto::comparavel(&titulo))
        .bind(x.tipo.codigo())
        .bind(&dia)
        .bind(fichas[x.ficha])
        .bind(x.negocio.map(|i| negocios[i]))
        .bind(usuario)
        .bind(&em)
        .bind(usuario)
        .bind(&em)
        .execute(&mut *tx)
        .await?;
    }

    let feito = contagens(&mut tx).await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::CARREGADOS,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "pessoas": feito.pessoas, "negocios": feito.negocios, "tarefas": feito.tarefas }),
        },
    )
    .await?;
    let s = situacao_em(&mut tx).await?;
    tx.commit().await?;
    Ok(s)
}

/// Remove os exemplos (exclusao logica) numa transacao, se as contagens ainda sao as que a pessoa viu.
pub async fn remover(
    b: &Banco,
    visto: &RemoverExemplos,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<()> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let n = contagens(&mut tx).await?;
    if n != *visto {
        return Err(Erro::Conflito("exemplo.mudou"));
    }
    if n.pessoas + n.negocios + n.tarefas == 0 {
        return Ok(());
    }
    for tabela in [
        "UPDATE tarefa SET excluido_em = ?1, rev = rev + 1, atualizado_em = ?1 WHERE exemplo = 1 AND excluido_em IS NULL",
        "UPDATE negocio SET excluido_em = ?1, rev = rev + 1, atualizado_em = ?1 WHERE exemplo = 1 AND excluido_em IS NULL",
        "UPDATE pessoa SET excluido_em = ?1, rev = rev + 1, atualizado_em = ?1 WHERE exemplo = 1 AND excluido_em IS NULL",
    ] {
        sqlx::query(tabela).bind(&em).execute(&mut *tx).await?;
    }
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::REMOVIDOS,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "pessoas": n.pessoas, "negocios": n.negocios, "tarefas": n.tarefas }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
