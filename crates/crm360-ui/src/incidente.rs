// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Livro de incidentes de seguranca: a lista com o proximo prazo, o registro, os dados do controlador e a pagina do
//! incidente (prazos, pendencias, os passos, os 12 itens do comunicado e a historia).

use crm360_tipos::acesso::Permissao;
use crm360_tipos::erro::ErroCampo;
use crm360_tipos::incidente::{
    Avaliacao, Categoria, Complemento, ComunicadoAnpd, ComunicadoTitulares, ConfigIncidente,
    Criterio, Declaracao, EstadoIncidente, FormularioAnpd, Incidente, Incidentes, Meio, Natureza,
    NovoIncidente, NovoPasso, Passo, PassoGravado, Pendencia, SemComunicacao, TipoPasso,
};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo, ILEGIVEL};
use crate::digitado::{use_digitado, use_revisao, Digitados};
use crate::entrar::Falha;
use crate::formato::{data, data_do_dia};
use crate::textos::t;
use crate::titular::prazo_do_pedido;
use crate::{use_eu, Rota};

/// O nome da pendencia.
pub(crate) fn nome_da_pendencia(p: Pendencia) -> String {
    t(&format!("incidente.pendencia.{}", p.codigo())).to_string()
}

/// O nome do passo.
pub(crate) fn nome_do_passo(p: TipoPasso) -> String {
    t(&format!("incidente.passo.{}", p.codigo())).to_string()
}

fn nome_da_categoria(c: Categoria) -> String {
    t(&format!("incidente.categoria.{}", c.codigo())).to_string()
}

fn nome_do_criterio(c: Criterio) -> String {
    t(&format!("incidente.criterio.{}", c.codigo())).to_string()
}

fn nome_do_meio(m: Meio) -> String {
    t(&format!("incidente.meio.{}", m.codigo())).to_string()
}

fn nome_da_natureza(n: Natureza) -> String {
    t(&format!("incidente.natureza.{}", n.codigo())).to_string()
}

/// A pilula do incidente na lista: o prazo da proxima comunicacao que falta, ou o estado.
fn pilula(
    estado: EstadoIncidente,
    dias: Option<i64>,
    relevante: Option<bool>,
) -> (String, &'static str) {
    match (estado, dias, relevante) {
        (EstadoIncidente::Encerrado, _, _) => (t("incidente.encerrado").to_string(), "p-ina"),
        (_, Some(d), _) => prazo_do_pedido(d),
        (_, None, None) => (t("incidente.avaliar").to_string(), "p-parado"),
        _ => (t("incidente.aberto").to_string(), "p-int"),
    }
}

/// O texto curto do passo, para a historia.
fn resumo_do_passo(p: &Passo) -> String {
    match p {
        Passo::Avaliacao(a) => {
            let chave = if a.afeta_direitos && !a.criterios.is_empty() {
                "incidente.avaliacao_comunica"
            } else {
                "incidente.avaliacao_nao_comunica"
            };
            format!(
                "{} · {}",
                t(chave),
                t("incidente.titulares_n").replace("{n}", &a.titulares.to_string())
            )
        }
        Passo::ComunicadoAnpd(c) => {
            let mut s = data_do_dia(&c.em);
            if !c.protocolo.is_empty() {
                s.push_str(&format!(" · {}", c.protocolo));
            }
            s
        }
        Passo::ComunicadoTitulares(c) => format!(
            "{} · {}",
            data_do_dia(&c.em),
            c.meios
                .iter()
                .map(|m| nome_do_meio(*m))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Passo::DeclaracaoTitulares(d) => data_do_dia(&d.em),
        Passo::ComplementoAnpd(c) => data_do_dia(&c.em),
        Passo::SemComunicacao(s) => s.motivo.clone(),
        Passo::Encerrado => String::new(),
    }
}

// ------------------------------------------------------------------ lista

#[component]
pub(crate) fn Livro() -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_signal(|| 0_u32);
    let digitados = use_context::<Signal<Digitados>>();
    // o que ficou digitado abre o formulario de novo
    let mut abrindo = use_signal(|| {
        let d = digitados.peek();
        ["novo", "controlador"]
            .into_iter()
            .find(|f| d.tem(&format!("incidente-{f}-")))
    });
    // o registro no ar segura o formulario: sair no meio esconderia o incidente gravado, e registrar de novo criaria outro
    let enviando = use_signal(|| false);
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Incidentes>("/incidentes").await
    });
    if !eu.perfil.pode(Permissao::IncidenteGerir) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("incidente.sem_acesso")} }
            }
        };
    }
    let dados = lista.read().clone();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("incidente.titulo")} }
                p { class: "suave", {t("incidente.explica")} }
            }
            div { class: "acoes", "inert": enviando().then_some(""),
                button { class: "botao pequeno", id: "novo-incidente", onclick: move |_| abrindo.set(Some("novo")), {t("incidente.registrar")} }
                button { class: "botao contorno pequeno", id: "abrir-controlador", onclick: move |_| abrindo.set(Some("controlador")), {t("incidente.controlador")} }
                Link { class: "botao contorno pequeno", id: "ir-finalidades-incidentes", to: Rota::Finalidades {}, {t("casca.finalidades")} }
            }
        }
        match abrindo() {
            Some("novo") => rsx! { NovoIncidenteForm { enviando, cancelar: move |_| abrindo.set(None) } },
            Some("controlador") => rsx! { ControladorForm { fechar: move |_| abrindo.set(None) } },
            _ => rsx! {},
        }
        match dados {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(d)) => rsx! {
                div { class: "cartao", style: "margin-top:12px", id: "incidentes", "inert": enviando().then_some(""),
                    if d.itens.is_empty() {
                        p { class: "suave", id: "sem-incidentes", {t("incidente.nenhum")} }
                    }
                    for i in d.itens.iter() {
                        div { class: "item lote", key: "{i.id}", "data-incidente": "{i.id}",
                            div { class: "secao",
                                div { class: "meio",
                                    Link { to: Rota::IncidenteDetalhe { id: i.id }, b { "{i.titulo}" } }
                                    div { class: "legenda",
                                        {t("incidente.conhecido_em_dia").replace("{dia}", &data_do_dia(&i.conhecido_em))}
                                        for p in i.pendencias.iter() {
                                            " · " {nome_da_pendencia(*p)}
                                        }
                                    }
                                }
                                {
                                    let (texto, classe) = if i.ilegivel {
                                        (t("incidente.nao_se_le").to_string(), "p-parado")
                                    } else {
                                        pilula(i.estado, i.dias_restantes, i.relevante)
                                    };
                                    rsx! { span { class: "pilula {classe}", "data-prazo": "{i.id}", "{texto}" } }
                                }
                            }
                        }
                    }
                }
            },
        }
    }
}

