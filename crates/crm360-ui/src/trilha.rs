// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A trilha de acesso (administrador e gestor): quem abriu ficha, lista de pessoas e fila de entradas com o dado
//! pessoal sem mascara, e o que tirou dado do sistema (exportar, anonimizar, backup). Responde "quem viu o que" num incidente ou num
//! pedido do titular. A guarda e' de um ano.

use crm360_tipos::acesso::{Permissao, Vistos};
use crm360_tipos::pessoa::{Evento, Pagina, Responsavel};
use dioxus::prelude::*;

use crate::api::use_api;
use crate::entrar::Falha;
use crate::formato::{codificar, data, data_do_dia, hora};
use crate::textos::t;
use crate::{use_eu, Catalogo, Rota};

/// O caminho de `/trilha/vistos` com o filtro (vazio fica de fora).
fn caminho_dos_vistos(usuario: Option<i64>, pessoa: Option<i64>, desde: &str, ate: &str) -> String {
    let mut partes = Vec::new();
    if let Some(u) = usuario {
        partes.push(format!("usuario_id={u}"));
    }
    if let Some(p) = pessoa {
        partes.push(format!("pessoa_id={p}"));
    }
    for (nome, v) in [("desde", desde.trim()), ("ate", ate.trim())] {
        if !v.is_empty() {
            partes.push(format!("{nome}={}", codificar(v)));
        }
    }
    if partes.is_empty() {
        "/trilha/vistos".into()
    } else {
        format!("/trilha/vistos?{}", partes.join("&"))
    }
}

/// O caminho das operacoes sensiveis de `/trilha`.
fn caminho_das_sensiveis(usuario: Option<i64>) -> String {
    match usuario {
        Some(u) => format!("/trilha?alvo=sensivel&usuario_id={u}"),
        None => "/trilha?alvo=sensivel".into(),
    }
}

/// `1 vez` ou `N vezes`.
fn vezes(n: i64) -> String {
    if n == 1 {
        t("trilha.uma_vez").to_string()
    } else {
        t("trilha.vezes").replace("{n}", &n.to_string())
    }
}

/// `1 pagina, 1 linha` ou `3 paginas, 57 linhas`.
fn paginas_e_linhas(p: i64, l: i64) -> String {
    let um = |n: i64, singular: &str, plural: &str| {
        if n == 1 {
            t(singular).to_string()
        } else {
            t(plural).replace("{n}", &n.to_string())
        }
    };
    format!(
        "{}, {}",
        um(p, "trilha.uma_pagina", "trilha.paginas"),
        um(l, "trilha.uma_linha", "trilha.linhas_n")
    )
}

/// O intervalo do dia: `9h05` ou `9h05 a 17h40`.
fn das_as(primeiro: &str, ultimo: &str, fuso: i32) -> String {
    let (a, b) = (hora(primeiro, fuso), hora(ultimo, fuso));
    if a == b {
        a
    } else {
        t("trilha.das_as").replace("{a}", &a).replace("{b}", &b)
    }
}

#[component]
pub(crate) fn Trilha() -> Element {
    rsx! { PaginaTrilha { pessoa: None } }
}

#[component]
pub(crate) fn TrilhaDaFicha(id: i64) -> Element {
    rsx! { PaginaTrilha { pessoa: Some(id) } }
}

