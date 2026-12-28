// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A fila de entrada: o que chega pelo formulario do site ou por outro sistema antes de virar ficha.
//!
//! Um envio nao e' uma pessoa. Tudo o que chega fica na fila ate' alguem decidir: aceitar (cria a ficha), juntar a
//! uma ficha que ja' existe ou descartar com motivo.

use serde::{Deserialize, Serialize};

use crate::pessoa::Parecida;

/// Por onde a entrada chega.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoOrigem {
    /// Formulario publico (pagina servida por este sistema).
    #[default]
    Formulario,
    /// Outro sistema manda o envio assinado (padrao Standard Webhooks).
    Webhook,
}

impl TipoOrigem {
    /// O codigo gravado no banco e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            TipoOrigem::Formulario => "formulario",
            TipoOrigem::Webhook => "webhook",
        }
    }

    /// O inverso de [`TipoOrigem::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        [TipoOrigem::Formulario, TipoOrigem::Webhook]
            .into_iter()
            .find(|t| t.codigo() == codigo)
    }
}

/// Em que pe' esta a entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EstadoEntrada {
    /// Esperando decisao.
    #[default]
    Nova,
    /// Virou ficha nova.
    Aceita,
    /// Foi juntada a uma ficha que ja' existia.
    Juntada,
    /// Descartada (com motivo); pode ser reaberta.
    Descartada,
}

impl EstadoEntrada {
    /// Todos.
    pub const TODOS: [EstadoEntrada; 4] = [
        EstadoEntrada::Nova,
        EstadoEntrada::Aceita,
        EstadoEntrada::Juntada,
        EstadoEntrada::Descartada,
    ];

    /// O codigo gravado no banco e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            EstadoEntrada::Nova => "nova",
            EstadoEntrada::Aceita => "aceita",
            EstadoEntrada::Juntada => "juntada",
            EstadoEntrada::Descartada => "descartada",
        }
    }

    /// O inverso de [`EstadoEntrada::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|e| e.codigo() == codigo)
    }
}

/// Por que se descartou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MotivoDescarte {
    /// Propaganda ou robo.
    #[default]
    Spam,
    /// Envio de teste.
    Teste,
    /// A mesma pessoa mandou de novo.
    Repetida,
    /// Nao e' publico do negocio.
    ForaDoPerfil,
    /// Outro motivo (pede texto).
    Outro,
}

impl MotivoDescarte {
    /// Todos, na ordem da tela.
    pub const TODOS: [MotivoDescarte; 5] = [
        MotivoDescarte::Spam,
        MotivoDescarte::Teste,
        MotivoDescarte::Repetida,
        MotivoDescarte::ForaDoPerfil,
        MotivoDescarte::Outro,
    ];

    /// O codigo gravado no banco e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            MotivoDescarte::Spam => "spam",
            MotivoDescarte::Teste => "teste",
            MotivoDescarte::Repetida => "repetida",
            MotivoDescarte::ForaDoPerfil => "fora_do_perfil",
            MotivoDescarte::Outro => "outro",
        }
    }

    /// O inverso de [`MotivoDescarte::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|m| m.codigo() == codigo)
    }
}

/// Um canal de entrada (um formulario, uma integracao).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Origem {
    /// Id.
    pub id: i64,
    /// Formulario ou webhook.
    pub tipo: TipoOrigem,
    /// Nome para a equipe ("Site", "Loja virtual").
    pub nome: String,
    /// A chave publica do endereco de envio. Nao e' segredo: so' separa um canal do outro.
    pub chave: String,
    /// Recebendo. Nasce desligado.
    pub ativo: bool,
    /// Pede o consentimento de marketing (a caixa com o texto vigente da finalidade Marketing).
    pub pede_marketing: bool,
    /// Ate' quando o segredo anterior ainda vale (UTC), depois de girar; vazio = so' o atual.
    pub segredo_anterior_ate: Option<String>,
    /// Formulario: os sites que podem mostra-lo dentro da pagina deles (`https://www.exemplo.com.br`); vazio = so'
    /// o link direto.
    pub sites: Vec<String>,
    /// Entradas novas esperando decisao.
    pub novas: i64,
    /// Revisao.
    pub rev: i64,
    /// Quando foi criada (UTC).
    pub criado_em: String,
}

