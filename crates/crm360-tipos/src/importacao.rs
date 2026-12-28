// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Importacao de planilha (CSV) e exportacao das pessoas.
//!
//! A importacao tem dois passos com a mesma conta: simular (nada e' gravado) e importar (grava as linhas boas numa
//! transacao so'). Cada importacao e' um lote que pode ser desfeito.

use serde::{Deserialize, Serialize};

use crate::erro::ErroCampo;

/// O campo da ficha que uma coluna da planilha preenche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum CampoPlanilha {
    /// Nome (ou razao social).
    Nome,
    /// Nome fantasia ou apelido.
    Fantasia,
    /// CPF ou CNPJ.
    Documento,
    /// Telefone (celular vira WhatsApp).
    Telefone,
    /// WhatsApp.
    Whatsapp,
    /// E-mail.
    Email,
    /// Nascimento ou fundacao (`dd/mm/aaaa` ou `aaaa-mm-dd`).
    Nascimento,
    /// CEP.
    Cep,
    /// Rua, avenida.
    Logradouro,
    /// Numero.
    Numero,
    /// Complemento.
    Complemento,
    /// Bairro.
    Bairro,
    /// Cidade.
    Cidade,
    /// UF.
    Uf,
    /// Etiquetas (separadas por `;`, `,` ou `|`).
    Etiquetas,
    /// De onde veio.
    Origem,
    /// Observacao.
    Observacao,
}

impl CampoPlanilha {
    /// Todos, na ordem da tela.
    pub const TODOS: [CampoPlanilha; 17] = [
        CampoPlanilha::Nome,
        CampoPlanilha::Fantasia,
        CampoPlanilha::Documento,
        CampoPlanilha::Telefone,
        CampoPlanilha::Whatsapp,
        CampoPlanilha::Email,
        CampoPlanilha::Nascimento,
        CampoPlanilha::Cep,
        CampoPlanilha::Logradouro,
        CampoPlanilha::Numero,
        CampoPlanilha::Complemento,
        CampoPlanilha::Bairro,
        CampoPlanilha::Cidade,
        CampoPlanilha::Uf,
        CampoPlanilha::Etiquetas,
        CampoPlanilha::Origem,
        CampoPlanilha::Observacao,
    ];

    /// O codigo usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            CampoPlanilha::Nome => "nome",
            CampoPlanilha::Fantasia => "fantasia",
            CampoPlanilha::Documento => "documento",
            CampoPlanilha::Telefone => "telefone",
            CampoPlanilha::Whatsapp => "whatsapp",
            CampoPlanilha::Email => "email",
            CampoPlanilha::Nascimento => "nascimento",
            CampoPlanilha::Cep => "cep",
            CampoPlanilha::Logradouro => "logradouro",
            CampoPlanilha::Numero => "numero",
            CampoPlanilha::Complemento => "complemento",
            CampoPlanilha::Bairro => "bairro",
            CampoPlanilha::Cidade => "cidade",
            CampoPlanilha::Uf => "uf",
            CampoPlanilha::Etiquetas => "etiquetas",
            CampoPlanilha::Origem => "origem",
            CampoPlanilha::Observacao => "observacao",
        }
    }

    /// O inverso de [`CampoPlanilha::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|c| c.codigo() == codigo)
    }
}

/// O arquivo e, opcionalmente, o campo de cada coluna (sem `mapa`, o servidor sugere pelo cabecalho).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct PedidoImportacao {
    /// O nome do arquivo (so' para mostrar).
    pub arquivo: String,
    /// O conteudo do arquivo em base64.
    pub conteudo: String,
    /// O campo de cada coluna, na ordem do cabecalho; `null` = ignorar a coluna.
    pub mapa: Option<Vec<Option<CampoPlanilha>>>,
    /// O campo customizado da ficha de cada coluna (a chave), na ordem do cabecalho; `null` = nenhum. A coluna vai
    /// para um so': um campo de `mapa` ou um daqui. Sem `mapa` e sem `campos`, os dois sao sugeridos pelo cabecalho.
    pub campos: Option<Vec<Option<String>>>,
}

