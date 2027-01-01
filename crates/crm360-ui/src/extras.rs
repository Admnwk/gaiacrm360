// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Campos customizados na tela: o cartao da ficha, o campo de cada tipo (edicao e cadastro rapido) e a configuracao
//! do administrador.
//!
//! O valor vai ao servidor como texto, na forma de editar; quem confere pelo tipo e' o servidor, e o erro volta no
//! caminho `campos.<chave>`, debaixo do campo.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::campo::{
    AlteraCampo, AlvoCampo, CampoDef, Campos, NovoCampo, OpcaoEntrada, OrdemCampos, TipoCampo,
    ValorCampo,
};
use dioxus::prelude::*;
use serde_json::Value;

use crate::api::{use_api, ErroApi, Metodo};
use crate::digitado::{use_digitado, use_revisao, Digitados};
use crate::entrar::Falha;
use crate::formato::data_do_dia;
use crate::textos::t;
use crate::{use_eu, Rota};

/// O nome do tipo para a pessoa.
pub(crate) fn nome_do_tipo(tipo: TipoCampo) -> &'static str {
    match tipo {
        TipoCampo::Texto => t("extra.tipo.texto"),
        TipoCampo::Numero => t("extra.tipo.numero"),
        TipoCampo::Moeda => t("extra.tipo.moeda"),
        TipoCampo::Data => t("extra.tipo.data"),
        TipoCampo::SimNao => t("extra.tipo.sim_nao"),
        TipoCampo::Opcao => t("extra.tipo.opcao"),
    }
}

/// O valor para ler: `R$ 2.800,00`, `10/12/2026`, `Sim`, o rotulo da opcao. Vazio = sem valor.
pub(crate) fn exibir(v: &ValorCampo) -> String {
    if v.valor.is_empty() {
        return String::new();
    }
    match v.tipo {
        TipoCampo::Moeda => format!("R$ {}", v.valor),
        TipoCampo::Data => data_do_dia(&v.valor),
        TipoCampo::SimNao => if v.valor == "sim" {
            t("extra.sim")
        } else {
            t("extra.nao")
        }
        .into(),
        TipoCampo::Opcao => v
            .opcoes
            .iter()
            .find(|o| o.chave == v.valor)
            .map_or_else(|| v.valor.clone(), |o| o.rotulo.clone()),
        TipoCampo::Texto | TipoCampo::Numero => v.valor.clone(),
    }
}

/// O nome do campo customizado no evento (`campo:data_da_compra` -> `data da compra`): o evento guarda so' a chave.
pub(crate) fn nome_no_evento(campo: &str) -> Option<String> {
    campo
        .strip_prefix("campo:")
        .map(|chave| chave.replace('_', " "))
}

