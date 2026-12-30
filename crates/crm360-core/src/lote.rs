// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Acao em lote sobre a lista de pessoas: por ou tirar uma etiqueta, trocar o responsavel, agendar uma tarefa.
//!
//! A selecao e' o MESMO filtro da lista (com o segmento, rodado com a permissao e a mascara de quem pede), nunca uma
//! lista de ids vinda da tela. A previa conta; o lote conta de novo dentro da transacao e, se a selecao mudou desde a
//! previa, nada muda (`lote.mudou`). Tudo ou nada, numa transacao so'. Quem ja' esta como o lote deixaria nao ganha
//! revisao nem evento. O evento da trilha (`lote.aplicado`) e' gravado primeiro: o id dele e' o `lote_id` que vai em
//! cada evento das pessoas.

use crm360_tipos::lote::{AcaoLote, LoteFeito, PedidoLote, PreviaLote, TipoAcaoLote};
use crm360_tipos::pessoa::BuscaPessoas;
use crm360_tipos::tarefa::TipoTarefa;
use serde_json::{json, Value};
use sqlx::SqliteConnection;
use time::OffsetDateTime;

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, tipo as ev, Autor, Novo};
use crate::{pessoa, segmento, tarefa, tempo, texto};

/// Quantas pessoas um lote mexe de uma vez. Acima disso, estreite o filtro.
pub const LOTE_MAX: i64 = 500;

/// Tipos de evento do lote.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Lote aplicado (trilha); `dados`: `acao`, `total`, `segmento_id`. Nunca a lista de pessoas.
    pub const APLICADO: Codigo = "lote.aplicado";
}

/// Quem pede o lote.
#[derive(Debug, Clone, Copy)]
pub struct Quem {
    /// Quem roda a selecao (o segmento roda com a permissao e a mascara dele).
    pub leitor: segmento::Quem,
    /// Ate' onde mexe em tarefa.
    pub alcance: tarefa::Alcance,
}

/// Quantas pessoas a selecao pega agora.
pub async fn previa(
    b: &Banco,
    busca: &BuscaPessoas,
    quem: &Quem,
    agora: OffsetDateTime,
) -> Resultado<PreviaLote> {
    let mut c = b.pool().acquire().await?;
    let total = pessoa::contar_da_lista(&mut c, b, busca, &quem.leitor, agora).await?;
    Ok(PreviaLote {
        total,
        teto: LOTE_MAX,
    })
}

/// A acao conferida, pronta para gravar.
enum Pronta {
    EtiquetaPor(String),
    EtiquetaTirar(String),
    Responsavel(Option<i64>),
    Tarefa {
        titulo: String,
        tipo: TipoTarefa,
        dia: String,
        hora: String,
        responsavel: i64,
    },
}

impl Pronta {
    fn codigo(&self) -> &'static str {
        match self {
            Pronta::EtiquetaPor(_) => TipoAcaoLote::EtiquetaPor.codigo(),
            Pronta::EtiquetaTirar(_) => TipoAcaoLote::EtiquetaTirar.codigo(),
            Pronta::Responsavel(_) => TipoAcaoLote::Responsavel.codigo(),
            Pronta::Tarefa { .. } => TipoAcaoLote::Tarefa.codigo(),
        }
    }
}

/// O que cada acao usa, alem de `acao`.
#[derive(Clone, Copy, Default)]
struct Usa {
    etiqueta: bool,
    responsavel: bool,
    tarefa: bool,
}

fn usa(t: TipoAcaoLote) -> Usa {
    match t {
        TipoAcaoLote::EtiquetaPor | TipoAcaoLote::EtiquetaTirar => Usa {
            etiqueta: true,
            ..Usa::default()
        },
        TipoAcaoLote::Responsavel => Usa {
            responsavel: true,
            ..Usa::default()
        },
        TipoAcaoLote::Tarefa => Usa {
            responsavel: true,
            tarefa: true,
            ..Usa::default()
        },
    }
}

