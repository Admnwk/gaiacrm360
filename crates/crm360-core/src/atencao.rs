// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Atencao agora": o que pede cuidado no negocio ou na ficha, montado so' do que ja' existe (sem tabela propria).
//!
//! Regras (as mesmas das outras telas, nunca uma conta nova):
//! * tarefa atrasada = a do "Hoje" ([`crate::tarefa::atrasada`]), aberta; no negocio, so' as dele;
//! * previsao vencida = negocio aberto com a previsao antes de hoje (no fuso da organizacao);
//! * parado = o do quadro e do painel ([`crate::funil::esta_parado`]);
//! * sem contato = o segmento pronto "Sem contato ha' 30 dias": 30 dias ou mais sem contato real, contando do
//!   cadastro quando nunca houve; a pessoa inativa nao pede contato;
//! * negocio fechado nao pede atencao; na ficha os negocios contam so' para quem le negocios.

use crm360_tipos::atencao::{Atencao, AvisoAtencao, MotivoAtencao};
use crm360_tipos::negocio::{EstadoNegocio, Negocio};
use crm360_tipos::tarefa::Tarefa;
use sqlx::SqliteConnection;
use time::{Date, OffsetDateTime};

use crate::banco::Banco;
use crate::erro::{Erro, Resultado};
use crate::{negocio, pessoa, tarefa, tempo};

/// Dias sem contato real a partir dos quais a pessoa pede contato (o do segmento pronto `sem_contato_30`).
pub const DIAS_SEM_CONTATO: i64 = 30;

/// O que se sabe do contato com a pessoa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contato {
    /// A pessoa esta' inativa (parou de se relacionar).
    pub inativo: bool,
    /// Dias desde o ultimo contato real; `None` = nunca houve.
    pub dias_sem_contato: Option<i64>,
    /// Dias desde o cadastro.
    pub dias_de_cadastro: i64,
}

impl Contato {
    /// Pede contato: ativa e ha' [`DIAS_SEM_CONTATO`] ou mais dias sem contato real (do cadastro, se nunca houve).
    pub fn pede_contato(&self) -> bool {
        !self.inativo && self.dias_sem_contato.unwrap_or(self.dias_de_cadastro) >= DIAS_SEM_CONTATO
    }
}

fn dias_desde(dia: &str, hoje: Date) -> Option<i64> {
    tempo::ler_data(dia).map(|d| (hoje - d).whole_days())
}

/// Ha' quantos dias a previsao `previsao` (`AAAA-MM-DD`) venceu em `hoje`; `None` = nao venceu (hoje, futura,
/// vazia ou invalida).
pub fn previsao_vencida_ha(previsao: &str, hoje: Date) -> Option<i64> {
    dias_desde(previsao, hoje).filter(|d| *d > 0)
}

/// Quanto do tempo entre `aberto` (o dia em que o negocio abriu) e a `previsao` ja' passou em `hoje`, de 0 a 100.
/// `None` = sem previsao valida, ou previsao no dia da abertura ou antes (nao ha' tempo a medir).
pub fn progresso_previsao(aberto: Date, previsao: &str, hoje: Date) -> Option<i64> {
    let total = (tempo::ler_data(previsao)? - aberto).whole_days();
    if total <= 0 {
        return None;
    }
    Some(((hoje - aberto).whole_days() * 100 / total).clamp(0, 100))
}

/// Junta os itens de um motivo num aviso: quantos, o pior (mais dias) e o negocio quando e' um so'.
fn juntar(motivo: MotivoAtencao, itens: &[(Option<i64>, i64)], avisos: &mut Vec<AvisoAtencao>) {
    if itens.is_empty() {
        return;
    }
    let negocio_id = match itens {
        [(id, _)] => *id,
        _ => None,
    };
    avisos.push(AvisoAtencao {
        motivo,
        quantidade: itens.len() as i64,
        dias: itens.iter().map(|(_, d)| *d).max(),
        negocio_id,
    });
}

