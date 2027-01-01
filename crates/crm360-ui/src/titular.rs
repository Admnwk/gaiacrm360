// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Direitos do titular: o cartao da ficha (os pedidos da pessoa, exportar tudo, eliminar em dois passos), a pagina
//! dos pedidos (a fila com o prazo e o prazo da organizacao) e o aviso no Hoje.

use std::collections::BTreeSet;

use crm360_tipos::acesso::Permissao;
use crm360_tipos::titular::{
    AcaoPedido, Anonimizacao, CanalPedido, EnvioEmDuvida, EstadoPedido, GuardaDeEnvios,
    MotivoRecusa, NovoPedido, Pedido, PedidoAnonimizacao, Pedidos, PrazoTitular,
    PreviaAnonimizacao, RespostaPedido, TipoPedido,
};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::entrar::Falha;
use crate::formato::{data, data_do_dia};
use crate::textos::t;
use crate::{use_eu, Rota};

/// O nome do que a pessoa pediu.
pub(crate) fn nome_do_tipo(tipo: TipoPedido) -> String {
    t(&format!("pedido.tipo.{}", tipo.codigo())).to_string()
}

/// Por onde o pedido chegou.
pub(crate) fn nome_do_canal(c: CanalPedido) -> String {
    t(&format!("pedido.canal.{}", c.codigo())).to_string()
}

/// O estado do pedido.
pub(crate) fn nome_do_estado(e: EstadoPedido) -> String {
    t(&format!("pedido.estado.{}", e.codigo())).to_string()
}

/// Por que foi recusado.
pub(crate) fn nome_da_recusa(m: MotivoRecusa) -> String {
    t(&format!("pedido.recusa.{}", m.codigo())).to_string()
}

/// O prazo do aberto em palavras e a cor da pilula: atrasado em vermelho, ate' 3 dias em amarelo.
pub(crate) fn prazo_do_pedido(dias: i64) -> (String, &'static str) {
    match dias {
        -1 => (t("pedido.atrasado_um_dia").to_string(), "p-perdido"),
        d if d < 0 => (
            t("pedido.atrasado").replace("{n}", &(-d).to_string()),
            "p-perdido",
        ),
        0 => (t("pedido.vence_hoje").to_string(), "p-parado"),
        1 => (t("pedido.vence_amanha").to_string(), "p-parado"),
        d => (
            t("pedido.vence_em").replace("{n}", &d.to_string()),
            if d <= 3 { "p-parado" } else { "p-int" },
        ),
    }
}

/// O detalhe dos eventos do titular na linha do tempo (o que foi pedido e o prazo).
pub(crate) fn detalhe_do_evento(tipo_evento: &str, dados: &serde_json::Value) -> Option<String> {
    let tipo = dados["tipo"].as_str().and_then(TipoPedido::do_codigo)?;
    let mut partes = vec![nome_do_tipo(tipo)];
    if tipo_evento == "titular.pedido_aberto" {
        if let Some(p) = dados["prazo"].as_str() {
            partes.push(t("pedido.prazo_ate").replace("{dia}", &data_do_dia(p)));
        }
    }
    if let Some(m) = dados["motivo"].as_str().and_then(MotivoRecusa::do_codigo) {
        partes.push(nome_da_recusa(m));
    }
    Some(partes.join(" · "))
}

/// O pedido numa linha: quando chegou, por onde, ate' quando responder.
fn resumo(p: &Pedido) -> String {
    let mut partes = vec![
        t("pedido.recebido").replace("{dia}", &data_do_dia(&p.recebido_em)),
        nome_do_canal(p.canal),
    ];
    if p.estado == EstadoPedido::Aberto {
        partes.push(t("pedido.prazo_ate").replace("{dia}", &data_do_dia(&p.prazo)));
    }
    partes.join(" · ")
}

/// A pilula do pedido: o prazo no aberto, o estado (e o motivo) no respondido.
fn pilula(p: &Pedido) -> (String, &'static str) {
    match (p.estado, p.dias_restantes) {
        (EstadoPedido::Aberto, Some(d)) => prazo_do_pedido(d),
        (EstadoPedido::Recusado, _) => (
            match p.motivo_recusa {
                Some(m) => format!("{} · {}", nome_do_estado(p.estado), nome_da_recusa(m)),
                None => nome_do_estado(p.estado),
            },
            "p-ina",
        ),
        (e, _) => (nome_do_estado(e), "p-cli"),
    }
}

// ------------------------------------------------------------------ cartao da ficha

/// O endereco da copia dos dados, com os envios que quem atende confirmou.
fn endereco_da_copia(pessoa_id: i64, formato: &str, confirmados: &BTreeSet<i64>) -> String {
    let mut e = format!("/api/v1/pessoas/{pessoa_id}/exportacao?formato={formato}");
    if !confirmados.is_empty() {
        let ids: Vec<String> = confirmados.iter().map(i64::to_string).collect();
        e.push_str(&format!("&envios={}", ids.join(",")));
    }
    e
}

