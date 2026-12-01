// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dados de exemplo: o selo que marca o que e' ficticio em toda lista, e a tela de Configuracoes que carrega e
//! remove os exemplos (so' o administrador). Remover mostra antes quanto sai e o que alguem ja' mexeu; o pedido leva
//! as contagens vistas e o servidor recusa se elas mudaram no meio.

use crm360_tipos::acesso::{Perfil, Permissao, PrimeirosPassos};
use crm360_tipos::exemplo::{Exemplos as Situacao, RemoverExemplos};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::entrar::Falha;
use crate::textos::t;
use crate::use_eu;

/// O selo "Exemplo" ao lado do nome do que e' ficticio.
#[component]
pub(crate) fn SeloExemplo() -> Element {
    rsx! {
        span { class: "pilula p-exemplo", "data-exemplo": "1", title: t("exemplo.selo_explica"), {t("exemplo.selo")} }
    }
}

/// Nao ha' exemplo no sistema.
pub(crate) fn vazio(e: &Situacao) -> bool {
    e.pessoas == 0 && e.negocios == 0 && e.tarefas == 0
}

/// `1 ficha`, `4 negocios`...: o numero com a palavra no singular ou no plural.
fn contado(n: i64, um: &str, varios: &str) -> String {
    let palavra = if n == 1 { t(um) } else { t(varios) };
    format!("{n} {palavra}")
}

/// O que ha' de exemplo, numa frase: "5 fichas, 4 negocios e 3 tarefas". O que e' zero nao aparece.
pub(crate) fn resumo(e: &Situacao) -> String {
    let partes: Vec<String> = [
        (e.pessoas, "exemplo.ficha", "exemplo.fichas"),
        (e.negocios, "exemplo.negocio", "exemplo.negocios"),
        (e.tarefas, "exemplo.tarefa", "exemplo.tarefas"),
    ]
    .into_iter()
    .filter(|(n, _, _)| *n > 0)
    .map(|(n, um, varios)| contado(n, um, varios))
    .collect();
    match partes.as_slice() {
        [] => String::new(),
        [so] => so.clone(),
        [inicio @ .., ultima] => format!("{} {} {ultima}", inicio.join(", "), t("exemplo.e")),
    }
}

/// O pedido de remocao: as contagens que a pessoa viu na confirmacao.
pub(crate) fn pedido(e: &Situacao) -> RemoverExemplos {
    RemoverExemplos {
        pessoas: e.pessoas,
        negocios: e.negocios,
        tarefas: e.tarefas,
    }
}

/// O cartao de primeiros passos oferece "Ver com dados de exemplo": quem pode carregar, sem ficha real e sem
/// exemplo no sistema.
pub(crate) fn oferece_exemplo(p: &PrimeirosPassos, perfil: Perfil) -> bool {
    !p.pessoas && p.exemplos == 0 && perfil.pode(Permissao::ExemploGerir)
}

/// Muda a cada carga ou remocao: a tela rele.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Recarga(u32);

/// A tela de Configuracoes > Dados > Dados de exemplo.
#[component]
pub(crate) fn Exemplos() -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_signal(Recarga::default);
    let pode = eu.perfil.pode(Permissao::ExemploGerir);
    let situacao = use_resource(move || async move {
        let _ = recarga();
        if !pode {
            return None;
        }
        Some(api.ler::<Situacao>("/exemplos").await)
    });
    if !pode {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("exemplos.sem_acesso")} }
            }
        };
    }
    let estado = situacao.read().clone().flatten();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("exemplos.titulo")} }
                p { class: "suave", {t("exemplos.explica")} }
            }
        }
        match estado {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(e)) => rsx! { Painel { e, recarga } },
        }
    }
}

