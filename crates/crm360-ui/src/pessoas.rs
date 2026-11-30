// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A lista de pessoas e empresas: busca, estagio e "carregar mais" por cursor.
//!
//! A busca espera a pessoa parar de digitar (300 ms) e a resposta de uma busca antiga nunca aparece por cima da
//! nova: o pedido antigo e' descartado quando o filtro muda, e a pagina seguinte so' entra se o filtro ainda for
//! o mesmo de quando ela foi pedida.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::pessoa::{Estagio, Etiqueta, Pagina, PessoaResumo, TipoPessoa};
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
    pub(crate) tag: Option<String>,
}

impl Filtro {
    /// Algum filtro ligado (para o vazio dizer "ninguem com este filtro" e oferecer limpar).
    pub(crate) fn filtrando(&self) -> bool {
        !self.texto.trim().is_empty() || self.estagio.is_some() || self.tag.is_some()
    }
}

/// Quantas etiquetas aparecem como atalho de filtro.
const ETIQUETAS_NA_LISTA: usize = 12;

/// As etiquetas oferecidas como filtro: as mais usadas e, se a escolhida nao estiver entre elas, ela tambem
/// (escolhida pela ficha, ela pode ser pouco usada).
pub(crate) fn etiquetas_do_filtro(todas: &[Etiqueta], escolhida: Option<&str>) -> Vec<String> {
    let mut v: Vec<String> = todas
        .iter()
        .take(ETIQUETAS_NA_LISTA)
        .map(|e| e.nome.clone())
        .collect();
    if let Some(e) = escolhida {
        if !v.iter().any(|x| x == e) {
            v.insert(0, e.to_string());
        }
    }
    v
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
    if let Some(tag) = &f.tag {
        c.push_str(&format!("&tag={}", codificar(tag)));
    }
    if let Some(a) = antes_de {
        c.push_str(&format!("&antes_de={a}"));
    }
    c
}

/// As paginas que vieram depois da primeira.
///
/// Cada troca de filtro abre uma geracao nova; a pagina pedida numa geracao anterior e' descartada quando chega.
/// Comparar o filtro nao bastaria: "a" -> "ab" -> "a" volta ao mesmo filtro, e a pagina 3 pedida antes entraria
/// sem a pagina 2.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Seguintes {
    pub(crate) geracao: u32,
    pub(crate) itens: Vec<PessoaResumo>,
    pub(crate) proxima: Option<Option<i64>>,
}

impl Seguintes {
    /// O filtro mudou: esquece as paginas e abre uma geracao nova.
    pub(crate) fn recomecar(&mut self) {
        *self = Seguintes {
            geracao: self.geracao.wrapping_add(1),
            ..Default::default()
        };
    }

    /// Junta a pagina pedida na geracao `geracao`; de outra geracao, ela e' descartada.
    pub(crate) fn juntar(&mut self, geracao: u32, p: Pagina<PessoaResumo>) {
        if geracao != self.geracao {
            return;
        }
        self.itens.extend(p.itens);
        self.proxima = Some(p.proxima);
    }

    /// As linhas e o cursor, a partir da primeira pagina.
    pub(crate) fn com_a_primeira(
        &self,
        primeira: &Pagina<PessoaResumo>,
    ) -> (Vec<PessoaResumo>, Option<i64>) {
        let mut linhas = primeira.itens.clone();
        match self.proxima {
            Some(cursor) => {
                linhas.extend(self.itens.iter().cloned());
                (linhas, cursor)
            }
            None => (linhas, primeira.proxima),
        }
    }
}

