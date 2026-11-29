// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A busca global do topo: procura pessoa por nome, documento, telefone ou e-mail pela mesma rota da lista de
//! Pessoas (a mesma mascara e o mesmo registro de quem viu). A tecla "/" fora de campo de texto leva o foco para ela;
//! setas escolhem, Enter abre a ficha e Esc fecha.

use crm360_tipos::pessoa::{Pagina, PessoaResumo};
use dioxus::prelude::*;

use crate::api::{esperar, use_api, ErroApi};
use crate::formato::{classe_do_estagio, codificar, nome_do_estagio};
use crate::icones::{Icone, NomeIcone};
use crate::textos::t;
use crate::Rota;

/// Quantos resultados a lista mostra.
const LIMITE: usize = 8;

/// Com menos de 2 letras a busca acharia quase todo mundo: nao busca.
pub(crate) fn deve_buscar(texto: &str) -> bool {
    texto.trim().chars().count() >= 2
}

/// A tecla leva o foco para a busca: so' a "/" e so' fora de campo de texto (dentro de um, e' a barra que a pessoa
/// esta digitando).
pub(crate) fn atalho_da_busca(tecla: &str, alvo_editavel: bool) -> bool {
    tecla == "/" && !alvo_editavel
}

/// O ouvinte da tecla no documento, ligado uma vez so' por pagina.
#[cfg(target_arch = "wasm32")]
fn ouvir_a_barra() {
    use std::cell::Cell;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;

    thread_local! {
        static LIGADO: Cell<bool> = const { Cell::new(false) };
    }
    if LIGADO.with(|l| l.replace(true)) {
        return;
    }
    let Some(documento) = web_sys::window().and_then(|j| j.document()) else {
        return;
    };
    let ouvinte =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |e: web_sys::KeyboardEvent| {
            // AltGr chega como Ctrl+Alt no Windows, e e' um dos jeitos de digitar a barra no teclado ABNT2
            let altgr = e.ctrl_key() && e.alt_key();
            if e.meta_key() || ((e.ctrl_key() || e.alt_key()) && !altgr) {
                return;
            }
            let Some(documento) = web_sys::window().and_then(|j| j.document()) else {
                return;
            };
            // com uma folha aberta, a busca ficaria escondida atras dela
            if documento.query_selector(".veu").ok().flatten().is_some() {
                return;
            }
            let editavel = e
                .target()
                .and_then(|alvo| alvo.dyn_into::<web_sys::Element>().ok())
                .is_some_and(|el| {
                    matches!(
                        el.tag_name().to_ascii_lowercase().as_str(),
                        "input" | "textarea" | "select"
                    ) || el
                        .dyn_ref::<web_sys::HtmlElement>()
                        .is_some_and(|h| h.is_content_editable())
                });
            if atalho_da_busca(&e.key(), editavel) {
                e.prevent_default();
                crate::focar("busca-global");
            }
        });
    let _ = documento.add_event_listener_with_callback("keydown", ouvinte.as_ref().unchecked_ref());
    // vive enquanto a pagina viver
    ouvinte.forget();
}

#[cfg(not(target_arch = "wasm32"))]
fn ouvir_a_barra() {
    // fora do navegador nao ha' teclado para ouvir
    let _ = atalho_da_busca;
}

