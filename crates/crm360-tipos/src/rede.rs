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

/// Quantos digitos hexadecimais da impressao digital o codigo de pareamento leva: 16 = 64 bits. Com 8 (32 bits) uma
/// autoridade falsa com o mesmo comeco sai em segundos; com 64, nao.
pub const DIGITOS_DO_CODIGO: usize = 16;

/// O codigo que o aplicativo do celular confere ao parear: o comeco da impressao digital SHA-256 da autoridade, em
/// grupos de 4 (`AABB CCDD EEFF 0011`). Vazio sem impressao.
pub fn codigo_de_pareamento(impressao: &str) -> String {
    let hex = so_hex(impressao);
    if hex.len() < DIGITOS_DO_CODIGO {
        return String::new();
    }
    hex.as_bytes()[..DIGITOS_DO_CODIGO]
        .chunks(4)
        .map(|g| String::from_utf8_lossy(g).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// O codigo digitado confere com a impressao: os 16 digitos, sem contar espaco, `:` e `-`, maiuscula ou minuscula.
/// Digito a menos, a mais ou outro caractere nao confere.
pub fn codigo_confere(impressao: &str, digitado: &str) -> bool {
    let esperado = so_hex(impressao);
    let limpo: String = digitado
        .chars()
        .filter(|c| !matches!(c, ' ' | ':' | '-'))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    esperado.len() >= DIGITOS_DO_CODIGO
        && limpo.len() == DIGITOS_DO_CODIGO
        && limpo.chars().all(|c| c.is_ascii_hexdigit())
        && esperado.starts_with(&limpo)
}

/// So' os digitos hexadecimais, em maiuscula (a impressao vem como `AA:BB:...`).
fn so_hex(impressao: &str) -> String {
    impressao
        .chars()
        .filter(char::is_ascii_hexdigit)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    const IMPRESSAO: &str = "0A:1B:2C:3D:4E:5F:60:71:82:93:A4:B5:C6:D7:E8:F9:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF";

    #[test]
    fn o_codigo_e_o_comeco_da_impressao_em_grupos_de_4() {
        assert_eq!(codigo_de_pareamento(IMPRESSAO), "0A1B 2C3D 4E5F 6071");
        assert_eq!(codigo_de_pareamento(""), "");
        assert_eq!(codigo_de_pareamento("0A:1B"), "");
    }

    #[test]
    fn o_codigo_digitado_confere_sem_espaco_e_sem_caixa() {
        for d in [
            "0A1B 2C3D 4E5F 6071",
            "0a1b2c3d4e5f6071",
            " 0A:1B:2C:3D:4E:5F:60:71 ",
            "0a1b-2c3d-4e5f-6071",
        ] {
            assert!(codigo_confere(IMPRESSAO, d), "{d}");
        }
    }

    #[test]
    fn codigo_curto_longo_ou_outro_nao_confere() {
        for d in [
            "",
            "0A1B 2C3D",
            "0A1B 2C3D 4E5F 607",
            "0A1B 2C3D 4E5F 6071 8",
            "0A1B 2C3D 4E5F 6072",
            "1A1B 2C3D 4E5F 6071",
            "0A1B 2C3D 4E5F 607G",
            "0A1B_2C3D_4E5F_6071",
        ] {
            assert!(!codigo_confere(IMPRESSAO, d), "{d}");
        }
        assert!(!codigo_confere("", "0A1B 2C3D 4E5F 6071"));
    }
}