/// Confere a acao sem o banco: o campo que a acao nao usa tem de vir vazio, e o que ela usa, valido.
fn conferir(
    a: &AcaoLote,
    quem: &Quem,
    hoje: time::Date,
    problemas: &mut Vec<Problema>,
) -> Resultado<Option<Pronta>> {
    let u = usa(a.acao);
    let sobra = (!u.etiqueta && !a.etiqueta.trim().is_empty())
        || (!u.responsavel && a.responsavel_id.is_some())
        || (!u.tarefa
            && (!a.titulo.trim().is_empty()
                || a.tipo_tarefa.is_some()
                || !a.dia.trim().is_empty()
                || !a.hora.trim().is_empty()));
    if sobra {
        problemas.push(Problema::novo("acao", "lote.acao_invalida"));
        return Ok(None);
    }
    Ok(match a.acao {
        TipoAcaoLote::EtiquetaPor | TipoAcaoLote::EtiquetaTirar => {
            let t = pessoa::etiqueta_limpa(&a.etiqueta);
            if t.is_empty() {
                problemas.push(Problema::novo("etiqueta", "geral.obrigatorio"));
                return Ok(None);
            }
            if t.chars().count() > pessoa::TAG_MAX {
                problemas.push(Problema::novo("etiqueta", "geral.muito_longo"));
                return Ok(None);
            }
            Some(if a.acao == TipoAcaoLote::EtiquetaPor {
                Pronta::EtiquetaPor(t)
            } else {
                Pronta::EtiquetaTirar(t)
            })
        }
        TipoAcaoLote::Responsavel => Some(Pronta::Responsavel(a.responsavel_id)),
        TipoAcaoLote::Tarefa => {
            let titulo = tarefa::conferir_titulo(&a.titulo, problemas);
            let dia = tarefa::conferir_dia(&a.dia, hoje, None, problemas);
            let hora = tarefa::conferir_hora(&a.hora, problemas);
            let responsavel = a.responsavel_id.or(quem.alcance.autor.usuario_id);
            let Some(responsavel) = responsavel else {
                problemas.push(Problema::novo(
                    "responsavel_id",
                    "tarefa.responsavel_obrigatorio",
                ));
                return Ok(None);
            };
            if !quem.alcance.e_eu(Some(responsavel)) && !quem.alcance.de_todos {
                return Err(Erro::SemPermissao);
            }
            Some(Pronta::Tarefa {
                titulo,
                tipo: a.tipo_tarefa.unwrap_or_default(),
                dia,
                hora,
                responsavel,
            })
        }
    })
}

/// Aplica a acao em todas as pessoas da selecao. Erros: [`Erro::Campos`] (acao invalida, `lote.vazio`,
/// `lote.demais`), [`Erro::Conflito`] (`lote.mudou`: a selecao nao tem mais `total` pessoas), [`Erro::SemPermissao`]
/// (tarefa para outro sem poder), e os da lista (segmento de outro = [`Erro::NaoEncontrado`], segmento que nao roda
/// = conflito). O mesmo pedido de novo (a mesma `chave_pedido`) nao aplica outra vez: devolve o resultado do primeiro.
pub async fn aplicar(
    b: &Banco,
    p: &PedidoLote,
    quem: &Quem,
    agora: OffsetDateTime,
) -> Resultado<LoteFeito> {
    let em = tempo::texto(agora);
    let (hoje, _) = tarefa::local(agora, b.fuso());
    let mut problemas = Vec::new();
    let pronta = conferir(&p.acao, quem, hoje, &mut problemas)?;
    let pedido = evento::pedido(&p.chave_pedido, p)?;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    if let Some(lote_id) =
        evento::ja_criado(&mut tx, tipo::APLICADO, &quem.alcance.autor, &pedido).await?
    {
        return ja_feito(&mut tx, lote_id).await;
    }
    if let (Some(Pronta::Responsavel(Some(u))), true) = (&pronta, problemas.is_empty()) {
        if !usuario_ativo(&mut tx, *u).await? {
            problemas.push(Problema::novo(
                "responsavel_id",
                "pessoa.responsavel_invalido",
            ));
        }
    }
    if let Some(Pronta::Tarefa { responsavel, .. }) = &pronta {
        if !quem.alcance.e_eu(Some(*responsavel)) {
            tarefa::conferir_responsavel(&mut tx, *responsavel, &mut problemas).await?;
        }
    }
    let (Some(pronta), true) = (pronta, problemas.is_empty()) else {
        return Err(Erro::Campos(problemas));
    };
    let ids = pessoa::ids_da_lista(&mut tx, b, &p.busca, &quem.leitor, agora, LOTE_MAX).await?;
    let total = ids.len() as i64;
    if total == 0 {
        return Err(Erro::Campos(vec![Problema::novo("busca", "lote.vazio")]));
    }
    if total > LOTE_MAX {
        return Err(Erro::Campos(vec![Problema::novo("busca", "lote.demais")]));
    }
    if total != p.total {
        return Err(Erro::Conflito("lote.mudou"));
    }
    let autor = &quem.alcance.autor;
    let lote_id = evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::APLICADO,
            pessoa_id: None,
            alvo: "lote",
            alvo_id: None,
            dados: evento::com_chave(
                json!({ "acao": pronta.codigo(), "total": total, "segmento_id": p.busca.segmento_id }),
                &pedido,
            ),
        },
    )
    .await?;
    let mut alterados = 0_i64;
    for id in &ids {
        if aplicar_em(&mut tx, *id, &pronta, lote_id, autor, &em).await? {
            alterados += 1;
        }
    }
    // o evento e' so' de insercao: `alterados` nao vai no resumo (gravado antes); se le dos eventos com este lote_id
    tx.commit().await?;
    Ok(LoteFeito {
        lote_id,
        total,
        alterados,
        sem_mudanca: total - alterados,
    })
}

