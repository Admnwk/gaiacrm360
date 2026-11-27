// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A lista de pessoas e empresas: busca, estagio e "carregar mais" por cursor.
//!
//! A busca espera a pessoa parar de digitar (300 ms) e a resposta de uma busca antiga nunca aparece por cima da
//! nova: o pedido antigo e' descartado quando o filtro muda, e a pagina seguinte so' entra se o filtro ainda for
//! o mesmo de quando ela foi pedida.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::pessoa::{Estagio, Pagina, PessoaResumo, TipoPessoa};
use dioxus::prelude::*;

use crate::api::{esperar, use_api, ErroApi};
use crate::entrar::Falha;
use crate::formato::{
    classe_do_estagio, codificar, dias_sem_contato, iniciais, nome_do_estagio, tom_dos_dias,
};
use crate::textos::t;
use crate::{use_eu, FolhaAberta, Rota};

/// O filtro da lista.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Filtro {
    pub(crate) texto: String,
    pub(crate) estagio: Option<Estagio>,
}

/// Quantas linhas por pedido.
const POR_PAGINA: i64 = 30;

/// O caminho da API para o filtro e o cursor.
pub(crate) fn caminho(f: &Filtro, antes_de: Option<i64>) -> String {
    let mut c = format!("/pessoas?limite={POR_PAGINA}");
    let texto = f.texto.trim();
    if !texto.is_empty() {
        c.push_str(&format!("&texto={}", codificar(texto)));
    }
    if let Some(e) = f.estagio {
        c.push_str(&format!("&estagio={}", e.codigo()));
    }
    if let Some(a) = antes_de {
        c.push_str(&format!("&antes_de={a}"));
    }
    c
}

/// As paginas que vieram depois da primeira, e o filtro em que foram pedidas.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Seguintes {
    pub(crate) filtro: Filtro,
    pub(crate) itens: Vec<PessoaResumo>,
    pub(crate) proxima: Option<Option<i64>>,
}

impl Seguintes {
    /// Junta uma pagina pedida no filtro `pedido`; se o filtro de agora ja' e' outro, a pagina e' descartada.
    pub(crate) fn juntar(&mut self, agora: &Filtro, pedido: &Filtro, p: Pagina<PessoaResumo>) {
        if agora != pedido {
            return;
        }
        if &self.filtro != pedido {
            *self = Seguintes {
                filtro: pedido.clone(),
                ..Default::default()
            };
        }
        self.itens.extend(p.itens);
        self.proxima = Some(p.proxima);
    }

    /// As linhas e o cursor que valem para o filtro de agora, a partir da primeira pagina.
    pub(crate) fn com_a_primeira(
        &self,
        agora: &Filtro,
        primeira: &Pagina<PessoaResumo>,
    ) -> (Vec<PessoaResumo>, Option<i64>) {
        let mut linhas = primeira.itens.clone();
        if &self.filtro == agora && self.proxima.is_some() {
            linhas.extend(self.itens.iter().cloned());
            (linhas, self.proxima.flatten())
        } else {
            (linhas, primeira.proxima)
        }
    }
}

