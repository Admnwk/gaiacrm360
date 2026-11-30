// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O painel: os numeros do periodo comparados com o anterior, o funil de agora, as tarefas, o contato com as pessoas,
//! as origens e, para quem gerencia, a equipe lado a lado.
//!
//! Busca de novo so' quando o filtro muda (nunca por relogio): o `use_resource` cancela o pedido anterior quando o
//! filtro muda, entao a resposta velha nao chega a tela. Os graficos sao SVG simples, com o numero escrito ao lado
//! (a barra so' ajuda a comparar; quem nao enxerga le o numero).

use crm360_tipos::acesso::Permissao;
use crm360_tipos::negocio::Funil as DadosFunil;
use crm360_tipos::painel::{BuscaPainel, Medida, Painel as DadosPainel, Periodo, Ponto};
use crm360_tipos::pessoa::Responsavel;
use dioxus::prelude::*;

use crate::api::use_api;
use crate::entrar::Falha;
use crate::formato::{codificar, data_do_dia, nome_da_origem, reais};
use crate::textos::t;
use crate::{use_eu, Rota};

// ------------------------------------------------------------------ regras da tela

/// O rotulo do chip de cada periodo.
pub(crate) fn nome_do_periodo(p: Periodo) -> &'static str {
    match p {
        Periodo::Hoje => t("painel.hoje"),
        Periodo::Dias7 => t("painel.dias7"),
        Periodo::Dias30 => t("painel.dias30"),
        Periodo::Mes => t("painel.mes"),
        Periodo::MesAnterior => t("painel.mes_anterior"),
        Periodo::Personalizado => t("painel.personalizado"),
    }
}

/// O endereco do pedido. As datas so' vao no personalizado (o servidor recusa datas nos outros).
pub(crate) fn consulta(b: &BuscaPainel) -> String {
    let mut q = vec![format!("periodo={}", b.periodo.codigo())];
    if b.periodo == Periodo::Personalizado {
        q.push(format!("de={}", codificar(&b.de)));
        q.push(format!("ate={}", codificar(&b.ate)));
    }
    if let Some(f) = b.funil_id {
        q.push(format!("funil_id={f}"));
    }
    if let Some(r) = b.responsavel_id {
        q.push(format!("responsavel_id={r}"));
    }
    format!("/painel?{}", q.join("&"))
}

/// Milesimos como percentual brasileiro, uma casa quando nao e' redondo: `667` -> `66,7%`, `1000` -> `100%`.
pub(crate) fn percentual(milesimos: i64) -> String {
    let sinal = if milesimos < 0 { "-" } else { "" };
    let m = milesimos.unsigned_abs();
    if m.is_multiple_of(10) {
        format!("{sinal}{}%", m / 10)
    } else {
        format!("{sinal}{},{}%", m / 10, m % 10)
    }
}

/// A variacao com sinal (`+12,5%`, `-50%`, `0%`); sem base, o texto que diz isso.
pub(crate) fn texto_da_variacao(v: Option<i64>) -> String {
    match v {
        None => t("painel.sem_base").into(),
        Some(0) => "0%".into(),
        Some(x) if x > 0 => format!("+{}", percentual(x)),
        Some(x) => percentual(x),
    }
}

/// A cor da variacao: subir e' bom (ganho) ou ruim (perda); parado ou sem base, neutro.
pub(crate) fn tom_da_variacao(v: Option<i64>, subir_e_bom: bool) -> &'static str {
    match v {
        Some(x) if x > 0 && subir_e_bom || x < 0 && !subir_e_bom => "t-sucesso",
        Some(x) if x != 0 => "t-perigo",
        _ => "suave",
    }
}

/// A seta da variacao (so' para o olho; o texto tem o sinal).
pub(crate) fn seta(v: Option<i64>) -> &'static str {
    match v {
        Some(x) if x > 0 => "▲",
        Some(x) if x < 0 => "▼",
        _ => "",
    }
}

