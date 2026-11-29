// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A interface do gaiacrm360. So' conversa com `/api/v1` e usa os mesmos tipos do servidor (`crm360-tipos`).
//!
//! A entrada e a troca de senha nao sao telas com endereco: a casca as mostra no lugar da tela pedida, entao
//! depois de entrar a pessoa continua onde estava (e nao existe endereco de volta para alguem forjar).

mod anexos;
mod api;
mod backup;
mod canais;
mod configurar;
mod consentimento;
mod consulta;
mod edicao;
mod entradas;
mod entrar;
mod extras;
mod ficha;
mod formato;
mod funil;
mod hoje;
mod icones;
mod importar;
mod incidente;
mod mesclar;
mod negocio;
mod novo;
mod pessoas;
mod saidas;
mod tarefa;
mod textos;
mod titular;
mod trilha;

use std::collections::BTreeMap;

use crm360_tipos::acesso::{Eu, Permissao};
use dioxus::prelude::*;

use api::{use_api, Api, Metodo, Situacao};
use backup::Backup;
use canais::Canais;
use configurar::Configurar;
use consentimento::Finalidades;
use consulta::ConsultaExterna;
use edicao::Editar;
use entradas::Entradas;
use extras::ConfigurarCampos;
use ficha::Ficha;
use funil::Funil;
use hoje::Hoje;
use importar::Importar;
use incidente::{IncidenteDetalhe, Livro};
use mesclar::Mesclar;
use negocio::Negocio;
use pessoas::Pessoas;
use saidas::Avisos;
use textos::t;
use titular::Titular;
use trilha::{Trilha, TrilhaDaFicha};

const TOKENS: &str = include_str!(concat!(env!("OUT_DIR"), "/tokens.css"));
const ESTILO: &str = include_str!("../assets/app.css");

pub(crate) use rota::Rota;

/// As rotas. Em modulo proprio porque o derive do roteador gera um ramo inalcancavel para a rota que pega o resto
/// do endereco, e o aviso so' se cala no modulo inteiro.
#[allow(unreachable_code)]
mod rota {
    use super::{
        Avisos, Backup, Canais, Casca, Configurar, ConfigurarCampos, ConsultaExterna, Editar,
        Entradas, Ficha, Finalidades, Funil, Hoje, Importar, IncidenteDetalhe, Livro, Mesclar,
        NaoEncontrado, Negocio, Pessoas, Titular, Trilha, TrilhaDaFicha,
    };
    use dioxus::prelude::*;

    #[derive(Routable, Clone, PartialEq)]
    pub(crate) enum Rota {
        #[layout(Casca)]
        #[route("/")]
        Hoje {},
        #[route("/pessoas")]
        Pessoas {},
        #[route("/pessoas/:id")]
        Ficha { id: i64 },
        #[route("/pessoas/:id/editar")]
        Editar { id: i64 },
        #[route("/importar")]
        Importar {},
        #[route("/campos")]
        ConfigurarCampos {},
        #[route("/pessoas/:id/mesclar")]
        Mesclar { id: i64 },
        #[route("/funil")]
        Funil {},
        #[route("/funil/configurar")]
        Configurar {},
        #[route("/negocios/:id")]
        Negocio { id: i64 },
        #[route("/entradas")]
        Entradas {},
        #[route("/entradas/canais")]
        Canais {},
        #[route("/entradas/avisos")]
        Avisos {},
        #[route("/entradas/consulta")]
        ConsultaExterna {},
        #[route("/backup")]
        Backup {},
        #[route("/finalidades")]
        Finalidades {},
        #[route("/titular")]
        Titular {},
        #[route("/incidentes")]
        Livro {},
        #[route("/incidentes/:id")]
        IncidenteDetalhe { id: i64 },
        #[route("/trilha")]
        Trilha {},
        #[route("/trilha/pessoa/:id")]
        TrilhaDaFicha { id: i64 },
        #[route("/:..resto")]
        NaoEncontrado { resto: Vec<String> },
    }
}

