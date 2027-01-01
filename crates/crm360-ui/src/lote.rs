// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Acao em lote" na lista de pessoas: por ou tirar uma etiqueta, trocar o responsavel ou agendar uma tarefa para
//! todas as pessoas do filtro de agora (com o segmento).
//!
//! A tela manda o FILTRO, nunca os ids das linhas carregadas: o lote pega todas as pessoas do filtro, nao so' a
//! pagina na tela. O numero do botao vem da previa do servidor; se a lista mudar ate' o clique, o servidor recusa
//! (`lote.mudou`) e a tela conta de novo.

use crm360_tipos::lote::{AcaoLote, LoteFeito, PedidoLote, PreviaLote, TipoAcaoLote};
use crm360_tipos::pessoa::{BuscaPessoas, Etiqueta, Responsavel};
use crm360_tipos::tarefa::TipoTarefa;
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::entrar::Falha;
use crate::pessoas::{Filtro, FiltroCampo};
use crate::tarefa::{atalhos, nome_do_tipo};
use crate::textos::t;
use crate::use_eu;

/// O filtro da lista como selecao do lote (o mesmo que `pessoas::caminho` manda na URL, sem pagina nem colunas).
pub(crate) fn busca_do_filtro(f: &Filtro) -> BuscaPessoas {
    let mut b = BuscaPessoas {
        texto: f.texto.trim().to_string(),
        estagio: f.estagio,
        tag: f.tag.clone(),
        segmento_id: f.segmento,
        ..Default::default()
    };
    campo_na_busca(&f.campo, &mut b);
    f.recorte.na_busca(&mut b);
    b
}

/// O filtro por campo na busca; faixa sem nenhum limite ainda nao filtra (como na lista).
fn campo_na_busca(c: &FiltroCampo, b: &mut BuscaPessoas) {
    if c.chave.is_empty() {
        return;
    }
    match c.condicao.as_str() {
        "com" => b.campo_vazio = Some(false),
        "sem" => b.campo_vazio = Some(true),
        "faixa" => {
            if c.de.trim().is_empty() && c.ate.trim().is_empty() {
                return;
            }
            b.campo_de = c.de.trim().to_string();
            b.campo_ate = c.ate.trim().to_string();
        }
        outra => match outra.strip_prefix("v:") {
            Some(v) => b.campo_valor = v.to_string(),
            None => return,
        },
    }
    b.campo = c.chave.clone();
}

/// O que a folha esta montando.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Rascunho {
    pub(crate) acao: TipoAcaoLote,
    pub(crate) etiqueta: String,
    /// `None` = sem responsavel (na ficha) ou eu (na tarefa).
    pub(crate) responsavel: Option<i64>,
    pub(crate) titulo: String,
    pub(crate) tipo: TipoTarefa,
    pub(crate) dia: String,
    pub(crate) hora: String,
}

impl Rascunho {
    fn novo(dia: String) -> Self {
        Self {
            acao: TipoAcaoLote::EtiquetaPor,
            etiqueta: String::new(),
            responsavel: None,
            titulo: String::new(),
            tipo: TipoTarefa::default(),
            dia,
            hora: String::new(),
        }
    }

    /// A acao so' com os campos que ela usa (o servidor recusa o que sobra).
    pub(crate) fn acao(&self) -> AcaoLote {
        let base = AcaoLote {
            acao: self.acao,
            ..Default::default()
        };
        match self.acao {
            TipoAcaoLote::EtiquetaPor | TipoAcaoLote::EtiquetaTirar => AcaoLote {
                etiqueta: self.etiqueta.clone(),
                ..base
            },
            TipoAcaoLote::Responsavel => AcaoLote {
                responsavel_id: self.responsavel,
                ..base
            },
            TipoAcaoLote::Tarefa => AcaoLote {
                responsavel_id: self.responsavel,
                titulo: self.titulo.clone(),
                tipo_tarefa: Some(self.tipo),
                dia: self.dia.clone(),
                hora: self.hora.clone(),
                ..base
            },
        }
    }
}

/// O nome da acao no seletor.
pub(crate) fn nome_da_acao(a: TipoAcaoLote) -> &'static str {
    match a {
        TipoAcaoLote::EtiquetaPor => t("lote.etiqueta_por"),
        TipoAcaoLote::EtiquetaTirar => t("lote.etiqueta_tirar"),
        TipoAcaoLote::Responsavel => t("lote.responsavel"),
        TipoAcaoLote::Tarefa => t("lote.tarefa"),
    }
}