/// Canal novo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovaOrigem {
    /// Formulario ou webhook.
    pub tipo: TipoOrigem,
    /// Nome.
    pub nome: String,
    /// Pede o consentimento de marketing.
    pub pede_marketing: bool,
    /// Formulario: os sites que podem mostra-lo dentro da pagina deles.
    pub sites: Vec<String>,
}

/// Mudanca de um canal.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct AlteraOrigem {
    /// Nome.
    pub nome: String,
    /// Recebendo.
    pub ativo: bool,
    /// Pede o consentimento de marketing.
    pub pede_marketing: bool,
    /// Formulario: os sites que podem mostra-lo dentro da pagina deles.
    pub sites: Vec<String>,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// O resultado do botao Testar de um canal: o mesmo caminho de um envio de verdade, sem gravar nada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TesteCanal {
    /// `true` = um envio agora entraria.
    pub ok: bool,
    /// O codigo do catalogo que explica o resultado.
    pub codigo: String,
}

/// O canal criado e, no webhook, o segredo, mostrado esta vez so'.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrigemCriada {
    /// O canal.
    pub origem: Origem,
    /// O segredo de assinatura (`whsec_...`); vazio no formulario.
    pub segredo: String,
}

debug_sem_segredo!(OrigemCriada { origem ; segredo });

/// O segredo novo, depois de girar. O anterior vale ate' `anterior_ate`, para o outro sistema trocar sem perder envio.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SegredoGirado {
    /// O segredo novo, mostrado esta vez so'.
    pub segredo: String,
    /// Ate' quando o anterior ainda vale (UTC).
    pub anterior_ate: String,
    /// A revisao nova do canal.
    pub rev: i64,
}

debug_sem_segredo!(SegredoGirado { anterior_ate, rev ; segredo });

/// O que chega de fora (formulario ou outro sistema). Tudo texto: a conferencia e' do servidor.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Envio {
    /// Nome (obrigatorio).
    pub nome: String,
    /// CPF ou CNPJ (opcional).
    pub documento: String,
    /// Telefone ou celular, com DDD.
    pub telefone: String,
    /// E-mail.
    pub email: String,
    /// Empresa, quando a pessoa disse.
    pub empresa: String,
    /// O que a pessoa escreveu.
    pub mensagem: String,
    /// `utm_source`.
    pub utm_source: String,
    /// `utm_medium`.
    pub utm_medium: String,
    /// `utm_campaign`.
    pub utm_campaign: String,
    /// `utm_term`.
    pub utm_term: String,
    /// `utm_content`.
    pub utm_content: String,
    /// A pagina em que a pessoa estava.
    pub pagina: String,
    /// De onde a pessoa veio (o endereco que trouxe a pessoa a pagina).
    pub referencia: String,
    /// A pessoa marcou que aceita receber comunicacao de marketing.
    pub marketing: bool,
    /// O id do texto de marketing que a pessoa viu (o formulario manda; vazio = o vigente na chegada).
    pub termo_id: Option<i64>,
}

/// A resposta a quem enviou.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Recebida {
    /// O id da entrada.
    pub id: i64,
    /// `true` = este envio ja' tinha chegado (mesmo id); nada novo foi gravado.
    pub repetida: bool,
}

/// Os parametros de campanha (UTM) da entrada.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Campanha {
    /// `utm_source`.
    pub source: String,
    /// `utm_medium`.
    pub medium: String,
    /// `utm_campaign`.
    pub campaign: String,
    /// `utm_term`.
    pub term: String,
    /// `utm_content`.
    pub content: String,
}

