// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O fuso horario da organizacao: o administrador escolhe na lista, e vale na hora.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::fuso::{FusoDaOrganizacao, FUSOS};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo, ILEGIVEL};
use crate::entrar::Falha;
use crate::textos::t;
use crate::use_eu;

/// O nome do fuso, com os estados dele.
fn nome_do_fuso(minutos: i32) -> &'static str {
    match minutos {
        -120 => t("fuso.noronha"),
        -180 => t("fuso.brasilia"),
        -240 => t("fuso.amazonas"),
        -300 => t("fuso.acre"),
        _ => t("fuso.escolha"),
    }
}

#[component]
pub(crate) fn FusoHorario() -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_signal(|| 0u32);
    // fora do editor: depois de um conflito ele nasce de novo com o gravado, e a pessoa ainda le o porque
    let erro = use_signal(|| None::<ErroApi>);
    let gravado = use_signal(|| false);
    let pode = eu.perfil.pode(Permissao::UsuarioGerir);
    let atual = use_resource(move || async move {
        // CALADO-OK: so' liga a leitura ao contador; quem falha e' o pedido abaixo, e a tela mostra
        let _ = recarga();
        let lido = api.ler::<FusoDaOrganizacao>("/fuso").await;
        // mudado por outro, ou gravado sem a resposta chegar: esta tela tambem passa a ele
        if let Ok(f) = &lido {
            api.mudou_o_fuso(f.minutos);
        }
        lido
    });
    if !pode {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("fuso.sem_acesso")} }
            }
        };
    }
    let atual = atual.read().clone();
    rsx! {
        div { class: "cabeca",
            div {
                h1 { {t("fuso.titulo")} }
                p { class: "suave", {t("fuso.explica")} }
            }
        }
        match atual {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) if e.codigo == ILEGIVEL => rsx! {
                div { class: "cartao", Falha { erro: e } p { class: "legenda", {t("geral.refazer_config")} } }
                Editor { f: FusoDaOrganizacao::default(), refazer: true, recarga, erro, gravado }
            },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(f)) => rsx! {
                for f in [f] {
                    Editor { key: "{f.rev}", f, refazer: false, recarga, erro, gravado }
                }
            },
        }
    }
}

#[component]
fn Editor(
    f: FusoDaOrganizacao,
    refazer: bool,
    recarga: Signal<u32>,
    erro: Signal<Option<ErroApi>>,
    gravado: Signal<bool>,
) -> Element {
    let api = use_api();
    let (mut recarga, mut erro, mut gravado) = (recarga, erro, gravado);
    let mut minutos = use_signal(|| f.minutos);
    let mut enviando = use_signal(|| false);
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        gravado.set(false);
        let pedido = FusoDaOrganizacao {
            minutos: minutos(),
            rev: f.rev,
        };
        match api
            .enviar_e(
                Metodo::Put,
                "/fuso",
                &pedido,
                move |g: &FusoDaOrganizacao| {
                    api.mudou_o_fuso(g.minutos);
                },
            )
            .await
        {
            Ok(_) => {
                gravado.set(true);
                recarga += 1;
            }
            Err(e) => {
                if e.status == 409 || e.incerto() {
                    recarga += 1;
                }
                erro.set(Some(e));
            }
        }
        enviando.set(false);
    };
    rsx! {
        section { class: "cartao", id: "fuso-config",
            label { class: "campo",
                span { {t("fuso.campo")} }
                select { id: "fuso-escolha",
                    onchange: move |ev| {
                        if let Ok(m) = ev.value().parse() {
                            minutos.set(m);
                            gravado.set(false);
                        }
                    },
                    for m in FUSOS {
                        option { value: "{m}", selected: minutos() == m, {nome_do_fuso(m)} }
                    }
                }
                small { class: "legenda", {t("fuso.muda_o_que")} }
            }
            if let Some(e) = erro() { Falha { erro: e } }
            if gravado() { div { class: "aviso ok", role: "status", id: "fuso-gravado", {t("fuso.gravado")} } }
            div { class: "acoes",
                button { r#type: "button", class: "botao cheio", id: "fuso-salvar",
                    disabled: enviando() || (!refazer && minutos() == f.minutos),
                    onclick: salvar, {t("avisos.salvar")} }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn todo_fuso_da_lista_tem_nome() {
        for m in FUSOS {
            assert_ne!(nome_do_fuso(m), t("fuso.escolha"), "{m}");
            assert!(nome_do_fuso(m).contains(&format!("UTC−{}", -m / 60)), "{m}");
        }
    }
}
