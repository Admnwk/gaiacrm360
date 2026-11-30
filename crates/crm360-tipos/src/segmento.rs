// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Segmentos: uma pergunta salva sobre as pessoas ("clientes sem contato ha 30 dias"), nunca uma lista guardada.
//!
//! O segmento se resolve a cada vez que roda, com a permissao e a mascara de quem roda; a contagem sai da mesma
//! consulta da lista.

use serde::{Deserialize, Serialize};

/// Como as condicoes se juntam.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ModoSegmento {
    /// A pessoa atende todas as condicoes.
    #[default]
    Todos,
    /// A pessoa atende pelo menos uma.
    Algum,
}

codigos!(ModoSegmento {
    Todos => "todos",
    Algum => "algum",
});

/// O que a condicao pergunta. Cada tipo usa so' os campos que diz; os outros vem vazios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoCondicao {
    /// O estagio (`valor` = o codigo do estagio).
    #[default]
    Estagio,
    /// Pessoa fisica ou empresa (`valor` = `pf` ou `pj`).
    TipoPessoa,
    /// Tem a etiqueta (`valor`).
    Etiqueta,
    /// O responsavel e' o usuario `usuario_id`; sem `usuario_id`, a ficha nao tem responsavel.
    Responsavel,
    /// O responsavel e' quem roda o segmento (nenhum campo).
    ResponsavelEu,
    /// Um campo customizado da ficha: `chave` e, como no filtro da lista, `valor` (opcao, sim/nao), `de`/`ate`
    /// (numero, moeda, data) ou `vazio`.
    Campo,
    /// Ha' `dias` dias ou mais sem contato real (a ficha mais nova que isso nao entra; a nunca contatada, sim).
    SemContato,
    /// Cadastrada nos ultimos `dias` dias, hoje incluso.
    Criada,
    /// Tem negocio aberto (nenhum campo).
    NegocioAberto,
    /// Tem tarefa aberta atrasada (nenhum campo).
    TarefaAtrasada,
}

codigos!(TipoCondicao {
    Estagio => "estagio",
    TipoPessoa => "tipo_pessoa",
    Etiqueta => "etiqueta",
    Responsavel => "responsavel",
    ResponsavelEu => "responsavel_eu",
    Campo => "campo",
    SemContato => "sem_contato",
    Criada => "criada",
    NegocioAberto => "negocio_aberto",
    TarefaAtrasada => "tarefa_atrasada",
});

/// Uma condicao.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Condicao {
    /// O que pergunta.
    pub tipo: TipoCondicao,
    /// `true` = a pessoa NAO atende a condicao.
    pub nao: bool,
    /// O estagio, o tipo de pessoa, a etiqueta, ou o valor do campo (opcao, sim/nao).
    pub valor: String,
    /// A chave do campo customizado.
    pub chave: String,
    /// Campo: a partir de (numero, moeda ou data, como se digita).
    pub de: String,
    /// Campo: ate' (numero, moeda ou data, como se digita).
    pub ate: String,
    /// Campo: `true` = sem valor, `false` = com valor.
    pub vazio: Option<bool>,
    /// Sem contato ha' / cadastrada nos ultimos: quantos dias (1 a 3650).
    pub dias: i64,
    /// Responsavel: o usuario (sem ele, "sem responsavel").
    pub usuario_id: Option<i64>,
}

/// A pergunta do segmento.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Definicao {
    /// Todas ou alguma.
    pub modo: ModoSegmento,
    /// De 1 a 20 condicoes.
    pub condicoes: Vec<Condicao>,
}

/// Um segmento, como quem pede o ve.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Segmento {
    /// O id.
    pub id: i64,
    /// O nome.
    pub nome: String,
    /// `true` = pronto do sistema: nao se altera nem se arquiva.
    pub pronto: bool,
    /// `true` = de quem pede (so' quem criou altera).
    pub meu: bool,
    /// `true` = todos os usuarios veem e rodam.
    pub compartilhado: bool,
    /// Quem criou (vazio no pronto).
    pub autor: String,
    /// A pergunta.
    pub definicao: Definicao,
    /// Quantas pessoas atendem agora, para quem pede; `None` quando o segmento nao roda (ver `problema`).
    pub pessoas: Option<i64>,
    /// Por que nao roda: `segmento.orfao` (algo da pergunta sumiu) ou `segmento.oculto` (pede dado pessoal que
    /// quem pede nao ve); vazio = roda.
    pub problema: String,
    /// O texto do problema.
    pub motivo: String,
    /// A condicao com o problema (`condicoes.2.chave`).
    pub problema_em: String,
    /// A versao, para a alteracao conferir que ninguem mudou no meio.
    pub rev: i64,
}

/// Os segmentos que quem pede ve: os prontos, os seus e os compartilhados pelos outros.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Segmentos {
    /// Os prontos primeiro, depois os seus e os dos outros, pelo nome.
    pub itens: Vec<Segmento>,
    /// Quantos segmentos cada usuario pode ter.
    pub max_por_usuario: i64,
    /// Quantas condicoes cabem num segmento.
    pub max_condicoes: i64,
}

/// Um segmento novo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovoSegmento {
    /// O nome (unico entre os seus, sem diferenciar acento nem maiuscula).
    pub nome: String,
    /// `true` = para todos os usuarios.
    pub compartilhado: bool,
    /// A pergunta.
    pub definicao: Definicao,
}

/// A alteracao de um segmento (o segmento inteiro).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct AlteraSegmento {
    /// O nome.
    pub nome: String,
    /// `true` = para todos os usuarios.
    pub compartilhado: bool,
    /// A pergunta.
    pub definicao: Definicao,
    /// A versao lida.
    pub rev: i64,
}

/// Quantas pessoas atendem a pergunta.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ContagemSegmento {
    /// Pessoas vivas.
    pub pessoas: i64,
}
