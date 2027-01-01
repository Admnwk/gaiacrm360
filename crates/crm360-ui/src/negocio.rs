// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O negocio: a folha de negocio novo, a folha de perda (motivo), a tela do negocio e a lista na ficha.
//!
//! O negocio novo guarda o que foi digitado num rascunho acima das telas, como o cadastro rapido: fechar a folha
//! nao perde nada.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::atencao::Atencao;
use crm360_tipos::negocio::{
    AlteraNegocio, Andamento, EstadoNegocio, EtapaAndamento, Funil, MotivoPerda, Mover,
    Negocio as DadosNegocio, NovoNegocio, Perder,
};
use crm360_tipos::pessoa::{Gravado, Pagina, PessoaResumo, Responsavel, Revisao};
use std::collections::BTreeMap;

use crm360_tipos::campo::{Campos, ValorCampo};
use dioxus::prelude::*;

use crate::api::{esperar, use_api, ErroApi, Metodo};
use crate::atencao::{FaixaAtencao, Onde};
use crate::digitado::{use_digitado, use_revisao, Digitados};
use crate::entrar::Falha;
use crate::formato::{
    codificar, data, data_do_dia, dias_na_etapa, duracao, ler_dia, ler_reais, reais,
    reais_para_editar,
};
use crate::textos::t;
use crate::{use_eu, Rota};

/// Sobe a cada negocio gravado: o quadro e a lista da ficha recarregam.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct RecargaNegocios(pub(crate) u32);

/// A folha de negocio novo esta aberta. A pessoa escolhida mora no rascunho.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct FolhaNegocio(pub(crate) bool);

/// O que ja' foi digitado no negocio novo.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct RascunhoNegocio {
    pub(crate) pessoa: Option<(i64, String)>,
    pub(crate) busca: String,
    pub(crate) titulo: String,
    pub(crate) valor: String,
    pub(crate) previsao: String,
    pub(crate) etapa_id: Option<i64>,
    /// `None` = ainda nao escolheu: vai quem esta logado.
    pub(crate) responsavel: Option<Option<i64>>,
    /// Os campos customizados digitados (chave -> texto); o vazio nao vai.
    pub(crate) extras: BTreeMap<String, String>,
}

impl RascunhoNegocio {
    /// O pedido para a API, ou os campos a corrigir (campo, chave do texto) antes de mandar.
    pub(crate) fn pedido(&self, eu: i64) -> Result<NovoNegocio, Vec<(&'static str, &'static str)>> {
        let mut erros = Vec::new();
        let Some((pessoa_id, _)) = self.pessoa.clone() else {
            erros.push(("pessoa_id", "negocio.escolha_pessoa"));
            return Err(erros);
        };
        if self.titulo.trim().is_empty() {
            erros.push(("titulo", "negocio.titulo_obrigatorio"));
        }
        let valor = ler_reais(&self.valor);
        if valor.is_none() {
            erros.push(("valor_centavos", "negocio.valor_invalido"));
        }
        if !self.previsao.is_empty() && ler_dia(&self.previsao).is_none() {
            erros.push(("previsao", "negocio.previsao_invalida"));
        }
        if !erros.is_empty() {
            return Err(erros);
        }
        Ok(NovoNegocio {
            pessoa_id,
            titulo: self.titulo.trim().into(),
            valor_centavos: valor.unwrap_or(0),
            previsao: self.previsao.clone(),
            responsavel_id: self.responsavel.unwrap_or(Some(eu)),
            etapa_id: self.etapa_id,
            campos: self
                .extras
                .iter()
                .filter(|(_, v)| !v.trim().is_empty())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            // quem poe e' `Api::criar`
            chave_pedido: String::new(),
        })
    }
}

impl RascunhoNegocio {
    /// A pessoa ja' escreveu alguma coisa (a ficha de onde a folha abriu vem pronta e nao conta).
    pub(crate) fn digitou(&self) -> bool {
        [&self.titulo, &self.valor, &self.previsao]
            .into_iter()
            .chain(self.extras.values())
            .any(|v| !v.trim().is_empty())
    }
}

/// O nome do estado do negocio.
pub(crate) fn nome_do_estado(e: EstadoNegocio) -> &'static str {
    match e {
        EstadoNegocio::Aberto => t("negocio.aberto"),
        EstadoNegocio::Ganho => t("negocio.ganho"),
        EstadoNegocio::Perdido => t("negocio.perdido"),
    }
}

/// A classe da pilula do estado.
pub(crate) fn classe_do_estado(e: EstadoNegocio) -> &'static str {
    match e {
        EstadoNegocio::Aberto => "p-int",
        EstadoNegocio::Ganho => "p-cli",
        EstadoNegocio::Perdido => "p-perdido",
    }
}

/// O texto do campo apontado pelo erro da tela (antes de mandar) ou do servidor.
fn erro_do(campo: &str, local: &[(&str, &str)], servidor: Option<&ErroApi>) -> Option<String> {
    if let Some((_, chave)) = local.iter().find(|(c, _)| *c == campo) {
        return Some(t(chave).into());
    }
    servidor.and_then(|e| e.do_campo(campo)).map(str::to_string)
}

// ------------------------------------------------------------------ negocio novo

