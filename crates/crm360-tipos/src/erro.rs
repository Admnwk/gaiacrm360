// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O formato unico de erro da API: `{"erro": {"codigo", "mensagem", "id", "campos"}}`.

use serde::{Deserialize, Serialize};

/// O corpo de toda resposta de erro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Envelope {
    /// O erro.
    pub erro: CorpoErro,
}

/// O que deu errado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CorpoErro {
    /// Chave estavel do erro (`pessoa.cpf_invalido`), para programa decidir o que fazer.
    pub codigo: String,
    /// O texto para a pessoa ler, no idioma do servidor.
    pub mensagem: String,
    /// O identificador do pedido: o mesmo do cabecalho `x-request-id` e do registro do servidor.
    pub id: String,
    /// Os campos a corrigir, quando o erro e' de preenchimento.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub campos: Vec<ErroCampo>,
    /// As fichas que ja' existem com o mesmo telefone ou e-mail, quando o erro e' de duplicidade.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parecidas: Vec<crate::pessoa::Parecida>,
}

/// Um campo a corrigir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ErroCampo {
    /// O caminho do campo no pedido: `nome`, `contatos.1.valor`.
    pub campo: String,
    /// Chave estavel do problema.
    pub codigo: String,
    /// O texto para a pessoa ler.
    pub mensagem: String,
}