#[component]
pub(crate) fn Pessoas() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut folha = use_context::<Signal<FolhaAberta>>();
    let mut filtro = use_context::<Signal<Filtro>>();
    let mut seguintes = use_signal(Seguintes::default);
    let etiquetas = use_resource(move || async move {
        api.ler::<Vec<Etiqueta>>("/etiquetas")
            .await
            .unwrap_or_default()
    });
    let mut limpar = move || {
        filtro.set(Filtro::default());
        seguintes.write().recomecar();
    };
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
        let geracao = seguintes.peek().geracao;
        match api
            .ler::<Pagina<PessoaResumo>>(&caminho(&filtro.peek(), Some(cursor)))
            .await
        {
            Ok(p) => seguintes.write().juntar(geracao, p),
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
    let etiquetas_da_lista = etiquetas_do_filtro(
        &etiquetas.read().clone().unwrap_or_default(),
        f.tag.as_deref(),
    );

    rsx! {
        div { class: "cabeca quebra",
            h1 { {t("pessoas.titulo")} }
            div { class: "acoes",
                if eu.perfil.pode(Permissao::CampoConfigurar) {
                    Link { class: "botao contorno pequeno", id: "ir-campos", to: Rota::ConfigurarCampos {}, {t("extra.config_link")} }
                }
                if eu.perfil.pode(Permissao::PessoaImportar) {
                    Link { class: "botao contorno pequeno", id: "ir-importar", to: Rota::Importar {}, {t("pessoas.importar")} }
                }
                if eu.perfil.pode(Permissao::PessoaExportar) && eu.perfil.pode(Permissao::DadoPessoalVer) {
                    a { class: "botao contorno pequeno", id: "exportar", href: "/api/v1/pessoas/exportar", download: "pessoas.csv", {t("pessoas.exportar")} }
                }
            }
        }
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
                    seguintes.write().recomecar();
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
                        seguintes.write().recomecar();
                    },
                    "{nome}"
                }
            }
        }
        if !etiquetas_da_lista.is_empty() {
            div { class: "chips", role: "group", id: "filtro-etiquetas",
                for tag in etiquetas_da_lista {
                    button {
                        class: if f.tag.as_deref() == Some(tag.as_str()) { "chip etiqueta ativo" } else { "chip etiqueta" },
                        "aria-pressed": if f.tag.as_deref() == Some(tag.as_str()) { "true" } else { "false" },
                        onclick: move |_| {
                            let mut w = filtro.write();
                            // a mesma etiqueta de novo desliga o filtro
                            w.tag = if w.tag.as_deref() == Some(tag.as_str()) { None } else { Some(tag.clone()) };
                            drop(w);
                            seguintes.write().recomecar();
                        },
                        "{tag}"
                    }
                }
            }
        }
        if f.filtrando() {
            div { class: "acoes",
                button { class: "link", id: "limpar-filtros", onclick: move |_| limpar(), {t("pessoas.limpar_filtros")} }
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
                let (linhas, proxima) = seguintes.read().com_a_primeira(p);
                let filtrando = f.filtrando();
                rsx! {
                    if linhas.is_empty() {
                        div { class: "cartao vazio", id: "vazio",
                            if filtrando {
                                p { {t("pessoas.nada_encontrado")} }
                                button { class: "botao", id: "vazio-limpar", onclick: move |_| limpar(), {t("pessoas.limpar_filtros")} }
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
            campos: vec![],
        }
    }

    fn pagina(ids: &[i64], proxima: Option<i64>) -> Pagina<PessoaResumo> {
        Pagina {
            itens: ids.iter().map(|i| pessoa(*i)).collect(),
            proxima,
        }
    }

    fn ids(linhas: &[PessoaResumo]) -> Vec<i64> {
        linhas.iter().map(|p| p.id).collect()
    }

    #[test]
    fn o_caminho_leva_so_o_que_foi_filtrado() {
        assert_eq!(caminho(&Filtro::default(), None), "/pessoas?limite=30");
        let f = Filtro {
            texto: "  são paulo ".into(),
            estagio: Some(Estagio::EmNegociacao),
            tag: Some("cliente antigo".into()),
        };
        assert_eq!(
            caminho(&f, Some(41)),
            "/pessoas?limite=30&texto=s%C3%A3o%20paulo&estagio=em_negociacao&tag=cliente%20antigo&antes_de=41"
        );
    }

    #[test]
    fn qualquer_filtro_ligado_conta_como_filtrando() {
        assert!(!Filtro::default().filtrando());
        assert!(!Filtro {
            texto: "   ".into(),
            ..Default::default()
        }
        .filtrando());
        assert!(Filtro {
            texto: "a".into(),
            ..Default::default()
        }
        .filtrando());
        assert!(Filtro {
            estagio: Some(Estagio::Cliente),
            ..Default::default()
        }
        .filtrando());
        assert!(Filtro {
            tag: Some("vip".into()),
            ..Default::default()
        }
        .filtrando());
    }

    #[test]
    fn as_etiquetas_do_filtro_sao_as_mais_usadas_e_a_escolhida() {
        let todas: Vec<Etiqueta> = (0..20)
            .map(|i| Etiqueta {
                nome: format!("t{i}"),
                pessoas: 20 - i,
            })
            .collect();
        let v = etiquetas_do_filtro(&todas, None);
        assert_eq!(v.len(), 12);
        assert_eq!(v[0], "t0");
        let v = etiquetas_do_filtro(&todas, Some("t3"));
        assert_eq!(v.len(), 12, "ja' esta entre as mais usadas");
        let v = etiquetas_do_filtro(&todas, Some("rara"));
        assert_eq!(v.len(), 13);
        assert_eq!(v[0], "rara");
        assert!(etiquetas_do_filtro(&[], None).is_empty());
    }

    #[test]
    fn a_pagina_seguinte_entra_depois_da_primeira() {
        let mut s = Seguintes::default();
        let primeira = pagina(&[9, 8], Some(8));
        let (linhas, proxima) = s.com_a_primeira(&primeira);
        assert_eq!(ids(&linhas), [9, 8]);
        assert_eq!(proxima, Some(8), "sem seguintes, vale o cursor da primeira");
        let g = s.geracao;
        s.juntar(g, pagina(&[7, 6], Some(6)));
        let (linhas, proxima) = s.com_a_primeira(&primeira);
        assert_eq!(ids(&linhas), [9, 8, 7, 6]);
        assert_eq!(proxima, Some(6));
        s.juntar(g, pagina(&[5], None));
        let (linhas, proxima) = s.com_a_primeira(&primeira);
        assert_eq!(linhas.len(), 5);
        assert_eq!(proxima, None, "a ultima pagina encerra o cursor");
    }

    #[test]
    fn pagina_pedida_antes_de_trocar_o_filtro_nao_entra() {
        let mut s = Seguintes::default();
        // pediu "mais" com o filtro "a"; antes da resposta, digitou "ab"
        let pedida_em = s.geracao;
        s.recomecar();
        s.juntar(pedida_em, pagina(&[3, 2], Some(2)));
        let (linhas, proxima) = s.com_a_primeira(&pagina(&[9], Some(9)));
        assert_eq!(ids(&linhas), [9]);
        assert_eq!(proxima, Some(9));
    }

    #[test]
    fn voltar_ao_mesmo_filtro_nao_aceita_a_pagina_atrasada() {
        // "a" -> "ab" -> "a": o filtro e' o mesmo de quando a pagina foi pedida, mas a primeira pagina foi
        // pedida de novo; a pagina atrasada entraria sem a anterior a ela
        let mut s = Seguintes::default();
        let pedida_em = s.geracao;
        s.recomecar();
        s.recomecar();
        s.juntar(pedida_em, pagina(&[3], None));
        assert!(s.itens.is_empty());
        assert_eq!(s.proxima, None);
    }

    #[test]
    fn recomecar_esquece_as_paginas_ja_juntadas() {
        let mut s = Seguintes::default();
        let g = s.geracao;
        s.juntar(g, pagina(&[3], None));
        s.recomecar();
        let (linhas, proxima) = s.com_a_primeira(&pagina(&[10, 9], Some(9)));
        assert_eq!(ids(&linhas), [10, 9]);
        assert_eq!(proxima, Some(9));
        let g = s.geracao;
        s.juntar(g, pagina(&[8], None));
        assert_eq!(ids(&s.itens), [8]);
    }
}