/// O que sai de uma lista de opcoes digitada, uma por linha.
pub(crate) fn opcoes_digitadas(texto: &str) -> Vec<String> {
    texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// A mensagem de erro do campo `campos.<chave>`.
pub(crate) fn erro_do_extra(e: &Option<ErroApi>, chave: &str) -> Option<String> {
    e.as_ref()
        .and_then(|e| e.do_campo(&format!("campos.{chave}")))
        .map(str::to_string)
}

// ------------------------------------------------------------------ ficha

/// O cartao "Campos" da ficha: um por linha, o pendente marcado e o oculto dito.
#[component]
pub(crate) fn CamposDaFicha(campos: Vec<ValorCampo>, pessoa_id: i64) -> Element {
    let eu = use_eu();
    if campos.is_empty() {
        return rsx! {};
    }
    let pendentes = campos.iter().filter(|c| c.pendente).count();
    rsx! {
        div { class: "cartao", id: "campos-extras",
            div { class: "secao",
                h2 { {t("extra.titulo")} }
                if pendentes > 0 && eu.perfil.pode(Permissao::PessoaEscrever) {
                    Link { class: "botao pequeno contorno", id: "completar-campos", to: Rota::Editar { id: pessoa_id },
                        {t("extra.completar")}
                    }
                }
            }
            for c in campos {
                div { class: "item", key: "{c.id}", "data-extra": "{c.chave}",
                    span { class: "legenda", "{c.rotulo}" }
                    if c.oculto {
                        span { class: "suave", {t("extra.oculto")} }
                    } else if c.valor.is_empty() {
                        span { class: "suave", {t("extra.sem_valor")} }
                    } else {
                        span { class: "valor-extra", {exibir(&c)} }
                    }
                    if c.pendente {
                        span { class: "pilula p-neg", {t("extra.pendente")} }
                    }
                }
            }
        }
    }
}

/// Os campos do negocio, no cartao de dados: um por linha, o pendente marcado e o oculto dito. `completar` aparece
/// com pendente e abre a edicao.
#[component]
pub(crate) fn CamposDoNegocio(
    campos: Vec<ValorCampo>,
    pode: bool,
    completar: EventHandler<()>,
) -> Element {
    if campos.is_empty() {
        return rsx! {};
    }
    let pendentes = campos.iter().filter(|c| c.pendente).count();
    rsx! {
        div { class: "cartao", id: "campos-do-negocio",
            div { class: "secao",
                h2 { {t("extra.titulo")} }
                if pendentes > 0 && pode {
                    button { class: "botao pequeno contorno", id: "completar-negocio", onclick: move |_| completar.call(()),
                        {t("extra.completar")}
                    }
                }
            }
            for c in campos {
                div { class: "item", key: "{c.id}", "data-extra": "{c.chave}",
                    span { class: "legenda", "{c.rotulo}" }
                    if c.oculto {
                        span { class: "suave", {t("extra.oculto")} }
                    } else if c.valor.is_empty() {
                        span { class: "suave", {t("extra.sem_valor")} }
                    } else {
                        span { class: "valor-extra", {exibir(&c)} }
                    }
                    if c.pendente {
                        span { class: "pilula p-neg", {t("extra.pendente")} }
                    }
                }
            }
        }
    }
}

/// Os campos que mudaram em relacao ao que veio do servidor (o servidor mantem o que nao vem). O oculto nunca vai:
/// o valor nao chegou.
pub(crate) fn mudados(
    agora: &[ValorCampo],
    gravados: &[ValorCampo],
) -> std::collections::BTreeMap<String, String> {
    agora
        .iter()
        .filter(|c| !c.oculto)
        .filter(|c| {
            gravados
                .iter()
                .find(|g| g.chave == c.chave)
                .map(|g| &g.valor)
                != Some(&c.valor)
        })
        .map(|c| (c.chave.clone(), c.valor.clone()))
        .collect()
}

// ------------------------------------------------------------------ campo de cada tipo

/// O campo de digitar o valor, pelo tipo. `valor` e' o texto de agora; `ao_mudar` recebe o novo.
#[component]
pub(crate) fn EntradaExtra(
    v: ValorCampo,
    valor: String,
    erro: Option<String>,
    ao_mudar: EventHandler<String>,
    /// `true` = campo do negocio (o texto do pendente fala do negocio).
    #[props(default)]
    negocio: bool,
) -> Element {
    let id = format!("extra-{}", v.chave);
    let rotulo = if v.obrigatorio {
        format!("{} *", v.rotulo)
    } else {
        v.rotulo.clone()
    };
    rsx! {
        label { class: "campo", "data-extra": "{v.chave}",
            span { "{rotulo}" }
            match v.tipo {
                TipoCampo::Texto => rsx! {
                    input { id: "{id}", autocomplete: "off", maxlength: "500", value: "{valor}",
                        oninput: move |e| ao_mudar.call(e.value()) }
                },
                TipoCampo::Numero => rsx! {
                    input { id: "{id}", autocomplete: "off", inputmode: "decimal", placeholder: t("extra.dica_numero"),
                        value: "{valor}", oninput: move |e| ao_mudar.call(e.value()) }
                },
                TipoCampo::Moeda => rsx! {
                    input { id: "{id}", autocomplete: "off", inputmode: "decimal", placeholder: t("extra.dica_moeda"),
                        value: "{valor}", oninput: move |e| ao_mudar.call(e.value()) }
                },
                TipoCampo::Data => rsx! {
                    crate::datas::CaixaData { id: id.clone(), campo: format!("campos.{}", v.chave), valor: valor.clone(), erro: erro.clone(), ao_mudar }
                },
                TipoCampo::SimNao => rsx! {
                    select { id: "{id}", onchange: move |e| ao_mudar.call(e.value()),
                        option { value: "", selected: valor.is_empty(), {t("extra.sem_valor")} }
                        option { value: "sim", selected: valor == "sim", {t("extra.sim")} }
                        option { value: "nao", selected: valor == "nao", {t("extra.nao")} }
                    }
                },
                TipoCampo::Opcao => rsx! {
                    select { id: "{id}", onchange: move |e| ao_mudar.call(e.value()),
                        option { value: "", selected: valor.is_empty(), {t("extra.sem_valor")} }
                        for o in v.opcoes.clone() {
                            option { value: "{o.chave}", selected: valor == o.chave, disabled: !o.ativa, "{o.rotulo}" }
                        }
                    }
                },
            }
            if !v.ajuda.is_empty() { small { class: "legenda", "{v.ajuda}" } }
            if v.pendente && valor.is_empty() {
                small { class: "legenda",
                    {if negocio { t("extra.pendente_explica_negocio") } else { t("extra.pendente_explica") }}
                }
            }
            // a caixa de data mostra o seu
            if let Some(m) = erro.filter(|_| v.tipo != TipoCampo::Data) { small { class: "erro-campo", "{m}" } }
        }
    }
}

/// O campo de uma definicao, para o cadastro rapido (sem valor gravado).
pub(crate) fn vazio_da_definicao(d: &CampoDef) -> ValorCampo {
    ValorCampo {
        id: d.id,
        chave: d.chave.clone(),
        rotulo: d.rotulo.clone(),
        tipo: d.tipo,
        ajuda: d.ajuda.clone(),
        obrigatorio: d.obrigatorio,
        opcoes: d.opcoes.iter().filter(|o| o.ativa).cloned().collect(),
        ..Default::default()
    }
}

// ------------------------------------------------------------------ configuracao

/// A ordem nova com o campo `id` uma posicao acima (ou abaixo); `None` se ja' esta na ponta.
pub(crate) fn trocar(ids: &[i64], id: i64, para_cima: bool) -> Option<Vec<i64>> {
    let i = ids.iter().position(|x| *x == id)?;
    let j = if para_cima { i.checked_sub(1)? } else { i + 1 };
    if j >= ids.len() {
        return None;
    }
    let mut v = ids.to_vec();
    v.swap(i, j);
    Some(v)
}

#[component]
pub(crate) fn ConfigurarCampos() -> Element {
    let eu = use_eu();
    if !eu.perfil.pode(Permissao::CampoConfigurar) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px", id: "sem-permissao",
                h2 { {t("extra.sem_permissao")} }
                Link { class: "botao cheio", to: Rota::Pessoas {}, {t("casca.pessoas")} }
            }
        };
    }
    let mut alvo = use_signal(|| AlvoCampo::Pessoa);
    rsx! {
        div { class: "chips", id: "alvo-campos", role: "group", "aria-label": t("extra.alvo"), style: "margin-top:8px",
            for (a, nome) in [(AlvoCampo::Pessoa, t("extra.alvo_pessoa")), (AlvoCampo::Negocio, t("extra.alvo_negocio"))] {
                button { class: if alvo() == a { "chip ativo" } else { "chip" }, "data-alvo": a.codigo(),
                    "aria-pressed": if alvo() == a { "true" } else { "false" },
                    onclick: move |_| alvo.set(a), "{nome}" }
            }
        }
        // a chave troca o componente: a lista e o formulario de um alvo nunca aparecem no outro
        for a in [alvo()] {
            Configuracao { key: "{a.codigo()}", alvo: a }
        }
    }
}