/// Quanto da barra (0 a 100) o valor ocupa diante do maior; valor positivo nunca some (minimo 2).
pub(crate) fn largura(valor: i64, maior: i64) -> i64 {
    if valor <= 0 || maior <= 0 {
        return 0;
    }
    (valor.saturating_mul(100) / maior).clamp(2, 100)
}

/// O rotulo curto do ponto da serie: `30/11` (por dia) ou `sem. 23/11` (por semana).
pub(crate) fn rotulo_do_ponto(p: &Ponto, por_semana: bool) -> String {
    let d = data_do_dia(&p.dia);
    let curto = d.get(..5).unwrap_or(&d).to_string();
    if por_semana {
        t("painel.semana_de").replace("{d}", &curto)
    } else {
        curto
    }
}

// ------------------------------------------------------------------ tela

#[component]
pub(crate) fn Painel() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut periodo = use_signal(|| Periodo::Dias30);
    let mut de = use_signal(String::new);
    let mut ate = use_signal(String::new);
    let mut funil = use_signal(|| None::<i64>);
    let mut responsavel = use_signal(|| None::<i64>);
    let funis = use_resource(move || async move {
        api.ler::<Vec<DadosFunil>>("/funis")
            .await
            .unwrap_or_default()
    });
    let responsaveis = use_resource(move || async move {
        api.ler::<Vec<Responsavel>>("/responsaveis")
            .await
            .unwrap_or_default()
    });
    let dados = use_resource(move || async move {
        let b = BuscaPainel {
            periodo: periodo(),
            de: de(),
            ate: ate(),
            funil_id: funil(),
            responsavel_id: responsavel(),
        };
        if b.periodo == Periodo::Personalizado && (b.de.is_empty() || b.ate.is_empty()) {
            return None;
        }
        Some(api.ler::<DadosPainel>(&consulta(&b)).await)
    });
    let hoje = crate::hoje_no_fuso(eu.fuso_minutos).to_string();
    let lista_funis = funis.read().clone().unwrap_or_default();
    let lista_resp = responsaveis.read().clone().unwrap_or_default();
    let estado = dados.read().clone();
    let erro_datas = match &estado {
        Some(Some(Err(e))) if e.status == 422 => Some(e.clone()),
        _ => None,
    };
    let campo_de = erro_datas
        .as_ref()
        .and_then(|e| e.do_campo("de"))
        .map(str::to_string);
    let campo_ate = erro_datas
        .as_ref()
        .and_then(|e| e.do_campo("ate"))
        .map(str::to_string);
    let corpo = match estado {
        None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
        Some(None) => {
            rsx! { div { class: "cartao suave", id: "painel-escolha-datas", {t("painel.escolha_datas")} } }
        }
        Some(Some(Err(e))) if e.status == 422 => rsx! {},
        Some(Some(Err(e))) => rsx! { div { class: "cartao", Falha { erro: e } } },
        Some(Some(Ok(p))) => rsx! { Conteudo { p } },
    };

    rsx! {
        div { class: "cabeca",
            div {
                h1 { {t("painel.titulo")} }
                div { class: "suave", {t("painel.explica")} }
            }
        }
        div { class: "chips", role: "radiogroup", "aria-label": t("painel.periodo"), id: "painel-periodos",
            for p in Periodo::TODOS.iter().copied() {
                button {
                    class: if periodo() == p { "chip ativo" } else { "chip" },
                    id: "periodo-{p.codigo()}",
                    role: "radio",
                    "aria-checked": if periodo() == p { "true" } else { "false" },
                    onclick: move |_| periodo.set(p),
                    {nome_do_periodo(p)}
                }
            }
        }
        div { class: "filtros-painel",
            if periodo() == Periodo::Personalizado {
                label { class: "campo",
                    span { {t("painel.de")} }
                    input { id: "painel-de", r#type: "date", max: "{hoje}", value: "{de}",
                        onchange: move |ev| de.set(ev.value()) }
                    if let Some(m) = campo_de { small { class: "erro-campo", id: "erro-painel-de", "{m}" } }
                }
                label { class: "campo",
                    span { {t("painel.ate")} }
                    input { id: "painel-ate", r#type: "date", max: "{hoje}", value: "{ate}",
                        onchange: move |ev| ate.set(ev.value()) }
                    if let Some(m) = campo_ate { small { class: "erro-campo", id: "erro-painel-ate", "{m}" } }
                }
            }
            if lista_funis.len() > 1 {
                label { class: "campo",
                    span { {t("painel.funil")} }
                    select { id: "painel-funil",
                        onchange: move |ev: FormEvent| funil.set(ev.value().parse().ok()),
                        for f in lista_funis.clone() {
                            option { value: "{f.id}", selected: funil() == Some(f.id), "{f.nome}" }
                        }
                    }
                }
            }
            label { class: "campo",
                span { {t("painel.de_quem")} }
                select { id: "painel-responsavel",
                    onchange: move |ev: FormEvent| responsavel.set(ev.value().parse().ok()),
                    option { value: "", selected: responsavel().is_none(), {t("painel.todos")} }
                    for r in lista_resp.clone() {
                        option { value: "{r.id}", selected: responsavel() == Some(r.id),
                            if r.id == eu.id { {t("painel.eu").replace("{nome}", &r.nome)} } else { "{r.nome}" }
                        }
                    }
                }
            }
        }
        {corpo}
    }
}

