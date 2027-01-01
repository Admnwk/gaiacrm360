// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A fila de entrada: o que chegou pelo site ou por outro sistema, esperando alguem decidir.
//!
//! Cada entrada nova mostra quem e', como falar com ela, o que escreveu, de que campanha veio e, se parece com uma
//! ficha que ja' existe, qual (mesmo documento, telefone ou e-mail). Decidir: aceitar (vira ficha, com negocio se
//! marcado), juntar a uma ficha, descartar com motivo. "Selecionar" descarta varias de uma vez (spam em rajada). A
//! descartada pode ser reaberta.

use std::collections::BTreeMap;

use crm360_tipos::acesso::Permissao;
use crm360_tipos::entrada::{
    Aceitar, Campanha, Decidida, Descartar, DescartarLote, Entrada, EstadoEntrada, ItemEntrada,
    Juntar, MotivoDescarte,
};
use crm360_tipos::pessoa::{Pagina, Parecida, PessoaResumo, Revisao};
use crm360_tipos::titular::{FichaDoEnvio, PedidoDoEnvio};
use dioxus::prelude::*;

use crate::api::{esperar, use_api, ErroApi, Metodo};
use crate::digitado::{use_digitado, Digitados};
use crate::entrar::Falha;
use crate::formato::{codificar, data, hora};
use crate::textos::t;
use crate::{use_eu, Catalogo, Rota};

/// Quantas entradas a fila traz de uma vez.
pub(crate) const POR_VEZ: i64 = 100;

/// Muda a cada decisao: a fila e o numero do menu releem.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct RecargaEntradas(pub(crate) u32);

/// O endereco da fila do estado.
pub(crate) fn caminho_da_fila(estado: EstadoEntrada) -> String {
    format!("/entradas?estado={}&limite={POR_VEZ}", estado.codigo())
}

/// A campanha em uma linha (origem, meio e nome da campanha), ou `None` sem campanha.
pub(crate) fn campanha_texto(c: &Campanha) -> Option<String> {
    let partes: Vec<&str> = [&c.source, &c.medium, &c.campaign]
        .into_iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    (!partes.is_empty()).then(|| partes.join(" · "))
}

/// O nome do motivo de descarte.
pub(crate) fn nome_do_motivo(m: MotivoDescarte) -> &'static str {
    match m {
        MotivoDescarte::Spam => t("entradas.motivo.spam"),
        MotivoDescarte::Teste => t("entradas.motivo.teste"),
        MotivoDescarte::Repetida => t("entradas.motivo.repetida"),
        MotivoDescarte::ForaDoPerfil => t("entradas.motivo.fora_do_perfil"),
        MotivoDescarte::Outro => t("entradas.motivo.outro"),
    }
}

/// O nome do estado, para as abas.
pub(crate) fn nome_do_estado(e: EstadoEntrada) -> &'static str {
    match e {
        EstadoEntrada::Nova => t("entradas.novas"),
        EstadoEntrada::Aceita => t("entradas.aceitas"),
        EstadoEntrada::Juntada => t("entradas.juntadas"),
        EstadoEntrada::Descartada => t("entradas.descartadas"),
    }
}

/// "Outro" pede o porque; os outros motivos bastam sozinhos.
pub(crate) fn pode_descartar(m: MotivoDescarte, texto: &str) -> bool {
    m != MotivoDescarte::Outro || !texto.trim().is_empty()
}

/// "Mais 1 entrada nova com o mesmo contato" / "Mais N ...".
pub(crate) fn texto_repetidas(n: i64) -> Option<String> {
    match n {
        n if n <= 0 => None,
        1 => Some(t("entradas.repetida_uma").into()),
        n => Some(t("entradas.repetidas").replace("{n}", &n.to_string())),
    }
}

/// O motivo da parecida ("mesmo telefone"), pelo catalogo do servidor.
fn motivo_da_parecida(p: &Parecida, catalogo: &Catalogo) -> String {
    catalogo.texto(&p.motivo)
}

/// As entradas marcadas para descartar de uma vez: o id e a revisao que a tela tinha.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Marcadas(pub(crate) BTreeMap<i64, i64>);

impl Marcadas {
    /// Marca ou desmarca.
    pub(crate) fn alternar(&mut self, id: i64, rev: i64) {
        if self.0.remove(&id).is_none() {
            self.0.insert(id, rev);
        }
    }