#[component]
fn NovoIncidenteForm(enviando: Signal<bool>, cancelar: Callback<()>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut titulo = use_digitado("incidente-novo-titulo", String::new);
    let mut conhecido = use_digitado("incidente-novo-conhecido", String::new);
    let mut ocorrido = use_digitado("incidente-novo-ocorrido", String::new);
    let mut erro = use_signal(|| None::<ErroApi>);
    crate::folha::use_foco_no_erro("form-incidente", erro);
    let mut enviando = enviando;
    let nav = use_navigator();
    let hoje = crate::hoje_no_fuso(eu.fuso_minutos).to_string();
    let confirmar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        if let Err(e) = crate::datas::conferir(&["form-incidente"]).await {
            erro.set(Some(e));
            enviando.set(false);
            return;
        }
        let n = NovoIncidente {
            titulo: titulo(),
            conhecido_em: conhecido(),
            ocorrido_em: ocorrido(),
            chave_pedido: String::new(),
        };
        let gravou = move |_: &Incidente| api.zerar_digitado("incidente-novo-");
        match api.criar_e::<Incidente, _>("/incidentes", &n, gravou).await {
            Ok(i) => {
                nav.push(Rota::IncidenteDetalhe { id: i.id });
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let erro_de = move |campo: &str| {
        erro()
            .as_ref()
            .and_then(|e| e.do_campo(campo).map(str::to_string))
    };
    rsx! {
        div { class: "cartao", id: "form-incidente", "inert": enviando().then_some(""), style: "margin-top:12px",
            h2 { {t("incidente.registrar")} }
            p { class: "legenda", {t("incidente.sem_titular")} }
            label { class: "campo",
                span { {t("incidente.campo.titulo")} }
                input { id: "titulo-incidente", maxlength: "120", value: "{titulo}", oninput: move |ev| titulo.set(ev.value()) }
                if let Some(m) = erro_de("titulo") { span { class: "erro-campo", "{m}" } }
            }
            div { class: "grade g2",
                label { class: "campo",
                    span { {t("incidente.campo.conhecido_em")} }
                    crate::datas::CaixaData { id: "conhecido-incidente", campo: "conhecido_em", max: hoje.clone(), valor: conhecido(),
                        erro: erro_de("conhecido_em"), ao_mudar: move |v| conhecido.set(v) }
                    span { class: "legenda", {t("incidente.conhecido_explica")} }
                }
                label { class: "campo",
                    span { {t("incidente.campo.ocorrido_em")} }
                    crate::datas::CaixaData { id: "ocorrido-incidente", campo: "ocorrido_em", max: hoje.clone(), valor: ocorrido(),
                        erro: erro_de("ocorrido_em"), ao_mudar: move |v| ocorrido.set(v) }
                }
            }
            if let Some(e) = erro().and_then(|e| e.sem_caixa(&["conhecido_em", "ocorrido_em", "titulo"])) { Falha { erro: e } }
            div { class: "acoes",
                button { class: "botao", id: "registrar-incidente", disabled: enviando(), onclick: confirmar, {t("incidente.registrar")} }
                button { class: "botao contorno", onclick: move |_| { api.esquecer_digitado("incidente-novo-"); cancelar.call(()); }, {t("geral.cancelar")} }
            }
        }
    }
}

#[component]
fn ControladorForm(fechar: Callback<()>) -> Element {
    let api = use_api();
    // fora do editor: depois de um conflito ele nasce de novo com o gravado, e a pessoa ainda le o porque
    let (recarga, erro) = (use_signal(|| 0u32), use_signal(|| None::<ErroApi>));
    // a revisao que acabou de ser gravada: o aviso aparece no formulario ja' montado sobre ela
    let salvo = use_signal(|| None::<i64>);
    // a resposta do Salvar ja' e' o gravado: vale sem reler, e a leitura que falhasse depois pareceria falha de gravar
    let gravado = use_signal(|| None::<ConfigIncidente>);
    let atual = use_resource(move || async move {
        recarga();
        api.ler::<ConfigIncidente>("/controlador").await
    });
    let estado = match gravado() {
        Some(c) => Some(Ok(c)),
        None => atual.read().clone(),
    };
    match estado {
        None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
        Some(Err(e)) if e.codigo == ILEGIVEL => rsx! {
            div { class: "cartao", Falha { erro: e } p { class: "legenda", {t("geral.refazer_config")} } }
            ControladorCampos { c: ConfigIncidente::default(), fechar, recarga, erro, salvo, gravado }
        },
        Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
        Some(Ok(c)) => rsx! {
            for c in [c] {
                ControladorCampos { key: "{c.rev}", c, fechar, recarga, erro, salvo, gravado }
            }
        },
    }
}

#[component]
fn ControladorCampos(
    c: ConfigIncidente,
    fechar: Callback<()>,
    recarga: Signal<u32>,
    erro: Signal<Option<ErroApi>>,
    salvo: Signal<Option<i64>>,
    gravado: Signal<Option<ConfigIncidente>>,
) -> Element {
    let api = use_api();
    crate::folha::use_foco_no_erro("form-controlador", erro);
    let chave = use_revisao("incidente-controlador", c.rev);
    let mut controlador = use_digitado(format!("{chave}controlador"), || c.controlador.clone());
    let mut documento = use_digitado(format!("{chave}documento"), || c.documento.clone());
    let mut pequeno = use_digitado(format!("{chave}pequeno"), || c.pequeno_porte);
    let mut encarregado = use_digitado(format!("{chave}encarregado"), || c.encarregado.clone());
    let mut contato = use_digitado(format!("{chave}contato"), || c.contato_encarregado.clone());
    let mut feriados = use_digitado(format!("{chave}feriados"), || c.feriados.join("\n"));
    let (mut recarga, mut erro, mut salvo, mut gravado) = (recarga, erro, salvo, gravado);
    let mut enviando = use_signal(|| false);
    let rev = c.rev;
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        salvo.set(None);
        let n = ConfigIncidente {
            controlador: controlador(),
            documento: documento(),
            pequeno_porte: pequeno(),
            encarregado: encarregado(),
            contato_encarregado: contato(),
            feriados: feriados()
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect(),
            rev,
        };
        match api
            .gravar::<ConfigIncidente, _>(Metodo::Put, "/controlador", &n, "incidente-controlador-")
            .await
        {
            // o que voltou e' o gravado (arrumado): o formulario nasce de novo sobre ele
            Ok(c) => {
                salvo.set(Some(c.rev));
                gravado.set(Some(c));
            }
            Err(e) => {
                if e.status == 409 {
                    gravado.set(None);
                    recarga += 1;
                }
                erro.set(Some(e));
            }
        }
        enviando.set(false);
    };
    let erro_de = move |campo: &str| {
        erro()
            .as_ref()
            .and_then(|e| e.do_campo(campo).map(str::to_string))
    };
    rsx! {
        div { class: "cartao", id: "form-controlador", style: "margin-top:12px",
            h2 { {t("incidente.controlador")} }
            p { class: "legenda", {t("incidente.controlador_explica")} }
            div { class: "grade g2",
                label { class: "campo",
                    span { {t("incidente.campo.controlador")} }
                    input { id: "controlador", value: "{controlador}", oninput: move |ev| controlador.set(ev.value()) }
                }
                label { class: "campo",
                    span { {t("incidente.campo.documento")} }
                    input { id: "controlador-documento", value: "{documento}", oninput: move |ev| documento.set(ev.value()) }
                }
                label { class: "campo",
                    span { {t("incidente.campo.encarregado")} }
                    input { id: "encarregado", value: "{encarregado}", oninput: move |ev| encarregado.set(ev.value()) }
                }
                label { class: "campo",
                    span { {t("incidente.campo.contato_encarregado")} }
                    input { id: "contato-encarregado", value: "{contato}", oninput: move |ev| contato.set(ev.value()) }
                }
            }
            label { class: "marcar",
                input { r#type: "checkbox", id: "pequeno-porte", checked: pequeno(), onchange: move |ev| pequeno.set(ev.checked()) }
                span { {t("incidente.pequeno_porte")} }
            }
            p { class: "legenda", {t("incidente.pequeno_porte_explica")} }
            label { class: "campo",
                span { {t("incidente.campo.feriados")} }
                textarea { id: "feriados", rows: "3", value: "{feriados}", oninput: move |ev| feriados.set(ev.value()) }
                span { class: "legenda", {t("incidente.feriados_explica")} }
                if let Some(m) = erro_de("feriados") { span { class: "erro-campo", "{m}" } }
            }
            if let Some(e) = erro().and_then(|e| e.sem_caixa(&["feriados"])) { Falha { erro: e } }
            if salvo() == Some(rev) { div { class: "aviso ok", role: "status", id: "controlador-salvo", {t("incidente.controlador_salvo")} } }
            div { class: "acoes",
                button { class: "botao", id: "salvar-controlador", disabled: enviando(), onclick: salvar, {t("incidente.salvar")} }
                button { class: "botao contorno", onclick: move |_| { api.esquecer_digitado("incidente-controlador-"); fechar.call(()); }, {t("geral.fechar")} }
            }
        }
    }
}

// ------------------------------------------------------------------ o incidente

#[component]
pub(crate) fn IncidenteDetalhe(id: i64) -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut recarga = use_signal(|| 0_u32);
    let dados = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Incidente>(&format!("/incidentes/{id}")).await
    });
    if !eu.perfil.pode(Permissao::IncidenteGerir) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("incidente.sem_acesso")} }
            }
        };
    }
    let estado = dados.read().clone();
    match estado {
        None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
        Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
        Some(Ok(i)) => rsx! {
            Detalhe { key: "{i.id}-{i.rev}", i, gravado: move |_| recarga += 1 }
        },
    }
}

