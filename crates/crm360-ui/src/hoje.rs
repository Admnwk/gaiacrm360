// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tela inicial: os numeros do dia e dois graficos desenhados em SVG, sem biblioteca de grafico.

use dioxus::prelude::*;

const ETAPAS: [(&str, u32); 5] = [
    ("Novo", 18),
    ("Qualificado", 14),
    ("Proposta", 9),
    ("Negociação", 5),
    ("Ganho", 3),
];
const GANHOS_POR_SEMANA: [f64; 8] = [12.0, 20.0, 16.0, 32.0, 28.0, 42.0, 38.0, 56.0];

#[component]
pub(crate) fn Hoje() -> Element {
    rsx! {
        div { class: "cabeca",
            div {
                div { class: "suave", "quinta-feira, 26 de novembro" }
                h1 { "Bom dia, Marina" }
            }
        }
        div { class: "grade g4",
            Numero { rotulo: "Tarefas atrasadas", valor: "2", cor: "var(--perigo)" }
            Numero { rotulo: "Para hoje", valor: "5", cor: "var(--texto)" }
            Numero { rotulo: "Negócios parados", valor: "3", cor: "var(--atencao)" }
            Numero { rotulo: "Interessados novos", valor: "4", cor: "var(--informacao)" }
        }
        div { class: "grade g2", style: "margin-top:12px",
            div { class: "cartao",
                div { class: "secao",
                    h2 { "Funil do mês" }
                    span { class: "legenda", "49 negócios" }
                }
                BarrasDoFunil {}
            }
            div { class: "cartao",
                div { class: "secao",
                    h2 { "Ganhos nas últimas 8 semanas" }
                    span { class: "pilula p-cli", "+22%" }
                }
                LinhaDeGanhos {}
            }
        }
    }
}

#[component]
fn Numero(rotulo: String, valor: String, cor: String) -> Element {
    rsx! {
        div { class: "cartao",
            div { class: "legenda", "{rotulo}" }
            div { class: "numero", style: "color:{cor}", "{valor}" }
        }
    }
}

/// Barras horizontais, uma por etapa, com a largura proporcional a quantidade.
#[component]
fn BarrasDoFunil() -> Element {
    let maior = ETAPAS.iter().map(|(_, n)| *n).max().unwrap_or(1).max(1);
    let altura = ETAPAS.len() * 26 + 2;
    rsx! {
        svg {
            id: "grafico-funil",
            view_box: "0 0 300 {altura}",
            style: "width:100%;margin-top:8px",
            for (i , (nome , n)) in ETAPAS.iter().enumerate() {
                rect {
                    x: "78",
                    y: "{i * 26 + 4}",
                    width: "{190 * n / maior}",
                    height: "20",
                    rx: "6",
                    fill: if i + 1 == ETAPAS.len() { "var(--sucesso)" } else { "var(--primaria)" },
                    opacity: "{0.3 + 0.17 * i as f64}",
                }
                text { x: "0", y: "{i * 26 + 18}", "{nome}" }
                text { x: "{84 + 190 * n / maior}", y: "{i * 26 + 18}", "{n}" }
            }
        }
    }
}

/// Linha com area preenchida: os pontos viram um caminho SVG calculado aqui.
#[component]
fn LinhaDeGanhos() -> Element {
    let maior = GANHOS_POR_SEMANA.iter().copied().fold(1.0_f64, f64::max);
    let passo = 292.0 / (GANHOS_POR_SEMANA.len() - 1) as f64;
    let pontos: Vec<(f64, f64)> = GANHOS_POR_SEMANA
        .iter()
        .enumerate()
        .map(|(i, v)| (4.0 + passo * i as f64, 64.0 - 52.0 * v / maior))
        .collect();
    let linha = pontos
        .iter()
        .enumerate()
        .map(|(i, (x, y))| format!("{}{x:.1} {y:.1}", if i == 0 { "M" } else { " L" }))
        .collect::<String>();
    let area = format!("{linha} L296 68 L4 68Z");
    let (fim_x, fim_y) = pontos.last().copied().unwrap_or((296.0, 12.0));
    rsx! {
        svg { id: "grafico-ganhos", view_box: "0 0 300 70", style: "width:100%",
            path { d: "{area}", fill: "var(--primaria)", opacity: "0.14" }
            path {
                d: "{linha}",
                fill: "none",
                stroke: "var(--primaria)",
                stroke_width: "2.5",
                stroke_linecap: "round",
                stroke_linejoin: "round",
            }
            circle { cx: "{fim_x}", cy: "{fim_y}", r: "4", fill: "var(--primaria)" }
        }
    }
}
