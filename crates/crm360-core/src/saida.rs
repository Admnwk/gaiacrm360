// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Avisos para outro sistema (webhook de saida): destinos, a fila e a regra de cada tentativa.
//!
//! A fila nasce da tabela `evento`, que cada modulo grava dentro da propria transacao: cada destino tem um cursor
//! (`ultimo_evento`) e [`enfileirar`] cria uma entrega para cada evento novo de um tipo que ele assina. Nenhum modulo
//! precisa saber que existe aviso, e o aviso so' sai de mudanca que ficou gravada.
//!
//! O corpo e' montado na hora da entrega ([`reservar`]), a partir do evento e da ficha de agora; nunca e' guardado.
//! Evento ou ficha anonimizados = a entrega e' cancelada sem sair nada. Sem a opcao `com_contato`, o corpo leva so'
//! ids, codigos, valores e nomes de etapa e de motivo: nenhum nome, contato ou titulo.
//!
//! Este modulo nao fala com a rede: quem envia e' a borda, que devolve o resultado em [`registrar`]. A conferencia do
//! endereco (so' `https` para fora, nunca o proprio computador nem a rede interna sem permissao) e' da borda, no
//! cadastro e a cada entrega; aqui ficam so' as regras que nao dependem da rede.

use serde_json::{json, Map, Value};
use sqlx::{Row, SqliteConnection};
use time::{Duration, OffsetDateTime};

use crm360_tipos::entrada::SegredoGirado;
use crm360_tipos::saida::{AlteraDestino, Destino, DestinoCriado, NovoDestino, Tentativa};

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, tipo as ev, Autor, Novo};
use crate::mensagens::Codigo;
use crate::{acaso, entrada, tempo, texto};

/// Os tipos de evento que um destino pode assinar.
pub const TIPOS: &[Codigo] = &[
    ev::PESSOA_CADASTRADA,
    ev::PESSOA_ALTERADA,
    ev::PESSOA_ESTAGIO,
    ev::NEGOCIO_ABERTO,
    ev::NEGOCIO_ETAPA,
    ev::NEGOCIO_GANHO,
    ev::NEGOCIO_PERDIDO,
    ev::NEGOCIO_REABERTO,
    ev::TAREFA_CRIADA,
    ev::TAREFA_FEITA,
    ev::ENTRADA_ACEITA,
];

/// O tipo da entrega do botao Testar.
pub const TESTE: &str = "teste";

/// A espera depois de cada tentativa que falhou (a 1a espera vem depois da 1a falha). Depois da ultima, a entrega
/// desiste: sao `RETENTATIVAS.len() + 1` tentativas ao todo, em uns 3 dias (um fim de semana sem internet nao perde
/// aviso).
pub const RETENTATIVAS: [Duration; 9] = [
    Duration::seconds(5),
    Duration::minutes(5),
    Duration::minutes(30),
    Duration::hours(2),
    Duration::hours(5),
    Duration::hours(10),
    Duration::hours(14),
    Duration::hours(20),
    Duration::hours(24),
];

/// A maior das esperas, com os 10% de [`espera`].
const ESPERA_MAXIMA: Duration = Duration::hours(27);

/// Quantas tentativas uma entrega tem.
pub const TENTATIVAS_MAX: i64 = RETENTATIVAS.len() as i64 + 1;

/// Dias seguidos so' de falha, contados da primeira, que desligam o destino quando uma entrega acaba as tentativas.
pub const DIAS_SEM_SUCESSO: Duration = Duration::days(5);

/// Ate' quantos dias atras [`reenviar_todas`] busca o que nao chegou.
pub const REENVIO_DIAS: i64 = 30;

/// Quanto uma entrega reservada fica presa antes de voltar para a fila (queda no meio do envio).
pub const RESERVA: Duration = Duration::minutes(2);

/// Quantas tentativas o registro guarda por destino.
pub const REGISTRO_MAX: i64 = 200;

/// Quantos eventos a fila olha de uma vez por destino.
const EVENTOS_POR_VEZ: i64 = 500;

/// Destinos por instalacao.
pub const DESTINOS_MAX: i64 = 20;

mod limite {
    pub(super) const NOME: usize = 60;
    pub(super) const URL: usize = 2000;
}

/// Tipos de evento deste modulo (trilha). O texto esta no catalogo, com o prefixo `evento.`.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Destino criado, alterado, excluido ou segredo girado; `dados.acao` diz o que foi feito (sem o segredo).
    pub const DESTINO: Codigo = "saida.destino";
    /// Destino desligado pela regra; `dados.motivo` = `removido` ou `falhas`.
    pub const DESLIGADO: Codigo = "saida.desligado";
}

/// Codigos de resultado que o nucleo e a borda usam (o texto esta no catalogo).
pub mod codigo {
    use crate::mensagens::Codigo;

    /// A reserva venceu sem o resultado gravado (a rodada caiu, ou entregou e nao gravou): conta como tentativa.
    pub const SEM_RESULTADO: Codigo = "saida.sem_resultado";
    /// Nenhum segredo do destino assina: o aviso nao sai sem assinatura.
    pub const SEM_SEGREDO: Codigo = "saida.sem_segredo";
}

/// O resultado de uma tentativa, do jeito que a borda viu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tentou {
    /// O numero que o outro sistema respondeu; `None` = nao respondeu (rede, tempo esgotado, endereco recusado).
    pub resposta: Option<u16>,
    /// O codigo do catalogo (`saida.entregue`, `saida.sem_resposta`, `saida.rede_recusada`, ...).
    pub codigo: Codigo,
    /// Quanto levou.
    pub duracao_ms: i64,
}

