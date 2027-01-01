// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tarefas e a tela "Hoje".
//!
//! O dia e a hora da tarefa sao do fuso da organizacao: o dia de uma tarefa nao e' um instante (uma tarefa "para
//! sexta" vale a sexta inteira), e a hora e' opcional (sem hora = o dia todo).

use serde::{Deserialize, Serialize};

/// O que a tarefa e'.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoTarefa {
    /// Telefonar.
    #[default]
    Ligacao,
    /// Conversar pelo WhatsApp.
    Whatsapp,
    /// Escrever um e-mail.
    Email,
    /// Reuniao (presencial ou por video).
    Reuniao,
    /// Visitar.
    Visita,
    /// Qualquer outra coisa (preparar proposta, conferir pagamento).
    Outra,
}

impl TipoTarefa {
    /// Todos, na ordem da tela.
    pub const TODOS: [TipoTarefa; 6] = [
        TipoTarefa::Ligacao,
        TipoTarefa::Whatsapp,
        TipoTarefa::Email,
        TipoTarefa::Reuniao,
        TipoTarefa::Visita,
        TipoTarefa::Outra,
    ];

    /// O codigo gravado no banco e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            TipoTarefa::Ligacao => "ligacao",
            TipoTarefa::Whatsapp => "whatsapp",
            TipoTarefa::Email => "email",
            TipoTarefa::Reuniao => "reuniao",
            TipoTarefa::Visita => "visita",
            TipoTarefa::Outra => "outra",
        }
    }

    /// O inverso de [`TipoTarefa::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|t| t.codigo() == codigo)
    }

    /// Feita, e' uma conversa com a pessoa (conta como contato). "Outra" e' trabalho interno.
    pub fn e_conversa(self) -> bool {
        self != TipoTarefa::Outra
    }
}

/// Em que pe' esta a tarefa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EstadoTarefa {
    /// Por fazer.
    #[default]
    Aberta,
    /// Feita.
    Feita,
}

impl EstadoTarefa {
    /// O codigo gravado no banco e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            EstadoTarefa::Aberta => "aberta",
            EstadoTarefa::Feita => "feita",
        }
    }

    /// O inverso de [`EstadoTarefa::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        [EstadoTarefa::Aberta, EstadoTarefa::Feita]
            .into_iter()
            .find(|e| e.codigo() == codigo)
    }
}

/// Uma tarefa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Tarefa {
    /// Id.
    pub id: i64,
    /// O que fazer.
    pub titulo: String,
    /// Tipo.
    pub tipo: TipoTarefa,
    /// O dia, `AAAA-MM-DD`, no fuso da organizacao.
    pub dia: String,
    /// A hora, `HH:MM`, no fuso da organizacao; vazia = o dia todo.
    pub hora: String,
    /// A pessoa; vazia = tarefa pessoal.
    pub pessoa_id: Option<i64>,
    /// O nome da pessoa.
    pub pessoa_nome: String,
    /// O negocio.
    pub negocio_id: Option<i64>,
    /// O titulo do negocio.
    pub negocio_titulo: String,
    /// O responsavel.
    pub responsavel_id: i64,
    /// O nome do responsavel.
    pub responsavel_nome: String,
    /// Aberta ou feita.
    pub estado: EstadoTarefa,
    /// O que aconteceu (escrito ao concluir).
    pub resultado: String,
    /// Quando foi feita (UTC).
    pub concluida_em: Option<String>,
    /// Aberta e ja' passou do dia (ou da hora, quando tem hora).
    pub atrasada: bool,
    /// Revisao.
    pub rev: i64,
    /// Criada em (UTC).
    pub criado_em: String,
    /// Quem criou.
    pub criado_por: Option<i64>,
    /// Dado de exemplo (ficticio): sai ao remover os exemplos.
    #[serde(default)]
    pub exemplo: bool,
}

/// Tarefa nova. Sem responsavel, e' de quem cria.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovaTarefa {
    /// O que fazer.
    pub titulo: String,
    /// Tipo.
    pub tipo: TipoTarefa,
    /// O dia, `AAAA-MM-DD`.
    pub dia: String,
    /// A hora, `HH:MM`, ou vazia.
    pub hora: String,
    /// A pessoa.
    pub pessoa_id: Option<i64>,
    /// O negocio (a pessoa vem dele).
    pub negocio_id: Option<i64>,
    /// O responsavel.
    pub responsavel_id: Option<i64>,
    /// Um texto novo a cada pedido (ate' 64 caracteres). Repetir o pedido com o mesmo texto, porque a resposta se
    /// perdeu, devolve o que ja' foi feito em vez de fazer de novo. Vazio = sem essa protecao.
    pub chave_pedido: String,
}

