// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Nucleo do gaiacrm360: regras de CRM e de cliente 360.
//!
//! Este crate nao conhece transporte: nada de HTTP, de tela nem de linha de comando. Quem expoe as regras e'
//! outro crate, que so' le a entrada, chama o nucleo e escreve a saida.

pub mod banco;
pub mod documento;
pub mod erro;
pub mod evento;
pub mod mensagens;
pub mod pais;
pub mod pessoa;
pub mod tempo;
pub mod texto;