#[component]
fn PaginaTrilha(pessoa: Option<i64>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let catalogo = use_context::<Signal<Catalogo>>();
    let mut usuario = use_signal(|| None::<i64>);
    let mut desde = use_signal(String::new);
    let mut ate = use_signal(String::new);
    let (meio_desde, ver_desde) = crate::datas::use_meia_data("filtro-desde");
    let (meio_ate, ver_ate) = crate::datas::use_meia_data("filtro-ate");
    let pode = eu.perfil.pode(Permissao::TrilhaLer);
    let pessoas_da_equipe = use_resource(move || async move {
        if !pode {
            return Vec::new();
        }
        api.ler::<Vec<Responsavel>>("/responsaveis")
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });
    let vistos = use_resource(move || async move {
        if !pode {
            return None;
        }
        let caminho = caminho_dos_vistos(usuario(), pessoa, &desde(), &ate());
        Some(api.ler::<Vistos>(&caminho).await)
    });
    let sensiveis = use_resource(move || async move {
        if !pode || pessoa.is_some() {
            return None;
        }
        Some(
            api.ler::<Pagina<Evento>>(&caminho_das_sensiveis(usuario()))
                .await,
        )
    });
    if !pode {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("trilha.sem_acesso")} }
            }
        };
    }
    let fuso = eu.fuso_minutos;
    let equipe = pessoas_da_equipe.read().clone().unwrap_or_default();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("trilha.titulo")} }
                p { class: "suave", {t("trilha.explica")} }
            }
            div { class: "acoes",
                if let Some(p) = pessoa {
                    Link { class: "botao contorno pequeno", id: "voltar-ficha", to: Rota::Ficha { id: p }, {t("trilha.voltar_ficha")} }
                    Link { class: "botao contorno pequeno", id: "trilha-toda", to: Rota::Trilha {}, {t("trilha.toda")} }
                } else {
                    Link { class: "botao contorno pequeno", id: "ir-finalidades-trilha", to: Rota::Finalidades {}, {t("casca.finalidades")} }
                }
            }
        }
        div { class: "cartao", id: "filtro-trilha",
            div { class: "grade g3",
                label { class: "campo",
                    span { {t("trilha.quem")} }
                    select {
                        id: "filtro-usuario",
                        onchange: move |ev| usuario.set(ev.value().parse::<i64>().ok()),
                        option { value: "", selected: usuario().is_none(), {t("trilha.todos")} }
                        for r in equipe.iter() {
                            option { value: "{r.id}", selected: usuario() == Some(r.id), "{r.nome}" }
                        }
                    }
                }
                label { class: "campo",
                    span { {t("trilha.desde")} }
                    input { r#type: "date", id: "filtro-desde", value: "{desde}", oninput: move |ev| desde.set(ev.value()), onblur: move |_| ver_desde.call(()) }
                    if meio_desde() { small { class: "erro-campo", id: "filtro-desde-meia", {t("data.filtro_pela_metade")} } }
                }
                label { class: "campo",
                    span { {t("trilha.ate")} }
                    input { r#type: "date", id: "filtro-ate", value: "{ate}", oninput: move |ev| ate.set(ev.value()), onblur: move |_| ver_ate.call(()) }
                    if meio_ate() { small { class: "erro-campo", id: "filtro-ate-meia", {t("data.filtro_pela_metade")} } }
                    if !desde().is_empty() && !ate().is_empty() && desde() > ate() {
                        small { class: "erro-campo", id: "trilha-ao-contrario", {t("trilha.ao_contrario")} }
                    }
                }
            }
        }
        match vistos.read().clone().flatten() {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(v)) => rsx! {
                if v.cortado {
                    div { class: "aviso", role: "status", id: "trilha-cortada", {t("trilha.cortado")} }
                }
                div { class: "cartao", style: "margin-top:12px", id: "fichas-vistas",
                    h2 { {t("trilha.fichas")} }
                    p { class: "legenda", {t("trilha.fichas_explica")} }
                    if v.fichas.is_empty() {
                        p { class: "suave", id: "sem-fichas", {t("trilha.nenhuma_ficha")} }
                    }
                    for (i, x) in v.fichas.iter().enumerate() {
                        div { class: "item", key: "{i}", "data-visto": "{x.pessoa_id}",
                            div { class: "meio",
                                b { "{x.usuario_nome}" }
                                " · "
                                Link { to: Rota::Ficha { id: x.pessoa_id }, "{x.pessoa_nome}" }
                                div { class: "legenda",
                                    {data_do_dia(&x.dia)} " · " {das_as(&x.primeiro_em, &x.ultimo_em, fuso)} " · " {vezes(x.vezes)}
                                }
                            }
                        }
                    }
                }
                div { class: "cartao", style: "margin-top:12px", id: "entradas-vistas",
                    h2 { {t("trilha.entradas")} }
                    p { class: "legenda", {t("trilha.entradas_explica")} }
                    if v.entradas.is_empty() {
                        p { class: "suave", id: "sem-entradas", {t("trilha.nenhuma_entrada")} }
                    }
                    for (i, x) in v.entradas.iter().enumerate() {
                        div { class: "item", key: "{i}", "data-entrada": "{x.entrada_id}",
                            div { class: "meio",
                                b { "{x.usuario_nome}" }
                                " · "
                                if let Some(p) = x.pessoa_id {
                                    Link { to: Rota::Ficha { id: p }, "{x.entrada_nome}" }
                                } else {
                                    span { "{x.entrada_nome}" }
                                }
                                div { class: "legenda",
                                    {data_do_dia(&x.dia)} " · " {das_as(&x.primeiro_em, &x.ultimo_em, fuso)} " · " {vezes(x.vezes)}
                                }
                            }
                        }
                    }
                }
                if pessoa.is_none() {
                    div { class: "cartao", style: "margin-top:12px", id: "listas-vistas",
                        h2 { {t("trilha.listas")} }
                        p { class: "legenda", {t("trilha.listas_explica")} }
                        if v.listas.is_empty() {
                            p { class: "suave", id: "sem-listas", {t("trilha.nenhuma_lista")} }
                        }
                        for (i, x) in v.listas.iter().enumerate() {
                            div { class: "item", key: "{i}", "data-lista": "{x.usuario_id}",
                                div { class: "meio",
                                    b { "{x.usuario_nome}" }
                                    div { class: "legenda",
                                        {data_do_dia(&x.dia)} " · " {das_as(&x.primeiro_em, &x.ultimo_em, fuso)} " · "
                                        {paginas_e_linhas(x.consultas, x.linhas)}
                                    }
                                }
                            }
                        }
                    }
                }
            },
        }
        if pessoa.is_none() {
            div { class: "cartao", style: "margin-top:12px", id: "sensiveis",
                h2 { {t("trilha.sensiveis")} }
                p { class: "legenda", {t("trilha.sensiveis_explica")} }
                match sensiveis.read().clone().flatten() {
                    None => rsx! { p { class: "suave", {t("geral.carregando")} } },
                    Some(Err(e)) => rsx! { Falha { erro: e } },
                    Some(Ok(p)) => rsx! {
                        if p.itens.is_empty() {
                            p { class: "suave", id: "sem-sensiveis", {t("trilha.nenhuma_sensivel")} }
                        }
                        for ev in p.itens.iter() {
                            div { class: "item", key: "{ev.id}", "data-sensivel": "{ev.tipo}",
                                div { class: "meio",
                                    b { {catalogo.read().texto(&format!("evento.{}", ev.tipo))} }
                                    div { class: "legenda",
                                        {data(&ev.em, fuso)} " " {hora(&ev.em, fuso)}
                                        if !ev.autor.is_empty() { " · {ev.autor}" } else { " · " {t("trilha.sistema")} }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_filtro_vai_para_o_caminho_so_com_o_que_foi_escolhido() {
        assert_eq!(caminho_dos_vistos(None, None, "", " "), "/trilha/vistos");
        assert_eq!(
            caminho_dos_vistos(Some(3), Some(9), "2026-11-01", "2026-11-27"),
            "/trilha/vistos?usuario_id=3&pessoa_id=9&desde=2026-11-01&ate=2026-11-27"
        );
        assert_eq!(caminho_das_sensiveis(None), "/trilha?alvo=sensivel");
        assert_eq!(
            caminho_das_sensiveis(Some(2)),
            "/trilha?alvo=sensivel&usuario_id=2"
        );
    }

    #[test]
    fn vezes_e_horario_em_palavras() {
        assert_eq!(vezes(1), "1 vez");
        assert_eq!(vezes(3), "3 vezes");
        assert_eq!(paginas_e_linhas(1, 1), "1 página, 1 linha");
        assert_eq!(paginas_e_linhas(3, 57), "3 páginas, 57 linhas");
        assert_eq!(
            das_as("2026-11-26T12:05:00Z", "2026-11-26T12:05:00Z", -180),
            "9h05"
        );
        assert_eq!(
            das_as("2026-11-26T12:05:00Z", "2026-11-26T20:40:00Z", -180),
            "9h05 a 17h40"
        );
    }
}