/// Uma entrega pronta para sair: o que a borda precisa para enviar e assinar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pacote {
    /// A entrega.
    pub entrega_id: i64,
    /// O destino.
    pub destino_id: i64,
    /// O endereco.
    pub url: String,
    /// O destino pode estar na rede interna.
    pub rede_interna: bool,
    /// Os segredos que assinam (o atual e, logo depois de girar, o anterior).
    pub segredos: Vec<String>,
    /// O `webhook-id`: o mesmo em todas as tentativas.
    pub msg_id: String,
    /// Esta tentativa (1 = a primeira).
    pub tentativa: i64,
    /// O corpo, montado agora.
    pub corpo: Vec<u8>,
    /// O prazo desta reserva: a marca de quem reservou. So' quem tem a marca grava o resultado (a rodada que demorou
    /// alem do prazo perdeu a entrega para a seguinte).
    pub reservada_ate: String,
}

/// O que [`registrar`] fez com a entrega.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Desfecho {
    /// O outro sistema aceitou.
    Entregue,
    /// Volta para a fila em `proxima_em`.
    Tentar,
    /// Desistiu (ultima tentativa ou teste).
    Falhou,
    /// O destino foi desligado por esta tentativa.
    Desligou,
}

// ------------------------------------------------------------------ cadastro

fn conferir(nome: &str, url: &str, eventos: &[String]) -> Resultado<(String, String, Vec<String>)> {
    let mut problemas = Vec::new();
    let nome = texto::espacos_simples(nome);
    if nome.is_empty() {
        problemas.push(Problema::novo("nome", "geral.obrigatorio"));
    } else if nome.chars().count() > limite::NOME {
        problemas.push(Problema::novo("nome", "geral.muito_longo"));
    }
    let url = url.trim().to_string();
    if url.is_empty() {
        problemas.push(Problema::novo("url", "geral.obrigatorio"));
    } else if url.chars().count() > limite::URL {
        problemas.push(Problema::novo("url", "geral.muito_longo"));
    } else if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        problemas.push(Problema::novo("url", "saida.url_invalida"));
    }
    let mut lista: Vec<String> = Vec::new();
    for e in eventos {
        let e = e.trim();
        if !TIPOS.contains(&e) {
            problemas.push(Problema::novo("eventos", "saida.evento_desconhecido"));
            break;
        }
        if !lista.iter().any(|x| x == e) {
            lista.push(e.to_string());
        }
    }
    if lista.is_empty() && problemas.iter().all(|p| p.campo != "eventos") {
        problemas.push(Problema::novo("eventos", "saida.sem_evento"));
    }
    if problemas.is_empty() {
        Ok((nome, url, lista))
    } else {
        Err(Erro::Campos(problemas))
    }
}

async fn registrar_destino(
    c: &mut SqliteConnection,
    autor: &Autor,
    em: &str,
    id: i64,
    dados: Value,
) -> Resultado<()> {
    evento::registrar(
        c,
        autor,
        em,
        Novo {
            tipo: tipo::DESTINO,
            pessoa_id: None,
            alvo: "saida_destino",
            alvo_id: Some(id),
            dados,
        },
    )
    .await?;
    Ok(())
}

/// O que nao chegou e ainda se reenvia: falhou, foi cancelada com o destino ou espera depois de uma falha. Fica de fora o
/// teste, a ficha anonimizada e o que e' velho demais. O `?` e' a hora de agora.
fn nao_chegou() -> String {
    format!(
        "e.estado <> 'entregue' AND (e.estado IN ('falhou', 'cancelada') OR (e.estado = 'pendente' AND e.tentativas > 0))
         AND e.tipo <> '{TESTE}' AND e.ultimo_codigo <> 'saida.anonimizado'
         AND e.criada_em >= strftime('%Y-%m-%dT%H:%M:%SZ', ?, '-{REENVIO_DIAS} days')"
    )
}

/// A leitura do destino. O primeiro `?` e' a hora de agora.
fn select_destino() -> String {
    format!(
        "SELECT {COLUNAS}, (SELECT count(*) FROM saida_entrega e WHERE e.destino_id = d.id AND {})
         FROM saida_destino d WHERE d.excluido_em IS NULL",
        nao_chegou()
    )
}

const COLUNAS: &str = "d.id, d.nome, d.url, d.eventos, d.com_contato, d.rede_interna, d.ativo, d.desligado_motivo,
    d.desligado_em, d.ultimo_sucesso_em, d.falhas_seguidas, d.segredo_anterior_ate, d.rev, d.criado_em,
    (SELECT count(*) FROM saida_entrega e WHERE e.destino_id = d.id AND e.estado <> 'entregue'
        AND e.estado IN ('pendente', 'enviando'))";

fn destino_da_linha(r: &sqlx::sqlite::SqliteRow, em: &str) -> Destino {
    let eventos: String = r.get(3);
    let motivo: String = r.get(7);
    let anterior_ate: Option<String> = r.get(11);
    Destino {
        id: r.get(0),
        nome: r.get(1),
        url: r.get(2),
        eventos: serde_json::from_str(&eventos).unwrap_or_default(),
        com_contato: r.get::<i64, _>(4) == 1,
        rede_interna: r.get::<i64, _>(5) == 1,
        ativo: r.get::<i64, _>(6) == 1,
        desligado_motivo: Some(motivo).filter(|m| !m.is_empty()),
        desligado_em: r.get(8),
        ultimo_sucesso_em: r.get(9),
        falhas_seguidas: r.get(10),
        pendentes: r.get(14),
        nao_entregues: r.get(15),
        segredo_anterior_ate: anterior_ate.filter(|a| a.as_str() > em),
        rev: r.get(12),
        criado_em: r.get(13),
    }
}

async fn destino_vivo(c: &mut SqliteConnection, id: i64, em: &str) -> Resultado<Destino> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{} AND d.id = ?",
        select_destino()
    )))
    .bind(em)
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(Erro::NaoEncontrado)?;
    Ok(destino_da_linha(&r, em))
}