/// O resultado do lote que este mesmo pedido ja' aplicou: `alterados` se conta nos eventos dele, gravados em seguida. O
/// da pessoa anonimizada depois perdeu o `lote_id`, e se reconhece pela hora e pelo autor do lote.
async fn ja_feito(c: &mut SqliteConnection, lote_id: i64) -> Resultado<LoteFeito> {
    let total: i64 =
        sqlx::query_scalar("SELECT json_extract(dados, '$.total') FROM evento WHERE id = ?")
            .bind(lote_id)
            .fetch_one(&mut *c)
            .await?;
    let alterados: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM evento e JOIN evento l ON l.id = ?1
         WHERE e.id > ?1 AND e.id <= ?1 + ?2
           AND (json_extract(e.dados, '$.lote_id') = ?1
                OR (e.anonimizado = 1 AND e.em = l.em AND e.usuario_id IS l.usuario_id))",
    )
    .bind(lote_id)
    .bind(total)
    .fetch_one(&mut *c)
    .await?;
    Ok(LoteFeito {
        lote_id,
        total,
        alterados,
        sem_mudanca: total - alterados,
    })
}

async fn usuario_ativo(c: &mut SqliteConnection, u: i64) -> Resultado<bool> {
    let ativo: Option<i64> = sqlx::query_scalar("SELECT ativo FROM usuario WHERE id = ?")
        .bind(u)
        .fetch_optional(c)
        .await?;
    Ok(ativo == Some(1))
}

/// Aplica em uma pessoa; `false` = ela ja' estava assim (nada gravado).
async fn aplicar_em(
    c: &mut SqliteConnection,
    id: i64,
    pronta: &Pronta,
    lote_id: i64,
    autor: &Autor,
    em: &str,
) -> Resultado<bool> {
    let campo = match pronta {
        Pronta::EtiquetaPor(t) => {
            let [limpa, separada] = pessoa::etiqueta_gravada(t);
            let r = sqlx::query(
                "INSERT INTO pessoa_tag (pessoa_id, tag) SELECT ?1, ?2
                 WHERE NOT EXISTS (SELECT 1 FROM pessoa_tag WHERE pessoa_id = ?1 AND tag IN (?2, ?3))",
            )
            .bind(id)
            .bind(limpa)
            .bind(separada)
            .execute(&mut *c)
            .await?;
            (r.rows_affected() == 1).then_some("tags")
        }
        Pronta::EtiquetaTirar(t) => {
            let [limpa, separada] = pessoa::etiqueta_gravada(t);
            let r = sqlx::query("DELETE FROM pessoa_tag WHERE pessoa_id = ? AND tag IN (?, ?)")
                .bind(id)
                .bind(limpa)
                .bind(separada)
                .execute(&mut *c)
                .await?;
            (r.rows_affected() > 0).then_some("tags")
        }
        Pronta::Responsavel(u) => {
            let r = sqlx::query(
                "UPDATE pessoa SET responsavel_id = ?1, rev = rev + 1, atualizado_em = ?2
                 WHERE id = ?3 AND responsavel_id IS NOT ?1",
            )
            .bind(u)
            .bind(em)
            .bind(id)
            .execute(&mut *c)
            .await?;
            if r.rows_affected() == 1 {
                registrar_alteracao(c, id, "responsavel_id", lote_id, autor, em).await?;
                return Ok(true);
            }
            None
        }
        Pronta::Tarefa {
            titulo,
            tipo,
            dia,
            hora,
            responsavel,
        } => {
            let exemplo = crate::exemplo::marca_de(&mut *c, Some(id), None).await?;
            let tid = sqlx::query(
                "INSERT INTO tarefa (titulo, titulo_busca, tipo, dia, hora, pessoa_id, negocio_id, responsavel_id,
                                     criado_em, criado_por, atualizado_em, exemplo)
                 VALUES (?, ?, ?, ?, ?, ?, NULL, ?, ?, ?, ?, ?)",
            )
            .bind(titulo)
            .bind(texto::comparavel(titulo))
            .bind(tipo.codigo())
            .bind(dia)
            .bind(hora)
            .bind(id)
            .bind(responsavel)
            .bind(em)
            .bind(autor.usuario_id)
            .bind(em)
            .bind(exemplo)
            .execute(&mut *c)
            .await?
            .last_insert_rowid();
            tarefa::registrar(
                c,
                autor,
                em,
                ev::TAREFA_CRIADA,
                Some(id),
                tid,
                json!({
                    "titulo": titulo, "tipo": tipo.codigo(), "dia": dia, "hora": hora,
                    "responsavel_id": responsavel, "lote_id": lote_id,
                }),
            )
            .await?;
            return Ok(true);
        }
    };
    let Some(campo) = campo else {
        return Ok(false);
    };
    sqlx::query("UPDATE pessoa SET rev = rev + 1, atualizado_em = ? WHERE id = ?")
        .bind(em)
        .bind(id)
        .execute(&mut *c)
        .await?;
    registrar_alteracao(c, id, campo, lote_id, autor, em).await?;
    Ok(true)
}

async fn registrar_alteracao(
    c: &mut SqliteConnection,
    id: i64,
    campo: &str,
    lote_id: i64,
    autor: &Autor,
    em: &str,
) -> Resultado<()> {
    let dados: Value = json!({ "campos": [campo], "lote_id": lote_id });
    evento::registrar(
        c,
        autor,
        em,
        Novo::de_pessoa(ev::PESSOA_ALTERADA, id, dados),
    )
    .await?;
    Ok(())
}
