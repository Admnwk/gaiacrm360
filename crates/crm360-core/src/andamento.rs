// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Andamento: por onde cada negocio passou no funil, montado pelos eventos dele (sem tabela propria).
//!
//! Regras:
//! * passagem = (etapa, quando entrou, quando saiu). Entra ao abrir, ao reabrir e ao mudar de etapa; sai ao mudar
//!   de etapa e ao fechar (ganho ou perdido): o tempo ate' fechar conta na etapa em que fechou;
//! * evento que nao fecha com o anterior (mudanca de uma etapa em que o negocio nao estava, evento anonimizado, o
//!   negocio de exemplo, que nasce sem evento) nao inventa entrada: a passagem incerta fica de fora;
//! * no negocio aberto a passagem atual e' a da linha dele (`etapa_id`, `etapa_desde`), que nunca falta;
//! * o tempo medio do painel conta so' as passagens que SAIRAM da etapa no periodo, de negocio e ficha vivos; a lista
//!   que ele abre usa a mesma conta ([`sairam`]).

use std::collections::{BTreeMap, BTreeSet};

use crm360_tipos::negocio::{Andamento, EstadoNegocio, EtapaAndamento, Passagem};
use crm360_tipos::painel::TempoEtapa;
use serde_json::Value;
use sqlx::SqliteConnection;
use time::OffsetDateTime;

use crate::banco::Banco;
use crate::erro::Resultado;
use crate::evento::tipo;
use crate::{negocio, tempo};

/// O que um evento do negocio diz sobre a etapa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marco {
    /// Entrou nesta etapa (abriu ou reabriu).
    Entrou(i64),
    /// Saiu de `de` e entrou em `para`.
    Moveu {
        /// A etapa de onde saiu.
        de: i64,
        /// A etapa em que entrou.
        para: i64,
    },
    /// Fechou (ganho ou perdido): saiu da etapa em que estava.
    Fechou,
    /// Evento do andamento sem os dados (anonimizado): nao se sabe mais onde o negocio esta'.
    Perdido,
}

/// Os tipos de evento que mexem no andamento.
const TIPOS: [&str; 5] = [
    tipo::NEGOCIO_ABERTO,
    tipo::NEGOCIO_ETAPA,
    tipo::NEGOCIO_GANHO,
    tipo::NEGOCIO_PERDIDO,
    tipo::NEGOCIO_REABERTO,
];

/// Os tipos de evento em que o negocio sai de uma etapa.
const SAIDAS: [&str; 3] = [
    tipo::NEGOCIO_ETAPA,
    tipo::NEGOCIO_GANHO,
    tipo::NEGOCIO_PERDIDO,
];