/// O texto da ficha ou o do negocio, pelo alvo.
fn pelo_alvo(alvo: AlvoCampo, da_ficha: &'static str, do_negocio: &'static str) -> &'static str {
    match alvo {
        AlvoCampo::Pessoa => t(da_ficha),
        AlvoCampo::Negocio => t(do_negocio),
    }
}

#[component]
fn Configuracao(alvo: AlvoCampo) -> Element {
    let api = use_api();
    let mut recarga = use_signal(|| 0_u32);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Campos>(&format!("/campos?alvo={}", alvo.codigo()))
            .await
    });
    let mudou = move |_: ()| recarga += 1;
    let v = match &*lista.read() {
        Some(Ok(v)) => v.clone(),
        Some(Err(e)) => {
            return rsx! { div { class: "cartao", style: "margin-top:8px", Falha { erro: e.clone() } } }
        }
        None => {
            return rsx! { div { class: "cartao suave", style: "margin-top:8px", {t("geral.carregando")} } }
        }
    };
    let ativos: Vec<i64> = v.itens.iter().filter(|c| c.ativo).map(|c| c.id).collect();
    let n_ativos = ativos.len() as i64;
    let vista = ativos.clone();
    let mover = move |ordem: Vec<i64>| {
        // a ordem sai da lista na tela: com um pedido no ar, ou com a lista recarregando, ela ja' e' a velha
        if enviando() || !lista.finished() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let pedido = OrdemCampos {
            alvo,
            antes: vista.clone(),
            campos: ordem,
        };
        spawn(async move {
            match api.fazer(Metodo::Put, "/campos/ordem", Some(&pedido)).await {
                Ok(()) => recarga += 1,
                Err(e) => {
                    // a lista desta tela e' a velha: a nova aparece junto com o motivo
                    if matches!(e.codigo.as_str(), "geral.conflito" | "campo.ordem_invalida") {
                        recarga += 1;
                    }
                    erro.set(Some(e));
                }
            }
            enviando.set(false);
        });
    };
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {pelo_alvo(alvo, "extra.config_titulo", "extra.config_titulo_negocio")} }
                span { class: "suave", {pelo_alvo(alvo, "extra.config_explica", "extra.config_explica_negocio")} }
            }
            Link { class: "botao", id: "voltar-pessoas", to: Rota::Pessoas {}, {t("casca.pessoas")} }
        }
        div { class: "grade g2", style: "margin-top:4px",
            div { class: "cartao", id: "lista-campos",
                div { class: "secao",
                    h2 { {t("extra.os_campos")} }
                    span { class: "legenda", id: "campos-conta",
                        {t("extra.quantos").replace("{n}", &n_ativos.to_string()).replace("{max}", &v.max_ativos.to_string())}
                    }
                }
                if v.itens.is_empty() {
                    p { class: "suave", id: "sem-campos", {t("extra.nenhum")} }
                }
                for c in v.itens.clone() {
                    LinhaCampo {
                        key: "{c.id}-{c.rev}-{c.valores}",
                        c: c.clone(),
                        acima: trocar(&ativos, c.id, true),
                        abaixo: trocar(&ativos, c.id, false),
                        mover: mover.clone(),
                        mudou,
                    }
                }
                if let Some(e) = erro() { Falha { erro: e } }
            }
            NovoCampoForm { alvo, cheio: n_ativos >= v.max_ativos, mudou }
        }
    }
}

