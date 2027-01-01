// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O fuso horario da organizacao: o que define "hoje", "atrasada", os dias sem contato e a hora que a tela mostra.

use serde::{Deserialize, Serialize};

/// Os fusos do Brasil, em minutos de diferenca para o UTC: Fernando de Noronha, Brasilia, Amazonas/Mato Grosso e Acre.
/// Sem horario de verao desde 2019 (Decreto 9.772/2019).
pub const FUSOS: [i32; 4] = [-120, -180, -240, -300];

/// O fuso de quem nunca escolheu: o de Brasilia.
pub const FUSO_PADRAO_MINUTOS: i32 = -180;

/// O fuso gravado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FusoDaOrganizacao {
    /// A diferenca para o UTC, em minutos: -120, -180, -240 ou -300.
    pub minutos: i32,
    /// A revisao que a tela carregou (de `GET`). Se outra pessoa salvou no meio, a gravacao e' recusada (409).
    pub rev: i64,
}

impl Default for FusoDaOrganizacao {
    fn default() -> Self {
        Self {
            minutos: FUSO_PADRAO_MINUTOS,
            rev: 0,
        }
    }
}