/// A faixa, das tarefas, dos negocios e do contato da pessoa (`None` = nao se avalia), em `hoje` (no fuso da
/// organizacao). As tarefas ja' vem com `atrasada` e os negocios com `parado` calculados.
pub fn montar(
    tarefas: &[Tarefa],
    negocios: &[Negocio],
    contato: Option<Contato>,
    hoje: Date,
) -> Vec<AvisoAtencao> {
    let mut avisos = Vec::new();
    // o aviso de tarefa nao aponta negocio: leva a contagem e o atraso da mais antiga
    let atrasadas: Vec<(Option<i64>, i64)> = tarefas
        .iter()
        .filter(|t| t.atrasada)
        .map(|t| (None, dias_desde(&t.dia, hoje).unwrap_or(0)))
        .collect();
    juntar(MotivoAtencao::TarefaAtrasada, &atrasadas, &mut avisos);
    let abertos = || {
        negocios
            .iter()
            .filter(|n| n.estado == EstadoNegocio::Aberto)
    };
    let vencidas: Vec<(Option<i64>, i64)> = abertos()
        .filter_map(|n| previsao_vencida_ha(&n.previsao, hoje).map(|d| (Some(n.id), d)))
        .collect();
    juntar(MotivoAtencao::PrevisaoVencida, &vencidas, &mut avisos);
    let parados: Vec<(Option<i64>, i64)> = abertos()
        .filter(|n| n.parado)
        .map(|n| (Some(n.id), n.dias_na_etapa))
        .collect();
    juntar(MotivoAtencao::Parado, &parados, &mut avisos);
    if let Some(c) = contato.filter(Contato::pede_contato) {
        avisos.push(AvisoAtencao {
            motivo: MotivoAtencao::SemContato,
            quantidade: 1,
            dias: c.dias_sem_contato,
            negocio_id: None,
        });
    }
    avisos
}