/// Os flags de uma definicao para ler: "obrigatório · sensível · 3 fichas".
fn resumo(c: &CampoDef) -> String {
    let mut v: Vec<String> = vec![nome_do_tipo(c.tipo).into()];
    if c.obrigatorio {
        v.push(t("extra.obrigatorio").to_lowercase());
    }
    if c.sensivel {
        v.push(t("extra.sensivel").to_lowercase());
    }
    v.push(
        pelo_alvo(c.alvo, "extra.com_valor", "extra.com_valor_negocio")
            .replace("{n}", &c.valores.to_string()),
    );
    if !c.ativo {
        v.push(t("extra.desativado").to_lowercase());
    }
    v.join(" · ")
}

/// Uma opcao como o editor guarda.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct OpcaoEditada {
    pub(crate) chave: String,
    pub(crate) rotulo: String,
    pub(crate) ativa: bool,
}

/// O pedido de alteracao a partir do que o editor tem: os dados do campo em `base` (rotulo, tipo, ajuda e as
/// marcas), as opcoes como o editor guarda e a revisao da definicao carregada.
pub(crate) fn alteracao(c: &CampoDef, base: AlteraCampo, opcoes: &[OpcaoEditada]) -> AlteraCampo {
    let tipo = base.tipo;
    AlteraCampo {
        opcoes: if tipo == TipoCampo::Opcao {
            opcoes
                .iter()
                .filter(|o| !o.chave.is_empty() || !o.rotulo.trim().is_empty())
                .map(|o| OpcaoEntrada {
                    chave: o.chave.clone(),
                    rotulo: o.rotulo.clone(),
                    ativa: o.ativa,
                })
                .collect()
        } else {
            Vec::new()
        },
        rev: c.rev,
        ..base
    }
}