/// O texto do botao pela previa: aplicar em N, ou por que nao da'.
pub(crate) fn texto_do_botao(p: &PreviaLote) -> String {
    match p.total {
        0 => t("lote.ninguem").to_string(),
        n if n > p.teto => t("lote.demais_tela")
            .replace("{n}", &n.to_string())
            .replace("{teto}", &p.teto.to_string()),
        1 => t("lote.aplicar_uma").to_string(),
        n => t("lote.aplicar_varias").replace("{n}", &n.to_string()),
    }
}

/// O resultado em uma linha.
pub(crate) fn texto_do_resultado(f: &LoteFeito) -> String {
    let n = |chave_uma: &str, chave_varias: &str, v: i64| match v {
        1 => t(chave_uma).to_string(),
        v => t(chave_varias).replace("{n}", &v.to_string()),
    };
    if f.alterados == 0 {
        return n("lote.nada_mudou_uma", "lote.nada_mudou", f.sem_mudanca);
    }
    let mut s = n("lote.feito_uma", "lote.feito", f.alterados);
    if f.sem_mudanca > 0 {
        s.push(' ');
        s.push_str(&n("lote.ja_estava", "lote.ja_estavam", f.sem_mudanca));
    }
    s
}
/// A permissao que a acao pede (a mesma do servidor).
fn pode(perfil: crm360_tipos::acesso::Perfil, a: TipoAcaoLote) -> bool {
    use crm360_tipos::acesso::Permissao;
    perfil.pode(match a {
        TipoAcaoLote::Tarefa => Permissao::TarefaEscrever,
        _ => Permissao::PessoaEscrever,
    })
}

