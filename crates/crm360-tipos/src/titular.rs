// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Direitos do titular (LGPD arts. 18 e 19): o pedido com prazo, a exportacao de tudo o que o sistema tem da pessoa e
//! a eliminacao, que aqui e' anonimizar a ficha (o que a lei manda guardar fica, sem identificar a pessoa).

use serde::{Deserialize, Serialize};

/// O que o titular pediu (LGPD art. 18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoPedido {
    /// I - confirmar se o sistema tem dado dela.
    Confirmacao,
    /// II - acesso aos dados.
    #[default]
    Acesso,
    /// III - corrigir dado incompleto, inexato ou desatualizado.
    Correcao,
    /// IV e VI - eliminar (aqui: anonimizar a ficha).
    Eliminacao,
    /// V - portabilidade (os dados em arquivo estruturado).
    Portabilidade,
    /// VII e VIII - com quem o dado e' compartilhado e o que acontece se nao consentir.
    Informacao,
    /// IX - revogar o consentimento.
    Revogacao,
    /// Par. 2 - opor-se a um tratamento.
    Oposicao,
}

codigos!(TipoPedido {
    Confirmacao => "confirmacao",
    Acesso => "acesso",
    Correcao => "correcao",
    Eliminacao => "eliminacao",
    Portabilidade => "portabilidade",
    Informacao => "informacao",
    Revogacao => "revogacao",
    Oposicao => "oposicao",
});

/// Por onde o pedido chegou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum CanalPedido {
    /// Em pessoa.
    Presencial,
    /// Por telefone.
    Telefone,
    /// Por e-mail.
    #[default]
    Email,
    /// Por WhatsApp.
    Whatsapp,
    /// Por carta.
    Carta,
}

codigos!(CanalPedido {
    Presencial => "presencial",
    Telefone => "telefone",
    Email => "email",
    Whatsapp => "whatsapp",
    Carta => "carta",
});

/// Em que pe' esta o pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EstadoPedido {
    /// Esperando resposta.
    #[default]
    Aberto,
    /// Respondido.
    Atendido,
    /// Recusado, com o motivo.
    Recusado,
}

codigos!(EstadoPedido {
    Aberto => "aberto",
    Atendido => "atendido",
    Recusado => "recusado",
});

/// Por que o pedido foi recusado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MotivoRecusa {
    /// Nao deu para confirmar que quem pediu e' a pessoa.
    #[default]
    Identidade,
    /// Quem pediu nao e' a pessoa da ficha nem a representa.
    NaoETitular,
    /// A lei manda guardar o dado (art. 16 I).
    RetencaoLegal,
    /// Outro motivo, explicado a pessoa fora do sistema.
    Outro,
}

codigos!(MotivoRecusa {
    Identidade => "identidade",
    NaoETitular => "nao_e_titular",
    RetencaoLegal => "retencao_legal",
    Outro => "outro",
});

/// Um pedido do titular.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Pedido {
    /// Id.
    pub id: i64,
    /// A ficha.
    pub pessoa_id: i64,
    /// O nome da ficha (o marcador de anonimizada, depois da eliminacao).
    pub pessoa_nome: String,
    /// A ficha ainda abre (nao foi excluida, mesclada noutra nem anonimizada).
    pub ficha_aberta: bool,
    /// O que pediu.
    pub tipo: TipoPedido,
    /// Por onde chegou.
    pub canal: CanalPedido,
    /// O dia em que chegou (AAAA-MM-DD, no fuso da organizacao).
    pub recebido_em: String,
    /// O ultimo dia para responder (AAAA-MM-DD).
    pub prazo: String,
    /// Dias ate' o prazo, a partir de hoje (0 = vence hoje; negativo = atrasado). So' no aberto.
    pub dias_restantes: Option<i64>,
    /// Estado.
    pub estado: EstadoPedido,
    /// Por que foi recusado.
    pub motivo_recusa: Option<MotivoRecusa>,
    /// Quando foi respondido (UTC).
    pub resolvido_em: Option<String>,
    /// Quem respondeu.
    pub resolvido_por: String,
    /// Quando foi registrado (UTC).
    pub criado_em: String,
    /// Quem registrou.
    pub criado_por: String,
    /// Revisao.
    pub rev: i64,
}