#[component]
fn Conteudo(p: DadosPainel) -> Element {
    let eu = use_eu();
    let f = p.fechados;
    let j = &p.janela;
    let periodo_txt = t("painel.janela")
        .replace("{de}", &data_do_dia(&j.de))
        .replace("{ate}", &data_do_dia(&j.ate))
        .replace("{ade}", &data_do_dia(&j.anterior_de))
        .replace("{aate}", &data_do_dia(&j.anterior_ate));
    let conversao = f.conversao.map(percentual).unwrap_or_else(|| "-".into());
    let conversao_ant = f
        .conversao_anterior
        .map(percentual)
        .unwrap_or_else(|| t("painel.sem_fechado").into());
    rsx! {
        p { class: "legenda", id: "painel-janela", "{periodo_txt}" }
        div { class: "grade g4", id: "painel-numeros",
            Cartao { id: "num-ganhos", rotulo: t("painel.ganhos"), valor: f.ganhos.atual.to_string(),
                medida: f.ganhos, subir_e_bom: true, anterior: f.ganhos.anterior.to_string() }
            Cartao { id: "num-valor-ganho", rotulo: t("painel.valor_ganho"), valor: reais(f.ganhos_valor.atual),
                medida: f.ganhos_valor, subir_e_bom: true, anterior: reais(f.ganhos_valor.anterior) }
            Cartao { id: "num-perdidos", rotulo: t("painel.perdidos"), valor: f.perdidos.atual.to_string(),
                medida: f.perdidos, subir_e_bom: false, anterior: f.perdidos.anterior.to_string() }
            div { class: "cartao numero-do-painel", id: "num-conversao",
                div { class: "legenda", {t("painel.conversao")} }
                div { class: "numero", "{conversao}" }
                div { class: "legenda", {t("painel.antes").replace("{v}", &conversao_ant)} }
            }
        }
        div { class: "grade g2", style: "margin-top:12px",
            div { class: "grade",
                Funil { f: p.funil.clone() }
                Perdas { p: p.clone() }
                Novas { p: p.clone() }
            }
            div { class: "grade",
                Tarefas { p: p.clone() }
                Coorte { p: p.clone() }
                Contato { p: p.clone() }
                Origens { p: p.clone() }
            }
        }
        if p.equipe_visivel && eu.perfil.pode(Permissao::PainelEquipe) {
            Equipe { p: p.clone() }
        }
    }
}

