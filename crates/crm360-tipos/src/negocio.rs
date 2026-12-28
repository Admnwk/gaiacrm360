// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Funil de vendas: funis, etapas, motivos de perda, negocios e o quadro.
//!
//! Ganho e perdido sao o ESTADO do negocio, nao etapas: o negocio fechado sai do quadro e guarda a etapa em que
//! estava, para onde volta se for reaberto.

use serde::{Deserialize, Serialize};

/// Em que pe' esta o negocio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EstadoNegocio {
    /// Em andamento, no quadro.
    #[default]
    Aberto,
    /// Fechado com venda.
    Ganho,
    /// Fechado sem venda, com motivo.
    Perdido,
}

impl EstadoNegocio {
    /// Todos.
    pub const TODOS: [EstadoNegocio; 3] = [
        EstadoNegocio::Aberto,
        EstadoNegocio::Ganho,
        EstadoNegocio::Perdido,
    ];

    /// O codigo gravado no banco e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            EstadoNegocio::Aberto => "aberto",
            EstadoNegocio::Ganho => "ganho",
            EstadoNegocio::Perdido => "perdido",
        }
    }

    /// O inverso de [`EstadoNegocio::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|e| e.codigo() == codigo)
    }
}

/// Uma etapa do funil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Etapa {
    /// Id.
    pub id: i64,
    /// O funil.
    pub funil_id: i64,
    /// Nome.
    pub nome: String,
    /// Posicao no funil (0 = a primeira).
    pub posicao: i64,
    /// Dias na etapa ate' o negocio contar como parado; 0 = nunca.
    pub dias_parado: i64,
    /// Arquivada: sai do quadro; os negocios fechados nela guardam a referencia.
    pub arquivada: bool,
    /// Revisao.
    pub rev: i64,
}

/// Um funil com as etapas, na ordem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Funil {
    /// Id.
    pub id: i64,
    /// Nome.
    pub nome: String,
    /// Posicao na lista de funis.
    pub posicao: i64,
    /// Arquivado.
    pub arquivado: bool,
    /// Revisao.
    pub rev: i64,
    /// As etapas ativas, na ordem (as arquivadas vem so' quando pedidas).
    pub etapas: Vec<Etapa>,
}

/// Um motivo de perda da lista.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MotivoPerda {
    /// Id.
    pub id: i64,
    /// Nome.
    pub nome: String,
    /// `true` = quem escolhe este motivo escreve o porque (o "Outro").
    pub pede_texto: bool,
    /// Inativo nao aparece para escolher; quem ja' perdeu por ele continua com ele.
    pub ativo: bool,
}

/// Um negocio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Negocio {
    /// Id.
    pub id: i64,
    /// A pessoa (ou empresa) com quem se negocia.
    pub pessoa_id: i64,
    /// O nome dela.
    pub pessoa_nome: String,
    /// O funil da etapa.
    pub funil_id: i64,
    /// O nome do funil.
    pub funil_nome: String,
    /// A etapa (a ultima, no negocio fechado).
    pub etapa_id: i64,
    /// O nome da etapa.
    pub etapa_nome: String,
    /// O que se negocia.
    pub titulo: String,
    /// Valor, em centavos.
    pub valor_centavos: i64,
    /// Previsao de fechamento, `AAAA-MM-DD`; vazio = sem previsao.
    pub previsao: String,
    /// O usuario responsavel.
    pub responsavel_id: Option<i64>,
    /// O nome do responsavel; vazio sem responsavel.
    pub responsavel_nome: String,
    /// Aberto, ganho ou perdido.
    pub estado: EstadoNegocio,
    /// O motivo da perda (so' no perdido).
    pub motivo_perda_id: Option<i64>,
    /// O nome do motivo.
    pub motivo_perda: String,
    /// O que a pessoa escreveu sobre a perda.
    pub motivo_texto: String,
    /// Quando fechou (UTC); vazio no aberto.
    pub fechado_em: Option<String>,
    /// Desde quando esta na etapa (UTC).
    pub etapa_desde: String,
    /// Dias na etapa, na data do fuso da organizacao.
    pub dias_na_etapa: i64,
    /// Aberto e na etapa ha' mais dias que o limite dela.
    pub parado: bool,
    /// Revisao.
    pub rev: i64,
    /// Quando foi aberto (UTC).
    pub criado_em: String,
    /// Os campos customizados do negocio, na ordem, com o valor (o sensivel e o texto saem vazios com `oculto`
    /// para quem nao ve dado pessoal).
    #[serde(default)]
    pub campos: Vec<crate::campo::ValorCampo>,
    /// Dado de exemplo (ficticio): sai ao remover os exemplos.
    #[serde(default)]
    pub exemplo: bool,
}