/// Os marcados que a previa mostra: a marca num envio que saiu da lista (outra pessoa ja' o resolveu) nao vai no pedido.
fn dos_marcados(em_duvida: &[EnvioEmDuvida], confirmados: &BTreeSet<i64>) -> Vec<i64> {
    em_duvida
        .iter()
        .map(|e| e.id)
        .filter(|id| confirmados.contains(id))
        .collect()
}

/// Os envios com o contato da pessoa e outro nome, para marcar os que sao dela.
#[component]
fn EnviosDuvidosos(
    id: &'static str,
    v: Vec<EnvioEmDuvida>,
    mut confirmados: Signal<BTreeSet<i64>>,
) -> Element {
    let eu = use_eu();
    if v.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "aviso em-bloco", id,
            b { {t("titular.duvida.titulo")} }
            p { class: "legenda", {t("titular.duvida.explica")} }
            for e in v {
                label { class: "marcar", key: "{e.id}",
                    input {
                        r#type: "checkbox",
                        "data-envio": "{e.id}",
                        checked: confirmados.read().contains(&e.id),
                        onchange: move |ev| {
                            if ev.checked() {
                                confirmados.write().insert(e.id);
                            } else {
                                confirmados.write().remove(&e.id);
                            }
                        },
                    }
                    span {
                        "{e.nome} · {e.origem_nome} · {data(&e.recebida_em, eu.fuso_minutos)}"
                        if e.outro_documento { " · " {t("titular.duvida.outro_documento")} }
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Abrindo {
    Novo,
    Recusar(i64),
    Eliminar(i64),
}

#[component]
pub(crate) fn CartaoDaFicha(pessoa_id: i64, recarregar: Callback<()>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut recarga = use_signal(|| 0_u32);
    let atender = eu.perfil.pode(Permissao::TitularAtender);
    let lista = use_resource(move || async move {
        let _ = recarga();
        if !atender {
            return Ok(Vec::new());
        }
        api.ler::<Vec<Pedido>>(&format!("/pessoas/{pessoa_id}/pedidos"))
            .await
    });
    let exportar = eu.perfil.pode(Permissao::DadoPessoalVer);
    let em_duvida = use_resource(move || async move {
        if !atender || !exportar {
            return Ok(Vec::new());
        }
        api.ler::<Vec<EnvioEmDuvida>>(&format!("/pessoas/{pessoa_id}/envios-em-duvida"))
            .await
    });
    let confirmados = use_signal(BTreeSet::<i64>::new);
    let mut abrindo = use_signal(|| None::<Abrindo>);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    if !atender {
        return rsx! {};
    }
    let anonimizar = eu.perfil.pode(Permissao::TitularAnonimizar);
    let gravado = move |_: ()| {
        abrindo.set(None);
        recarga += 1;
        recarregar.call(());
    };
    let atendido = move |p: Pedido| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let r = RespostaPedido {
            acao: AcaoPedido::Atender,
            motivo: None,
            rev: p.rev,
        };
        match api
            .enviar::<Pedido, _>(
                Metodo::Post,
                &format!("/titular/pedidos/{}/resposta", p.id),
                &r,
            )
            .await
        {
            Ok(_) => {
                abrindo.set(None);
                recarga += 1;
                recarregar.call(());
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let estado = lista.read().clone();
    rsx! {
        div { class: "cartao", id: "direitos",
            div { class: "secao",
                h2 { {t("titular.cartao")} }
                Link { class: "legenda", id: "ir-pedidos", to: Rota::Titular {}, {t("titular.todos")} }
            }
            p { class: "legenda", {t("titular.cartao_explica")} }
            match em_duvida.read().clone() {
                Some(Ok(v)) => rsx! { EnviosDuvidosos { id: "envios-em-duvida", v, confirmados } },
                Some(Err(_)) => rsx! {
                    div { class: "aviso", role: "status", id: "envios-em-duvida-falhou", {t("titular.duvida.falhou")} }
                },
                None => rsx! {},
            }
            match estado {
                None => rsx! { p { class: "suave", {t("geral.carregando")} } },
                Some(Err(e)) => rsx! { Falha { erro: e } },
                Some(Ok(v)) => rsx! {
                    if v.is_empty() {
                        p { class: "suave", id: "sem-pedidos", {t("titular.sem_pedidos")} }
                    }
                    for p in v.iter().cloned() {
                        div { class: "item lote", key: "{p.id}", "data-pedido": "{p.id}",
                            div { class: "secao",
                                div { class: "meio",
                                    b { {nome_do_tipo(p.tipo)} }
                                    div { class: "legenda", {resumo(&p)} }
                                }
                                {
                                    let (texto, classe) = pilula(&p);
                                    rsx! { span { class: "pilula {classe}", "data-prazo": "{p.id}", "{texto}" } }
                                }
                            }
                            if p.estado == EstadoPedido::Aberto {
                                match abrindo() {
                                    Some(Abrindo::Recusar(i)) if i == p.id => rsx! {
                                        Recusar { p: p.clone(), gravado, cancelar: move |_| abrindo.set(None) }
                                    },
                                    Some(Abrindo::Eliminar(i)) if i == p.id => rsx! {
                                        Eliminar { pessoa_id, pedido_id: p.id, confirmados, cancelar: move |_| abrindo.set(None) }
                                    },
                                    _ => rsx! {
                                        div { class: "acoes",
                                            if p.tipo == TipoPedido::Eliminacao {
                                                if anonimizar {
                                                    button {
                                                        class: "botao perigo pequeno",
                                                        "data-eliminar": "{p.id}",
                                                        onclick: move |_| abrindo.set(Some(Abrindo::Eliminar(p.id))),
                                                        {t("titular.eliminar")}
                                                    }
                                                } else {
                                                    span { class: "legenda", {t("titular.eliminar_e_do_admin")} }
                                                }
                                            } else {
                                                button {
                                                    class: "botao pequeno",
                                                    "data-atender": "{p.id}",
                                                    disabled: enviando(),
                                                    onclick: {
                                                        let p = p.clone();
                                                        move |_| atendido(p.clone())
                                                    },
                                                    {t("titular.atendido")}
                                                }
                                            }
                                            button {
                                                class: "botao pequeno contorno",
                                                "data-recusar": "{p.id}",
                                                onclick: move |_| abrindo.set(Some(Abrindo::Recusar(p.id))),
                                                {t("titular.recusar")}
                                            }
                                        }
                                    },
                                }
                            }
                        }
                    }
                },
            }
            if let Some(e) = erro() { Falha { erro: e } }
            if abrindo() == Some(Abrindo::Novo) {
                NovoPedidoForm { pessoa_id, gravado, cancelar: move |_| abrindo.set(None) }
            } else {
                div { class: "acoes",
                    button { class: "botao pequeno", id: "novo-pedido", onclick: move |_| abrindo.set(Some(Abrindo::Novo)), {t("titular.registrar")} }
                    if exportar {
                        a {
                            class: "botao pequeno contorno",
                            id: "exportar-json",
                            href: endereco_da_copia(pessoa_id, "json", &confirmados.read()),
                            download: "pessoa-{pessoa_id}.json",
                            {t("titular.exportar_json")}
                        }
                        a {
                            class: "botao pequeno contorno",
                            id: "exportar-csv",
                            href: endereco_da_copia(pessoa_id, "csv", &confirmados.read()),
                            download: "pessoa-{pessoa_id}.csv",
                            {t("titular.exportar_csv")}
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn NovoPedidoForm(pessoa_id: i64, gravado: Callback<()>, cancelar: Callback<()>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut tipo = use_signal(|| TipoPedido::Acesso);
    let mut canal = use_signal(|| CanalPedido::Email);
    let mut recebido = use_signal(String::new);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let hoje = crate::hoje_no_fuso(eu.fuso_minutos).to_string();
    let confirmar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        if let Err(e) = crate::datas::conferir(&["form-pedido"]).await {
            erro.set(Some(e));
            enviando.set(false);
            return;
        }
        let n = NovoPedido {
            tipo: tipo(),
            canal: canal(),
            recebido_em: recebido(),
        };
        match api
            .enviar::<Pedido, _>(Metodo::Post, &format!("/pessoas/{pessoa_id}/pedidos"), &n)
            .await
        {
            Ok(_) => gravado.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    rsx! {
        div { class: "concluindo", id: "form-pedido",
            label { class: "campo",
                span { {t("titular.o_que_pediu")} }
                select {
                    id: "tipo-pedido",
                    onchange: move |ev| {
                        if let Some(x) = TipoPedido::do_codigo(&ev.value()) {
                            tipo.set(x);
                        }
                    },
                    for x in TipoPedido::TODOS.iter().copied() {
                        option { value: x.codigo(), selected: tipo() == x, {nome_do_tipo(x)} }
                    }
                }
            }
            label { class: "campo",
                span { {t("titular.por_onde")} }
                select {
                    id: "canal-pedido",
                    onchange: move |ev| {
                        if let Some(c) = CanalPedido::do_codigo(&ev.value()) {
                            canal.set(c);
                        }
                    },
                    for c in CanalPedido::TODOS.iter().copied() {
                        option { value: c.codigo(), selected: canal() == c, {nome_do_canal(c)} }
                    }
                }
            }
            label { class: "campo",
                span { {t("titular.quando_chegou")} }
                input {
                    r#type: "date",
                    "data-campo": "recebido_em",
                    id: "recebido-pedido",
                    max: "{hoje}",
                    value: "{recebido}",
                    oninput: move |ev| recebido.set(ev.value()),
                }
                if let Some(m) = erro().as_ref().and_then(|e| e.do_campo("recebido_em").map(str::to_string)) {
                    span { class: "erro-campo", "{m}" }
                }
            }
            p { class: "legenda", {t("titular.prazo_conta")} }
            if let Some(e) = erro().filter(|e| e.do_campo("recebido_em").is_none()) { Falha { erro: e } }
            div { class: "acoes",
                button { class: "botao cheio pequeno", id: "confirmar-pedido", disabled: enviando(), onclick: confirmar, {t("titular.confirmar_pedido")} }
                button { class: "botao pequeno", onclick: move |_| cancelar.call(()), {t("geral.cancelar")} }
            }
        }
    }
}

#[component]
fn Recusar(p: Pedido, gravado: Callback<()>, cancelar: Callback<()>) -> Element {
    let api = use_api();
    let mut motivo = use_signal(|| MotivoRecusa::Identidade);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let (id, rev) = (p.id, p.rev);
    let confirmar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let r = RespostaPedido {
            acao: AcaoPedido::Recusar,
            motivo: Some(motivo()),
            rev,
        };
        match api
            .enviar::<Pedido, _>(Metodo::Post, &format!("/titular/pedidos/{id}/resposta"), &r)
            .await
        {
            Ok(_) => gravado.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    rsx! {
        div { class: "concluindo", id: "recusar-{id}",
            p { class: "legenda", {t("titular.recusar_explica")} }
            label { class: "campo",
                span { {t("titular.motivo")} }
                select {
                    id: "motivo-recusa",
                    onchange: move |ev| {
                        if let Some(m) = MotivoRecusa::do_codigo(&ev.value()) {
                            motivo.set(m);
                        }
                    },
                    for m in MotivoRecusa::TODOS.iter().copied() {
                        option { value: m.codigo(), selected: motivo() == m, {nome_da_recusa(m)} }
                    }
                }
            }
            if let Some(e) = erro() { Falha { erro: e } }
            div { class: "acoes",
                button { class: "botao perigo pequeno", id: "confirmar-recusa", disabled: enviando(), onclick: confirmar, {t("titular.confirmar_recusa")} }
                button { class: "botao pequeno", onclick: move |_| cancelar.call(()), {t("geral.cancelar")} }
            }
        }
    }
}

/// As linhas da previa: o rotulo e a conta (so' as que tem alguma coisa).
fn linhas_da_previa(v: &PreviaAnonimizacao) -> [Vec<(&'static str, i64)>; 3] {
    let so = |l: Vec<(&'static str, i64)>| l.into_iter().filter(|(_, n)| *n > 0).collect();
    [
        so(vec![
            ("titular.previa.contatos", v.contatos),
            ("titular.previa.enderecos", v.enderecos),
            ("titular.previa.etiquetas", v.etiquetas),
            ("titular.previa.vinculos", v.vinculos),
            ("titular.previa.anexos", v.anexos),
            ("titular.previa.campos_extras", v.campos_extras),
            ("titular.previa.negocios_abertos", v.negocios_abertos),
            ("titular.previa.tarefas_abertas", v.tarefas_abertas),
        ]),
        so(vec![
            ("titular.previa.eventos", v.eventos),
            ("titular.previa.negocios_fechados", v.negocios_fechados),
            ("titular.previa.tarefas_feitas", v.tarefas_feitas),
            ("titular.previa.entradas", v.entradas),
            ("titular.previa.mesclas", v.mesclas),
        ]),
        so(vec![
            ("titular.previa.consentimentos", v.consentimentos),
            ("titular.previa.pedidos", v.pedidos),
            ("titular.previa.impressoes", v.impressoes),
        ]),
    ]
}

/// A eliminacao em dois passos: a previa (o que some, o que fica sem identificar, o que fica guardado e por que) e
/// a confirmacao, que so' se libera marcando "nao tem volta".
#[component]
fn Eliminar(
    pessoa_id: i64,
    pedido_id: i64,
    confirmados: Signal<BTreeSet<i64>>,
    cancelar: Callback<()>,
) -> Element {
    let api = use_api();
    let navegador = use_navigator();
    let mut previa = use_resource(move || async move {
        api.ler::<PreviaAnonimizacao>(&format!("/pessoas/{pessoa_id}/anonimizacao"))
            .await
    });
    let mut entendi = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let mut feito = use_context::<Signal<Eliminada>>();
    let catalogo = use_context::<Signal<crate::Catalogo>>();
    let estado = previa.read().clone();
    let v = match estado {
        None => return rsx! { p { class: "suave", {t("geral.carregando")} } },
        Some(Err(e)) => return rsx! { Falha { erro: e } },
        Some(Ok(v)) => v,
    };
    let hash = v.hash.clone();
    let em_duvida = v.envios_em_duvida.clone();
    let confirmar = move |_| {
        let hash = hash.clone();
        let em_duvida = em_duvida.clone();
        async move {
            if enviando() || !entendi() {
                return;
            }
            enviando.set(true);
            erro.set(None);
            let envios = dos_marcados(&em_duvida, &confirmados.peek());
            let p = PedidoAnonimizacao {
                pedido_id,
                hash,
                envios,
            };
            match api
                .enviar::<Anonimizacao, _>(
                    Metodo::Post,
                    &format!("/pessoas/{pessoa_id}/anonimizacao"),
                    &p,
                )
                .await
            {
                Ok(a) => {
                    feito.set(Eliminada(Some(a.fichas.len())));
                    navegador.push(Rota::Titular {});
                }
                Err(e) => {
                    // o que ia ser apagado mudou: mostra a previa de agora, e a pessoa confere de novo
                    if e.status == 409 {
                        entendi.set(false);
                        previa.restart();
                    }
                    erro.set(Some(e));
                }
            }
            enviando.set(false);
        }
    };
    let [somem, sem_identificar, guardados] = linhas_da_previa(&v);
    let blocos = [
        ("titular.previa.somem", "previa-somem", somem),
        (
            "titular.previa.sem_identificar",
            "previa-sem-identificar",
            sem_identificar,
        ),
        ("titular.previa.guardados", "previa-guardados", guardados),
    ];
    rsx! {
        div { class: "concluindo", id: "eliminar-{pedido_id}",
            p { b { {t("titular.previa.titulo")} } }
            if v.fichas.len() > 1 {
                p { class: "legenda", id: "previa-fichas",
                    {t("titular.previa.fichas").replace("{n}", &v.fichas.len().to_string())}
                    " "
                    {v.fichas.iter().map(|f| f.nome.clone()).collect::<Vec<_>>().join(", ")}
                }
            }
            for (titulo, id, linhas) in blocos {
                if !linhas.is_empty() {
                    div { id: "{id}",
                        div { class: "legenda", b { {t(titulo)} } }
                        ul { class: "lista-previa",
                            for (rotulo, n) in linhas {
                                li { {t(rotulo).replace("{n}", &n.to_string())} }
                            }
                        }
                    }
                }
            }
            EnviosDuvidosos { id: "previa-em-duvida", v: v.envios_em_duvida.clone(), confirmados }
            if let Some(b) = &v.bloqueio {
                div { class: "aviso", role: "status", id: "previa-bloqueio", {catalogo.read().texto(b)} }
            } else {
                label { class: "marcar",
                    input {
                        r#type: "checkbox",
                        id: "entendi",
                        checked: entendi(),
                        onchange: move |ev| entendi.set(ev.checked()),
                    }
                    span { {t("titular.previa.entendi")} }
                }
            }
            if let Some(e) = erro() { Falha { erro: e } }
            div { class: "acoes",
                button {
                    class: "botao perigo pequeno",
                    id: "confirmar-eliminar",
                    disabled: enviando() || !entendi() || v.bloqueio.is_some(),
                    onclick: confirmar,
                    {t("titular.previa.confirmar")}
                }
                button { class: "botao pequeno", onclick: move |_| cancelar.call(()), {t("geral.cancelar")} }
            }
        }
    }
}

/// A ultima eliminacao feita nesta aba: a pagina dos pedidos mostra o aviso uma vez (a ficha nao abre mais).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Eliminada(pub(crate) Option<usize>);

// ------------------------------------------------------------------ pagina dos pedidos

#[component]
pub(crate) fn Titular() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut estado = use_signal(|| EstadoPedido::Aberto);
    let recarga = use_signal(|| 0_u32);
    let mut feito = use_context::<Signal<Eliminada>>();
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Pedidos>(&format!("/titular/pedidos?estado={}", estado().codigo()))
            .await
    });
    if !eu.perfil.pode(Permissao::TitularAtender) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("titular.sem_acesso")} }
            }
        };
    }
    let dados = lista.read().clone();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("titular.titulo")} }
                p { class: "suave", {t("titular.explica")} }
            }
            Link { class: "botao contorno pequeno", id: "ir-finalidades-pedidos", to: Rota::Finalidades {}, {t("casca.finalidades")} }
        }
        if let Some(n) = feito().0 {
            div { class: "aviso ok", role: "status", id: "eliminada",
                {t("titular.eliminada").replace("{n}", &n.to_string())}
                " "
                button { class: "botao pequeno", onclick: move |_| feito.set(Eliminada(None)), {t("geral.fechar")} }
            }
        }
        div { class: "chips", role: "radiogroup", "aria-label": t("titular.filtro"),
            for e in EstadoPedido::TODOS.iter().copied() {
                button {
                    class: if estado() == e { "chip ativo" } else { "chip" },
                    id: "filtro-{e.codigo()}",
                    role: "radio",
                    "aria-checked": if estado() == e { "true" } else { "false" },
                    onclick: move |_| estado.set(e),
                    {t(&format!("titular.filtro.{}", e.codigo()))}
                }
            }
        }
        match dados {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(d)) => rsx! {
                div { class: "grade g2",
                    div { class: "cartao", id: "conta-abertos",
                        div { class: "legenda", {t("titular.abertos")} }
                        div { class: "numero", "{d.abertos}" }
                    }
                    div { class: "cartao", id: "conta-atrasados",
                        div { class: "legenda", {t("titular.atrasados")} }
                        div { class: if d.atrasados > 0 { "numero t-perigo" } else { "numero" }, "{d.atrasados}" }
                    }
                }
                div { class: "cartao", style: "margin-top:12px", id: "pedidos",
                    if d.itens.is_empty() {
                        p { class: "suave", id: "sem-pedidos", {t("titular.nenhum")} }
                    }
                    if d.total > d.itens.len() as i64 {
                        p { class: "legenda", id: "pedidos-cortados",
                            {t("titular.cortados").replace("{n}", &d.itens.len().to_string()).replace("{total}", &d.total.to_string())}
                        }
                    }
                    for p in d.itens.iter() {
                        div { class: "item lote", key: "{p.id}", "data-pedido": "{p.id}",
                            div { class: "secao",
                                div { class: "meio",
                                    if p.ficha_aberta {
                                        Link { to: Rota::Ficha { id: p.pessoa_id }, b { "{p.pessoa_nome}" } }
                                    } else {
                                        b { class: "suave", {t("titular.ficha_fechada")} }
                                    }
                                    div { class: "legenda",
                                        {nome_do_tipo(p.tipo)} " · " {resumo(p)}
                                        if let Some(r) = &p.resolvido_em {
                                            " · " {t("titular.respondido_em").replace("{dia}", &data(r, eu.fuso_minutos))}
                                            if !p.resolvido_por.is_empty() { " · {p.resolvido_por}" }
                                        }
                                    }
                                }
                                {
                                    let (texto, classe) = pilula(p);
                                    rsx! { span { class: "pilula {classe}", "data-prazo": "{p.id}", "{texto}" } }
                                }
                            }
                            if p.estado == EstadoPedido::Aberto {
                                AcoesDaFila { key: "{p.id}-{p.rev}", p: p.clone(), recarga }
                            }
                        }
                    }
                }
                if d.prazo_dias.is_none() {
                    div { class: "aviso", style: "margin-top:12px", id: "prazo-ilegivel", role: "status", {t("titular.prazo_ilegivel")} }
                }
                // sem o gravado, a caixa vem vazia: a organizacao diz o prazo dela
                PrazoForm { dias: d.prazo_dias, rev: d.prazo_rev, recarga }
                if eu.perfil.pode(Permissao::TitularAnonimizar) {
                    GuardaForm {}
                }
            },
        }
    }
}

/// Responder pela fila: o pedido da ficha que nao abre mais (anonimizada, excluida) so' se responde aqui. A
/// eliminacao se faz na ficha.
#[component]
fn AcoesDaFila(p: Pedido, recarga: Signal<u32>) -> Element {
    let api = use_api();
    let mut recusando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let mut recarga = recarga;
    let (id, rev, pessoa_id) = (p.id, p.rev, p.pessoa_id);
    let atender = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let r = RespostaPedido {
            acao: AcaoPedido::Atender,
            motivo: None,
            rev,
        };
        match api
            .enviar::<Pedido, _>(Metodo::Post, &format!("/titular/pedidos/{id}/resposta"), &r)
            .await
        {
            Ok(_) => recarga += 1,
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    if recusando() {
        return rsx! {
            Recusar { p, gravado: move |_| recarga += 1, cancelar: move |_| recusando.set(false) }
        };
    }
    rsx! {
        div { class: "acoes",
            if p.tipo != TipoPedido::Eliminacao {
                button { class: "botao pequeno", "data-atender": "{id}", disabled: enviando(), onclick: atender, {t("titular.atendido")} }
            } else if p.ficha_aberta {
                Link { class: "botao pequeno", "data-ir-ficha": "{id}", to: Rota::Ficha { id: pessoa_id }, {t("titular.eliminar_na_ficha")} }
            }
            button { class: "botao pequeno contorno", "data-recusar": "{id}", onclick: move |_| recusando.set(true), {t("titular.recusar")} }
        }
        if let Some(e) = erro() { Falha { erro: e } }
    }
}

/// O prazo na caixa.
fn caixa_do_prazo(dias: Option<i64>) -> String {
    // CALADO-OK: o gravado que nao se le deixa a caixa vazia, com o aviso `prazo-ilegivel` em cima
    dias.map(|d| d.to_string()).unwrap_or_default()
}

#[component]
fn PrazoForm(dias: Option<i64>, rev: i64, recarga: Signal<u32>) -> Element {
    let api = use_api();
    let mut texto = use_signal(|| caixa_do_prazo(dias));
    // o que esta caixa carregou: quem salva devolve esta revisao, nao a da lista recarregada por outro motivo
    let mut lido = use_signal(|| (dias, rev));
    let atual = (dias, rev);
    use_effect(use_reactive!(|atual| {
        // chegou outro valor: a caixa em que ninguem mexeu mostra o novo; a mexida fica, e salvar da' conflito
        if *lido.peek() != atual && *texto.peek() == caixa_do_prazo(lido.peek().0) {
            lido.set(atual);
            texto.set(caixa_do_prazo(atual.0));
        }
    }));
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut gravado = use_signal(|| false);
    let mut enviando = use_signal(|| false);
    let salvar = move |_| async move {
        let Ok(d) = texto().trim().parse::<i64>() else {
            return;
        };
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        gravado.set(false);
        let rev_lida = lido.peek().1;
        match api
            .enviar::<PrazoTitular, _>(
                Metodo::Put,
                "/titular/prazo",
                &PrazoTitular {
                    dias: d,
                    rev: rev_lida,
                },
            )
            .await
        {
            Ok(g) => {
                lido.set((Some(g.dias), g.rev));
                // o que se digitou enquanto gravava fica na caixa
                if texto.peek().trim().parse() == Ok(d) {
                    texto.set(caixa_do_prazo(Some(g.dias)));
                    gravado.set(true);
                }
                recarga += 1;
            }
            Err(e) => {
                // outra pessoa mudou: a caixa passa ao que a lista trouxe, e a recarga traz o que houver de mais novo
                if e.status == 409 {
                    lido.set(atual);
                    texto.set(caixa_do_prazo(atual.0));
                    recarga += 1;
                }
                erro.set(Some(e));
            }
        }
        enviando.set(false);
    };
    let valido = texto()
        .trim()
        .parse::<i64>()
        .is_ok_and(|d| (1..=30).contains(&d));
    rsx! {
        div { class: "cartao", style: "margin-top:12px", id: "prazo",
            h2 { {t("titular.prazo")} }
            p { class: "legenda", {t("titular.prazo_explica")} }
            div { class: "secao",
                label { class: "campo",
                    span { {t("titular.dias")} }
                    input {
                        r#type: "number",
                        inputmode: "numeric",
                        id: "prazo-dias",
                        min: "1",
                        max: "30",
                        value: "{texto}",
                        oninput: move |ev| { texto.set(ev.value()); gravado.set(false); },
                    }
                }
                button { class: "botao pequeno", id: "salvar-prazo", disabled: enviando() || !valido, onclick: salvar, {t("titular.salvar_prazo")} }
            }
            if gravado() { div { class: "aviso ok", role: "status", id: "prazo-gravado", {t("titular.prazo_gravado")} } }
            if let Some(e) = erro() { Falha { erro: e } }
        }
    }
}

/// Por quanto tempo guardar os envios descartados. So' quem elimina dado (o administrador) muda: apagar nao tem volta.
#[component]
fn GuardaForm() -> Element {
    let api = use_api();
    let mut recarga = use_signal(|| 0_u32);
    let lida = use_resource(move || async move {
        // CALADO-OK: nao e' erro: ler o sinal faz a consulta se repetir quando ele muda
        let _ = recarga();
        api.ler::<GuardaDeEnvios>("/titular/guarda-de-envios").await
    });
    // o que se digitou; vazio de digitacao = o gravado
    let mut texto = use_signal(|| None::<String>);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut gravada = use_signal(|| false);
    let mut enviando = use_signal(|| false);
    let (na_caixa, rev, falhou) = match lida.read().clone() {
        None => return rsx! {},
        Some(Ok(g)) => (texto().unwrap_or_else(|| g.dias.to_string()), g.rev, None),
        // CALADO-OK: o gravado que nao se le: a caixa vem vazia, com o erro na tela, e salvar conserta
        Some(Err(e)) => (texto().unwrap_or_default(), 0, Some(e)),
    };
    let dias = na_caixa
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|d| (0..=3650).contains(d));
    let salvar = move |_| async move {
        let Some(dias) = dias else { return };
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        gravada.set(false);
        match api
            .enviar::<GuardaDeEnvios, _>(
                Metodo::Put,
                "/titular/guarda-de-envios",
                &GuardaDeEnvios { dias, rev },
            )
            .await
        {
            Ok(_) => {
                texto.set(None);
                gravada.set(true);
                recarga += 1;
            }
            Err(e) => {
                // outra pessoa mudou: a caixa passa a mostrar o que ela gravou
                if e.status == 409 {
                    texto.set(None);
                    recarga += 1;
                }
                erro.set(Some(e));
            }
        }
        enviando.set(false);
    };
    rsx! {
        div { class: "cartao", style: "margin-top:12px", id: "guarda-de-envios",
            h2 { {t("titular.guarda")} }
            p { class: "legenda", {t("titular.guarda_explica")} }
            if let Some(e) = falhou { Falha { erro: e } }
            div { class: "secao",
                label { class: "campo",
                    span { {t("titular.dias")} }
                    input {
                        r#type: "number",
                        inputmode: "numeric",
                        id: "guarda-dias",
                        min: "0",
                        max: "3650",
                        value: "{na_caixa}",
                        oninput: move |ev| { texto.set(Some(ev.value())); gravada.set(false); },
                    }
                }
                button { class: "botao pequeno", id: "salvar-guarda", disabled: enviando() || dias.is_none(), onclick: salvar, {t("titular.salvar_prazo")} }
            }
            if gravada() { div { class: "aviso ok", role: "status", id: "guarda-gravada", {t("titular.guarda_gravada")} } }
            if let Some(e) = erro() { Falha { erro: e } }
        }
    }
}

// ------------------------------------------------------------------ aviso no Hoje

/// Os pedidos do titular em aberto, no alto do Hoje de quem atende: o prazo e' da lei.
#[component]
pub(crate) fn AvisoDePedidos() -> Element {
    let api = use_api();
    let eu = use_eu();
    let atender = eu.perfil.pode(Permissao::TitularAtender);
    let lista = use_resource(move || async move {
        if !atender {
            return None;
        }
        Some(api.ler::<Pedidos>("/titular/pedidos").await)
    });
    let d = match lista.read().clone().flatten() {
        Some(Ok(d)) => d,
        // o prazo e' da lei: nao saber nao pode parecer que nao ha' pedido
        Some(Err(e)) => {
            return rsx! {
                Link { class: "aviso perigo", id: "aviso-pedidos-falhou", to: Rota::Titular {},
                    {t("titular.aviso_falhou").replace("{erro}", &e.mensagem)}
                }
            };
        }
        None => return rsx! {},
    };
    if d.abertos == 0 {
        return rsx! {};
    }
    let texto = if d.atrasados > 0 {
        t("titular.aviso_atrasados")
            .replace("{n}", &d.abertos.to_string())
            .replace("{a}", &d.atrasados.to_string())
    } else {
        t("titular.aviso_abertos").replace("{n}", &d.abertos.to_string())
    };
    rsx! {
        Link {
            class: if d.atrasados > 0 { "aviso perigo" } else { "aviso" },
            id: "aviso-pedidos",
            to: Rota::Titular {},
            "{texto}"
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_prazo_fala_em_dias_e_muda_de_cor_perto_do_fim() {
        assert_eq!(
            prazo_do_pedido(15),
            ("vence em 15 dias".to_string(), "p-int")
        );
        assert_eq!(prazo_do_pedido(3).1, "p-parado");
        assert_eq!(prazo_do_pedido(1).0, "vence amanhã");
        assert_eq!(prazo_do_pedido(0).0, "vence hoje");
        assert_eq!(
            prazo_do_pedido(-2),
            ("atrasado 2 dias".to_string(), "p-perdido")
        );
    }

    #[test]
    fn a_copia_leva_so_os_envios_confirmados() {
        assert_eq!(
            endereco_da_copia(7, "json", &BTreeSet::new()),
            "/api/v1/pessoas/7/exportacao?formato=json"
        );
        assert_eq!(
            endereco_da_copia(7, "csv", &BTreeSet::from([9, 3])),
            "/api/v1/pessoas/7/exportacao?formato=csv&envios=3,9"
        );
    }

    #[test]
    fn so_vai_no_pedido_o_envio_que_a_previa_mostra() {
        let e = |id| EnvioEmDuvida {
            id,
            nome: "Marta".into(),
            recebida_em: "2026-12-01T10:00:00Z".into(),
            origem_nome: "Site".into(),
            outro_documento: false,
        };
        assert_eq!(dos_marcados(&[e(9), e(4)], &BTreeSet::from([4, 7])), [4]);
    }

    #[test]
    fn a_previa_mostra_so_o_que_tem() {
        let v = PreviaAnonimizacao {
            fichas: Vec::new(),
            contatos: 2,
            enderecos: 0,
            etiquetas: 0,
            vinculos: 0,
            eventos: 5,
            negocios_fechados: 0,
            negocios_abertos: 1,
            tarefas_feitas: 0,
            tarefas_abertas: 0,
            entradas: 0,
            envios_em_duvida: Vec::new(),
            mesclas: 0,
            anexos: 0,
            campos_extras: 0,
            consentimentos: 1,
            pedidos: 1,
            impressoes: 3,
            bloqueio: None,
            hash: String::new(),
        };
        let [somem, meio, guardados] = linhas_da_previa(&v);
        assert_eq!(
            somem,
            vec![
                ("titular.previa.contatos", 2),
                ("titular.previa.negocios_abertos", 1)
            ]
        );
        assert_eq!(meio, vec![("titular.previa.eventos", 5)]);
        assert_eq!(guardados.len(), 3);
    }

    #[test]
    fn o_evento_do_pedido_diz_o_que_foi_pedido_e_ate_quando() {
        let d = serde_json::json!({"tipo": "eliminacao", "prazo": "2026-12-12"});
        assert_eq!(
            detalhe_do_evento("titular.pedido_aberto", &d).as_deref(),
            Some("Eliminação dos dados · responder até 12/12/2026")
        );
        let d = serde_json::json!({"tipo": "acesso", "motivo": "identidade"});
        assert_eq!(
            detalhe_do_evento("titular.pedido_recusado", &d).as_deref(),
            Some("Acesso aos dados · não deu para confirmar a identidade")
        );
        assert_eq!(
            detalhe_do_evento("titular.exportado", &serde_json::json!({})),
            None
        );
    }
}