#[component]
fn LinhaCampo(
    c: CampoDef,
    acima: Option<Vec<i64>>,
    abaixo: Option<Vec<i64>>,
    mover: EventHandler<Vec<i64>>,
    mudou: Callback<()>,
) -> Element {
    let api = use_api();
    let chave = use_revisao(&format!("campo-{}", c.id), c.rev);
    let digitados = use_context::<Signal<Digitados>>();
    // o que ficou digitado abre o editor de novo
    let mut aberto = use_signal(|| digitados.peek().tem(&chave));
    let mut rotulo = use_digitado(format!("{chave}rotulo"), || c.rotulo.clone());
    let mut ajuda = use_digitado(format!("{chave}ajuda"), || c.ajuda.clone());
    let mut obrigatorio = use_digitado(format!("{chave}obrigatorio"), || c.obrigatorio);
    let mut sensivel = use_digitado(format!("{chave}sensivel"), || c.sensivel);
    let mut ativo = use_digitado(format!("{chave}ativo"), || c.ativo);
    let mut tipo = use_digitado(format!("{chave}tipo"), || c.tipo);
    let mut opcoes = use_digitado(format!("{chave}opcoes"), || {
        c.opcoes
            .iter()
            .map(|o| OpcaoEditada {
                chave: o.chave.clone(),
                rotulo: o.rotulo.clone(),
                ativa: o.ativa,
            })
            .collect::<Vec<_>>()
    });
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let mut apagando = use_signal(|| false);
    let id = c.id;
    let rev = c.rev;
    let def = c.clone();
    let salvar = move |_| {
        let def = def.clone();
        async move {
            if enviando() {
                return;
            }
            enviando.set(true);
            erro.set(None);
            let base = AlteraCampo {
                rotulo: rotulo(),
                tipo: tipo(),
                ajuda: ajuda(),
                obrigatorio: obrigatorio(),
                sensivel: sensivel(),
                ativo: ativo(),
                ..Default::default()
            };
            let pedido = alteracao(&def, base, &opcoes());
            match api
                .gravar_sem_corpo(
                    Metodo::Put,
                    &format!("/campos/{id}"),
                    &pedido,
                    format!("campo-{id}-"),
                )
                .await
            {
                Ok(()) => mudou.call(()),
                Err(e) => erro.set(Some(e)),
            }
            enviando.set(false);
        }
    };
    let apagar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .fazer::<()>(Metodo::Delete, &format!("/campos/{id}?rev={rev}"), None)
            .await
        {
            Ok(()) => {
                api.esquecer_digitado(&format!("campo-{id}-"));
                mudou.call(());
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let do_campo = |campo: &str| {
        e.as_ref()
            .and_then(|e| e.do_campo(campo))
            .map(str::to_string)
    };
    let erro_opcoes = do_campo("opcoes");
    let geral = e
        .clone()
        .and_then(|e| e.sem_caixa(&["ajuda", "ativo", "opcoes", "opcoes.*", "rotulo", "tipo"]));
    let classe = if c.ativo {
        "item campo-config"
    } else {
        "item campo-config inativo"
    };
    rsx! {
        div { class: classe, "data-campo": "{c.chave}",
            div { class: "secao",
                div { class: "meio",
                    b { "{c.rotulo}" }
                    div { class: "legenda", {resumo(&c)} }
                }
                div { class: "acoes",
                    if c.ativo {
                        if let Some(o) = acima.clone() {
                            button { class: "botao pequeno contorno subir",
                                "aria-label": t("extra.subir").replace("{campo}", &c.rotulo),
                                onclick: move |_| mover.call(o.clone()), {t("config.subir_curto")} }
                        }
                        if let Some(o) = abaixo.clone() {
                            button { class: "botao pequeno contorno descer",
                                "aria-label": t("extra.descer").replace("{campo}", &c.rotulo),
                                onclick: move |_| mover.call(o.clone()), {t("config.descer_curto")} }
                        }
                    }
                    button { class: "botao pequeno editar-campo", "aria-expanded": if aberto() { "true" } else { "false" },
                        onclick: move |_| aberto.toggle(),
                        if aberto() { {t("geral.fechar")} } else { {t("extra.editar")} }
                    }
                }
            }
            if aberto() {
                div { class: "grade editor-campo",
                    label { class: "campo",
                        span { {t("extra.rotulo")} }
                        input { class: "rotulo-campo", value: "{rotulo}", maxlength: "60", oninput: move |ev| rotulo.set(ev.value()) }
                        small { class: "legenda", {t("extra.chave").replace("{chave}", &c.chave)} }
                        if let Some(m) = do_campo("rotulo") { small { class: "erro-campo", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("extra.tipo")} }
                        select { class: "tipo-campo", disabled: c.valores > 0,
                            onchange: move |ev| if let Some(x) = TipoCampo::do_codigo(&ev.value()) { tipo.set(x) },
                            for x in TipoCampo::TODOS.iter().copied() {
                                option { value: x.codigo(), selected: tipo() == x, {nome_do_tipo(x)} }
                            }
                        }
                        if c.valores > 0 { small { class: "legenda", {t("extra.tipo_travado")} } }
                        if tipo() == TipoCampo::Numero { small { class: "legenda", {t("extra.numero_nao_e_dinheiro")} } }
                        if let Some(m) = do_campo("tipo") { small { class: "erro-campo", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("extra.ajuda")} }
                        input { class: "ajuda-campo", value: "{ajuda}", maxlength: "200", oninput: move |ev| ajuda.set(ev.value()) }
                        if let Some(m) = do_campo("ajuda") { small { class: "erro-campo", "{m}" } }
                    }
                    if tipo() == TipoCampo::Opcao {
                        div { class: "opcoes-campo",
                            span { class: "rotulo", {t("extra.opcoes")} }
                            for (i, o) in opcoes().into_iter().enumerate() {
                                div { class: if o.ativa { "linha-ed opcao" } else { "linha-ed opcao inativo" }, key: "{i}",
                                    label { class: "campo",
                                        span { class: "so-leitor", {t("extra.opcao_n").replace("{n}", &(i + 1).to_string())} }
                                        input { class: "rotulo-opcao", value: "{o.rotulo}", maxlength: "60",
                                            oninput: move |ev| if let Some(x) = opcoes.write().get_mut(i) { x.rotulo = ev.value() } }
                                    }
                                    button { r#type: "button", class: "botao pequeno contorno arquivar-opcao",
                                        onclick: move |_| if let Some(x) = opcoes.write().get_mut(i) { x.ativa = !x.ativa },
                                        if o.ativa { {t("extra.arquivar")} } else { {t("extra.reativar")} }
                                    }
                                    if let Some(m) = do_campo(&format!("opcoes.{i}")) { small { class: "erro-campo", "{m}" } }
                                }
                            }
                            button { r#type: "button", class: "botao pequeno contorno mais-opcao",
                                onclick: move |_| opcoes.write().push(OpcaoEditada { chave: String::new(), rotulo: String::new(), ativa: true }),
                                {t("extra.mais_opcao")}
                            }
                            if let Some(m) = erro_opcoes { small { class: "erro-campo", "{m}" } }
                        }
                    }
                    label { class: "marcar",
                        input { r#type: "checkbox", class: "obrigatorio-campo", checked: obrigatorio(), onchange: move |ev| obrigatorio.set(ev.checked()) }
                        span { {t("extra.obrigatorio")} }
                    }
                    label { class: "marcar",
                        input { r#type: "checkbox", class: "sensivel-campo", checked: sensivel(), onchange: move |ev| sensivel.set(ev.checked()) }
                        span { {t("extra.sensivel")} }
                    }
                    label { class: "marcar",
                        input { r#type: "checkbox", class: "ativo-campo", checked: ativo(), onchange: move |ev| ativo.set(ev.checked()) }
                        span { {t("extra.ativo")} }
                    }
                    if let Some(m) = do_campo("ativo") { small { class: "erro-campo", "{m}" } }
                    if let Some(g) = geral { Falha { erro: g } }
                    div { class: "acoes",
                        button { class: "botao cheio salvar-campo", disabled: enviando(), onclick: salvar, {t("extra.salvar")} }
                        if c.valores == 0 {
                            if apagando() {
                                button { class: "botao pequeno", onclick: move |_| apagando.set(false), {t("geral.cancelar")} }
                                button { class: "botao pequeno perigo confirmar-apagar", disabled: enviando(), onclick: apagar, {t("extra.confirmar_apagar")} }
                            } else {
                                button { class: "botao pequeno contorno apagar-campo", onclick: move |_| apagando.set(true), {t("extra.apagar")} }
                            }
                        } else {
                            small { class: "legenda", {pelo_alvo(c.alvo, "extra.nao_apaga", "extra.nao_apaga_negocio")} }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn NovoCampoForm(alvo: AlvoCampo, cheio: bool, mudou: Callback<()>) -> Element {
    let api = use_api();
    let novo = format!("campo-novo-{}-", alvo.codigo());
    let mut rotulo = use_digitado(format!("{novo}rotulo"), String::new);
    let mut tipo = use_digitado(format!("{novo}tipo"), || TipoCampo::Texto);
    let mut ajuda = use_digitado(format!("{novo}ajuda"), String::new);
    let mut obrigatorio = use_digitado(format!("{novo}obrigatorio"), || false);
    let mut sensivel = use_digitado(format!("{novo}sensivel"), || false);
    let mut opcoes = use_digitado(format!("{novo}opcoes"), String::new);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let criar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let pedido = NovoCampo {
            alvo,
            rotulo: rotulo(),
            tipo: tipo(),
            ajuda: ajuda(),
            obrigatorio: obrigatorio(),
            sensivel: sensivel(),
            opcoes: if tipo() == TipoCampo::Opcao {
                opcoes_digitadas(&opcoes())
            } else {
                Vec::new()
            },
        };
        match api
            .gravar::<Value, _>(
                Metodo::Post,
                "/campos",
                &pedido,
                format!("campo-novo-{}-", alvo.codigo()),
            )
            .await
        {
            Ok(_) => mudou.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let do_campo = |campo: &str| {
        e.as_ref()
            .and_then(|e| e.do_campo(campo))
            .map(str::to_string)
    };
    // o erro de uma opcao (`opcoes.2`) aparece debaixo da caixa de opcoes
    let erro_opcoes = e.as_ref().and_then(|e| {
        e.campos
            .iter()
            .find(|c| c.campo == "opcoes" || c.campo.starts_with("opcoes."))
            .map(|c| c.mensagem.clone())
    });
    let geral = e
        .clone()
        .and_then(|e| e.sem_caixa(&["ajuda", "opcoes", "opcoes.*", "rotulo"]));
    rsx! {
        div { class: "cartao", id: "novo-campo",
            h2 { {t("extra.novo")} }
            if cheio {
                p { class: "aviso", id: "campos-cheio", {t("extra.cheio")} }
            }
            label { class: "campo",
                span { {t("extra.rotulo")} }
                input { id: "novo-campo-rotulo", value: "{rotulo}", maxlength: "60", placeholder: pelo_alvo(alvo, "extra.rotulo_dica", "extra.rotulo_dica_negocio"),
                    oninput: move |ev| rotulo.set(ev.value()) }
                if let Some(m) = do_campo("rotulo") { small { class: "erro-campo", "{m}" } }
            }
            label { class: "campo",
                span { {t("extra.tipo")} }
                select { id: "novo-campo-tipo",
                    onchange: move |ev| if let Some(x) = TipoCampo::do_codigo(&ev.value()) { tipo.set(x) },
                    for x in TipoCampo::TODOS.iter().copied() {
                        option { value: x.codigo(), selected: tipo() == x, {nome_do_tipo(x)} }
                    }
                }
                if tipo() == TipoCampo::Numero { small { class: "legenda", {t("extra.numero_nao_e_dinheiro")} } }
            }
            if tipo() == TipoCampo::Opcao {
                label { class: "campo",
                    span { {t("extra.opcoes")} }
                    textarea { id: "novo-campo-opcoes", rows: "4", placeholder: t("extra.opcoes_dica"), value: "{opcoes}",
                        oninput: move |ev| opcoes.set(ev.value()) }
                    if let Some(m) = erro_opcoes { small { class: "erro-campo", "{m}" } }
                }
            }
            label { class: "campo",
                span { {t("extra.ajuda")} }
                input { id: "novo-campo-ajuda", value: "{ajuda}", maxlength: "200", oninput: move |ev| ajuda.set(ev.value()) }
                if let Some(m) = do_campo("ajuda") { small { class: "erro-campo", "{m}" } }
            }
            div { class: "marca-explicada",
                label { class: "marcar",
                    input { r#type: "checkbox", id: "novo-campo-obrigatorio", checked: obrigatorio(), onchange: move |ev| obrigatorio.set(ev.checked()) }
                    span { {t("extra.obrigatorio")} }
                }
                p { class: "legenda", {pelo_alvo(alvo, "extra.obrigatorio_explica", "extra.obrigatorio_explica_negocio")} }
            }
            div { class: "marca-explicada",
                label { class: "marcar",
                    input { r#type: "checkbox", id: "novo-campo-sensivel", checked: sensivel(), onchange: move |ev| sensivel.set(ev.checked()) }
                    span { {t("extra.sensivel")} }
                }
                p { class: "legenda", {t("extra.sensivel_explica")} }
            }
            if let Some(g) = geral { Falha { erro: g } }
            div { class: "acoes fim",
                button { class: "botao cheio", id: "criar-campo", disabled: enviando() || cheio || rotulo().trim().is_empty(),
                    onclick: criar, {t("extra.criar")} }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::campo::OpcaoCampo;

    fn v(tipo: TipoCampo, valor: &str) -> ValorCampo {
        ValorCampo {
            tipo,
            valor: valor.into(),
            opcoes: vec![OpcaoCampo {
                chave: "ouro".into(),
                rotulo: "Ouro".into(),
                ativa: false,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn o_valor_aparece_pelo_tipo() {
        assert_eq!(exibir(&v(TipoCampo::Moeda, "2.800,00")), "R$ 2.800,00");
        assert_eq!(exibir(&v(TipoCampo::Data, "2026-12-10")), "10/12/2026");
        assert_eq!(exibir(&v(TipoCampo::SimNao, "sim")), "Sim");
        assert_eq!(exibir(&v(TipoCampo::SimNao, "nao")), "Não");
        assert_eq!(
            exibir(&v(TipoCampo::Opcao, "ouro")),
            "Ouro",
            "a arquivada mostra o rotulo"
        );
        assert_eq!(exibir(&v(TipoCampo::Opcao, "sumiu")), "sumiu");
        assert_eq!(exibir(&v(TipoCampo::Numero, "1234,5")), "1234,5");
        assert_eq!(
            exibir(&v(TipoCampo::Moeda, "")),
            "",
            "sem valor nao vira R$"
        );
    }

    #[test]
    fn o_evento_mostra_a_chave_legivel_e_o_campo_fixo_fica_para_o_catalogo() {
        assert_eq!(
            nome_no_evento("campo:data_da_compra").as_deref(),
            Some("data da compra")
        );
        assert_eq!(nome_no_evento("nome"), None);
    }

    #[test]
    fn so_o_que_mudou_vai_e_o_oculto_nunca() {
        let c = |chave: &str, valor: &str, oculto: bool| ValorCampo {
            chave: chave.into(),
            valor: valor.into(),
            oculto,
            ..Default::default()
        };
        let gravados = vec![c("a", "1", false), c("b", "", false), c("s", "", true)];
        let agora = vec![c("a", "1", false), c("b", "2", false), c("s", "", true)];
        let m = mudados(&agora, &gravados);
        assert_eq!(
            m.into_iter().collect::<Vec<_>>(),
            [("b".to_string(), "2".to_string())]
        );
        // limpar o que tinha vai vazio
        let agora = vec![c("a", "", false), c("b", "", false), c("s", "", true)];
        let m = mudados(&agora, &gravados);
        assert_eq!(
            m.into_iter().collect::<Vec<_>>(),
            [("a".to_string(), String::new())]
        );
        // o oculto nao vai nem se a tela mudou o texto: o valor de verdade nao chegou
        let agora = vec![c("a", "1", false), c("b", "", false), c("s", "x", true)];
        assert!(mudados(&agora, &gravados).is_empty());
    }

    #[test]
    fn opcoes_uma_por_linha_e_a_ordem_troca_so_dentro_da_lista() {
        assert_eq!(opcoes_digitadas(" Ouro \n\n Prata\r\n"), ["Ouro", "Prata"]);
        assert_eq!(trocar(&[1, 2, 3], 2, true), Some(vec![2, 1, 3]));
        assert_eq!(trocar(&[1, 2, 3], 2, false), Some(vec![1, 3, 2]));
        assert_eq!(trocar(&[1, 2, 3], 1, true), None);
        assert_eq!(trocar(&[1, 2, 3], 3, false), None);
        assert_eq!(trocar(&[1, 2, 3], 9, false), None);
    }

    #[test]
    fn a_alteracao_leva_as_opcoes_so_do_tipo_opcao_e_tira_a_linha_nova_vazia() {
        let c = CampoDef {
            rev: 4,
            ..Default::default()
        };
        let ops = vec![
            OpcaoEditada {
                chave: "ouro".into(),
                rotulo: "Ouro".into(),
                ativa: false,
            },
            OpcaoEditada {
                chave: String::new(),
                rotulo: "  ".into(),
                ativa: true,
            },
            OpcaoEditada {
                chave: String::new(),
                rotulo: "Prata".into(),
                ativa: true,
            },
        ];
        let base = |tipo| AlteraCampo {
            rotulo: "Plano".into(),
            tipo,
            obrigatorio: true,
            ativo: true,
            ..Default::default()
        };
        let a = alteracao(&c, base(TipoCampo::Opcao), &ops);
        assert_eq!(a.rev, 4);
        let rotulos: Vec<&str> = a.opcoes.iter().map(|o| o.rotulo.as_str()).collect();
        assert_eq!(rotulos, ["Ouro", "Prata"]);
        assert!(!a.opcoes[0].ativa);
        let a = alteracao(&c, base(TipoCampo::Texto), &ops);
        assert!(
            a.obrigatorio && a.ativo && a.rotulo == "Plano",
            "a base vai inteira"
        );
        assert!(a.opcoes.is_empty());
    }
}
