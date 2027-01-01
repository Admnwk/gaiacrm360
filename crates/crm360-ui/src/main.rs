// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A interface do gaiacrm360. So' conversa com `/api/v1` e usa os mesmos tipos do servidor (`crm360-tipos`).
//!
//! A entrada e a troca de senha nao sao telas com endereco: a casca as mostra no lugar da tela pedida, entao
//! depois de entrar a pessoa continua onde estava (e nao existe endereco de volta para alguem forjar).

mod anexos;
mod api;
mod arquivo;
mod atencao;
mod backup;
mod busca;
mod camera;
mod canais;
mod casca;
mod configuracoes;
mod configurar;
mod confirmar;
mod consentimento;
mod consulta;
#[cfg(test)]
mod contraste;
mod datas;
mod digitado;
mod edicao;
mod email;
mod entradas;
mod entrar;
mod exemplos;
mod extras;
mod ficha;
mod folha;
mod formato;
mod funil;
mod fuso;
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
mod plataforma;
mod preferencias;
mod qr;
mod rede;
mod saidas;
mod segmentos;
mod segredo;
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
use fuso::FusoHorario;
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
        Finalidades, Funil, FusoHorario, Hoje, Importar, IncidenteDetalhe, Livro, Mesclar,
        NaoEncontrado, Negocio, Negocios, Painel, Pessoas, Preferencias, ServidorDeEmail, Titular,
        Trilha, TrilhaDaFicha, UsoPelaRede, Usuarios,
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
        #[route("/configuracoes/fuso")]
        FusoHorario {},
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

/// Declara o que a tela guarda de quem esta' dentro: cada estado vira um contexto (as telas o pegam pelo tipo,
/// como sempre) e entra no [`DoUsuario::zerar`] sem ser listado de novo.
macro_rules! estado_do_usuario {
    ($($campo:ident: $tipo:ty),* $(,)?) => {
        /// O que a tela guarda de quem esta' dentro (rascunhos, buscas, filtros, folhas abertas) pertence ao usuario
        /// que digitou: entra OUTRO usuario e encontra tudo em branco; o MESMO, de volta de uma sessao que terminou
        /// no servidor, reencontra o que deixou. "Sair" e "Trocar de servidor" esquecem tudo. Estado novo que
        /// guarde algo digitado ou escolhido por quem esta' dentro entra na lista do [`App`].
        #[derive(Clone, Copy)]
        pub(crate) struct DoUsuario {
            /// De quem e' o que esta' guardado; `None` = de ninguem (em branco).
            de_quem: Signal<Option<i64>>,
            $($campo: Signal<$tipo>,)*
        }

        impl DoUsuario {
            /// Cria os contextos (so' a raiz do aplicativo chama, uma vez).
            fn prover() -> Self {
                Self {
                    de_quem: use_context_provider(|| Signal::new(None)),
                    $($campo: use_context_provider(|| Signal::new(<$tipo>::default())),)*
                }
            }

            fn zerar(&mut self) {
                $(self.$campo.set(<$tipo>::default());)*
            }
        }
    };
}

estado_do_usuario! {
    pessoa_nova: novo::Rascunho,
    edicoes: edicao::Rascunhos,
    // o filtro da lista mora acima das telas: voltar da ficha encontra a lista como estava
    filtro_pessoas: pessoas::Filtro,
    busca_negocios: crm360_tipos::negocio::BuscaNegocios,
    folha_pessoa: FolhaAberta,
    so_meus: funil::SoMeus,
    funil: funil::FunilEscolhido,
    fila_do_quadro: funil::FilaDoQuadro,
    aviso_do_quadro: funil::AvisoDoQuadro,
    recarga_negocios: negocio::RecargaNegocios,
    folha_negocio: negocio::FolhaNegocio,
    negocio_novo: negocio::RascunhoNegocio,
    recarga_tarefas: tarefa::RecargaTarefas,
    folha_tarefa: tarefa::FolhaTarefa,
    tarefa_nova: tarefa::RascunhoTarefa,
    so_minhas: hoje::SoMinhas,
    recarga_entradas: entradas::RecargaEntradas,
    eliminada: titular::Eliminada,
    pendentes: api::Pendentes,
    incertos: api::Incertos,
    no_ar: api::NoAr,
    digitados: digitado::Digitados,
    // a senha e o segredo sorteados aparecem uma vez: a resposta que chega depois de a pessoa sair da tela espera aqui
    senha_sorteada: usuarios::SenhaSorteada,
    segredos: segredo::Segredos,
}