#[component]
fn Cartao(
    id: String,
    rotulo: String,
    valor: String,
    medida: Medida,
    subir_e_bom: bool,
    anterior: String,
) -> Element {
    let v = medida.variacao;
    let tom = tom_da_variacao(v, subir_e_bom);
    let antes = t("painel.antes").replace("{v}", &anterior);
    rsx! {
        div { class: "cartao numero-do-painel", id: "{id}",
            div { class: "legenda", "{rotulo}" }
            div { class: "numero", "{valor}" }
            div { class: "variacao",
                span { class: "{tom}", "data-variacao": v.map(|x| x.to_string()).unwrap_or_default(),
                    span { "aria-hidden": "true", "{seta(v)} " }
                    {texto_da_variacao(v)}
                }
                span { class: "legenda", " · {antes}" }
            }
        }
    }
}

/// Uma linha de barra horizontal: o rotulo e o numero em cima, a barra embaixo.
#[component]
fn Barra(rotulo: String, numero: String, valor: i64, maior: i64, tom: String) -> Element {
    let w = largura(valor, maior);
    rsx! {
        div { class: "barra-linha",
            div { class: "barra-texto",
                span { class: "barra-rotulo", "{rotulo}" }
                span { class: "barra-numero", "{numero}" }
            }
            svg { class: "barra-svg", view_box: "0 0 100 8", preserve_aspect_ratio: "none",
                "aria-hidden": "true", "focusable": "false",
                rect { class: "barra-fundo", x: "0", y: "0", width: "100", height: "8", rx: "4" }
                if w > 0 {
                    rect { class: "barra-cheia {tom}", x: "0", y: "0", width: "{w}", height: "8", rx: "4" }
                }
            }
        }
    }
}

#[component]
fn Funil(f: crm360_tipos::painel::FunilPainel) -> Element {
    let maior = f.etapas.iter().map(|e| e.abertos).max().unwrap_or(0);
    let abertos: i64 = f.etapas.iter().map(|e| e.abertos).sum();
    let valor: i64 = f.etapas.iter().map(|e| e.valor_centavos).sum();
    rsx! {
        section { class: "cartao", id: "painel-funil", "aria-labelledby": "titulo-funil",
            div { class: "secao",
                h2 { id: "titulo-funil", {t("painel.funil_agora").replace("{nome}", &f.nome)} }
                Link { class: "link", id: "abrir-funil", to: Rota::Funil {}, {t("painel.ver_quadro")} }
            }
            p { class: "legenda",
                {t("painel.funil_total").replace("{n}", &abertos.to_string()).replace("{v}", &reais(valor))}
            }
            for e in f.etapas.clone() {
                Barra {
                    rotulo: e.nome.clone(),
                    numero: if e.parados > 0 {
                        t("painel.etapa_com_parados")
                            .replace("{n}", &e.abertos.to_string())
                            .replace("{v}", &reais(e.valor_centavos))
                            .replace("{p}", &e.parados.to_string())
                    } else {
                        t("painel.etapa").replace("{n}", &e.abertos.to_string()).replace("{v}", &reais(e.valor_centavos))
                    },
                    valor: e.abertos,
                    maior,
                    tom: if e.parados > 0 { "b-atencao" } else { "b-primaria" },
                }
            }
        }
    }
}

#[component]
fn Tarefas(p: DadosPainel) -> Element {
    let ta = p.tarefas;
    let v = ta.feitas.variacao;
    rsx! {
        section { class: "cartao", id: "painel-tarefas", "aria-labelledby": "titulo-tarefas",
            div { class: "secao",
                h2 { id: "titulo-tarefas", {t("painel.tarefas")} }
                Link { class: "link", id: "abrir-hoje", to: Rota::Hoje {}, {t("painel.ver_hoje")} }
            }
            div { class: "tres-numeros",
                div {
                    div { class: if ta.vencidas > 0 { "numero t-perigo" } else { "numero" }, id: "tarefas-vencidas", "{ta.vencidas}" }
                    div { class: "legenda", {t("painel.vencidas")} }
                }
                div {
                    div { class: "numero", id: "tarefas-hoje", "{ta.hoje}" }
                    div { class: "legenda", {t("painel.para_hoje")} }
                }
                div {
                    div { class: "numero", id: "tarefas-feitas", "{ta.feitas.atual}" }
                    div { class: "legenda", {t("painel.feitas")} }
                    div { class: "legenda {tom_da_variacao(v, true)}", {texto_da_variacao(v)} }
                }
            }
        }
    }
}

