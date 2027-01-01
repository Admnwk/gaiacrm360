// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O painel: os numeros do periodo comparados com o anterior, o funil de agora, as tarefas, o contato com as pessoas,
//! as origens e, para quem gerencia, a equipe lado a lado.
//!
//! Cada numero abre a lista que da' o mesmo numero (`painel::abrir`, o filtro que o servidor confere contra o painel):
//! o numero vira botao, monta o filtro acima das telas e navega.
//!
//! Busca de novo so' quando o filtro muda (nunca por relogio): o `use_resource` cancela o pedido anterior quando o
//! filtro muda, entao a resposta velha nao chega a tela. Os graficos sao SVG simples, com o numero escrito ao lado
//! (a barra so' ajuda a comparar; quem nao enxerga le o numero).

use crm360_tipos::acesso::Permissao;
use crm360_tipos::negocio::{BuscaNegocios, EstadoNegocio, Funil as DadosFunil};
use crm360_tipos::painel::{
    abrir, BuscaPainel, Medida, Painel as DadosPainel, Periodo, Ponto, PontoFunil,
};
use crm360_tipos::pessoa::{BuscaPessoas, FaixaContato, Responsavel};
use dioxus::prelude::*;

use crate::api::use_api;
use crate::entrar::Falha;
use crate::formato::{codificar, data_do_dia, duracao, nome_da_origem, reais};
use crate::pessoas::{Filtro, Recorte};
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

/// A altura da coluna (de 40) de `valor` num grafico cujo maior e' `maior`: o pequeno nao some (2 no minimo).
pub(crate) fn altura(valor: i64, maior: i64) -> i64 {
    if maior > 0 && valor > 0 {
        (valor.saturating_mul(38) / maior).clamp(2, 38)
    } else {
        0
    }
}

/// O dia curto: `30/11`.
pub(crate) fn dia_curto(dia: &str) -> String {
    let d = data_do_dia(dia);
    d.get(..5).unwrap_or(&d).to_string()
}

/// O rotulo curto do ponto da serie: `30/11` (por dia) ou `sem. 23/11` (por semana).
pub(crate) fn rotulo_do_ponto(p: &Ponto, por_semana: bool) -> String {
    let curto = dia_curto(&p.dia);
    if por_semana {
        t("painel.semana_de").replace("{d}", &curto)
    } else {
        curto
    }
}

/// Quantos dias do historico ficaram sem foto.
pub(crate) fn dias_sem_foto(h: &[PontoFunil]) -> usize {
    h.iter().filter(|x| x.foto.is_none()).count()
}

/// "1 dia sem foto" / "N dias sem foto".
pub(crate) fn texto_dos_sem_foto(n: usize) -> String {
    if n == 1 {
        t("painel.dia_sem_foto").to_string()
    } else {
        t("painel.dias_sem_foto").replace("{n}", &n.to_string())
    }
}

/// O resumo do historico: do primeiro ao ultimo dia COM foto; uma foto so', o numero dela; nenhuma, o aviso.
pub(crate) fn resumo_do_historico(h: &[PontoFunil]) -> String {
    let mut fotos = h.iter().filter_map(|x| x.foto);
    match (fotos.next(), fotos.next_back()) {
        (None, _) => t("painel.historico_vazio").to_string(),
        (Some(a), None) => t("painel.historico_um")
            .replace("{n}", &a.abertos.to_string())
            .replace("{v}", &reais(a.valor_centavos)),
        (Some(a), Some(b)) => t("painel.historico_de_para")
            .replace("{a}", &a.abertos.to_string())
            .replace("{b}", &b.abertos.to_string())
            .replace("{va}", &reais(a.valor_centavos))
            .replace("{vb}", &reais(b.valor_centavos)),
    }
}

/// A dica de um dia do historico.
pub(crate) fn dica_do_ponto(p: &PontoFunil) -> String {
    let dia = dia_curto(&p.dia);
    let Some(f) = p.foto else {
        return t("painel.dica_sem_foto").replace("{d}", &dia);
    };
    let base = t("painel.dica_foto")
        .replace("{d}", &dia)
        .replace("{n}", &f.abertos.to_string())
        .replace("{v}", &reais(f.valor_centavos));
    match f.parados {
        0 => base,
        1 => format!("{base}{}", t("painel.dica_parado")),
        n => format!(
            "{base}{}",
            t("painel.dica_parados").replace("{p}", &n.to_string())
        ),
    }
}