impl DoUsuario {
    /// `usuario` vai entrar: o que esta' guardado de outro usuario se apaga antes de a primeira tela aparecer.
    pub(crate) fn entrou(mut self, usuario: i64) {
        if *self.de_quem.peek() != Some(usuario) {
            self.zerar();
            self.de_quem.set(Some(usuario));
        }
    }

    /// Ha' algo que sair (ou recarregar a pagina) perderia.
    pub(crate) fn perderia_algo(self) -> bool {
        !self.digitados.read().vazio()
            || self.edicoes.read().0.values().any(|r| r.mudou())
            || self.pessoa_nova.read().digitou()
            || self.negocio_novo.read().digitou()
            || self.tarefa_nova.read().perderia_algo()
            || !self.senha_sorteada.read().0.is_empty()
            || !self.segredos.read().0.is_empty()
    }

    /// De quem e' o que esta' guardado (a resposta que chega depois nao e' da conta de outro).
    pub(crate) fn quem(self) -> Option<i64> {
        *self.de_quem.peek()
    }

    /// Outro usuario entrou desde que o guardado era de `antes`.
    pub(crate) fn trocou(self, antes: Option<i64>) -> bool {
        matches!((antes, self.quem()), (Some(a), Some(b)) if a != b)
    }

    /// "Sair" e "Trocar de servidor": nada do que foi digitado fica para a proxima entrada.
    pub(crate) fn esquecer(mut self) {
        self.zerar();
        self.de_quem.set(None);
    }
}

fn main() {
    // Fora do navegador a interface nao nasceu do servidor: diz com quem conversar. E' o servidor pareado (lembrado
    // na pasta privada do aplicativo); sem ele, o endereco dado na compilacao (so' no desenvolvimento); sem os dois,
    // a tela de pareamento. Endereco guardado fora da regra: tambem o pareamento, nunca outro servidor.
    #[cfg(feature = "nativo")]
    let _ = api::transporte::iniciar(
        guarda::Guarda::do_aparelho(),
        option_env!("CRM360_SERVIDOR"),
    );
    #[cfg(app)]
    dioxus::LaunchBuilder::new()
        .with_cfg(
            dioxus::mobile::Config::new()
                .with_custom_index(PAGINA_DO_APP.into())
                .with_custom_event_handler(|evento, _| plataforma::no_laco(evento)),
        )
        .launch(App);
    #[cfg(not(app))]
    dioxus::launch(App);
}

/// A pagina do aplicativo: a tela vai ate' a borda (o Android 15 em diante desenha por baixo da barra de status) e o
/// CSS devolve o espaco dela com `env(safe-area-inset-*)`; a pessoa pode ampliar (a pagina padrao proibe).
///
/// O script cuida do campo digitado em rajada (leitor de codigo de barras, teclado que manda a palavra inteira). No
/// aplicativo o Rust responde depois, e a tela regravava no campo um texto que a pessoa ja' tinha passado, comendo as
/// letras do meio. O valor que e' eco de um texto de instantes atras do proprio campo nao se grava; qualquer outro
/// (mascara, limpar depois de salvar) vale.
#[cfg(app)]
const PAGINA_DO_APP: &str = r#"<!DOCTYPE html>
<html lang="pt-BR">
    <head>
        <title>gaiacrm360</title>
        <meta charset="UTF-8">
        <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
        <meta name="color-scheme" content="light dark">
        <script>
            (() => {
                const digitados = new WeakMap();
                for (const tipo of [HTMLInputElement, HTMLTextAreaElement]) {
                    const valor = Object.getOwnPropertyDescriptor(tipo.prototype, "value");
                    Object.defineProperty(tipo.prototype, "value", {
                        ...valor,
                        set(novo) {
                            // o eco chega em milissegundos; mais velho que meio segundo, e' a tela mudando o campo
                            const agora = performance.now();
                            const fila = (digitados.get(this) ?? []).filter((d) => agora - d.em < 500);
                            const i = fila.findIndex((d) => d.texto === String(novo));
                            if (i >= 0 && i < fila.length - 1) {
                                digitados.set(this, fila.slice(i + 1));
                                return;
                            }
                            digitados.delete(this);
                            valor.set.call(this, novo);
                        },
                    });
                    document.addEventListener("input", (e) => {
                        if (!(e.target instanceof tipo)) return;
                        const fila = digitados.get(e.target) ?? [];
                        fila.push({ texto: valor.get.call(e.target), em: performance.now() });
                        if (fila.length > 200) fila.shift();
                        digitados.set(e.target, fila);
                    }, true);
                }
            })();
        </script>
    </head>
    <body>
        <div id="main"></div>
    </body>
