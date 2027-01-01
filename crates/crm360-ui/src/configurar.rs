// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A configuracao do funil: funis, etapas e motivos de perda (so' quem configura).
//!
//! A ordem das etapas muda por botoes "subir" e "descer": o mesmo gesto no teclado, no toque e no mouse. Arquivar uma
//! etapa tenta sem destino; se o servidor responde que ha' negocio aberto nela, a tela pede para onde eles vao e
//! tenta de novo. Toda gravacao leva a revisao que a tela carregou; conflito recarrega a tela.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::negocio::{
    AlteraEtapa, AlteraFunil, Etapa, Funil, MotivoEntrada, MotivoPerda, NovaEtapa, NovoFunil,
    OrdemEtapas,
};
use dioxus::prelude::*;
use serde_json::Value;

use crate::api::{use_api, ErroApi, Metodo};
use crate::confirmar::Confirmar;
use crate::digitado::{use_digitado, use_revisao, Digitados};
use crate::entrar::Falha;
use crate::negocio::RecargaNegocios;
use crate::textos::t;
use crate::{use_eu, Rota};

/// Dias de "parado" aceitos numa etapa.
const DIAS_MAX: i64 = 365;

/// A ordem nova com a etapa `id` trocada de lugar com a vizinha (`para_cima` = com a de antes). `None` se ja' esta
/// na ponta ou nao esta na lista.
pub(crate) fn trocar_ordem(ids: &[i64], id: i64, para_cima: bool) -> Option<Vec<i64>> {
    let i = ids.iter().position(|x| *x == id)?;
    let j = if para_cima {
        i.checked_sub(1)?
    } else {
        Some(i + 1).filter(|j| *j < ids.len())?
    };
    let mut v = ids.to_vec();
    v.swap(i, j);
    Some(v)
}

/// As etapas digitadas, uma por linha: sem espacos nas pontas e sem linha vazia.
pub(crate) fn etapas_digitadas(texto: &str) -> Vec<String> {
    texto
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect()
}

/// Os dias digitados: vazio = 0 (nunca parado); de 0 a 365; o resto, nada.
pub(crate) fn dias_digitados(texto: &str) -> Option<i64> {
    let t = texto.trim();
    if t.is_empty() {
        return Some(0);
    }
    t.parse::<i64>().ok().filter(|d| (0..=DIAS_MAX).contains(d))
}

/// `true` se o servidor recusou o arquivamento porque a etapa tem negocio aberto (pede o destino).
pub(crate) fn pede_destino(e: &ErroApi) -> bool {
    e.campos
        .iter()
        .any(|c| c.campo == "destino" && c.codigo == "funil.etapa_com_negocios")
}

#[component]
pub(crate) fn Configurar() -> Element {
    let eu = use_eu();
    if !eu.perfil.pode(Permissao::FunilConfigurar) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px", id: "sem-permissao",
                h2 { {t("config.sem_permissao")} }
                Link { class: "botao cheio", to: Rota::Funil {}, {t("casca.funil")} }
            }
        };
    }
    rsx! { Conteudo {} }
}

