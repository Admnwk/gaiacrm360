// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O servidor de e-mail (SMTP) que manda os avisos: a configuracao, o Testar e o e-mail de teste.

use std::net::IpAddr;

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

/// O servidor como fica gravado: nome em minuscula (sem o ponto final) ou o numero; `None` se nao for nenhum dos
/// dois (com esquema, porta, espaco, arroba, rotulo vazio, tamanho fora do DNS).
pub fn servidor_normalizado(texto: &str) -> Option<String> {
    let s = texto.trim().to_ascii_lowercase();
    let sem_colchete = s
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .unwrap_or(&s);
    if let Ok(ip) = sem_colchete.parse::<IpAddr>() {
        return Some(ip.to_string());
    }
    let nome = s.strip_suffix('.').unwrap_or(&s);
    let rotulo_ok = |r: &str| {
        (1..=63).contains(&r.len())
            && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !r.starts_with('-')
            && !r.ends_with('-')
    };
    (nome.len() <= 253 && nome.split('.').all(rotulo_ok)).then(|| nome.to_string())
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
    /// A hora (0 a 23, no fuso da instalacao) em que o resumo da manha comeca a sair; ele so' sai nas 4 horas
    /// seguintes.
    pub hora_resumo: u8,
    /// O endereco do sistema como a equipe abre no navegador (`http://192.168.0.10:8530`), para o link dos avisos.
    /// Vazio = o aviso sai sem link.
    pub endereco: String,
    /// A revisao do gravado (0 = nunca foi gravado), que quem salva devolve.
    pub rev: i64,
}

/// A hora padrao do resumo da manha.
pub const HORA_RESUMO_PADRAO: u8 = 7;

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
            hora_resumo: HORA_RESUMO_PADRAO,
            endereco: String::new(),
            rev: 0,
        }
    }
}

/// O que a tela grava. `senha` ausente mantem a gravada; `""` apaga; outro texto troca.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// A hora do resumo da manha (0 a 23).
    pub hora_resumo: u8,
    /// O endereco do sistema para o link dos avisos (vazio = sem link).
    pub endereco: String,
    /// A revisao que a tela carregou (de `GET`). Se outra pessoa salvou no meio, a gravacao e' recusada (409).
    pub rev: i64,
}

debug_sem_segredo!(SalvaEmail { ligado, servidor, porta, seguranca, usuario, remetente, nome_remetente, hora_resumo, endereco, rev ; senha });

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
            hora_resumo: c.hora_resumo,
            endereco: c.endereco,
            rev: c.rev,
        }
    }
}

/// O tipo de aviso por e-mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoAviso {
    /// Entradas novas na fila (agrupadas: no maximo um e-mail a cada 10 minutos).
    Lead,
    /// O resumo da manha: tarefas atrasadas, de hoje e a fila.
    Resumo,
}

codigos!(TipoAviso {
    Lead => "lead",
    Resumo => "resumo",
});

/// Onde um aviso esta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EstadoAviso {
    /// Esperando a vez (ou a proxima tentativa).
    Pendente,
    /// Reservado por uma rodada de envio.
    Enviando,
    /// O servidor aceitou.
    Enviado,
    /// Esgotou as tentativas.
    Falhou,
    /// Nao saiu de proposito (nada a dizer, fora da janela, destinatario sem e-mail ou desligado).
    Cancelado,
}

codigos!(EstadoAviso {
    Pendente => "pendente",
    Enviando => "enviando",
    Enviado => "enviado",
    Falhou => "falhou",
    Cancelado => "cancelado",
});

/// Os avisos por e-mail de quem esta logado.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct PreferenciaAvisos {
    /// Recebe o aviso de entradas novas na fila.
    pub lead: bool,
    /// Recebe o resumo da manha.
    pub resumo: bool,
    /// O perfil pode triar a fila (sem isso, o aviso de entradas nao se aplica).
    pub pode_lead: bool,
    /// O e-mail do cadastro (vazio = nenhum aviso sai).
    pub email: Option<String>,
    /// O servidor de e-mail esta ligado.
    pub servidor_ligado: bool,
    /// A hora do resumo da manha.
    pub hora_resumo: u8,
}

/// O que cada um grava nos proprios avisos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct SalvaPreferenciaAvisos {
    /// Aviso de entradas novas.
    pub lead: bool,
    /// Resumo da manha.
    pub resumo: bool,
}

/// Um aviso por e-mail, na lista do administrador (sem o texto: ele e' montado no envio e nao se guarda).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AvisoEmail {
    /// Id.
    pub id: i64,
    /// O tipo.
    pub tipo: TipoAviso,
    /// Para quem (nome do usuario).
    pub usuario: String,
    /// O estado.
    pub estado: EstadoAviso,
    /// Tentativas feitas.
    pub tentativas: i64,
    /// Criado (UTC).
    pub criado_em: String,
    /// A proxima tentativa (UTC), quando pendente.
    pub proxima_em: String,
    /// O codigo do ultimo resultado (`email.enviado`, `email.auth`...), vazio antes da primeira tentativa.
    pub codigo: String,
    /// O numero da ultima resposta de recusa do servidor.
    pub resposta: Option<u16>,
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