#[component]
fn Coorte(p: DadosPainel) -> Element {
    let c = p.coorte;
    let conversao = c.conversao.map(percentual).unwrap_or_else(|| "-".into());
    rsx! {
        section { class: "cartao", id: "painel-coorte", "aria-labelledby": "titulo-coorte",
            div { class: "secao",
                h2 { id: "titulo-coorte", {t("painel.coorte")} }
                if !c.madura {
                    span { class: "pilula p-neg", id: "coorte-nao-madura", title: t("painel.nao_madura_explica"), {t("painel.nao_madura")} }
                }
            }
            p { class: "legenda", {t("painel.coorte_explica")} }
            div { class: "tres-numeros",
                div {
                    div { class: "numero", id: "coorte-criados", "{c.criados}" }
                    div { class: "legenda", {t("painel.criados")} }
                }
                div {
                    div { class: "numero", id: "coorte-ganhos", "{c.ganhos}" }
                    div { class: "legenda", {t("painel.ja_ganhos").replace("{p}", &conversao)} }
                }
                div {
                    div { class: "numero", id: "coorte-abertos", "{c.abertos}" }
                    div { class: "legenda", {t("painel.ainda_abertos")} }
                    div { class: "legenda", id: "coorte-perdidos", {t("painel.coorte_perdidos").replace("{n}", &c.perdidos.to_string())} }
                }
            }
        }
    }
}

#[component]
fn Perdas(p: DadosPainel) -> Element {
    let maior = p.perdas.iter().map(|x| x.negocios).max().unwrap_or(0);
    rsx! {
        section { class: "cartao", id: "painel-perdas", "aria-labelledby": "titulo-perdas",
            h2 { id: "titulo-perdas", {t("painel.perdas")} }
            if p.perdas.is_empty() {
                p { class: "suave vazio", {t("painel.sem_perdas")} }
            }
            for m in p.perdas.clone() {
                Barra {
                    rotulo: m.nome.clone(),
                    numero: t("painel.etapa").replace("{n}", &m.negocios.to_string()).replace("{v}", &reais(m.valor_centavos)),
                    valor: m.negocios,
                    maior,
                    tom: "b-perigo",
                }
            }
        }
    }
}

#[component]
fn Contato(p: DadosPainel) -> Element {
    let c = p.contato;
    let faixas = [
        (t("painel.ate_7"), c.ate_7, "b-sucesso"),
        (t("painel.de_8_a_30"), c.de_8_a_30, "b-primaria"),
        (t("painel.de_31_a_90"), c.de_31_a_90, "b-atencao"),
        (t("painel.mais_de_90"), c.mais_de_90, "b-perigo"),
        (t("painel.nunca"), c.nunca, "b-neutra"),
    ];
    let maior = faixas.iter().map(|f| f.1).max().unwrap_or(0);
    rsx! {
        section { class: "cartao", id: "painel-contato", "aria-labelledby": "titulo-contato",
            h2 { id: "titulo-contato", {t("painel.contato")} }
            p { class: "legenda", {t("painel.contato_explica")} }
            for (rotulo, n, tom) in faixas {
                Barra { rotulo: rotulo.to_string(), numero: n.to_string(), valor: n, maior, tom: tom.to_string() }
            }
        }
    }
}

