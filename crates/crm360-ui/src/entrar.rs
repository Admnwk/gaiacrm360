// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A entrada e a troca da senha provisoria.

use crm360_tipos::acesso::{AvisoEntrada, Entrar as PedidoEntrar, Eu, SessaoAberta, TrocaSenha};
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
    // so' o proprio computador do servidor ouve "a senha esta na janela"; erro na leitura = sem aviso
    let aviso_senha = use_resource(move || async move {
        api.ler::<AvisoEntrada>("/sessao/aviso")
            .await
            .is_ok_and(|a| a.senha_na_janela)
    });

    let entrar = move |e: FormEvent| async move {
        e.prevent_default();
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        // a sessao de um "Sair" sem conexao acaba antes: senao a proxima abertura derrubaria a nova
        if let Err(e) = api.refazer_saida().await {
            erro.set(Some(e));
            enviando.set(false);
            return;
        }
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
                if aviso_senha() == Some(true) {
                    div { class: "aviso", id: "aviso-senha-janela", role: "note", {t("entrar.senha_na_janela")} }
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
                crate::parear::TrocarServidor {}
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
    let atual = use_signal(String::new);
    let nova = use_signal(String::new);
    let repetida = use_signal(String::new);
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
    let sair = move |_| api.sair();

    let geral = erro().filter(|e| e.campos.is_empty());
    rsx! {
        div { class: "centro",
            form { class: "cartao estreito", id: "trocar", onsubmit: trocar,
                h1 { {t("troca.titulo")} }
                p { class: "suave", {t("troca.explica").replace("{nome}", &eu.nome)} }
                CamposDaSenha { prefixo: "", rotulo_atual: t("troca.atual"), atual, nova, repetida, erro, tentou }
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

/// A senha atual, a nova e a repeticao, com os erros de cada campo. `prefixo` vai na frente dos ids: a troca da
/// senha provisoria usa os ids sem prefixo; as preferencias, `pref-`.
#[component]
pub(crate) fn CamposDaSenha(
    prefixo: &'static str,
    rotulo_atual: &'static str,
    atual: Signal<String>,
    nova: Signal<String>,
    repetida: Signal<String>,
    erro: Signal<Option<ErroApi>>,
    tentou: Signal<bool>,
) -> Element {
    let (mut atual, mut nova, mut repetida) = (atual, nova, repetida);
    let e = erro();
    let do_campo = |c: &str| e.as_ref().and_then(|e| e.do_campo(c)).map(str::to_string);
    let erro_atual = do_campo("atual");
    let erro_nova = do_campo("nova");
    let nao_confere = tentou() && !repeticao_confere(&nova(), &repetida());
    rsx! {
        label { class: "campo",
            span { {rotulo_atual} }
            input {
                id: "{prefixo}atual",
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
                id: "{prefixo}nova",
                r#type: "password",
                autocomplete: "new-password",
                required: true,
                value: "{nova}",
                oninput: move |e| nova.set(e.value()),
            }
            small { class: "legenda", {t("troca.regra")} }
            if let Some(m) = erro_nova { small { class: "erro-campo", id: "{prefixo}erro-nova", "{m}" } }
        }
        label { class: "campo",
            span { {t("troca.repetir")} }
            input {
                id: "{prefixo}repetida",
                r#type: "password",
                autocomplete: "new-password",
                required: true,
                value: "{repetida}",
                oninput: move |e| repetida.set(e.value()),
            }
            if nao_confere { small { class: "erro-campo", id: "{prefixo}erro-repetida", {t("troca.nao_confere")} } }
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