#[component]
fn Conteudo() -> Element {
    let api = use_api();
    let mut recarga = use_signal(|| 0_u32);
    let mut recarga_quadro = use_context::<Signal<RecargaNegocios>>();
    let mut escolhido = use_signal(|| None::<i64>);
    let funis = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Vec<Funil>>("/funis").await
    });
    let motivos = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Vec<MotivoPerda>>("/motivos-perda").await
    });
    // toda gravacao recarrega esta tela e o quadro
    let mut mudou = move |_: ()| {
        recarga += 1;
        recarga_quadro.write().0 += 1;
    };

    let lista = match &*funis.read() {
        Some(Ok(v)) => v.clone(),
        Some(Err(e)) => {
            return rsx! { div { class: "cartao", style: "margin-top:8px", Falha { erro: e.clone() } } }
        }
        None => {
            return rsx! { div { class: "cartao suave", style: "margin-top:8px", {t("geral.carregando")} } }
        }
    };
    let atual = escolhido()
        .and_then(|id| lista.iter().find(|f| f.id == id))
        .or(lista.first())
        .cloned();
    let lista_motivos = motivos.read().clone();

    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("config.titulo")} }
                span { class: "suave", {t("config.explica")} }
            }
            Link { class: "botao", id: "voltar-quadro", to: Rota::Funil {}, {t("config.ver_quadro")} }
        }
        div { class: "chips", role: "tablist", id: "funis",
            for f in lista.iter().cloned() {
                button {
                    class: if atual.as_ref().is_some_and(|a| a.id == f.id) { "chip ativo" } else { "chip" },
                    role: "tab",
                    "aria-selected": if atual.as_ref().is_some_and(|a| a.id == f.id) { "true" } else { "false" },
                    "data-funil": "{f.id}",
                    onclick: move |_| escolhido.set(Some(f.id)),
                    "{f.nome}"
                }
            }
        }
        div { class: "grade g2", style: "margin-top:4px",
            div { class: "grade",
                if let Some(f) = atual {
                    // a chave troca o editor junto com o funil (e com a revisao: gravou, recomeca do que o servidor tem)
                    for f in [f] {
                        EditorDoFunil { key: "{f.id}-{f.rev}", f, mudou, ao_arquivar: move |_| { escolhido.set(None); mudou(()); } }
                    }
                }
            }
            div { class: "grade",
                NovoFunilForm { ao_criar: move |id: i64| { escolhido.set(Some(id)); mudou(()); } }
                Motivos { lista: lista_motivos, mudou }
            }
        }
    }
}

/// O que o servidor respondeu ao gravar, para a tela.
fn erro_de(e: &Option<ErroApi>, campo: &str) -> Option<String> {
    e.as_ref()
        .and_then(|e| e.do_campo(campo))
        .map(str::to_string)
}