/// Os destinos, por nome.
pub async fn listar(b: &Banco, agora: OffsetDateTime) -> Resultado<Vec<Destino>> {
    let em = tempo::texto(agora);
    let linhas = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{} ORDER BY d.nome COLLATE NOCASE, d.id",
        select_destino()
    )))
    .bind(&em)
    .fetch_all(b.pool())
    .await?;
    Ok(linhas.iter().map(|r| destino_da_linha(r, &em)).collect())
}

/// Um destino.
pub async fn por_id(b: &Banco, id: i64, agora: OffsetDateTime) -> Resultado<Destino> {
    let mut c = b.pool().acquire().await?;
    destino_vivo(&mut c, id, &tempo::texto(agora)).await
}

/// O endereco e se o destino pode estar na rede interna (para a borda conferir antes de testar).
pub async fn endereco(b: &Banco, id: i64) -> Resultado<(String, bool)> {
    let r = sqlx::query(
        "SELECT url, rede_interna FROM saida_destino WHERE id = ? AND excluido_em IS NULL",
    )
    .bind(id)
    .fetch_optional(b.pool())
    .await?
    .ok_or(Erro::NaoEncontrado)?;
    Ok((r.get(0), r.get::<i64, _>(1) == 1))
}

/// O evento mais novo (o ponto de partida de um destino ligado agora).
async fn evento_mais_novo(c: &mut SqliteConnection) -> Resultado<i64> {
    Ok(
        sqlx::query_scalar("SELECT coalesce(max(id), 0) FROM evento")
            .fetch_one(&mut *c)
            .await?,
    )
}

/// Cria um destino, DESLIGADO, e devolve o segredo esta vez so'. A borda confere o endereco antes.
pub async fn criar(
    b: &Banco,
    n: &NovoDestino,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<DestinoCriado> {
    let em = tempo::texto(agora);
    let (nome, url, eventos) = conferir(&n.nome, &n.url, &n.eventos)?;
    if url.starts_with("http://") && !n.rede_interna {
        return Err(Erro::campo("url", "saida.url_sem_https"));
    }
    let segredo = entrada::segredo_novo()?;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let quantos: i64 =
        sqlx::query_scalar("SELECT count(*) FROM saida_destino WHERE excluido_em IS NULL")
            .fetch_one(&mut *tx)
            .await?;
    if quantos >= DESTINOS_MAX {
        return Err(Erro::Conflito("saida.destinos_demais"));
    }
    let id = sqlx::query(
        "INSERT INTO saida_destino (nome, url, segredo, eventos, com_contato, rede_interna, ativo, criado_em,
                                    atualizado_em)
         VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(&nome)
    .bind(&url)
    .bind(&segredo)
    .bind(serde_json::to_string(&eventos).unwrap_or_else(|_| "[]".into()))
    .bind(i64::from(n.com_contato))
    .bind(i64::from(n.rede_interna))
    .bind(&em)
    .bind(&em)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    registrar_destino(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "criado", "nome": nome, "eventos": eventos, "com_contato": n.com_contato,
                "rede_interna": n.rede_interna }),
    )
    .await?;
    let destino = destino_vivo(&mut tx, id, &em).await?;
    tx.commit().await?;
    Ok(DestinoCriado { destino, segredo })
}

/// Cancela o que estava esperando a vez num destino que deixa de enviar.
async fn cancelar_pendentes(
    c: &mut SqliteConnection,
    id: i64,
    em: &str,
    codigo: Codigo,
) -> Resultado<u64> {
    Ok(sqlx::query(
        "UPDATE saida_entrega SET estado = 'cancelada', ultimo_codigo = ?, encerrada_em = ?, reservada_ate = NULL
         WHERE destino_id = ? AND estado IN ('pendente', 'enviando')",
    )
    .bind(codigo)
    .bind(em)
    .bind(id)
    .execute(&mut *c)
    .await?
    .rows_affected())
}

/// Muda o destino. Ligar (de novo) zera as falhas e comeca do evento mais novo; desligar cancela o que esperava. Endereco
/// novo tambem zera as falhas: eram do outro.
pub async fn alterar(
    b: &Banco,
    id: i64,
    a: &AlteraDestino,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<Destino> {
    let em = tempo::texto(agora);
    let (nome, url, eventos) = conferir(&a.nome, &a.url, &a.eventos)?;
    if url.starts_with("http://") && !a.rede_interna {
        return Err(Erro::campo("url", "saida.url_sem_https"));
    }
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = destino_vivo(&mut tx, id, &em).await?;
    if atual.rev != a.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let mut campos = Vec::new();
    if atual.nome != nome {
        campos.push("nome");
    }
    if atual.url != url {
        campos.push("url");
    }
    if atual.eventos != eventos {
        campos.push("eventos");
    }
    if atual.com_contato != a.com_contato {
        campos.push("com_contato");
    }
    if atual.rede_interna != a.rede_interna {
        campos.push("rede_interna");
    }
    if atual.ativo != a.ativo {
        campos.push("ativo");
    }
    if campos.is_empty() {
        return Ok(atual);
    }
    let ligou = a.ativo && !atual.ativo;
    let cursor = if ligou {
        evento_mais_novo(&mut tx).await?
    } else {
        -1
    };
    let feito = sqlx::query(
        "UPDATE saida_destino SET nome = ?5, url = ?6, eventos = ?7, com_contato = ?8, rede_interna = ?9,
                ativo = ?10,
                desligado_motivo = CASE WHEN ?1 THEN '' ELSE desligado_motivo END,
                desligado_em = CASE WHEN ?1 THEN NULL WHEN ?2 THEN ?3 ELSE desligado_em END,
                ligado_em = CASE WHEN ?1 THEN ?3 ELSE ligado_em END,
                falhas_seguidas = CASE WHEN ?1 OR url <> ?6 THEN 0 ELSE falhas_seguidas END,
                falhas_desde = CASE WHEN ?1 OR url <> ?6 THEN NULL ELSE falhas_desde END,
                ultimo_evento = CASE WHEN ?1 THEN ?4 ELSE ultimo_evento END,
                rev = rev + 1, atualizado_em = ?3
         WHERE id = ?11 AND rev = ?12",
    )
    .bind(ligou)
    .bind(!a.ativo && atual.ativo)
    .bind(&em)
    .bind(cursor)
    .bind(&nome)
    .bind(&url)
    .bind(serde_json::to_string(&eventos).unwrap_or_else(|_| "[]".into()))
    .bind(i64::from(a.com_contato))
    .bind(i64::from(a.rede_interna))
    .bind(i64::from(a.ativo))
    .bind(id)
    .bind(a.rev)
    .execute(&mut *tx)
    .await?;
    if feito.rows_affected() != 1 {
        return Err(Erro::Conflito("geral.conflito"));
    }
    if !a.ativo && atual.ativo {
        cancelar_pendentes(&mut tx, id, &em, "saida.destino_desligado").await?;
    }
    registrar_destino(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "alterado", "nome": nome, "campos": campos, "ativo": a.ativo }),
    )
    .await?;
    let novo = destino_vivo(&mut tx, id, &em).await?;
    tx.commit().await?;
    Ok(novo)
}

