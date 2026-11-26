// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tabela de pessoas: 500 linhas ficticias, com filtro por texto, ordenacao por coluna e paginas.

use crate::reais;
use dioxus::prelude::*;

const POR_PAGINA: usize = 20;
const NOMES: [&str; 10] = [
    "Helena", "Caio", "Lívia", "Rafael", "Marina", "Otávio", "Bruna", "Tiago", "Sofia", "Davi",
];
const SOBRENOMES: [&str; 10] = [
    "Prado", "Duarte", "Antunes", "Teles", "Moraes", "Lacerda", "Furtado", "Rezende", "Brandão",
    "Queiroz",
];
const ESTAGIOS: [(&str, &str); 4] = [
    ("Interessado", "p-int"),
    ("Em negociação", "p-neg"),
    ("Cliente", "p-cli"),
    ("Inativo", "p-ina"),
];

#[derive(Clone, PartialEq)]
struct Pessoa {
    nome: String,
    estagio: usize,
    dias_sem_contato: u32,
    comprado_centavos: i64,
}

#[derive(Clone, Copy, PartialEq)]
enum Coluna {
    Nome,
    Estagio,
    Dias,
    Comprado,
}

/// Gera as pessoas sempre na mesma ordem (sem acaso), para a tela ser a mesma em toda execucao.
fn gerar(quantas: usize) -> Vec<Pessoa> {
    (0..quantas)
        .map(|i| {
            let semente = (i * 7919 + 13) % 1009;
            let estagio = semente % ESTAGIOS.len();
            Pessoa {
                nome: format!(
                    "{} {} {:03}",
                    NOMES[semente % NOMES.len()],
                    SOBRENOMES[(semente / 10) % SOBRENOMES.len()],
                    i + 1
                ),
                estagio,
                dias_sem_contato: (semente % 97) as u32,
                comprado_centavos: if estagio == 2 {
                    (semente as i64 + 3) * 4_700
                } else {
                    0
                },
            }
        })
        .collect()
}

#[component]
pub(crate) fn Pessoas() -> Element {
    let todas = use_signal(|| gerar(500));
    let mut filtro = use_signal(String::new);
    let mut ordem = use_signal(|| (Coluna::Nome, true));
    let mut pagina = use_signal(|| 0_usize);

    let visiveis = use_memo(move || {
        let termo = filtro().to_lowercase();
        let (coluna, crescente) = ordem();
        let mut linhas: Vec<Pessoa> = todas()
            .into_iter()
            .filter(|p| termo.is_empty() || p.nome.to_lowercase().contains(&termo))
            .collect();
        linhas.sort_by(|a, b| {
            let o = match coluna {
                Coluna::Nome => a.nome.cmp(&b.nome),
                Coluna::Estagio => a.estagio.cmp(&b.estagio),
                Coluna::Dias => a.dias_sem_contato.cmp(&b.dias_sem_contato),
                Coluna::Comprado => a.comprado_centavos.cmp(&b.comprado_centavos),
            };
            if crescente {
                o
            } else {
                o.reverse()
            }
        });
        linhas
    });

    let total = visiveis().len();
    let paginas = total.div_ceil(POR_PAGINA).max(1);
    let atual = pagina().min(paginas - 1);
    let da_pagina: Vec<Pessoa> = visiveis()
        .into_iter()
        .skip(atual * POR_PAGINA)
        .take(POR_PAGINA)
        .collect();

    let mut ordenar = move |coluna: Coluna| {
        let (antes, crescente) = ordem();
        ordem.set((coluna, if antes == coluna { !crescente } else { true }));
        pagina.set(0);
    };
    let seta = move |coluna: Coluna| match ordem() {
        (c, true) if c == coluna => " ↑",
        (c, false) if c == coluna => " ↓",
        _ => "",
    };

    rsx! {
        div { class: "cabeca",
            h1 { "Pessoas" }
            span { class: "suave", id: "total", "{total} registros" }
        }
        label { class: "campo",
            input {
                id: "filtro",
                placeholder: "Filtrar pelo nome",
                value: "{filtro}",
                oninput: move |e| {
                    filtro.set(e.value());
                    pagina.set(0);
                },
            }
        }
        div { class: "cartao rolar",
            table {
                thead {
                    tr {
                        th { id: "th-nome", onclick: move |_| ordenar(Coluna::Nome), "Nome{seta(Coluna::Nome)}" }
                        th { onclick: move |_| ordenar(Coluna::Estagio), "Estágio{seta(Coluna::Estagio)}" }
                        th {
                            class: "num",
                            id: "th-dias",
                            onclick: move |_| ordenar(Coluna::Dias),
                            "Dias sem contato{seta(Coluna::Dias)}"
                        }
                        th {
                            class: "num",
                            onclick: move |_| ordenar(Coluna::Comprado),
                            "Total comprado{seta(Coluna::Comprado)}"
                        }
                    }
                }
                tbody {
                    for p in da_pagina {
                        tr { key: "{p.nome}",
                            td { b { "{p.nome}" } }
                            td {
                                span { class: "pilula {ESTAGIOS[p.estagio].1}", "{ESTAGIOS[p.estagio].0}" }
                            }
                            td { class: "num", "{p.dias_sem_contato}" }
                            td { class: "num", "{reais(p.comprado_centavos)}" }
                        }
                    }
                }
            }
        }
        div { class: "acoes", style: "margin-top:12px;justify-content:flex-end",
            span { class: "legenda", id: "pagina", "página {atual + 1} de {paginas}" }
            button {
                class: "botao",
                disabled: atual == 0,
                onclick: move |_| pagina.set(atual.saturating_sub(1)),
                "Anterior"
            }
            button {
                class: "botao",
                id: "proxima",
                disabled: atual + 1 >= paginas,
                onclick: move |_| pagina.set(atual + 1),
                "Próxima"
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::gerar;

    #[test]
    fn gerar_e_estavel_e_sem_nome_repetido() {
        let a = gerar(500);
        assert_eq!(a.len(), 500);
        assert!(a == gerar(500), "duas geracoes dao a mesma lista");
        let mut nomes: Vec<&str> = a.iter().map(|p| p.nome.as_str()).collect();
        nomes.sort_unstable();
        nomes.dedup();
        assert_eq!(nomes.len(), 500);
    }

    #[test]
    fn so_cliente_tem_total_comprado() {
        for p in gerar(500) {
            assert_eq!(p.comprado_centavos > 0, p.estagio == 2, "{}", p.nome);
        }
    }
}