/// Pedido novo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovoPedido {
    /// O que pediu.
    pub tipo: TipoPedido,
    /// Por onde chegou.
    pub canal: CanalPedido,
    /// O dia em que chegou (AAAA-MM-DD); vazio = hoje. O prazo conta dele.
    pub recebido_em: String,
}

/// Atender ou recusar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum AcaoPedido {
    /// Atendido (a eliminacao so' se atende anonimizando).
    #[default]
    Atender,
    /// Recusado, com o motivo.
    Recusar,
}

/// A resposta de um pedido.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct RespostaPedido {
    /// Atender ou recusar.
    pub acao: AcaoPedido,
    /// No recusar: por que.
    pub motivo: Option<MotivoRecusa>,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// O filtro dos pedidos.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaPedidos {
    /// Estado; vazio = abertos.
    pub estado: Option<EstadoPedido>,
}

/// O formato pedido na exportacao.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaExportacao {
    /// `json` (vazio) ou `csv`.
    pub formato: Option<FormatoExportacao>,
    /// Os envios em duvida (de `GET /pessoas/{id}/envios-em-duvida`) que quem atende confirmou serem da pessoa: os ids,
    /// separados por virgula. Sem isso, ficam de fora.
    pub envios: Option<String>,
}

/// Um envio sem ficha com o telefone ou o e-mail da pessoa, mas com outro nome ou outro documento: pode ser dela ou de quem divide o contato
/// com ela (a casa, a empresa). So' quem atende o pedido sabe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EnvioEmDuvida {
    /// O id do envio.
    pub id: i64,
    /// O nome de quem mandou.
    pub nome: String,
    /// Quando chegou (UTC).
    pub recebida_em: String,
    /// O canal por onde chegou.
    pub origem_nome: String,
    /// Veio com um documento que nao e' o da ficha (de outra pessoa, ou o CNPJ dela).
    #[serde(default)]
    pub outro_documento: bool,
}

/// Abrir a ficha de quem so' mandou um envio, para registrar o pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct PedidoDoEnvio {
    /// Abrir mesmo havendo ficha com o mesmo documento, telefone ou e-mail (e' outra pessoa, que divide o contato).
    pub ignorar_parecidas: bool,
}

/// A ficha por onde o pedido se atende.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FichaDoEnvio {
    /// A ficha.
    pub pessoa_id: i64,
}

/// Por quanto tempo guardar o envio descartado, que nunca virou ficha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GuardaDeEnvios {
    /// Dias depois do descarte ate' apagar o que identifica a pessoa, de 1 a 3650; 0 = guardar sempre (o padrao).
    pub dias: i64,
    /// A revisao que a tela carregou (de `GET`). Se outra pessoa salvou no meio, a gravacao e' recusada (409).
    pub rev: i64,
}

/// Os pedidos de agora: os abertos (do prazo mais curto ao mais longo) e as contas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Pedidos {
    /// Os pedidos do estado pedido.
    pub itens: Vec<Pedido>,
    /// Quantos abertos.
    pub abertos: i64,
    /// Quantos abertos com o prazo vencido.
    pub atrasados: i64,
    /// Quantos dias a organizacao tem para responder. Nulo = o gravado nao se le: a lista continua servindo, e salvar
    /// o prazo de novo conserta.
    pub prazo_dias: Option<i64>,
    /// A revisao do prazo, que quem muda o prazo devolve.
    pub prazo_rev: i64,
    /// Quantos pedidos ha' no estado pedido; `itens` traz os 200 primeiros.
    pub total: i64,
}

/// O prazo para responder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrazoTitular {
    /// Dias corridos, de 1 a 30. A lei diz 15 (art. 19 II); 30 so' para agente de pequeno porte (Res. CD/ANPD
    /// 2/2022 art. 14).
    pub dias: i64,
    /// A revisao que a tela carregou (de `GET`). Se outra pessoa salvou no meio, a gravacao e' recusada (409).
    pub rev: i64,
}