/// O contato com a pessoa viva `id`; `None` = nao existe ou foi excluida.
async fn contato_da_pessoa(
    c: &mut SqliteConnection,
    b: &Banco,
    id: i64,
    hoje: Date,
) -> Resultado<Option<Contato>> {
    let sql = format!(
        "SELECT p.estagio, p.criado_em, {} FROM pessoa p WHERE p.id = ? AND p.excluido_em IS NULL",
        pessoa::sql_ultimo_contato()
    );
    let linha: Option<(String, String, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?;
    let fuso = b.fuso();
    Ok(linha.map(|(estagio, criado_em, ultimo)| Contato {
        inativo: estagio == "inativo",
        dias_sem_contato: pessoa::dias_sem_contato(ultimo.as_deref(), hoje, fuso),
        dias_de_cadastro: tempo::ler(&criado_em)
            .map(|t| (hoje - tempo::data_local(t, fuso)).whole_days())
            .unwrap_or(0),
    }))
}

/// A faixa do negocio vivo `id`, em `agora`: as tarefas dele, ele mesmo e o contato com a pessoa. Fechado = vazia.
pub async fn do_negocio(b: &Banco, id: i64, agora: OffsetDateTime) -> Resultado<Atencao> {
    let n = negocio::por_id(b, id, agora).await?;
    if n.estado != EstadoNegocio::Aberto {
        return Ok(Atencao::default());
    }
    let hoje = tempo::data_local(agora, b.fuso());
    let tarefas = tarefa::do_negocio(b, id, agora).await?;
    let mut c = b.pool().acquire().await?;
    let contato = contato_da_pessoa(&mut c, b, n.pessoa_id, hoje).await?;
    Ok(Atencao {
        avisos: montar(&tarefas, std::slice::from_ref(&n), contato, hoje),
    })
}

/// A faixa da ficha viva `id`, em `agora`: as tarefas da pessoa, os negocios dela (so' com `com_negocios`, para
/// quem le negocios) e o contato.
pub async fn da_pessoa(
    b: &Banco,
    id: i64,
    agora: OffsetDateTime,
    com_negocios: bool,
) -> Resultado<Atencao> {
    let hoje = tempo::data_local(agora, b.fuso());
    let contato = {
        let mut c = b.pool().acquire().await?;
        contato_da_pessoa(&mut c, b, id, hoje)
            .await?
            .ok_or(Erro::NaoEncontrado)?
    };
    let tarefas = tarefa::da_pessoa(b, id, agora).await?;
    let negocios = if com_negocios {
        negocio::da_pessoa(b, id, agora).await?
    } else {
        Vec::new()
    };
    Ok(Atencao {
        avisos: montar(&tarefas, &negocios, Some(contato), hoje),
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::tarefa::{EstadoTarefa, TipoTarefa};
    use time::macros::date;

    const HOJE: Date = date!(2026 - 12 - 13);

    fn tarefa(dia: &str, atrasada: bool) -> Tarefa {
        Tarefa {
            id: 1,
            titulo: "ligar".into(),
            tipo: TipoTarefa::default(),
            dia: dia.into(),
            hora: String::new(),
            pessoa_id: Some(1),
            pessoa_nome: String::new(),
            negocio_id: Some(9),
            negocio_titulo: String::new(),
            responsavel_id: 1,
            responsavel_nome: String::new(),
            estado: EstadoTarefa::Aberta,
            resultado: String::new(),
            concluida_em: None,
            atrasada,
            rev: 1,
            criado_em: String::new(),
            criado_por: None,
            exemplo: false,
        }
    }

    fn negocio(id: i64, previsao: &str, parado: bool, dias: i64) -> Negocio {
        Negocio {
            id,
            pessoa_id: 1,
            pessoa_nome: String::new(),
            funil_id: 1,
            funil_nome: String::new(),
            etapa_id: 1,
            etapa_nome: String::new(),
            titulo: String::new(),
            valor_centavos: 0,
            previsao: previsao.into(),
            responsavel_id: None,
            responsavel_nome: String::new(),
            estado: EstadoNegocio::Aberto,
            motivo_perda_id: None,
            motivo_perda: String::new(),
            motivo_texto: String::new(),
            fechado_em: None,
            etapa_desde: String::new(),
            dias_na_etapa: dias,
            parado,
            rev: 1,
            criado_em: String::new(),
            campos: Vec::new(),
            exemplo: false,
        }
    }

    fn contato(inativo: bool, dias: Option<i64>, cadastro: i64) -> Contato {
        Contato {
            inativo,
            dias_sem_contato: dias,
            dias_de_cadastro: cadastro,
        }
    }

    fn aviso(
        motivo: MotivoAtencao,
        quantidade: i64,
        dias: Option<i64>,
        negocio_id: Option<i64>,
    ) -> AvisoAtencao {
        AvisoAtencao {
            motivo,
            quantidade,
            dias,
            negocio_id,
        }
    }

    #[test]
    fn nada_atrasado_nada_na_faixa() {
        let t = [tarefa("2026-12-13", false), tarefa("2026-12-20", false)];
        let n = [negocio(5, "2026-12-13", false, 3)];
        assert!(montar(&t, &n, Some(contato(false, Some(29), 400)), HOJE).is_empty());
    }

    #[test]
    fn tarefas_atrasadas_juntam_e_contam_da_mais_antiga() {
        let t = [
            tarefa("2026-12-10", true),
            tarefa("2026-12-01", true),
            tarefa("2026-12-13", true),
            tarefa("2026-11-01", false),
        ];
        assert_eq!(
            montar(&t, &[], None, HOJE),
            vec![aviso(MotivoAtencao::TarefaAtrasada, 3, Some(12), None)]
        );
    }

    #[test]
    fn a_tarefa_atrasada_hoje_pela_hora_conta_zero_dias() {
        assert_eq!(
            montar(&[tarefa("2026-12-13", true)], &[], None, HOJE),
            vec![aviso(MotivoAtencao::TarefaAtrasada, 1, Some(0), None)]
        );
    }

    #[test]
    fn previsao_vence_so_depois_do_dia_nunca_a_futura_e_so_no_aberto() {
        let mut fechado = negocio(7, "2026-01-01", false, 0);
        fechado.estado = EstadoNegocio::Ganho;
        let n = [
            negocio(5, "2026-12-13", false, 0),
            negocio(6, "2026-12-12", false, 0),
            negocio(9, "2026-12-20", false, 0),
            fechado,
        ];
        assert_eq!(
            montar(&[], &n, None, HOJE),
            vec![aviso(MotivoAtencao::PrevisaoVencida, 1, Some(1), Some(6))]
        );
    }

    #[test]
    fn previsao_vazia_ou_invalida_nao_vence() {
        let n = [negocio(5, "", false, 0), negocio(6, "ontem", false, 0)];
        assert!(montar(&[], &n, None, HOJE).is_empty());
    }

    #[test]
    fn dois_negocios_nao_apontam_um_so() {
        let n = [
            negocio(5, "2026-12-01", true, 40),
            negocio(6, "2026-11-13", true, 12),
        ];
        assert_eq!(
            montar(&[], &n, None, HOJE),
            vec![
                aviso(MotivoAtencao::PrevisaoVencida, 2, Some(30), None),
                aviso(MotivoAtencao::Parado, 2, Some(40), None),
            ]
        );
    }

    #[test]
    fn parado_so_no_aberto() {
        let mut perdido = negocio(8, "", true, 90);
        perdido.estado = EstadoNegocio::Perdido;
        let n = [
            negocio(5, "", true, 15),
            perdido,
            negocio(6, "", false, 100),
        ];
        assert_eq!(
            montar(&[], &n, None, HOJE),
            vec![aviso(MotivoAtencao::Parado, 1, Some(15), Some(5))]
        );
    }

    #[test]
    fn sem_contato_a_partir_de_30_dias() {
        assert!(montar(&[], &[], Some(contato(false, Some(29), 400)), HOJE).is_empty());
        assert_eq!(
            montar(&[], &[], Some(contato(false, Some(30), 400)), HOJE),
            vec![aviso(MotivoAtencao::SemContato, 1, Some(30), None)]
        );
    }

    #[test]
    fn nunca_contatada_conta_do_cadastro() {
        assert!(montar(&[], &[], Some(contato(false, None, 29)), HOJE).is_empty());
        assert_eq!(
            montar(&[], &[], Some(contato(false, None, 30)), HOJE),
            vec![aviso(MotivoAtencao::SemContato, 1, None, None)]
        );
    }

    #[test]
    fn o_contato_recente_vale_mais_que_o_cadastro_antigo() {
        assert!(montar(&[], &[], Some(contato(false, Some(2), 900)), HOJE).is_empty());
    }

    #[test]
    fn inativa_nao_pede_contato() {
        assert!(montar(&[], &[], Some(contato(true, Some(300), 900)), HOJE).is_empty());
        assert!(montar(&[], &[], Some(contato(true, None, 900)), HOJE).is_empty());
    }

    #[test]
    fn o_progresso_vai_da_abertura_a_previsao() {
        let aberto = date!(2026 - 12 - 3);
        assert_eq!(progresso_previsao(aberto, "2026-12-23", aberto), Some(0));
        assert_eq!(progresso_previsao(aberto, "2026-12-23", HOJE), Some(50));
        assert_eq!(progresso_previsao(aberto, "2026-12-14", HOJE), Some(90));
        assert_eq!(progresso_previsao(aberto, "2026-12-13", HOJE), Some(100));
        // vencida fica cheia; antes da abertura (data mexida) fica vazia
        assert_eq!(progresso_previsao(aberto, "2026-12-05", HOJE), Some(100));
        assert_eq!(
            progresso_previsao(aberto, "2026-12-23", date!(2026 - 12 - 1)),
            Some(0)
        );
    }

    #[test]
    fn sem_tempo_a_medir_nao_ha_barra() {
        let aberto = date!(2026 - 12 - 3);
        assert_eq!(progresso_previsao(aberto, "", HOJE), None);
        assert_eq!(progresso_previsao(aberto, "logo", HOJE), None);
        assert_eq!(progresso_previsao(aberto, "2026-12-03", HOJE), None);
        assert_eq!(progresso_previsao(aberto, "2026-12-01", HOJE), None);
    }

    #[test]
    fn a_ordem_e_a_da_urgencia() {
        let t = [tarefa("2026-12-12", true)];
        let n = [negocio(5, "2026-12-01", true, 20)];
        let motivos: Vec<MotivoAtencao> = montar(&t, &n, Some(contato(false, None, 60)), HOJE)
            .into_iter()
            .map(|a| a.motivo)
            .collect();
        assert_eq!(motivos, MotivoAtencao::TODOS.to_vec());
    }
}