#[component]
fn EditorDoFunil(f: Funil, mudou: Callback<()>, ao_arquivar: Callback<()>) -> Element {
    let api = use_api();
    let chave = use_revisao(&format!("funil-{}", f.id), f.rev);
    let mut nome = use_digitado(format!("{chave}nome"), || f.nome.clone());
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let mut confirmando = use_signal(|| false);
    let id = f.id;
    let rev = f.rev;
    let ids: Vec<i64> = f.etapas.iter().map(|e| e.id).collect();
    let nome_gravado = f.nome.clone();

    let renomear = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let pedido = AlteraFunil { nome: nome(), rev };
        match api
            .gravar_sem_corpo(
                Metodo::Put,
                &format!("/funis/{id}"),
                &pedido,
                format!("funil-{id}-"),
            )
            .await
        {
            Ok(()) => mudou.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let arquivar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .fazer::<()>(Metodo::Delete, &format!("/funis/{id}?rev={rev}"), None)
            .await
        {
            Ok(()) => ao_arquivar.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };

    let e = erro();
    let erro_nome = erro_de(&e, "nome");
    let erro_funil = erro_de(&e, "funil");
    let geral = e.clone().and_then(|e| e.sem_caixa(&["nome", "funil"]));
    let outras: Vec<(i64, String)> = f.etapas.iter().map(|x| (x.id, x.nome.clone())).collect();
    let n = f.etapas.len();

    rsx! {
        div { class: "cartao", id: "editor-funil",
            h2 { {t("config.funil")} }
            div { class: "linha-campo",
                label { class: "campo",
                    span { {t("config.nome_funil")} }
                    input { id: "nome-funil", value: "{nome}", oninput: move |ev| nome.set(ev.value()) }
                    if let Some(m) = erro_nome { small { class: "erro-campo", "{m}" } }
                }
                button {
                    class: "botao",
                    id: "renomear-funil",
                    disabled: enviando() || nome().trim() == nome_gravado || nome().trim().is_empty(),
                    onclick: renomear,
                    {t("config.salvar")}
                }
            }
            if let Some(e) = geral {
                Falha { erro: e }
            }
        }
        div { class: "cartao", id: "etapas",
            h2 { {t("config.etapas")} }
            p { class: "legenda", {t("config.etapas_explica")} }
            for (i, etapa) in f.etapas.iter().cloned().enumerate() {
                LinhaEtapa {
                    key: "{etapa.id}-{etapa.rev}-{rev}",
                    etapa: etapa.clone(),
                    funil_id: id,
                    funil_rev: rev,
                    ordem: ids.clone(),
                    primeira: i == 0,
                    ultima: i + 1 == n,
                    outras: outras.iter().filter(|(x, _)| *x != etapa.id).cloned().collect::<Vec<_>>(),
                    mudou,
                }
            }
            NovaEtapaForm { funil_id: id, mudou }
        }
        div { class: "perigo-zona",
            if confirmando() {
                div { class: "cartao", id: "confirmar-arquivar-funil",
                    p { {t("config.arquivar_funil_pergunta").replace("{nome}", &f.nome)} }
                    div { class: "acoes fim",
                        button { class: "botao", onclick: move |_| confirmando.set(false), {t("geral.cancelar")} }
                        button { class: "botao perigo", id: "confirmar-arquivar-funil-sim", disabled: enviando(), onclick: arquivar, {t("config.arquivar")} }
                    }
                }
            } else {
                button { class: "botao contorno", id: "arquivar-funil", onclick: move |_| confirmando.set(true), {t("config.arquivar_funil")} }
            }
            if let Some(m) = erro_funil {
                small { class: "erro-campo", id: "erro-arquivar-funil", "{m}" }
            }
        }
    }
}

#[component]
fn LinhaEtapa(
    etapa: Etapa,
    funil_id: i64,
    funil_rev: i64,
    ordem: Vec<i64>,
    primeira: bool,
    ultima: bool,
    outras: Vec<(i64, String)>,
    mudou: Callback<()>,
) -> Element {
    let api = use_api();
    let chave = use_revisao(&format!("etapa-{}", etapa.id), etapa.rev);
    let mut nome = use_digitado(format!("{chave}nome"), || etapa.nome.clone());
    let mut dias = use_digitado(format!("{chave}dias"), || etapa.dias_parado.to_string());
    let mut arquivando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let mut destino = use_signal(|| None::<i64>);
    let mut pedindo_destino = use_signal(|| false);
    let id = etapa.id;
    let rev = etapa.rev;
    let gravado = (etapa.nome.clone(), etapa.dias_parado);

    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        let Some(d) = dias_digitados(&dias()) else {
            erro.set(Some(ErroApi {
                campos: vec![crm360_tipos::erro::ErroCampo {
                    campo: "dias_parado".into(),
                    codigo: "funil.dias_invalidos".into(),
                    mensagem: t("config.dias_invalidos").into(),
                }],
                ..Default::default()
            }));
            return;
        };
        enviando.set(true);
        erro.set(None);
        let pedido = AlteraEtapa {
            nome: nome(),
            dias_parado: d,
            rev,
        };
        match api
            .gravar_sem_corpo(
                Metodo::Put,
                &format!("/etapas/{id}"),
                &pedido,
                format!("etapa-{id}-"),
            )
            .await
        {
            Ok(()) => mudou.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    // em sinal: o "mover" vai para dois botoes e precisa ser copiavel
    let ordem = use_signal(|| ordem.clone());
    let mover = move |para_cima: bool| {
        let ordem = ordem.peek().clone();
        async move {
            let Some(nova) = trocar_ordem(&ordem, id, para_cima) else {
                return;
            };
            if enviando() {
                return;
            }
            enviando.set(true);
            erro.set(None);
            let pedido = OrdemEtapas {
                etapas: nova,
                rev: funil_rev,
            };
            match api
                .fazer(
                    Metodo::Put,
                    &format!("/funis/{funil_id}/ordem"),
                    Some(&pedido),
                )
                .await
            {
                Ok(()) => mudou.call(()),
                Err(e) => erro.set(Some(e)),
            }
            enviando.set(false);
        }
    };
    let arquivar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let alvo = match destino() {
            Some(d) => format!("/etapas/{id}?rev={rev}&destino={d}"),
            None => format!("/etapas/{id}?rev={rev}"),
        };
        match api.fazer::<()>(Metodo::Delete, &alvo, None).await {
            Ok(()) => {
                api.esquecer_digitado(&format!("etapa-{id}-"));
                mudou.call(());
            }
            Err(e) if pede_destino(&e) => {
                pedindo_destino.set(true);
                erro.set(Some(e));
            }
            Err(e) => erro.set(Some(e)),
        }
        arquivando.set(false);
        enviando.set(false);
    };

    let e = erro();
    let erro_nome = erro_de(&e, "nome");
    let erro_dias = erro_de(&e, "dias_parado");
    let erro_destino = erro_de(&e, "destino");
    let erro_etapa = erro_de(&e, "etapa");
    let geral = e
        .clone()
        .and_then(|e| e.sem_caixa(&["nome", "dias_parado", "destino", "etapa"]));
    let alterado = nome().trim() != gravado.0 || dias_digitados(&dias()) != Some(gravado.1);

    rsx! {
        div { class: "linha-ed etapa-config", "data-etapa-config": "{id}",
            div { class: "lado-a-lado",
                label { class: "campo",
                    span { {t("config.nome_etapa")} }
                    input { class: "nome-etapa", value: "{nome}", oninput: move |ev| nome.set(ev.value()) }
                    if let Some(m) = erro_nome { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("config.dias_parado")} }
                    input { class: "dias-etapa", inputmode: "numeric", value: "{dias}", oninput: move |ev| dias.set(ev.value()) }
                    if let Some(m) = erro_dias { small { class: "erro-campo", "{m}" } }
                }
            }
            div { class: "acoes",
                button {
                    class: "botao cheio pequeno salvar-etapa",
                    disabled: enviando() || !alterado,
                    onclick: salvar,
                    {t("config.salvar")}
                }
                button {
                    class: "botao pequeno subir",
                    "aria-label": t("config.subir").replace("{etapa}", &etapa.nome),
                    disabled: enviando() || primeira,
                    onclick: move |_| { spawn(mover(true)); },
                    {t("config.subir_curto")}
                }
                button {
                    class: "botao pequeno descer",
                    "aria-label": t("config.descer").replace("{etapa}", &etapa.nome),
                    disabled: enviando() || ultima,
                    onclick: move |_| { spawn(mover(false)); },
                    {t("config.descer_curto")}
                }
                if !pedindo_destino() {
                    button { class: "botao contorno pequeno arquivar-etapa", disabled: enviando() || arquivando(), onclick: move |_| arquivando.set(true), {t("config.arquivar")} }
                }
            }
            if arquivando() {
                Confirmar {
                    marca: "etapa-{id}",
                    pergunta: t("config.arquivar_etapa_pergunta").replace("{nome}", &etapa.nome),
                    sim: t("config.arquivar"),
                    ocupado: enviando(),
                    desistiu: move |_| arquivando.set(false),
                    confirmou: arquivar,
                }
            }
            if pedindo_destino() {
                div { class: "aviso destino-etapa",
                    div { style: "flex:1",
                        label { class: "campo", style: "margin:0",
                            span { {erro_destino.unwrap_or_default()} }
                            select {
                                class: "destino",
                                onchange: move |ev| destino.set(ev.value().parse().ok()),
                                option { value: "", {t("config.escolha_destino")} }
                                for (oid, onome) in outras {
                                    option { value: "{oid}", "{onome}" }
                                }
                            }
                        }
                        div { class: "acoes", style: "margin-top:8px",
                            button { class: "botao pequeno", onclick: move |_| { pedindo_destino.set(false); destino.set(None); erro.set(None); }, {t("geral.cancelar")} }
                            button { class: "botao perigo pequeno arquivar-mover", disabled: enviando() || destino().is_none(), onclick: move |_| arquivar(()), {t("config.arquivar_mover")} }
                        }
                    }
                }
            }
            if let Some(m) = erro_etapa {
                small { class: "erro-campo erro-etapa", "{m}" }
            }
            if let Some(e) = geral {
                Falha { erro: e }
            }
        }
    }
}

