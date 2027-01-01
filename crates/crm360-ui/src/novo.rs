// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cadastro rapido: o nome, um contato, como a pessoa chegou e os campos customizados obrigatorios (a ficha nova nao
//! grava sem eles). O resto fica para a ficha.
//!
//! O que foi digitado mora num rascunho acima das telas: fechar a folha ou trocar de tela nao perde nada. Enquanto
//! a pessoa digita o contato, a tela pergunta ao servidor se ja' existe ficha com ele e avisa antes de salvar.

use std::collections::BTreeMap;

use crm360_tipos::campo::Campos;
use crm360_tipos::pessoa::{
    Contato, Gravado, Parecida, PedidoParecidas, PessoaEntrada, TipoPessoa,
};
use dioxus::prelude::*;

use crate::api::{esperar, use_api, ErroApi, Metodo};
use crate::entrar::Falha;
use crate::formato::{contato_para_conferir, nome_da_origem, tipo_do_contato_digitado, ORIGENS};
use crate::textos::t;
use crate::{Catalogo, FolhaAberta, Rota};

/// O que o usuario ja' digitou e ainda nao salvou.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Rascunho {
    pub(crate) tipo: TipoPessoa,
    pub(crate) nome: String,
    pub(crate) contato: String,
    pub(crate) origem: String,
    /// O valor de cada campo customizado obrigatorio, pela chave.
    pub(crate) extras: BTreeMap<String, String>,
}

impl Rascunho {
    /// A pessoa ja' escreveu alguma coisa na ficha nova.
    pub(crate) fn digitou(&self) -> bool {
        [&self.nome, &self.contato, &self.origem]
            .into_iter()
            .chain(self.extras.values())
            .any(|v| !v.trim().is_empty())
    }

    /// Pode salvar quando ha' nome, sem contar espacos (o contato e' opcional: ha' quem chegue so' com o nome).
    pub(crate) fn completo(&self) -> bool {
        !self.nome.trim().is_empty()
    }

    /// O pedido para a API.
    pub(crate) fn entrada(&self, ignorar_parecidas: bool) -> PessoaEntrada {
        let contato = self.contato.trim();
        let contatos = if contato.is_empty() {
            vec![]
        } else {
            vec![Contato {
                id: None,
                tipo: tipo_do_contato_digitado(contato),
                valor: contato.into(),
                rotulo: String::new(),
                principal: true,
            }]
        };
        PessoaEntrada {
            tipo: self.tipo,
            nome: self.nome.trim().into(),
            origem: self.origem.clone(),
            contatos,
            campos: self
                .extras
                .iter()
                .filter(|(_, v)| !v.trim().is_empty())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            ignorar_parecidas,
            ..Default::default()
        }
    }
}

/// A mensagem do campo do contato: o servidor aponta `contatos.0.valor`.
const CAMPO_CONTATO: &str = "contatos.0.valor";