    /// O pedido de descarte das marcadas.
    pub(crate) fn lote(&self, motivo: MotivoDescarte, texto: &str) -> DescartarLote {
        DescartarLote {
            itens: self
                .0
                .iter()
                .map(|(id, rev)| ItemEntrada { id: *id, rev: *rev })
                .collect(),
            motivo,
            texto: texto.trim().to_string(),
        }
    }
}

/// O que acabou de ser decidido, para o aviso no topo (com o atalho para a ficha, quando ha').
#[derive(Debug, Clone, PartialEq)]
struct Feito {
    texto: String,
    pessoa_id: Option<i64>,
}

/// O aviso de uma decisao: `chave` do texto, com `{nome}` e `{n}`.
pub(crate) fn texto_do_feito(chave: &str, nome: &str, n: usize) -> String {
    t(chave)
        .replace("{nome}", nome)
        .replace("{n}", &n.to_string())
}

#[component]
pub(crate) fn Entradas() -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_context::<Signal<RecargaEntradas>>();
    let mut aba = use_signal(|| EstadoEntrada::Nova);
    let mut selecionando = use_signal(|| false);
    let mut marcadas = use_signal(Marcadas::default);
    let mut feito = use_signal(|| None::<Feito>);
    let mut aviso_fila = use_signal(|| None::<ErroApi>);
    let fila = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Pagina<Entrada>>(&caminho_da_fila(aba())).await
    });

    if !eu.perfil.pode(Permissao::EntradaTriar) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("entradas.sem_acesso")} }
            }
        };
    }
    let estado = fila.read().clone();
    let novas = aba() == EstadoEntrada::Nova;
    let sel = if selecionando() && novas {
        Some(marcadas)
    } else {
        None
    };

    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("entradas.titulo")} }
                p { class: "suave", {t("entradas.explica")} }
            }
            if eu.perfil.pode(Permissao::EntradaConfigurar) {
                Link { class: "botao contorno pequeno", id: "ir-canais", to: Rota::Canais {}, {t("entradas.canais")} }
            }
        }
        div { class: "chips", role: "radiogroup", "aria-label": t("entradas.quais"),
            for e in EstadoEntrada::TODOS {
                button {
                    class: if aba() == e { "chip ativo" } else { "chip" },
                    id: "aba-{e.codigo()}",
                    role: "radio",
                    "aria-checked": if aba() == e { "true" } else { "false" },
                    onclick: move |_| {
                        aba.set(e);
                        selecionando.set(false);
                        marcadas.set(Marcadas::default());
                        // o aviso era da aba de antes
                        aviso_fila.set(None);
                        feito.set(None);
                    },
                    {nome_do_estado(e)}
                }
            }
        }
        if let Some(f) = feito() {
            Aviso { f, feito }
        }
        if let Some(e) = aviso_fila() {
            div { id: "aviso-fila", Falha { erro: e } }
        }
        match estado {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(p)) => rsx! {
                if novas && !p.itens.is_empty() {
                    div { class: "acoes", style: "margin-bottom:8px",
                        button {
                            class: "botao contorno pequeno",
                            id: "selecionar-entradas",
                            "aria-pressed": if selecionando() { "true" } else { "false" },
                            onclick: move |_| {
                                let novo = !selecionando();
                                selecionando.set(novo);
                                if !novo {
                                    marcadas.set(Marcadas::default());
                                }
                            },
                            if selecionando() { {t("hoje.parar_selecao")} } else { {t("hoje.selecionar")} }
                        }
                    }
                }
                if p.itens.is_empty() {
                    div { class: "cartao vazio", id: "fila-vazia",
                        p { class: "suave",
                            if novas { {t("entradas.vazia")} } else { {t("entradas.vazia_outras")} }
                        }
                    }
                }
                div { class: "grade", id: "fila",
                    for e in p.itens {
                        CartaoEntrada { key: "{e.id}-{e.rev}", e, marcadas: sel, feito, aviso_fila }
                    }
                }
                if p.proxima.is_some() {
                    p { class: "legenda", style: "margin-top:8px", {t("entradas.ha_mais").replace("{n}", &POR_VEZ.to_string())} }
                }
            },
        }
        if sel.is_some() && !marcadas.read().0.is_empty() {
            BarraDescarte { marcadas, selecionando, feito, aviso: aviso_fila }
        }
    }
}

