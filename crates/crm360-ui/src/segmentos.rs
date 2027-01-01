// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Segmentos na lista de pessoas: escolher um (com a contagem de agora), salvar o filtro como segmento e editar a
//! pergunta condicao por condicao, vendo quantas pessoas atendem enquanto edita.
//!
//! O segmento guarda a pergunta, nunca as pessoas: a busca por texto nao entra (texto livre de pessoa nao vai para a
//! pergunta). A contagem da edicao vem do servidor, pela mesma consulta da lista; a resposta de uma pergunta antiga
//! nunca aparece por cima da nova (o pedido antigo e' descartado quando a pergunta muda).

use crm360_tipos::campo::{CampoDef, TipoCampo};
use crm360_tipos::pessoa::{Estagio, Etiqueta, Responsavel, TipoPessoa};
use crm360_tipos::segmento::{
    AlteraSegmento, Condicao, ContagemSegmento, Definicao, ModoSegmento, NovoSegmento, Segmento,
    Segmentos, TipoCondicao,
};
use dioxus::prelude::*;
use serde::Deserialize;

use crate::api::{esperar, use_api, ErroApi, Metodo};
use crate::digitado::use_digitado;
use crate::entrar::Falha;
use crate::formato::nome_do_estagio;
use crate::pessoas::{com_campo, condicoes, Filtro, FiltroCampo};
use crate::textos::t;

/// Quantas condicoes cabem (o mesmo teto do servidor).
pub(crate) const MAX_CONDICOES: usize = 20;

/// O nome de cada tipo de condicao, na ordem do seletor.
pub(crate) fn nome_da_condicao(tipo: TipoCondicao) -> &'static str {
    match tipo {
        TipoCondicao::Estagio => t("segmento.cond.estagio"),
        TipoCondicao::TipoPessoa => t("segmento.cond.tipo_pessoa"),
        TipoCondicao::Etiqueta => t("segmento.cond.etiqueta"),
        TipoCondicao::Responsavel => t("segmento.cond.responsavel"),
        TipoCondicao::ResponsavelEu => t("segmento.cond.responsavel_eu"),
        TipoCondicao::Campo => t("segmento.cond.campo"),
        TipoCondicao::SemContato => t("segmento.cond.sem_contato"),
        TipoCondicao::Criada => t("segmento.cond.criada"),
        TipoCondicao::NegocioAberto => t("segmento.cond.negocio_aberto"),
        TipoCondicao::TarefaAtrasada => t("segmento.cond.tarefa_atrasada"),
    }
}

/// Uma condicao nova do tipo, ja' com um valor que vale (o que precisa de escolha, como a etiqueta, nasce vazio).
pub(crate) fn condicao_nova(tipo: TipoCondicao) -> Condicao {
    let mut c = Condicao {
        tipo,
        ..Default::default()
    };
    match tipo {
        TipoCondicao::Estagio => c.valor = Estagio::Interessado.codigo().into(),
        TipoCondicao::TipoPessoa => c.valor = TipoPessoa::Juridica.codigo().into(),
        TipoCondicao::SemContato => c.dias = 30,
        TipoCondicao::Criada => c.dias = 7,
        _ => {}
    }
    c
}

/// A condicao trocada de tipo: o "nao" fica, o resto recomeca.
pub(crate) fn com_tipo(c: &Condicao, tipo: TipoCondicao) -> Condicao {
    Condicao {
        nao: c.nao,
        ..condicao_nova(tipo)
    }
}

/// A condicao do filtro por campo da lista (`v:<valor>`, `faixa`, `com`, `sem`).
pub(crate) fn condicao_do_campo(f: &FiltroCampo) -> Condicao {
    let mut c = Condicao {
        tipo: TipoCondicao::Campo,
        chave: f.chave.clone(),
        ..Default::default()
    };
    match f.condicao.as_str() {
        "com" => c.vazio = Some(false),
        "sem" => c.vazio = Some(true),
        "faixa" => {
            c.de = f.de.trim().to_string();
            c.ate = f.ate.trim().to_string();
        }
        outra => {
            if let Some(v) = outra.strip_prefix("v:") {
                c.valor = v.to_string();
            }
        }
    }
    c
}

