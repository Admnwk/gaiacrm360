// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O uso pela equipe a partir de outros computadores da rede: a configuracao e o que a tela mostra.

use serde::{Deserialize, Serialize};

/// A porta padrao do uso pela rede (o proprio computador segue na 8360).
pub const PORTA_REDE_PADRAO: u16 = 8361;

/// O que o administrador grava.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ConfigRede {
    /// Ligado: ao abrir, o programa atende tambem os outros computadores da rede, por conexao cifrada.
    pub ligado: bool,
    /// A porta para os outros computadores.
    pub porta: u16,
}

impl Default for ConfigRede {
    fn default() -> Self {
        Self {
            ligado: false,
            porta: PORTA_REDE_PADRAO,
        }
    }
}

/// O uso pela rede como a tela mostra: o gravado e o que esta valendo agora.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct EstadoRede {
    /// O gravado.
    pub config: ConfigRede,
    /// Esta atendendo a rede agora (o programa foi aberto com o uso ligado e a porta abriu).
    pub em_uso: bool,
    /// Os enderecos para a equipe abrir (`https://192.168.0.10:8361`), quando em uso.
    pub enderecos: Vec<String>,
    /// A impressao digital SHA-256 da autoridade desta instalacao (para conferir no outro computador); vazia antes
    /// de a autoridade existir.
    pub impressao: String,
    /// O gravado difere do que esta valendo: feche e abra o programa.
    pub reiniciar: bool,
}
