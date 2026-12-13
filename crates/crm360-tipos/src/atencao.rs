// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Atencao agora": o que precisa de cuidado no negocio ou na ficha, antes que alguem pergunte.

use serde::{Deserialize, Serialize};

/// Por que pede atencao. A ordem de [`MotivoAtencao::TODOS`] e' a da faixa: o mais urgente primeiro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MotivoAtencao {
    /// Tarefa aberta que ja' passou do dia (ou da hora).
    TarefaAtrasada,
    /// Negocio aberto com a previsao de fechamento no passado.
    PrevisaoVencida,
    /// Negocio aberto ha' mais dias na etapa que o limite dela.
    Parado,
    /// Pessoa (que nao esta' inativa) ha' 30 dias ou mais sem contato real.
    SemContato,
}

codigos!(MotivoAtencao {
    TarefaAtrasada => "tarefa_atrasada",
    PrevisaoVencida => "previsao_vencida",
    Parado => "parado",
    SemContato => "sem_contato",
});

/// Um aviso da faixa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AvisoAtencao {
    /// O motivo.
    pub motivo: MotivoAtencao,
    /// Quantos itens o aviso junta (tarefas, negocios); 1 no aviso de contato.
    pub quantidade: i64,
    /// Ha' quantos dias, pelo pior item: desde o dia da tarefa mais antiga, a previsao mais antiga, a entrada na
    /// etapa do mais parado, o ultimo contato. Vazio = sem contato real desde o cadastro.
    pub dias: Option<i64>,
    /// O negocio, quando o aviso e' de um so' (para abrir).
    pub negocio_id: Option<i64>,
}

/// A faixa "Atencao agora"; vazia = nada pede atencao.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Atencao {
    /// Os avisos, o mais urgente primeiro.
    pub avisos: Vec<AvisoAtencao>,
}
