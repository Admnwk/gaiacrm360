// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mescla de duas fichas da mesma pessoa, com desfazer.
//!
//! Primeiro o plano (campo a campo, o que fica de cada ficha, e o que passa de uma para a outra); depois a mescla,
//! que leva o plano visto (o hash): se as fichas mudaram no meio, nada e' feito.

use serde::{Deserialize, Serialize};

/// De qual ficha vem o valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Lado {
    /// Da ficha que fica.
    #[default]
    Ficou,
    /// Da ficha que sai.
    Saiu,
}

/// Um campo da ficha que a mescla escolhe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum CampoMescla {
    /// Nome.
    Nome,
    /// Fantasia ou apelido.
    Fantasia,
    /// CPF ou CNPJ.
    Documento,
    /// Nascimento ou fundacao.
    Nascimento,
    /// Estagio.
    Estagio,
    /// Origem.
    Origem,
    /// Responsavel.
    Responsavel,
    /// Observacao.
    Observacao,
}

impl CampoMescla {
    /// Todos, na ordem da tela.
    pub const TODOS: [CampoMescla; 8] = [
        CampoMescla::Nome,
        CampoMescla::Fantasia,
        CampoMescla::Documento,
        CampoMescla::Nascimento,
        CampoMescla::Estagio,
        CampoMescla::Origem,
        CampoMescla::Responsavel,
        CampoMescla::Observacao,
    ];

    /// O codigo usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            CampoMescla::Nome => "nome",
            CampoMescla::Fantasia => "fantasia",
            CampoMescla::Documento => "documento",
            CampoMescla::Nascimento => "nascimento",
            CampoMescla::Estagio => "estagio",
            CampoMescla::Origem => "origem",
            CampoMescla::Responsavel => "responsavel",
            CampoMescla::Observacao => "observacao",
        }
    }
}

/// O valor de um campo nas duas fichas e a escolha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ValorMescla {
    /// O campo.
    pub campo: CampoMescla,
    /// O valor na ficha que fica (o responsavel, pelo nome).
    pub ficou: String,
    /// O valor na ficha que sai.
    pub saiu: String,
    /// O que fica (o sugerido, ou o pedido).
    pub escolha: Lado,
}

/// O plano da mescla.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PlanoMescla {
    /// A ficha que fica.
    pub ficou_id: i64,
    /// O nome dela.
    pub ficou_nome: String,
    /// A ficha que sai (excluida, aponta para a que fica).
    pub saiu_id: i64,
    /// O nome dela.
    pub saiu_nome: String,
    /// Os campos que diferem (os iguais nao aparecem).
    pub campos: Vec<ValorMescla>,
    /// Contatos que passam (os iguais ficam de fora).
    pub contatos: i64,
    /// Enderecos que passam.
    pub enderecos: i64,
    /// Etiquetas que a ficha que fica ganha.
    pub etiquetas: i64,
    /// Vinculos que passam.
    pub vinculos: i64,
    /// Negocios que passam.
    pub negocios: i64,
    /// Tarefas que passam.
    pub tarefas: i64,
    /// Entradas que passam.
    pub entradas: i64,
    /// Anexos que passam (o mesmo arquivo nas duas fichas fica na que sai).
    pub anexos: i64,
    /// Valores de campo customizado que passam (so' onde a que fica nao tem valor; o da que sai fica nela).
    pub campos_extras: i64,
    /// Eventos da linha do tempo da que sai (aparecem na da que fica).
    pub eventos: i64,
    /// Por que nao da' para mesclar (`mescla.documentos_diferentes`, `mescla.tipos_diferentes`); vazio = da'.
    pub bloqueio: Option<String>,
    /// O que a tela viu: vai junto na mescla.
    pub hash: String,
}

/// Uma escolha de campo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Escolha {
    /// O campo.
    pub campo: CampoMescla,
    /// De qual ficha.
    pub lado: Lado,
}

/// O pedido de plano (ou de mescla, com as escolhas e o hash do plano visto).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct PedidoMescla {
    /// A ficha que fica.
    pub ficou_id: i64,
    /// A ficha que sai.
    pub saiu_id: i64,
    /// As escolhas (o campo sem escolha fica com o sugerido).
    pub escolhas: Vec<Escolha>,
    /// O hash do plano que a tela mostrou (so' na mescla).
    pub hash: String,
}

/// Uma mescla feita.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Mescla {
    /// Id.
    pub id: i64,
    /// A ficha que ficou.
    pub ficou_id: i64,
    /// A que saiu.
    pub saiu_id: i64,
    /// O nome da que saiu.
    pub saiu_nome: String,
    /// Quando (UTC).
    pub feita_em: String,
    /// Quem mesclou.
    pub feita_por: String,
    /// Quando foi desfeita (UTC).
    pub desfeita_em: Option<String>,
    /// Revisao.
    pub rev: i64,
}

/// O resultado de desfazer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MesclaDesfeita {
    /// A ficha que volta.
    pub saiu_id: i64,
    /// Campos da ficha que ficou que mudaram depois da mescla e por isso ficaram como estao.
    pub campos_mantidos: Vec<CampoMescla>,
    /// Quantas linhas que vieram na mescla (contatos, enderecos, vinculos, anexos, campos) nao voltaram: foram tiradas da
    /// ficha que ficou, ou nao da' para saber se ainda sao as mesmas.
    #[serde(default)]
    pub faltaram: i64,
}