/// Mudanca de titulo, tipo, dia, hora e responsavel.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct AlteraTarefa {
    /// A revisao que a tela carregou.
    pub rev: i64,
    /// O que fazer.
    pub titulo: String,
    /// Tipo.
    pub tipo: TipoTarefa,
    /// O dia, `AAAA-MM-DD`.
    pub dia: String,
    /// A hora, `HH:MM`, ou vazia.
    pub hora: String,
    /// O responsavel.
    pub responsavel_id: i64,
}

/// Concluir, com o que aconteceu (opcional).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Concluir {
    /// A revisao que a tela carregou.
    pub rev: i64,
    /// O que aconteceu.
    pub resultado: String,
}

/// Uma tarefa de um lote, na revisao que a tela carregou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ItemLote {
    /// Id.
    pub id: i64,
    /// Revisao.
    pub rev: i64,
}

/// Levar tarefas abertas para outro dia (a hora de cada uma fica). Tudo ou nada.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Reprogramar {
    /// As tarefas.
    pub itens: Vec<ItemLote>,
    /// O dia novo, `AAAA-MM-DD`, de hoje em diante.
    pub dia: String,
}

/// O resultado de um lote: as revisoes novas.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Lote {
    /// Cada tarefa com a revisao nova.
    pub itens: Vec<ItemLote>,
}

/// Um bloco da tela "Hoje": o total e os primeiros itens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Bloco<T> {
    /// Quantos sao ao todo.
    pub total: i64,
    /// Os primeiros.
    pub itens: Vec<T>,
}

impl<T> Default for Bloco<T> {
    fn default() -> Self {
        Self {
            total: 0,
            itens: Vec::new(),
        }
    }
}

/// Um negocio na tela "Hoje".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NegocioDoDia {
    /// Id.
    pub id: i64,
    /// Titulo.
    pub titulo: String,
    /// A pessoa.
    pub pessoa_id: i64,
    /// O nome da pessoa.
    pub pessoa_nome: String,
    /// A etapa.
    pub etapa_nome: String,
    /// Valor, em centavos.
    pub valor_centavos: i64,
    /// Dias na etapa.
    pub dias_na_etapa: i64,
    /// Rev.
    pub rev: i64,
    /// Dado de exemplo (ficticio): a tela mostra o selo.
    #[serde(default)]
    pub exemplo: bool,
}

/// Uma pessoa na tela "Hoje".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PessoaDoDia {
    /// Id.
    pub id: i64,
    /// Nome.
    pub nome: String,
    /// Origem.
    pub origem: String,
    /// Cadastrada em (UTC).
    pub criado_em: String,
    /// Dado de exemplo (ficticio): a tela mostra o selo.
    #[serde(default)]
    pub exemplo: bool,
}

/// A tela "Hoje".
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Hoje {
    /// O dia de hoje no fuso da organizacao, `AAAA-MM-DD`.
    pub dia: String,
    /// Abertas de dias que ja' passaram, da mais antiga.
    pub atrasadas: Bloco<Tarefa>,
    /// Abertas de hoje, pela hora (as do dia todo no fim).
    pub para_hoje: Bloco<Tarefa>,
    /// Abertas dos proximos 7 dias.
    pub proximas: Bloco<Tarefa>,
    /// Feitas hoje (para desfazer).
    pub feitas_hoje: Bloco<Tarefa>,
    /// Negocios abertos ha' mais dias na etapa que o limite dela.
    pub negocios_parados: Bloco<NegocioDoDia>,
    /// Negocios abertos sem tarefa aberta.
    pub negocios_sem_tarefa: Bloco<NegocioDoDia>,
    /// Interessados cadastrados nos ultimos 7 dias, sem tarefa aberta.
    pub interessados_novos: Bloco<PessoaDoDia>,
}

/// O filtro da tela "Hoje".
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaHoje {
    /// So' deste responsavel; vazio = de todos.
    pub responsavel_id: Option<i64>,
}

/// O que o menu mostra: as tarefas abertas do usuario que ja' venceram ou vencem hoje.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Contagem {
    /// De dias que ja' passaram.
    pub atrasadas: i64,
    /// De hoje.
    pub hoje: i64,
    /// O fuso da organizacao, em minutos: a tela aberta passa a ele quando alguem o muda.
    #[serde(default)]
    pub fuso_minutos: Option<i32>,
}
