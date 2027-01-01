// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O uso pela equipe a partir de outros computadores da rede: o administrador liga, escolhe a porta, ve os enderecos
//! para a equipe e baixa a autoridade desta instalacao (com a impressao digital para conferir e o passo a passo de
//! instalar em cada computador e celular).

use crm360_tipos::acesso::Permissao;
use crm360_tipos::rede::{codigo_de_pareamento, texto_do_qr, ConfigRede, EstadoRede};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo, ILEGIVEL};
use crate::entrar::Falha;
use crate::qr::Qr;
use crate::textos::t;
use crate::use_eu;

/// O que a tela diz do estado agora.
pub(crate) fn situacao(e: &EstadoRede) -> &'static str {
    match (e.em_uso, e.reiniciar, e.config.ligado) {
        (_, true, true) => t("rede.reiniciar_ligar"),
        (_, true, false) => t("rede.reiniciar_desligar"),
        (true, false, _) if e.enderecos.is_empty() => t("rede.em_uso_sem_rede"),
        (true, false, _) => t("rede.em_uso"),
        (false, false, _) => t("rede.desligado"),
    }
}

#[component]
pub(crate) fn UsoPelaRede() -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_signal(|| 0u32);
    // fora do editor: depois de um conflito ele nasce de novo com o gravado, e a pessoa ainda le o porque
    let erro = use_signal(|| None::<ErroApi>);
    let estado = use_resource(move || async move {
        let _ = recarga();
        api.ler::<EstadoRede>("/rede").await
    });
    if !eu.perfil.pode(Permissao::UsuarioGerir) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("rede.sem_acesso")} }
            }
        };
    }
    let atual = estado.read().clone();
    rsx! {
        div { class: "cabeca",
            div {
                h1 { {t("rede.titulo")} }
                p { class: "suave", {t("rede.explica")} }
            }
        }
        match atual {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) if e.codigo == ILEGIVEL => rsx! {
                div { class: "cartao", Falha { erro: e } p { class: "legenda", {t("geral.refazer_config")} } }
                EditorRede { e: EstadoRede::default(), refazer: true, recarga, erro }
            },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(e)) => rsx! {
                for x in [e.clone()] {
                    EditorRede { key: "{x.config.rev}", e: x, refazer: false, recarga, erro }
                }
                Aplicativo { e: e.clone() }
                Autoridade { e }
            },
        }
    }
}

#[component]
fn EditorRede(
    e: EstadoRede,
    refazer: bool,
    recarga: Signal<u32>,
    erro: Signal<Option<ErroApi>>,
) -> Element {
    let api = use_api();
    let mut recarga = recarga;
    let mut ligado = use_signal(|| e.config.ligado);
    let mut porta = use_signal(|| e.config.porta);
    let mut erro = erro;
    let mut enviando = use_signal(|| false);
    let mut refazendo = use_signal(|| refazer);
    // o que esta gravado, com a revisao: salvar de novo antes de a tela reler nao briga com a propria gravacao
    let mut gravada = use_signal(|| e.config);
    let pedido = move || ConfigRede {
        ligado: ligado(),
        porta: porta(),
        rev: gravada().rev,
    };
    let mudou = refazendo() || pedido() != gravada();
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .enviar::<EstadoRede, _>(Metodo::Put, "/rede", &pedido())
            .await
        {
            Ok(g) => {
                gravada.set(g.config);
                refazendo.set(false);
                recarga += 1;
            }
            Err(x) => {
                if x.status == 409 {
                    recarga += 1;
                }
                erro.set(Some(x));
            }
        }
        enviando.set(false);
    };
    let x = erro();
    let erro_porta = x
        .as_ref()
        .and_then(|x| x.do_campo("porta").map(str::to_string));
    let geral = x.clone().and_then(|x| x.sem_caixa(&["porta"]));
    rsx! {
        section { class: "cartao", id: "rede-config",
            label { class: "marcar",
                input { r#type: "checkbox", id: "rede-ligado", checked: ligado(), onchange: move |ev| ligado.set(ev.checked()) }
                b { {t("rede.ligado")} }
            }
            label { class: "campo",
                span { {t("rede.porta")} }
                input { id: "rede-porta", r#type: "number", min: "1024", max: "65535", value: "{porta}",
                    oninput: move |ev| porta.set(ev.value().trim().parse().unwrap_or(0)) }
                small { class: "legenda", {t("rede.porta_explica")} }
                if let Some(m) = erro_porta { small { class: "erro-campo", id: "erro-porta", "{m}" } }
            }
            if let Some(g) = geral { Falha { erro: g } }
            div { class: "acoes",
                button { r#type: "button", class: "botao cheio", id: "rede-salvar", disabled: enviando() || !mudou,
                    onclick: salvar, {t("avisos.salvar")} }
            }
            // sem o gravado, nao se sabe dizer o que esta valendo
            if !refazer {
                p { class: if e.reiniciar { "aviso" } else { "legenda" }, id: "rede-situacao", role: "status",
                    "data-em-uso": if e.em_uso { "sim" } else { "nao" },
                    "data-reiniciar": if e.reiniciar { "sim" } else { "nao" },
                    {situacao(&e)}
                }
            }
            if e.em_uso && !e.enderecos.is_empty() {
                ul { class: "lista-simples", id: "rede-enderecos",
                    for end in e.enderecos.iter() {
                        li { key: "{end}", code { "{end}" } }
                    }
                }
                p { class: "legenda", {t("rede.ip_fixo")} }
            }
        }
    }
}