/// Exclui o destino (exclusao logica) e cancela o que esperava.
pub async fn excluir(
    b: &Banco,
    id: i64,
    rev: i64,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<()> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = destino_vivo(&mut tx, id, &em).await?;
    if atual.rev != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    sqlx::query(
        "UPDATE saida_destino SET ativo = 0, excluido_em = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?",
    )
    .bind(&em)
    .bind(&em)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    cancelar_pendentes(&mut tx, id, &em, "saida.destino_desligado").await?;
    registrar_destino(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "excluido", "nome": atual.nome }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Gira o segredo: o novo assina ja', o anterior assina junto por [`entrada::SEGREDO_ANTERIOR_VALE`].
pub async fn girar_segredo(
    b: &Banco,
    id: i64,
    rev: i64,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<SegredoGirado> {
    let em = tempo::texto(agora);
    let ate = tempo::texto(agora + entrada::SEGREDO_ANTERIOR_VALE);
    let novo = entrada::segredo_novo()?;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = destino_vivo(&mut tx, id, &em).await?;
    if atual.rev != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    sqlx::query(
        "UPDATE saida_destino SET segredo_anterior = segredo, segredo_anterior_ate = ?, segredo = ?,
                rev = rev + 1, atualizado_em = ?
         WHERE id = ? AND rev = ?",
    )
    .bind(&ate)
    .bind(&novo)
    .bind(&em)
    .bind(id)
    .bind(rev)
    .execute(&mut *tx)
    .await?;
    registrar_destino(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "segredo", "nome": atual.nome }),
    )
    .await?;
    tx.commit().await?;
    Ok(SegredoGirado {
        segredo: novo,
        anterior_ate: ate,
        rev: rev + 1,
    })
}

// ------------------------------------------------------------------ a fila

/// Um id de mensagem novo (`msg_` + 16 bytes aleatorios).
fn msg_id() -> Resultado<String> {
    let mut b = [0u8; 16];
    acaso::encher(&mut b)?;
    Ok(format!("msg_{}", acaso::hex(&b)))
}

