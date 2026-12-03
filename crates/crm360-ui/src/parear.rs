// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pareamento do aplicativo do celular com o servidor da loja: a pessoa digita o endereco e o codigo que a tela
//! "Uso pela rede" do computador mostra. Sem o codigo certo o aplicativo nao conversa com ninguem (quem estiver no
//! meio da rede nao se passa pelo servidor).

use dioxus::prelude::*;

use crate::api::{self, ErroApi, Situacao};
use crate::entrar::Falha;
use crate::textos::t;
use crate::Tentativa;

#[component]
pub(crate) fn Parear() -> Element {
    let mut situacao = use_context::<Signal<Situacao>>();
    let mut tentativa = use_context::<Signal<Tentativa>>();
    let mut endereco = use_signal(String::new);
    let mut codigo = use_signal(String::new);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);

    let parear = move |e: FormEvent| async move {
        e.prevent_default();
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api::parear(&endereco(), &codigo()).await {
            Ok(()) => {
                situacao.set(Situacao::Conferindo);
                tentativa.write().0 += 1;
            }
            Err(x) => erro.set(Some(x)),
        }
        enviando.set(false);
    };

    rsx! {
        div { class: "centro",
            form { class: "cartao estreito", id: "parear", onsubmit: parear,
                div { class: "marca grande", b { "360" } }
                h1 { {t("parear.titulo")} }
                p { class: "suave", {t("parear.explica")} }
                label { class: "campo",
                    span { {t("parear.endereco")} }
                    input {
                        id: "parear-endereco",
                        inputmode: "url",
                        autocapitalize: "none",
                        autocomplete: "off",
                        spellcheck: "false",
                        placeholder: "192.168.0.10:8361",
                        required: true,
                        value: "{endereco}",
                        oninput: move |e| endereco.set(e.value()),
                    }
                }
                label { class: "campo",
                    span { {t("parear.codigo")} }
                    input {
                        id: "parear-codigo",
                        class: "codigo-digitado",
                        autocapitalize: "characters",
                        autocomplete: "off",
                        spellcheck: "false",
                        placeholder: "AB12 CD34 EF56 7890",
                        value: "{codigo}",
                        oninput: move |e| codigo.set(e.value()),
                    }
                    small { class: "legenda", {t("parear.codigo_explica")} }
                }
                if let Some(x) = erro() {
                    Falha { erro: x }
                }
                button {
                    class: "botao cheio largo",
                    id: "botao-parear",
                    r#type: "submit",
                    disabled: enviando(),
                    if enviando() { {t("parear.pareando")} } else { {t("parear.parear")} }
                }
            }
        }
    }
}

/// "Trocar de servidor", so' no aplicativo (no navegador o servidor e' o endereco da pagina).
#[component]
pub(crate) fn TrocarServidor() -> Element {
    let mut situacao = use_context::<Signal<Situacao>>();
    if !api::NO_APP {
        return rsx! {};
    }
    rsx! {
        button {
            class: "link",
            id: "trocar-servidor",
            r#type: "button",
            onclick: move |_| {
                api::esquecer_servidor();
                situacao.set(Situacao::Parear);
            },
            {t("parear.trocar")}
        }
    }
}
