// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Minhas preferencias: o tema, os avisos por e-mail e a troca da propria senha. Vale para todo perfil.

use crm360_tipos::acesso::TrocaSenha;
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::email::MeusAvisos;
use crate::entrar::{repeticao_confere, CamposDaSenha, Falha};
use crate::tema;
use crate::textos::t;

#[component]
pub(crate) fn Preferencias() -> Element {
    let api = use_api();
    let mut escuro = use_context::<Signal<bool>>();
    let mut atual = use_signal(String::new);
    let mut nova = use_signal(String::new);
    let mut repetida = use_signal(String::new);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut tentou = use_signal(|| false);
    let mut trocada = use_signal(|| false);

    let trocar = move |e: FormEvent| async move {
        e.prevent_default();
        tentou.set(true);
        trocada.set(false);
        if enviando() || !repeticao_confere(&nova(), &repetida()) {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let troca = TrocaSenha {
            atual: atual(),
            nova: nova(),
        };
        match api.fazer(Metodo::Put, "/eu/senha", Some(&troca)).await {
            Ok(()) => {
                atual.set(String::new());
                nova.set(String::new());
                repetida.set(String::new());
                tentou.set(false);
                trocada.set(true);
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let geral = erro().and_then(|e| e.sem_caixa(&["atual", "nova"]));

    rsx! {
        div { class: "cabeca", h1 { {t("pref.titulo")} } }
        section { class: "cartao", id: "pref-tema",
            h2 { {t("pref.tema")} }
            div { class: "chips", role: "group", "aria-label": t("pref.tema"),
                button {
                    class: if !escuro() { "chip ativo" } else { "chip" },
                    id: "pref-claro",
                    "aria-pressed": if !escuro() { "true" } else { "false" },
                    onclick: move |_| {
                        escuro.set(false);
                        tema::guardar(false);
                    },
                    {t("casca.claro")}
                }
                button {
                    class: if escuro() { "chip ativo" } else { "chip" },
                    id: "pref-escuro",
                    "aria-pressed": if escuro() { "true" } else { "false" },
                    onclick: move |_| {
                        escuro.set(true);
                        tema::guardar(true);
                    },
                    {t("casca.escuro")}
                }
            }
        }
        MeusAvisos {}
        form { class: "cartao", id: "pref-senha", onsubmit: trocar,
            h2 { {t("pref.senha")} }
            p { class: "suave", {t("pref.senha_explica")} }
            CamposDaSenha { prefixo: "pref-", rotulo_atual: t("pref.atual"), atual, nova, repetida, erro, tentou }
            if let Some(e) = geral {
                Falha { erro: e }
            }
            if trocada() {
                p { class: "t-informacao", id: "pref-senha-trocada", role: "status", {t("pref.senha_trocada")} }
            }
            div { class: "acoes fim",
                button {
                    class: "botao cheio",
                    id: "pref-trocar",
                    r#type: "submit",
                    disabled: enviando(),
                    {t("troca.trocar")}
                }
            }
        }
    }
}
