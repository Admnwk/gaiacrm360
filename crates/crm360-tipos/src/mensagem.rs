// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mensagem pelo WhatsApp: os modelos de texto e o link `wa.me` que abre a conversa ja' escrita.
//!
//! O sistema nao envia nada: monta o link, quem atende confere o texto e envia do proprio WhatsApp.

use serde::{Deserialize, Serialize};

/// Um modelo de mensagem.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Modelo {
    /// O id.
    pub id: i64,
    /// O nome, unico sem diferenciar acento nem maiuscula.
    pub nome: String,
    /// A finalidade do uso (a base legal decide se pede consentimento).
    pub finalidade_id: i64,
    /// O nome da finalidade.
    pub finalidade_nome: String,
    /// O texto, com as variaveis entre `{{` e `}}`.
    pub corpo: String,
    /// `false` = nao aparece para quem envia.
    pub ativo: bool,
    /// `false` = a finalidade esta desativada: o modelo nao se usa ate' ela voltar.
    pub finalidade_ativa: bool,
    /// A versao, para a alteracao conferir que ninguem mudou no meio.
    pub rev: i64,
}

/// Uma variavel que o modelo pode usar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Variavel {
    /// O nome, como vai no texto: `primeiro_nome` vira `{{primeiro_nome}}`.
    pub chave: String,
    /// O que entra no lugar.
    pub descricao: String,
}

/// Os modelos e o que a tela precisa para editar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Modelos {
    /// Pelo nome. Quem nao gere os modelos ve so' os ativos.
    pub itens: Vec<Modelo>,
    /// As variaveis aceitas (a lista e' fechada).
    pub variaveis: Vec<Variavel>,
    /// O maior texto, em caracteres.
    pub corpo_max: i64,
}

/// Um modelo novo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovoModelo {
    /// O nome.
    pub nome: String,
    /// A finalidade.
    pub finalidade_id: i64,
    /// O texto.
    pub corpo: String,
}

/// A alteracao de um modelo (o modelo inteiro).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct AlteraModelo {
    /// O nome.
    pub nome: String,
    /// A finalidade.
    pub finalidade_id: i64,
    /// O texto.
    pub corpo: String,
    /// Ativo.
    pub ativo: bool,
    /// A versao lida.
    pub rev: i64,
}

/// Um numero da ficha que abre conversa no WhatsApp.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Numero {
    /// O id do contato.
    pub contato_id: i64,
    /// O numero como esta na ficha.
    pub valor: String,
    /// A etiqueta do contato.
    pub rotulo: String,
    /// `true` = o contato e' do tipo WhatsApp; `false` = celular do tipo telefone.
    pub whatsapp: bool,
}

/// Um modelo, do ponto de vista de uma ficha.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ModeloDaFicha {
    /// O id.
    pub id: i64,
    /// O nome.
    pub nome: String,
    /// O nome da finalidade.
    pub finalidade_nome: String,
    /// Vazio = pode usar; senao, o codigo do motivo (sem consentimento, variavel vazia...).
    pub bloqueio: String,
    /// O motivo, para ler.
    pub motivo: String,
}

/// O que a tela de WhatsApp da ficha mostra antes de abrir a conversa.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Previa {
    /// Os numeros, o principal primeiro. Vazio = a ficha nao tem para onde mandar.
    pub numeros: Vec<Numero>,
    /// Os modelos ativos, cada um com o bloqueio para esta ficha.
    pub modelos: Vec<ModeloDaFicha>,
    /// O modelo escolhido (o pedido, ou nenhum).
    pub modelo_id: Option<i64>,
    /// O texto do modelo escolhido, ja' com as variaveis trocadas. Vazio sem modelo ou com modelo bloqueado.
    pub texto: String,
    /// O maior texto, em caracteres.
    pub texto_max: i64,
}

/// O pedido de abrir a conversa.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct AbrirConversa {
    /// O contato da ficha (um dos `numeros` da previa).
    pub contato_id: i64,
    /// O modelo usado; sem modelo, a mensagem e' de atendimento.
    pub modelo_id: Option<i64>,
    /// O texto como ficou depois de conferido (pode ter sido editado).
    pub texto: String,
}

/// A conversa aberta: o link e o registro na linha do tempo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ConversaAberta {
    /// O link `https://wa.me/...` com o texto.
    pub url: String,
    /// O evento `mensagem.aberta`, para depois marcar como enviada.
    pub evento_id: i64,
}

/// Qual modelo trazer na previa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaPrevia {
    /// O modelo escolhido (sem ele, a previa vem sem texto).
    pub modelo: Option<i64>,
}