/// Os passos que cabem agora.
fn possiveis(i: &Incidente) -> Vec<TipoPasso> {
    let mut v = Vec::new();
    if i.estado == EstadoIncidente::Encerrado {
        if i.comunicado_anpd.is_some() {
            v.push(TipoPasso::ComplementoAnpd);
        }
        return v;
    }
    v.push(TipoPasso::Avaliacao);
    if i.comunicado_anpd.is_none() {
        v.push(TipoPasso::ComunicadoAnpd);
    }
    if i.comunicado_titulares.is_none() {
        v.push(TipoPasso::ComunicadoTitulares);
    } else if i.declaracao.is_none() {
        v.push(TipoPasso::DeclaracaoTitulares);
    }
    if i.comunicado_anpd.is_some() {
        v.push(TipoPasso::ComplementoAnpd);
    }
    if i.relevante == Some(false) && i.comunicado_anpd.is_none() && i.sem_comunicacao.is_none() {
        v.push(TipoPasso::SemComunicacao);
    }
    if i.pendencias == [Pendencia::Encerrar] {
        v.push(TipoPasso::Encerrado);
    }
    v
}

/// O prazo numa linha: feito (com o dia), ou ate' quando.
/// `exigido = false`: a avaliacao diz que nao precisa (ou o incidente ja' foi encerrado sem ele). Vencido em vermelho.
fn linha_de_prazo(
    rotulo: &str,
    prazo: &str,
    feito: Option<&str>,
    hoje: &str,
    exigido: bool,
) -> (String, String, &'static str) {
    let texto = match feito {
        Some(em) => {
            return (
                rotulo.to_string(),
                t("incidente.feito_em").replace("{dia}", &data_do_dia(em)),
                "p-cli",
            )
        }
        None if !exigido => {
            return (
                rotulo.to_string(),
                t("incidente.nao_precisa").to_string(),
                "p-ina",
            )
        }
        None if prazo < hoje => (t("incidente.venceu_em"), "p-perdido"),
        None => (t("incidente.ate"), "p-parado"),
    };
    (
        rotulo.to_string(),
        texto.0.replace("{dia}", &data_do_dia(prazo)),
        texto.1,
    )
}