/// O catalogo de mensagens do servidor (texto dos eventos), carregado na primeira carga.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Catalogo(pub(crate) BTreeMap<String, String>);

impl Catalogo {
    /// O texto do codigo; sem ele no catalogo, o proprio codigo.
    pub(crate) fn texto(&self, codigo: &str) -> String {
        self.0.get(codigo).cloned().unwrap_or_else(|| codigo.into())
    }
}

/// A folha de cadastro rapido esta aberta.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct FolhaAberta(pub(crate) bool);

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    let situacao = use_context_provider(|| Signal::new(Situacao::Conferindo));
    let mut catalogo = use_context_provider(|| Signal::new(Catalogo::default()));
    let api = use_context_provider(|| Api::nova(situacao));
    use_context_provider(|| Signal::new(novo::Rascunho::default()));
    use_context_provider(|| Signal::new(edicao::Rascunhos::default()));
    // o filtro da lista mora acima das telas: voltar da ficha encontra a lista como estava
    use_context_provider(|| Signal::new(pessoas::Filtro::default()));
    use_context_provider(|| Signal::new(FolhaAberta(false)));
    use_context_provider(|| Signal::new(funil::SoMeus::default()));
    use_context_provider(|| Signal::new(funil::FunilEscolhido::default()));
    use_context_provider(|| Signal::new(negocio::RecargaNegocios::default()));
    use_context_provider(|| Signal::new(negocio::FolhaNegocio::default()));
    use_context_provider(|| Signal::new(negocio::RascunhoNegocio::default()));
    use_context_provider(|| Signal::new(tarefa::RecargaTarefas::default()));
    use_context_provider(|| Signal::new(tarefa::FolhaTarefa::default()));
    use_context_provider(|| Signal::new(tarefa::RascunhoTarefa::default()));
    use_context_provider(|| Signal::new(hoje::SoMinhas::default()));
    use_context_provider(|| Signal::new(entradas::RecargaEntradas::default()));
    use_context_provider(|| Signal::new(titular::Eliminada::default()));
    let escuro = use_context_provider(|| Signal::new(tema::inicial_escuro()));

    // a primeira carga: o catalogo (sem sessao) e quem esta logado
    let mut tentativa = use_signal(|| 0_u32);
    use_effect(move || {
        let _ = tentativa();
        let mut situacao = situacao;
        spawn(async move {
            if let Ok(m) = api.ler::<BTreeMap<String, String>>("/mensagens").await {
                catalogo.set(Catalogo(m));
            }
            match api.ler::<Eu>("/eu").await {
                Ok(eu) => situacao.set(Situacao::Dentro(eu)),
                Err(e) if e.status == 401 => situacao.set(Situacao::Fora { aviso: None }),
                Err(e) => situacao.set(Situacao::SemServidor(e)),
            }
        });
    });

    let tema = if escuro() { "escuro" } else { "claro" };
    rsx! {
        style { {TOKENS} }
        style { {ESTILO} }
        div { class: "app", "data-tema": "{tema}",
            match situacao() {
                Situacao::Conferindo => rsx! {
                    div { class: "centro", span { class: "suave", {t("geral.carregando")} } }
                },
                Situacao::SemServidor(e) => rsx! {
                    div { class: "centro",
                        div { class: "cartao estreito",
                            h2 { {t("erro.sem_servidor")} }
                            p { class: "suave", "{e.mensagem}" }
                            button {
                                class: "botao cheio",
                                onclick: move |_| tentativa += 1,
                                {t("geral.tentar_de_novo")}
                            }
                        }
                    }
                },
                Situacao::Fora { aviso } => rsx! { entrar::Entrar { aviso } },
                Situacao::Dentro(eu) if eu.trocar_senha => rsx! { entrar::TrocarSenha { eu } },
                Situacao::Dentro(_) => rsx! { Router::<Rota> {} },
            }
        }
    }
}

