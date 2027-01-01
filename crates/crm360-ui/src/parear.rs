// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O pareamento do aplicativo do celular com o servidor da loja: a pessoa digita o endereco e o codigo que a tela
//! "Uso pela rede" do computador mostra. Sem o codigo certo o aplicativo nao conversa com ninguem (quem estiver no
//! meio da rede nao se passa pelo servidor). Ou le os dois do QR da mesma tela, pela camera.

use crm360_tipos::rede::ler_texto_do_qr;
use dioxus::prelude::*;

use crate::api::{self, ErroApi, Situacao};
use crate::camera::{Camera, ModoCamera};
use crate::confirmar::Confirmar;
use crate::entrar::Falha;
use crate::plataforma;
use crate::textos::t;
use crate::Tentativa;

#[component]
pub(crate) fn Parear(aviso: Option<ErroApi>) -> Element {
    let mut situacao = use_context::<Signal<Situacao>>();
    let mut tentativa = use_context::<Signal<Tentativa>>();
    let mut endereco = use_signal(String::new);
    let mut codigo = use_signal(String::new);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(move || aviso);

    let mut camera = use_signal(|| false);

    let fazer = move || async move {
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
    let parear = move |ev: FormEvent| async move {
        ev.prevent_default();
        fazer().await;
    };
    // o QR lido preenche os dois campos (a pessoa ve o que entrou) e pareia de uma vez
    let lido = move |texto: String| async move {
        camera.set(false);
        if let Some((end, cod)) = ler_texto_do_qr(&texto) {
            endereco.set(end);
            codigo.set(cod);
            fazer().await;
        }
    };

    rsx! {
        div { class: "centro",
            form { class: "cartao estreito", id: "parear", onsubmit: parear,
                div { class: "marca grande", b { "360" } }
                h1 { {t("parear.titulo")} }
                p { class: "suave", {t("parear.explica")} }
                if plataforma::CAMERA {
                    button {
                        r#type: "button",
                        class: "botao cheio largo",
                        id: "parear-qr",
                        disabled: enviando(),
                        onclick: move |_| camera.set(true),
                        {t("parear.ler_qr")}
                    }
                    p { class: "legenda centro-texto", {t("parear.ou_digite")} }
                }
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
                    class: if plataforma::CAMERA { "botao contorno largo" } else { "botao cheio largo" },
                    id: "botao-parear",
                    r#type: "submit",
                    disabled: enviando(),
                    if enviando() { {t("parear.pareando")} } else { {t("parear.parear")} }
                }
            }
        }
        if camera() {
            Camera {
                modo: ModoCamera::Pareamento,
                pronto: lido,
                fechar: move |_| camera.set(false),
            }
        }
    }
}

/// "Trocar de servidor", so' no aplicativo (no navegador o servidor e' o endereco da pagina).
#[component]
pub(crate) fn TrocarServidor() -> Element {
    let api = api::use_api();
    let mut perguntando = use_signal(|| false);
    if !api::NO_APP {
        return rsx! {};
    }
    rsx! {
        if perguntando() {
            Confirmar {
                marca: "trocar-servidor",
                pergunta: t("parear.trocar_pergunta"),
                sim: t("parear.trocar"),
                desistiu: move |_| perguntando.set(false),
                confirmou: move |_| api.trocar_servidor(),
            }
        } else {
            button {
                class: "link",
                id: "trocar-servidor",
                r#type: "button",
                onclick: move |_| perguntando.set(true),
                {t("parear.trocar")}
            }
        }
    }
}
