// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Prova da interface: as telas, com dados ficticios gerados aqui mesmo.
//!
//! O que a prova mede: tema claro e escuro pelas cores de `tokens.json`, graficos desenhados em SVG, tabela com
//! ordenacao, filtro e paginas, quadro do funil com arrastar por ponteiro (mouse e toque) e formulario cujo
//! rascunho sobrevive a troca de tela.

mod funil;
mod hoje;
mod novo;
mod pessoas;

use dioxus::prelude::*;

const TOKENS: &str = include_str!(concat!(env!("OUT_DIR"), "/tokens.css"));
const ESTILO: &str = include_str!("../assets/app.css");

#[derive(Routable, Clone, PartialEq)]
enum Rota {
    #[layout(Casca)]
    #[route("/")]
    Hoje,
    #[route("/pessoas")]
    Pessoas,
    #[route("/funil")]
    Funil,
    #[route("/novo")]
    Novo,
}

use funil::Funil;
use hoje::Hoje;
use novo::Novo;
use pessoas::Pessoas;

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    // o rascunho do cadastro mora acima das telas: trocar de tela nao o apaga
    use_context_provider(|| Signal::new(novo::Rascunho::default()));
    rsx! {
        document::Title { "gaiacrm360" }
        style { {TOKENS} }
        style { {ESTILO} }
        Router::<Rota> {}
    }
}

#[component]
fn Casca() -> Element {
    let mut escuro = use_signal(|| false);
    let tema = if escuro() { "escuro" } else { "claro" };
    rsx! {
        div { class: "app", "data-tema": "{tema}",
            header { class: "topo",
                div { class: "marca", "360" }
                div { class: "busca", "Buscar pessoa, empresa ou negócio" }
                button {
                    class: "redondo",
                    id: "tema",
                    onclick: move |_| escuro.toggle(),
                    if escuro() { "Claro" } else { "Escuro" }
                }
            }
            main { Outlet::<Rota> {} }
            nav {
                Link { to: Rota::Hoje, active_class: "ativa", "Hoje" }
                Link { to: Rota::Pessoas, active_class: "ativa", "Pessoas" }
                Link { to: Rota::Funil, active_class: "ativa", "Funil" }
                Link { to: Rota::Novo, active_class: "ativa", "Novo" }
            }
        }
    }
}

/// Valor em centavos escrito como `R$ 1.234`, sem os centavos.
pub(crate) fn reais(centavos: i64) -> String {
    let inteiro = (centavos / 100).to_string();
    let mut saida = String::new();
    for (i, c) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i).is_multiple_of(3) {
            saida.push('.');
        }
        saida.push(c);
    }
    format!("R$ {saida}")
}

#[cfg(test)]
mod testes {
    use super::reais;

    #[test]
    fn reais_separa_os_milhares() {
        assert_eq!(reais(0), "R$ 0");
        assert_eq!(reais(99_900), "R$ 999");
        assert_eq!(reais(640_000), "R$ 6.400");
        assert_eq!(reais(123_456_789), "R$ 1.234.567");
    }
}