/// Uma entrada da fila.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Entrada {
    /// Id.
    pub id: i64,
    /// O canal.
    pub origem_id: i64,
    /// O nome do canal.
    pub origem_nome: String,
    /// Quando chegou (UTC).
    pub recebida_em: String,
    /// Nome.
    pub nome: String,
    /// Documento sem mascara (vazio se nao veio).
    pub documento: String,
    /// Telefone como veio.
    pub telefone: String,
    /// E-mail como veio.
    pub email: String,
    /// Empresa.
    pub empresa: String,
    /// Mensagem.
    pub mensagem: String,
    /// Campanha.
    pub campanha: Campanha,
    /// Pagina.
    pub pagina: String,
    /// De onde veio.
    pub referencia: String,
    /// Aceitou marketing.
    pub marketing: bool,
    /// A versao do termo que a pessoa viu (0 = sem termo).
    pub versao_termo: i64,
    /// Codigos do catalogo dos campos que vieram mas nao servem (o envio entrou pelo resto).
    pub avisos: Vec<String>,
    /// Estado.
    pub estado: EstadoEntrada,
    /// A ficha criada ou a que recebeu a entrada.
    pub pessoa_id: Option<i64>,
    /// O nome dessa ficha.
    pub pessoa_nome: String,
    /// O negocio aberto junto, se abriu.
    pub negocio_id: Option<i64>,
    /// Motivo do descarte.
    pub motivo: Option<MotivoDescarte>,
    /// Texto do descarte ("outro").
    pub motivo_texto: String,
    /// Quando foi decidida (UTC).
    pub decidida_em: Option<String>,
    /// Quem decidiu.
    pub decidida_por: String,
    /// Fichas vivas com o mesmo documento, telefone ou e-mail (calculado agora, so' nas novas).
    pub parecidas: Vec<Parecida>,
    /// Outras entradas novas com o mesmo telefone ou e-mail (so' nas novas).
    pub repetidas: i64,
    /// Revisao.
    pub rev: i64,
}

/// O filtro da fila.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaEntradas {
    /// Estado; vazio = novas.
    pub estado: Option<EstadoEntrada>,
    /// O cursor devolvido pela pagina anterior.
    pub antes_de: Option<i64>,
    /// Quantos por pagina (1 a 100; 0 = 30).
    pub limite: i64,
}

/// Aceitar como ficha nova.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Aceitar {
    /// A revisao que a tela carregou.
    pub rev: i64,
    /// `true` = ja' viu as fichas parecidas e e' outra pessoa.
    pub ignorar_parecidas: bool,
    /// Abrir tambem um negocio na primeira etapa do primeiro funil.
    pub abrir_negocio: bool,
}

/// Juntar a uma ficha que ja' existe.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Juntar {
    /// A revisao que a tela carregou.
    pub rev: i64,
    /// A ficha.
    pub pessoa_id: i64,
    /// Abrir tambem um negocio para essa ficha.
    pub abrir_negocio: bool,
}

/// Descartar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Descartar {
    /// A revisao que a tela carregou.
    pub rev: i64,
    /// Motivo.
    pub motivo: MotivoDescarte,
    /// Texto (obrigatorio em "outro").
    pub texto: String,
}

/// Um item de lote: a entrada e a revisao que a tela carregou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ItemEntrada {
    /// Id.
    pub id: i64,
    /// Revisao.
    pub rev: i64,
}

/// Descartar varias de uma vez: todas ou nenhuma.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct DescartarLote {
    /// As entradas (1 a 200).
    pub itens: Vec<ItemEntrada>,
    /// Motivo.
    pub motivo: MotivoDescarte,
    /// Texto (obrigatorio em "outro").
    pub texto: String,
}

/// O resultado de uma decisao.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Decidida {
    /// A entrada.
    pub id: i64,
    /// A revisao nova da entrada.
    pub rev: i64,
    /// A ficha criada ou que recebeu a entrada.
    pub pessoa_id: Option<i64>,
    /// O negocio aberto junto.
    pub negocio_id: Option<i64>,
}

/// Quantas entradas esperam decisao.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContagemEntradas {
    /// Novas.
    pub novas: i64,
}