fn em_sql(tipos: &[&str]) -> String {
    tipos
        .iter()
        .map(|t| format!("'{t}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// O marco de um evento; `None` = o evento nao mexe no andamento.
pub fn marco(tipo_evento: &str, dados: &Value) -> Option<Marco> {
    let id = |campo: &str| dados.get(campo).and_then(Value::as_i64);
    Some(match tipo_evento {
        tipo::NEGOCIO_ABERTO | tipo::NEGOCIO_REABERTO => match id("etapa_id") {
            Some(e) => Marco::Entrou(e),
            None => Marco::Perdido,
        },
        tipo::NEGOCIO_ETAPA => match (id("de_id"), id("para_id")) {
            (Some(de), Some(para)) => Marco::Moveu { de, para },
            _ => Marco::Perdido,
        },
        tipo::NEGOCIO_GANHO | tipo::NEGOCIO_PERDIDO => Marco::Fechou,
        _ => return None,
    })
}

/// Uma passagem por uma etapa; `saiu` vazio = ainda esta' nela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trecho {
    /// A etapa.
    pub etapa_id: i64,
    /// Quando entrou (texto do banco).
    pub entrou: String,
    /// Quando saiu (texto do banco).
    pub saiu: Option<String>,
}

/// As passagens de um negocio, pelos marcos na ordem em que aconteceram.
pub fn passagens(marcos: &[(String, Marco)]) -> Vec<Trecho> {
    let mut feitas = Vec::new();
    let mut aberta: Option<(i64, String)> = None;
    let mut fechar = |aberta: Option<(i64, String)>, saiu: &str| {
        if let Some((etapa_id, entrou)) = aberta {
            feitas.push(Trecho {
                etapa_id,
                entrou,
                saiu: Some(saiu.to_string()),
            });
        }
    };
    for (em, m) in marcos {
        match *m {
            Marco::Entrou(e) => aberta = Some((e, em.clone())),
            Marco::Moveu { de, para } => {
                fechar(aberta.take().filter(|(e, _)| *e == de), em);
                aberta = Some((para, em.clone()));
            }
            Marco::Fechou => fechar(aberta.take(), em),
            Marco::Perdido => aberta = None,
        }
    }
    if let Some((etapa_id, entrou)) = aberta {
        feitas.push(Trecho {
            etapa_id,
            entrou,
            saiu: None,
        });
    }
    feitas
}

/// Acerta a passagem em curso com a linha do negocio: aberto = a etapa e a entrada da linha; fechado = nenhuma.
pub fn com_a_linha(mut trechos: Vec<Trecho>, atual: Option<(i64, &str)>) -> Vec<Trecho> {
    trechos.retain(|t| t.saiu.is_some());
    if let Some((etapa_id, desde)) = atual {
        trechos.push(Trecho {
            etapa_id,
            entrou: desde.to_string(),
            saiu: None,
        });
    }
    trechos
}

/// Segundos entre dois instantes do banco (nunca negativo; texto que nao le = 0).
pub fn segundos(de: &str, ate: &str) -> i64 {
    match (tempo::ler(de), tempo::ler(ate)) {
        (Some(a), Some(b)) => (b - a).whole_seconds().max(0),
        _ => 0,
    }
}

/// `soma / n` arredondado (meio para cima); `n` zero = vazio.
pub fn media(soma: i64, n: i64) -> Option<i64> {
    (n > 0).then(|| (soma + n / 2) / n)
}

/// O total de uma etapa: passagens, negocios e segundos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Soma {
    /// Passagens.
    pub passagens: i64,
    /// Os negocios delas.
    pub negocios: BTreeSet<i64>,
    /// A soma dos segundos.
    pub segundos: i64,
}

/// Por etapa, as passagens que sairam em `[inicio, fim)` (instantes do banco, que ordenam como texto).
pub fn por_etapa<'a>(
    trechos: impl IntoIterator<Item = (i64, &'a Trecho)>,
    inicio: &str,
    fim: &str,
) -> BTreeMap<i64, Soma> {
    let mut por: BTreeMap<i64, Soma> = BTreeMap::new();
    for (negocio_id, t) in trechos {
        let Some(saiu) = t.saiu.as_deref() else {
            continue;
        };
        if saiu < inicio || saiu >= fim {
            continue;
        }
        let s = por.entry(t.etapa_id).or_default();
        s.passagens += 1;
        s.negocios.insert(negocio_id);
        s.segundos += segundos(&t.entrou, saiu);
    }
    por
}

/// O tempo de uma etapa no periodo e no anterior.
pub fn tempo_da_etapa(agora: Option<&Soma>, antes: Option<&Soma>) -> TempoEtapa {
    let vazio = Soma::default();
    let (a, b) = (agora.unwrap_or(&vazio), antes.unwrap_or(&vazio));
    TempoEtapa {
        passagens: a.passagens,
        negocios: a.negocios.len() as i64,
        media_segundos: media(a.segundos, a.passagens),
        media_anterior_segundos: media(b.segundos, b.passagens),
    }
}

// ------------------------------------------------------------------ banco

/// As passagens, por negocio, de cada evento lido (`negocio_id`, `em`, `tipo`, `dados`) na ordem do banco.
fn montar(linhas: Vec<(i64, String, String, String)>) -> BTreeMap<i64, Vec<Trecho>> {
    let mut marcos: BTreeMap<i64, Vec<(String, Marco)>> = BTreeMap::new();
    for (negocio_id, em, t, dados) in linhas {
        let dados: Value = serde_json::from_str(&dados).unwrap_or(Value::Null);
        if let Some(m) = marco(&t, &dados) {
            marcos.entry(negocio_id).or_default().push((em, m));
        }
    }
    marcos
        .into_iter()
        .map(|(id, m)| (id, passagens(&m)))
        .collect()
}

/// As passagens que sairam em `[inicio, fim)`, de negocio vivo de ficha viva, do responsavel `responsavel` (vazio =
/// de todos): `(negocio, passagem)`.
pub(crate) async fn sairam(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    inicio: &str,
    fim: &str,
) -> Resultado<Vec<(i64, Trecho)>> {
    let sql = format!(
        "SELECT ev.alvo_id, ev.em, ev.tipo, ev.dados FROM evento ev
         WHERE ev.alvo = 'negocio' AND ev.tipo IN ({})
           AND ev.alvo_id IN (
               SELECT x.alvo_id FROM evento x
               JOIN negocio n ON n.id = x.alvo_id JOIN pessoa p ON p.id = n.pessoa_id
               WHERE x.alvo = 'negocio' AND x.tipo IN ({}) AND x.em >= ?2 AND x.em < ?3
                 AND n.excluido_em IS NULL AND p.excluido_em IS NULL
                 AND (?1 IS NULL OR n.responsavel_id = ?1))
         ORDER BY ev.alvo_id, ev.id",
        em_sql(&TIPOS),
        em_sql(&SAIDAS)
    );
    let linhas: Vec<(i64, String, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(responsavel)
        .bind(inicio)
        .bind(fim)
        .fetch_all(&mut *c)
        .await?;
    Ok(montar(linhas)
        .into_iter()
        .flat_map(|(id, ts)| ts.into_iter().map(move |t| (id, t)))
        .filter(|(_, t)| t.saiu.as_deref().is_some_and(|s| s >= inicio && s < fim))
        .collect())
}

/// Os negocios que sairam da etapa `etapa_id` (vazia = de qualquer uma) em `[inicio, fim)`.
pub(crate) async fn ids_que_sairam(
    c: &mut SqliteConnection,
    etapa_id: Option<i64>,
    inicio: &str,
    fim: &str,
) -> Resultado<BTreeSet<i64>> {
    Ok(sairam(c, None, inicio, fim)
        .await?
        .into_iter()
        .filter(|(_, t)| etapa_id.is_none_or(|e| t.etapa_id == e))
        .map(|(id, _)| id)
        .collect())
}

/// O andamento do negocio vivo `id`, em `agora`.
pub async fn do_negocio(b: &Banco, id: i64, agora: OffsetDateTime) -> Resultado<Andamento> {
    let n = negocio::por_id(b, id, agora).await?;
    let mut c = b.pool().acquire().await?;
    let sql = format!(
        "SELECT alvo_id, em, tipo, dados FROM evento WHERE alvo = 'negocio' AND alvo_id = ? AND tipo IN ({})
         ORDER BY id",
        em_sql(&TIPOS)
    );
    let linhas: Vec<(i64, String, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
    let trechos = montar(linhas).remove(&id).unwrap_or_default();
    let aberto = n.estado == EstadoNegocio::Aberto;
    let trechos = com_a_linha(
        trechos,
        aberto.then_some((n.etapa_id, n.etapa_desde.as_str())),
    );
    let agora_texto = tempo::texto(agora);
    let ativas: Vec<(i64, String, i64)> = sqlx::query_as(
        "SELECT id, nome, dias_parado FROM etapa WHERE funil_id = ? AND arquivada_em IS NULL ORDER BY posicao, id",
    )
    .bind(n.funil_id)
    .fetch_all(&mut *c)
    .await?;
    let etapa = |etapa_id: i64, nome: String, funil_nome: String, dias_parado: i64| {
        let passagens: Vec<Passagem> = trechos
            .iter()
            .filter(|t| t.etapa_id == etapa_id)
            .map(|t| Passagem {
                entrou: t.entrou.clone(),
                saiu: t.saiu.clone(),
                segundos: segundos(&t.entrou, t.saiu.as_deref().unwrap_or(&agora_texto)),
            })
            .collect();
        let atual = aberto && n.etapa_id == etapa_id;
        EtapaAndamento {
            etapa_id,
            nome,
            funil_nome,
            atual,
            segundos: passagens.iter().map(|p| p.segundos).sum(),
            passagens,
            dias_parado,
            dias_restantes: (atual && dias_parado > 0).then(|| dias_parado - n.dias_na_etapa),
        }
    };
    let etapas: Vec<EtapaAndamento> = ativas
        .into_iter()
        .map(|(eid, nome, dias)| etapa(eid, nome, n.funil_nome.clone(), dias))
        .collect();
    let mut fora: Vec<i64> = Vec::new();
    for t in &trechos {
        if !etapas.iter().any(|e| e.etapa_id == t.etapa_id) && !fora.contains(&t.etapa_id) {
            fora.push(t.etapa_id);
        }
    }
    let mut outras = Vec::with_capacity(fora.len());
    for eid in fora {
        let linha: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT e.nome, e.dias_parado, f.nome FROM etapa e JOIN funil f ON f.id = e.funil_id WHERE e.id = ?",
        )
        .bind(eid)
        .fetch_optional(&mut *c)
        .await?;
        if let Some((nome, dias, funil_nome)) = linha {
            outras.push(etapa(eid, nome, funil_nome, dias));
        }
    }
    Ok(Andamento { etapas, outras })
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn t(etapa_id: i64, entrou: &str, saiu: Option<&str>) -> Trecho {
        Trecho {
            etapa_id,
            entrou: entrou.into(),
            saiu: saiu.map(Into::into),
        }
    }

    fn m(em: &str, marco: Marco) -> (String, Marco) {
        (em.into(), marco)
    }

    #[test]
    fn o_marco_de_cada_evento() {
        let d = json!({ "etapa_id": 3, "de_id": 1, "para_id": 2 });
        assert_eq!(marco(tipo::NEGOCIO_ABERTO, &d), Some(Marco::Entrou(3)));
        assert_eq!(marco(tipo::NEGOCIO_REABERTO, &d), Some(Marco::Entrou(3)));
        assert_eq!(
            marco(tipo::NEGOCIO_ETAPA, &d),
            Some(Marco::Moveu { de: 1, para: 2 })
        );
        assert_eq!(marco(tipo::NEGOCIO_GANHO, &d), Some(Marco::Fechou));
        assert_eq!(marco(tipo::NEGOCIO_PERDIDO, &d), Some(Marco::Fechou));
        assert_eq!(marco(tipo::NEGOCIO_ALTERADO, &d), None);
        // anonimizado: dados '{}'
        let vazio = json!({});
        assert_eq!(marco(tipo::NEGOCIO_ABERTO, &vazio), Some(Marco::Perdido));
        assert_eq!(marco(tipo::NEGOCIO_ETAPA, &vazio), Some(Marco::Perdido));
        assert_eq!(
            marco(tipo::NEGOCIO_ETAPA, &json!({ "de_id": 1 })),
            Some(Marco::Perdido)
        );
        assert_eq!(
            marco(tipo::NEGOCIO_ETAPA, &json!({ "para_id": 1 })),
            Some(Marco::Perdido)
        );
    }

    #[test]
    fn abre_move_e_fecha() {
        let p = passagens(&[
            m("A", Marco::Entrou(1)),
            m("B", Marco::Moveu { de: 1, para: 2 }),
            m("C", Marco::Moveu { de: 2, para: 1 }),
            m("D", Marco::Fechou),
        ]);
        assert_eq!(
            p,
            vec![
                t(1, "A", Some("B")),
                t(2, "B", Some("C")),
                t(1, "C", Some("D"))
            ]
        );
    }

    #[test]
    fn reabre_e_fica_na_etapa() {
        let p = passagens(&[
            m("A", Marco::Entrou(1)),
            m("B", Marco::Fechou),
            m("C", Marco::Entrou(2)),
        ]);
        assert_eq!(p, vec![t(1, "A", Some("B")), t(2, "C", None)]);
    }

    #[test]
    fn mudanca_sem_entrada_nao_inventa_passagem() {
        // negocio de exemplo: nasce sem evento
        let p = passagens(&[
            m("B", Marco::Moveu { de: 1, para: 2 }),
            m("C", Marco::Fechou),
        ]);
        assert_eq!(p, vec![t(2, "B", Some("C"))]);
        // mudanca de uma etapa em que nao estava
        let p = passagens(&[
            m("A", Marco::Entrou(5)),
            m("B", Marco::Moveu { de: 1, para: 2 }),
        ]);
        assert_eq!(p, vec![t(2, "B", None)]);
        // fechar sem estar em etapa nenhuma
        assert_eq!(passagens(&[m("A", Marco::Fechou)]), vec![]);
    }

    #[test]
    fn evento_anonimizado_corta_a_passagem() {
        let p = passagens(&[
            m("A", Marco::Entrou(1)),
            m("B", Marco::Perdido),
            m("C", Marco::Moveu { de: 1, para: 2 }),
        ]);
        assert_eq!(p, vec![t(2, "C", None)]);
    }

    #[test]
    fn a_linha_manda_na_passagem_atual() {
        let feitas = vec![t(1, "A", Some("B")), t(2, "B", None)];
        assert_eq!(
            com_a_linha(feitas.clone(), Some((2, "B"))),
            vec![t(1, "A", Some("B")), t(2, "B", None)]
        );
        // linha diferente do evento (exemplo, ou evento perdido): vale a linha
        assert_eq!(
            com_a_linha(feitas.clone(), Some((3, "X"))),
            vec![t(1, "A", Some("B")), t(3, "X", None)]
        );
        // fechado: nenhuma em curso
        assert_eq!(com_a_linha(feitas, None), vec![t(1, "A", Some("B"))]);
    }

    #[test]
    fn segundos_entre_instantes() {
        assert_eq!(
            segundos("2026-12-01T10:00:00Z", "2026-12-02T10:00:01Z"),
            86_401
        );
        assert_eq!(segundos("2026-12-02T10:00:00Z", "2026-12-01T10:00:00Z"), 0);
        assert_eq!(segundos("lixo", "2026-12-01T10:00:00Z"), 0);
        assert_eq!(segundos("2026-12-01T10:00:00Z", "lixo"), 0);
    }

    #[test]
    fn media_arredonda_o_meio_para_cima() {
        assert_eq!(media(0, 0), None);
        assert_eq!(media(10, 4), Some(3)); // 2,5
        assert_eq!(media(9, 4), Some(2)); // 2,25
        assert_eq!(media(11, 4), Some(3)); // 2,75
        assert_eq!(media(7, 1), Some(7));
    }

    #[test]
    fn por_etapa_so_o_que_saiu_no_trecho() {
        let a = t(1, "2026-12-01T00:00:00Z", Some("2026-12-02T00:00:00Z")); // 1 dia, sai no inicio: entra
        let b = t(1, "2026-12-01T00:00:00Z", Some("2026-12-04T00:00:00Z")); // 3 dias, sai no fim: fica de fora
        let c = t(1, "2026-12-01T00:00:00Z", Some("2026-12-03T00:00:00Z")); // 2 dias
        let d = t(2, "2026-12-01T00:00:00Z", None); // em curso: fora
        let e = t(2, "2026-11-01T00:00:00Z", Some("2026-12-01T23:59:59Z")); // antes do inicio: fora
        let por = por_etapa(
            [(10, &a), (10, &c), (11, &b), (12, &d), (13, &e)],
            "2026-12-02T00:00:00Z",
            "2026-12-04T00:00:00Z",
        );
        assert_eq!(por.len(), 1);
        let s = &por[&1];
        assert_eq!(s.passagens, 2);
        assert_eq!(s.negocios, BTreeSet::from([10]));
        assert_eq!(s.segundos, 3 * 86_400);
    }

    #[test]
    fn tempo_da_etapa_com_e_sem_passagem() {
        let s = Soma {
            passagens: 2,
            negocios: BTreeSet::from([4, 5]),
            segundos: 3,
        };
        let antes = Soma {
            passagens: 1,
            negocios: BTreeSet::from([4]),
            segundos: 9,
        };
        assert_eq!(
            tempo_da_etapa(Some(&s), Some(&antes)),
            TempoEtapa {
                passagens: 2,
                negocios: 2,
                media_segundos: Some(2),
                media_anterior_segundos: Some(9),
            }
        );
        assert_eq!(tempo_da_etapa(None, None), TempoEtapa::default());
    }
}