/// O que um numero do painel abre: a lista de pessoas ou a de negocios, com o filtro que da' o mesmo numero.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Abre {
    Pessoas(BuscaPessoas),
    Negocios(BuscaNegocios),
}

/// O filtro da lista de pessoas que o painel monta (so' o recorte; o resto da lista volta ao padrao).
pub(crate) fn filtro_de_pessoas(b: &BuscaPessoas) -> Filtro {
    Filtro {
        recorte: Recorte::da_busca(b),
        ..Default::default()
    }
}

/// Um numero que abre a lista dele. O texto do botao e' o proprio numero; `dica` diz o que abre.
#[component]
fn Numero(
    id: String,
    abre: Abre,
    dica: String,
    classe: Option<String>,
    children: Element,
) -> Element {
    let mut pessoas = use_context::<Signal<Filtro>>();
    let mut negocios = use_context::<Signal<BuscaNegocios>>();
    let navegador = use_navigator();
    let classe = classe.unwrap_or_default();
    rsx! {
        button {
            class: "numero-abre {classe}",
            id: "{id}",
            title: "{dica}",
            "aria-label": "{dica}",
            onclick: move |_| match &abre {
                Abre::Pessoas(b) => {
                    pessoas.set(filtro_de_pessoas(b));
                    navegador.push(Rota::Pessoas {});
                }
                Abre::Negocios(b) => {
                    negocios.set(b.clone());
                    navegador.push(Rota::Negocios {});
                }
            },
            {children}
        }
    }
}

/// A dica do botao: o rotulo e o numero (o leitor de tela le os dois).
fn dica(rotulo: &str, numero: &str) -> String {
    t("painel.abrir_lista")
        .replace("{r}", rotulo)
        .replace("{n}", numero)
}

// ------------------------------------------------------------------ tela