#[component]
fn Painel(e: Situacao, recarga: Signal<Recarga>) -> Element {
    let api = use_api();
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut confirmando = use_signal(|| false);
    let carregar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .enviar::<Situacao, _>(Metodo::Post, "/exemplos", &serde_json::json!({}))
            .await
        {
            Ok(_) => recarga.write().0 += 1,
            Err(x) => erro.set(Some(x)),
        }
        enviando.set(false);
    };
    let visto = pedido(&e);
    let remover = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .fazer(Metodo::Post, "/exemplos/remover", Some(&visto))
            .await
        {
            Ok(()) => {
                confirmando.set(false);
                recarga.write().0 += 1;
            }
            Err(x) => {
                // a contagem mudou: rele, e a confirmacao fica aberta com o numero novo
                if x.codigo == "exemplo.mudou" {
                    recarga.write().0 += 1;
                }
                erro.set(Some(x));
            }
        }
        enviando.set(false);
    };
    let texto = resumo(&e);
    if vazio(&e) {
        return rsx! {
            div { class: "cartao", id: "exemplos-vazio",
                p { {t("exemplos.o_que_vem")} }
                p { class: "legenda", {t("exemplos.marca")} }
                if let Some(x) = erro() { Falha { erro: x } }
                div { class: "acoes",
                    button {
                        class: "botao cheio",
                        id: "carregar-exemplos",
                        disabled: enviando(),
                        onclick: carregar,
                        if enviando() { {t("geral.carregando")} } else { {t("exemplos.carregar")} }
                    }
                }
            }
        };
    }
    rsx! {
        div { class: "cartao", id: "exemplos-carregados",
            div { class: "secao",
                div { class: "meio",
                    b { id: "exemplos-resumo", {t("exemplos.no_sistema").replace("{resumo}", &texto)} }
                    div { class: "legenda", {t("exemplos.marca")} }
                }
                if !confirmando() {
                    button {
                        class: "botao contorno",
                        id: "remover-exemplos",
                        onclick: move |_| {
                            erro.set(None);
                            confirmando.set(true);
                        },
                        {t("exemplos.remover")}
                    }
                }
            }
            if confirmando() {
                div { class: "aviso confirma-exemplo", id: "confirma-remocao", role: "alert",
                    p { b { {t("exemplos.saem").replace("{resumo}", &texto)} } }
                    if !e.mexidos.is_empty() {
                        p { {t("exemplos.mexidos")} }
                        ul { id: "exemplos-mexidos",
                            for m in e.mexidos.iter() {
                                li { key: "{m}", "{m}" }
                            }
                        }
                    }
                    p { class: "legenda", {t("exemplos.historia_fica")} }
                    div { class: "acoes",
                        button {
                            class: "botao perigo",
                            id: "confirmar-remocao",
                            disabled: enviando(),
                            onclick: remover,
                            if enviando() { {t("exemplos.removendo")} } else { {t("exemplos.confirmar")} }
                        }
                        button {
                            class: "botao contorno",
                            id: "cancelar-remocao",
                            disabled: enviando(),
                            onclick: move |_| {
                                erro.set(None);
                                confirmando.set(false);
                            },
                            {t("geral.cancelar")}
                        }
                    }
                }
            }
            if let Some(x) = erro() { Falha { erro: x } }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ex(pessoas: i64, negocios: i64, tarefas: i64) -> Situacao {
        Situacao {
            pessoas,
            negocios,
            tarefas,
            mexidos: vec![],
        }
    }

    #[test]
    fn vazio_so_sem_nenhum_exemplo() {
        assert!(vazio(&ex(0, 0, 0)));
        assert!(!vazio(&ex(1, 0, 0)));
        assert!(!vazio(&ex(0, 1, 0)));
        assert!(!vazio(&ex(0, 0, 1)));
    }

    #[test]
    fn resumo_conta_no_singular_e_no_plural_e_pula_o_zero() {
        assert_eq!(resumo(&ex(5, 4, 3)), "5 fichas, 4 negócios e 3 tarefas");
        assert_eq!(resumo(&ex(1, 1, 1)), "1 ficha, 1 negócio e 1 tarefa");
        assert_eq!(resumo(&ex(2, 0, 1)), "2 fichas e 1 tarefa");
        assert_eq!(resumo(&ex(0, 0, 2)), "2 tarefas");
        assert_eq!(resumo(&ex(0, 0, 0)), "");
    }

    #[test]
    fn pedido_leva_as_contagens_vistas() {
        let mut e = ex(5, 4, 3);
        e.mexidos = vec!["Mariana Costa".into()];
        assert_eq!(
            pedido(&e),
            RemoverExemplos {
                pessoas: 5,
                negocios: 4,
                tarefas: 3
            }
        );
    }

    #[test]
    fn primeiros_passos_oferecem_exemplo_so_sem_ficha_real_e_sem_exemplo() {
        let p = |pessoas, exemplos| PrimeirosPassos {
            equipe: false,
            pessoas,
            negocios: false,
            exemplos,
        };
        assert!(oferece_exemplo(&p(false, 0), Perfil::Administrador));
        assert!(!oferece_exemplo(&p(true, 0), Perfil::Administrador));
        assert!(!oferece_exemplo(&p(false, 5), Perfil::Administrador));
        assert!(!oferece_exemplo(&p(false, 0), Perfil::Gestor));
    }
}
