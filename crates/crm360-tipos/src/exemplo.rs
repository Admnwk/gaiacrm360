// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dados de exemplo: pessoas, negocios e tarefas ficticios para ver o sistema funcionando antes do primeiro
//! cadastro real. Saem num passo so', sem tocar no dado real.

use serde::{Deserialize, Serialize};

/// Quantos exemplos estao no sistema agora.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Exemplos {
    /// Fichas de exemplo.
    pub pessoas: i64,
    /// Negocios de exemplo (inclusive os abertos depois numa ficha de exemplo).
    pub negocios: i64,
    /// Tarefas de exemplo (inclusive as criadas depois numa ficha ou negocio de exemplo).
    pub tarefas: i64,
    /// Os exemplos que alguem ja' mexeu (nome da ficha ou titulo do negocio/tarefa), ate' [`MEXIDOS_MAX`]: saem
    /// junto ao remover.
    pub mexidos: Vec<String>,
}

/// Quantos mexidos a previa lista.
pub const MEXIDOS_MAX: usize = 10;

/// Remover os exemplos: as contagens que a pessoa viu na confirmacao. Se mudaram, nada sai.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RemoverExemplos {
    /// Fichas vistas.
    pub pessoas: i64,
    /// Negocios vistos.
    pub negocios: i64,
    /// Tarefas vistas.
    pub tarefas: i64,
}