/// Cria as entregas dos eventos novos de cada destino ligado e anda o cursor. Devolve quantas criou.
pub async fn enfileirar(b: &Banco, agora: OffsetDateTime) -> Resultado<u64> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let destinos = sqlx::query(
        "SELECT id, eventos, ultimo_evento FROM saida_destino WHERE ativo = 1 AND excluido_em IS NULL",
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut criadas = 0;
    for d in destinos {
        let id: i64 = d.get(0);
        let cursor: i64 = d.get(2);
        let Ok(assinados) = serde_json::from_str::<Vec<String>>(&d.get::<String, _>(1)) else {
            // o cursor fica onde esta': os eventos esperam a lista ser arrumada (salvar o destino de novo), em vez de
            // passarem sem sair
            tracing::error!(
                destino = id,
                "lista de eventos do destino ilegivel; nada sai dele ate' arrumar"
            );
            continue;
        };
        // o evento de ficha, negocio ou tarefa de exemplo nao sai (o cursor anda por cima dele igual)
        let eventos = sqlx::query(
            "SELECT e.id, e.tipo,
                    COALESCE((SELECT p.exemplo FROM pessoa p WHERE p.id = e.pessoa_id), 0)
                  | CASE e.alvo
                        WHEN 'negocio' THEN COALESCE((SELECT n.exemplo FROM negocio n WHERE n.id = e.alvo_id), 0)
                        WHEN 'tarefa' THEN COALESCE((SELECT t.exemplo FROM tarefa t WHERE t.id = e.alvo_id), 0)
                        ELSE 0
                    END
             FROM evento e WHERE e.id > ? ORDER BY e.id LIMIT ?",
        )
            .bind(cursor)
            .bind(EVENTOS_POR_VEZ)
            .fetch_all(&mut *tx)
            .await?;
        let Some(ultimo) = eventos.last().map(|r| r.get::<i64, _>(0)) else {
            continue;
        };
        for e in &eventos {
            let tipo: String = e.get(1);
            if !assinados.contains(&tipo) || e.get::<i64, _>(2) == 1 {
                continue;
            }
            criadas += sqlx::query(
                "INSERT OR IGNORE INTO saida_entrega (destino_id, evento_id, tipo, msg_id, proxima_em, criada_em)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(id)
            .bind(e.get::<i64, _>(0))
            .bind(&tipo)
            .bind(msg_id()?)
            .bind(&em)
            .bind(&em)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
        sqlx::query(
            "UPDATE saida_destino SET ultimo_evento = ? WHERE id = ? AND ultimo_evento = ?",
        )
        .bind(ultimo)
        .bind(id)
        .bind(cursor)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(criadas)
}

/// Cria a entrega do botao Testar (uma tentativa so', mesmo com o destino desligado) e devolve o pacote.
pub async fn teste(b: &Banco, id: i64, agora: OffsetDateTime) -> Resultado<Pacote> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    destino_vivo(&mut tx, id, &em).await?;
    let entrega_id = sqlx::query(
        "INSERT INTO saida_entrega (destino_id, evento_id, tipo, msg_id, estado, tentativas, proxima_em,
                                    reservada_ate, criada_em)
         VALUES (?, NULL, ?, ?, 'enviando', 0, ?, ?, ?)",
    )
    .bind(id)
    .bind(TESTE)
    .bind(msg_id()?)
    .bind(&em)
    .bind(tempo::texto(agora + RESERVA))
    .bind(&em)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    let p = pacote(&mut tx, entrega_id, &em).await?;
    tx.commit().await?;
    p.ok_or(Erro::NaoEncontrado)
}

/// Reserva ate' `limite` entregas que chegaram a vez (de destinos ligados) e monta o corpo de cada uma. A entrega
/// presa por queda (reserva vencida) volta antes para a fila. A entrega cujo evento ou ficha foi anonimizado e'
/// cancelada aqui, sem sair.
pub async fn reservar(b: &Banco, agora: OffsetDateTime, limite: i64) -> Resultado<Vec<Pacote>> {
    let em = tempo::texto(agora);
    let ate = tempo::texto(agora + RESERVA);
    let teto_da_reserva = tempo::teto_da_espera(agora, RESERVA);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    // a reserva que venceu sem resultado (a rodada caiu, ou entregou e nao gravou) gasta a tentativa: o aviso pode ter
    // saido. Fica no registro do destino; na ultima, a entrega desiste em vez de sair sem fim.
    let vencidas: Vec<(i64, i64, i64)> = sqlx::query_as(
        "SELECT id, destino_id, tentativas FROM saida_entrega
         WHERE estado = 'enviando' AND (reservada_ate <= ? OR reservada_ate > ?) AND tipo <> ?",
    )
    .bind(&em)
    .bind(&teto_da_reserva)
    .bind(TESTE)
    .fetch_all(&mut *tx)
    .await?;
    for (id, destino_id, tentativas) in vencidas {
        let feitas = tentativas + 1;
        sqlx::query(
            "INSERT INTO saida_tentativa (destino_id, entrega_id, numero, em, resposta, codigo, duracao_ms)
             VALUES (?, ?, ?, ?, NULL, ?, 0)",
        )
        .bind(destino_id)
        .bind(id)
        .bind(feitas)
        .bind(&em)
        .bind(codigo::SEM_RESULTADO)
        .execute(&mut *tx)
        .await?;
        let estado = if feitas >= TENTATIVAS_MAX {
            "falhou"
        } else {
            "pendente"
        };
        sqlx::query(
            "UPDATE saida_entrega SET estado = ?1, tentativas = ?2, reservada_ate = NULL, ultimo_codigo = ?3,
                    encerrada_em = CASE WHEN ?1 = 'falhou' THEN ?4 ELSE NULL END
             WHERE id = ?5",
        )
        .bind(estado)
        .bind(feitas)
        .bind(codigo::SEM_RESULTADO)
        .bind(&em)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        expurgar(&mut tx, destino_id).await?;
    }
    // o teste que caiu no meio nao volta: desiste
    sqlx::query(
        "UPDATE saida_entrega SET estado = 'falhou', ultimo_codigo = 'saida.sem_resposta', encerrada_em = ?,
                reservada_ate = NULL
         WHERE estado = 'enviando' AND (reservada_ate <= ? OR reservada_ate > ?) AND tipo = ?",
    )
    .bind(&em)
    .bind(&em)
    .bind(&teto_da_reserva)
    .bind(TESTE)
    .execute(&mut *tx)
    .await?;
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT e.id FROM saida_entrega e JOIN saida_destino d ON d.id = e.destino_id
         WHERE e.estado = 'pendente' AND (e.proxima_em <= ? OR e.proxima_em > ?) AND d.ativo = 1
           AND d.excluido_em IS NULL
         ORDER BY e.proxima_em, e.id LIMIT ?",
    )
    .bind(&em)
    .bind(tempo::teto_da_espera(agora, ESPERA_MAXIMA))
    .bind(limite.clamp(1, 100))
    .fetch_all(&mut *tx)
    .await?;
    let mut saida = Vec::new();
    for id in ids {
        let r = sqlx::query(
            "UPDATE saida_entrega SET estado = 'enviando', reservada_ate = ? WHERE id = ? AND estado = 'pendente'",
        )
        .bind(&ate)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if r.rows_affected() != 1 {
            continue;
        }
        if let Some(p) = pacote(&mut tx, id, &em).await? {
            saida.push(p);
        }
    }
    tx.commit().await?;
    Ok(saida)
}