#[component]
fn NovaEtapaForm(funil_id: i64, mudou: Callback<()>) -> Element {
    let api = use_api();
    let mut nome = use_digitado(format!("etapa-nova-{funil_id}-nome"), String::new);
    let mut dias = use_digitado(format!("etapa-nova-{funil_id}-dias"), || "7".to_string());
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let criar = move |_| async move {
        if enviando() {
            return;
        }
        let Some(d) = dias_digitados(&dias()) else {
            return;
        };
        enviando.set(true);
        erro.set(None);
        let pedido = NovaEtapa {
            nome: nome(),
            dias_parado: d,
        };
        match api
            .gravar::<Value, _>(
                Metodo::Post,
                &format!("/funis/{funil_id}/etapas"),
                &pedido,
                format!("etapa-nova-{funil_id}-"),
            )
            .await
        {
            Ok(_) => mudou.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let dias_ok = dias_digitados(&dias()).is_some();
    rsx! {
        div { class: "linha-ed", id: "nova-etapa",
            div { class: "rotulo", {t("config.nova_etapa")} }
            div { class: "lado-a-lado",
                label { class: "campo",
                    span { {t("config.nome_etapa")} }
                    input { id: "nova-etapa-nome", value: "{nome}", oninput: move |ev| nome.set(ev.value()) }
                    if let Some(m) = erro_de(&e, "nome") { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("config.dias_parado")} }
                    input { id: "nova-etapa-dias", inputmode: "numeric", value: "{dias}", oninput: move |ev| dias.set(ev.value()) }
                    if !dias_ok { small { class: "erro-campo", {t("config.dias_invalidos")} } }
                }
            }
            if let Some(x) = e.and_then(|e| e.sem_caixa(&["nome"])) { Falha { erro: x } }
            button {
                class: "botao cheio",
                id: "criar-etapa",
                disabled: enviando() || nome().trim().is_empty() || !dias_ok,
                onclick: criar,
                {t("config.criar_etapa")}
            }
        }
    }
}

/// O que nasceu (resposta sem o numero dele e' resposta que nao se le, nao o funil 0).
#[derive(serde::Deserialize)]
struct Criado {
    id: i64,
}

#[component]
fn NovoFunilForm(ao_criar: EventHandler<i64>) -> Element {
    let api = use_api();
    let digitados = use_context::<Signal<Digitados>>();
    // o que ficou digitado abre o formulario de novo
    let mut aberto = use_signal(|| digitados.peek().tem("funil-novo-"));
    let mut nome = use_digitado("funil-novo-nome", String::new);
    let mut etapas = use_digitado("funil-novo-etapas", String::new);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let criar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let pedido = NovoFunil {
            nome: nome(),
            etapas: etapas_digitadas(&etapas()),
        };
        match api
            .gravar::<Criado, _>(Metodo::Post, "/funis", &pedido, "funil-novo-")
            .await
        {
            Ok(c) => {
                aberto.set(false);
                ao_criar.call(c.id);
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let lista = etapas_digitadas(&etapas());
    let geral = e
        .clone()
        .and_then(|e| e.sem_caixa(&["nome", "etapas", "etapas.*"]));
    // o erro de uma etapa vem como `etapas.N`: mostra junto da caixa, com o nome da linha
    let erro_etapas = e.as_ref().and_then(|e| {
        e.campos
            .iter()
            .find(|c| c.campo.starts_with("etapas"))
            .map(|c| {
                let linha = c
                    .campo
                    .strip_prefix("etapas.")
                    .and_then(|n| n.parse::<usize>().ok())
                    .and_then(|n| lista.get(n).cloned());
                match linha {
                    Some(l) => format!("{l}: {}", c.mensagem),
                    None => c.mensagem.clone(),
                }
            })
    });
    rsx! {
        div { class: "cartao", id: "novo-funil",
            div { class: "secao",
                h2 { {t("config.novo_funil")} }
                if !aberto() {
                    button { class: "botao contorno pequeno", id: "abrir-novo-funil", onclick: move |_| aberto.set(true), {t("config.criar")} }
                }
            }
            if aberto() {
                label { class: "campo",
                    span { {t("config.nome_funil")} }
                    input { id: "novo-funil-nome", value: "{nome}", placeholder: t("config.nome_funil_dica"), oninput: move |ev| nome.set(ev.value()) }
                    if let Some(m) = erro_de(&e, "nome") { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("config.etapas_uma_por_linha")} }
                    textarea { id: "novo-funil-etapas", rows: "4", value: "{etapas}", placeholder: t("config.etapas_dica"), oninput: move |ev| etapas.set(ev.value()) }
                    if let Some(m) = erro_etapas { small { class: "erro-campo", "{m}" } }
                }
                if let Some(e) = geral {
                    Falha { erro: e }
                }
                div { class: "acoes fim",
                    button { class: "botao", onclick: move |_| { nome.set(String::new()); etapas.set(String::new()); aberto.set(false); }, {t("geral.cancelar")} }
                    button {
                        class: "botao cheio",
                        id: "criar-funil",
                        disabled: enviando() || nome().trim().is_empty() || lista.is_empty(),
                        onclick: criar,
                        {t("config.criar")}
                    }
                }
            }
        }
    }
}

#[component]
fn Motivos(lista: Option<Result<Vec<MotivoPerda>, ErroApi>>, mudou: Callback<()>) -> Element {
    let api = use_api();
    let mut novo = use_digitado("motivo-novo-novo", String::new);
    let mut pede = use_digitado("motivo-novo-pede", || false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let criar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let pedido = MotivoEntrada {
            nome: novo(),
            pede_texto: pede(),
            ativo: true,
        };
        match api
            .gravar::<Value, _>(Metodo::Post, "/motivos-perda", &pedido, "motivo-novo-")
            .await
        {
            Ok(_) => mudou.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    rsx! {
        div { class: "cartao", id: "motivos",
            h2 { {t("config.motivos")} }
            p { class: "legenda", {t("config.motivos_explica")} }
            if let Some(Err(e)) = lista.clone() { Falha { erro: e } }
            for m in lista.and_then(Result::ok).into_iter().flatten() {
                LinhaMotivo { key: "{m.id}-{m.nome}-{m.ativo}-{m.pede_texto}", m, mudou }
            }
            div { class: "linha-ed", id: "novo-motivo",
                label { class: "campo",
                    span { {t("config.novo_motivo")} }
                    input { id: "novo-motivo-nome", value: "{novo}", oninput: move |ev| novo.set(ev.value()) }
                    if let Some(m) = erro_de(&e, "nome") { small { class: "erro-campo", "{m}" } }
                }
                label { class: "marcar",
                    input { r#type: "checkbox", id: "novo-motivo-pede", checked: pede(), onchange: move |ev| pede.set(ev.checked()) }
                    span { {t("config.pede_texto")} }
                }
                if let Some(x) = e.and_then(|e| e.sem_caixa(&["nome"])) { Falha { erro: x } }
                button { class: "botao cheio", id: "criar-motivo", disabled: enviando() || novo().trim().is_empty(), onclick: criar, {t("config.criar_motivo")} }
            }
        }
    }
}

#[component]
fn LinhaMotivo(m: MotivoPerda, mudou: Callback<()>) -> Element {
    let api = use_api();
    let mut nome = use_signal(|| m.nome.clone());
    let mut pede = use_signal(|| m.pede_texto);
    let mut ativo = use_signal(|| m.ativo);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let id = m.id;
    let alterado = nome().trim() != m.nome || pede() != m.pede_texto || ativo() != m.ativo;
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let pedido = MotivoEntrada {
            nome: nome(),
            pede_texto: pede(),
            ativo: ativo(),
        };
        match api
            .fazer(Metodo::Put, &format!("/motivos-perda/{id}"), Some(&pedido))
            .await
        {
            Ok(()) => mudou.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    rsx! {
        div { class: if m.ativo { "linha-ed motivo-config" } else { "linha-ed motivo-config inativo" }, "data-motivo": "{id}",
            label { class: "campo",
                span { class: "so-leitor", {t("config.nome_motivo")} }
                input { class: "nome-motivo", value: "{nome}", oninput: move |ev| nome.set(ev.value()) }
                if let Some(msg) = erro_de(&e, "nome") { small { class: "erro-campo", "{msg}" } }
            }
            div { class: "acoes",
                label { class: "marcar",
                    input { r#type: "checkbox", class: "pede", checked: pede(), onchange: move |ev| pede.set(ev.checked()) }
                    span { {t("config.pede_texto")} }
                }
                label { class: "marcar",
                    input { r#type: "checkbox", class: "ativo", checked: ativo(), onchange: move |ev| ativo.set(ev.checked()) }
                    span { {t("config.ativo")} }
                }
                button { class: "botao cheio pequeno salvar-motivo", disabled: enviando() || !alterado, onclick: salvar, {t("config.salvar")} }
            }
            if let Some(msg) = erro_de(&e, "ativo") { small { class: "erro-campo", "{msg}" } }
            if let Some(err) = e.and_then(|e| e.sem_caixa(&["nome", "ativo"])) {
                Falha { erro: err }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn trocar_a_ordem_com_a_vizinha_e_nada_na_ponta() {
        let ids = [10, 20, 30];
        assert_eq!(trocar_ordem(&ids, 20, true), Some(vec![20, 10, 30]));
        assert_eq!(trocar_ordem(&ids, 20, false), Some(vec![10, 30, 20]));
        assert_eq!(trocar_ordem(&ids, 10, true), None);
        assert_eq!(trocar_ordem(&ids, 30, false), None);
        assert_eq!(trocar_ordem(&ids, 99, true), None);
        assert_eq!(trocar_ordem(&[], 1, false), None);
    }

    #[test]
    fn etapas_uma_por_linha_sem_vazias_nem_espacos_sobrando() {
        assert_eq!(
            etapas_digitadas("  Visita \n\n Proposta   enviada\r\n  \nContrato"),
            ["Visita", "Proposta enviada", "Contrato"]
        );
        assert!(etapas_digitadas(" \n \n").is_empty());
    }

    #[test]
    fn dias_de_zero_a_365_e_vazio_e_zero() {
        assert_eq!(dias_digitados(""), Some(0));
        assert_eq!(dias_digitados(" 7 "), Some(7));
        assert_eq!(dias_digitados("0"), Some(0));
        assert_eq!(dias_digitados("365"), Some(365));
        assert_eq!(dias_digitados("366"), None);
        assert_eq!(dias_digitados("-1"), None);
        assert_eq!(dias_digitados("sete"), None);
    }

    #[test]
    fn so_o_erro_de_negocio_aberto_pede_o_destino() {
        let erro = |campo: &str, codigo: &str| ErroApi {
            status: 422,
            campos: vec![crm360_tipos::erro::ErroCampo {
                campo: campo.into(),
                codigo: codigo.into(),
                mensagem: String::new(),
            }],
            ..Default::default()
        };
        assert!(pede_destino(&erro("destino", "funil.etapa_com_negocios")));
        assert!(!pede_destino(&erro("destino", "funil.destino_invalido")));
        assert!(!pede_destino(&erro("etapa", "funil.ultima_etapa")));
    }
}