/// O inverso de [`condicao_do_campo`]; sem nada escolhido ainda, vazio.
pub(crate) fn campo_da_condicao(c: &Condicao) -> FiltroCampo {
    let condicao = match c.vazio {
        Some(false) => "com".to_string(),
        Some(true) => "sem".to_string(),
        None if !c.de.is_empty() || !c.ate.is_empty() => "faixa".to_string(),
        None if !c.valor.is_empty() => format!("v:{}", c.valor),
        None => String::new(),
    };
    FiltroCampo {
        chave: c.chave.clone(),
        condicao,
        de: c.de.clone(),
        ate: c.ate.clone(),
    }
}

/// A pergunta que nasce do filtro de agora: estagio, etiqueta, campo e o responsavel do recorte. A busca por texto
/// e os dias, a origem e a faixa do recorte do painel ficam de fora (o segmento conta dias ate' hoje, nao datas);
/// sem filtro, uma condicao para comecar.
pub(crate) fn definicao_do_filtro(f: &Filtro) -> Definicao {
    let mut condicoes = Vec::new();
    if let Some(u) = f.recorte.responsavel {
        condicoes.push(Condicao {
            tipo: TipoCondicao::Responsavel,
            usuario_id: Some(u),
            ..Default::default()
        });
    }
    if let Some(e) = f.estagio {
        condicoes.push(Condicao {
            tipo: TipoCondicao::Estagio,
            valor: e.codigo().into(),
            ..Default::default()
        });
    }
    if let Some(tag) = &f.tag {
        condicoes.push(Condicao {
            tipo: TipoCondicao::Etiqueta,
            valor: tag.clone(),
            ..Default::default()
        });
    }
    if !f.campo.chave.is_empty() {
        condicoes.push(condicao_do_campo(&f.campo));
    }
    if condicoes.is_empty() {
        condicoes.push(condicao_nova(TipoCondicao::Estagio));
    }
    Definicao {
        modo: ModoSegmento::Todos,
        condicoes,
    }
}

/// O nome do segmento no seletor: com quantas pessoas, ou dizendo que nao roda.
pub(crate) fn rotulo(s: &Segmento) -> String {
    match s.pessoas {
        Some(n) => format!("{} ({n})", s.nome),
        None => format!("{} ({})", s.nome, t("segmento.nao_roda")),
    }
}

/// "N pessoas atendem agora".
pub(crate) fn quantas(n: i64) -> String {
    match n {
        0 => t("segmento.nenhuma").to_string(),
        1 => t("segmento.uma").to_string(),
        n => t("segmento.varias").replace("{n}", &n.to_string()),
    }
}

/// As mensagens que o servidor apontou na condicao `i` (`condicoes.2.valor`), e as da pergunta inteira.
pub(crate) fn erros_da_condicao(e: &ErroApi, i: usize) -> Vec<String> {
    let prefixo = format!("condicoes.{i}.");
    e.campos
        .iter()
        .filter(|c| c.campo.starts_with(&prefixo))
        .map(|c| c.mensagem.clone())
        .collect()
}

/// O que a edicao comecou: um segmento novo ou um dos seus.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Edicao {
    /// `Some` = alterar este (id, rev).
    pub(crate) alterar: Option<(i64, i64)>,
    pub(crate) nome: String,
    pub(crate) compartilhado: bool,
    pub(crate) definicao: Definicao,
}

impl Edicao {
    /// Um novo, a partir do filtro de agora.
    pub(crate) fn do_filtro(f: &Filtro) -> Self {
        Self {
            alterar: None,
            nome: String::new(),
            compartilhado: false,
            definicao: definicao_do_filtro(f),
        }
    }

    /// Um dos seus, para alterar; o dos outros (e o pronto) vira um novo seu com a mesma pergunta.
    pub(crate) fn do_segmento(s: &Segmento) -> Self {
        Self {
            alterar: s.meu.then_some((s.id, s.rev)),
            nome: s.nome.clone(),
            compartilhado: s.meu && s.compartilhado,
            definicao: s.definicao.clone(),
        }
    }
}

