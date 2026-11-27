// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A entrada e a troca da senha provisoria.

use crm360_tipos::acesso::{Entrar as PedidoEntrar, Eu, SessaoAberta, TrocaSenha};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo, Situacao};
use crate::textos::t;

#[component]
pub(crate) fn Entrar(aviso: Option<String>) -> Element {
    let api = use_api();
    let mut situacao = use_context::<Signal<Situacao>>();
    let mut login = use_signal(String::new);
    let mut senha = use_signal(String::new);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);

    let entrar = move |e: FormEvent| async move {
        e.prevent_default();
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let pedido = PedidoEntrar {
            login: login(),
            senha: senha(),
        };
        match api
            .enviar::<SessaoAberta, _>(Metodo::Post, "/sessao", &pedido)
            .await
        {
            Ok(aberta) => {
                // o token fica no cookie HttpOnly que o servidor gravou; a tela nao guarda nada
                senha.set(String::new());
                situacao.set(Situacao::Dentro(aberta.eu));
            }
            Err(e) => {
                senha.set(String::new());
                erro.set(Some(e));
            }
        }
        enviando.set(false);
    };

    rsx! {
        div { class: "centro",
            form { class: "cartao estreito", id: "entrar", onsubmit: entrar,
                div { class: "marca grande", b { "360" } }
                h1 { {t("entrar.titulo")} }
                if let Some(a) = aviso {
                    div { class: "aviso", id: "aviso", "{a}" }
                }
                label { class: "campo",
                    span { {t("entrar.login")} }
                    input {
                        id: "login",
                        name: "username",
                        autocomplete: "username",
                        autocapitalize: "none",
                        spellcheck: "false",
                        required: true,
                        value: "{login}",
                        oninput: move |e| login.set(e.value()),
                    }
                }
                label { class: "campo",
                    span { {t("entrar.senha")} }
                    input {
                        id: "senha",
                        r#type: "password",
                        name: "password",
                        autocomplete: "current-password",
                        required: true,
                        value: "{senha}",
                        oninput: move |e| senha.set(e.value()),
                    }
                }
                if let Some(e) = erro() {
                    Falha { erro: e }
                }
                button {
                    class: "botao cheio largo",
                    id: "botao-entrar",
                    r#type: "submit",
                    disabled: enviando(),
                    if enviando() { {t("entrar.entrando")} } else { {t("entrar.entrar")} }
                }
                p { class: "legenda", {t("entrar.esqueci")} }
            }
        }
    }
}

/// A nova senha confere com a repeticao (o resto da politica quem decide e' o servidor).
pub(crate) fn repeticao_confere(nova: &str, repetida: &str) -> bool {
    !nova.is_empty() && nova == repetida
}

#[component]
pub(crate) fn TrocarSenha(eu: Eu) -> Element {
    let api = use_api();
    let mut situacao = use_context::<Signal<Situacao>>();
    let mut atual = use_signal(String::new);
    let mut nova = use_signal(String::new);
    let mut repetida = use_signal(String::new);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut tentou = use_signal(|| false);

    let trocar = move |e: FormEvent| async move {
        e.prevent_default();
        tentou.set(true);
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
                if let Situacao::Dentro(eu) = &mut *situacao.write() {
                    eu.trocar_senha = false;
                }
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let sair = move |_| async move {
        let _ = api.fazer::<()>(Metodo::Delete, "/sessao", None).await;
        situacao.set(Situacao::Fora { aviso: None });
    };

    let e = erro();
    let do_campo = |c: &str| e.as_ref().and_then(|e| e.do_campo(c)).map(str::to_string);
    let erro_atual = do_campo("atual");
    let erro_nova = do_campo("nova");
    let geral = e.clone().filter(|e| e.campos.is_empty());
    let nao_confere = tentou() && !repeticao_confere(&nova(), &repetida());
    rsx! {
        div { class: "centro",
            form { class: "cartao estreito", id: "trocar", onsubmit: trocar,
                h1 { {t("troca.titulo")} }
                p { class: "suave", {t("troca.explica").replace("{nome}", &eu.nome)} }
                label { class: "campo",
                    span { {t("troca.atual")} }
                    input {
                        id: "atual",
                        r#type: "password",
                        autocomplete: "current-password",
                        required: true,
                        value: "{atual}",
                        oninput: move |e| atual.set(e.value()),
                    }
                    if let Some(m) = erro_atual { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("troca.nova")} }
                    input {
                        id: "nova",
                        r#type: "password",
                        autocomplete: "new-password",
                        required: true,
                        value: "{nova}",
                        oninput: move |e| nova.set(e.value()),
                    }
                    small { class: "legenda", {t("troca.regra")} }
                    if let Some(m) = erro_nova { small { class: "erro-campo", id: "erro-nova", "{m}" } }
                }
                label { class: "campo",
                    span { {t("troca.repetir")} }
                    input {
                        id: "repetida",
                        r#type: "password",
                        autocomplete: "new-password",
                        required: true,
                        value: "{repetida}",
                        oninput: move |e| repetida.set(e.value()),
                    }
                    if nao_confere { small { class: "erro-campo", id: "erro-repetida", {t("troca.nao_confere")} } }
                }
                if let Some(e) = geral {
                    Falha { erro: e }
                }
                div { class: "acoes fim",
                    button { class: "botao", r#type: "button", onclick: sair, {t("casca.sair")} }
                    button {
                        class: "botao cheio",
                        id: "botao-trocar",
                        r#type: "submit",
                        disabled: enviando(),
                        {t("troca.trocar")}
                    }
                }
            }
        }
    }
}

/// Um erro para ler, com o codigo do pedido para quem atende achar no registro do servidor.
#[component]
pub(crate) fn Falha(erro: ErroApi) -> Element {
    rsx! {
        div { class: "falha", role: "alert",
            span { "{erro.mensagem}" }
            if !erro.id.is_empty() {
                small { class: "legenda", {t("erro.codigo").replace("{id}", &erro.id)} }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::repeticao_confere;

    #[test]
    fn a_repeticao_tem_de_ser_igual_e_nao_vazia() {
        assert!(!repeticao_confere("", ""));
        assert!(!repeticao_confere("uma frase longa", "uma frase longA"));
        assert!(repeticao_confere("uma frase longa", "uma frase longa"));
    }
}
