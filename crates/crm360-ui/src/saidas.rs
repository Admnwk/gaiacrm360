// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Avisos para outro sistema (webhook de saida): o administrador escolhe o endereco e os eventos; o servidor envia
//! cada evento assinado, tenta de novo quando falha e desliga o destino que some.
//!
//! Todo destino nasce desligado. O segredo de assinatura aparece uma vez so' (ao criar e ao girar). Testar envia um
//! aviso `teste` de verdade agora. As entregas mostram cada tentativa, sem o corpo nem a resposta do outro sistema.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::entrada::SegredoGirado;
use crm360_tipos::pessoa::Revisao;
use crm360_tipos::saida::{
    AlteraDestino, Destino, DestinoCriado, EventoAssinavel, NovoDestino, Reenviadas, Tentativa,
    TesteSaida,
};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::confirmar::Confirmar;
use crate::digitado::{use_digitado, use_revisao};
use crate::entrar::Falha;
use crate::formato::{data, hora};
use crate::segredo::{Alvo, Segredo, SegredoNovo, Segredos};
use crate::textos::t;
use crate::{use_eu, Catalogo, Rota};

/// Muda a cada destino criado ou gravado: a lista rele.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Recarga(u32);

/// Marca ou desmarca um evento na lista (sem repetir, na ordem do servidor).
pub(crate) fn alternar(lista: &[String], tipo: &str, todos: &[EventoAssinavel]) -> Vec<String> {
    let marcado = lista.iter().any(|x| x == tipo);
    todos
        .iter()
        .map(|e| e.tipo.clone())
        .filter(|e| {
            if e == tipo {
                !marcado
            } else {
                lista.contains(e)
            }
        })
        .collect()
}

/// A situacao do destino para a pilula: ligado, desligado pelo administrador ou desligado sozinho.
pub(crate) fn situacao(d: &Destino) -> (&'static str, &'static str) {
    match (d.ativo, d.desligado_motivo.as_deref()) {
        (true, _) => ("pilula p-cli", "avisos.ligado"),
        (false, Some(_)) => ("pilula p-perdido", "avisos.desligado_sozinho"),
        (false, None) => ("pilula p-ina", "avisos.desligado"),
    }
}

#[component]
pub(crate) fn Avisos() -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_signal(Recarga::default);
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Vec<Destino>>("/saidas").await
    });
    let pode = eu.perfil.pode(Permissao::IntegracaoGerir);
    let eventos = use_resource(move || async move {
        if !pode {
            return Ok(Vec::new());
        }
        api.ler::<Vec<EventoAssinavel>>("/saidas/eventos")
            .await
            .map_err(|e| api.faltou(e))
    });
    if !pode {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("avisos.sem_acesso")} }
            }
        };
    }
    let todos = eventos
        .read()
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .cloned()
        .unwrap_or_default();
    let estado = lista.read().clone();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("avisos.titulo")} }
                p { class: "suave", {t("avisos.explica")} }
            }
            Link { class: "botao contorno pequeno", id: "voltar-canais", to: Rota::Canais {}, {t("avisos.voltar")} }
        }
        NovoDestinoCartao { recarga, todos: todos.clone() }
        match estado {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(v)) => rsx! {
                if v.is_empty() {
                    div { class: "cartao vazio", id: "sem-destinos", p { class: "suave", {t("avisos.nenhum")} } }
                }
                div { class: "grade", id: "destinos",
                    for d in v {
                        EditorDestino { key: "{d.id}-{d.rev}", d, todos: todos.clone(), recarga }
                    }
                }
            },
        }
    }
}

#[component]
fn Eventos(marcados: Signal<Vec<String>>, todos: Vec<EventoAssinavel>, prefixo: String) -> Element {
    rsx! {
        fieldset { class: "campo eventos-campo", "data-eventos": "{prefixo}",
            legend { {t("avisos.eventos")} }
            div { class: "lista-eventos",
                for e in todos.clone() {
                    label { class: "marcar",
                        input {
                            r#type: "checkbox",
                            "data-evento": "{prefixo}-{e.tipo}",
                            checked: marcados.read().contains(&e.tipo),
                            onchange: {
                                let tipo = e.tipo.clone();
                                let todos = todos.clone();
                                move |_| {
                                    let novo = alternar(&marcados.read(), &tipo, &todos);
                                    marcados.set(novo);
                                }
                            },
                        }
                        "{e.texto}"
                    }
                }
            }
        }
    }
}