#[derive(Deserialize)]
struct Criado {
    id: i64,
}

/// O seletor de segmento e os botoes de salvar e editar, acima da busca.
#[component]
pub(crate) fn Seletor(
    lista: Option<Segmentos>,
    escolhido: Option<i64>,
    filtro: Filtro,
    escolher: Callback<Option<i64>>,
    editar: Callback<Edicao>,
) -> Element {
    let itens = lista.map(|l| l.itens).unwrap_or_default();
    let atual = escolhido.and_then(|id| itens.iter().find(|s| s.id == id).cloned());
    let grupos: [(&str, Vec<Segmento>); 3] = [
        (
            t("segmento.prontos"),
            itens.iter().filter(|s| s.pronto).cloned().collect(),
        ),
        (
            t("segmento.meus"),
            itens.iter().filter(|s| s.meu).cloned().collect(),
        ),
        (
            t("segmento.do_time"),
            itens
                .iter()
                .filter(|s| !s.pronto && !s.meu)
                .cloned()
                .collect(),
        ),
    ];
    let filtro_novo = filtro.clone();
    rsx! {
        div { class: "segmentos", id: "segmentos",
            label { class: "campo",
                span { {t("segmento.titulo")} }
                select {
                    id: "segmento",
                    onchange: move |ev: FormEvent| escolher.call(ev.value().parse::<i64>().ok()),
                    option { value: "", selected: escolhido.is_none(), {t("segmento.todas")} }
                    for (nome, v) in grupos {
                        if !v.is_empty() {
                            optgroup { label: "{nome}",
                                for s in v {
                                    option { value: "{s.id}", selected: escolhido == Some(s.id), {rotulo(&s)} }
                                }
                            }
                        }
                    }
                }
                if let Some(s) = atual.as_ref().filter(|s| !s.problema.is_empty()) {
                    small { class: "erro-campo", id: "segmento-problema", "{s.motivo}" }
                }
            }
            div { class: "acoes",
                match atual.clone() {
                    Some(s) if s.meu => rsx! {
                        button { class: "botao contorno pequeno", id: "editar-segmento",
                            onclick: move |_| editar.call(Edicao::do_segmento(&s)), {t("segmento.editar")} }
                    },
                    Some(s) => rsx! {
                        button { class: "botao contorno pequeno", id: "copiar-segmento",
                            onclick: move |_| editar.call(Edicao::do_segmento(&s)), {t("segmento.copiar")} }
                    },
                    None => rsx! {
                        button { class: "botao contorno pequeno", id: "salvar-segmento",
                            onclick: move |_| editar.call(Edicao::do_filtro(&filtro_novo)), {t("segmento.novo")} }
                    },
                }
            }
        }
    }
}