#[component]
pub(crate) fn BuscaGlobal() -> Element {
    let api = use_api();
    let navegador = use_navigator();
    let mut texto = use_signal(String::new);
    let mut aberta = use_signal(|| false);
    let mut marcado = use_signal(|| 0_usize);
    // cada letra abre uma geracao nova; a resposta de uma geracao velha e' descartada quando chega
    let mut geracao = use_signal(|| 0_u32);
    let mut resultado = use_signal(|| None::<Result<Vec<PessoaResumo>, ErroApi>>);
    use_hook(ouvir_a_barra);

    let mut buscar = move |valor: String| {
        let g = geracao.peek().wrapping_add(1);
        geracao.set(g);
        marcado.set(0);
        aberta.set(true);
        resultado.set(None);
        let pronto = deve_buscar(&valor);
        texto.set(valor.clone());
        if !pronto {
            return;
        }
        spawn(async move {
            esperar(300).await;
            if *geracao.peek() != g {
                return;
            }
            let caminho = format!("/pessoas?limite={LIMITE}&texto={}", codificar(valor.trim()));
            let r = api
                .ler::<Pagina<PessoaResumo>>(&caminho)
                .await
                .map(|p| p.itens.into_iter().take(LIMITE).collect());
            if *geracao.peek() == g {
                resultado.set(Some(r));
            }
        });
    };
    let mut abrir = move |id: i64| {
        aberta.set(false);
        texto.set(String::new());
        resultado.set(None);
        navegador.push(Rota::Ficha { id });
    };
    let itens: Vec<PessoaResumo> = match &*resultado.read() {
        Some(Ok(v)) => v.clone(),
        _ => Vec::new(),
    };
    let total = itens.len();
    let mostrar = aberta() && deve_buscar(&texto());
    let ativo = (mostrar && total > 0).then(|| format!("busca-item-{}", marcado().min(total - 1)));
    let ids: Vec<i64> = itens.iter().map(|p| p.id).collect();

    rsx! {
        div { class: "busca-global", role: "search",
            label { class: "so-leitor", r#for: "busca-global", {t("busca.rotulo")} }
            Icone { nome: NomeIcone::Buscar }
            input {
                id: "busca-global",
                r#type: "search",
                placeholder: t("busca.dica"),
                autocomplete: "off",
                role: "combobox",
                "aria-autocomplete": "list",
                "aria-controls": "busca-resultados",
                "aria-expanded": if mostrar { "true" } else { "false" },
                "aria-activedescendant": ativo.clone().unwrap_or_default(),
                value: "{texto}",
                oninput: move |e| buscar(e.value()),
                onfocus: move |_| aberta.set(true),
                onkeydown: move |e: KeyboardEvent| match e.key() {
                    Key::ArrowDown if total > 0 => {
                        e.prevent_default();
                        marcado.set((marcado() + 1).min(total - 1));
                    }
                    Key::ArrowUp if total > 0 => {
                        e.prevent_default();
                        marcado.set(marcado().saturating_sub(1));
                    }
                    // com a lista fechada, Enter nao abre o que nao se ve
                    Key::Enter if mostrar => {
                        if let Some(id) = ids.get(marcado()) {
                            e.prevent_default();
                            abrir(*id);
                        }
                    }
                    Key::Escape => aberta.set(false),
                    _ => {}
                },
            }
            if mostrar {
                div { class: "veu-menu", onclick: move |_| aberta.set(false) }
                ul { class: "menu resultados-busca", id: "busca-resultados", role: "listbox",
                    match &*resultado.read() {
                        None => rsx! { li { class: "nota-busca suave", role: "presentation", {t("busca.buscando")} } },
                        Some(Err(_)) => rsx! { li { class: "nota-busca t-perigo", role: "presentation", {t("busca.erro")} } },
                        Some(Ok(v)) if v.is_empty() => rsx! { li { class: "nota-busca suave", role: "presentation", {t("busca.nada")} } },
                        Some(Ok(_)) => rsx! {
                            for (i, p) in itens.iter().enumerate() {
                                li {
                                    key: "{p.id}",
                                    id: "busca-item-{i}",
                                    class: if i == marcado() { "item-menu marcado" } else { "item-menu" },
                                    role: "option",
                                    "aria-selected": if i == marcado() { "true" } else { "false" },
                                    "data-pessoa": "{p.id}",
                                    onmousedown: move |e| e.prevent_default(),
                                    onclick: {
                                        let id = p.id;
                                        move |_| abrir(id)
                                    },
                                    span { class: "nome-busca", "{p.nome}" }
                                    span { class: "pilula {classe_do_estagio(p.estagio)}", {nome_do_estagio(p.estagio)} }
                                }
                            }
                        },
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn busca_so_com_dois_caracteres() {
        for curto in ["a", "  a ", ""] {
            assert!(!deve_buscar(curto), "{curto:?}");
        }
        for bom in ["an", " 34 "] {
            assert!(deve_buscar(bom), "{bom:?}");
        }
    }

    #[test]
    fn barra_so_foca_a_busca_fora_de_campo() {
        assert!(atalho_da_busca("/", false));
        assert!(!atalho_da_busca("/", true));
        assert!(!atalho_da_busca("a", false));
    }
}