</html>"#;

#[component]
fn App() -> Element {
    let situacao = use_context_provider(|| {
        Signal::new(if api::precisa_parear() {
            Situacao::Parear { aviso: None }
        } else {
            Situacao::Conferindo
        })
    });
    let mut catalogo = use_context_provider(|| Signal::new(Catalogo::default()));
    let do_usuario = DoUsuario::prover();
    let faltou = use_context_provider(|| Signal::new(api::Faltou::default()));
    let api = use_context_provider(|| Api::nova(situacao, faltou, do_usuario));
    let mut escuro = use_context_provider(|| Signal::new(tema::inicial_escuro()));
    // sem escolha da pessoa, o tema do sistema (no aplicativo ele so' se sabe depois da primeira tela)
    use_hook(move || {
        if tema::escolhido().is_none() {
            plataforma::escuro_do_sistema_depois(move |e| escuro.set(e));
        }
    });

    // F5 e fechar a aba com algo por salvar: o navegador pergunta antes
    use_hook(plataforma::segurar_a_pagina);
    use_effect(move || plataforma::ha_o_que_perder(do_usuario.perderia_algo()));

    // no aplicativo, o clique no campo de arquivo abre o seletor do sistema
    use_hook(plataforma::preparar_o_app);

    // a primeira carga: o catalogo (sem sessao) e quem esta logado
    let mut tentativa = use_context_provider(|| Signal::new(Tentativa(0)));
    use_effect(move || {
        let esta = tentativa();
        // tocar de novo antes da resposta: so' a ultima tentativa decide a tela
        let passou = move || *tentativa.peek() != esta;
        let mut situacao = situacao;
        if api::precisa_parear() {
            situacao.set(Situacao::Parear { aviso: None });
            return;
        }
        spawn(async move {
            // sem o catalogo a tela mostraria codigo no lugar de texto
            let textos = api.ler::<BTreeMap<String, String>>("/mensagens").await;
            if passou() {
                return;
            }
            match textos {
                Ok(m) => catalogo.set(Catalogo(m)),
                Err(e) => {
                    situacao.set(Situacao::SemServidor(e));
                    return;
                }
            }
            // "Sair" sem conexao da ultima vez: encerra a sessao antiga antes; sem isso, nao entra
            let saida = api.refazer_saida().await;
            if passou() {
                return;
            }
            if let Err(e) = saida {
                situacao.set(Situacao::SemServidor(e));
                return;
            }
            let eu = api.ler::<Eu>("/eu").await;
            if passou() {
                return;
            }
            match eu {
                Ok(eu) => api.entrou(eu),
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
                Situacao::Parear { aviso } => rsx! { parear::Parear { aviso } },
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
                Situacao::Fora { aviso } => rsx! {
                    entrar::Entrar { aviso }
                    // quem redefiniu a propria senha so' entra com ela
                    for s in do_usuario.senha_sorteada.read().0.iter().find(|s| s.propria).cloned() {
                        usuarios::FolhaSenha { key: "{s.chave()}", s }
                    }
                },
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

/// O tema claro ou escuro: a escolha da pessoa fica neste navegador (no aplicativo, no aparelho); sem escolha,
/// segue o sistema.
mod tema {
    use crate::plataforma;

    const CHAVE: &str = "crm360_tema";

    /// O tema da primeira tela: o escolhido; sem escolha, o do sistema se der para saber ja'.
    pub(crate) fn inicial_escuro() -> bool {
        escolhido().unwrap_or_else(|| plataforma::escuro_do_sistema_ja().unwrap_or(false))
    }

    /// O tema que a pessoa escolheu, se escolheu.
    pub(crate) fn escolhido() -> Option<bool> {
        plataforma::guardado(CHAVE).map(|v| v == "escuro")
    }

    pub(crate) fn guardar(escuro: bool) {
        plataforma::guardar(CHAVE, if escuro { "escuro" } else { "claro" });
    }
}

pub(crate) use plataforma::focar;

/// A hora (0 a 23) agora, no fuso da organizacao (para a saudacao).
pub(crate) fn hora_no_fuso(fuso_minutos: i32) -> u8 {
    plataforma::agora()
        .to_offset(formato::fuso(fuso_minutos))
        .hour()
}

/// O dia de hoje no fuso da organizacao.
pub(crate) fn hoje_no_fuso(fuso_minutos: i32) -> time::Date {
    plataforma::agora()
        .to_offset(formato::fuso(fuso_minutos))
        .date()
}
