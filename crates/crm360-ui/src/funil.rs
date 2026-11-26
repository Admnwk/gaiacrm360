// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Quadro do funil com arrastar por eventos de ponteiro, que valem para mouse, toque e caneta.
//!
//! O arrastar nativo do navegador nao e' usado: ele nao dispara com o dedo. O cartao recebe `pointerdown`, o
//! quadro acompanha `pointermove` e, no `pointerup`, a coluna de destino e' a que esta sob o ponteiro.

use crate::reais;
use dioxus::prelude::*;

const ETAPAS: [&str; 5] = ["Novo", "Qualificado", "Proposta", "Negociação", "Ganho"];

#[derive(Clone, PartialEq)]
struct Negocio {
    id: u32,
    titulo: &'static str,
    pessoa: &'static str,
    centavos: i64,
    etapa: usize,
}

#[derive(Clone, Copy, PartialEq)]
struct Arraste {
    id: u32,
    x: f64,
    y: f64,
}

fn negocios_iniciais() -> Vec<Negocio> {
    let n = |id, titulo, pessoa, centavos, etapa| Negocio {
        id,
        titulo,
        pessoa,
        centavos,
        etapa,
    };
    vec![
        n(1, "Kit de inauguração", "Caio Duarte", 280_000, 0),
        n(2, "Plano mensal", "Lívia Antunes", 190_000, 0),
        n(3, "Reforma da fachada", "Oficina Dois Irmãos", 1_150_000, 1),
        n(4, "Uniformes de inverno", "Helena Prado", 640_000, 2),
        n(5, "Renovação anual", "Padaria Aurora", 870_000, 2),
        n(6, "Frota de entrega", "Mercado Teles", 2_200_000, 3),
    ]
}

/// A soma, em centavos, dos negocios de uma etapa.
fn total_da_etapa(negocios: &[Negocio], etapa: usize) -> i64 {
    negocios
        .iter()
        .filter(|n| n.etapa == etapa)
        .map(|n| n.centavos)
        .sum()
}

/// Move o negocio para a etapa; devolve `false` se o negocio nao existe ou a etapa e' invalida.
fn mover(negocios: &mut [Negocio], id: u32, etapa: usize) -> bool {
    if etapa >= ETAPAS.len() {
        return false;
    }
    match negocios.iter_mut().find(|n| n.id == id) {
        Some(n) => {
            n.etapa = etapa;
            true
        }
        None => false,
    }
}

/// A etapa da coluna que esta sob o ponto da janela, lida do atributo `data-etapa`.
#[cfg(target_arch = "wasm32")]
fn etapa_sob(x: f64, y: f64) -> Option<usize> {
    let elemento = web_sys::window()?
        .document()?
        .element_from_point(x as f32, y as f32)?;
    elemento
        .closest("[data-etapa]")
        .ok()??
        .get_attribute("data-etapa")?
        .parse()
        .ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn etapa_sob(_x: f64, _y: f64) -> Option<usize> {
    None
}

#[component]
pub(crate) fn Funil() -> Element {
    let mut negocios = use_signal(negocios_iniciais);
    let mut arraste = use_signal(|| None::<Arraste>);
    let aberto: i64 = (0..ETAPAS.len() - 1)
        .map(|e| total_da_etapa(&negocios.read(), e))
        .sum();

    rsx! {
        div { class: "cabeca",
            h1 { "Funil de vendas" }
            span { class: "suave", id: "aberto", "{reais(aberto)} em aberto" }
        }
        div {
            class: "quadro",
            onpointermove: move |e| {
                if let Some(a) = arraste() {
                    let p = e.client_coordinates();
                    arraste.set(Some(Arraste { x: p.x, y: p.y, ..a }));
                }
            },
            onpointerup: move |e| {
                if let Some(a) = arraste() {
                    let p = e.client_coordinates();
                    if let Some(etapa) = etapa_sob(p.x, p.y) {
                        mover(&mut negocios.write(), a.id, etapa);
                    }
                    arraste.set(None);
                }
            },
            onpointercancel: move |_| arraste.set(None),
            for (etapa , nome) in ETAPAS.iter().enumerate() {
                div { class: "coluna", "data-etapa": "{etapa}",
                    div { class: "secao",
                        span { class: "rotulo", "{nome}" }
                        span { class: "legenda", "{reais(total_da_etapa(&negocios.read(), etapa))}" }
                    }
                    for n in negocios().into_iter().filter(|n| n.etapa == etapa) {
                        div {
                            key: "{n.id}",
                            class: if arraste().is_some_and(|a| a.id == n.id) { "negocio saindo" } else { "negocio" },
                            "data-negocio": "{n.id}",
                            onpointerdown: move |e| {
                                let p = e.client_coordinates();
                                arraste.set(Some(Arraste { id: n.id, x: p.x, y: p.y }));
                            },
                            b { "{n.titulo}" }
                            div { class: "legenda", "{n.pessoa}" }
                            div { class: "rotulo", style: "margin-top:8px", "{reais(n.centavos)}" }
                        }
                    }
                }
            }
        }
        if let Some(a) = arraste() {
            if let Some(n) = negocios().into_iter().find(|n| n.id == a.id) {
                div { class: "fantasma", style: "left:{a.x}px;top:{a.y}px",
                    b { "{n.titulo}" }
                    div { class: "legenda", "{n.pessoa}" }
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::{mover, negocios_iniciais, total_da_etapa, ETAPAS};

    #[test]
    fn mover_troca_a_etapa_e_os_totais() {
        let mut n = negocios_iniciais();
        assert_eq!(total_da_etapa(&n, 0), 470_000);
        assert_eq!(total_da_etapa(&n, 4), 0);
        assert!(mover(&mut n, 1, 4));
        assert_eq!(total_da_etapa(&n, 0), 190_000);
        assert_eq!(total_da_etapa(&n, 4), 280_000);
    }

    #[test]
    fn mover_recusa_negocio_ou_etapa_que_nao_existe() {
        let mut n = negocios_iniciais();
        let antes = n.clone();
        assert!(!mover(&mut n, 99, 1));
        assert!(!mover(&mut n, 1, ETAPAS.len()));
        assert!(n == antes);
    }
}