/// Monta o pacote de uma entrega reservada; `None` = cancelada (evento ou ficha anonimizados, evento sumido).
async fn pacote(c: &mut SqliteConnection, entrega_id: i64, em: &str) -> Resultado<Option<Pacote>> {
    let r = sqlx::query(
        "SELECT e.destino_id, e.evento_id, e.tipo, e.msg_id, e.tentativas, d.url, d.rede_interna, d.segredo,
                d.segredo_anterior, d.segredo_anterior_ate, d.com_contato, e.reservada_ate
         FROM saida_entrega e JOIN saida_destino d ON d.id = e.destino_id WHERE e.id = ?",
    )
    .bind(entrega_id)
    .fetch_one(&mut *c)
    .await?;
    let destino_id: i64 = r.get(0);
    let evento_id: Option<i64> = r.get(1);
    let tipo: String = r.get(2);
    let com_contato = r.get::<i64, _>(10) == 1;
    let corpo = match evento_id {
        None => Some(json!({
            "type": TESTE,
            "timestamp": em,
            "data": { "teste": true, "destino_id": destino_id },
        })),
        Some(ev_id) => corpo_do_evento(c, ev_id, &tipo, com_contato).await?,
    };
    let Some(corpo) = corpo else {
        sqlx::query(
            "UPDATE saida_entrega SET estado = 'cancelada', ultimo_codigo = 'saida.anonimizado', encerrada_em = ?,
                    reservada_ate = NULL
             WHERE id = ?",
        )
        .bind(em)
        .bind(entrega_id)
        .execute(&mut *c)
        .await?;
        return Ok(None);
    };
    let mut segredos = vec![r.get::<String, _>(7)];
    let anterior: String = r.get(8);
    let ate: Option<String> = r.get(9);
    if !anterior.is_empty() && ate.is_some_and(|a| a.as_str() > em) {
        segredos.push(anterior);
    }
    Ok(Some(Pacote {
        entrega_id,
        destino_id,
        url: r.get(5),
        rede_interna: r.get::<i64, _>(6) == 1,
        segredos,
        msg_id: r.get(3),
        tentativa: r.get::<i64, _>(4) + 1,
        corpo: serde_json::to_vec(&corpo)?,
        reservada_ate: r.get::<Option<String>, _>(11).unwrap_or_default(),
    }))
}

/// O corpo de um evento, com a ficha de agora. `None` = nao sai (anonimizado ou sumido).
async fn corpo_do_evento(
    c: &mut SqliteConnection,
    evento_id: i64,
    tipo: &str,
    com_contato: bool,
) -> Resultado<Option<Value>> {
    let Some(e) = sqlx::query(
        "SELECT em, pessoa_id, alvo, alvo_id, origem, anonimizado FROM evento WHERE id = ?",
    )
    .bind(evento_id)
    .fetch_optional(&mut *c)
    .await?
    else {
        return Ok(None);
    };
    if e.get::<i64, _>(5) == 1 {
        return Ok(None);
    }
    let em: String = e.get(0);
    let pessoa_id: Option<i64> = e.get(1);
    let alvo: String = e.get(2);
    let alvo_id: Option<i64> = e.get(3);
    let mut data = Map::new();
    data.insert("evento_id".into(), json!(evento_id));
    data.insert("origem".into(), json!(e.get::<String, _>(4)));
    if let Some(p) = pessoa_id {
        match pessoa(c, p, com_contato).await? {
            Some(v) => {
                data.insert("pessoa".into(), v);
            }
            None => return Ok(None),
        }
    }
    match (alvo.as_str(), alvo_id) {
        ("negocio", Some(id)) => {
            if let Some(v) = negocio(c, id, com_contato).await? {
                data.insert("negocio".into(), v);
            }
        }
        ("tarefa", Some(id)) => {
            if let Some(v) = tarefa(c, id, com_contato).await? {
                data.insert("tarefa".into(), v);
            }
        }
        _ => {}
    }
    Ok(Some(json!({ "type": tipo, "timestamp": em, "data": data })))
}

/// A ficha no corpo; `None` = anonimizada (nada sai).
async fn pessoa(c: &mut SqliteConnection, id: i64, com_contato: bool) -> Resultado<Option<Value>> {
    let Some(r) = sqlx::query(
        "SELECT tipo, estagio, origem, responsavel_id, excluido_em IS NOT NULL, anonimizada_em IS NOT NULL, nome
         FROM pessoa WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    else {
        return Ok(None);
    };
    if r.get::<bool, _>(5) {
        return Ok(None);
    }
    let mut v = json!({
        "id": id,
        "tipo": r.get::<String, _>(0),
        "estagio": r.get::<String, _>(1),
        "origem": r.get::<String, _>(2),
        "responsavel_id": r.get::<Option<i64>, _>(3),
        "excluida": r.get::<bool, _>(4),
    });
    if com_contato {
        let contato = |t: &'static str| {
            sqlx::query_scalar::<_, String>(
                "SELECT valor FROM pessoa_contato WHERE pessoa_id = ? AND tipo = ? ORDER BY principal DESC, id LIMIT 1",
            )
            .bind(id)
            .bind(t)
        };
        let email = contato("email").fetch_optional(&mut *c).await?;
        let mut telefone = contato("whatsapp").fetch_optional(&mut *c).await?;
        if telefone.is_none() {
            telefone = contato("telefone").fetch_optional(&mut *c).await?;
        }
        v["nome"] = json!(r.get::<String, _>(6));
        v["email"] = json!(email);
        v["telefone"] = json!(telefone);
    }
    Ok(Some(v))
}