#[component]
fn Detalhe(i: Incidente, gravado: Callback<()>) -> Element {
    let eu = use_eu();
    let digitados = use_context::<Signal<Digitados>>();
    // o passo que ficou digitado abre de novo
    let mut abrindo = use_signal(|| {
        let d = digitados.peek();
        possiveis(&i)
            .into_iter()
            .find(|p| d.tem(&chave_do_passo(i.id, *p)))
    });
    let (rotulo_estado, classe_estado) = match i.estado {
        EstadoIncidente::Encerrado => (t("incidente.encerrado"), "p-ina"),
        EstadoIncidente::Aberto => (t("incidente.aberto"), "p-int"),
    };
    let relevancia = match i.relevante {
        None => t("incidente.nao_avaliado"),
        Some(true) => t("incidente.avaliacao_comunica"),
        Some(false) => t("incidente.avaliacao_nao_comunica"),
    };
    let comunicar = i.relevante == Some(true);
    let hoje = crate::hoje_no_fuso(eu.fuso_minutos).to_string();
    // sem avaliacao o prazo ja' corre; encerrado, o que nao foi feito nao e' mais exigido
    let aberto = i.estado == EstadoIncidente::Aberto;
    let exigido = aberto && i.relevante != Some(false);
    let mut prazos = vec![
        linha_de_prazo(
            t("incidente.prazo_anpd"),
            &i.prazos.anpd,
            i.comunicado_anpd.as_ref().map(|c| c.em.as_str()),
            &hoje,
            exigido,
        ),
        linha_de_prazo(
            t("incidente.prazo_titulares"),
            &i.prazos.titulares,
            i.comunicado_titulares.as_ref().map(|c| c.em.as_str()),
            &hoje,
            exigido,
        ),
    ];
    if i.comunicado_titulares.is_some() || comunicar {
        prazos.push(linha_de_prazo(
            t("incidente.prazo_declaracao"),
            &i.prazos.declaracao,
            i.declaracao.as_ref().map(|d| d.em.as_str()),
            &hoje,
            aberto,
        ));
    }
    if let Some(c) = &i.prazos.complemento {
        // o complemento e' opcional: nunca "vencido", so' ate' quando cabe
        prazos.push(linha_de_prazo(
            t("incidente.prazo_complemento"),
            c,
            i.complementos.last().map(|c| c.em.as_str()),
            "",
            true,
        ));
    }
    let possiveis = possiveis(&i);
    let i2 = i.clone();
    rsx! {
        div { class: "cabeca quebra",
            div {
                Link { class: "legenda", id: "voltar-incidentes", to: Rota::Livro {}, {t("incidente.voltar")} }
                h1 { id: "titulo-do-incidente", "{i.titulo}" }
                p { class: "suave",
                    {t("incidente.conhecido_em_dia").replace("{dia}", &data_do_dia(&i.conhecido_em))}
                    if !i.ocorrido_em.is_empty() {
                        " · " {t("incidente.ocorrido_em_dia").replace("{dia}", &data_do_dia(&i.ocorrido_em))}
                    }
                    " · " {t("incidente.registrado").replace("{dia}", &data(&i.registrado_em, eu.fuso_minutos))}
                    if !i.registrado_por.is_empty() { " · {i.registrado_por}" }
                }
            }
            span { class: "pilula {classe_estado}", id: "estado-incidente", "{rotulo_estado}" }
        }
        div { class: "grade g2",
            div { class: "cartao", id: "relevancia",
                div { class: "legenda", {t("incidente.comunicar")} }
                b { "{relevancia}" }
                p { class: "legenda",
                    {t("incidente.guardar_ate").replace("{dia}", &data_do_dia(&i.guardar_ate))}
                    if i.pequeno_porte { " · " {t("incidente.em_dobro")} }
                }
                if !i.pendencias.is_empty() {
                    ul { id: "pendencias",
                        for p in i.pendencias.iter() {
                            li { "data-pendencia": p.codigo(), {nome_da_pendencia(*p)} }
                        }
                    }
                }
            }
            div { class: "cartao", id: "prazos",
                div { class: "legenda", {t("incidente.prazos").replace("{n}", &i.prazos.dias_uteis.to_string())} }
                for (rotulo, quando, classe) in prazos {
                    div { class: "secao", key: "{rotulo}",
                        span { "{rotulo}" }
                        span { class: "pilula {classe}", "{quando}" }
                    }
                }
            }
        }
        if !possiveis.is_empty() {
            div { class: "acoes", style: "margin-top:12px", id: "passos-possiveis",
                for p in possiveis.iter().copied() {
                    button {
                        class: if abrindo() == Some(p) { "botao pequeno" } else { "botao pequeno contorno" },
                        "data-passo": p.codigo(),
                        onclick: move |_| abrindo.set(Some(p)),
                        {nome_do_passo(p)}
                    }
                }
            }
        }
        if let Some(tipo) = abrindo() {
            PassoForm { key: "{tipo.codigo()}", i: i2, tipo, gravado, cancelar: move |_| abrindo.set(None) }
        }
        FormularioCartao { id: i.id, rev: i.rev }
        div { class: "cartao", style: "margin-top:12px", id: "historia",
            h2 { {t("incidente.historia")} }
            if i.passos.is_empty() {
                p { class: "suave", {t("incidente.sem_passos")} }
            }
            for p in i.passos.iter().rev() {
                Historia { key: "{p.id}", p: p.clone() }
            }
        }
    }
}

#[component]
fn Historia(p: PassoGravado) -> Element {
    let eu = use_eu();
    let mut aberto = use_signal(|| false);
    let resumo = resumo_do_passo(&p.passo);
    rsx! {
        div { class: "item", "data-historia": "{p.id}",
            div { class: "secao",
                div { class: "meio",
                    b { {nome_do_passo(p.passo.tipo())} }
                    div { class: "legenda",
                        {data(&p.em, eu.fuso_minutos)}
                        if !p.por.is_empty() { " · {p.por}" }
                        if !resumo.is_empty() { " · {resumo}" }
                    }
                }
                if !matches!(p.passo, Passo::Encerrado) {
                    button { class: "botao pequeno contorno", onclick: move |_| aberto.toggle(), {if aberto() { t("geral.fechar") } else { t("incidente.ver") }} }
                }
            }
            if aberto() {
                DadosDoPasso { p: p.passo.clone() }
            }
        }
    }
}

