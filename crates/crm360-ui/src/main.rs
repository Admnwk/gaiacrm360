// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A interface do gaiacrm360. So' conversa com `/api/v1` e usa os mesmos tipos do servidor (`crm360-tipos`).
//!
//! A entrada e a troca de senha nao sao telas com endereco: a casca as mostra no lugar da tela pedida, entao
//! depois de entrar a pessoa continua onde estava (e nao existe endereco de volta para alguem forjar).

mod anexos;
mod api;
mod armazem;
mod backup;
mod busca;
mod canais;
mod casca;
mod configuracoes;
mod configurar;
mod consentimento;
mod consulta;
#[cfg(test)]
mod contraste;
mod edicao;
mod email;
mod entradas;
mod entrar;
mod exemplos;
mod extras;
mod ficha;
mod formato;
mod funil;
#[cfg(feature = "nativo")]
mod guarda;
mod hoje;
mod icones;
mod importar;
mod incidente;
mod lista_negocios;
mod lote;
mod mesclar;
mod negocio;
mod novo;
mod painel;
mod parear;
mod pessoas;
mod preferencias;
mod rede;
mod saidas;
mod segmentos;
mod tarefa;
mod textos;
mod titular;
mod trilha;
mod usuarios;
mod whatsapp;

use std::collections::BTreeMap;

use crm360_tipos::acesso::Eu;
use dioxus::prelude::*;

use api::{Api, Situacao};
use backup::Backup;
use canais::Canais;
use casca::Casca;
use configuracoes::{Configuracoes, ConfiguracoesInicio};
use configurar::Configurar;
use consentimento::Finalidades;
use consulta::ConsultaExterna;
use edicao::Editar;
use email::ServidorDeEmail;
use entradas::Entradas;
use exemplos::Exemplos;
use extras::ConfigurarCampos;
use ficha::Ficha;
use funil::Funil;
use hoje::Hoje;
use importar::Importar;
use incidente::{IncidenteDetalhe, Livro};
use lista_negocios::Negocios;
use mesclar::Mesclar;
use negocio::Negocio;
use painel::Painel;
use pessoas::Pessoas;
use preferencias::Preferencias;
use rede::UsoPelaRede;
use saidas::Avisos;
use textos::t;
use titular::Titular;
use trilha::{Trilha, TrilhaDaFicha};
use usuarios::Usuarios;
use whatsapp::ConfigurarModelos;

const TOKENS: &str = include_str!(concat!(env!("OUT_DIR"), "/tokens.css"));
const ESTILO: &str = include_str!("../assets/app.css");

pub(crate) use rota::Rota;

/// As rotas. Em modulo proprio porque o derive do roteador gera um ramo inalcancavel para a rota que pega o resto
/// do endereco, e o aviso so' se cala no modulo inteiro.
#[allow(unreachable_code)]
mod rota {
    use super::{
        Avisos, Backup, Canais, Casca, Configuracoes, ConfiguracoesInicio, Configurar,
        ConfigurarCampos, ConfigurarModelos, ConsultaExterna, Editar, Entradas, Exemplos, Ficha,
        Finalidades, Funil, Hoje, Importar, IncidenteDetalhe, Livro, Mesclar, NaoEncontrado,
        Negocio, Negocios, Painel, Pessoas, Preferencias, ServidorDeEmail, Titular, Trilha,
        TrilhaDaFicha, UsoPelaRede, Usuarios,
    };
    use dioxus::prelude::*;

    #[derive(Routable, Clone, PartialEq, Debug)]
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
        #[route("/pessoas/:id/mesclar")]
        Mesclar { id: i64 },
        #[route("/funil")]
        Funil {},
        #[route("/negocios")]
        Negocios {},
        #[route("/negocios/:id")]
        Negocio { id: i64 },
        #[route("/painel")]
        Painel {},
        #[route("/entradas")]
        Entradas {},
        // a trilha de uma ficha abre da ficha, nao de Configuracoes
        #[route("/trilha/pessoa/:id")]
        TrilhaDaFicha { id: i64 },
        // as telas de administracao abrem dentro de Configuracoes, cada uma no endereco que ja' tinha
        #[layout(Configuracoes)]
        #[route("/configuracoes")]
        ConfiguracoesInicio {},
        #[route("/configuracoes/preferencias")]
        Preferencias {},
        #[route("/configuracoes/usuarios")]
        Usuarios {},
        #[route("/configuracoes/rede")]
        UsoPelaRede {},
        #[route("/importar")]
        Importar {},
        #[route("/campos")]
        ConfigurarCampos {},
        #[route("/funil/configurar")]
        Configurar {},
        #[route("/modelos")]
        ConfigurarModelos {},
        #[route("/entradas/canais")]
        Canais {},
        #[route("/entradas/avisos")]
        Avisos {},
        #[route("/entradas/consulta")]
        ConsultaExterna {},
        #[route("/entradas/email")]
        ServidorDeEmail {},
        #[route("/backup")]
        Backup {},
        #[route("/exemplos")]
        Exemplos {},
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
        #[end_layout]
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

/// Muda para refazer a primeira carga (o botao "tentar de novo", o pareamento que acabou de dar certo).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Tentativa(pub(crate) u32);

/// A folha de cadastro rapido esta aberta.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct FolhaAberta(pub(crate) bool);

fn main() {
    // Fora do navegador a interface nao nasceu do servidor: diz com quem conversar. E' o servidor pareado (lembrado
    // na pasta privada do aplicativo); sem ele, o endereco dado na compilacao (so' no desenvolvimento); sem os dois,
    // a tela de pareamento. Endereco guardado fora da regra: tambem o pareamento, nunca outro servidor.
    #[cfg(feature = "nativo")]
    let _ = api::transporte::iniciar(
        guarda::Guarda::do_aparelho(),
        option_env!("CRM360_SERVIDOR"),
    );
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    let situacao = use_context_provider(|| {
        Signal::new(if api::precisa_parear() {
            Situacao::Parear
        } else {
            Situacao::Conferindo
        })
    });
    let mut catalogo = use_context_provider(|| Signal::new(Catalogo::default()));
    let api = use_context_provider(|| Api::nova(situacao));
    use_context_provider(|| Signal::new(novo::Rascunho::default()));
    use_context_provider(|| Signal::new(edicao::Rascunhos::default()));
    // o filtro da lista mora acima das telas: voltar da ficha encontra a lista como estava
    use_context_provider(|| Signal::new(pessoas::Filtro::default()));
    use_context_provider(|| Signal::new(crm360_tipos::negocio::BuscaNegocios::default()));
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
    let mut tentativa = use_context_provider(|| Signal::new(Tentativa(0)));
    use_effect(move || {
        let _ = tentativa();
        let mut situacao = situacao;
        if api::precisa_parear() {
            situacao.set(Situacao::Parear);
            return;
        }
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
                Situacao::Parear => rsx! { parear::Parear {} },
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
                                onclick: move |_| tentativa.write().0 += 1,
                                {t("geral.tentar_de_novo")}
                            }
                            parear::TrocarServidor {}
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