/// Negocio novo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NovoNegocio {
    /// A pessoa.
    pub pessoa_id: i64,
    /// O que se negocia.
    pub titulo: String,
    /// Valor, em centavos.
    #[serde(default)]
    pub valor_centavos: i64,
    /// Previsao de fechamento, `AAAA-MM-DD`.
    #[serde(default)]
    pub previsao: String,
    /// O usuario responsavel.
    #[serde(default)]
    pub responsavel_id: Option<i64>,
    /// A etapa em que nasce; vazio = a primeira do primeiro funil.
    #[serde(default)]
    pub etapa_id: Option<i64>,
    /// Os campos customizados do negocio: chave -> valor na forma de editar. O obrigatorio que faltar volta no
    /// caminho `campos.<chave>`.
    #[serde(default)]
    pub campos: std::collections::BTreeMap<String, String>,
    /// Um texto novo a cada pedido (ate' 64 caracteres). Repetir o pedido com o mesmo texto, porque a resposta se
    /// perdeu, devolve o que ja' foi feito em vez de fazer de novo. Vazio = sem essa protecao.
    #[serde(default)]
    pub chave_pedido: String,
}

/// Alteracao dos dados do negocio (a etapa e o estado tem acao propria).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlteraNegocio {
    /// O que se negocia.
    pub titulo: String,
    /// Valor, em centavos.
    #[serde(default)]
    pub valor_centavos: i64,
    /// Previsao de fechamento.
    #[serde(default)]
    pub previsao: String,
    /// O usuario responsavel.
    #[serde(default)]
    pub responsavel_id: Option<i64>,
    /// Os campos customizados: chave ausente mantem o valor, chave com texto vazio limpa.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub campos: std::collections::BTreeMap<String, String>,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// Mudar de etapa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Mover {
    /// A etapa de destino (pode ser de outro funil).
    pub etapa_id: i64,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// Perder o negocio.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Perder {
    /// O motivo (ativo).
    pub motivo_id: i64,
    /// O porque, com as palavras da pessoa (obrigatorio no motivo que pede texto).
    #[serde(default)]
    pub texto: String,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// Um cartao do quadro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Cartao {
    /// Id do negocio.
    pub id: i64,
    /// O que se negocia.
    pub titulo: String,
    /// A pessoa.
    pub pessoa_id: i64,
    /// O nome dela.
    pub pessoa_nome: String,
    /// Valor, em centavos.
    pub valor_centavos: i64,
    /// Previsao de fechamento.
    pub previsao: String,
    /// O responsavel.
    pub responsavel_id: Option<i64>,
    /// O nome do responsavel.
    pub responsavel_nome: String,
    /// Dias na etapa.
    pub dias_na_etapa: i64,
    /// Parado alem do limite da etapa.
    pub parado: bool,
    /// Sem tarefa aberta (nenhum proximo passo agendado).
    #[serde(default)]
    pub sem_tarefa: bool,
    /// Tem tarefa aberta que ja' passou do dia (ou da hora).
    #[serde(default)]
    pub tarefa_atrasada: bool,
    /// A previsao de fechamento ja' passou.
    #[serde(default)]
    pub previsao_vencida: bool,
    /// O ultimo dia na etapa antes de contar como parado, `AAAA-MM-DD`; vazio = a etapa nao tem limite.
    #[serde(default)]
    pub mover_ate: String,
    /// Quanto do tempo entre a abertura e a previsao ja' passou, de 0 a 100; vazio = sem previsao (ou previsao no
    /// dia da abertura ou antes).
    #[serde(default)]
    pub previsao_pct: Option<i64>,
    /// Revisao.
    pub rev: i64,
    /// Dado de exemplo (ficticio): sai ao remover os exemplos.
    #[serde(default)]
    pub exemplo: bool,
}