/// O que o aplicativo do celular pede para parear: um endereco da lista e o codigo (o comeco da impressao digital).
#[component]
fn Aplicativo(e: EstadoRede) -> Element {
    if e.impressao.is_empty() {
        return rsx! {};
    }
    let codigo = codigo_de_pareamento(&e.impressao);
    rsx! {
        section { class: "cartao", id: "rede-app",
            h2 { {t("rede.app_titulo")} }
            if e.em_uso && !e.enderecos.is_empty() {
                p { class: "suave", {t("rede.app_explica")} }
                ul { class: "lista-simples", id: "rede-app-enderecos",
                    for end in e.enderecos.iter() {
                        li { key: "{end}", code { {end.trim_start_matches("https://")} } }
                    }
                }
                p { class: "legenda", {t("rede.app_codigo")} }
                code { class: "codigo-grande", id: "rede-codigo", "{codigo}" }
                p { class: "legenda", {t("rede.app_qr")} }
                div { class: "qr-lista", id: "rede-qr",
                    for end in e.enderecos.iter() {
                        figure { class: "qr-item", key: "{end}",
                            Qr {
                                texto: texto_do_qr(end, &e.impressao),
                                rotulo: t("rede.qr_rotulo").replace("{endereco}", end.trim_start_matches("https://")),
                            }
                            figcaption { code { {end.trim_start_matches("https://")} } }
                        }
                    }
                }
            } else {
                p { class: "legenda", id: "rede-app-ligar", {t("rede.app_ligar")} }
            }
        }
    }
}

#[component]
fn Autoridade(e: EstadoRede) -> Element {
    rsx! {
        section { class: "cartao", id: "rede-autoridade",
            h2 { {t("rede.autoridade")} }
            p { class: "suave", {t("rede.autoridade_explica")} }
            if e.impressao.is_empty() {
                p { class: "legenda", id: "rede-sem-autoridade", {t("rede.autoridade_ainda_nao")} }
            } else {
                div { class: "acoes",
                    crate::arquivo::LinkDeArquivo { class: "botao contorno", id: "rede-baixar", caminho: "/api/v1/rede/autoridade.crt",
                        nome: "gaiacrm360-autoridade.crt", {t("rede.baixar")} }
                }
                p { class: "legenda", {t("rede.impressao")} }
                code { class: "texto-livre", id: "rede-impressao", "{e.impressao}" }
                h3 { {t("rede.passo_titulo")} }
                ol {
                    li { {t("rede.passo_baixar")} }
                    li { {t("rede.passo_windows")} }
                    li { {t("rede.passo_android")} }
                    li { {t("rede.passo_iphone")} }
                    li { {t("rede.passo_abrir")} }
                }
                p { class: "legenda", {t("rede.so_rede_interna")} }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn e(em_uso: bool, reiniciar: bool, ligado: bool, enderecos: &[&str]) -> EstadoRede {
        EstadoRede {
            config: ConfigRede {
                ligado,
                ..ConfigRede::default()
            },
            em_uso,
            enderecos: enderecos.iter().map(|s| s.to_string()).collect(),
            impressao: String::new(),
            reiniciar,
        }
    }

    #[test]
    fn a_situacao_diz_o_que_fazer() {
        assert_eq!(situacao(&e(false, false, false, &[])), t("rede.desligado"));
        assert_eq!(
            situacao(&e(false, true, true, &[])),
            t("rede.reiniciar_ligar")
        );
        assert_eq!(
            situacao(&e(true, true, false, &["x"])),
            t("rede.reiniciar_desligar")
        );
        assert_eq!(situacao(&e(true, false, true, &["x"])), t("rede.em_uso"));
        assert_eq!(
            situacao(&e(true, false, true, &[])),
            t("rede.em_uso_sem_rede")
        );
    }
}