#[component]
pub(crate) fn Painel() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut periodo = use_signal(|| Periodo::Dias30);
    let mut de = use_signal(String::new);
    let mut ate = use_signal(String::new);
    let (meio_de, ver_de) = crate::datas::use_meia_data("painel-de");
    let (meio_ate, ver_ate) = crate::datas::use_meia_data("painel-ate");
    let mut funil = use_signal(|| None::<i64>);
    let mut responsavel = use_signal(|| None::<i64>);
    let funis = use_resource(move || async move {
        api.ler::<Vec<DadosFunil>>("/funis")
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });
    let responsaveis = use_resource(move || async move {
        api.ler::<Vec<Responsavel>>("/responsaveis")
            .await
            .map_err(|e| api.faltou(e))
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
        Some(Some(Ok(p))) => rsx! { Conteudo { p, responsavel: responsavel() } },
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
                        onchange: move |ev| de.set(ev.value()), onblur: move |_| ver_de.call(()) }
                    if meio_de() { small { class: "erro-campo", id: "painel-de-meia", {t("data.filtro_pela_metade")} } }
                    if let Some(m) = campo_de { small { class: "erro-campo", id: "erro-painel-de", "{m}" } }
                }
                label { class: "campo",
                    span { {t("painel.ate")} }
                    input { id: "painel-ate", r#type: "date", max: "{hoje}", value: "{ate}",
                        onchange: move |ev| ate.set(ev.value()), onblur: move |_| ver_ate.call(()) }
                    if meio_ate() { small { class: "erro-campo", id: "painel-ate-meia", {t("data.filtro_pela_metade")} } }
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
fn Conteudo(p: DadosPainel, responsavel: Option<i64>) -> Element {
    let eu = use_eu();
    let f = p.fechados;
    let j = &p.janela;
    let r = responsavel;
    let ganhos = Abre::Negocios(abrir::fechados(j, r, EstadoNegocio::Ganho));
    let perdidos = Abre::Negocios(abrir::fechados(j, r, EstadoNegocio::Perdido));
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
                medida: f.ganhos, subir_e_bom: true, anterior: f.ganhos.anterior.to_string(), abre: ganhos.clone() }
            Cartao { id: "num-valor-ganho", rotulo: t("painel.valor_ganho"), valor: reais(f.ganhos_valor.atual),
                medida: f.ganhos_valor, subir_e_bom: true, anterior: reais(f.ganhos_valor.anterior), abre: ganhos }
            Cartao { id: "num-perdidos", rotulo: t("painel.perdidos"), valor: f.perdidos.atual.to_string(),
                medida: f.perdidos, subir_e_bom: false, anterior: f.perdidos.anterior.to_string(), abre: perdidos }
            div { class: "cartao numero-do-painel", id: "num-conversao",
                div { class: "legenda", {t("painel.conversao")} }
                div { class: "numero", "{conversao}" }
                div { class: "legenda", {t("painel.antes").replace("{v}", &conversao_ant)} }
            }
        }
        div { class: "grade g2", style: "margin-top:12px",
            div { class: "grade",
                Funil { f: p.funil.clone(), j: p.janela.clone(), r }
                Historico { p: p.clone() }
                Perdas { p: p.clone(), r }
                Novas { p: p.clone(), r }
            }
            div { class: "grade",
                Tarefas { p: p.clone() }
                Coorte { p: p.clone(), r }
                Contato { p: p.clone(), r }
                Origens { p: p.clone(), r }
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
    abre: Abre,
) -> Element {
    let v = medida.variacao;
    let tom = tom_da_variacao(v, subir_e_bom);
    let antes = t("painel.antes").replace("{v}", &anterior);
    rsx! {
        div { class: "cartao numero-do-painel", id: "{id}",
            div { class: "legenda", "{rotulo}" }
            Numero { id: "{id}-abre", abre, dica: dica(&rotulo, &valor), classe: "numero",
                "{valor}"
            }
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
fn Barra(
    rotulo: String,
    numero: String,
    valor: i64,
    maior: i64,
    tom: String,
    abre: Option<Abre>,
    id: Option<String>,
) -> Element {
    let w = largura(valor, maior);
    rsx! {
        div { class: "barra-linha",
            div { class: "barra-texto",
                span { class: "barra-rotulo", "{rotulo}" }
                if let Some(abre) = abre {
                    Numero { id: id.unwrap_or_default(), abre, dica: dica(&rotulo, &numero), classe: "barra-numero",
                        "{numero}"
                    }
                } else {
                    span { class: "barra-numero", "{numero}" }
                }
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
fn Funil(
    f: crm360_tipos::painel::FunilPainel,
    j: crm360_tipos::painel::Janela,
    r: Option<i64>,
) -> Element {
    let maior = f.etapas.iter().map(|e| e.abertos).max().unwrap_or(0);
    let com_parados: Vec<(i64, String, i64)> = f
        .etapas
        .iter()
        .filter(|e| e.parados > 0)
        .map(|e| (e.etapa_id, e.nome.clone(), e.parados))
        .collect();
    let com_tempo: Vec<(i64, String, String)> = f
        .etapas
        .iter()
        .filter_map(|e| {
            let te = e.tempo;
            let media = te.media_segundos?;
            let chave = if te.negocios == 1 {
                "painel.tempo_em_1"
            } else {
                "painel.tempo_em_n"
            };
            let mut texto = t(chave)
                .replace("{e}", &e.nome)
                .replace("{d}", &duracao(media))
                .replace("{n}", &te.negocios.to_string());
            if let Some(antes) = te.media_anterior_segundos {
                texto = format!(
                    "{texto} ({})",
                    t("painel.tempo_antes").replace("{d}", &duracao(antes))
                );
            }
            Some((e.etapa_id, e.nome.clone(), texto))
        })
        .collect();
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
            if !com_parados.is_empty() {
                div { class: "parados-do-funil", id: "parados-do-funil",
                    span { class: "legenda", {t("painel.parados")} }
                    for (etapa, nome, n) in com_parados {
                        Numero {
                            id: "parados-{etapa}",
                            abre: Abre::Negocios(abrir::parados(etapa, r)),
                            dica: dica(&t("painel.parados_em").replace("{e}", &nome), &n.to_string()),
                            classe: "chip t-atencao",
                            {t("painel.parados_em_n").replace("{e}", &nome).replace("{n}", &n.to_string())}
                        }
                    }
                }
            }
            if !f.etapas.is_empty() {
                div { class: "parados-do-funil", id: "tempo-do-funil",
                    span { class: "legenda", title: t("painel.tempo_explica"), {t("painel.tempo")} }
                    if com_tempo.is_empty() {
                        span { class: "legenda", id: "tempo-vazio", {t("painel.tempo_vazio")} }
                    }
                    for (etapa, nome, texto) in com_tempo {
                        Numero {
                            id: "tempo-{etapa}",
                            abre: Abre::Negocios(abrir::tempo(&j, r, etapa)),
                            dica: dica(&t("painel.tempo_em").replace("{e}", &nome), &texto),
                            classe: "chip",
                            "{texto}"
                        }
                    }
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
fn Coorte(p: DadosPainel, r: Option<i64>) -> Element {
    let c = p.coorte;
    let j = p.janela.clone();
    let conversao = c.conversao.map(percentual).unwrap_or_else(|| "-".into());
    let abre = move |estado: Option<EstadoNegocio>| Abre::Negocios(abrir::coorte(&j, r, estado));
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
                    Numero { id: "coorte-criados", abre: abre(None), dica: dica(t("painel.criados"), &c.criados.to_string()),
                        classe: "numero", "{c.criados}" }
                    div { class: "legenda", {t("painel.criados")} }
                }
                div {
                    Numero { id: "coorte-ganhos", abre: abre(Some(EstadoNegocio::Ganho)),
                        dica: dica(t("painel.ganhos"), &c.ganhos.to_string()), classe: "numero", "{c.ganhos}" }
                    div { class: "legenda", {t("painel.ja_ganhos").replace("{p}", &conversao)} }
                }
                div {
                    Numero { id: "coorte-abertos", abre: abre(Some(EstadoNegocio::Aberto)),
                        dica: dica(t("painel.ainda_abertos"), &c.abertos.to_string()), classe: "numero", "{c.abertos}" }
                    div { class: "legenda", {t("painel.ainda_abertos")} }
                    Numero { id: "coorte-perdidos", abre: abre(Some(EstadoNegocio::Perdido)),
                        dica: dica(t("painel.perdidos"), &c.perdidos.to_string()), classe: "legenda",
                        {t("painel.coorte_perdidos").replace("{n}", &c.perdidos.to_string())}
                    }
                }
            }
        }
    }
}

#[component]
fn Perdas(p: DadosPainel, r: Option<i64>) -> Element {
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
                    abre: Abre::Negocios(abrir::perdas(&p.janela, r, m.motivo_id)),
                    id: "perda-{m.motivo_id}",
                }
            }
        }
    }
}

#[component]
fn Contato(p: DadosPainel, r: Option<i64>) -> Element {
    let c = p.contato;
    let faixas = [
        (FaixaContato::Ate7, c.ate_7, "b-sucesso"),
        (FaixaContato::De8a30, c.de_8_a_30, "b-primaria"),
        (FaixaContato::De31a90, c.de_31_a_90, "b-atencao"),
        (FaixaContato::MaisDe90, c.mais_de_90, "b-perigo"),
        (FaixaContato::Nunca, c.nunca, "b-neutra"),
    ];
    let maior = faixas.iter().map(|f| f.1).max().unwrap_or(0);
    rsx! {
        section { class: "cartao", id: "painel-contato", "aria-labelledby": "titulo-contato",
            h2 { id: "titulo-contato", {t("painel.contato")} }
            p { class: "legenda", {t("painel.contato_explica")} }
            for (faixa, n, tom) in faixas {
                Barra {
                    rotulo: crate::pessoas::nome_da_faixa(faixa).to_string(),
                    numero: n.to_string(),
                    valor: n,
                    maior,
                    tom: tom.to_string(),
                    abre: Abre::Pessoas(abrir::contato(faixa, r)),
                    id: "contato-{faixa.codigo()}",
                }
            }
        }
    }
}

#[component]
fn Origens(p: DadosPainel, r: Option<i64>) -> Element {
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
                                td { class: "num",
                                    if o.outras {
                                        "{o.novas}"
                                    } else {
                                        Numero {
                                            id: "origem-{o.origem}",
                                            abre: Abre::Pessoas(abrir::origem(&p.janela, r, &o.origem)),
                                            dica: dica(&if o.origem.is_empty() { t("painel.sem_origem").to_string() } else { nome_da_origem(&o.origem) }, &o.novas.to_string()),
                                            "{o.novas}"
                                        }
                                    }
                                }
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
fn Novas(p: DadosPainel, r: Option<i64>) -> Element {
    let abre = Abre::Pessoas(abrir::novas(&p.janela, r));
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
            p { class: "legenda", id: "novas-resumo", "{resumo} "
                Numero { id: "novas-abre", abre, dica: dica(t("painel.pessoas_novas"), &n.total.atual.to_string()),
                    classe: "link", {t("painel.ver_pessoas")} }
            }
            svg { class: "colunas-svg", view_box: "0 0 {largura_total} 40", preserve_aspect_ratio: "none",
                role: "img", "aria-label": "{resumo}",
                for (i, ponto) in n.serie.iter().enumerate() {
                    {
                        let h = altura(ponto.valor, maior);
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

/// Como o funil estava em cada dia do periodo: abertos por dia (a parte parada por baixo), dia sem foto marcado.
#[component]
fn Historico(p: DadosPainel) -> Element {
    let h = p.historico.clone();
    if h.is_empty() {
        return rsx! {};
    }
    let maior = h
        .iter()
        .filter_map(|x| x.foto.map(|f| f.abertos))
        .max()
        .unwrap_or(0);
    // a mesma grade da serie de pessoas novas: 10 unidades por dia, ao menos 7
    let largura_total = (h.len() as i64).max(7) * 10;
    let resumo = resumo_do_historico(&h);
    let sem = dias_sem_foto(&h);
    let primeiro = h.first().map(|x| dia_curto(&x.dia)).unwrap_or_default();
    let ultimo = h.last().map(|x| dia_curto(&x.dia)).unwrap_or_default();
    rsx! {
        section { class: "cartao", id: "painel-historico", "aria-labelledby": "titulo-historico",
            div { class: "secao",
                h2 { id: "titulo-historico", {t("painel.historico").replace("{nome}", &p.funil.nome)} }
                if sem > 0 {
                    span { class: "legenda", id: "historico-sem-foto", {texto_dos_sem_foto(sem)} }
                }
            }
            p { class: "legenda", id: "historico-resumo", "{resumo}" }
            svg { class: "colunas-svg", id: "historico-colunas", view_box: "0 0 {largura_total} 40",
                preserve_aspect_ratio: "none", role: "img", "aria-label": "{resumo}",
                for (i, ponto) in h.iter().enumerate() {
                    {
                        let x = i as i64 * 10 + 1;
                        let dica = dica_do_ponto(ponto);
                        match ponto.foto {
                            None => rsx! {
                                g { "data-dia": "{ponto.dia}", "data-foto": "",
                                    title { "{dica}" }
                                    rect { class: "coluna-sem-foto", x: "{x}", y: "37", width: "8", height: "3" }
                                }
                            },
                            Some(f) => {
                                let a = altura(f.abertos, maior);
                                let pa = altura(f.parados, maior).min(a);
                                rsx! {
                                    g { "data-dia": "{ponto.dia}", "data-foto": "{f.abertos}",
                                        title { "{dica}" }
                                        rect { class: "coluna-fundo", x: "{x}", y: "0", width: "8", height: "40" }
                                        if a > 0 {
                                            rect { class: "coluna-cheia", x: "{x}", y: "{40 - a}", width: "8", height: "{a}" }
                                        }
                                        if pa > 0 {
                                            rect { class: "coluna-parada", x: "{x}", y: "{40 - pa}", width: "8", height: "{pa}" }
                                        }
                                    }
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
            p { class: "legenda explica-grafico", {t("painel.historico_explica")} }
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
                                td { class: "num",
                                    Numero { id: "equipe-{m.usuario_id.unwrap_or(0)}-abertos",
                                        abre: Abre::Negocios(abrir::membro(&p.janela, m.usuario_id, EstadoNegocio::Aberto)),
                                        dica: dica(t("painel.abertos"), &m.abertos.to_string()), "{m.abertos}" }
                                }
                                td { class: "num",
                                    Numero { id: "equipe-{m.usuario_id.unwrap_or(0)}-ganhos",
                                        abre: Abre::Negocios(abrir::membro(&p.janela, m.usuario_id, EstadoNegocio::Ganho)),
                                        dica: dica(t("painel.ganhos"), &m.ganhos.to_string()), "{m.ganhos}" }
                                }
                                td { class: "num", {reais(m.ganhos_valor)} }
                                td { class: "num",
                                    Numero { id: "equipe-{m.usuario_id.unwrap_or(0)}-perdidos",
                                        abre: Abre::Negocios(abrir::membro(&p.janela, m.usuario_id, EstadoNegocio::Perdido)),
                                        dica: dica(t("painel.perdidos"), &m.perdidos.to_string()), "{m.perdidos}" }
                                }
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
    fn historico_resume_os_dias_com_foto_e_conta_os_sem_foto() {
        use crm360_tipos::painel::FotoFunil;
        let f = |abertos, valor_centavos, parados| {
            Some(FotoFunil {
                abertos,
                valor_centavos,
                parados,
            })
        };
        let p = |dia: &str, foto| PontoFunil {
            dia: dia.into(),
            foto,
        };
        let h = vec![
            p("2026-11-27", None),
            p("2026-11-28", f(3, 450_000, 0)),
            p("2026-11-29", None),
            p("2026-11-30", f(1, 100_000, 2)),
        ];
        assert_eq!(
            resumo_do_historico(&h),
            t("painel.historico_de_para")
                .replace("{a}", "3")
                .replace("{b}", "1")
                .replace("{va}", "R$ 4.500,00")
                .replace("{vb}", "R$ 1.000,00")
        );
        assert_eq!(
            resumo_do_historico(&h[..2]),
            t("painel.historico_um")
                .replace("{n}", "3")
                .replace("{v}", "R$ 4.500,00")
        );
        assert_eq!(resumo_do_historico(&h[..1]), t("painel.historico_vazio"));
        // zero com foto e' um numero, nao o aviso de sem foto
        let zero = [p("2026-11-30", f(0, 0, 0))];
        assert_eq!(
            resumo_do_historico(&zero),
            t("painel.historico_um")
                .replace("{n}", "0")
                .replace("{v}", "R$ 0,00")
        );
        assert_eq!(dias_sem_foto(&h), 2);
        assert_eq!(dias_sem_foto(&zero), 0);
        assert_eq!(texto_dos_sem_foto(1), t("painel.dia_sem_foto"));
        assert_eq!(
            texto_dos_sem_foto(2),
            t("painel.dias_sem_foto").replace("{n}", "2")
        );
        assert_eq!(
            dica_do_ponto(&h[0]),
            t("painel.dica_sem_foto").replace("{d}", "27/11")
        );
        let base = |d: &str, n: &str, v: &str| {
            t("painel.dica_foto")
                .replace("{d}", d)
                .replace("{n}", n)
                .replace("{v}", v)
        };
        assert_eq!(dica_do_ponto(&h[1]), base("28/11", "3", "R$ 4.500,00"));
        assert_eq!(
            dica_do_ponto(&h[3]),
            base("30/11", "1", "R$ 1.000,00") + &t("painel.dica_parados").replace("{p}", "2")
        );
        let um = p("2026-11-30", f(1, 100_000, 1));
        assert_eq!(
            dica_do_ponto(&um),
            base("30/11", "1", "R$ 1.000,00") + t("painel.dica_parado")
        );
    }

    #[test]
    fn altura_proporcional_sem_sumir_o_pequeno() {
        assert_eq!(altura(0, 10), 0);
        assert_eq!(altura(5, 0), 0);
        assert_eq!(altura(10, 10), 38);
        assert_eq!(altura(5, 10), 19);
        assert_eq!(altura(1, 1000), 2);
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
    fn numero_de_pessoas_abre_a_lista_com_a_mesma_busca_do_painel() {
        use crate::lote::busca_do_filtro;
        let j = crm360_tipos::painel::Janela {
            de: "2026-11-01".into(),
            ate: "2026-11-30".into(),
            ..Default::default()
        };
        for b in [
            abrir::novas(&j, Some(3)),
            abrir::origem(&j, None, "site"),
            abrir::origem(&j, Some(3), ""),
            abrir::contato(FaixaContato::De8a30, Some(3)),
            abrir::contato(FaixaContato::Nunca, None),
        ] {
            assert_eq!(busca_do_filtro(&filtro_de_pessoas(&b)), b, "{b:?}");
        }
        let url = crate::pessoas::caminho(
            &filtro_de_pessoas(&abrir::origem(&j, Some(3), "")),
            &[],
            None,
        );
        assert_eq!(
            url,
            "/pessoas?limite=30&responsavel_id=3&criada_de=2026-11-01&criada_ate=2026-11-30&origem="
        );
    }

    #[test]
    fn todo_periodo_tem_nome() {
        for p in Periodo::TODOS {
            assert!(!nome_do_periodo(*p).starts_with("painel."), "{p:?}");
        }
    }
}