/// Quem esta logado (so' existe dentro da casca).
pub(crate) fn use_eu() -> Eu {
    match &*use_context::<Signal<Situacao>>().read() {
        Situacao::Dentro(eu) => eu.clone(),
        _ => Eu {
            id: 0,
            login: String::new(),
            nome: String::new(),
            perfil: crm360_tipos::acesso::Perfil::Consulta,
            trocar_senha: false,
            fuso_minutos: -180,
        },
    }
}

#[component]
fn Casca() -> Element {
    let eu = use_eu();
    let api = use_api();
    let mut situacao = use_context::<Signal<Situacao>>();
    let mut escuro = use_context::<Signal<bool>>();
    let mut folha = use_context::<Signal<FolhaAberta>>();
    let mut folha_negocio = use_context::<Signal<negocio::FolhaNegocio>>();
    let perfil = textos::nome_do_perfil(eu.perfil);
    // a ficha e' parte de Pessoas: o item continua marcado dentro dela
    let rota = use_route::<Rota>();
    let em_pessoas = matches!(
        rota,
        Rota::Pessoas {}
            | Rota::Ficha { .. }
            | Rota::Editar { .. }
            | Rota::Importar {}
            | Rota::ConfigurarCampos {}
            | Rota::Mesclar { .. }
    );
    let em_funil = matches!(
        rota,
        Rota::Funil {} | Rota::Negocio { .. } | Rota::Configurar {}
    );
    let em_hoje = matches!(rota, Rota::Hoje {});
    let mut folha_tarefa = use_context::<Signal<tarefa::FolhaTarefa>>();
    let mut rascunho_tarefa = use_context::<Signal<tarefa::RascunhoTarefa>>();
    let recarga_tarefas = use_context::<Signal<tarefa::RecargaTarefas>>();
    // o numero do menu: relido a cada minuto (a hora marcada chega sem ninguem mexer) e a cada tarefa gravada
    let mut minuto = use_signal(|| 0_u32);
    use_future(move || async move {
        // fora do navegador `esperar` nao espera: o laco so' giraria
        if cfg!(not(target_arch = "wasm32")) {
            return;
        }
        loop {
            api::esperar(60_000).await;
            minuto += 1;
        }
    });
    let contagem = use_resource(move || async move {
        let _ = (minuto(), recarga_tarefas());
        api.ler::<crm360_tipos::tarefa::Contagem>("/tarefas/contagem")
            .await
            .ok()
    });
    let (atrasadas, para_hoje) = match *contagem.read() {
        Some(Some(c)) => (c.atrasadas, c.hoje),
        _ => (0, 0),
    };
    let no_menu = atrasadas + para_hoje;
    // as entradas esperando decisao: relidas junto com o minuto e a cada decisao
    let triar = eu.perfil.pode(Permissao::EntradaTriar);
    let recarga_entradas = use_context::<Signal<entradas::RecargaEntradas>>();
    let entradas_novas = use_resource(move || async move {
        let _ = (minuto(), recarga_entradas());
        if !triar {
            return 0;
        }
        api.ler::<crm360_tipos::entrada::ContagemEntradas>("/entradas/contagem")
            .await
            .map(|c| c.novas)
            .unwrap_or(0)
    });
    let novas = entradas_novas.read().unwrap_or(0);
    let em_entradas = matches!(
        rota,
        Rota::Entradas {} | Rota::Canais {} | Rota::Avisos {} | Rota::ConsultaExterna {}
    );
    let rotulo_menu = t("casca.hoje_contagem")
        .replace("{n}", &no_menu.to_string())
        .replace("{a}", &atrasadas.to_string());
    // no funil, o botao de criar abre um negocio; no Hoje, uma tarefa; nas pessoas, uma ficha
    let pode_criar = if em_funil {
        eu.perfil.pode(Permissao::NegocioEscrever)
    } else if em_hoje {
        eu.perfil.pode(Permissao::TarefaEscrever)
    } else {
        eu.perfil.pode(Permissao::PessoaEscrever)
    };
    // na edicao, o botao de criar ficaria em cima do Salvar e chamaria para outra tarefa no meio desta; no quadro,
    // o cabecalho ja tem "Novo negocio"
    let pode_criar = pode_criar
        && !matches!(
            rota,
            Rota::Editar { .. }
                | Rota::Funil {}
                | Rota::Configurar {}
                | Rota::Entradas {}
                | Rota::Canais {}
                | Rota::Avisos {}
                | Rota::ConsultaExterna {}
                | Rota::Importar {}
                | Rota::ConfigurarCampos {}
                | Rota::Mesclar { .. }
                | Rota::Backup {}
                | Rota::Finalidades {}
                | Rota::Titular {}
                | Rota::Livro {}
                | Rota::IncidenteDetalhe { .. }
                | Rota::Trilha {}
                | Rota::TrilhaDaFicha { .. }
        );
    rsx! {
        header { class: "topo",
            Link { class: "marca", to: Rota::Hoje {}, b { "360" } }
            div { class: "espaco" }
            div { class: "quem", id: "quem",
                span { class: "rotulo", "{eu.nome}" }
                span { class: "legenda", "{perfil}" }
            }
            if eu.perfil.pode(Permissao::FinalidadeGerir) {
                Link {
                    class: if matches!(rota, Rota::Finalidades {} | Rota::Titular {} | Rota::Livro {} | Rota::IncidenteDetalhe { .. } | Rota::Trilha {} | Rota::TrilhaDaFicha { .. }) { "redondo ativa" } else { "redondo" },
                    id: "ir-finalidades",
                    to: Rota::Finalidades {},
                    {t("casca.finalidades")}
                }
            }
            if eu.perfil.pode(Permissao::BackupGerir) {
                Link {
                    class: if matches!(rota, Rota::Backup {}) { "redondo ativa" } else { "redondo" },
                    id: "ir-backup",
                    to: Rota::Backup {},
                    {t("casca.backup")}
                }
            }
            button {
                class: "redondo",
                id: "tema",
                title: t("casca.tema"),
                onclick: move |_| {
                    let novo = !escuro();
                    escuro.set(novo);
                    tema::guardar(novo);
                },
                if escuro() { {t("casca.claro")} } else { {t("casca.escuro")} }
            }
            button {
                class: "redondo",
                id: "sair",
                onclick: move |_| async move {
                    // sair nao depende da resposta: a sessao local acaba de qualquer jeito
                    let _ = api.fazer::<()>(Metodo::Delete, "/sessao", None).await;
                    situacao.set(Situacao::Fora { aviso: None });
                },
                {t("casca.sair")}
            }
        }
        main { Outlet::<Rota> {} }
        nav {
            Link {
                class: if em_hoje { "ativa" } else { "" },
                id: "ir-hoje",
                to: Rota::Hoje {},
                "aria-label": if no_menu > 0 { rotulo_menu.clone() } else { t("casca.hoje").to_string() },
                {t("casca.hoje")}
                if no_menu > 0 {
                    span {
                        class: if atrasadas > 0 { "contador atrasado" } else { "contador" },
                        id: "contador-hoje",
                        "aria-hidden": "true",
                        "{no_menu}"
                    }
                }
            }
            Link {
                class: if em_pessoas { "ativa" } else { "" },
                id: "ir-pessoas",
                to: Rota::Pessoas {},
                {t("casca.pessoas")}
            }
            if triar {
                Link {
                    class: if em_entradas { "ativa" } else { "" },
                    id: "ir-entradas",
                    to: Rota::Entradas {},
                    "aria-label": if novas > 0 { t("casca.entradas_contagem").replace("{n}", &novas.to_string()) } else { t("casca.entradas").to_string() },
                    {t("casca.entradas")}
                    if novas > 0 {
                        span { class: "contador", id: "contador-entradas", "aria-hidden": "true", "{novas}" }
                    }
                }
            }
            if eu.perfil.pode(Permissao::NegocioLer) {
                Link {
                    class: if em_funil { "ativa" } else { "" },
                    id: "ir-funil",
                    to: Rota::Funil {},
                    {t("casca.funil")}
                }
            }
        }
        if pode_criar {
            button {
                class: "mais",
                id: "novo",
                onclick: move |_| {
                    if em_funil {
                        folha_negocio.set(negocio::FolhaNegocio(true));
                    } else if em_hoje {
                        // a folha nova comeca hoje; um rascunho de tarefa nova fica como estava
                        if rascunho_tarefa.peek().editando.is_some() || rascunho_tarefa.peek().dia.is_empty() {
                            rascunho_tarefa.set(tarefa::RascunhoTarefa::para(None, None, hoje_no_fuso(eu.fuso_minutos)));
                        }
                        folha_tarefa.set(tarefa::FolhaTarefa(true));
                    } else {
                        folha.set(FolhaAberta(true));
                    }
                },
                {t("casca.novo")}
            }
        }
        if folha().0 {
            novo::Folha {}
        }
        if folha_negocio().0 {
            negocio::Folha {}
        }
        if folha_tarefa().0 {
            tarefa::Folha {}
        }
    }
}

