// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A busca global: pessoas, negocios e tarefas de uma vez, cada grupo do melhor achado para o pior.
//!
//! O achado de pessoa nunca traz documento nem contato: quem procura pelo CPF ou pelo telefone inteiro acha a ficha,
//! mas a resposta nao repete o valor.

use serde::{Deserialize, Serialize};

use crate::negocio::EstadoNegocio;
use crate::pessoa::{Estagio, TipoPessoa};
use crate::tarefa::EstadoTarefa;

/// Menos que isto acharia quase todo mundo.
pub const TERMO_MIN: usize = 2;

/// O termo e' cortado aqui (em caracteres, nunca no meio de um).
pub const TERMO_MAX: usize = 80;

/// Achados por grupo; `mais` diz que havia outros.
pub const POR_GRUPO: usize = 5;

/// O termo como a busca o usa: sem espacos nas pontas e com no maximo [`TERMO_MAX`] caracteres. `None` quando fica
/// com menos de [`TERMO_MIN`].
pub fn termo(texto: &str) -> Option<String> {
    let t: String = texto.trim().chars().take(TERMO_MAX).collect();
    let t = t.trim_end().to_string();
    (t.chars().count() >= TERMO_MIN).then_some(t)
}

/// O pedido: `GET /busca?q=`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
pub struct BuscaGlobal {
    /// O que a pessoa digitou (2 a 80 caracteres; o resto e' cortado).
    #[serde(default)]
    pub q: String,
}

/// Uma pessoa achada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AchadoPessoa {
    /// A ficha.
    pub id: i64,
    /// Fisica ou juridica.
    pub tipo: TipoPessoa,
    /// O nome.
    pub nome: String,
    /// O estagio.
    pub estagio: Estagio,
    /// Dado de exemplo (ficticio): sai ao remover os exemplos.
    #[serde(default)]
    pub exemplo: bool,
}

/// Um negocio achado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AchadoNegocio {
    /// O negocio.
    pub id: i64,
    /// O titulo.
    pub titulo: String,
    /// A ficha do negocio.
    pub pessoa_id: i64,
    /// O nome da pessoa do negocio.
    pub pessoa: String,
    /// Aberto, ganho ou perdido.
    pub estado: EstadoNegocio,
    /// O valor, em centavos.
    pub valor_centavos: i64,
    /// Dado de exemplo (ficticio): sai ao remover os exemplos.
    #[serde(default)]
    pub exemplo: bool,
}

/// Uma tarefa achada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AchadoTarefa {
    /// A tarefa.
    pub id: i64,
    /// O titulo.
    pub titulo: String,
    /// O dia (AAAA-MM-DD).
    pub dia: String,
    /// Aberta ou feita.
    pub estado: EstadoTarefa,
    /// A ficha, se houver.
    pub pessoa_id: Option<i64>,
    /// O negocio, se houver.
    pub negocio_id: Option<i64>,
    /// Dado de exemplo (ficticio): sai ao remover os exemplos.
    #[serde(default)]
    pub exemplo: bool,
}

/// Os achados de pessoas.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GrupoPessoas {
    /// Do melhor achado para o pior, no maximo [`POR_GRUPO`].
    pub itens: Vec<AchadoPessoa>,
    /// Havia mais achados.
    pub mais: bool,
    /// A busca neste grupo falhou (codigo do catalogo); os outros grupos seguem.
    pub erro: Option<String>,
}

/// Os achados de negocios.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GrupoNegocios {
    /// Do melhor achado para o pior, no maximo [`POR_GRUPO`].
    pub itens: Vec<AchadoNegocio>,
    /// Havia mais achados.
    pub mais: bool,
    /// A busca neste grupo falhou (codigo do catalogo); os outros grupos seguem.
    pub erro: Option<String>,
}

/// Os achados de tarefas.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GrupoTarefas {
    /// Do melhor achado para o pior (abertas antes das feitas), no maximo [`POR_GRUPO`].
    pub itens: Vec<AchadoTarefa>,
    /// Havia mais achados.
    pub mais: bool,
    /// A busca neste grupo falhou (codigo do catalogo); os outros grupos seguem.
    pub erro: Option<String>,
}

/// A resposta. Grupo ausente = o perfil nao le aquilo (a busca nem rodou). O termo nao volta: pode ser um CPF.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ResultadoBusca {
    /// Pessoas, por nome, documento inteiro ou contato inteiro.
    pub pessoas: Option<GrupoPessoas>,
    /// Negocios, pelo titulo ou pelo nome da pessoa.
    pub negocios: Option<GrupoNegocios>,
    /// Tarefas, pelo titulo.
    pub tarefas: Option<GrupoTarefas>,
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn termo_de_2_a_80_caracteres() {
        assert_eq!(termo(""), None);
        assert_eq!(termo("   "), None);
        assert_eq!(termo(" a "), None);
        assert_eq!(termo(" ab "), Some("ab".into()));
        assert_eq!(termo("çã"), Some("çã".into()));
        let oitenta = "é".repeat(80);
        assert_eq!(termo(&oitenta), Some(oitenta.clone()));
        assert_eq!(termo(&format!("{oitenta}x")), Some(oitenta));
        // o corte nao deixa espaco no fim
        assert_eq!(
            termo(&format!("{} b", "a".repeat(79))),
            Some("a".repeat(79))
        );
    }
}
