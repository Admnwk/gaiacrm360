// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cadastro rapido: so' o nome e um contato. O que foi digitado fica em um rascunho que mora acima das telas,
//! entao sair da tela e voltar nao perde nada.

use dioxus::prelude::*;

/// O que o usuario ja' digitou e ainda nao salvou.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Rascunho {
    pub(crate) nome: String,
    pub(crate) contato: String,
}

impl Rascunho {
    /// Pode salvar quando ha' nome e um contato, sem contar espacos.
    pub(crate) fn completo(&self) -> bool {
        !self.nome.trim().is_empty() && !self.contato.trim().is_empty()
    }
}

#[component]
pub(crate) fn Novo() -> Element {
    let mut rascunho = use_context::<Signal<Rascunho>>();
    let mut salvo = use_signal(|| false);
    let r = rascunho();
    rsx! {
        div { class: "cabeca", h1 { "Nova pessoa" } }
        div { class: "cartao", style: "max-width:520px",
            div { class: "suave", style: "margin-bottom:16px",
                "Só o nome e um contato. O resto fica para depois."
            }
            label { class: "campo",
                span { "Nome" }
                input {
                    id: "nome",
                    placeholder: "Nome da pessoa ou da empresa",
                    value: "{r.nome}",
                    oninput: move |e| {
                        rascunho.write().nome = e.value();
                        salvo.set(false);
                    },
                }
            }
            label { class: "campo",
                span { "Telefone ou e-mail" }
                input {
                    id: "contato",
                    placeholder: "(11) 90000-0000 ou nome@exemplo.com.br",
                    value: "{r.contato}",
                    oninput: move |e| {
                        rascunho.write().contato = e.value();
                        salvo.set(false);
                    },
                }
            }
            div { class: "acoes", style: "justify-content:flex-end",
                if salvo() {
                    span { class: "pilula p-cli", id: "salvo", "salvo" }
                }
                button {
                    class: "botao",
                    onclick: move |_| rascunho.set(Rascunho::default()),
                    "Limpar"
                }
                button {
                    class: "botao cheio",
                    id: "salvar",
                    disabled: !r.completo(),
                    onclick: move |_| {
                        rascunho.set(Rascunho::default());
                        salvo.set(true);
                    },
                    "Salvar"
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::Rascunho;

    #[test]
    fn so_e_completo_com_nome_e_contato() {
        let r = |nome: &str, contato: &str| Rascunho {
            nome: nome.into(),
            contato: contato.into(),
        };
        assert!(!Rascunho::default().completo());
        assert!(!r("Helena", "").completo());
        assert!(!r("", "helena@exemplo.com.br").completo());
        assert!(!r("   ", "  ").completo());
        assert!(r("Helena", "helena@exemplo.com.br").completo());
    }
}
