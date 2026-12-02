// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O servidor de e-mail (SMTP) que manda os avisos: a configuracao, o Testar e o e-mail de teste.

use serde::{Deserialize, Serialize};

/// Como a conexao com o servidor e' cifrada. Nao existe conexao em claro: a senha e o e-mail sempre vao cifrados.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Seguranca {
    /// Cifrada desde o inicio (porta 465).
    #[default]
    Tls,
    /// Comeca sem cifra e cifra antes de qualquer outra coisa (STARTTLS, porta 587); servidor que nao oferece a
    /// cifra e' recusado.
    Starttls,
}

codigos!(Seguranca {
    Tls => "tls",
    Starttls => "starttls",
});

impl Seguranca {
    /// A porta de costume.
    pub fn porta_padrao(self) -> u16 {
        match self {
            Seguranca::Tls => 465,
            Seguranca::Starttls => 587,
        }
    }
}

/// O servidor de e-mail como a tela mostra. A senha nunca volta: so' se ha' uma gravada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ConfigEmail {
    /// Ligado: os avisos por e-mail saem. Nasce desligado.
    pub ligado: bool,
    /// O nome do servidor (`smtp.exemplo.com.br`) ou o numero dele.
    pub servidor: String,
    /// A porta.
    pub porta: u16,
    /// A cifra da conexao.
    pub seguranca: Seguranca,
    /// O usuario do servidor (vazio = o servidor nao pede).
    pub usuario: String,
    /// Ha' senha gravada.
    pub senha_definida: bool,
    /// O endereco que aparece como remetente.
    pub remetente: String,
    /// O nome que aparece ao lado do remetente.
    pub nome_remetente: String,
}

impl Default for ConfigEmail {
    fn default() -> Self {
        Self {
            ligado: false,
            servidor: String::new(),
            porta: Seguranca::Tls.porta_padrao(),
            seguranca: Seguranca::Tls,
            usuario: String::new(),
            senha_definida: false,
            remetente: String::new(),
            nome_remetente: String::new(),
        }
    }
}

/// O que a tela grava. `senha` ausente mantem a gravada; `""` apaga; outro texto troca.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct SalvaEmail {
    /// Ligado.
    pub ligado: bool,
    /// O servidor.
    pub servidor: String,
    /// A porta.
    pub porta: u16,
    /// A cifra.
    pub seguranca: Seguranca,
    /// O usuario do servidor.
    pub usuario: String,
    /// A senha: ausente mantem, vazia apaga.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub senha: Option<String>,
    /// O remetente.
    pub remetente: String,
    /// O nome do remetente.
    pub nome_remetente: String,
}

impl Default for SalvaEmail {
    fn default() -> Self {
        let c = ConfigEmail::default();
        Self {
            ligado: c.ligado,
            servidor: c.servidor,
            porta: c.porta,
            seguranca: c.seguranca,
            usuario: c.usuario,
            senha: None,
            remetente: c.remetente,
            nome_remetente: c.nome_remetente,
        }
    }
}

/// O resultado do Testar e do e-mail de teste.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct TesteEmail {
    /// Deu certo.
    pub ok: bool,
    /// O codigo do catalogo que diz o que aconteceu (`email.ok`, `email.auth`, `email.tls`...).
    pub codigo: String,
    /// O numero da resposta do servidor, quando ele respondeu com recusa (535, 550...).
    pub resposta: Option<u16>,
    /// No e-mail de teste: para onde foi (o e-mail de quem pediu).
    pub para: String,
}