impl Default for PrazoTitular {
    fn default() -> Self {
        Self { dias: 15, rev: 0 }
    }
}

/// Uma ficha da pessoa (ela e as mescladas com ela).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FichaDoTitular {
    /// Id.
    pub id: i64,
    /// Nome.
    pub nome: String,
    /// Excluida ou mesclada noutra.
    pub excluida: bool,
    /// Ja' anonimizada.
    pub anonimizada: bool,
}

/// O que a anonimizacao vai fazer, antes de fazer: o que some, o que fica sem identificar a pessoa e o que fica
/// guardado (e por que, art. 16).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PreviaAnonimizacao {
    /// As fichas da pessoa: a pedida e as mescladas com ela, nos dois sentidos.
    pub fichas: Vec<FichaDoTitular>,
    /// Contatos que somem.
    pub contatos: i64,
    /// Enderecos que somem.
    pub enderecos: i64,
    /// Etiquetas que somem.
    pub etiquetas: i64,
    /// Vinculos com empresas (ou pessoas, na empresa) que somem.
    pub vinculos: i64,
    /// Eventos da linha do tempo que perdem o conteudo (o fato e a data ficam).
    pub eventos: i64,
    /// Negocios ganhos ou perdidos: ficam (valor, datas, etapa), com o titulo apagado.
    pub negocios_fechados: i64,
    /// Negocios em andamento: saem do funil.
    pub negocios_abertos: i64,
    /// Tarefas feitas: ficam, sem titulo nem resultado.
    pub tarefas_feitas: i64,
    /// Tarefas abertas: saem da agenda.
    pub tarefas_abertas: i64,
    /// Envios do formulario ou de outro sistema que perdem o conteudo (os novos saem da fila).
    pub entradas: i64,
    /// Envios com o contato da pessoa e outro nome: ficam como estao, salvo os que a confirmacao trouxer em `envios`.
    #[serde(default)]
    pub envios_em_duvida: Vec<EnvioEmDuvida>,
    /// Mesclas que perdem o registro e deixam de se desfazer.
    pub mesclas: i64,
    /// Anexos da ficha que somem (o arquivo e o nome; o fato fica na linha do tempo).
    pub anexos: i64,
    /// Valores de campo customizado que somem.
    pub campos_extras: i64,
    /// Registros de consentimento: ficam, sem dado pessoal (a prova do que a pessoa aceitou).
    pub consentimentos: i64,
    /// Pedidos do titular: ficam (a prova de que o pedido foi atendido).
    pub pedidos: i64,
    /// Impressoes (documento e contatos) que entram na lista de supressao.
    pub impressoes: i64,
    /// Por que nao da' para anonimizar agora (codigo do catalogo), ou vazio.
    pub bloqueio: Option<String>,
    /// Impressao do que foi mostrado: se a ficha mudar antes da confirmacao, nada e' feito.
    pub hash: String,
}

/// A confirmacao da anonimizacao.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct PedidoAnonimizacao {
    /// O pedido de eliminacao (aberto) que esta sendo atendido.
    pub pedido_id: i64,
    /// O `hash` da previa que a pessoa viu.
    pub hash: String,
    /// Dos `envios_em_duvida` da previa, os que quem atende confirmou serem da pessoa.
    pub envios: Vec<i64>,
}

/// O que a anonimizacao fez.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Anonimizacao {
    /// As fichas anonimizadas.
    pub fichas: Vec<i64>,
    /// Quando (UTC).
    pub em: String,
}

/// O formato da exportacao.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum FormatoExportacao {
    /// JSON por tabela: completo, para outro sistema ler (portabilidade).
    #[default]
    Json,
    /// Planilha (`;`, UTF-8 com BOM): uma linha por campo, para a pessoa ler.
    Csv,
}

codigos!(FormatoExportacao {
    Json => "json",
    Csv => "csv",
});