#[component]
fn Origens(p: DadosPainel) -> Element {
    rsx! {
        section { class: "cartao", id: "painel-origens", "aria-labelledby": "titulo-origens",
            h2 { id: "titulo-origens", {t("painel.origens")} }
            if p.origens.is_empty() {
                p { class: "suave vazio", {t("painel.sem_novas")} }
            } else {
                table { class: "tabela-painel",
                    thead {
                        tr {
                            th { scope: "col", {t("painel.origem")} }
                            th { scope: "col", class: "num", {t("painel.novas")} }
                            th { scope: "col", class: "num", {t("painel.ganhos")} }
                        }
                    }
                    tbody {
                        for o in p.origens.clone() {
                            tr {
                                td {
                                    if o.outras { {t("painel.outras")} }
                                    else if o.origem.is_empty() { {t("painel.sem_origem")} }
                                    else { {nome_da_origem(&o.origem)} }
                                }
                                td { class: "num", "{o.novas}" }
                                td { class: "num", "{o.ganhos}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Novas(p: DadosPainel) -> Element {
    let n = p.novas;
    let maior = n.serie.iter().map(|x| x.valor).max().unwrap_or(0);
    let pontos = n.serie.len().max(1) as i64;
    // cada coluna ocupa 10 unidades, com 2 de folga, e o grafico reserva ao menos 7: um dia so nao vira um bloco; a altura e 40
    let largura_total = pontos.max(7) * 10;
    let v = n.total.variacao;
    let resumo = t("painel.novas_resumo")
        .replace("{n}", &n.total.atual.to_string())
        .replace("{a}", &n.total.anterior.to_string());
    let primeiro = n
        .serie
        .first()
        .map(|x| rotulo_do_ponto(x, n.por_semana))
        .unwrap_or_default();
    let ultimo = n
        .serie
        .last()
        .map(|x| rotulo_do_ponto(x, n.por_semana))
        .unwrap_or_default();
    rsx! {
        section { class: "cartao", id: "painel-novas", "aria-labelledby": "titulo-novas",
            div { class: "secao",
                h2 { id: "titulo-novas", {t("painel.pessoas_novas")} }
                span { class: "{tom_da_variacao(v, true)}", "{seta(v)} {texto_da_variacao(v)}" }
            }
            p { class: "legenda", id: "novas-resumo", "{resumo}" }
            svg { class: "colunas-svg", view_box: "0 0 {largura_total} 40", preserve_aspect_ratio: "none",
                role: "img", "aria-label": "{resumo}",
                for (i, ponto) in n.serie.iter().enumerate() {
                    {
                        let h = if maior > 0 && ponto.valor > 0 { (ponto.valor * 38 / maior).max(2) } else { 0 };
                        let x = i as i64 * 10 + 1;
                        let y = 40 - h;
                        let dica = format!("{}: {}", rotulo_do_ponto(ponto, n.por_semana), ponto.valor);
                        rsx! {
                            rect { class: "coluna-fundo", x: "{x}", y: "0", width: "8", height: "40" }
                            if h > 0 {
                                rect { class: "coluna-cheia", x: "{x}", y: "{y}", width: "8", height: "{h}",
                                    title { "{dica}" }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "eixo legenda",
                span { "{primeiro}" }
                span { "{ultimo}" }
            }
        }
    }
}

#[component]
fn Equipe(p: DadosPainel) -> Element {
    rsx! {
        section { class: "cartao", id: "painel-equipe", "aria-labelledby": "titulo-equipe", style: "margin-top:12px",
            h2 { id: "titulo-equipe", {t("painel.equipe")} }
            p { class: "legenda", {t("painel.equipe_explica")} }
            div { class: "rolar-tabela",
                table { class: "tabela-painel",
                    thead {
                        tr {
                            th { scope: "col", {t("painel.quem")} }
                            th { scope: "col", class: "num", {t("painel.abertos")} }
                            th { scope: "col", class: "num", {t("painel.ganhos")} }
                            th { scope: "col", class: "num", {t("painel.valor_ganho")} }
                            th { scope: "col", class: "num", {t("painel.perdidos")} }
                            th { scope: "col", class: "num", {t("painel.vencidas")} }
                        }
                    }
                    tbody {
                        for m in p.equipe.clone() {
                            tr {
                                td { if m.usuario_id.is_none() { {t("painel.sem_responsavel")} } else { "{m.nome}" } }
                                td { class: "num", "{m.abertos}" }
                                td { class: "num", "{m.ganhos}" }
                                td { class: "num", {reais(m.ganhos_valor)} }
                                td { class: "num", "{m.perdidos}" }
                                td { class: if m.tarefas_vencidas > 0 { "num t-perigo" } else { "num" }, "{m.tarefas_vencidas}" }
                            }
                        }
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
    fn consulta_leva_as_datas_so_no_personalizado() {
        let mut b = BuscaPainel {
            periodo: Periodo::Dias7,
            de: "2026-11-01".into(),
            ate: "2026-11-30".into(),
            ..Default::default()
        };
        assert_eq!(consulta(&b), "/painel?periodo=dias7");
        b.periodo = Periodo::Personalizado;
        b.funil_id = Some(2);
        b.responsavel_id = Some(5);
        assert_eq!(
            consulta(&b),
            "/painel?periodo=personalizado&de=2026-11-01&ate=2026-11-30&funil_id=2&responsavel_id=5"
        );
        b.periodo = Periodo::MesAnterior;
        assert_eq!(
            consulta(&b),
            "/painel?periodo=mes_anterior&funil_id=2&responsavel_id=5"
        );
    }

    #[test]
    fn percentual_em_milesimos() {
        assert_eq!(percentual(667), "66,7%");
        assert_eq!(percentual(1000), "100%");
        assert_eq!(percentual(0), "0%");
        assert_eq!(percentual(-500), "-50%");
        assert_eq!(percentual(-667), "-66,7%");
        assert_eq!(percentual(5), "0,5%");
    }

    #[test]
    fn variacao_diz_o_sinal_e_a_falta_de_base() {
        assert_eq!(texto_da_variacao(Some(125)), "+12,5%");
        assert_eq!(texto_da_variacao(Some(-500)), "-50%");
        assert_eq!(texto_da_variacao(Some(0)), "0%");
        assert_eq!(texto_da_variacao(None), t("painel.sem_base"));
        assert_eq!(seta(Some(1)), "▲");
        assert_eq!(seta(Some(-1)), "▼");
        assert_eq!(seta(Some(0)), "");
        assert_eq!(seta(None), "");
    }

    #[test]
    fn cor_da_variacao_depende_de_subir_ser_bom() {
        assert_eq!(tom_da_variacao(Some(10), true), "t-sucesso");
        assert_eq!(tom_da_variacao(Some(-10), true), "t-perigo");
        assert_eq!(tom_da_variacao(Some(10), false), "t-perigo");
        assert_eq!(tom_da_variacao(Some(-10), false), "t-sucesso");
        assert_eq!(tom_da_variacao(Some(0), true), "suave");
        assert_eq!(tom_da_variacao(None, false), "suave");
    }

    #[test]
    fn barra_proporcional_sem_sumir_o_pequeno() {
        assert_eq!(largura(0, 10), 0);
        assert_eq!(largura(5, 0), 0);
        assert_eq!(largura(10, 10), 100);
        assert_eq!(largura(5, 10), 50);
        assert_eq!(largura(1, 1000), 2);
        assert_eq!(largura(-3, 10), 0);
    }

    #[test]
    fn rotulo_do_ponto_por_dia_e_por_semana() {
        let p = Ponto {
            dia: "2026-11-23".into(),
            valor: 1,
        };
        assert_eq!(rotulo_do_ponto(&p, false), "23/11");
        assert_eq!(
            rotulo_do_ponto(&p, true),
            t("painel.semana_de").replace("{d}", "23/11")
        );
    }

    #[test]
    fn todo_periodo_tem_nome() {
        for p in Periodo::TODOS {
            assert!(!nome_do_periodo(*p).starts_with("painel."), "{p:?}");
        }
    }
}