/// A folha do lote sobre o filtro de agora.
#[component]
pub(crate) fn FolhaLote(filtro: Filtro, feito: Callback<()>, fechar: Callback<()>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let hoje = crate::hoje_no_fuso(eu.fuso_minutos);
    let mut r = use_signal(|| Rascunho::novo((hoje + time::Duration::days(1)).to_string()));
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut resultado = use_signal(|| None::<LoteFeito>);
    let mut enviando = use_signal(|| false);
    let busca = busca_do_filtro(&filtro);
    let busca_previa = busca.clone();
    // so' a troca de acao conta de novo (a previa pede a permissao dela), nao cada letra do titulo
    let tipo_da_acao = use_memo(move || r.read().acao);
    let mut previa = use_resource(move || {
        let busca = busca_previa.clone();
        async move {
            let acao = AcaoLote {
                acao: tipo_da_acao(),
                ..Default::default()
            };
            api.enviar::<PreviaLote, _>(
                Metodo::Post,
                "/pessoas/lote/previa",
                &PedidoLote {
                    busca,
                    acao,
                    total: 0,
                    chave_pedido: String::new(),
                },
            )
            .await
        }
    });
    let responsaveis = use_resource(move || async move {
        api.ler::<Vec<Responsavel>>("/responsaveis")
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });
    let etiquetas = use_resource(move || async move {
        api.ler::<Vec<Etiqueta>>("/etiquetas")
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });
    // com o lote no ar a folha espera a resposta (o pedido tem prazo): fechar perderia a conta do que mudou
    let sair = move || {
        if !enviando() {
            fechar.call(());
        }
    };
    let aplicar = move |total: i64| {
        let busca = busca.clone();
        async move {
            if enviando() {
                return;
            }
            enviando.set(true);
            erro.set(None);
            if let Err(e) = crate::datas::conferir(&["folha-lote"]).await {
                erro.set(Some(e));
                enviando.set(false);
                return;
            }
            let p = PedidoLote {
                busca,
                acao: r.peek().acao(),
                total,
                chave_pedido: String::new(),
            };
            match api.criar::<LoteFeito, _>("/pessoas/lote", &p).await {
                Ok(f) => {
                    resultado.set(Some(f));
                    feito.call(());
                }
                Err(e) => {
                    if e.codigo == "lote.mudou" {
                        previa.restart();
                    }
                    erro.set(Some(e));
                }
            }
            enviando.set(false);
        }
    };

    let rr = r();
    let e = erro();
    let do_campo = |c: &str| e.as_ref().and_then(|e| e.do_campo(c)).map(str::to_string);
    let geral = e
        .clone()
        .filter(|e| e.campos.is_empty() || e.do_campo("busca").is_some());
    let acoes: Vec<TipoAcaoLote> = TipoAcaoLote::TODOS
        .iter()
        .copied()
        .filter(|a| pode(eu.perfil, *a))
        .collect();
    let de_todos = eu
        .perfil
        .pode(crm360_tipos::acesso::Permissao::TarefaDeTodos);
    let pessoas = responsaveis.read().clone().unwrap_or_default();
    let tags: Vec<String> = etiquetas
        .read()
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.nome)
        .collect();

    rsx! {
        div { class: "veu", onclick: move |_| sair(),
            div { class: "folha", id: "folha-lote", role: "dialog", "aria-label": t("lote.titulo"),
                onclick: move |ev| ev.stop_propagation(),
                div { class: "pega" }
                h2 { class: "titulo-folha", {t("lote.titulo")} }
                p { class: "legenda", {t("lote.explica")} }
                if let Some(f) = resultado() {
                    div { class: "aviso ok", id: "lote-resultado", role: "status", {texto_do_resultado(&f)} }
                    div { class: "acoes",
                        button { class: "botao cheio", id: "lote-fechar", onclick: move |_| sair(), {t("geral.fechar")} }
                    }
                } else {
                    div { class: "campo",
                        span { {t("lote.acao")} }
                        div { class: "chips", role: "radiogroup", "aria-label": t("lote.acao"),
                            for a in acoes {
                                button {
                                    class: if rr.acao == a { "chip ativo" } else { "chip" },
                                    role: "radio",
                                    "aria-checked": if rr.acao == a { "true" } else { "false" },
                                    "data-acao": a.codigo(),
                                    onclick: move |_| { r.write().acao = a; erro.set(None); },
                                    {nome_da_acao(a)}
                                }
                            }
                        }
                    }
                    match rr.acao {
                        TipoAcaoLote::EtiquetaPor | TipoAcaoLote::EtiquetaTirar => rsx! {
                            label { class: "campo",
                                span { {t("lote.etiqueta")} }
                                input { id: "lote-etiqueta", list: "lote-etiquetas", autocomplete: "off", maxlength: "40",
                                    value: "{rr.etiqueta}", oninput: move |ev| r.write().etiqueta = ev.value() }
                                datalist { id: "lote-etiquetas",
                                    for x in tags { option { value: "{x}" } }
                                }
                                if let Some(m) = do_campo("etiqueta") { small { class: "erro-campo", "{m}" } }
                            }
                        },
                        TipoAcaoLote::Responsavel => rsx! {
                            label { class: "campo",
                                span { {t("lote.novo_responsavel")} }
                                select { id: "lote-responsavel",
                                    onchange: move |ev: FormEvent| r.write().responsavel = ev.value().parse().ok(),
                                    option { value: "", selected: rr.responsavel.is_none(), {t("lote.sem_responsavel")} }
                                    for p in pessoas.clone() {
                                        option { value: "{p.id}", selected: rr.responsavel == Some(p.id), "{p.nome}" }
                                    }
                                }
                                if let Some(m) = do_campo("responsavel_id") { small { class: "erro-campo", "{m}" } }
                            }
                        },
                        TipoAcaoLote::Tarefa => rsx! {
                            div { class: "campo",
                                span { {t("tarefa.tipo")} }
                                div { class: "chips", role: "radiogroup", "aria-label": t("tarefa.tipo"),
                                    for tipo in TipoTarefa::TODOS {
                                        button {
                                            class: if rr.tipo == tipo { "chip ativo" } else { "chip" },
                                            role: "radio",
                                            "aria-checked": if rr.tipo == tipo { "true" } else { "false" },
                                            "data-tipo": tipo.codigo(),
                                            onclick: move |_| r.write().tipo = tipo,
                                            {nome_do_tipo(tipo)}
                                        }
                                    }
                                }
                            }
                            label { class: "campo",
                                span { {t("tarefa.titulo")} }
                                input { id: "lote-titulo", autocomplete: "off", value: "{rr.titulo}",
                                    oninput: move |ev| r.write().titulo = ev.value() }
                                if let Some(m) = do_campo("titulo") { small { class: "erro-campo", "{m}" } }
                            }
                            div { class: "campo",
                                span { {t("tarefa.dia")} }
                                div { class: "chips",
                                    for (chave, d) in atalhos(hoje) {
                                        button {
                                            class: if rr.dia == d.to_string() { "chip ativo" } else { "chip" },
                                            "data-atalho": chave,
                                            onclick: move |_| r.write().dia = d.to_string(),
                                            {t(chave)}
                                        }
                                    }
                                }
                                div { class: "lado-a-lado",
                                    label { class: "campo",
                                        span { class: "so-leitor", {t("tarefa.dia")} }
                                        input { id: "lote-dia", r#type: "date", "data-campo": "dia", min: "{hoje}", value: "{rr.dia}",
                                            oninput: move |ev| r.write().dia = ev.value() }
                                        if let Some(m) = do_campo("dia") { small { class: "erro-campo", "{m}" } }
                                    }
                                    label { class: "campo",
                                        span { {t("tarefa.hora")} }
                                        input { id: "lote-hora", r#type: "time", "data-campo": "hora", value: "{rr.hora}",
                                            oninput: move |ev| r.write().hora = ev.value() }
                                        if let Some(m) = do_campo("hora") { small { class: "erro-campo", "{m}" } }
                                    }
                                }
                            }
                            if de_todos {
                                label { class: "campo",
                                    span { {t("tarefa.responsavel")} }
                                    select { id: "lote-quem-faz",
                                        onchange: move |ev: FormEvent| r.write().responsavel = ev.value().parse().ok(),
                                        option { value: "", selected: rr.responsavel.is_none(), {t("lote.eu_faco")} }
                                        for p in pessoas.clone().into_iter().filter(|p| p.id != eu.id) {
                                            option { value: "{p.id}", selected: rr.responsavel == Some(p.id), "{p.nome}" }
                                        }
                                    }
                                    if let Some(m) = do_campo("responsavel_id") { small { class: "erro-campo", "{m}" } }
                                }
                            }
                        },
                    }
                    if let Some(g) = geral { Falha { erro: g } }
                    div { class: "acoes",
                        match &*previa.read() {
                            // a conta de outra acao nao vale para esta
                            _ if *previa.state().read() == UseResourceState::Pending => rsx! { button { class: "botao cheio", disabled: true, {t("segmento.contando")} } },
                            None => rsx! { button { class: "botao cheio", disabled: true, {t("segmento.contando")} } },
                            Some(Err(x)) => rsx! { Falha { erro: x.clone() } },
                            Some(Ok(p)) => {
                                let p = *p;
                                let ok = p.total > 0 && p.total <= p.teto;
                                rsx! {
                                    button { class: "botao cheio", id: "lote-aplicar", disabled: !ok || enviando(),
                                        onclick: move |_| aplicar(p.total),
                                        {texto_do_botao(&p)}
                                    }
                                }
                            }
                        }
                        button { class: "link", onclick: move |_| sair(), {t("geral.cancelar")} }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::pessoa::Estagio;

    #[test]
    fn a_selecao_e_o_filtro_da_lista_sem_pagina() {
        let f = Filtro {
            texto: "  ana ".into(),
            estagio: Some(Estagio::Cliente),
            tag: Some("vip".into()),
            campo: FiltroCampo {
                chave: "plano".into(),
                condicao: "v:ouro".into(),
                ..Default::default()
            },
            segmento: Some(7),
            recorte: crate::pessoas::Recorte::default(),
        };
        let b = busca_do_filtro(&f);
        assert_eq!(b.texto, "ana");
        assert_eq!(b.estagio, Some(Estagio::Cliente));
        assert_eq!(b.tag.as_deref(), Some("vip"));
        assert_eq!(
            (b.campo.as_str(), b.campo_valor.as_str()),
            ("plano", "ouro")
        );
        assert_eq!(b.segmento_id, Some(7));
        assert_eq!((b.limite, b.antes_de), (0, None));
        assert!(b.colunas.is_empty());
    }

    #[test]
    fn o_recorte_do_painel_entra_na_selecao() {
        let b = busca_do_filtro(&Filtro {
            recorte: crate::pessoas::Recorte {
                responsavel: Some(3),
                criada_de: "2026-11-01".into(),
                criada_ate: "2026-11-30".into(),
                origem: Some(String::new()),
                contato: Some(crm360_tipos::pessoa::FaixaContato::Nunca),
            },
            ..Default::default()
        });
        assert_eq!(b.responsavel_id, Some(3));
        assert_eq!(
            (b.criada_de.as_str(), b.criada_ate.as_str()),
            ("2026-11-01", "2026-11-30")
        );
        assert_eq!(b.origem.as_deref(), Some(""));
        assert_eq!(b.contato, Some(crm360_tipos::pessoa::FaixaContato::Nunca));
    }

    #[test]
    fn o_campo_vai_para_a_busca_como_na_url() {
        let com = |condicao: &str, de: &str, ate: &str| {
            busca_do_filtro(&Filtro {
                campo: FiltroCampo {
                    chave: "k".into(),
                    condicao: condicao.into(),
                    de: de.into(),
                    ate: ate.into(),
                },
                ..Default::default()
            })
        };
        assert_eq!(com("com", "", "").campo_vazio, Some(false));
        assert_eq!(com("sem", "", "").campo_vazio, Some(true));
        let b = com("faixa", " 1 ", "");
        assert_eq!(
            (b.campo.as_str(), b.campo_de.as_str(), b.campo_ate.as_str()),
            ("k", "1", "")
        );
        // faixa sem limite e condicao desconhecida nao filtram
        assert!(com("faixa", " ", "").campo.is_empty());
        assert!(com("x", "", "").campo.is_empty());
        assert!(com("com", "", "").campo == "k");
        assert!(busca_do_filtro(&Filtro::default()).campo.is_empty());
    }

    #[test]
    fn a_acao_so_leva_o_que_usa() {
        let mut r = Rascunho::novo("2030-01-02".into());
        r.etiqueta = "vip".into();
        r.responsavel = Some(3);
        r.titulo = "Ligar".into();
        r.hora = "10:00".into();
        let a = r.acao();
        assert_eq!((a.etiqueta.as_str(), a.responsavel_id), ("vip", None));
        assert!(a.titulo.is_empty() && a.dia.is_empty() && a.tipo_tarefa.is_none());
        r.acao = TipoAcaoLote::EtiquetaTirar;
        assert_eq!(r.acao().etiqueta, "vip");
        r.acao = TipoAcaoLote::Responsavel;
        let a = r.acao();
        assert_eq!((a.etiqueta.as_str(), a.responsavel_id), ("", Some(3)));
        assert!(a.titulo.is_empty() && a.hora.is_empty());
        r.acao = TipoAcaoLote::Tarefa;
        let a = r.acao();
        assert_eq!(
            (
                a.titulo.as_str(),
                a.dia.as_str(),
                a.hora.as_str(),
                a.responsavel_id
            ),
            ("Ligar", "2030-01-02", "10:00", Some(3))
        );
        assert_eq!(a.tipo_tarefa, Some(TipoTarefa::default()));
        assert!(a.etiqueta.is_empty());
    }

    #[test]
    fn o_botao_diz_quantas_ou_por_que_nao() {
        let p = |total| PreviaLote { total, teto: 500 };
        assert_eq!(texto_do_botao(&p(0)), t("lote.ninguem"));
        assert_eq!(texto_do_botao(&p(1)), t("lote.aplicar_uma"));
        assert_eq!(texto_do_botao(&p(500)), "Aplicar em 500 pessoas");
        assert_eq!(
            texto_do_botao(&p(501)),
            "501 pessoas: o máximo é 500 por vez. Estreite o filtro."
        );
    }

    #[test]
    fn o_resultado_conta_as_que_ja_estavam() {
        let f = |alterados, sem_mudanca| LoteFeito {
            lote_id: 1,
            total: alterados + sem_mudanca,
            alterados,
            sem_mudanca,
        };
        assert_eq!(texto_do_resultado(&f(3, 0)), "Feito em 3 pessoas.");
        assert_eq!(
            texto_do_resultado(&f(1, 2)),
            "Feito em 1 pessoa. 2 já estavam assim."
        );
        assert_eq!(
            texto_do_resultado(&f(0, 1)),
            "Nada mudou: ela já estava assim."
        );
        assert_eq!(
            texto_do_resultado(&f(0, 2)),
            "Nada mudou: as 2 já estavam assim."
        );
        assert_eq!(
            texto_do_resultado(&f(2, 1)),
            "Feito em 2 pessoas. 1 já estava assim."
        );
    }

    #[test]
    fn so_aparece_a_acao_que_o_perfil_faz() {
        use crm360_tipos::acesso::Perfil;
        assert!(TipoAcaoLote::TODOS
            .iter()
            .all(|a| pode(Perfil::Vendedor, *a)));
        assert!(!TipoAcaoLote::TODOS
            .iter()
            .any(|a| pode(Perfil::Consulta, *a)));
    }
}
