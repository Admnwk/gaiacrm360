// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Campos customizados: o que o administrador acrescenta a ficha e ao negocio sem mexer no programa.
//!
//! O valor trafega como texto, na forma de editar (`1234,5`, `2.800,00`, `2026-12-10`, `sim`, a chave da opcao); o
//! servidor confere pelo tipo e grava tipado.

use serde::{Deserialize, Serialize};

/// Onde o campo aparece.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum AlvoCampo {
    /// Na ficha da pessoa.
    #[default]
    Pessoa,
    /// No negocio.
    Negocio,
}

codigos!(AlvoCampo {
    Pessoa => "pessoa",
    Negocio => "negocio",
});

/// O tipo do valor. Nao muda depois que alguma ficha tem valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoCampo {
    /// Texto livre, ate' 500 caracteres.
    #[default]
    Texto,
    /// Numero com virgula decimal (`12`, `12,5`, `1.234,5`).
    Numero,
    /// Valor em reais, gravado em centavos.
    Moeda,
    /// Data.
    Data,
    /// Sim ou nao.
    SimNao,
    /// Uma opcao de uma lista.
    Opcao,
}

codigos!(TipoCampo {
    Texto => "texto",
    Numero => "numero",
    Moeda => "moeda",
    Data => "data",
    SimNao => "sim_nao",
    Opcao => "opcao",
});

/// Uma opcao de um campo do tipo opcao.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct OpcaoCampo {
    /// A chave estavel (o que se grava): nasce do rotulo e nao muda.
    pub chave: String,
    /// O rotulo.
    pub rotulo: String,
    /// `false` = arquivada: nao se escolhe mais; o valor que ja' a usa fica e aparece.
    pub ativa: bool,
}

/// Uma definicao de campo, como a configuracao mostra.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct CampoDef {
    /// O id.
    pub id: i64,
    /// Onde aparece.
    pub alvo: AlvoCampo,
    /// A chave estavel (`a-z`, digitos e `_`): nasce do rotulo e nao muda. E' o nome do campo na API e na planilha.
    pub chave: String,
    /// O rotulo.
    pub rotulo: String,
    /// O tipo.
    pub tipo: TipoCampo,
    /// O texto de ajuda debaixo do campo; vazio = nenhum.
    pub ajuda: String,
    /// `true` = a ficha nova nao grava sem ele; a ficha antiga sem valor fica "pendente".
    pub obrigatorio: bool,
    /// `true` = o perfil que nao ve dado pessoal nao ve o valor.
    pub sensivel: bool,
    /// `false` = desativado: some da ficha e do formulario; o valor fica gravado.
    pub ativo: bool,
    /// As opcoes (so' do tipo opcao), na ordem, as arquivadas no fim.
    pub opcoes: Vec<OpcaoCampo>,
    /// Quantas fichas tem valor neste campo (apagar so' com zero; o tipo so' muda com zero).
    pub valores: i64,
    /// Revisao.
    pub rev: i64,
}

/// A configuracao dos campos: as definicoes (ativas na ordem, depois as desativadas) e os limites.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Campos {
    /// As definicoes.
    pub itens: Vec<CampoDef>,
    /// Quantos campos ativos cabem por alvo.
    pub max_ativos: i64,
    /// Quantas opcoes ativas cabem num campo.
    pub max_opcoes: i64,
}

/// Campo novo. A chave nasce do rotulo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovoCampo {
    /// Onde aparece.
    pub alvo: AlvoCampo,
    /// O rotulo.
    pub rotulo: String,
    /// O tipo.
    pub tipo: TipoCampo,
    /// O texto de ajuda.
    pub ajuda: String,
    /// Obrigatorio na ficha nova.
    pub obrigatorio: bool,
    /// Oculto para quem nao ve dado pessoal.
    pub sensivel: bool,
    /// Os rotulos das opcoes, na ordem (so' do tipo opcao; pelo menos uma).
    pub opcoes: Vec<String>,
}

/// Uma opcao na alteracao: com `chave`, a que ja' existe (rotulo e arquivada mudam); sem, uma nova.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct OpcaoEntrada {
    /// A chave da opcao que ja' existe; vazia = nova.
    pub chave: String,
    /// O rotulo.
    pub rotulo: String,
    /// `false` = arquivada; ausente = ativa.
    #[serde(default = "verdadeiro")]
    pub ativa: bool,
}

fn verdadeiro() -> bool {
    true
}

/// A alteracao de um campo. A chave e o alvo nao mudam; o tipo so' muda sem valor gravado. A lista de opcoes que
/// chega e' a que fica, na ordem: opcao que ja' existia nao some (arquiva-se).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct AlteraCampo {
    /// O rotulo.
    pub rotulo: String,
    /// O tipo.
    pub tipo: TipoCampo,
    /// O texto de ajuda.
    pub ajuda: String,
    /// Obrigatorio na ficha nova.
    pub obrigatorio: bool,
    /// Oculto para quem nao ve dado pessoal.
    pub sensivel: bool,
    /// `false` = desativa (some da ficha; o valor fica).
    pub ativo: bool,
    /// As opcoes, na ordem.
    pub opcoes: Vec<OpcaoEntrada>,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// A ordem nova dos campos ativos de um alvo: cada um uma vez, e so' eles (a lista velha, com campo a mais ou a menos,
/// e' recusada).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct OrdemCampos {
    /// Onde aparecem.
    pub alvo: AlvoCampo,
    /// Os ids dos ativos na ordem que a tela carregou: se outra pessoa reordenou no meio, a gravacao e' recusada.
    pub antes: Vec<i64>,
    /// Os ids, na ordem nova.
    pub campos: Vec<i64>,
}

/// Um campo na ficha: a definicao e o valor.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ValorCampo {
    /// O id da definicao.
    pub id: i64,
    /// A chave (o nome do campo em `PessoaEntrada.campos` ou `NovoNegocio.campos`).
    pub chave: String,
    /// O rotulo.
    pub rotulo: String,
    /// O tipo.
    pub tipo: TipoCampo,
    /// O texto de ajuda.
    pub ajuda: String,
    /// Obrigatorio na ficha (ou no negocio) nova.
    pub obrigatorio: bool,
    /// Oculto para quem nao ve dado pessoal (o texto livre fica oculto tambem, sensivel ou nao).
    pub sensivel: bool,
    /// As opcoes ativas e, se o valor usa uma arquivada, ela tambem (para mostrar o rotulo).
    pub opcoes: Vec<OpcaoCampo>,
    /// O valor na forma de editar; vazio = sem valor (ou oculto).
    pub valor: String,
    /// `true` = ha' valor e ele nao aparece para este perfil.
    pub oculto: bool,
    /// `true` = obrigatorio sem valor (ficha de antes de o campo ser obrigatorio).
    pub pendente: bool,
}

/// Quais campos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaCampos {
    /// Onde aparecem.
    pub alvo: AlvoCampo,
}
