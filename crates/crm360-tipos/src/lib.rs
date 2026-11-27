// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tipos que trafegam na API do gaiacrm360.
//!
//! O servidor e a interface usam os mesmos tipos, entao um campo novo aparece dos dois lados ou o build quebra.
//! Este crate so' tem dados: nenhuma regra, nenhum banco, nenhum transporte. A feature `openapi` acrescenta a
//! descricao dos tipos para o contrato da API.

pub mod acesso;
pub mod backup;
pub mod consentimento;
pub mod entrada;
pub mod erro;
pub mod importacao;
pub mod mescla;
pub mod negocio;
pub mod pessoa;
pub mod tarefa;