/// Uma coluna do quadro. Os numeros contam TODOS os negocios abertos da etapa, nao so' os cartoes que vieram.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Coluna {
    /// A etapa.
    pub etapa: Etapa,
    /// Quantos negocios abertos.
    pub quantidade: i64,
    /// A soma dos valores, em centavos.
    pub total_centavos: i64,
    /// Quantos estao parados.
    pub parados: i64,
    /// Os cartoes, do que esta ha' mais tempo na etapa para o mais novo (ate' 100).
    pub cartoes: Vec<Cartao>,
}

/// O quadro de um funil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Quadro {
    /// O funil.
    pub funil_id: i64,
    /// O nome do funil.
    pub funil_nome: String,
    /// As colunas, na ordem das etapas.
    pub colunas: Vec<Coluna>,
    /// Quantos negocios abertos no funil.
    pub quantidade: i64,
    /// A soma dos abertos, em centavos.
    pub total_centavos: i64,
}

/// O filtro do quadro.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaQuadro {
    /// So' deste responsavel.
    pub responsavel_id: Option<i64>,
}

/// Funil novo, com as etapas na ordem.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NovoFunil {
    /// Nome.
    pub nome: String,
    /// Os nomes das etapas, na ordem (pelo menos uma).
    pub etapas: Vec<String>,
}

/// Renomear o funil.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlteraFunil {
    /// Nome.
    pub nome: String,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// Etapa nova, no fim do funil.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NovaEtapa {
    /// Nome.
    pub nome: String,
    /// Dias ate' contar como parado; 0 = nunca.
    #[serde(default)]
    pub dias_parado: i64,
}

/// Alteracao de etapa.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlteraEtapa {
    /// Nome.
    pub nome: String,
    /// Dias ate' contar como parado; 0 = nunca.
    #[serde(default)]
    pub dias_parado: i64,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// A ordem nova das etapas ativas: todas, cada uma uma vez.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrdemEtapas {
    /// Os ids, na ordem.
    pub etapas: Vec<i64>,
    /// A revisao do funil que a tela carregou.
    pub rev: i64,
}

/// Arquivar uma etapa.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct ArquivarEtapa {
    /// Para onde vao os negocios abertos dela (obrigatorio se houver algum).
    pub destino: Option<i64>,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// Motivo novo ou alterado.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MotivoEntrada {
    /// Nome.
    pub nome: String,
    /// Quem escolhe escreve o porque.
    #[serde(default)]
    pub pede_texto: bool,
    /// Ativo (na criacao, sempre).
    #[serde(default = "verdadeiro")]
    pub ativo: bool,
}

fn verdadeiro() -> bool {
    true
}

/// O filtro da lista de negocios. Os filtros se juntam; as datas sao dias da organizacao (o fuso da instalacao).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaNegocios {
    /// So' neste estado; vazio = todos.
    pub estado: Option<EstadoNegocio>,
    /// So' deste funil.
    pub funil_id: Option<i64>,
    /// So' desta etapa (a ultima, no negocio fechado).
    pub etapa_id: Option<i64>,
    /// So' perdidos por este motivo.
    pub motivo_perda_id: Option<i64>,
    /// So' deste responsavel.
    pub responsavel_id: Option<i64>,
    /// `true` = so' os sem responsavel (nao vai junto com `responsavel_id`).
    pub sem_responsavel: bool,
    /// Fechados a partir deste dia, `AAAA-MM-DD`; vazio = sem limite.
    pub fechado_de: String,
    /// Fechados ate' este dia, `AAAA-MM-DD`; vazio = sem limite.
    pub fechado_ate: String,
    /// Abertos (criados) a partir deste dia, `AAAA-MM-DD`; vazio = sem limite.
    pub criado_de: String,
    /// Abertos (criados) ate' este dia, `AAAA-MM-DD`; vazio = sem limite.
    pub criado_ate: String,
    /// `true` = so' os abertos parados (mais dias na etapa que o limite dela), a conta do quadro.
    pub parado: bool,
    /// So' os que sairam desta etapa (mudaram de etapa, ganharam ou perderam): a conta do tempo medio do painel.
    pub saiu_etapa_id: Option<i64>,
    /// Sairam da etapa a partir deste dia, `AAAA-MM-DD`; vazio = sem limite.
    pub saiu_de: String,
    /// Sairam da etapa ate' este dia, `AAAA-MM-DD`; vazio = sem limite.
    pub saiu_ate: String,
    /// O cursor devolvido pela pagina anterior.
    pub antes_de: Option<i64>,
    /// Quantos por pagina (1 a 200; 0 = 50).
    pub limite: i64,
}