/// O editor da pergunta: nome, para todos, todas/alguma e as condicoes, com a contagem ao vivo.
#[component]
pub(crate) fn Editor(
    edicao: Edicao,
    campos: Vec<CampoDef>,
    ver_pii: bool,
    texto_na_busca: bool,
    salvo: Callback<Option<i64>>,
    fechar: Callback<()>,
) -> Element {
    let api = use_api();
    let alterar = edicao.alterar;
    // o mesmo segmento na mesma revisao, ou o mesmo filtro de partida: reencontra o que ficou digitado
    let chave = match alterar {
        Some((id, rev)) => format!("segmento-{id}-{rev}-"),
        None => format!("segmento-novo-{:?}-", edicao.definicao),
    };
    let desistir = chave.clone();
    let mut nome = use_digitado(format!("{chave}nome"), || edicao.nome.clone());
    let mut compartilhado = use_digitado(format!("{chave}compartilhado"), || edicao.compartilhado);
    let mut modo = use_digitado(format!("{chave}modo"), || edicao.definicao.modo);
    let mut linhas = use_digitado(format!("{chave}linhas"), || {
        edicao.definicao.condicoes.clone()
    });
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let mut confirmar = use_signal(|| false);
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
    let definicao = move || Definicao {
        modo: modo(),
        condicoes: linhas(),
    };
    // a contagem espera a pessoa parar de mexer; a pergunta mudou, o pedido antigo cai
    let contagem = use_resource(move || async move {
        let d = definicao();
        esperar(400).await;
        api.enviar::<ContagemSegmento, _>(Metodo::Post, "/segmentos/contagem", &d)
            .await
    });
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        if let Err(e) = crate::datas::conferir(&["editor-segmento"]).await {
            erro.set(Some(e));
            enviando.set(false);
            return;
        }
        let r = match alterar {
            None => api
                .gravar::<Criado, _>(
                    Metodo::Post,
                    "/segmentos",
                    &NovoSegmento {
                        nome: nome(),
                        compartilhado: compartilhado(),
                        definicao: definicao(),
                    },
                    "segmento-novo-",
                )
                .await
                .map(|c| c.id),
            Some((id, rev)) => api
                .gravar_sem_corpo(
                    Metodo::Put,
                    &format!("/segmentos/{id}"),
                    &AlteraSegmento {
                        nome: nome(),
                        compartilhado: compartilhado(),
                        definicao: definicao(),
                        rev,
                    },
                    format!("segmento-{id}-"),
                )
                .await
                .map(|()| id),
        };
        match r {
            Ok(id) => salvo.call(Some(id)),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let arquivar = move |_| async move {
        let Some((id, rev)) = alterar else { return };
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .fazer::<()>(Metodo::Delete, &format!("/segmentos/{id}?rev={rev}"), None)
            .await
        {
            Ok(()) => {
                api.esquecer_digitado(&format!("segmento-{id}-"));
                salvo.call(None);
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    // o erro da contagem aponta as condicoes enquanto edita; o do salvar, depois de salvar
    let e_salvar = erro();
    let e_contagem = match &*contagem.read() {
        Some(Err(e)) => Some(e.clone()),
        _ => None,
    };
    let apontado = e_salvar.clone().or(e_contagem.clone());
    let do_nome = e_salvar
        .as_ref()
        .and_then(|e| e.do_campo("nome"))
        .map(str::to_string);
    let geral = apontado
        .as_ref()
        .and_then(|e| e.do_campo("condicoes"))
        .map(str::to_string);
    let sem_campos = e_salvar
        .clone()
        .and_then(|e| e.sem_caixa(&["condicoes", "condicoes.*", "nome"]));
    let resp = responsaveis.read().clone().unwrap_or_default();
    let tags: Vec<String> = etiquetas
        .read()
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.nome)
        .collect();
    let n = linhas.read().len();
    rsx! {
        div { class: "cartao editor-segmento", id: "editor-segmento",
            div { class: "secao",
                h2 { if alterar.is_some() { {t("segmento.editor_editar")} } else { {t("segmento.editor_novo")} } }
                button { class: "link", id: "fechar-segmento", onclick: move |_| { api.esquecer_digitado(&desistir); fechar.call(()); }, {t("geral.fechar")} }
            }
            label { class: "campo",
                span { {t("segmento.nome")} }
                input { id: "segmento-nome", value: "{nome}", maxlength: "60", oninput: move |ev| nome.set(ev.value()) }
                if let Some(x) = do_nome { small { class: "erro-campo", "{x}" } }
            }
            label { class: "marcar",
                input { r#type: "checkbox", id: "segmento-todos", checked: compartilhado(), onchange: move |ev| compartilhado.set(ev.checked()) }
                span { {t("segmento.compartilhado")} }
            }
            label { class: "campo",
                span { {t("segmento.modo")} }
                select { id: "segmento-modo",
                    onchange: move |ev: FormEvent| modo.set(if ev.value() == "algum" { ModoSegmento::Algum } else { ModoSegmento::Todos }),
                    option { value: "todos", selected: modo() == ModoSegmento::Todos, {t("segmento.modo_todos")} }
                    option { value: "algum", selected: modo() == ModoSegmento::Algum, {t("segmento.modo_algum")} }
                }
            }
            div { class: "condicoes", id: "condicoes",
                for (i, c) in linhas().into_iter().enumerate() {
                    LinhaCondicao {
                        key: "{i}",
                        i,
                        c,
                        campos: campos.clone(),
                        responsaveis: resp.clone(),
                        etiquetas: tags.clone(),
                        ver_pii,
                        erros: apontado.as_ref().map(|e| erros_da_condicao(e, i)).unwrap_or_default(),
                        pode_tirar: n > 1,
                        mudar: move |(i, c): (usize, Condicao)| {
                            if let Some(x) = linhas.write().get_mut(i) {
                                *x = c;
                            }
                        },
                        tirar: move |i: usize| {
                            if i < linhas.peek().len() {
                                linhas.write().remove(i);
                            }
                        },
                    }
                }
            }
            if let Some(x) = geral { small { class: "erro-campo", "{x}" } }
            div { class: "acoes",
                button { class: "botao pequeno contorno", id: "adicionar-condicao", disabled: n >= MAX_CONDICOES,
                    onclick: move |_| linhas.write().push(condicao_nova(TipoCondicao::Estagio)),
                    {t("segmento.adicionar")}
                }
            }
            p { class: "contagem-segmento", id: "contagem-segmento", "aria-live": "polite",
                match &*contagem.read() {
                    Some(Ok(c)) => rsx! { b { {quantas(c.pessoas)} } },
                    Some(Err(_)) => rsx! { span { class: "suave", {t("segmento.corrija")} } },
                    None => rsx! { span { class: "suave", {t("segmento.contando")} } },
                }
            }
            if texto_na_busca {
                p { class: "legenda", id: "texto-fora", {t("segmento.texto_fora")} }
            }
            if let Some(g) = sem_campos { Falha { erro: g } }
            div { class: "acoes",
                button { class: "botao cheio", id: "gravar-segmento", disabled: enviando(), onclick: salvar, {t("segmento.salvar")} }
                if alterar.is_some() {
                    if confirmar() {
                        span { class: "legenda", {t("segmento.arquivar_pergunta")} }
                        button { class: "botao pequeno perigo", id: "confirmar-arquivar", disabled: enviando(), onclick: arquivar, {t("segmento.arquivar")} }
                        button { class: "link", onclick: move |_| confirmar.set(false), {t("geral.cancelar")} }
                    } else {
                        button { class: "botao contorno pequeno", id: "arquivar-segmento", onclick: move |_| confirmar.set(true), {t("segmento.arquivar")} }
                    }
                }
            }
        }
    }
}

/// Uma condicao: o tipo, "e'"/"nao e'" e o valor pelo tipo.
#[component]
fn LinhaCondicao(
    i: usize,
    c: Condicao,
    campos: Vec<CampoDef>,
    responsaveis: Vec<Responsavel>,
    etiquetas: Vec<String>,
    ver_pii: bool,
    erros: Vec<String>,
    pode_tirar: bool,
    mudar: Callback<(usize, Condicao)>,
    tirar: Callback<usize>,
) -> Element {
    let com = {
        let c = c.clone();
        move |f: &dyn Fn(&mut Condicao)| {
            let mut n = c.clone();
            f(&mut n);
            mudar.call((i, n));
        }
    };
    let com_tipo_ = {
        let c = c.clone();
        move |ev: FormEvent| {
            if let Some(tp) = TipoCondicao::do_codigo(&ev.value()) {
                mudar.call((i, com_tipo(&c, tp)));
            }
        }
    };
    let valor_ui = match c.tipo {
        TipoCondicao::Estagio => {
            let com = com.clone();
            rsx! {
                select { class: "valor-condicao",
                    onchange: move |ev: FormEvent| { let v = ev.value(); com(&|n: &mut Condicao| n.valor = v.clone()) },
                    for e in Estagio::TODOS {
                        option { value: "{e.codigo()}", selected: c.valor == e.codigo(), {nome_do_estagio(e)} }
                    }
                }
            }
        }
        TipoCondicao::TipoPessoa => {
            let com = com.clone();
            rsx! {
                select { class: "valor-condicao",
                    onchange: move |ev: FormEvent| { let v = ev.value(); com(&|n: &mut Condicao| n.valor = v.clone()) },
                    option { value: "pf", selected: c.valor == "pf", {t("segmento.pf")} }
                    option { value: "pj", selected: c.valor == "pj", {t("segmento.pj")} }
                }
            }
        }
        TipoCondicao::Etiqueta => {
            let com = com.clone();
            let lista = format!("etiquetas-{i}");
            rsx! {
                input { class: "valor-condicao", list: "{lista}", value: "{c.valor}", maxlength: "40",
                    placeholder: t("segmento.etiqueta"),
                    oninput: move |ev: FormEvent| { let v = ev.value(); com(&|n: &mut Condicao| n.valor = v.clone()) } }
                datalist { id: "{lista}",
                    for e in etiquetas.iter() { option { value: "{e}" } }
                }
            }
        }
        TipoCondicao::Responsavel => {
            let com = com.clone();
            rsx! {
                select { class: "valor-condicao",
                    onchange: move |ev: FormEvent| { let v = ev.value().parse::<i64>().ok(); com(&|n: &mut Condicao| n.usuario_id = v) },
                    option { value: "", selected: c.usuario_id.is_none(), {t("segmento.sem_responsavel")} }
                    for r in responsaveis.iter() {
                        option { value: "{r.id}", selected: c.usuario_id == Some(r.id), "{r.nome}" }
                    }
                    // o responsavel desativado continua aparecendo para a pergunta que o usa
                    if let Some(u) = c.usuario_id.filter(|u| !responsaveis.iter().any(|r| r.id == *u)) {
                        option { value: "{u}", selected: true, {t("segmento.usuario_fora")} }
                    }
                }
            }
        }
        TipoCondicao::SemContato | TipoCondicao::Criada => {
            let com = com.clone();
            rsx! {
                input { class: "valor-condicao dias-condicao", r#type: "number", min: "1", max: "3650", inputmode: "numeric",
                    value: "{c.dias}", "aria-label": t("segmento.dias"),
                    oninput: move |ev: FormEvent| { let v = ev.value().trim().parse::<i64>().unwrap_or(0); com(&|n: &mut Condicao| n.dias = v) } }
                span { class: "legenda", {t("segmento.dias")} }
            }
        }
        TipoCondicao::Campo => {
            let fc = campo_da_condicao(&c);
            let escolhido = campos.iter().find(|d| d.chave == fc.chave).cloned();
            let defs = campos.clone();
            let com1 = com.clone();
            let com2 = com.clone();
            let com3 = com.clone();
            let fc2 = fc.clone();
            let fc3 = fc.clone();
            rsx! {
                select { class: "valor-condicao campo-condicao",
                    onchange: move |ev: FormEvent| {
                        let novo = condicao_do_campo(&com_campo(&defs, &ev.value(), ver_pii));
                        com1(&|n: &mut Condicao| { let nao = n.nao; *n = Condicao { nao, ..novo.clone() } })
                    },
                    option { value: "", selected: fc.chave.is_empty(), {t("segmento.escolha_campo")} }
                    for d in campos.iter() {
                        option { value: "{d.chave}", selected: fc.chave == d.chave, "{d.rotulo}" }
                    }
                }
                if let Some(d) = escolhido.clone() {
                    select { class: "valor-condicao modo-campo",
                        onchange: move |ev: FormEvent| {
                            let novo = condicao_do_campo(&FiltroCampo { condicao: ev.value(), de: String::new(), ate: String::new(), ..fc2.clone() });
                            com2(&|n: &mut Condicao| { let nao = n.nao; *n = Condicao { nao, ..novo.clone() } })
                        },
                        for (v, nome) in condicoes(&d, ver_pii) {
                            option { value: "{v}", selected: fc.condicao == v || (fc.condicao.is_empty() && v == "faixa"), "{nome}" }
                        }
                    }
                    if fc.condicao == "faixa" || (fc.condicao.is_empty() && matches!(d.tipo, TipoCampo::Numero | TipoCampo::Moeda | TipoCampo::Data)) {
                        for (lado, valor) in [("de", fc3.de.clone()), ("ate", fc3.ate.clone())] {
                            {
                                let com3 = com3.clone();
                                rsx! {
                                    input { key: "{lado}", class: "valor-condicao faixa-{lado}",
                                        r#type: if d.tipo == TipoCampo::Data { "date" } else { "text" },
                                        inputmode: if d.tipo == TipoCampo::Data { "" } else { "decimal" },
                                        placeholder: if lado == "de" { t("pessoas.campo_de") } else { t("pessoas.campo_ate") },
                                        value: "{valor}",
                                        onchange: move |ev: FormEvent| {
                                            let v = ev.value();
                                            com3(&|n: &mut Condicao| if lado == "de" { n.de = v.clone() } else { n.ate = v.clone() })
                                        } }
                                }
                            }
                        }
                    }
                }
            }
        }
        TipoCondicao::ResponsavelEu
        | TipoCondicao::NegocioAberto
        | TipoCondicao::TarefaAtrasada => {
            rsx! {}
        }
    };
    let com_nao = com.clone();
    rsx! {
        div { class: "condicao", "data-condicao": "{i}",
            div { class: "linha-condicao",
                select { class: "tipo-condicao", "aria-label": t("segmento.condicao"), onchange: com_tipo_,
                    for tp in TipoCondicao::TODOS.iter().copied() {
                        option { value: "{tp.codigo()}", selected: c.tipo == tp, {nome_da_condicao(tp)} }
                    }
                }
                select { class: "nao-condicao", "aria-label": t("segmento.e_ou_nao"),
                    onchange: move |ev: FormEvent| { let nao = ev.value() == "nao"; com_nao(&|n: &mut Condicao| n.nao = nao) },
                    option { value: "sim", selected: !c.nao, {t("segmento.sim")} }
                    option { value: "nao", selected: c.nao, {t("segmento.nao")} }
                }
                {valor_ui}
                if pode_tirar {
                    button { class: "link tirar-condicao", "aria-label": t("segmento.tirar"), onclick: move |_| tirar.call(i), {t("segmento.tirar")} }
                }
            }
            for x in erros {
                small { class: "erro-campo", "{x}" }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::erro::ErroCampo;

    #[test]
    fn o_responsavel_do_recorte_entra_e_as_datas_nao() {
        let f = Filtro {
            recorte: crate::pessoas::Recorte {
                responsavel: Some(4),
                criada_de: "2026-11-01".into(),
                origem: Some("site".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let d = definicao_do_filtro(&f);
        assert_eq!(d.condicoes.len(), 1);
        assert_eq!(d.condicoes[0].tipo, TipoCondicao::Responsavel);
        assert_eq!(d.condicoes[0].usuario_id, Some(4));
    }

    #[test]
    fn a_pergunta_nasce_do_filtro_sem_o_texto() {
        let f = Filtro {
            texto: "ana".into(),
            estagio: Some(Estagio::Cliente),
            tag: Some("vip".into()),
            campo: FiltroCampo {
                chave: "plano".into(),
                condicao: "v:ouro".into(),
                ..Default::default()
            },
            segmento: None,
            recorte: crate::pessoas::Recorte::default(),
        };
        let d = definicao_do_filtro(&f);
        assert_eq!(d.modo, ModoSegmento::Todos);
        let tipos: Vec<TipoCondicao> = d.condicoes.iter().map(|c| c.tipo).collect();
        assert_eq!(
            tipos,
            [
                TipoCondicao::Estagio,
                TipoCondicao::Etiqueta,
                TipoCondicao::Campo
            ]
        );
        assert_eq!(d.condicoes[0].valor, "cliente");
        assert_eq!(d.condicoes[1].valor, "vip");
        assert_eq!(
            (d.condicoes[2].chave.as_str(), d.condicoes[2].valor.as_str()),
            ("plano", "ouro")
        );
        assert!(
            !format!("{d:?}").contains("ana"),
            "a busca por texto nao entra"
        );
        // sem filtro, uma condicao valida para comecar
        let d = definicao_do_filtro(&Filtro::default());
        assert_eq!(d.condicoes, [condicao_nova(TipoCondicao::Estagio)]);
    }

    #[test]
    fn a_condicao_do_campo_vai_e_volta_pelo_filtro_da_lista() {
        for (condicao, de, ate) in [
            ("v:ouro", "", ""),
            ("com", "", ""),
            ("sem", "", ""),
            ("faixa", "1", ""),
            ("faixa", "", "2,5"),
        ] {
            let f = FiltroCampo {
                chave: "x".into(),
                condicao: condicao.into(),
                de: de.into(),
                ate: ate.into(),
            };
            assert_eq!(campo_da_condicao(&condicao_do_campo(&f)), f, "{condicao}");
        }
        let c = condicao_do_campo(&FiltroCampo {
            chave: "x".into(),
            condicao: "sem".into(),
            ..Default::default()
        });
        assert_eq!((c.vazio, c.valor.as_str()), (Some(true), ""));
        // faixa ainda sem limite: nada escolhido
        let c = condicao_do_campo(&FiltroCampo {
            chave: "x".into(),
            condicao: "faixa".into(),
            de: "  ".into(),
            ..Default::default()
        });
        assert_eq!(campo_da_condicao(&c).condicao, "");
    }

    #[test]
    fn trocar_o_tipo_guarda_o_nao_e_recomeca_o_valor() {
        let c = Condicao {
            tipo: TipoCondicao::Etiqueta,
            nao: true,
            valor: "vip".into(),
            ..Default::default()
        };
        let n = com_tipo(&c, TipoCondicao::SemContato);
        assert!(n.nao);
        assert_eq!((n.valor.as_str(), n.dias), ("", 30));
        assert_eq!(condicao_nova(TipoCondicao::Criada).dias, 7);
        assert_eq!(condicao_nova(TipoCondicao::TipoPessoa).valor, "pj");
        assert_eq!(
            condicao_nova(TipoCondicao::Etiqueta).valor,
            "",
            "o que precisa de escolha nasce vazio"
        );
        for tp in TipoCondicao::TODOS {
            assert_ne!(nome_da_condicao(*tp), "", "{tp:?}");
        }
    }

    fn segmento(nome: &str, pessoas: Option<i64>, meu: bool) -> Segmento {
        Segmento {
            id: 7,
            nome: nome.into(),
            meu,
            compartilhado: true,
            pessoas,
            rev: 3,
            ..Default::default()
        }
    }

    #[test]
    fn o_seletor_mostra_a_contagem_ou_que_nao_roda() {
        assert_eq!(rotulo(&segmento("VIP", Some(12), true)), "VIP (12)");
        assert_eq!(rotulo(&segmento("VIP", Some(0), true)), "VIP (0)");
        assert_eq!(
            rotulo(&segmento("VIP", None, true)),
            format!("VIP ({})", t("segmento.nao_roda"))
        );
        assert_eq!(quantas(0), t("segmento.nenhuma"));
        assert_eq!(quantas(1), t("segmento.uma"));
        assert!(quantas(42).contains("42"));
    }

    #[test]
    fn editar_o_seu_altera_e_o_dos_outros_vira_um_novo() {
        let e = Edicao::do_segmento(&segmento("VIP", Some(1), true));
        assert_eq!(e.alterar, Some((7, 3)));
        assert!(e.compartilhado);
        let e = Edicao::do_segmento(&segmento("VIP", Some(1), false));
        assert_eq!(e.alterar, None);
        assert!(!e.compartilhado, "o novo nasce pessoal");
        assert_eq!(e.nome, "VIP");
    }

    #[test]
    fn o_erro_aponta_a_condicao_certa() {
        let e = ErroApi {
            campos: vec![
                ErroCampo {
                    campo: "condicoes.1.valor".into(),
                    codigo: "geral.obrigatorio".into(),
                    mensagem: "Preencha".into(),
                },
                ErroCampo {
                    campo: "condicoes.10.dias".into(),
                    codigo: "segmento.dias_invalido".into(),
                    mensagem: "Dias".into(),
                },
            ],
            ..Default::default()
        };
        assert_eq!(erros_da_condicao(&e, 1), ["Preencha"]);
        assert!(erros_da_condicao(&e, 0).is_empty());
        assert_eq!(erros_da_condicao(&e, 10), ["Dias"], "1 nao pega o 10");
    }
}
