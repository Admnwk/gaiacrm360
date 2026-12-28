// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Consulta de CNPJ e CEP num servico publico: a configuracao, o resultado e o Testar.

use serde::{Deserialize, Serialize};

/// O que a consulta achou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Situacao {
    /// Achou.
    Ok,
    /// Todo servico consultado respondeu que nao existe.
    NaoEncontrado,
    /// Algum servico pediu para esperar (limite de consultas) e nenhum achou.
    Limite,
    /// Nenhum servico respondeu direito: tente de novo depois. O cadastro segue sem a consulta.
    #[default]
    Indisponivel,
}

codigos!(Situacao {
    Ok => "ok",
    NaoEncontrado => "nao_encontrado",
    Limite => "limite",
    Indisponivel => "indisponivel",
});

/// O endereco que um servico devolveu.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct EnderecoConsultado {
    /// CEP, so' digitos.
    pub cep: String,
    /// Logradouro.
    pub logradouro: String,
    /// Numero (so' na consulta de CNPJ).
    pub numero: String,
    /// Complemento.
    pub complemento: String,
    /// Bairro.
    pub bairro: String,
    /// Cidade.
    pub cidade: String,
    /// Sigla do estado.
    pub uf: String,
}

/// A empresa que a consulta de CNPJ devolveu. O quadro de socios nao vem: nao se grava nem se mostra.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct EmpresaConsultada {
    /// CNPJ, sem mascara.
    pub cnpj: String,
    /// Razao social (do empresario individual, sem o CPF que a Receita poe no fim).
    pub razao_social: String,
    /// Nome fantasia.
    pub fantasia: String,
    /// Situacao cadastral na Receita (`ATIVA`, `BAIXADA`...), como o servico escreve.
    pub situacao_cadastral: String,
    /// Inicio da atividade, `AAAA-MM-DD`.
    pub abertura: String,
    /// Natureza juridica.
    pub natureza: String,
    /// Endereco.
    pub endereco: EnderecoConsultado,
}

/// O resultado da consulta de um CNPJ.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ConsultaCnpj {
    /// O que achou.
    pub situacao: Situacao,
    /// A empresa, quando achou.
    pub empresa: Option<EmpresaConsultada>,
    /// O servico que respondeu (vazio se nenhum).
    pub provedor: String,
    /// Veio da memoria local, sem sair para a internet.
    pub do_cache: bool,
}

/// O resultado da consulta de um CEP.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ConsultaCep {
    /// O que achou.
    pub situacao: Situacao,
    /// O endereco, quando achou.
    pub endereco: Option<EnderecoConsultado>,
    /// O servico que respondeu (vazio se nenhum).
    pub provedor: String,
    /// Veio da memoria local, sem sair para a internet.
    pub do_cache: bool,
}

/// Como a consulta esta configurada. Os servicos sao escolhidos de uma lista fixa (o endereco de cada um esta no
/// programa); a ordem da lista e' a ordem em que sao tentados.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ConfigConsulta {
    /// Ligada. Nasce desligada.
    pub ativa: bool,
    /// Servicos de CNPJ, na ordem (codigos de `GET /consulta/provedores`).
    pub cnpj: Vec<String>,
    /// Servicos de CEP, na ordem.
    pub cep: Vec<String>,
    /// A revisao que a tela carregou (de `GET`). Se outra pessoa salvou no meio, a gravacao e' recusada (409).
    pub rev: i64,
}

impl Default for ConfigConsulta {
    fn default() -> Self {
        Self {
            ativa: false,
            cnpj: vec!["brasilapi".into(), "opencnpj".into()],
            cep: vec!["viacep".into(), "brasilapi".into()],
            rev: 0,
        }
    }
}

/// Um servico que a consulta sabe usar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ProvedorConsulta {
    /// Codigo.
    pub codigo: String,
    /// `cnpj` ou `cep`.
    pub assunto: String,
    /// Nome para a tela.
    pub nome: String,
    /// O endereco consultado (para a pessoa saber para onde vai a pergunta).
    pub endereco: String,
}

/// Se quem cadastra pode pedir a consulta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EstadoConsulta {
    /// A consulta esta ligada.
    pub ativa: bool,
}

/// O pedido de consulta: o CNPJ ou o CEP como foi digitado (com ou sem mascara). Vai no corpo, nao no endereco,
/// para o numero nao ficar em registro de acesso.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct PedidoConsulta {
    /// O CNPJ ou o CEP.
    pub valor: String,
}

/// O resultado do Testar: um CNPJ e um CEP publicos, consultados agora (sem a memoria local).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct TesteConsulta {
    /// Os dois responderam.
    pub ok: bool,
    /// O que a consulta do CNPJ achou.
    pub cnpj: Situacao,
    /// O servico que respondeu ao CNPJ.
    pub provedor_cnpj: String,
    /// O que a consulta do CEP achou.
    pub cep: Situacao,
    /// O servico que respondeu ao CEP.
    pub provedor_cep: String,
}