/// Uma linha da lista de negocios.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NegocioLinha {
    /// Id do negocio.
    pub id: i64,
    /// O que se negocia.
    pub titulo: String,
    /// A pessoa.
    pub pessoa_id: i64,
    /// O nome dela.
    pub pessoa_nome: String,
    /// O nome do funil.
    pub funil_nome: String,
    /// O nome da etapa (a ultima, no fechado).
    pub etapa_nome: String,
    /// Aberto, ganho ou perdido.
    pub estado: EstadoNegocio,
    /// Valor, em centavos.
    pub valor_centavos: i64,
    /// O responsavel.
    pub responsavel_id: Option<i64>,
    /// O nome do responsavel; vazio sem responsavel.
    pub responsavel_nome: String,
    /// O motivo da perda (so' no perdido).
    pub motivo_perda: String,
    /// Quando foi aberto (UTC).
    pub criado_em: String,
    /// Quando fechou (UTC); vazio no aberto.
    pub fechado_em: Option<String>,
    /// Dias na etapa (so' conta no aberto).
    pub dias_na_etapa: i64,
    /// Aberto e na etapa ha' mais dias que o limite dela.
    pub parado: bool,
    /// Dado de exemplo (ficticio): sai ao remover os exemplos.
    #[serde(default)]
    pub exemplo: bool,
}

/// Uma pagina da lista de negocios, com os numeros de TUDO que o filtro pega (nao so' da pagina).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ListaNegocios {
    /// As linhas, do mais novo para o mais antigo.
    pub itens: Vec<NegocioLinha>,
    /// O cursor da proxima pagina; vazio na ultima.
    pub proxima: Option<i64>,
    /// Quantos negocios o filtro pega.
    pub quantidade: i64,
    /// A soma do valor deles, em centavos.
    pub total_centavos: i64,
}

/// Uma passagem do negocio por uma etapa: de quando entrou a quando saiu (mudou de etapa, ganhou ou perdeu).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Passagem {
    /// Quando entrou (UTC).
    pub entrou: String,
    /// Quando saiu (UTC); vazio = ainda esta' nela.
    pub saiu: Option<String>,
    /// Segundos nela (ate' agora, na que nao saiu).
    pub segundos: i64,
}

/// Uma etapa no andamento do negocio.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EtapaAndamento {
    /// A etapa.
    pub etapa_id: i64,
    /// O nome dela.
    pub nome: String,
    /// O nome do funil dela.
    pub funil_nome: String,
    /// `true` = o negocio aberto esta' nela agora.
    pub atual: bool,
    /// As vezes que o negocio passou por ela, da primeira para a ultima; vazio = nunca passou.
    pub passagens: Vec<Passagem>,
    /// A soma dos segundos das passagens.
    pub segundos: i64,
    /// O limite de dias da etapa (0 = sem limite).
    pub dias_parado: i64,
    /// So' na etapa atual com limite: dias que faltam para passar do limite (negativo = passou ha' tantos dias).
    pub dias_restantes: Option<i64>,
}

/// Por onde o negocio passou: as etapas do funil dele na ordem, e as de fora (outro funil, etapa arquivada).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Andamento {
    /// As etapas ativas do funil em que o negocio esta', na ordem, passou ou nao por elas.
    pub etapas: Vec<EtapaAndamento>,
    /// As outras etapas por onde passou, na ordem da primeira entrada.
    pub outras: Vec<EtapaAndamento>,
}
