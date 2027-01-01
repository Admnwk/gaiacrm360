// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Avisos para outro sistema (webhook de saida): o destino, as entregas e as tentativas.

use serde::{Deserialize, Serialize};

/// Destino novo. Nasce desligado.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovoDestino {
    /// Nome.
    pub nome: String,
    /// O endereco que recebe os avisos (`https://...`).
    pub url: String,
    /// Os tipos de evento assinados (ver `GET /saidas/eventos`).
    pub eventos: Vec<String>,
    /// O corpo leva nome, e-mail, telefone e titulos.
    pub com_contato: bool,
    /// O destino pode estar na rede interna (endereco privado, sem https).
    pub rede_interna: bool,
}

/// Mudanca de um destino.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct AlteraDestino {
    /// Nome.
    pub nome: String,
    /// O endereco que recebe os avisos.
    pub url: String,
    /// Os tipos de evento assinados.
    pub eventos: Vec<String>,
    /// O corpo leva nome, e-mail, telefone e titulos.
    pub com_contato: bool,
    /// O destino pode estar na rede interna.
    pub rede_interna: bool,
    /// Enviando.
    pub ativo: bool,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// Um destino.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Destino {
    /// Id.
    pub id: i64,
    /// Nome.
    pub nome: String,
    /// O endereco.
    pub url: String,
    /// Os tipos de evento assinados.
    pub eventos: Vec<String>,
    /// O corpo leva nome, e-mail, telefone e titulos.
    pub com_contato: bool,
    /// Pode estar na rede interna.
    pub rede_interna: bool,
    /// Enviando.
    pub ativo: bool,
    /// Por que foi desligado sozinho: `removido` (o outro sistema disse que o endereco nao existe mais) ou `falhas`
    /// (dias sem nenhuma entrega). `None` = ligado, ou desligado pelo administrador.
    pub desligado_motivo: Option<String>,
    /// Quando foi desligado (UTC).
    pub desligado_em: Option<String>,
    /// A ultima entrega aceita (UTC).
    pub ultimo_sucesso_em: Option<String>,
    /// Tentativas seguidas sem sucesso.
    pub falhas_seguidas: i64,
    /// Entregas esperando a vez.
    pub pendentes: i64,
    /// Entregas dos ultimos 30 dias que nao chegaram: falharam, foram canceladas ou esperam depois de uma falha.
    #[serde(default)]
    pub nao_entregues: i64,
    /// Ate' quando o segredo anterior ainda vale (UTC), depois de girar.
    pub segredo_anterior_ate: Option<String>,
    /// A revisao.
    pub rev: i64,
    /// Quando foi criado (UTC).
    pub criado_em: String,
}

/// O destino criado e o segredo de assinatura, mostrado esta vez so'.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DestinoCriado {
    /// O destino.
    pub destino: Destino,
    /// O segredo (`whsec_...`).
    pub segredo: String,
}

debug_sem_segredo!(DestinoCriado { destino ; segredo });

/// Quantas entregas voltaram para a fila.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Reenviadas {
    /// As entregas.
    pub entregas: u64,
}

/// Um tipo de evento que um destino pode assinar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EventoAssinavel {
    /// O codigo (`negocio.ganho`).
    pub tipo: String,
    /// O texto para a tela.
    pub texto: String,
}

/// Uma tentativa de entrega.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Tentativa {
    /// Id.
    pub id: i64,
    /// A entrega.
    pub entrega_id: i64,
    /// O tipo do evento (`teste` no botao Testar).
    pub tipo: String,
    /// O estado da entrega agora.
    pub estado: String,
    /// A tentativa (1 = a primeira).
    pub numero: i64,
    /// Quando (UTC).
    pub em: String,
    /// O numero que o outro sistema respondeu; `None` = sem resposta.
    pub resposta: Option<i64>,
    /// O codigo do catalogo do resultado.
    pub codigo: String,
    /// Quanto levou, em milissegundos.
    pub duracao_ms: i64,
}

/// O resultado do botao Testar: um aviso `teste` de verdade, assinado, uma tentativa so'.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TesteSaida {
    /// `true` = o outro sistema aceitou.
    pub ok: bool,
    /// O numero que o outro sistema respondeu; `None` = sem resposta.
    pub resposta: Option<i64>,
    /// O codigo do catalogo do resultado.
    pub codigo: String,
    /// Quanto levou, em milissegundos.
    pub duracao_ms: i64,
}