#[component]
fn Aviso(f: Feito, feito: Signal<Option<Feito>>) -> Element {
    rsx! {
        div { class: "aviso ok", id: "aviso-feito", role: "status",
            span { "{f.texto}" }
            if let Some(id) = f.pessoa_id {
                Link { class: "link", id: "abrir-ficha-feita", to: Rota::Ficha { id }, {t("entradas.abrir_ficha")} }
            }
            button { class: "link", onclick: move |_| feito.set(None), {t("geral.fechar")} }
        }
    }
}

/// O que o cartao esta pedindo agora.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pedindo {
    Nada,
    Juntar,
    Descartar,
}

#[component]
fn CartaoEntrada(
    e: Entrada,
    marcadas: Option<Signal<Marcadas>>,
    feito: Signal<Option<Feito>>,
    aviso_fila: Signal<Option<ErroApi>>,
) -> Element {
    let api = use_api();
    let eu = use_eu();
    let catalogo = use_context::<Signal<Catalogo>>();
    let navegador = use_navigator();
    let mut recarga = use_context::<Signal<RecargaEntradas>>();
    let pode_negocio = eu.perfil.pode(Permissao::NegocioEscrever);
    let mut abrir_negocio = use_signal(move || pode_negocio);
    let digitados = use_context::<Signal<Digitados>>();
    let descarte = format!("descarte-{}-", e.id);
    // o motivo que ficou digitado abre o descarte de novo
    let mut pedindo = use_signal(|| {
        if digitados.peek().tem(&descarte) {
            Pedindo::Descartar
        } else {
            Pedindo::Nada
        }
    });
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut parecidas_do_aceite = use_signal(Vec::<Parecida>::new);
    let mut enviando = use_signal(|| false);
    let mut motivo = use_digitado(format!("{descarte}motivo"), || MotivoDescarte::Spam);
    let mut texto_motivo = use_digitado(format!("{descarte}texto"), String::new);
    let mut busca = use_signal(String::new);
    let achadas = use_resource(move || async move {
        let b = busca();
        if b.trim().chars().count() < 2 {
            return Vec::new();
        }
        esperar(300).await;
        api.ler::<Pagina<PessoaResumo>>(&format!("/pessoas?texto={}&limite=6", codificar(b.trim())))
            .await
            .map_err(|e| api.faltou(e))
            .map(|p| p.itens)
            .unwrap_or_default()
    });

    let id = e.id;
    let rev = e.rev;
    let nome = use_signal(|| e.nome.clone());
    // depois de decidir: a fila rele, o aviso diz o que aconteceu; erro fica no cartao
    let decidir = move |caminho: String, corpo: serde_json::Value, aviso: &'static str| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        aviso_fila.set(None);
        match api
            .gravar::<Decidida, _>(Metodo::Post, &caminho, &corpo, format!("descarte-{id}-"))
            .await
        {
            Ok(d) => {
                feito.set(Some(Feito {
                    texto: texto_do_feito(aviso, &nome(), 1),
                    pessoa_id: d.pessoa_id,
                }));
                recarga.write().0 += 1;
            }
            Err(x) if x.codigo == "geral.duplicidade" => {
                parecidas_do_aceite.set(x.parecidas.clone());
                erro.set(Some(x));
            }
            // decidida por outra pessoa ou mudada no meio: a fila rele (este cartao pode sumir), entao o aviso
            // fica no topo da fila
            Err(x) if x.status == 409 && x.codigo != "entrada.documento_divergente" => {
                feito.set(None);
                aviso_fila.set(Some(x));
                recarga.write().0 += 1;
            }
            Err(x) => erro.set(Some(x)),
        }
        enviando.set(false);
    };
    let aceitar = move |ignorar: bool| {
        let corpo = serde_json::to_value(Aceitar {
            rev,
            ignorar_parecidas: ignorar,
            abrir_negocio: abrir_negocio(),
        })
        .unwrap_or_default();
        decidir(
            format!("/entradas/{id}/aceitar"),
            corpo,
            "entradas.virou_ficha",
        )
    };
    let juntar = move |pessoa_id: i64| {
        let corpo = serde_json::to_value(Juntar {
            rev,
            pessoa_id,
            abrir_negocio: abrir_negocio(),
        })
        .unwrap_or_default();
        decidir(
            format!("/entradas/{id}/juntar"),
            corpo,
            "entradas.juntada_a",
        )
    };
    let descartar = move |_| {
        let corpo = serde_json::to_value(Descartar {
            rev,
            motivo: motivo(),
            texto: texto_motivo().trim().to_string(),
        })
        .unwrap_or_default();
        decidir(
            format!("/entradas/{id}/descartar"),
            corpo,
            "entradas.descartada_uma",
        )
    };
    let reabrir = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        let corpo = Revisao { rev };
        match api
            .enviar::<Decidida, _>(Metodo::Post, &format!("/entradas/{id}/reabrir"), &corpo)
            .await
        {
            Ok(_) => {
                feito.set(None);
                recarga.write().0 += 1;
            }
            Err(x) => erro.set(Some(x)),
        }
        enviando.set(false);
    };

    // quem so' mandou o envio tambem pede para ver ou apagar os dados: o pedido se registra numa ficha
    let atende = e.pessoa_id.is_none()
        && eu.perfil.pode(Permissao::TitularAtender)
        && eu.perfil.pode(Permissao::EntradaTriar);
    let mut parecidas_do_pedido = use_signal(Vec::<Parecida>::new);
    let pedir = move |ignorar_parecidas: bool| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .enviar::<FichaDoEnvio, _>(
                Metodo::Post,
                &format!("/entradas/{id}/ficha-do-titular"),
                &PedidoDoEnvio { ignorar_parecidas },
            )
            .await
        {
            Ok(f) => {
                navegador.push(Rota::Ficha { id: f.pessoa_id });
            }
            Err(x) if x.codigo == "geral.duplicidade" => parecidas_do_pedido.set(x.parecidas),
            Err(x) => erro.set(Some(x)),
        }
        enviando.set(false);
    };

    let cat = catalogo.read().clone();
    let quando = format!(
        "{} {}",
        data(&e.recebida_em, eu.fuso_minutos),
        hora(&e.recebida_em, eu.fuso_minutos)
    );
    let campanha = campanha_texto(&e.campanha);
    let repetidas = texto_repetidas(e.repetidas);
    let nova = e.estado == EstadoEntrada::Nova;
    let marcada = marcadas.is_some_and(|m| m.read().0.contains_key(&id));
    let parecidas = if parecidas_do_aceite.read().is_empty() {
        e.parecidas.clone()
    } else {
        parecidas_do_aceite()
    };
    let duplicidade = !parecidas_do_aceite.read().is_empty();
    let lista_achadas = achadas.read().clone().unwrap_or_default();
    let erro_geral = erro().filter(|x| x.codigo != "geral.duplicidade");
    let erro_texto = erro().and_then(|x| x.do_campo("texto").map(str::to_string));

    rsx! {
        article { class: if marcada { "cartao entrada marcada" } else { "cartao entrada" }, id: "entrada-{id}", "data-entrada": "{id}",
            div { class: "secao",
                div { class: "meio",
                    if let Some(mut m) = marcadas {
                        label { class: "marcar",
                            input {
                                r#type: "checkbox",
                                "data-marcar-entrada": "{id}",
                                checked: marcada,
                                onchange: move |_| m.write().alternar(id, rev),
                            }
                            b { class: "nome-entrada", "{e.nome}" }
                        }
                    } else {
                        b { class: "nome-entrada", "{e.nome}" }
                    }
                    div { class: "legenda", "{e.origem_nome} · {quando}" }
                }
                if e.marketing {
                    span { class: "pilula p-cli", title: t("entradas.marketing_explica"), {t("entradas.marketing")} }
                }
            }
            div { class: "contatos-entrada",
                if !e.telefone.is_empty() { div { span { class: "legenda", {t("entradas.telefone")} } " {e.telefone}" } }
                if !e.email.is_empty() { div { span { class: "legenda", {t("entradas.email")} } " {e.email}" } }
                if !e.documento.is_empty() { div { span { class: "legenda", {t("entradas.documento")} } " {e.documento}" } }
                if !e.empresa.is_empty() { div { span { class: "legenda", {t("entradas.empresa")} } " {e.empresa}" } }
            }
            for a in e.avisos.iter() {
                div { class: "aviso pequeno", "data-aviso": "{a}", {cat.texto(a)} }
            }
            if !e.mensagem.is_empty() {
                p { class: "mensagem-entrada", "{e.mensagem}" }
            }
            if let Some(c) = campanha {
                div { class: "pilulas", span { class: "pilula p-tag", "data-campanha": "1", {t("entradas.campanha").replace("{c}", &c)} } }
            }
            if !e.pagina.is_empty() || !e.referencia.is_empty() {
                div { class: "legenda quebra",
                    if !e.pagina.is_empty() { div { {t("entradas.pagina")} " {e.pagina}" } }
                    if !e.referencia.is_empty() { div { {t("entradas.referencia")} " {e.referencia}" } }
                }
            }
            if nova && !parecidas.is_empty() {
                div { class: if duplicidade { "parecidas destaque" } else { "parecidas" }, id: "parecidas-{id}",
                    b { {t("entradas.parece_com")} }
                    for p in parecidas {
                        div { class: "acoes",
                            Link { class: "link", to: Rota::Ficha { id: p.id }, "{p.nome}" }
                            span { class: "legenda", {motivo_da_parecida(&p, &cat)} }
                            button {
                                class: "botao pequeno",
                                "data-juntar-a": "{p.id}",
                                disabled: enviando(),
                                onclick: move |_| juntar(p.id),
                                {t("entradas.juntar_a_esta")}
                            }
                        }
                    }
                    if duplicidade {
                        button {
                            class: "botao contorno pequeno",
                            id: "aceitar-assim-{id}",
                            disabled: enviando(),
                            onclick: move |_| aceitar(true),
                            {t("entradas.e_outra_pessoa")}
                        }
                    }
                }
            }
            if let Some(r) = repetidas.filter(|_| nova) {
                p { class: "legenda", "data-repetidas": "{id}", "{r}" }
            }
            if let Some(x) = erro_geral { Falha { erro: x } }
            match e.estado {
                EstadoEntrada::Nova if marcadas.is_none() => rsx! {
                    match pedindo() {
                        Pedindo::Nada => rsx! {
                            if pode_negocio {
                                label { class: "marcar",
                                    input {
                                        r#type: "checkbox",
                                        id: "abrir-negocio-{id}",
                                        checked: abrir_negocio(),
                                        onchange: move |ev| abrir_negocio.set(ev.checked()),
                                    }
                                    {t("entradas.abrir_negocio")}
                                }
                            }
                            div { class: "acoes",
                                button {
                                    class: "botao cheio",
                                    "data-aceitar": "{id}",
                                    disabled: enviando(),
                                    onclick: move |_| aceitar(false),
                                    {t("entradas.aceitar")}
                                }
                                button {
                                    class: "botao",
                                    "data-juntar": "{id}",
                                    onclick: move |_| pedindo.set(Pedindo::Juntar),
                                    {t("entradas.juntar")}
                                }
                                button {
                                    class: "botao",
                                    "data-descartar": "{id}",
                                    onclick: move |_| pedindo.set(Pedindo::Descartar),
                                    {t("entradas.descartar")}
                                }
                            }
                        },
                        Pedindo::Juntar => rsx! {
                            div { class: "campo",
                                span { {t("entradas.juntar_a_qual")} }
                                input {
                                    id: "busca-juntar-{id}",
                                    autocomplete: "off",
                                    placeholder: t("entradas.busca_dica"),
                                    value: "{busca}",
                                    oninput: move |ev| busca.set(ev.value()),
                                }
                                for p in lista_achadas {
                                    button {
                                        class: "item achada",
                                        "data-achada": "{p.id}",
                                        disabled: enviando(),
                                        onclick: move |_| juntar(p.id),
                                        span { "{p.nome}" }
                                        if !p.fantasia.is_empty() { span { class: "legenda", "{p.fantasia}" } }
                                    }
                                }
                            }
                            div { class: "acoes fim",
                                button { class: "botao", onclick: move |_| { pedindo.set(Pedindo::Nada); busca.set(String::new()); }, {t("geral.cancelar")} }
                            }
                        },
                        Pedindo::Descartar => rsx! {
                            div { class: "chips", role: "radiogroup", "aria-label": t("entradas.por_que"),
                                for m in MotivoDescarte::TODOS {
                                    button {
                                        class: if motivo() == m { "chip ativo" } else { "chip" },
                                        role: "radio",
                                        "data-motivo": "{m.codigo()}",
                                        "aria-checked": if motivo() == m { "true" } else { "false" },
                                        onclick: move |_| motivo.set(m),
                                        {nome_do_motivo(m)}
                                    }
                                }
                            }
                            if motivo() == MotivoDescarte::Outro {
                                label { class: "campo",
                                    span { {t("entradas.porque")} }
                                    input {
                                        id: "motivo-texto-{id}",
                                        value: "{texto_motivo}",
                                        oninput: move |ev| texto_motivo.set(ev.value()),
                                    }
                                    if let Some(m) = erro_texto { small { class: "erro-campo", "{m}" } }
                                }
                            }
                            div { class: "acoes fim",
                                button { class: "botao",
                                    onclick: move |_| {
                                        motivo.set(MotivoDescarte::Spam);
                                        texto_motivo.set(String::new());
                                        pedindo.set(Pedindo::Nada);
                                    },
                                    {t("geral.cancelar")}
                                }
                                button {
                                    class: "botao perigo",
                                    "data-confirmar-descarte": "{id}",
                                    disabled: enviando() || !pode_descartar(motivo(), &texto_motivo()),
                                    onclick: descartar,
                                    {t("entradas.descartar")}
                                }
                            }
                        },
                    }
                },
                EstadoEntrada::Nova => rsx! {},
                EstadoEntrada::Descartada => rsx! {
                    div { class: "secao",
                        span { class: "legenda", "data-motivo-gravado": "{id}",
                            {e.motivo.map(nome_do_motivo).unwrap_or("")}
                            if !e.motivo_texto.is_empty() { ": {e.motivo_texto}" }
                            " · {e.decidida_por}"
                        }
                        button { class: "botao pequeno", "data-reabrir": "{id}", disabled: enviando(), onclick: reabrir, {t("entradas.reabrir")} }
                    }
                },
                EstadoEntrada::Aceita | EstadoEntrada::Juntada => rsx! {
                    div { class: "secao",
                        if let Some(p) = e.pessoa_id {
                            Link { class: "link", to: Rota::Ficha { id: p }, "{e.pessoa_nome}" }
                        }
                        span { class: "legenda", "{e.decidida_por}" }
                    }
                },
            }
            if atende && marcadas.is_none() {
                if parecidas_do_pedido.read().is_empty() {
                    button {
                        class: "link",
                        "data-pedido-do-titular": "{id}",
                        title: t("entradas.pedido_do_titular_explica"),
                        disabled: enviando(),
                        onclick: move |_| pedir(false),
                        {t("entradas.pedido_do_titular")}
                    }
                } else {
                    div { class: "parecidas destaque", id: "parecidas-do-pedido-{id}",
                        b { {t("entradas.pedido_parecidas")} }
                        for p in parecidas_do_pedido() {
                            Link { class: "link", to: Rota::Ficha { id: p.id }, "{p.nome}" }
                        }
                        button {
                            class: "botao contorno pequeno",
                            "data-pedido-outra-pessoa": "{id}",
                            disabled: enviando(),
                            onclick: move |_| pedir(true),
                            {t("entradas.e_outra_pessoa")}
                        }
                    }
                }
            }
        }
    }
}