async fn negocio(c: &mut SqliteConnection, id: i64, com_contato: bool) -> Resultado<Option<Value>> {
    let Some(r) = sqlx::query(
        "SELECT n.estado, n.valor_centavos, f.nome, t.nome, m.nome, n.titulo, n.responsavel_id
         FROM negocio n JOIN etapa t ON t.id = n.etapa_id JOIN funil f ON f.id = t.funil_id
         LEFT JOIN motivo_perda m ON m.id = n.motivo_perda_id
         WHERE n.id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    else {
        return Ok(None);
    };
    let mut v = json!({
        "id": id,
        "estado": r.get::<String, _>(0),
        "valor_centavos": r.get::<i64, _>(1),
        "funil": r.get::<String, _>(2),
        "etapa": r.get::<String, _>(3),
        "motivo_perda": r.get::<Option<String>, _>(4),
        "responsavel_id": r.get::<Option<i64>, _>(6),
    });
    if com_contato {
        v["titulo"] = json!(r.get::<String, _>(5));
    }
    Ok(Some(v))
}

async fn tarefa(c: &mut SqliteConnection, id: i64, com_contato: bool) -> Resultado<Option<Value>> {
    let Some(r) = sqlx::query(
        "SELECT tipo, dia, hora, estado, responsavel_id, negocio_id, titulo FROM tarefa WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    else {
        return Ok(None);
    };
    let mut v = json!({
        "id": id,
        "tipo": r.get::<String, _>(0),
        "dia": r.get::<String, _>(1),
        "hora": r.get::<String, _>(2),
        "estado": r.get::<String, _>(3),
        "responsavel_id": r.get::<i64, _>(4),
        "negocio_id": r.get::<Option<i64>, _>(5),
    });
    if com_contato {
        v["titulo"] = json!(r.get::<String, _>(6));
    }
    Ok(Some(v))
}

/// A espera antes da proxima tentativa, com ate' 10% para mais ou para menos (destinos que caem juntos nao voltam
/// todos no mesmo segundo). `feitas` = tentativas ja' feitas (1 depois da primeira falha).
pub fn espera(feitas: i64) -> Option<Duration> {
    let i = usize::try_from(feitas.checked_sub(1)?).ok()?;
    let base = *RETENTATIVAS.get(i)?;
    let mut b = [0u8; 2];
    let sorte = if acaso::encher(&mut b).is_ok() {
        i64::from(u16::from_le_bytes(b) % 201) - 100
    } else {
        0
    };
    Some(base + base * (sorte as f64 / 1000.0))
}

/// Registra o resultado da tentativa e decide o que vem depois: 2xx entregue; 410 desliga o destino na hora;
/// o resto tenta de novo ate' [`TENTATIVAS_MAX`]. A entrega que acaba as tentativas desliga o destino que so' falha ha'
/// [`DIAS_SEM_SUCESSO`]: uma falha solta, depois de dias sem evento ou com o servidor desligado, nao basta. O teste tem
/// uma tentativa so' e nunca desliga o destino.
pub async fn registrar(
    b: &Banco,
    p: &Pacote,
    r: Tentou,
    agora: OffsetDateTime,
) -> Resultado<Desfecho> {
    let em = tempo::texto(agora);
    let entrega_id = p.entrega_id;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    // so' na reserva de quem enviou: a que venceu e foi pega por outra rodada nao e' mais desta
    let Some(e) = sqlx::query(
        "SELECT destino_id, tipo, tentativas FROM saida_entrega
         WHERE id = ? AND estado = 'enviando' AND reservada_ate = ?",
    )
    .bind(entrega_id)
    .bind(&p.reservada_ate)
    .fetch_optional(&mut *tx)
    .await?
    else {
        // ja' registrada, cancelada no meio, devolvida a fila ou reservada por outra rodada: o resultado chegou tarde
        return Err(Erro::Conflito("saida.entrega_encerrada"));
    };
    let destino_id: i64 = e.get(0);
    let teste = e.get::<String, _>(1) == TESTE;
    let feitas: i64 = e.get::<i64, _>(2) + 1;
    sqlx::query(
        "INSERT INTO saida_tentativa (destino_id, entrega_id, numero, em, resposta, codigo, duracao_ms)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(destino_id)
    .bind(entrega_id)
    .bind(feitas)
    .bind(&em)
    .bind(r.resposta.map(i64::from))
    .bind(r.codigo)
    .bind(r.duracao_ms.max(0))
    .execute(&mut *tx)
    .await?;
    let aceito = r.resposta.is_some_and(|s| (200..300).contains(&s));
    let removido = r.resposta == Some(410);
    let mut desfecho = if aceito {
        Desfecho::Entregue
    } else if teste || feitas >= TENTATIVAS_MAX {
        Desfecho::Falhou
    } else {
        Desfecho::Tentar
    };
    let (estado, proxima) = match desfecho {
        Desfecho::Entregue => ("entregue", em.clone()),
        Desfecho::Tentar => (
            "pendente",
            tempo::texto(agora + espera(feitas).unwrap_or(Duration::hours(10))),
        ),
        _ => ("falhou", em.clone()),
    };
    sqlx::query(
        "UPDATE saida_entrega SET estado = ?, tentativas = ?, proxima_em = ?, reservada_ate = NULL,
                ultima_resposta = ?, ultimo_codigo = ?,
                encerrada_em = CASE WHEN ? IN ('entregue', 'falhou') THEN ? ELSE NULL END
         WHERE id = ?",
    )
    .bind(estado)
    .bind(feitas)
    .bind(&proxima)
    .bind(r.resposta.map(i64::from))
    .bind(r.codigo)
    .bind(estado)
    .bind(&em)
    .bind(entrega_id)
    .execute(&mut *tx)
    .await?;
    if !teste {
        // o endereco mudou com este envio no ar: o sucesso, a falha e o 410 sao do antigo, e nao contam para o novo
        if aceito {
            sqlx::query(
                "UPDATE saida_destino SET ultimo_sucesso_em = ?, falhas_seguidas = 0, falhas_desde = NULL
                 WHERE id = ? AND url = ?",
            )
            .bind(&em)
            .bind(destino_id)
            .bind(&p.url)
            .execute(&mut *tx)
            .await?;
        } else {
            let d = sqlx::query(
                // o comeco la' na frente foi gravado com o relogio adiantado: conta de agora
                "UPDATE saida_destino SET falhas_seguidas = falhas_seguidas + 1,
                        falhas_desde = CASE WHEN falhas_desde <= ?1 THEN falhas_desde ELSE ?1 END
                 WHERE id = ?2 AND url = ?3 RETURNING ativo, falhas_desde",
            )
            .bind(&em)
            .bind(destino_id)
            .bind(&p.url)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(d) = d {
                let ativo = d.get::<i64, _>(0) == 1;
                let desde = tempo::ler(&d.get::<String, _>(1)).unwrap_or(agora);
                let motivo = if removido {
                    Some("removido")
                } else if desfecho == Desfecho::Falhou && agora - desde >= DIAS_SEM_SUCESSO {
                    Some("falhas")
                } else {
                    None
                };
                if let (true, Some(motivo)) = (ativo, motivo) {
                    desligar(&mut tx, destino_id, motivo, &em).await?;
                    desfecho = Desfecho::Desligou;
                }
            }
        }
    }
    expurgar(&mut tx, destino_id).await?;
    tx.commit().await?;
    Ok(desfecho)
}

async fn desligar(c: &mut SqliteConnection, id: i64, motivo: &str, em: &str) -> Resultado<()> {
    sqlx::query(
        "UPDATE saida_destino SET ativo = 0, desligado_motivo = ?, desligado_em = ?, rev = rev + 1,
                atualizado_em = ?
         WHERE id = ?",
    )
    .bind(motivo)
    .bind(em)
    .bind(em)
    .bind(id)
    .execute(&mut *c)
    .await?;
    cancelar_pendentes(c, id, em, "saida.destino_desligado").await?;
    let nome: String = sqlx::query_scalar("SELECT nome FROM saida_destino WHERE id = ?")
        .bind(id)
        .fetch_one(&mut *c)
        .await?;
    evento::registrar(
        c,
        &Autor::sistema(),
        em,
        Novo {
            tipo: tipo::DESLIGADO,
            pessoa_id: None,
            alvo: "saida_destino",
            alvo_id: Some(id),
            dados: json!({ "motivo": motivo, "nome": nome }),
        },
    )
    .await?;
    Ok(())
}

/// Guarda so' as [`REGISTRO_MAX`] tentativas mais novas do destino.
async fn expurgar(c: &mut SqliteConnection, destino_id: i64) -> Resultado<()> {
    sqlx::query(
        "DELETE FROM saida_tentativa WHERE destino_id = ?1 AND id <= (
             SELECT id FROM saida_tentativa WHERE destino_id = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)",
    )
    .bind(destino_id)
    .bind(REGISTRO_MAX)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Poe de novo na fila uma entrega que falhou ou foi cancelada (mesmo `msg_id`, tentativas do zero). So' com o
/// destino ligado; o teste nao se reenvia.
pub async fn reenviar(b: &Banco, entrega_id: i64, agora: OffsetDateTime) -> Resultado<()> {
    let em = tempo::texto(agora);
    let r = sqlx::query(
        "UPDATE saida_entrega SET estado = 'pendente', tentativas = 0, proxima_em = ?, encerrada_em = NULL,
                ultimo_codigo = ''
         WHERE id = ? AND estado IN ('falhou', 'cancelada') AND tipo <> ?
           AND destino_id IN (SELECT id FROM saida_destino WHERE ativo = 1 AND excluido_em IS NULL)",
    )
    .bind(&em)
    .bind(entrega_id)
    .bind(TESTE)
    .execute(b.pool())
    .await?;
    if r.rows_affected() == 1 {
        Ok(())
    } else {
        Err(Erro::Conflito("saida.nao_reenvia"))
    }
}

/// Poe na fila, para ja', tudo o que nao chegou a este destino nos ultimos [`REENVIO_DIAS`] dias (mesmo `msg_id`,
/// tentativas do zero). So' com o destino ligado. Devolve quantas.
pub async fn reenviar_todas(
    b: &Banco,
    id: i64,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<u64> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let d = destino_vivo(&mut tx, id, &em).await?;
    if !d.ativo {
        return Err(Erro::Conflito("saida.nao_reenvia"));
    }
    let n = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE saida_entrega AS e SET estado = 'pendente', tentativas = 0, proxima_em = ?, encerrada_em = NULL,
                ultimo_codigo = ''
         WHERE e.destino_id = ? AND {}",
        nao_chegou()
    )))
    .bind(&em)
    .bind(id)
    .bind(&em)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(Erro::Conflito("saida.nada_a_reenviar"));
    }
    registrar_destino(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "reenviado", "nome": d.nome, "entregas": n }),
    )
    .await?;
    tx.commit().await?;
    Ok(n)
}

/// As tentativas mais novas de um destino.
pub async fn tentativas(b: &Banco, destino_id: i64, limite: i64) -> Resultado<Vec<Tentativa>> {
    let linhas = sqlx::query(
        "SELECT t.id, t.entrega_id, e.tipo, e.estado, t.numero, t.em, t.resposta, t.codigo, t.duracao_ms
         FROM saida_tentativa t JOIN saida_entrega e ON e.id = t.entrega_id
         WHERE t.destino_id = ? ORDER BY t.id DESC LIMIT ?",
    )
    .bind(destino_id)
    .bind(limite.clamp(1, REGISTRO_MAX))
    .fetch_all(b.pool())
    .await?;
    Ok(linhas
        .iter()
        .map(|r| Tentativa {
            id: r.get(0),
            entrega_id: r.get(1),
            tipo: r.get(2),
            estado: r.get(3),
            numero: r.get(4),
            em: r.get(5),
            resposta: r.get(6),
            codigo: r.get(7),
            duracao_ms: r.get(8),
        })
        .collect())
}