#[component]
fn NovoDestinoCartao(recarga: Signal<Recarga>, todos: Vec<EventoAssinavel>) -> Element {
    let api = use_api();
    let mut nome = use_digitado("destino-novo-nome", String::new);
    let mut url = use_digitado("destino-novo-url", String::new);
    let eventos = use_digitado("destino-novo-eventos", Vec::<String>::new);
    let mut interna = use_digitado("destino-novo-interna", || false);
    let mut contato = use_digitado("destino-novo-contato", || false);
    let mut erro = use_signal(|| None::<ErroApi>);
    crate::folha::use_foco_no_erro("novo-destino", erro);
    let mut segredos = use_context::<Signal<Segredos>>();
    let mut enviando = use_signal(|| false);
    let criar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let n = NovoDestino {
            nome: nome().trim().to_string(),
            url: url().trim().to_string(),
            eventos: eventos(),
            com_contato: contato(),
            rede_interna: interna(),
        };
        match api
            .gravar_e::<DestinoCriado, _>(Metodo::Post, "/saidas", &n, "destino-novo-", move |c| {
                let novo = SegredoNovo {
                    nome: c.destino.nome.clone(),
                    segredo: c.segredo.clone(),
                    anterior_ate: None,
                };
                segredos.write().0.insert(Alvo::Destino(c.destino.id), novo);
            })
            .await
        {
            Ok(_) => recarga.write().0 += 1,
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let erro_de = |campo: &str| {
        e.as_ref()
            .and_then(|x| x.do_campo(campo).map(str::to_string))
    };
    rsx! {
        div { class: "cartao", id: "novo-destino", style: "margin-bottom:12px",
            h2 { {t("avisos.novo")} }
            label { class: "campo",
                span { {t("avisos.nome")} }
                input { id: "novo-destino-nome", placeholder: t("avisos.nome_dica"), value: "{nome}", oninput: move |ev| nome.set(ev.value()) }
                if let Some(m) = erro_de("nome") { small { class: "erro-campo", "{m}" } }
            }
            label { class: "campo",
                span { {t("avisos.url")} }
                input { id: "novo-destino-url", inputmode: "url", placeholder: "https://", value: "{url}", oninput: move |ev| url.set(ev.value()) }
                if let Some(m) = erro_de("url") { small { class: "erro-campo", id: "erro-url", "{m}" } }
            }
            Eventos { marcados: eventos, todos: todos.clone(), prefixo: "novo".to_string() }
            if let Some(m) = erro_de("eventos") { small { class: "erro-campo", "{m}" } }
            div { class: "opcoes-destino",
                label { class: "marcar",
                    input { r#type: "checkbox", id: "novo-destino-interna", checked: interna(), onchange: move |ev| interna.set(ev.checked()) }
                    {t("avisos.rede_interna")}
                }
                label { class: "marcar",
                    input { r#type: "checkbox", id: "novo-destino-contato", checked: contato(), onchange: move |ev| contato.set(ev.checked()) }
                    {t("avisos.com_contato")}
                }
            }
            if contato() { p { class: "aviso", id: "aviso-contato", role: "status", {t("avisos.com_contato_aviso")} } }
            div { class: "acoes",
                button {
                    class: "botao cheio",
                    id: "criar-destino",
                    disabled: enviando() || nome().trim().is_empty() || url().trim().is_empty(),
                    onclick: criar,
                    {t("avisos.criar")}
                }
            }
            p { class: "legenda", {t("avisos.nasce_desligado")} }
            if let Some(x) = e.and_then(|x| x.sem_caixa(&["eventos", "nome", "url"])) { Falha { erro: x } }
            for (alvo, s) in segredos.read().recentes(false) {
                Segredo { key: "{alvo:?}", alvo, s }
            }
        }
    }
}

#[component]
fn EditorDestino(d: Destino, todos: Vec<EventoAssinavel>, recarga: Signal<Recarga>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let catalogo = use_context::<Signal<Catalogo>>();
    let id = d.id;
    let rev = d.rev;
    let chave = use_revisao(&format!("destino-{id}"), d.rev);
    let mut nome = use_digitado(format!("{chave}nome"), || d.nome.clone());
    let mut url = use_digitado(format!("{chave}url"), || d.url.clone());
    let eventos = use_digitado(format!("{chave}eventos"), || d.eventos.clone());
    let mut interna = use_digitado(format!("{chave}interna"), || d.rede_interna);
    let mut contato = use_digitado(format!("{chave}contato"), || d.com_contato);
    let mut ativo = use_digitado(format!("{chave}ativo"), || d.ativo);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut teste = use_signal(|| None::<TesteSaida>);
    let mut segredos = use_context::<Signal<Segredos>>();
    let girado = segredos.read().girado(Alvo::Destino(id));
    let mut girando = use_signal(|| false);
    let nome_de_agora = d.nome.clone();
    let mut ver = use_signal(|| false);
    let mut enviando = use_signal(|| false);
    let mut confirmar = use_signal(|| false);
    let original = (
        d.nome.clone(),
        d.url.clone(),
        d.eventos.clone(),
        d.rede_interna,
        d.com_contato,
        d.ativo,
    );
    let mudou = (nome(), url(), eventos(), interna(), contato(), ativo()) != original;

    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let a = AlteraDestino {
            nome: nome().trim().to_string(),
            url: url().trim().to_string(),
            eventos: eventos(),
            com_contato: contato(),
            rede_interna: interna(),
            ativo: ativo(),
            rev,
        };
        match api
            .gravar::<Destino, _>(
                Metodo::Put,
                &format!("/saidas/{id}"),
                &a,
                format!("destino-{id}-"),
            )
            .await
        {
            Ok(_) => recarga.write().0 += 1,
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let testar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        teste.set(None);
        match api
            .enviar::<TesteSaida, _>(Metodo::Post, &format!("/saidas/{id}/testar"), &())
            .await
        {
            Ok(r) => teste.set(Some(r)),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let reenviar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .enviar::<Reenviadas, _>(Metodo::Post, &format!("/saidas/{id}/reenviar"), &())
            .await
        {
            Ok(_) => {}
            Err(e) => erro.set(Some(e)),
        }
        // recusado tambem: a fila pode ter entregue tudo enquanto a tela estava aberta
        recarga.write().0 += 1;
        enviando.set(false);
    };
    let girar = move |_| {
        let nome = nome_de_agora.clone();
        async move {
            if enviando() {
                return;
            }
            enviando.set(true);
            erro.set(None);
            let gravou = move |g: &SegredoGirado| {
                let novo = SegredoNovo {
                    nome,
                    segredo: g.segredo.clone(),
                    anterior_ate: Some(g.anterior_ate.clone()),
                };
                segredos.write().0.insert(Alvo::Destino(id), novo);
                // a revisao mudou por ela mesma: o que digitou no cartao segue junto
                api.seguir_revisao(&format!("destino-{id}"), rev, g.rev);
            };
            match api
                .enviar_e::<SegredoGirado, _>(
                    Metodo::Post,
                    &format!("/saidas/{id}/segredo"),
                    &Revisao { rev },
                    gravou,
                )
                .await
            {
                Ok(_) => recarga.write().0 += 1,
                Err(e) => erro.set(Some(e)),
            }
            girando.set(false);
            enviando.set(false);
        }
    };
    let excluir = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .fazer::<()>(Metodo::Delete, &format!("/saidas/{id}?rev={rev}"), None)
            .await
        {
            Ok(()) => {
                // o segredo por anotar era dele
                segredos.write().0.remove(&Alvo::Destino(id));
                api.esquecer_digitado(&format!("destino-{id}-"));
                recarga.write().0 += 1;
            }
            Err(e) => erro.set(Some(e)),
        }
        confirmar.set(false);
        enviando.set(false);
    };

    let e = erro();
    let erro_de = |campo: &str| {
        e.as_ref()
            .and_then(|x| x.do_campo(campo).map(str::to_string))
    };
    let geral = e
        .clone()
        .and_then(|x| x.sem_caixa(&["eventos", "nome", "url"]));
    let cat = catalogo.read().clone();
    let (classe, rotulo) = situacao(&d);
    rsx! {
        article { class: "cartao canal", id: "destino-{id}", "data-destino": "{id}",
            div { class: "secao",
                div { class: "meio",
                    b { class: "nome-canal", "{d.nome}" }
                    div { class: "legenda quebra", "{d.url}" }
                    div { class: "legenda", "data-pendentes": "{id}", {t("avisos.pendentes").replace("{n}", &d.pendentes.to_string())} }
                }
                span { class: classe, "data-situacao": "{id}", {t(rotulo)} }
            }
            if let Some(m) = d.desligado_motivo.as_deref() {
                p { class: "aviso", "data-motivo": "{id}", role: "status",
                    {cat.texto(&format!("saida.motivo.{m}"))}
                    if let Some(q) = d.desligado_em.as_deref() {
                        " " {t("avisos.desligado_em").replace("{quando}", &format!("{} {}", data(q, eu.fuso_minutos), hora(q, eu.fuso_minutos)))}
                    }
                    " " {t("avisos.religar")}
                }
            }
            if d.nao_entregues > 0 {
                div { class: "aviso", "data-nao-entregues": "{id}", role: "status",
                    {t("avisos.nao_entregues").replace("{n}", &d.nao_entregues.to_string())}
                    " "
                    if d.ativo {
                        button { class: "botao pequeno", "data-reenviar-todas": "{id}", disabled: enviando(), onclick: reenviar, {t("avisos.reenviar_todas")} }
                    } else {
                        {t("avisos.reenviar_ligue")}
                    }
                }
            }
            label { class: "marcar",
                input { r#type: "checkbox", "data-ligado": "{id}", checked: ativo(), onchange: move |ev| ativo.set(ev.checked()) }
                {t("avisos.enviando")}
            }
            if !d.ativo { p { class: "legenda", "data-desligado-nao-guarda": "{id}", {t("avisos.desligado_nao_guarda")} } }
            label { class: "campo",
                span { {t("avisos.nome")} }
                input { "data-nome-destino": "{id}", value: "{nome}", oninput: move |ev| nome.set(ev.value()) }
                if let Some(m) = erro_de("nome") { small { class: "erro-campo", "{m}" } }
            }
            label { class: "campo",
                span { {t("avisos.url")} }
                input { "data-url-destino": "{id}", inputmode: "url", value: "{url}", oninput: move |ev| url.set(ev.value()) }
                if let Some(m) = erro_de("url") { small { class: "erro-campo", "data-erro-url": "{id}", "{m}" } }
            }
            Eventos { marcados: eventos, todos: todos.clone(), prefixo: id.to_string() }
            if let Some(m) = erro_de("eventos") { small { class: "erro-campo", "{m}" } }
            div { class: "opcoes-destino",
                label { class: "marcar",
                    input { r#type: "checkbox", "data-interna": "{id}", checked: interna(), onchange: move |ev| interna.set(ev.checked()) }
                    {t("avisos.rede_interna")}
                }
                label { class: "marcar",
                    input { r#type: "checkbox", "data-contato": "{id}", checked: contato(), onchange: move |ev| contato.set(ev.checked()) }
                    {t("avisos.com_contato")}
                }
            }
            if contato() { p { class: "aviso", role: "status", {t("avisos.com_contato_aviso")} } }
            p { class: "legenda", {t("avisos.como_conferir")} }
            if let Some(x) = geral { Falha { erro: x } }
            if let Some(r) = teste() {
                div { class: if r.ok { "aviso ok" } else { "aviso" }, "data-resultado-teste": "{id}", role: "status",
                    {cat.texto(&r.codigo)}
                    if let Some(n) = r.resposta { " " {t("avisos.resposta").replace("{n}", &n.to_string())} }
                }
            }
            if let Some(s) = girado.clone() {
                Segredo { alvo: Alvo::Destino(id), s }
            }
            div { class: "acoes",
                button { class: "botao cheio", "data-salvar-destino": "{id}", disabled: enviando() || !mudou, onclick: salvar, {t("avisos.salvar")} }
                button { class: "botao", "data-testar-destino": "{id}", disabled: enviando() || mudou, title: if mudou { t("avisos.salve_antes") } else { "" }, onclick: testar, {t("avisos.testar")} }
                button { class: "botao", "data-girar": "{id}", disabled: enviando() || girado.is_some() || girando(), onclick: move |_| girando.set(true), {t("avisos.girar")} }
                button { class: "botao", "data-ver-entregas": "{id}", "aria-expanded": if ver() { "true" } else { "false" }, onclick: move |_| ver.set(!ver()), {t("avisos.entregas")} }
                button { class: "botao perigo", "data-excluir-destino": "{id}", disabled: enviando() || confirmar(), onclick: move |_| confirmar.set(true), {t("avisos.excluir")} }
            }
            if girando() {
                Confirmar {
                    marca: "segredo-{id}",
                    pergunta: t("segredo.girar_pergunta").replace("{nome}", &d.nome),
                    sim: t("avisos.girar"),
                    ocupado: enviando(),
                    desistiu: move |_| girando.set(false),
                    confirmou: girar,
                }
            }
            if confirmar() {
                Confirmar {
                    marca: "destino-{id}",
                    pergunta: t("avisos.excluir_pergunta").replace("{nome}", &d.nome),
                    sim: t("avisos.excluir"),
                    ocupado: enviando(),
                    desistiu: move |_| confirmar.set(false),
                    confirmou: excluir,
                }
            }
            if ver() { Entregas { id, recarga } }
        }
    }
}

/// As tentativas mais novas do destino, com Reenviar na entrega que falhou ou foi cancelada.
#[component]
fn Entregas(id: i64, recarga: Signal<Recarga>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let catalogo = use_context::<Signal<Catalogo>>();
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let lista = use_resource(move || async move {
        recarga();
        api.ler::<Vec<Tentativa>>(&format!("/saidas/{id}/tentativas"))
            .await
    });
    let cat = catalogo.read().clone();
    let estado = lista.read().clone();
    rsx! {
        div { class: "entregas", "data-entregas": "{id}",
            if let Some(x) = erro() { Falha { erro: x } }
            match estado {
                None => rsx! { p { class: "suave", {t("geral.carregando")} } },
                Some(Err(e)) => rsx! { Falha { erro: e } },
                Some(Ok(v)) if v.is_empty() => rsx! { p { class: "suave", "data-sem-entregas": "{id}", {t("avisos.sem_entregas")} } },
                Some(Ok(v)) => rsx! {
                    ul { class: "lista-simples",
                        for x in v {
                            li { "data-tentativa": "{x.id}",
                                span { class: "legenda", "{data(&x.em, eu.fuso_minutos)} {hora(&x.em, eu.fuso_minutos)}" }
                                " · "
                                b { {if x.tipo == "teste" { t("avisos.tipo_teste").to_string() } else { cat.texto(&format!("evento.{}", x.tipo)) }} }
                                " · " {t("avisos.tentativa").replace("{n}", &x.numero.to_string())}
                                " · " {cat.texto(&x.codigo)}
                                if let Some(n) = x.resposta { " (" "{n}" ")" }
                                if x.tipo != "teste" && (x.estado == "falhou" || x.estado == "cancelada") {
                                    " "
                                    button {
                                        class: "botao pequeno",
                                        "data-reenviar": "{x.entrega_id}",
                                        disabled: enviando(),
                                        onclick: move |_| async move {
                                            // com a lista recarregando, este botao ainda e' o da entrega ja' reenviada
                                            if enviando() || !lista.finished() {
                                                return;
                                            }
                                            enviando.set(true);
                                            erro.set(None);
                                            match api.fazer::<()>(Metodo::Post, &format!("/saidas/entregas/{}/reenviar", x.entrega_id), None).await {
                                                Ok(()) => {}
                                                Err(e) => erro.set(Some(e)),
                                            }
                                            // recusado tambem: outra pessoa pode ter reenviado esta ou desligado o destino
                                            recarga.write().0 += 1;
                                            enviando.set(false);
                                        },
                                        {t("avisos.reenviar")}
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn todos() -> Vec<EventoAssinavel> {
        ["pessoa.cadastrada", "negocio.ganho", "tarefa.feita"]
            .iter()
            .map(|t| EventoAssinavel {
                tipo: t.to_string(),
                texto: t.to_string(),
            })
            .collect()
    }

    #[test]
    fn marcar_e_desmarcar_mantem_a_ordem_do_servidor_e_nao_repete() {
        let v = alternar(&[], "tarefa.feita", &todos());
        let v = alternar(&v, "pessoa.cadastrada", &todos());
        assert_eq!(v, vec!["pessoa.cadastrada", "tarefa.feita"]);
        let v = alternar(&v, "tarefa.feita", &todos());
        assert_eq!(v, vec!["pessoa.cadastrada"]);
        assert!(alternar(&v, "pessoa.cadastrada", &todos()).is_empty());
    }

    #[test]
    fn situacao_separa_desligado_sozinho_de_desligado_pelo_administrador() {
        let mut d = Destino {
            id: 1,
            nome: "ERP".into(),
            url: "https://erp.exemplo.com.br/a".into(),
            eventos: vec![],
            com_contato: false,
            rede_interna: false,
            ativo: true,
            desligado_motivo: None,
            desligado_em: None,
            ultimo_sucesso_em: None,
            falhas_seguidas: 0,
            pendentes: 0,
            nao_entregues: 0,
            segredo_anterior_ate: None,
            rev: 1,
            criado_em: String::new(),
        };
        assert_eq!(situacao(&d).1, "avisos.ligado");
        d.ativo = false;
        assert_eq!(situacao(&d).1, "avisos.desligado");
        d.desligado_motivo = Some("removido".into());
        assert_eq!(situacao(&d).1, "avisos.desligado_sozinho");
    }
}