#[component]
pub(crate) fn Pessoas() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut folha = use_context::<Signal<FolhaAberta>>();
    let mut filtro = use_signal(Filtro::default);
    let mut seguintes = use_signal(Seguintes::default);
    let mut carregando_mais = use_signal(|| false);
    let mut erro_mais = use_signal(|| None::<ErroApi>);

    let mut primeira = use_resource(move || async move {
        let f = filtro();
        if !f.texto.trim().is_empty() {
            esperar(300).await;
        }
        api.ler::<Pagina<PessoaResumo>>(&caminho(&f, None)).await
    });

    let carregar_mais = move |cursor: i64| async move {
        if carregando_mais() {
            return;
        }
        carregando_mais.set(true);
        erro_mais.set(None);
        let pedido = filtro();
        match api
            .ler::<Pagina<PessoaResumo>>(&caminho(&pedido, Some(cursor)))
            .await
        {
            Ok(p) => seguintes.write().juntar(&filtro(), &pedido, p),
            Err(e) => erro_mais.set(Some(e)),
        }
        carregando_mais.set(false);
    };

    let f = filtro();
    let chips: [(Option<Estagio>, &str); 5] = [
        (None, t("pessoas.todas")),
        (Some(Estagio::Interessado), t("estagio.interessados")),
        (Some(Estagio::EmNegociacao), t("estagio.em_negociacao")),
        (Some(Estagio::Cliente), t("estagio.clientes")),
        (Some(Estagio::Inativo), t("estagio.inativos")),
    ];
    let pode_criar = eu.perfil.pode(Permissao::PessoaEscrever);

    rsx! {
        div { class: "cabeca", h1 { {t("pessoas.titulo")} } }
        label { class: "campo busca-lista",
            span { class: "so-leitor", {t("pessoas.buscar")} }
            input {
                id: "buscar",
                r#type: "search",
                placeholder: t("pessoas.buscar_dica"),
                autocomplete: "off",
                value: "{f.texto}",
                oninput: move |e| {
                    filtro.write().texto = e.value();
                    seguintes.set(Seguintes::default());
                },
            }
        }
        div { class: "chips", role: "group",
            for (estagio, nome) in chips {
                button {
                    class: if f.estagio == estagio { "chip ativo" } else { "chip" },
                    "aria-pressed": if f.estagio == estagio { "true" } else { "false" },
                    onclick: move |_| {
                        filtro.write().estagio = estagio;
                        seguintes.set(Seguintes::default());
                    },
                    "{nome}"
                }
            }
        }
        match &*primeira.read() {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! {
                div { class: "cartao",
                    Falha { erro: e.clone() }
                    button { class: "botao", onclick: move |_| primeira.restart(), {t("geral.tentar_de_novo")} }
                }
            },
            Some(Ok(p)) => {
                let (linhas, proxima) = seguintes.read().com_a_primeira(&f, p);
                let filtrando = !f.texto.trim().is_empty() || f.estagio.is_some();
                rsx! {
                    if linhas.is_empty() {
                        div { class: "cartao vazio", id: "vazio",
                            if filtrando {
                                p { {t("pessoas.nada_encontrado")} }
                            } else {
                                h2 { {t("pessoas.vazia")} }
                                p { class: "suave", {t("pessoas.vazia_detalhe")} }
                                if pode_criar {
                                    button {
                                        class: "botao cheio",
                                        onclick: move |_| folha.set(FolhaAberta(true)),
                                        {t("pessoas.cadastrar_primeira")}
                                    }
                                }
                            }
                        }
                    } else {
                        div { class: "cartao lista", id: "lista",
                            for p in linhas {
                                Linha { key: "{p.id}", p }
                            }
                        }
                        if let Some(cursor) = proxima {
                            div { class: "acoes centro-h",
                                button {
                                    class: "botao",
                                    id: "mais",
                                    disabled: carregando_mais(),
                                    onclick: move |_| carregar_mais(cursor),
                                    {t("pessoas.carregar_mais")}
                                }
                            }
                        }
                        if let Some(e) = erro_mais() {
                            Falha { erro: e }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Linha(p: PessoaResumo) -> Element {
    let legenda = {
        let mut partes: Vec<String> = Vec::new();
        if !p.fantasia.is_empty() {
            partes.push(p.fantasia.clone());
        } else if p.tipo == TipoPessoa::Juridica {
            partes.push(t("pessoas.empresa").into());
        }
        if !p.telefone.is_empty() {
            partes.push(p.telefone.clone());
        } else if !p.email.is_empty() {
            partes.push(p.email.clone());
        }
        partes.join(" · ")
    };
    rsx! {
        Link { class: "linha", to: Rota::Ficha { id: p.id },
            div { class: "avatar", {iniciais(&p.nome)} }
            div { class: "meio",
                div { b { "{p.nome}" } }
                div { class: "legenda", "{legenda}" }
            }
            div { class: "lado",
                span { class: "pilula {classe_do_estagio(p.estagio)}", {nome_do_estagio(p.estagio)} }
                div { class: "legenda {tom_dos_dias(p.dias_sem_contato)}", {dias_sem_contato(p.dias_sem_contato)} }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pessoa(id: i64) -> PessoaResumo {
        PessoaResumo {
            id,
            tipo: TipoPessoa::Fisica,
            nome: format!("P{id}"),
            fantasia: String::new(),
            estagio: Estagio::Interessado,
            telefone: String::new(),
            email: String::new(),
            tags: vec![],
            responsavel_id: None,
            atualizado_em: String::new(),
            ultimo_contato: None,
            dias_sem_contato: None,
        }
    }

    fn pagina(ids: &[i64], proxima: Option<i64>) -> Pagina<PessoaResumo> {
        Pagina {
            itens: ids.iter().map(|i| pessoa(*i)).collect(),
            proxima,
        }
    }

    fn filtro(texto: &str) -> Filtro {
        Filtro {
            texto: texto.into(),
            estagio: None,
        }
    }

    #[test]
    fn o_caminho_leva_so_o_que_foi_filtrado() {
        assert_eq!(caminho(&Filtro::default(), None), "/pessoas?limite=30");
        let f = Filtro {
            texto: "  são paulo ".into(),
            estagio: Some(Estagio::EmNegociacao),
        };
        assert_eq!(
            caminho(&f, Some(41)),
            "/pessoas?limite=30&texto=s%C3%A3o%20paulo&estagio=em_negociacao&antes_de=41"
        );
    }

    #[test]
    fn a_pagina_seguinte_entra_depois_da_primeira() {
        let f = filtro("ana");
        let mut s = Seguintes::default();
        let primeira = pagina(&[9, 8], Some(8));
        s.juntar(&f, &f, pagina(&[7, 6], Some(6)));
        let (linhas, proxima) = s.com_a_primeira(&f, &primeira);
        assert_eq!(
            linhas.iter().map(|p| p.id).collect::<Vec<_>>(),
            [9, 8, 7, 6]
        );
        assert_eq!(proxima, Some(6));
        s.juntar(&f, &f, pagina(&[5], None));
        let (linhas, proxima) = s.com_a_primeira(&f, &primeira);
        assert_eq!(linhas.len(), 5);
        assert_eq!(proxima, None, "a ultima pagina encerra o cursor");
    }

    #[test]
    fn pagina_de_um_filtro_antigo_nao_entra_na_lista_nova() {
        let antigo = filtro("an");
        let novo = filtro("ana");
        let mut s = Seguintes::default();
        // a pessoa pediu "mais" com "an" e digitou "ana" antes da resposta chegar
        s.juntar(&novo, &antigo, pagina(&[3, 2], Some(2)));
        let (linhas, proxima) = s.com_a_primeira(&novo, &pagina(&[9], Some(9)));
        assert_eq!(linhas.iter().map(|p| p.id).collect::<Vec<_>>(), [9]);
        assert_eq!(proxima, Some(9));
    }

    #[test]
    fn trocar_o_filtro_esquece_as_paginas_do_filtro_anterior() {
        let a = filtro("a");
        let b = filtro("b");
        let mut s = Seguintes::default();
        s.juntar(&a, &a, pagina(&[3], None));
        // de volta para a primeira pagina de "b": as seguintes de "a" nao valem
        let (linhas, proxima) = s.com_a_primeira(&b, &pagina(&[10, 9], Some(9)));
        assert_eq!(linhas.iter().map(|p| p.id).collect::<Vec<_>>(), [10, 9]);
        assert_eq!(proxima, Some(9));
        // e a primeira seguinte de "b" substitui as de "a"
        s.juntar(&b, &b, pagina(&[8], None));
        assert_eq!(s.itens.iter().map(|p| p.id).collect::<Vec<_>>(), [8]);
    }
}
