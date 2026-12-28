// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Acao em lote sobre a lista de pessoas: a selecao e' o filtro da lista (com o segmento), nunca uma lista de ids.

use serde::{Deserialize, Serialize};

use crate::pessoa::BuscaPessoas;
use crate::tarefa::TipoTarefa;

/// O que o lote faz em cada pessoa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoAcaoLote {
    /// Poe a etiqueta (`etiqueta`).
    #[default]
    EtiquetaPor,
    /// Tira a etiqueta (`etiqueta`).
    EtiquetaTirar,
    /// Troca o responsavel (`responsavel_id`; sem ele, tira o responsavel).
    Responsavel,
    /// Agenda uma tarefa para cada pessoa (`titulo`, `tipo_tarefa`, `dia`, `hora`, `responsavel_id`; sem
    /// responsavel, quem pede).
    Tarefa,
}

codigos!(TipoAcaoLote {
    EtiquetaPor => "etiqueta_por",
    EtiquetaTirar => "etiqueta_tirar",
    Responsavel => "responsavel",
    Tarefa => "tarefa",
});

/// A acao. Estrutura plana: o campo que a acao nao usa tem de vir vazio (`lote.acao_invalida`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct AcaoLote {
    /// O que fazer.
    pub acao: TipoAcaoLote,
    /// A etiqueta (por e tirar).
    pub etiqueta: String,
    /// O responsavel (da ficha ou da tarefa).
    pub responsavel_id: Option<i64>,
    /// O titulo da tarefa.
    pub titulo: String,
    /// O tipo da tarefa.
    pub tipo_tarefa: Option<TipoTarefa>,
    /// O dia da tarefa, `AAAA-MM-DD`.
    pub dia: String,
    /// A hora da tarefa, `HH:MM`, ou vazia.
    pub hora: String,
}

/// O pedido: a selecao (o filtro da lista; cursor, limite e colunas nao contam), a acao e a contagem que a previa
/// mostrou.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct PedidoLote {
    /// A selecao.
    pub busca: BuscaPessoas,
    /// O que fazer.
    pub acao: AcaoLote,
    /// Quantas pessoas a previa mostrou. Se a selecao mudou ate' o clique, nada muda (`lote.mudou`).
    pub total: i64,
    /// Um texto novo a cada pedido (ate' 64 caracteres). Repetir o pedido com o mesmo texto, porque a resposta se
    /// perdeu, devolve o que ja' foi feito em vez de fazer de novo. Vazio = sem essa protecao.
    pub chave_pedido: String,
}

/// A previa: quantas pessoas a selecao pega agora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PreviaLote {
    /// Quantas pessoas.
    pub total: i64,
    /// O maximo de um lote: acima dele, estreite o filtro.
    pub teto: i64,
}

/// O lote aplicado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoteFeito {
    /// O id do lote (o evento da trilha; cada evento das pessoas leva `lote_id`).
    pub lote_id: i64,
    /// Quantas pessoas a selecao pegou.
    pub total: i64,
    /// Em quantas algo mudou.
    pub alterados: i64,
    /// Quantas ja' estavam assim (nada gravado nelas).
    pub sem_mudanca: i64,
}