#[component]
fn NaoEncontrado(resto: Vec<String>) -> Element {
    let _ = resto;
    rsx! {
        div { class: "cartao estreito", style: "margin-top:24px",
            h2 { {t("geral.nao_encontrada")} }
            p { class: "suave", {t("geral.nao_encontrada_detalhe")} }
            Link { class: "botao cheio", to: Rota::Pessoas {}, {t("casca.pessoas")} }
        }
    }
}

/// O tema claro ou escuro: a escolha da pessoa fica neste navegador; sem escolha, segue o sistema.
mod tema {
    const CHAVE: &str = "crm360_tema";

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn inicial_escuro() -> bool {
        let Some(janela) = web_sys::window() else {
            return false;
        };
        if let Ok(Some(guardado)) = janela
            .local_storage()
            .map(|s| s.and_then(|s| s.get_item(CHAVE).ok().flatten()))
        {
            return guardado == "escuro";
        }
        janela
            .match_media("(prefers-color-scheme: dark)")
            .ok()
            .flatten()
            .is_some_and(|m| m.matches())
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn guardar(escuro: bool) {
        if let Some(Ok(Some(s))) = web_sys::window().map(|j| j.local_storage()) {
            // navegador sem armazenamento (janela privada): a escolha vale so' ate' recarregar
            let _ = s.set_item(CHAVE, if escuro { "escuro" } else { "claro" });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn inicial_escuro() -> bool {
        let _ = CHAVE;
        false
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn guardar(_: bool) {}
}

/// Leva o foco (e a rolagem) para o elemento `id`.
pub(crate) fn focar(id: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let el = web_sys::window()
            .and_then(|j| j.document())
            .and_then(|d| d.get_element_by_id(id));
        if let Some(el) = el {
            el.scroll_into_view();
            if let Ok(h) = el.dyn_into::<web_sys::HtmlElement>() {
                let _ = h.focus();
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = id;
}

/// A hora (0 a 23) agora, no fuso da organizacao (para a saudacao).
pub(crate) fn hora_no_fuso(fuso_minutos: i32) -> u8 {
    #[cfg(target_arch = "wasm32")]
    {
        let segundos = (js_sys::Date::now() / 1000.0) as i64;
        time::OffsetDateTime::from_unix_timestamp(segundos)
            .unwrap_or(time::OffsetDateTime::UNIX_EPOCH)
            .to_offset(formato::fuso(fuso_minutos))
            .hour()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fuso_minutos;
        9
    }
}

/// A data de hoje no fuso da organizacao (para "Hoje" e "Ontem" na linha do tempo).
pub(crate) fn hoje_no_fuso(fuso_minutos: i32) -> time::Date {
    #[cfg(target_arch = "wasm32")]
    {
        let segundos = (js_sys::Date::now() / 1000.0) as i64;
        time::OffsetDateTime::from_unix_timestamp(segundos)
            .unwrap_or(time::OffsetDateTime::UNIX_EPOCH)
            .to_offset(formato::fuso(fuso_minutos))
            .date()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fuso_minutos;
        time::macros::date!(2026 - 11 - 26)
    }
}