#[component]
pub(crate) fn Folha() -> Element {
    let api = use_api();
    let navegador = use_navigator();
    let catalogo = use_context::<Signal<Catalogo>>();
    let mut rascunho = use_context::<Signal<Rascunho>>();
    let mut aberta = use_context::<Signal<FolhaAberta>>();
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);

    // aviso enquanto digita (sem resposta, nada aparece: o servidor confere de novo ao salvar): espera parar de digitar e so' pergunta com contato de cara completa
    let parecidas = use_resource(move || async move {
        let contato = rascunho().contato;
        if !contato_para_conferir(&contato) {
            return Vec::new();
        }
        esperar(400).await;
        let pedido = PedidoParecidas {
            documento: String::new(),
            contatos: vec![Contato {
                id: None,
                tipo: tipo_do_contato_digitado(&contato),
                valor: contato.trim().into(),
                rotulo: String::new(),
                principal: true,
            }],
            nome: rascunho.peek().nome.clone(),
            excluir: None,
        };
        api.enviar::<Vec<Parecida>, _>(Metodo::Post, "/pessoas/parecidas", &pedido)
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });

    // os obrigatorios ativos: a ficha nova nao grava sem eles
    let obrigatorios = use_resource(move || async move {
        api.ler::<Campos>("/campos?alvo=pessoa")
            .await
            .map_err(|e| api.faltou(e))
            .map(|c| {
                c.itens
                    .iter()
                    .filter(|d| d.ativo && d.obrigatorio)
                    .map(crate::extras::vazio_da_definicao)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    });

    // com o pedido no ar a folha nao fecha nem muda (`inert`): o que se digitasse ali nao iria, e salvar de novo criaria outro
    let mut fechar = move || {
        if !enviando() {
            aberta.set(FolhaAberta(false));
        }
    };
    let mut abrir_ficha = move |id: i64| {
        aberta.set(FolhaAberta(false));
        navegador.push(Rota::Ficha { id });
    };

    let salvar = move |ignorar: bool| async move {
        let enviado = rascunho.peek().clone();
        if enviando() || !enviado.completo() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        if let Err(e) = crate::datas::conferir(&["folha"]).await {
            erro.set(Some(e));
            enviando.set(false);
            return;
        }
        let entrada = enviado.entrada(ignorar);
        // a folha pode sair antes da resposta: o rascunho gravado sai mesmo assim
        let gravou = move |_: &Gravado| {
            if *rascunho.peek() == enviado {
                rascunho.set(Rascunho::default());
            }
        };
        match api
            .criar_e::<Gravado, _>("/pessoas", &entrada, gravou)
            .await
        {
            Ok(g) => {
                aberta.set(FolhaAberta(false));
                navegador.push(Rota::Ficha { id: g.id });
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };

    let r = rascunho();
    let e = erro();
    let erro_nome = e
        .as_ref()
        .and_then(|e| e.do_campo("nome"))
        .map(str::to_string);
    let erro_contato = e
        .as_ref()
        .and_then(|e| e.do_campo(CAMPO_CONTATO))
        .map(str::to_string);
    let duplicidade = e.as_ref().filter(|e| !e.parecidas.is_empty()).cloned();
    let geral = e.clone().filter(|e| e.parecidas.is_empty()).and_then(|e| {
        // CALADO-OK: sem a lista nenhuma caixa foi desenhada, e a recusa aparece no geral
        let desenhados = obrigatorios.read().clone().unwrap_or_default();
        e.sem_caixa_com(&["nome", CAMPO_CONTATO], &desenhados)
    });
    // o aviso ao digitar some quando o erro de duplicidade ja' mostra as mesmas fichas
    let avisar: Vec<Parecida> = if duplicidade.is_some() {
        vec![]
    } else {
        parecidas.read().clone().unwrap_or_default()
    };
    let cat = catalogo();

    rsx! {
        crate::folha::Veu {
            fechar: move |_| fechar(),
            enviando,
            form {
                class: "folha",
                id: "folha",
                "inert": enviando().then_some(""),
                onclick: move |ev| ev.stop_propagation(),
                onsubmit: move |ev: FormEvent| async move {
                    ev.prevent_default();
                    salvar(false).await;
                },
                div { class: "pega" }
                h2 { class: "titulo-folha", {t("novo.titulo")} }
                p { class: "suave", {t("novo.explica")} }
                div { class: "segmento", role: "group",
                    for (tipo, nome) in [(TipoPessoa::Fisica, t("novo.pessoa")), (TipoPessoa::Juridica, t("novo.empresa"))] {
                        button {
                            r#type: "button",
                            class: if r.tipo == tipo { "ativo" } else { "" },
                            "aria-pressed": if r.tipo == tipo { "true" } else { "false" },
                            onclick: move |_| rascunho.write().tipo = tipo,
                            "{nome}"
                        }
                    }
                }
                label { class: "campo",
                    span { {t("novo.nome")} }
                    input {
                        id: "novo-nome",
                        autocomplete: "off",
                        placeholder: t("novo.nome_dica"),
                        value: "{r.nome}",
                        oninput: move |e| rascunho.write().nome = e.value(),
                    }
                    if let Some(m) = erro_nome { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("novo.contato")} }
                    input {
                        id: "novo-contato",
                        autocomplete: "off",
                        placeholder: t("novo.contato_dica"),
                        value: "{r.contato}",
                        oninput: move |e| rascunho.write().contato = e.value(),
                    }
                    if let Some(m) = erro_contato { small { class: "erro-campo", id: "erro-contato", "{m}" } }
                }
                for p in avisar {
                    div { class: "aviso", id: "aviso-parecida",
                        span {
                            {t("novo.ja_existe").replace("{motivo}", &cat.texto(&p.motivo))}
                            " "
                            button {
                                r#type: "button",
                                class: "link",
                                onclick: move |_| abrir_ficha(p.id),
                                "{p.nome}"
                            }
                        }
                    }
                }
                for c in obrigatorios.read().clone().unwrap_or_default() {
                    crate::extras::EntradaExtra {
                        key: "{c.id}",
                        v: c.clone(),
                        valor: r.extras.get(&c.chave).cloned().unwrap_or_default(),
                        erro: crate::extras::erro_do_extra(&e, &c.chave),
                        ao_mudar: move |valor: String| {
                            rascunho.write().extras.insert(c.chave.clone(), valor);
                        },
                    }
                }
                label { class: "campo",
                    span { {t("novo.origem")} }
                    select {
                        id: "novo-origem",
                        value: "{r.origem}",
                        onchange: move |e| rascunho.write().origem = e.value(),
                        option { value: "", {t("novo.origem_nao_sei")} }
                        for o in ORIGENS {
                            option { value: o, selected: r.origem == o, {nome_da_origem(o)} }
                        }
                    }
                }
                if let Some(d) = duplicidade {
                    div { class: "falha", id: "duplicidade", role: "alert",
                        span { "{d.mensagem}" }
                        for p in d.parecidas.clone() {
                            button {
                                r#type: "button",
                                class: "link",
                                onclick: move |_| abrir_ficha(p.id),
                                {t("novo.abrir").replace("{nome}", &p.nome)}
                            }
                        }
                        button {
                            r#type: "button",
                            class: "botao",
                            id: "salvar-mesmo-assim",
                            disabled: enviando(),
                            onclick: move |_| salvar(true),
                            {t("novo.outra_pessoa")}
                        }
                    }
                }
                if let Some(e) = geral {
                    Falha { erro: e }
                }
                div { class: "acoes fim",
                    button { r#type: "button", class: "botao", id: "cancelar", onclick: move |_| fechar(), {t("geral.fechar")} }
                    button {
                        r#type: "submit",
                        class: "botao cheio",
                        id: "salvar",
                        disabled: enviando() || !r.completo(),
                        {t("novo.salvar")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::pessoa::TipoContato;

    #[test]
    fn so_o_nome_e_obrigatorio() {
        let r = |nome: &str| Rascunho {
            nome: nome.into(),
            ..Default::default()
        };
        assert!(!Rascunho::default().completo());
        assert!(!r("   ").completo());
        assert!(r("Helena").completo());
    }

    #[test]
    fn o_pedido_leva_o_contato_pelo_tipo_e_sem_espacos_nas_pontas() {
        let r = Rascunho {
            tipo: TipoPessoa::Juridica,
            nome: "  Padaria Aurora ".into(),
            contato: " contato@aurora.com.br ".into(),
            origem: "indicacao".into(),
            extras: [
                ("como_conheceu".to_string(), "Instagram".to_string()),
                ("plano".to_string(), "  ".to_string()),
            ]
            .into(),
        };
        let e = r.entrada(false);
        let campos: Vec<&str> = e.campos.keys().map(String::as_str).collect();
        assert_eq!(campos, ["como_conheceu"], "o campo em branco nao vai");
        assert_eq!(e.tipo, TipoPessoa::Juridica);
        assert_eq!(e.nome, "Padaria Aurora");
        assert_eq!(e.origem, "indicacao");
        assert_eq!(e.contatos.len(), 1);
        assert_eq!(e.contatos[0].tipo, TipoContato::Email);
        assert_eq!(e.contatos[0].valor, "contato@aurora.com.br");
        assert!(!e.ignorar_parecidas);
        assert!(r.entrada(true).ignorar_parecidas);
    }

    #[test]
    fn sem_contato_o_pedido_vai_sem_lista_de_contatos() {
        let r = Rascunho {
            nome: "Helena".into(),
            contato: "   ".into(),
            ..Default::default()
        };
        assert!(r.entrada(false).contatos.is_empty());
    }
}