#[component]
pub(crate) fn Folha() -> Element {
    let api = use_api();
    let eu = use_eu();
    let navegador = use_navigator();
    let mut folha = use_context::<Signal<FolhaNegocio>>();
    let mut rascunho = use_context::<Signal<RascunhoNegocio>>();
    let mut recarga = use_context::<Signal<RecargaNegocios>>();
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut locais = use_signal(Vec::<(&'static str, &'static str)>::new);
    use_effect(move || {
        // o que a propria tela recusou tambem leva a' caixa
        if !locais.read().is_empty() {
            crate::plataforma::focar_no_erro("folha-negocio");
        }
    });

    let funis = use_resource(move || async move { api.ler::<Vec<Funil>>("/funis").await });
    let responsaveis = use_resource(move || async move {
        api.ler::<Vec<Responsavel>>("/responsaveis")
            .await
            .map_err(|e| api.faltou(e))
    });
    // os campos ativos do negocio, na ordem (o obrigatorio marcado: o negocio novo nao grava sem ele)
    let extras = use_resource(move || async move {
        api.ler::<Campos>("/campos?alvo=negocio")
            .await
            .map_err(|e| api.faltou(e))
            .map(|c| {
                c.itens
                    .iter()
                    .filter(|d| d.ativo)
                    .map(crate::extras::vazio_da_definicao)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    });
    let achadas = use_resource(move || async move {
        let busca = rascunho().busca;
        if busca.trim().chars().count() < 2 || rascunho.peek().pessoa.is_some() {
            return Vec::new();
        }
        esperar(300).await;
        api.ler::<Pagina<PessoaResumo>>(&format!(
            "/pessoas?texto={}&limite=6",
            codificar(busca.trim())
        ))
        .await
        .map_err(|e| api.faltou(e))
        .map(|p| p.itens)
        .unwrap_or_default()
    });

    // com o pedido no ar a folha nao fecha nem muda (`inert`): o que se digitasse ali nao iria, e salvar de novo criaria outro
    let mut fechar = move || {
        if !enviando() {
            folha.set(FolhaNegocio(false));
        }
    };
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        erro.set(None);
        let enviado = rascunho.peek().clone();
        let pedido = match enviado.pedido(eu.id) {
            Ok(p) => p,
            Err(v) => {
                locais.set(v);
                return;
            }
        };
        locais.set(Vec::new());
        enviando.set(true);
        if let Err(e) = crate::datas::conferir(&["folha-negocio"]).await {
            erro.set(Some(e));
            enviando.set(false);
            return;
        }
        // a folha pode fechar antes da resposta: o rascunho gravado sai mesmo assim, e o que mudou nesse meio fica
        let gravou = move |_: &Gravado| {
            if *rascunho.peek() == enviado {
                rascunho.set(RascunhoNegocio::default());
            }
            recarga.write().0 += 1;
        };
        match api
            .criar_e::<Gravado, _>("/negocios", &pedido, gravou)
            .await
        {
            Ok(g) => {
                folha.set(FolhaNegocio(false));
                navegador.push(Rota::Negocio { id: g.id });
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };

    let r = rascunho();
    let e = erro();
    let l = locais();
    let erro_de = |campo: &str| erro_do(campo, &l, e.as_ref());
    let geral = e.clone().and_then(|e| {
        e.sem_caixa_com(
            &[
                "etapa_id",
                "pessoa_id",
                "previsao",
                "responsavel_id",
                "titulo",
                "valor_centavos",
            ],
            // CALADO-OK: sem a lista nenhuma caixa foi desenhada, e a recusa aparece no geral
            &extras.read().clone().unwrap_or_default(),
        )
    });
    let etapas: Vec<(i64, String)> = match &*funis.read() {
        Some(Ok(fs)) => {
            let varios = fs.len() > 1;
            fs.iter()
                .flat_map(|f| {
                    f.etapas.iter().map(move |x| {
                        let nome = if varios {
                            format!("{} · {}", f.nome, x.nome)
                        } else {
                            x.nome.clone()
                        };
                        (x.id, nome)
                    })
                })
                .collect()
        }
        _ => Vec::new(),
    };
    let pessoas: Vec<Responsavel> = match &*responsaveis.read() {
        Some(Ok(v)) => v.clone(),
        _ => Vec::new(),
    };
    let responsavel = r.responsavel.unwrap_or(Some(eu.id));
    let lista_achadas = achadas.read().clone().unwrap_or_default();
    let lista_extras: Vec<ValorCampo> = extras.read().clone().unwrap_or_default();

    rsx! {
        crate::folha::Veu { fechar: move |_| fechar(), enviando,
            div { class: "folha", id: "folha-negocio", role: "dialog", "aria-label": t("negocio.novo"),
                "inert": enviando().then_some(""),
                onclick: move |ev| ev.stop_propagation(),
                div { class: "pega" }
                h2 { class: "titulo-folha", {t("negocio.novo")} }
                p { class: "suave", {t("negocio.novo_explica")} }
                div { class: "campo",
                    span { {t("negocio.pessoa")} }
                    match r.pessoa.clone() {
                        Some((_, nome)) => rsx! {
                            div { class: "acoes", id: "pessoa-escolhida",
                                span { class: "pilula p-tag", "{nome}" }
                                button { class: "link", id: "trocar-pessoa", onclick: move |_| { let mut w = rascunho.write(); w.pessoa = None; w.busca.clear(); }, {t("negocio.trocar")} }
                            }
                        },
                        None => rsx! {
                            input {
                                id: "negocio-busca",
                                autocomplete: "off",
                                placeholder: t("negocio.pessoa_dica"),
                                value: "{r.busca}",
                                oninput: move |ev| rascunho.write().busca = ev.value(),
                            }
                            for p in lista_achadas {
                                button {
                                    class: "item achada",
                                    onclick: move |_| { let mut w = rascunho.write(); w.pessoa = Some((p.id, p.nome.clone())); w.busca.clear(); },
                                    span { "{p.nome}" }
                                    if !p.fantasia.is_empty() { span { class: "legenda", "{p.fantasia}" } }
                                }
                            }
                        },
                    }
                    if let Some(m) = erro_de("pessoa_id") { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("negocio.titulo")} }
                    input {
                        id: "negocio-titulo",
                        autocomplete: "off",
                        placeholder: t("negocio.titulo_dica"),
                        value: "{r.titulo}",
                        oninput: move |ev| rascunho.write().titulo = ev.value(),
                    }
                    if let Some(m) = erro_de("titulo") { small { class: "erro-campo", "{m}" } }
                }
                div { class: "lado-a-lado",
                    label { class: "campo",
                        span { {t("negocio.valor")} }
                        input {
                            id: "negocio-valor",
                            inputmode: "decimal",
                            autocomplete: "off",
                            placeholder: "0,00",
                            value: "{r.valor}",
                            oninput: move |ev| rascunho.write().valor = ev.value(),
                        }
                        if let Some(m) = erro_de("valor_centavos") { small { class: "erro-campo", id: "erro-valor", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("negocio.previsao")} }
                        crate::datas::CaixaData {
                            id: "negocio-previsao",
                            campo: "previsao",
                            valor: r.previsao.clone(),
                            erro: erro_de("previsao"),
                            ao_mudar: move |v| rascunho.write().previsao = v,
                        }
                    }
                }
                div { class: "lado-a-lado",
                    label { class: "campo",
                        span { {t("negocio.etapa")} }
                        select {
                            id: "negocio-etapa",
                            onchange: move |ev| rascunho.write().etapa_id = ev.value().parse().ok(),
                            for (id, nome) in etapas {
                                option { value: "{id}", selected: r.etapa_id == Some(id), "{nome}" }
                            }
                        }
                        if let Some(m) = erro_de("etapa_id") { small { class: "erro-campo", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("negocio.responsavel")} }
                        select {
                            id: "negocio-responsavel",
                            onchange: move |ev| rascunho.write().responsavel = Some(ev.value().parse().ok()),
                            option { value: "", selected: responsavel.is_none(), {t("negocio.ninguem")} }
                            for p in pessoas {
                                option { value: "{p.id}", selected: responsavel == Some(p.id), "{p.nome}" }
                            }
                        }
                        if let Some(m) = erro_de("responsavel_id") { small { class: "erro-campo", "{m}" } }
                    }
                }
                for c in lista_extras {
                    crate::extras::EntradaExtra {
                        key: "{c.id}",
                        v: c.clone(),
                        valor: r.extras.get(&c.chave).cloned().unwrap_or_default(),
                        erro: crate::extras::erro_do_extra(&e, &c.chave),
                        negocio: true,
                        ao_mudar: move |valor: String| {
                            rascunho.write().extras.insert(c.chave.clone(), valor);
                        },
                    }
                }
                if let Some(e) = geral {
                    Falha { erro: e }
                }
                div { class: "acoes fim",
                    button { class: "botao", id: "negocio-fechar", onclick: move |_| fechar(), {t("geral.fechar")} }
                    button {
                        class: "botao cheio",
                        id: "negocio-salvar",
                        disabled: enviando() || r.titulo.trim().is_empty(),
                        onclick: salvar,
                        {t("negocio.salvar")}
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ perda

/// Como a folha da perda ou a edicao do negocio saiu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FimDaFolha {
    /// Gravou.
    Gravou,
    /// A pessoa desistiu.
    Desistiu,
    /// Outra pessoa mudou o negocio no meio, e nada foi gravado.
    Conflito,
}

impl FimDaFolha {
    fn sem_gravar(erro: Option<&ErroApi>) -> Self {
        if erro.is_some_and(|e| e.status == 409) {
            Self::Conflito
        } else {
            Self::Desistiu
        }
    }

    /// Quem abriu a folha tem de reler: o que mostra ja' nao e' o gravado, e tentar de novo daria o mesmo conflito.
    pub(crate) fn rele(self) -> bool {
        self != Self::Desistiu
    }
}

/// A folha que pergunta por que perdeu.
#[component]
pub(crate) fn FolhaPerda(
    id: i64,
    rev: i64,
    titulo: String,
    ao_terminar: EventHandler<FimDaFolha>,
) -> Element {
    let api = use_api();
    let mut motivos =
        use_resource(move || async move { api.ler::<Vec<MotivoPerda>>("/motivos-perda").await });
    let mut escolhido = use_digitado(format!("perda-{id}-escolhido"), || None::<i64>);
    let mut texto = use_digitado(format!("perda-{id}-texto"), String::new);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let desistir = move || {
        if !enviando() {
            ao_terminar.call(FimDaFolha::sem_gravar(erro.peek().as_ref()));
        }
    };

    let (lista, sem_motivos): (Vec<MotivoPerda>, Option<ErroApi>) = match &*motivos.read() {
        Some(Ok(v)) => (v.iter().filter(|m| m.ativo).cloned().collect(), None),
        Some(Err(e)) => (Vec::new(), Some(e.clone())),
        None => (Vec::new(), None),
    };
    let pede_texto = lista
        .iter()
        .any(|m| Some(m.id) == escolhido() && m.pede_texto);
    let confirmar = move |_| async move {
        if enviando() {
            return;
        }
        let Some(motivo_id) = escolhido() else { return };
        enviando.set(true);
        erro.set(None);
        let pedido = Perder {
            motivo_id,
            texto: texto(),
            rev,
        };
        match api
            .gravar::<Gravado, _>(
                Metodo::Post,
                &format!("/negocios/{id}/perder"),
                &pedido,
                format!("perda-{id}-"),
            )
            .await
        {
            Ok(_) => ao_terminar.call(FimDaFolha::Gravou),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let erro_texto = e
        .as_ref()
        .and_then(|e| e.do_campo("texto"))
        .map(str::to_string);
    let geral = e.and_then(|e| e.sem_caixa(&["texto"]));
    let pronto = escolhido().is_some() && (!pede_texto || !texto().trim().is_empty());

    rsx! {
        crate::folha::Veu { fechar: move |_| desistir(), enviando,
            div { class: "folha", id: "folha-perda", role: "dialog", "aria-label": t("negocio.por_que_perdeu"),
                "inert": enviando().then_some(""),
                onclick: move |ev| ev.stop_propagation(),
                div { class: "pega" }
                h2 { class: "titulo-folha", {t("negocio.por_que_perdeu")} }
                p { class: "suave", "{titulo}" }
                if let Some(e) = sem_motivos {
                    Falha { erro: e }
                    button { r#type: "button", class: "botao", id: "reler-motivos", onclick: move |_| motivos.restart(), {t("geral.tentar_de_novo")} }
                }
                fieldset { class: "motivos",
                    legend { class: "so-leitor", {t("negocio.motivo")} }
                    for m in lista {
                        label { class: if escolhido() == Some(m.id) { "motivo ativo" } else { "motivo" },
                            input {
                                r#type: "radio",
                                name: "motivo",
                                value: "{m.id}",
                                checked: escolhido() == Some(m.id),
                                onchange: move |_| escolhido.set(Some(m.id)),
                            }
                            span { "{m.nome}" }
                        }
                    }
                }
                label { class: "campo",
                    span { if pede_texto { {t("negocio.motivo_conte")} } else { {t("negocio.motivo_detalhe")} } }
                    textarea {
                        id: "perda-texto",
                        rows: "2",
                        value: "{texto}",
                        oninput: move |ev| texto.set(ev.value()),
                    }
                    if let Some(m) = erro_texto { small { class: "erro-campo", "{m}" } }
                }
                if let Some(e) = geral {
                    Falha { erro: e }
                }
                div { class: "acoes fim",
                    button { class: "botao", onclick: move |_| { api.esquecer_digitado(&format!("perda-{id}-")); desistir(); }, {t("geral.cancelar")} }
                    button {
                        class: "botao perigo",
                        id: "confirmar-perda",
                        disabled: enviando() || !pronto,
                        onclick: confirmar,
                        {t("negocio.marcar_perdido")}
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ tela do negocio

#[component]
pub(crate) fn Negocio(id: i64) -> Element {
    // como a ficha: a chave troca o componente, entao abrir outro negocio nunca mostra o anterior
    rsx! {
        for id in [id] {
            NegocioDe { key: "{id}", id }
        }
    }
}

#[component]
fn NegocioDe(id: i64) -> Element {
    let api = use_api();
    let mut negocio =
        use_resource(
            move || async move { api.ler::<DadosNegocio>(&format!("/negocios/{id}")).await },
        );
    // cada recarga monta a linha do tempo de novo
    let mut historia = use_signal(|| 0_u32);
    let mut andamento = use_resource(move || async move {
        api.ler::<Andamento>(&format!("/negocios/{id}/andamento"))
            .await
            .map_err(|e| api.faltou(e))
    });
    // tarefa gravada aqui (ou na folha) muda a faixa: a atrasada some ao concluir
    let recarga_tarefas = use_context::<Signal<crate::tarefa::RecargaTarefas>>();
    let mut atencao = use_resource(move || async move {
        let _ = recarga_tarefas();
        api.ler::<Atencao>(&format!("/negocios/{id}/atencao"))
            .await
            .map_err(|e| api.faltou(e))
    });
    let mut recarga = use_context::<Signal<RecargaNegocios>>();
    let recarregar = move |_: ()| {
        negocio.restart();
        historia += 1;
        andamento.restart();
        atencao.restart();
        recarga.write().0 += 1;
    };
    let estado = negocio.read().clone();
    match estado {
        None => {
            rsx! { div { class: "cartao suave", style: "margin-top:8px", {t("geral.carregando")} } }
        }
        Some(Err(e)) if e.status == 404 => rsx! {
            div { class: "cartao estreito", style: "margin-top:24px", id: "negocio-nao-existe",
                h2 { {t("negocio.nao_existe")} }
                Link { class: "botao cheio", to: Rota::Funil {}, {t("casca.funil")} }
            }
        },
        Some(Err(e)) => rsx! {
            div { class: "cartao", style: "margin-top:8px",
                Falha { erro: e }
                button { class: "botao", onclick: move |_| negocio.restart(), {t("geral.tentar_de_novo")} }
            }
        },
        Some(Ok(n)) => {
            let andamento = match &*andamento.read() {
                Some(Ok(a)) => Some(a.clone()),
                _ => None,
            };
            let atencao = match &*atencao.read() {
                Some(Ok(a)) => a.clone(),
                _ => Atencao::default(),
            };
            rsx! { Detalhe { n, historia: historia(), andamento, atencao, recarregar } }
        }
    }
}

#[component]
fn Detalhe(
    n: DadosNegocio,
    historia: u32,
    andamento: Option<Andamento>,
    atencao: Atencao,
    recarregar: Callback<()>,
) -> Element {
    let api = use_api();
    let eu = use_eu();
    let navegador = use_navigator();
    let pode = eu.perfil.pode(Permissao::NegocioEscrever);
    let pode_excluir = eu.perfil.pode(Permissao::NegocioExcluir);
    let funis = use_resource(move || async move { api.ler::<Vec<Funil>>("/funis").await });
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let mut perdendo = use_signal(|| false);
    let mut confirmando = use_signal(|| false);
    let id = n.id;
    let rev = n.rev;
    let chave = use_revisao(&format!("negocio-{id}"), rev);
    let digitados = use_context::<Signal<Digitados>>();
    // o que ficou digitado abre a edicao de novo
    let mut editando = use_signal(|| digitados.peek().tem(&chave));

    let acao = move |caminho: &'static str| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .enviar::<Gravado, _>(
                Metodo::Post,
                &format!("/negocios/{id}/{caminho}"),
                &Revisao { rev },
            )
            .await
        {
            Ok(_) => recarregar.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let mover = move |etapa_id: i64| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .enviar::<Gravado, _>(
                Metodo::Post,
                &format!("/negocios/{id}/mover"),
                &Mover { etapa_id, rev },
            )
            .await
        {
            Ok(_) => recarregar.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let excluir = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .fazer::<()>(Metodo::Delete, &format!("/negocios/{id}?rev={rev}"), None)
            .await
        {
            Ok(()) => {
                recarregar.call(());
                navegador.push(Rota::Funil {});
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };

    // o andamento traz as etapas com o tempo; ate' ele chegar (ou se falhar), so' os nomes do funil
    let (etapas, outras): (Vec<EtapaAndamento>, Vec<EtapaAndamento>) = match andamento {
        Some(a) => (a.etapas, a.outras),
        None => match &*funis.read() {
            Some(Ok(fs)) => (
                fs.iter()
                    .find(|f| f.id == n.funil_id)
                    .map(|f| {
                        f.etapas
                            .iter()
                            .filter(|e| !e.arquivada)
                            .map(|e| EtapaAndamento {
                                etapa_id: e.id,
                                nome: e.nome.clone(),
                                atual: e.id == n.etapa_id && n.estado == EstadoNegocio::Aberto,
                                ..Default::default()
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                Vec::new(),
            ),
            _ => (Vec::new(), Vec::new()),
        },
    };
    let aberto = n.estado == EstadoNegocio::Aberto;
    let conflito = erro().is_some_and(|e| e.status == 409);

    rsx! {
        div { class: "cartao", style: "margin-top:8px", id: "cabecalho-negocio",
            div { class: "legenda",
                Link { to: Rota::Funil {}, "{n.funil_nome}" }
                " · "
                Link { id: "pessoa-do-negocio", to: Rota::Ficha { id: n.pessoa_id }, "{n.pessoa_nome}" }
            }
            h1 { class: "nome-ficha", id: "titulo-negocio", "{n.titulo}" }
            div { class: "pilulas",
                if n.exemplo { crate::exemplos::SeloExemplo {} }
                span { class: "pilula {classe_do_estado(n.estado)}", id: "estado", {nome_do_estado(n.estado)} }
                span { class: "pilula p-ina", id: "etapa", "{n.etapa_nome}" }
                if n.parado {
                    span { class: "pilula p-parado", {t("funil.parado_ha").replace("{dias}", &dias_na_etapa(n.dias_na_etapa))} }
                }
            }
            div { class: "numero", style: "margin-top:12px", id: "valor", {reais(n.valor_centavos)} }
            if pode && !editando() {
                div { class: "acoes", style: "margin-top:16px",
                    if aberto {
                        button { class: "botao cheio ganhar", id: "ganhar", disabled: enviando(), onclick: move |_| acao("ganhar"), {t("funil.ganhou")} }
                        button { class: "botao perder", id: "perder", disabled: enviando(), onclick: move |_| perdendo.set(true), {t("funil.perdeu")} }
                    } else {
                        button { class: "botao cheio", id: "reabrir", disabled: enviando(), onclick: move |_| acao("reabrir"), {t("negocio.reabrir")} }
                    }
                    button { class: "botao", id: "editar-negocio", onclick: move |_| editando.set(true), {t("ficha.editar")} }
                }
            }
            if let Some(e) = erro() {
                Falha { erro: e }
                if conflito {
                    button { class: "botao", id: "recarregar-negocio", onclick: move |_| { erro.set(None); recarregar.call(()); }, {t("negocio.recarregar")} }
                }
            }
        }

        FaixaAtencao { atencao, onde: Onde::Negocio { pessoa_id: n.pessoa_id } }

        if editando() {
            Edicao { n: n.clone(), ao_terminar: move |fim: FimDaFolha| { editando.set(false); if fim.rele() { recarregar.call(()); } } }
        }

        div { class: "grade g2", style: "margin-top:12px",
            div { class: "grade",
                if !etapas.is_empty() {
                    div { class: "cartao", id: "andamento", tabindex: "-1",
                        h2 { {t("negocio.andamento")} }
                        if pode && aberto {
                            p { class: "legenda", {t("negocio.andamento_mover")} }
                        }
                        // so' o negocio aberto, para quem pode, muda de etapa por aqui (`mover-para`)
                        div { class: "andamento", id: if pode && aberto { "mover-para" } else { "andamento-etapas" },
                            for e in etapas {
                                PassoAndamento {
                                    key: "{e.etapa_id}",
                                    e: e.clone(),
                                    fuso: eu.fuso_minutos,
                                    move_aqui: pode && aberto && !e.atual,
                                    ocupado: enviando(),
                                    mover: move |eid: i64| mover(eid),
                                }
                            }
                        }
                        if !outras.is_empty() {
                            h3 { class: "legenda", style: "margin-top:12px", {t("negocio.andamento_fora")} }
                            div { class: "andamento", id: "andamento-fora",
                                for e in outras {
                                    PassoAndamento {
                                        key: "{e.etapa_id}",
                                        // a etapa de fora leva o nome do funil dela
                                        e: EtapaAndamento { nome: format!("{} · {}", e.nome, e.funil_nome), ..e.clone() },
                                        fuso: eu.fuso_minutos,
                                        move_aqui: false,
                                        ocupado: false,
                                        mover: move |_: i64| {},
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "cartao", id: "dados-negocio",
                    h2 { {t("negocio.dados")} }
                    div { class: "item",
                        span { class: "legenda", {t("negocio.na_etapa")} }
                        span { {dias_na_etapa(n.dias_na_etapa)} }
                    }
                    div { class: "item",
                        span { class: "legenda", {t("negocio.previsao")} }
                        span { if n.previsao.is_empty() { {t("negocio.sem_previsao")} } else { {data_do_dia(&n.previsao)} } }
                    }
                    div { class: "item",
                        span { class: "legenda", {t("negocio.responsavel")} }
                        span { if n.responsavel_nome.is_empty() { {t("negocio.ninguem")} } else { "{n.responsavel_nome}" } }
                    }
                    div { class: "item",
                        span { class: "legenda", {t("negocio.aberto_em")} }
                        span { {data(&n.criado_em, eu.fuso_minutos)} }
                    }
                    if let Some(f) = n.fechado_em.clone() {
                        div { class: "item",
                            span { class: "legenda", {t("negocio.fechado_em")} }
                            span { {data(&f, eu.fuso_minutos)} }
                        }
                    }
                    if n.estado == EstadoNegocio::Perdido {
                        div { class: "item", id: "motivo-perda",
                            span { class: "legenda", {t("negocio.motivo")} }
                            span { "{n.motivo_perda}" }
                            if !n.motivo_texto.is_empty() { span { class: "suave texto-livre", "{n.motivo_texto}" } }
                        }
                    }
                }
            }
            crate::extras::CamposDoNegocio {
                campos: n.campos.clone(),
                pode: pode && !editando(),
                completar: move |_| editando.set(true),
            }
            crate::tarefa::ListaTarefas {
                id: "tarefas-do-negocio",
                caminho: format!("/negocios/{}/tarefas", n.id),
                pessoa: Some((n.pessoa_id, n.pessoa_nome.clone())),
                negocio: Some((n.id, n.titulo.clone())),
            }
            div { class: "cartao", id: "historia",
                h2 { {t("negocio.historia")} }
                for vez in [historia] {
                    crate::ficha::Historia { key: "{vez}", caminho: format!("/negocios/{id}/eventos?") }
                }
            }
        }

        if pode_excluir {
            div { class: "perigo-zona",
                if confirmando() {
                    div { class: "cartao", id: "confirmar-exclusao-negocio",
                        p { {t("negocio.excluir_pergunta").replace("{titulo}", &n.titulo)} }
                        div { class: "acoes fim",
                            button { class: "botao", onclick: move |_| confirmando.set(false), {t("geral.cancelar")} }
                            button { class: "botao perigo", id: "confirmar-excluir-negocio", disabled: enviando(), onclick: excluir, {t("ficha.excluir")} }
                        }
                    }
                } else {
                    button { class: "botao contorno", id: "excluir-negocio", onclick: move |_| confirmando.set(true), {t("ficha.excluir")} }
                }
            }
        }

        if perdendo() {
            FolhaPerda {
                id,
                rev,
                titulo: n.titulo.clone(),
                ao_terminar: move |fim: FimDaFolha| {
                    perdendo.set(false);
                    if fim.rele() {
                        recarregar.call(());
                    }
                },
            }
        }
    }
}

/// O prazo da etapa atual: `faltam 3 dias`, `o prazo vence hoje`, `venceu ha' 2 dias`.
pub(crate) fn prazo(dias_restantes: i64) -> String {
    match dias_restantes {
        0 => t("negocio.vence_hoje").into(),
        1 => t("negocio.falta_1").into(),
        -1 => t("negocio.venceu_1").into(),
        d if d > 0 => t("negocio.faltam").replace("{n}", &d.to_string()),
        d => t("negocio.venceu").replace("{n}", &(-d).to_string()),
    }
}

/// O texto de baixo de uma etapa no andamento: quando entrou e saiu (ou desde quando esta'), e quantas vezes passou.
pub(crate) fn detalhe_do_passo(e: &EtapaAndamento, fuso: i32) -> String {
    let Some(p) = e.passagens.last() else {
        return String::new();
    };
    let quando = match &p.saiu {
        Some(s) => t("negocio.entrou_saiu")
            .replace("{e}", &data(&p.entrou, fuso))
            .replace("{s}", &data(s, fuso)),
        None => t("negocio.desde").replace("{e}", &data(&p.entrou, fuso)),
    };
    match e.passagens.len() {
        1 => quando,
        n => format!(
            "{quando} · {}",
            t("negocio.vezes").replace("{n}", &n.to_string())
        ),
    }
}

/// A linha de uma etapa no andamento: o tempo nela, quando entrou e saiu, e o prazo da atual. Para quem pode mudar o
/// negocio de etapa, a linha de outra etapa e' o botao que o leva para la'.
#[component]
fn PassoAndamento(
    e: EtapaAndamento,
    fuso: i32,
    move_aqui: bool,
    ocupado: bool,
    mover: EventHandler<i64>,
) -> Element {
    let passou = !e.passagens.is_empty();
    let tempo = if passou {
        duracao(e.segundos)
    } else {
        t("negocio.nao_passou").to_string()
    };
    let detalhe = detalhe_do_passo(&e, fuso);
    let vencido = e.dias_restantes.is_some_and(|d| d < 0);
    let classe = format!(
        "passo{}{}",
        if e.atual { " atual" } else { "" },
        if passou || e.atual { "" } else { " nunca" }
    );
    let corpo = rsx! {
        span { class: "passo-nome",
            b { "{e.nome}" }
            if !detalhe.is_empty() { span { class: "legenda", "{detalhe}" } }
        }
        span { class: "passo-lado",
            span { class: if passou { "passo-tempo" } else { "passo-tempo suave" }, "{tempo}" }
            if let Some(d) = e.dias_restantes {
                span { class: if vencido { "legenda t-atencao" } else { "legenda" }, "data-prazo": "{d}", {prazo(d)} }
            }
        }
    };
    let eid = e.etapa_id;
    if move_aqui {
        rsx! {
            button {
                class: "{classe}",
                "data-destino": "{eid}",
                title: t("negocio.mover_para_etapa").replace("{e}", &e.nome),
                disabled: ocupado,
                onclick: move |_| mover.call(eid),
                {corpo}
            }
        }
    } else {
        rsx! {
            div {
                class: "{classe}",
                "data-etapa": "{eid}",
                "aria-current": if e.atual { "step" } else { "false" },
                {corpo}
            }
        }
    }
}

/// A edicao dos dados do negocio, no lugar.
#[component]
fn Edicao(n: DadosNegocio, ao_terminar: EventHandler<FimDaFolha>) -> Element {
    let api = use_api();
    let responsaveis = use_resource(move || async move {
        api.ler::<Vec<Responsavel>>("/responsaveis")
            .await
            .map_err(|e| api.faltou(e))
    });
    let chave = use_revisao(&format!("negocio-{}", n.id), n.rev);
    let mut titulo = use_digitado(format!("{chave}titulo"), || n.titulo.clone());
    let mut valor = use_digitado(format!("{chave}valor"), || {
        reais_para_editar(n.valor_centavos)
    });
    let mut previsao = use_digitado(format!("{chave}previsao"), || n.previsao.clone());
    let mut responsavel = use_digitado(format!("{chave}responsavel"), || n.responsavel_id);
    let mut extras = use_digitado(format!("{chave}extras"), || n.campos.clone());
    let gravados = n.campos.clone();
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    crate::folha::use_foco_no_erro("edicao-negocio", erro);
    let desistir = move || {
        if !enviando() {
            ao_terminar.call(FimDaFolha::sem_gravar(erro.peek().as_ref()));
        }
    };
    let mut locais = use_signal(Vec::<(&'static str, &'static str)>::new);
    use_effect(move || {
        // o que a propria tela recusou tambem leva a' caixa
        if !locais.read().is_empty() {
            crate::plataforma::focar_no_erro("edicao-negocio");
        }
    });
    let id = n.id;
    let rev = n.rev;
    let gravado_resp = n.responsavel_id;
    let gravado_nome = n.responsavel_nome.clone();

    let salvar = move |_| {
        let gravados = gravados.clone();
        async move {
            if enviando() {
                return;
            }
            let Some(v) = ler_reais(&valor()) else {
                locais.set(vec![("valor_centavos", "negocio.valor_invalido")]);
                return;
            };
            locais.set(Vec::new());
            enviando.set(true);
            erro.set(None);
            if let Err(e) = crate::datas::conferir(&["edicao-negocio"]).await {
                erro.set(Some(e));
                enviando.set(false);
                return;
            }
            let pedido = AlteraNegocio {
                titulo: titulo(),
                valor_centavos: v,
                previsao: previsao(),
                responsavel_id: responsavel(),
                campos: crate::extras::mudados(&extras(), &gravados),
                rev,
            };
            match api
                .gravar::<Gravado, _>(
                    Metodo::Put,
                    &format!("/negocios/{id}"),
                    &pedido,
                    format!("negocio-{id}-"),
                )
                .await
            {
                Ok(_) => ao_terminar.call(FimDaFolha::Gravou),
                Err(e) => erro.set(Some(e)),
            }
            enviando.set(false);
        }
    };
    let e = erro();
    let l = locais();
    let erro_de = |campo: &str| erro_do(campo, &l, e.as_ref());
    let geral = e.clone().and_then(|e| {
        e.sem_caixa_com(
            &["previsao", "responsavel_id", "titulo", "valor_centavos"],
            &extras(),
        )
    });
    let mut pessoas: Vec<Responsavel> = match &*responsaveis.read() {
        Some(Ok(v)) => v.clone(),
        _ => Vec::new(),
    };
    // o responsavel que saiu continua aparecendo, para nao trocar sem querer
    if let Some(r) = gravado_resp {
        if !pessoas.iter().any(|p| p.id == r) {
            pessoas.push(Responsavel {
                id: r,
                nome: gravado_nome.clone(),
            });
        }
    }

    rsx! {
        div { class: "cartao", style: "margin-top:12px", id: "edicao-negocio",
            h2 { {t("negocio.editar")} }
            label { class: "campo",
                span { {t("negocio.titulo")} }
                input { id: "editar-titulo", value: "{titulo}", oninput: move |ev| titulo.set(ev.value()) }
                if let Some(m) = erro_de("titulo") { small { class: "erro-campo", "{m}" } }
            }
            div { class: "lado-a-lado",
                label { class: "campo",
                    span { {t("negocio.valor")} }
                    input { id: "editar-valor", inputmode: "decimal", value: "{valor}", oninput: move |ev| valor.set(ev.value()) }
                    if let Some(m) = erro_de("valor_centavos") { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("negocio.previsao")} }
                    crate::datas::CaixaData {
                        id: "editar-previsao",
                        campo: "previsao",
                        valor: previsao(),
                        erro: erro_de("previsao"),
                        ao_mudar: move |v| previsao.set(v),
                    }
                }
            }
            label { class: "campo",
                span { {t("negocio.responsavel")} }
                select {
                    id: "editar-responsavel",
                    onchange: move |ev| responsavel.set(ev.value().parse().ok()),
                    option { value: "", selected: responsavel().is_none(), {t("negocio.ninguem")} }
                    for p in pessoas {
                        option { value: "{p.id}", selected: responsavel() == Some(p.id), "{p.nome}" }
                    }
                }
                if let Some(m) = erro_de("responsavel_id") { small { class: "erro-campo", "{m}" } }
            }
            for (i, c) in extras().into_iter().enumerate() {
                if c.oculto {
                    div { class: "campo", key: "{c.id}", "data-extra": "{c.chave}",
                        span { "{c.rotulo}" }
                        span { class: "suave", {t("extra.oculto")} }
                    }
                } else {
                    crate::extras::EntradaExtra {
                        key: "{c.id}",
                        v: c.clone(),
                        valor: c.valor.clone(),
                        erro: crate::extras::erro_do_extra(&e, &c.chave),
                        negocio: true,
                        ao_mudar: move |valor: String| {
                            if let Some(x) = extras.write().get_mut(i) {
                                x.valor = valor;
                            }
                        },
                    }
                }
            }
            if let Some(e) = geral {
                Falha { erro: e }
            }
            div { class: "acoes fim",
                button { class: "botao", onclick: move |_| { api.esquecer_digitado(&format!("negocio-{id}-")); desistir(); }, {t("geral.cancelar")} }
                button { class: "botao cheio", id: "salvar-negocio", disabled: enviando(), onclick: salvar, {t("negocio.salvar")} }
            }
        }
    }
}

// ------------------------------------------------------------------ na ficha

/// Os negocios da pessoa, na ficha: os abertos primeiro.
#[component]
pub(crate) fn NegociosDaPessoa(pessoa_id: i64, pessoa_nome: String) -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_context::<Signal<RecargaNegocios>>();
    let mut folha = use_context::<Signal<FolhaNegocio>>();
    let mut rascunho = use_context::<Signal<RascunhoNegocio>>();
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Vec<DadosNegocio>>(&format!("/pessoas/{pessoa_id}/negocios"))
            .await
    });
    if !eu.perfil.pode(Permissao::NegocioLer) {
        return rsx! {};
    }
    let pode = eu.perfil.pode(Permissao::NegocioEscrever);
    let (itens, lida, falhou) = match &*lista.read() {
        Some(Ok(v)) => (v.clone(), true, None),
        Some(Err(e)) => (Vec::new(), false, Some(e.clone())),
        None => (Vec::new(), false, None),
    };
    rsx! {
        div { class: "cartao", id: "negocios-da-pessoa", tabindex: "-1",
            div { class: "secao",
                h2 { {t("negocio.da_pessoa")} }
                if pode {
                    button {
                        class: "botao contorno pequeno",
                        id: "novo-negocio-ficha",
                        onclick: move |_| {
                            // a pessoa da ficha entra no rascunho (troca a que estava)
                            let mut w = rascunho.write();
                            if w.pessoa.as_ref().map(|p| p.0) != Some(pessoa_id) {
                                w.pessoa = Some((pessoa_id, pessoa_nome.clone()));
                                w.busca.clear();
                            }
                            folha.set(FolhaNegocio(true));
                        },
                        {t("funil.novo")}
                    }
                }
            }
            if let Some(e) = falhou { Falha { erro: e } }
            if lida && itens.is_empty() {
                p { class: "suave", {t("negocio.nenhum")} }
            }
            for n in itens {
                Link { class: "item", to: Rota::Negocio { id: n.id },
                    span { "{n.titulo}" }
                    span { class: "legenda",
                        if n.estado == EstadoNegocio::Aberto { "{n.etapa_nome}" } else { {nome_do_estado(n.estado)} }
                        " · "
                        {reais(n.valor_centavos)}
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
    fn a_perda_com_conflito_faz_quem_abriu_reler() {
        let com = |status| ErroApi {
            status,
            ..Default::default()
        };
        assert!(FimDaFolha::sem_gravar(Some(&com(409))).rele());
        assert!(!FimDaFolha::sem_gravar(Some(&com(422))).rele());
        assert!(!FimDaFolha::sem_gravar(None).rele());
        assert!(FimDaFolha::Gravou.rele());
    }
    use crm360_tipos::negocio::Passagem;

    #[test]
    fn prazo_da_etapa_atual() {
        assert_eq!(prazo(3), "faltam 3 dias");
        assert_eq!(prazo(1), "falta 1 dia");
        assert_eq!(prazo(0), "o prazo vence hoje");
        assert_eq!(prazo(-1), "venceu há 1 dia");
        assert_eq!(prazo(-4), "venceu há 4 dias");
    }

    #[test]
    fn detalhe_do_passo_pela_ultima_passagem() {
        let p = |entrou: &str, saiu: Option<&str>| Passagem {
            entrou: entrou.into(),
            saiu: saiu.map(Into::into),
            segundos: 0,
        };
        let mut e = EtapaAndamento::default();
        assert_eq!(detalhe_do_passo(&e, -180), "");
        // 02:00 UTC ainda e' o dia anterior em Brasilia
        e.passagens = vec![p("2026-12-02T02:00:00Z", Some("2026-12-05T15:00:00Z"))];
        assert_eq!(detalhe_do_passo(&e, -180), "01/12/2026 a 05/12/2026");
        e.passagens.push(p("2026-12-08T15:00:00Z", None));
        assert_eq!(detalhe_do_passo(&e, -180), "desde 08/12/2026 · 2 vezes");
    }

    fn com_pessoa() -> RascunhoNegocio {
        RascunhoNegocio {
            pessoa: Some((7, "Helena".into())),
            titulo: "  Kit de inauguração ".into(),
            valor: "2.800,00".into(),
            ..Default::default()
        }
    }

    #[test]
    fn o_pedido_leva_centavos_e_o_responsavel_e_quem_esta_logado_se_ninguem_escolheu() {
        let p = com_pessoa().pedido(3).unwrap();
        assert_eq!(p.pessoa_id, 7);
        assert_eq!(p.titulo, "Kit de inauguração");
        assert_eq!(p.valor_centavos, 280_000);
        assert_eq!(p.responsavel_id, Some(3));
        assert_eq!(p.etapa_id, None);
        let ninguem = RascunhoNegocio {
            responsavel: Some(None),
            ..com_pessoa()
        };
        assert_eq!(ninguem.pedido(3).unwrap().responsavel_id, None);
    }

    #[test]
    fn o_pedido_leva_so_os_campos_preenchidos() {
        let mut r = com_pessoa();
        r.extras.insert("potencia".into(), "5,5".into());
        r.extras.insert("concorrente".into(), "  ".into());
        let p = r.pedido(3).unwrap();
        let campos: Vec<(&str, &str)> = p
            .campos
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        assert_eq!(campos, [("potencia", "5,5")], "o campo em branco nao vai");
    }

    #[test]
    fn sem_pessoa_titulo_ou_com_valor_ambiguo_nao_manda() {
        assert_eq!(
            RascunhoNegocio::default().pedido(1).unwrap_err(),
            [("pessoa_id", "negocio.escolha_pessoa")]
        );
        let r = RascunhoNegocio {
            titulo: " ".into(),
            valor: "2.80".into(),
            previsao: "2026-02-30".into(),
            ..com_pessoa()
        };
        assert_eq!(
            r.pedido(1).unwrap_err(),
            [
                ("titulo", "negocio.titulo_obrigatorio"),
                ("valor_centavos", "negocio.valor_invalido"),
                ("previsao", "negocio.previsao_invalida"),
            ]
        );
    }

    #[test]
    fn o_erro_local_vem_antes_do_do_servidor() {
        let servidor = ErroApi {
            campos: vec![crm360_tipos::erro::ErroCampo {
                campo: "titulo".into(),
                codigo: "geral.obrigatorio".into(),
                mensagem: "do servidor".into(),
            }],
            ..Default::default()
        };
        assert_eq!(
            erro_do("titulo", &[], Some(&servidor)).as_deref(),
            Some("do servidor")
        );
        assert_eq!(
            erro_do(
                "titulo",
                &[("titulo", "negocio.titulo_obrigatorio")],
                Some(&servidor)
            )
            .as_deref(),
            Some(t("negocio.titulo_obrigatorio"))
        );
        assert_eq!(erro_do("valor_centavos", &[], None), None);
    }
}