/// O que acontece com uma linha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum AcaoLinha {
    /// Vira ficha nova.
    Criar,
    /// Ja' existe (no banco ou mais acima no proprio arquivo): fica de fora.
    Duplicada,
    /// Tem campo a corrigir: fica de fora.
    Erro,
}

/// Uma linha da planilha e o que acontece com ela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LinhaSimulada {
    /// O numero da linha no arquivo (o cabecalho e' a linha 1).
    pub linha: i64,
    /// O nome da linha.
    pub nome: String,
    /// O que acontece.
    pub acao: AcaoLinha,
    /// Na duplicada: o motivo (`duplicidade.telefone`, `importacao.repetida_no_arquivo`).
    pub motivo: String,
    /// Na duplicada: a ficha que ja' existe.
    pub ficha_id: Option<i64>,
    /// O nome dessa ficha.
    pub ficha_nome: String,
    /// Na repetida no arquivo: a linha de cima com o mesmo documento, telefone ou e-mail.
    pub repete_a_linha: Option<i64>,
    /// No erro: os campos a corrigir (o `campo` e' o da ficha: `contatos.0.valor`, `documento`).
    pub erros: Vec<ErroCampo>,
}

/// O resultado de simular (ou de importar): a leitura do arquivo e cada linha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Simulacao {
    /// O nome do arquivo.
    pub arquivo: String,
    /// Como o texto foi lido (`utf-8`, `windows-1252`, `utf-16`).
    pub codificacao: String,
    /// O separador achado.
    pub separador: String,
    /// O cabecalho.
    pub cabecalho: Vec<String>,
    /// O campo de cada coluna (o pedido ou o sugerido).
    pub mapa: Vec<Option<CampoPlanilha>>,
    /// O campo customizado de cada coluna (o pedido ou o sugerido).
    #[serde(default)]
    pub campos: Vec<Option<String>>,
    /// Linhas com dado (sem o cabecalho e sem as vazias).
    pub total: i64,
    /// Quantas dessas tem uma celula com quebra de linha e separador dentro das aspas: pode ser endereco em duas linhas, ou
    /// aspas soltas que juntaram linhas do arquivo. Quem importa confere.
    #[serde(default)]
    pub juntadas: i64,
    /// Quantas viram ficha.
    pub criar: i64,
    /// Quantas ja' existem.
    pub duplicadas: i64,
    /// Quantas tem erro.
    pub erros: i64,
    /// As duplicadas e as com erro, todas; das que viram ficha, as 20 primeiras.
    pub linhas: Vec<LinhaSimulada>,
    /// O mesmo arquivo ja' foi importado (e nao desfeito) em (UTC).
    pub ja_importado_em: Option<String>,
}

/// Um lote importado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Importacao {
    /// Id.
    pub id: i64,
    /// O nome do arquivo.
    pub arquivo: String,
    /// Linhas com dado.
    pub linhas: i64,
    /// Fichas criadas.
    pub criadas: i64,
    /// Linhas duplicadas (de fora).
    pub duplicadas: i64,
    /// Linhas com erro (de fora).
    pub erros: i64,
    /// Quando (UTC).
    pub feita_em: String,
    /// Quem importou.
    pub feita_por: String,
    /// Quando foi desfeita (UTC); vazio = valendo.
    pub desfeita_em: Option<String>,
    /// Revisao.
    pub rev: i64,
}

/// Uma ficha que ficou ao desfazer o lote, e por que.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FichaMantida {
    /// Id.
    pub id: i64,
    /// Nome.
    pub nome: String,
}

/// O resultado de desfazer um lote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Desfeita {
    /// Fichas excluidas.
    pub excluidas: i64,
    /// Fichas que ficaram porque ganharam movimento depois da importacao (negocio, tarefa, nota, edicao).
    pub mantidas: Vec<FichaMantida>,
}

/// O resultado de importar: o lote gravado e a conta de cada linha (a mesma da simulacao).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Importada {
    /// O lote.
    pub lote: Importacao,
    /// A conta.
    pub conta: Simulacao,
}