/// A barra de descartar as marcadas, com o motivo.
#[component]
fn BarraDescarte(
    marcadas: Signal<Marcadas>,
    selecionando: Signal<bool>,
    feito: Signal<Option<Feito>>,
    aviso: Signal<Option<ErroApi>>,
) -> Element {
    let api = use_api();
    let mut recarga = use_context::<Signal<RecargaEntradas>>();
    let mut motivo = use_signal(|| MotivoDescarte::Spam);
    let mut texto = use_signal(String::new);
    let mut enviando = use_signal(|| false);
    let descartar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        aviso.set(None);
        let pedido = marcadas.peek().lote(motivo(), &texto());
        let n = pedido.itens.len();
        match api
            .enviar::<Vec<ItemEntrada>, _>(Metodo::Post, "/entradas/descartar", &pedido)
            .await
        {
            Ok(_) => {
                marcadas.set(Marcadas::default());
                selecionando.set(false);
                feito.set(Some(Feito {
                    texto: texto_do_feito("entradas.descartadas_n", "", n),
                    pessoa_id: None,
                }));
                recarga.write().0 += 1;
            }
            // uma decidida no meio: nada foi descartado; desmarca e rele para a pessoa ver como esta
            Err(e) => {
                if e.status == 409 {
                    marcadas.set(Marcadas::default());
                    recarga.write().0 += 1;
                }
                aviso.set(Some(e));
            }
        }
        enviando.set(false);
    };
    let n = marcadas.read().0.len();
    let rotulo = if n == 1 {
        t("entradas.uma_marcada").to_string()
    } else {
        t("entradas.n_marcadas").replace("{n}", &n.to_string())
    };
    rsx! {
        div { class: "barra-lote", id: "barra-descarte", role: "region", "aria-label": t("entradas.descartar_marcadas"),
            div { class: "secao", b { id: "quantas-entradas", "{rotulo}" } }
            div { class: "chips",
                for m in MotivoDescarte::TODOS {
                    button {
                        class: if motivo() == m { "chip ativo" } else { "chip" },
                        "data-motivo-lote": "{m.codigo()}",
                        onclick: move |_| motivo.set(m),
                        {nome_do_motivo(m)}
                    }
                }
            }
            if motivo() == MotivoDescarte::Outro {
                input {
                    id: "motivo-lote-texto",
                    placeholder: t("entradas.porque"),
                    value: "{texto}",
                    oninput: move |ev| texto.set(ev.value()),
                }
            }
            div { class: "acoes fim",
                button {
                    class: "botao perigo",
                    id: "descartar-marcadas",
                    disabled: enviando() || !pode_descartar(motivo(), &texto()),
                    onclick: descartar,
                    {t("entradas.descartar_marcadas")}
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_fila_pede_o_estado_e_o_limite() {
        assert_eq!(
            caminho_da_fila(EstadoEntrada::Nova),
            "/entradas?estado=nova&limite=100"
        );
        assert_eq!(
            caminho_da_fila(EstadoEntrada::Descartada),
            "/entradas?estado=descartada&limite=100"
        );
    }

    #[test]
    fn campanha_junta_so_o_que_veio() {
        let c = |s: &str, m: &str, n: &str| Campanha {
            source: s.into(),
            medium: m.into(),
            campaign: n.into(),
            term: "tênis".into(),
            content: "banner".into(),
        };
        assert_eq!(
            campanha_texto(&c("google", "cpc", "natal")).as_deref(),
            Some("google · cpc · natal")
        );
        assert_eq!(
            campanha_texto(&c("instagram", " ", "")).as_deref(),
            Some("instagram")
        );
        assert_eq!(campanha_texto(&c("", "", "")), None);
    }

    #[test]
    fn outro_pede_o_porque_e_os_demais_nao() {
        assert!(pode_descartar(MotivoDescarte::Spam, ""));
        assert!(!pode_descartar(MotivoDescarte::Outro, "  "));
        assert!(pode_descartar(MotivoDescarte::Outro, "mudou de cidade"));
    }

    #[test]
    fn repetidas_so_aparece_com_outra_e_no_singular_e_plural() {
        assert_eq!(texto_repetidas(0), None);
        assert_eq!(
            texto_repetidas(1).as_deref(),
            Some("Mais 1 entrada nova com o mesmo contato.")
        );
        assert_eq!(
            texto_repetidas(3).as_deref(),
            Some("Mais 3 entradas novas com o mesmo contato.")
        );
    }

    #[test]
    fn marcar_duas_vezes_desmarca_e_o_lote_leva_a_revisao_que_a_tela_tinha() {
        let mut m = Marcadas::default();
        m.alternar(7, 1);
        m.alternar(3, 2);
        m.alternar(9, 1);
        m.alternar(9, 1);
        let l = m.lote(MotivoDescarte::Outro, "  robô  ");
        assert_eq!(
            l.itens,
            vec![ItemEntrada { id: 3, rev: 2 }, ItemEntrada { id: 7, rev: 1 }]
        );
        assert_eq!(l.texto, "robô");
        assert_eq!(l.motivo, MotivoDescarte::Outro);
    }

    #[test]
    fn o_aviso_diz_o_que_aconteceu_com_quem() {
        assert_eq!(
            texto_do_feito("entradas.virou_ficha", "Ana", 1),
            "Ana agora tem ficha."
        );
        assert_eq!(
            texto_do_feito("entradas.juntada_a", "Ana", 1),
            "Entrada de Ana juntada à ficha."
        );
        assert_eq!(
            texto_do_feito("entradas.descartadas_n", "", 3),
            "3 entradas descartadas."
        );
    }

    #[test]
    fn todo_motivo_e_estado_tem_nome() {
        for m in MotivoDescarte::TODOS {
            assert!(!nome_do_motivo(m).starts_with("entradas."), "{m:?}");
        }
        for e in EstadoEntrada::TODOS {
            assert!(!nome_do_estado(e).starts_with("entradas."), "{e:?}");
        }
    }
}