#[component]
fn DadosDoPasso(p: Passo) -> Element {
    let linhas: Vec<(String, String)> = match &p {
        Passo::Avaliacao(a) => vec![
            (
                t("incidente.campo.circunstancias").into(),
                a.circunstancias.clone(),
            ),
            (t("incidente.campo.causa").into(), a.causa.clone()),
            (
                t("incidente.campo.natureza").into(),
                nome_da_natureza(a.natureza),
            ),
            (
                t("incidente.campo.categorias").into(),
                a.categorias
                    .iter()
                    .map(|c| nome_da_categoria(*c))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            (
                t("incidente.campo.titulares").into(),
                t("incidente.titulares_detalhe")
                    .replace("{n}", &a.titulares.to_string())
                    .replace("{c}", &a.criancas.to_string())
                    .replace("{a}", &a.adolescentes.to_string())
                    .replace("{i}", &a.idosos.to_string()),
            ),
            (
                t("incidente.campo.total_tratados").into(),
                a.total_tratados.to_string(),
            ),
            (
                t("incidente.campo.medidas_antes").into(),
                a.medidas_antes.clone(),
            ),
            (
                t("incidente.campo.medidas_depois").into(),
                a.medidas_depois.clone(),
            ),
            (t("incidente.campo.riscos").into(), a.riscos.clone()),
            (t("incidente.campo.operador").into(), a.operador.clone()),
            (
                t("incidente.campo.afeta_direitos").into(),
                if a.afeta_direitos {
                    t("incidente.sim")
                } else {
                    t("incidente.nao")
                }
                .into(),
            ),
            (
                t("incidente.campo.criterios").into(),
                a.criterios
                    .iter()
                    .map(|c| nome_do_criterio(*c))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        ],
        Passo::ComunicadoAnpd(c) => vec![
            (t("incidente.campo.em").into(), data_do_dia(&c.em)),
            (t("incidente.campo.protocolo").into(), c.protocolo.clone()),
            (t("incidente.campo.conteudo").into(), c.conteudo.clone()),
            (
                t("incidente.campo.motivo_demora").into(),
                c.motivo_demora.clone(),
            ),
        ],
        Passo::ComunicadoTitulares(c) => vec![
            (t("incidente.campo.em").into(), data_do_dia(&c.em)),
            (
                t("incidente.campo.meios").into(),
                c.meios
                    .iter()
                    .map(|m| nome_do_meio(*m))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            (
                t("incidente.campo.individual").into(),
                if c.individual {
                    t("incidente.sim")
                } else {
                    t("incidente.nao")
                }
                .into(),
            ),
            (t("incidente.campo.conteudo").into(), c.conteudo.clone()),
            (
                t("incidente.campo.motivo_demora").into(),
                c.motivo_demora.clone(),
            ),
        ],
        Passo::DeclaracaoTitulares(d) => vec![(t("incidente.campo.em").into(), data_do_dia(&d.em))],
        Passo::ComplementoAnpd(c) => vec![
            (t("incidente.campo.em").into(), data_do_dia(&c.em)),
            (t("incidente.campo.conteudo").into(), c.conteudo.clone()),
        ],
        Passo::SemComunicacao(s) => vec![(t("incidente.campo.motivo").into(), s.motivo.clone())],
        Passo::Encerrado => vec![],
    };
    rsx! {
        div { class: "dados-passo",
            for (rotulo, valor) in linhas.into_iter().filter(|(_, v)| !v.is_empty()) {
                div { class: "campo-lido",
                    div { class: "legenda", "{rotulo}" }
                    div { style: "white-space:pre-wrap", "{valor}" }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ formulario da ANPD

#[component]
fn FormularioCartao(id: i64, rev: i64) -> Element {
    let api = use_api();
    let mut aberto = use_signal(|| false);
    let dados = use_resource(move || async move {
        if !aberto() {
            return Ok(None);
        }
        let _ = rev;
        api.ler::<FormularioAnpd>(&format!("/incidentes/{id}/formulario"))
            .await
            .map(Some)
    });
    let estado = dados.read().clone();
    rsx! {
        div { class: "cartao", style: "margin-top:12px", id: "formulario-anpd",
            div { class: "secao",
                h2 { {t("incidente.formulario_titulo")} }
                button { class: "botao pequeno contorno", id: "abrir-formulario", onclick: move |_| aberto.toggle(),
                    {if aberto() { t("geral.fechar") } else { t("incidente.ver") }}
                }
            }
            p { class: "legenda", {t("incidente.formulario_explica")} }
            if aberto() {
                match estado {
                    None | Some(Ok(None)) => rsx! { p { class: "suave", {t("geral.carregando")} } },
                    Some(Err(e)) => rsx! { Falha { erro: e } },
                    Some(Ok(Some(f))) => rsx! {
                        if f.completo {
                            div { class: "aviso ok", role: "status", id: "formulario-completo", {t("incidente.formulario_completo")} }
                        } else {
                            div { class: "aviso", role: "status", id: "formulario-falta", {t("incidente.formulario_falta")} }
                        }
                        div { class: "dados-passo",
                            for item in f.itens.iter() {
                                div { class: "campo-lido", key: "{item.inciso}", "data-inciso": "{item.inciso}", "data-falta": if item.falta { "sim" } else { "nao" },
                                    div { class: "legenda", "{item.inciso} · {item.rotulo}" }
                                    div { style: "white-space:pre-wrap", class: if item.falta { "t-perigo" } else { "" },
                                        if item.falta && item.valor.is_empty() { {t("incidente.falta")} } else { "{item.valor}" }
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

// ------------------------------------------------------------------ passos

/// O numero digitado (vazio = 0, "ninguem"); `None` = nao e' um numero de pessoas, e o livro nao guarda 0 no lugar.
fn numero(s: &str) -> Option<i64> {
    match s.trim() {
        "" => Some(0),
        s => s.parse().ok().filter(|n| *n >= 0),
    }
}

/// Os numeros da avaliacao, ou o campo de cada um que nao se le. As caixas sao de texto: a de numero entrega vazio
/// quando o digitado nao vale ("1.200,5"), e vazio aqui e' "ninguem".
fn numeros<const N: usize>(campos: [(&str, String); N]) -> Result<[i64; N], Box<ErroApi>> {
    let errados: Vec<ErroCampo> = campos
        .iter()
        .filter(|(_, v)| numero(v).is_none())
        .map(|(c, _)| ErroCampo {
            campo: (*c).into(),
            codigo: "incidente.numero_invalido".into(),
            mensagem: t("incidente.numero_invalido").into(),
        })
        .collect();
    if errados.is_empty() {
        // CALADO-OK: nenhum vira 0 aqui, os que nao se leem ja' sairam como erro no campo
        Ok(campos.map(|(_, v)| numero(&v).unwrap_or_default()))
    } else {
        Err(Box::new(ErroApi {
            campos: errados,
            ..Default::default()
        }))
    }
}

fn alternar<T: PartialEq + Copy>(v: &mut Vec<T>, x: T, ligado: bool) {
    v.retain(|y| *y != x);
    if ligado {
        v.push(x);
    }
}

/// O comeco das chaves do que se digita num passo do incidente.
fn chave_do_passo(id: i64, tipo: TipoPasso) -> String {
    format!("incidente-{id}-{}-", tipo.codigo())
}

#[component]
fn PassoForm(
    i: Incidente,
    tipo: TipoPasso,
    gravado: Callback<()>,
    cancelar: Callback<()>,
) -> Element {
    let api = use_api();
    let eu = use_eu();
    let hoje = crate::hoje_no_fuso(eu.fuso_minutos).to_string();
    let base = i.avaliacao.clone().unwrap_or_default();
    let passo = chave_do_passo(i.id, tipo);
    // a avaliacao edita a gravada: o digitado e' daquela revisao; os outros passos comecam em branco
    let da_rev = use_revisao(&format!("{passo}avaliacao"), i.rev);
    // avaliacao
    let mut circunstancias = use_digitado(format!("{da_rev}circunstancias"), || {
        base.circunstancias.clone()
    });
    let mut causa = use_digitado(format!("{da_rev}causa"), || base.causa.clone());
    let mut natureza = use_digitado(format!("{da_rev}natureza"), || base.natureza);
    let mut categorias = use_digitado(format!("{da_rev}categorias"), || base.categorias.clone());
    let mut titulares = use_digitado(format!("{da_rev}titulares"), || {
        if i.avaliacao.is_some() {
            base.titulares.to_string()
        } else {
            String::new()
        }
    });
    let mut criancas = use_digitado(format!("{da_rev}criancas"), || base.criancas.to_string());
    let mut adolescentes = use_digitado(format!("{da_rev}adolescentes"), || {
        base.adolescentes.to_string()
    });
    let mut idosos = use_digitado(format!("{da_rev}idosos"), || base.idosos.to_string());
    let mut total = use_digitado(format!("{da_rev}total"), || base.total_tratados.to_string());
    let mut medidas_antes = use_digitado(format!("{da_rev}medidas_antes"), || {
        base.medidas_antes.clone()
    });
    let mut medidas_depois = use_digitado(format!("{da_rev}medidas_depois"), || {
        base.medidas_depois.clone()
    });
    let mut riscos = use_digitado(format!("{da_rev}riscos"), || base.riscos.clone());
    let mut operador = use_digitado(format!("{da_rev}operador"), || base.operador.clone());
    let mut afeta = use_digitado(format!("{da_rev}afeta"), || base.afeta_direitos);
    let mut criterios = use_digitado(format!("{da_rev}criterios"), || base.criterios.clone());
    // comunicados
    let mut em = use_digitado(format!("{passo}em"), || hoje.clone());
    let mut protocolo = use_digitado(format!("{passo}protocolo"), String::new);
    let mut conteudo = use_digitado(format!("{passo}conteudo"), String::new);
    let mut motivo = use_digitado(format!("{passo}motivo"), String::new);
    let mut meios = use_digitado(format!("{passo}meios"), Vec::<Meio>::new);
    let mut individual = use_digitado(format!("{passo}individual"), || true);
    let mut erro = use_signal(|| None::<ErroApi>);
    crate::folha::use_foco_no_erro("form-passo", erro);
    let mut enviando = use_signal(|| false);
    let (id, rev) = (i.id, i.rev);
    let montar = move || -> Result<Passo, Box<ErroApi>> {
        Ok(match tipo {
            TipoPasso::Avaliacao => {
                let [n_titulares, n_criancas, n_adolescentes, n_idosos, n_total] = numeros([
                    ("titulares", titulares()),
                    ("criancas", criancas()),
                    ("adolescentes", adolescentes()),
                    ("idosos", idosos()),
                    ("total_tratados", total()),
                ])?;
                Passo::Avaliacao(Avaliacao {
                    circunstancias: circunstancias(),
                    causa: causa(),
                    natureza: natureza(),
                    categorias: categorias(),
                    titulares: n_titulares,
                    criancas: n_criancas,
                    adolescentes: n_adolescentes,
                    idosos: n_idosos,
                    total_tratados: n_total,
                    medidas_antes: medidas_antes(),
                    medidas_depois: medidas_depois(),
                    riscos: riscos(),
                    operador: operador(),
                    afeta_direitos: afeta(),
                    criterios: criterios(),
                })
            }
            TipoPasso::ComunicadoAnpd => Passo::ComunicadoAnpd(ComunicadoAnpd {
                em: em(),
                protocolo: protocolo(),
                conteudo: conteudo(),
                motivo_demora: motivo(),
            }),
            TipoPasso::ComunicadoTitulares => Passo::ComunicadoTitulares(ComunicadoTitulares {
                em: em(),
                meios: meios(),
                individual: individual(),
                conteudo: conteudo(),
                motivo_demora: motivo(),
            }),
            TipoPasso::DeclaracaoTitulares => Passo::DeclaracaoTitulares(Declaracao { em: em() }),
            TipoPasso::ComplementoAnpd => Passo::ComplementoAnpd(Complemento {
                em: em(),
                conteudo: conteudo(),
            }),
            TipoPasso::SemComunicacao => Passo::SemComunicacao(SemComunicacao { motivo: motivo() }),
            TipoPasso::Encerrado => Passo::Encerrado,
        })
    };
    let confirmar = move |_| async move {
        if enviando() {
            return;
        }
        let passo = match montar() {
            Ok(p) => p,
            Err(e) => {
                erro.set(Some(*e));
                return;
            }
        };
        enviando.set(true);
        erro.set(None);
        if let Err(e) = crate::datas::conferir(&["form-passo"]).await {
            erro.set(Some(e));
            enviando.set(false);
            return;
        }
        let n = NovoPasso { rev, passo };
        match api
            .gravar::<Incidente, _>(
                Metodo::Post,
                &format!("/incidentes/{id}/passos"),
                &n,
                chave_do_passo(id, tipo),
            )
            .await
        {
            Ok(_) => gravado.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let erro_de = move |campo: &str| {
        erro()
            .as_ref()
            .and_then(|e| e.do_campo(campo).map(str::to_string))
    };
    let prazo = match tipo {
        TipoPasso::ComunicadoAnpd => Some(i.prazos.anpd.clone()),
        TipoPasso::ComunicadoTitulares => Some(i.prazos.titulares.clone()),
        TipoPasso::DeclaracaoTitulares => Some(i.prazos.declaracao.clone()),
        TipoPasso::ComplementoAnpd => i.prazos.complemento.clone(),
        _ => None,
    };
    let atrasado = prazo.as_deref().is_some_and(|p| em().as_str() > p);
    let com_data = matches!(
        tipo,
        TipoPasso::ComunicadoAnpd
            | TipoPasso::ComunicadoTitulares
            | TipoPasso::DeclaracaoTitulares
            | TipoPasso::ComplementoAnpd
    );
    let com_conteudo = matches!(
        tipo,
        TipoPasso::ComunicadoAnpd | TipoPasso::ComunicadoTitulares | TipoPasso::ComplementoAnpd
    );
    let com_demora = matches!(
        tipo,
        TipoPasso::ComunicadoAnpd | TipoPasso::ComunicadoTitulares
    );
    rsx! {
        div { class: "cartao", id: "form-passo", "data-tipo": tipo.codigo(), style: "margin-top:12px",
            h2 { {nome_do_passo(tipo)} }
            p { class: "legenda", {t(&format!("incidente.explica.{}", tipo.codigo()))} }
            if tipo == TipoPasso::Avaliacao {
                p { class: "legenda", {t("incidente.sem_titular")} }
                label { class: "campo",
                    span { {t("incidente.campo.circunstancias")} }
                    textarea { id: "circunstancias", rows: "3", value: "{circunstancias}", oninput: move |ev| circunstancias.set(ev.value()) }
                    if let Some(m) = erro_de("circunstancias") { span { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("incidente.campo.causa")} }
                    textarea { id: "causa", rows: "2", value: "{causa}", oninput: move |ev| causa.set(ev.value()) }
                }
                label { class: "campo",
                    span { {t("incidente.campo.natureza")} }
                    select {
                        id: "natureza",
                        onchange: move |ev| {
                            if let Some(n) = Natureza::do_codigo(&ev.value()) {
                                natureza.set(n);
                            }
                        },
                        for n in Natureza::TODOS.iter().copied() {
                            option { value: n.codigo(), selected: natureza() == n, {nome_da_natureza(n)} }
                        }
                    }
                }
                div { class: "campo", id: "categorias",
                    span { {t("incidente.campo.categorias")} }
                    for c in Categoria::TODOS.iter().copied() {
                        label { class: "marcar",
                            input {
                                r#type: "checkbox",
                                "data-categoria": c.codigo(),
                                checked: categorias().contains(&c),
                                onchange: move |ev| alternar(&mut categorias.write(), c, ev.checked()),
                            }
                            span { {nome_da_categoria(c)} }
                        }
                    }
                    if let Some(m) = erro_de("categorias") { span { class: "erro-campo", "{m}" } }
                }
                div { class: "grade g2",
                    label { class: "campo",
                        span { {t("incidente.campo.titulares")} }
                        input { r#type: "text", inputmode: "numeric", id: "titulares", value: "{titulares}", oninput: move |ev| titulares.set(ev.value()) }
                        if let Some(m) = erro_de("titulares") { span { class: "erro-campo", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("incidente.campo.total_tratados")} }
                        input { r#type: "text", inputmode: "numeric", id: "total-tratados", value: "{total}", oninput: move |ev| total.set(ev.value()) }
                        if let Some(m) = erro_de("total_tratados") { span { class: "erro-campo", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("incidente.campo.criancas")} }
                        input { r#type: "text", inputmode: "numeric", id: "criancas", value: "{criancas}", oninput: move |ev| criancas.set(ev.value()) }
                        if let Some(m) = erro_de("criancas") { span { class: "erro-campo", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("incidente.campo.adolescentes")} }
                        input { r#type: "text", inputmode: "numeric", id: "adolescentes", value: "{adolescentes}", oninput: move |ev| adolescentes.set(ev.value()) }
                        if let Some(m) = erro_de("adolescentes") { span { class: "erro-campo", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("incidente.campo.idosos")} }
                        input { r#type: "text", inputmode: "numeric", id: "idosos", value: "{idosos}", oninput: move |ev| idosos.set(ev.value()) }
                        if let Some(m) = erro_de("idosos") { span { class: "erro-campo", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("incidente.campo.operador")} }
                        input { id: "operador", value: "{operador}", oninput: move |ev| operador.set(ev.value()) }
                    }
                }
                label { class: "campo",
                    span { {t("incidente.campo.medidas_antes")} }
                    textarea { id: "medidas-antes", rows: "2", value: "{medidas_antes}", oninput: move |ev| medidas_antes.set(ev.value()) }
                }
                label { class: "campo",
                    span { {t("incidente.campo.medidas_depois")} }
                    textarea { id: "medidas-depois", rows: "2", value: "{medidas_depois}", oninput: move |ev| medidas_depois.set(ev.value()) }
                }
                label { class: "campo",
                    span { {t("incidente.campo.riscos")} }
                    textarea { id: "riscos", rows: "2", value: "{riscos}", oninput: move |ev| riscos.set(ev.value()) }
                    if let Some(m) = erro_de("riscos") { span { class: "erro-campo", "{m}" } }
                }
                label { class: "marcar",
                    input { r#type: "checkbox", id: "afeta-direitos", checked: afeta(), onchange: move |ev| afeta.set(ev.checked()) }
                    span { {t("incidente.campo.afeta_direitos")} }
                }
                p { class: "legenda", {t("incidente.afeta_explica")} }
                div { class: "campo", id: "criterios",
                    span { {t("incidente.campo.criterios")} }
                    for c in Criterio::TODOS.iter().copied() {
                        label { class: "marcar",
                            input {
                                r#type: "checkbox",
                                "data-criterio": c.codigo(),
                                checked: criterios().contains(&c),
                                onchange: move |ev| alternar(&mut criterios.write(), c, ev.checked()),
                            }
                            span { {nome_do_criterio(c)} }
                        }
                    }
                }
                p { class: "legenda", id: "previa-relevancia",
                    if afeta() && !criterios().is_empty() { {t("incidente.avaliacao_comunica")} } else { {t("incidente.avaliacao_nao_comunica")} }
                }
            }
            if com_data {
                label { class: "campo",
                    span { {t("incidente.campo.em")} }
                    crate::datas::CaixaData { id: "em-passo", campo: "em", max: hoje.clone(), valor: em(),
                        erro: erro_de("em"), ao_mudar: move |v| em.set(v) }
                    if let Some(p) = prazo.as_deref() {
                        span { class: if atrasado { "legenda t-perigo" } else { "legenda" }, id: "prazo-passo",
                            {t("incidente.ate").replace("{dia}", &data_do_dia(p))}
                        }
                    }
                }
            }
            if tipo == TipoPasso::ComunicadoAnpd {
                label { class: "campo",
                    span { {t("incidente.campo.protocolo")} }
                    input { id: "protocolo", value: "{protocolo}", oninput: move |ev| protocolo.set(ev.value()) }
                }
            }
            if tipo == TipoPasso::ComunicadoTitulares {
                div { class: "campo", id: "meios",
                    span { {t("incidente.campo.meios")} }
                    for m in Meio::TODOS.iter().copied() {
                        label { class: "marcar",
                            input {
                                r#type: "checkbox",
                                "data-meio": m.codigo(),
                                checked: meios().contains(&m),
                                onchange: move |ev| alternar(&mut meios.write(), m, ev.checked()),
                            }
                            span { {nome_do_meio(m)} }
                        }
                    }
                    if let Some(m) = erro_de("meios") { span { class: "erro-campo", "{m}" } }
                }
                label { class: "marcar",
                    input { r#type: "checkbox", id: "individual", checked: individual(), onchange: move |ev| individual.set(ev.checked()) }
                    span { {t("incidente.campo.individual")} }
                }
                p { class: "legenda", {t("incidente.individual_explica")} }
            }
            if com_conteudo {
                label { class: "campo",
                    span { {t("incidente.campo.conteudo")} }
                    textarea { id: "conteudo", rows: "4", value: "{conteudo}", oninput: move |ev| conteudo.set(ev.value()) }
                    if let Some(m) = erro_de("conteudo") { span { class: "erro-campo", "{m}" } }
                }
            }
            if com_demora && (atrasado || erro_de("motivo_demora").is_some()) {
                label { class: "campo",
                    span { {t("incidente.campo.motivo_demora")} }
                    textarea { id: "motivo-demora", rows: "2", value: "{motivo}", oninput: move |ev| motivo.set(ev.value()) }
                    if let Some(m) = erro_de("motivo_demora") { span { class: "erro-campo", "{m}" } }
                }
            }
            if tipo == TipoPasso::SemComunicacao {
                label { class: "campo",
                    span { {t("incidente.campo.motivo")} }
                    textarea { id: "motivo", rows: "3", value: "{motivo}", oninput: move |ev| motivo.set(ev.value()) }
                    if let Some(m) = erro_de("motivo") { span { class: "erro-campo", "{m}" } }
                }
            }
            if let Some(e) = erro().and_then(|e| e.sem_caixa(&["adolescentes", "categorias", "circunstancias", "conteudo", "criancas", "em", "idosos", "meios", "motivo", "motivo_demora", "riscos", "titulares", "total_tratados"])) { Falha { erro: e } }
            div { class: "acoes",
                button { class: "botao", id: "gravar-passo", disabled: enviando(), onclick: confirmar, {t("incidente.gravar")} }
                button { class: "botao contorno", onclick: move |_| { api.esquecer_digitado(&chave_do_passo(id, tipo)); cancelar.call(()); }, {t("geral.cancelar")} }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn incidente() -> Incidente {
        Incidente {
            id: 1,
            titulo: "x".into(),
            conhecido_em: "2026-11-19".into(),
            ocorrido_em: String::new(),
            pequeno_porte: false,
            registrado_em: "2026-11-28T10:00:00Z".into(),
            registrado_por: String::new(),
            guardar_ate: "2031-11-28".into(),
            estado: EstadoIncidente::Aberto,
            relevante: None,
            avaliacao: None,
            comunicado_anpd: None,
            comunicado_titulares: None,
            declaracao: None,
            complementos: vec![],
            sem_comunicacao: None,
            encerrado_em: None,
            prazos: Default::default(),
            pendencias: vec![Pendencia::Avaliar],
            passos: vec![],
            rev: 0,
        }
    }

    #[test]
    fn numero_que_nao_se_le_aponta_o_campo_e_nao_vira_zero() {
        let ok = numeros([("titulares", " 40 ".into()), ("criancas", String::new())]);
        assert_eq!(ok.unwrap(), [40, 0]);
        let e = numeros([
            ("titulares", "1.200".into()),
            ("criancas", "3".into()),
            ("idosos", "-1".into()),
        ])
        .unwrap_err();
        assert!(e.do_campo("titulares").is_some() && e.do_campo("idosos").is_some());
        assert!(e.do_campo("criancas").is_none());
    }

    #[test]
    fn a_caixa_de_quantas_pessoas_entrega_o_que_foi_digitado() {
        let caixa_de_numero = concat!("r#type: ", "\"number\"");
        assert!(!include_str!("incidente.rs").contains(caixa_de_numero));
    }

    #[test]
    fn passos_que_cabem_seguem_o_estado() {
        let mut i = incidente();
        assert_eq!(
            possiveis(&i),
            [
                TipoPasso::Avaliacao,
                TipoPasso::ComunicadoAnpd,
                TipoPasso::ComunicadoTitulares
            ]
        );
        i.relevante = Some(false);
        i.pendencias = vec![Pendencia::Justificar];
        assert!(possiveis(&i).contains(&TipoPasso::SemComunicacao));
        i.comunicado_anpd = Some(ComunicadoAnpd::default());
        i.comunicado_titulares = Some(ComunicadoTitulares::default());
        let v = possiveis(&i);
        assert!(
            v.contains(&TipoPasso::DeclaracaoTitulares) && v.contains(&TipoPasso::ComplementoAnpd)
        );
        assert!(!v.contains(&TipoPasso::SemComunicacao));
        i.pendencias = vec![Pendencia::Encerrar];
        assert!(possiveis(&i).contains(&TipoPasso::Encerrado));
        i.estado = EstadoIncidente::Encerrado;
        assert_eq!(possiveis(&i), [TipoPasso::ComplementoAnpd]);
    }

    #[test]
    fn prazo_vencido_em_vermelho_feito_em_verde_e_nao_exigido_neutro() {
        let l = |feito, exigido| linha_de_prazo("ANPD", "2026-11-24", feito, "2026-11-28", exigido);
        assert_eq!(l(None, true).2, "p-perdido");
        assert!(l(None, true).1.contains("24/11/2026"));
        assert_eq!(l(Some("2026-11-23"), true).2, "p-cli");
        assert_eq!(l(None, false).2, "p-ina");
        assert_eq!(
            linha_de_prazo("ANPD", "2026-11-28", None, "2026-11-28", true).2,
            "p-parado"
        );
        // o complemento nao tem hoje: nunca vence
        assert_eq!(
            linha_de_prazo("C", "2026-11-01", None, "", true).2,
            "p-parado"
        );
    }

    #[test]
    fn pilula_do_incidente() {
        assert_eq!(
            pilula(EstadoIncidente::Encerrado, Some(-2), Some(true)).1,
            "p-ina"
        );
        assert_eq!(
            pilula(EstadoIncidente::Aberto, Some(-2), Some(true)).1,
            "p-perdido"
        );
        assert_eq!(
            pilula(EstadoIncidente::Aberto, None, None).0,
            t("incidente.avaliar")
        );
        assert_eq!(
            pilula(EstadoIncidente::Aberto, None, Some(false)).0,
            t("incidente.aberto")
        );
    }

    #[test]
    fn nomes_montados_tem_texto() {
        let chaves = Categoria::TODOS
            .iter()
            .map(|c| format!("incidente.categoria.{}", c.codigo()))
            .chain(
                Criterio::TODOS
                    .iter()
                    .map(|c| format!("incidente.criterio.{}", c.codigo())),
            )
            .chain(
                Meio::TODOS
                    .iter()
                    .map(|m| format!("incidente.meio.{}", m.codigo())),
            )
            .chain(
                Natureza::TODOS
                    .iter()
                    .map(|n| format!("incidente.natureza.{}", n.codigo())),
            )
            .chain(
                Pendencia::TODOS
                    .iter()
                    .map(|p| format!("incidente.pendencia.{}", p.codigo())),
            )
            .chain(TipoPasso::TODOS.iter().flat_map(|p| {
                [
                    format!("incidente.passo.{}", p.codigo()),
                    format!("incidente.explica.{}", p.codigo()),
                ]
            }));
        for c in chaves {
            assert_ne!(t(&c), c, "{c} sem texto");
        }
    }
}
