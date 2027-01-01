// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A casca em volta de toda tela de quem entrou: o topo (marca, "+ Novo" e o menu do usuario), a barra de
//! navegacao (embaixo no celular; do lado na mesa, aberta com o texto ou recolhida so' com o icone) e as folhas de
//! cadastro rapido.

use crm360_tipos::acesso::{Perfil, Permissao};
use dioxus::prelude::*;

use std::sync::atomic::{AtomicBool, Ordering};

use crate::api::{self, use_api};
use crate::busca::BuscaGlobal;
use crate::configuracoes::em_configuracoes;
use crate::confirmar::Confirmar;
use crate::icones::{Icone, NomeIcone};
use crate::segredo::{Alvo, Segredos};
use crate::textos::{self, t};
use crate::{entradas, hoje_no_fuso, negocio, novo, tarefa, tema, use_eu, FolhaAberta, Rota};

/// A chave, no armazenamento do navegador, da barra lateral recolhida.
pub(crate) const CHAVE_BARRA: &str = "crm360_barra_recolhida";

/// O que o "+ Novo" cria.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpcaoNovo {
    /// Uma ficha (a folha de cadastro rapido).
    Pessoa,
    /// Uma tarefa.
    Tarefa,
    /// Um negocio.
    Negocio,
}

impl OpcaoNovo {
    pub(crate) fn porta(self) -> Permissao {
        match self {
            OpcaoNovo::Pessoa => Permissao::PessoaEscrever,
            OpcaoNovo::Tarefa => Permissao::TarefaEscrever,
            OpcaoNovo::Negocio => Permissao::NegocioEscrever,
        }
    }

    fn id(self) -> &'static str {
        match self {
            OpcaoNovo::Pessoa => "novo-opcao-pessoa",
            OpcaoNovo::Tarefa => "novo-opcao-tarefa",
            OpcaoNovo::Negocio => "novo-opcao-negocio",
        }
    }

    fn texto(self) -> &'static str {
        match self {
            OpcaoNovo::Pessoa => t("casca.novo_pessoa"),
            OpcaoNovo::Tarefa => t("casca.novo_tarefa"),
            OpcaoNovo::Negocio => t("casca.novo_negocio"),
        }
    }

    pub(crate) fn icone(self) -> NomeIcone {
        match self {
            OpcaoNovo::Pessoa => NomeIcone::Pessoas,
            OpcaoNovo::Tarefa => NomeIcone::Hoje,
            OpcaoNovo::Negocio => NomeIcone::Funil,
        }
    }
}

/// As escolhas do "+ Novo" que o perfil pode, com a da tela primeiro: negocio no funil, tarefa no Hoje, pessoa no
/// resto.
pub(crate) fn opcoes_do_novo(perfil: Perfil, rota: &Rota) -> Vec<OpcaoNovo> {
    let primeira = match rota {
        Rota::Funil {} | Rota::Negocio { .. } | Rota::Negocios {} => OpcaoNovo::Negocio,
        Rota::Hoje {} => OpcaoNovo::Tarefa,
        _ => OpcaoNovo::Pessoa,
    };
    std::iter::once(primeira)
        .chain(
            [OpcaoNovo::Pessoa, OpcaoNovo::Tarefa, OpcaoNovo::Negocio]
                .into_iter()
                .filter(|o| *o != primeira),
        )
        .filter(|o| perfil.pode(o.porta()))
        .collect()
}

/// O "+ Novo" aparece nesta tela. Some na edicao e na mescla (ficaria em cima do Salvar e chamaria para outra
/// tarefa no meio desta), na fila de entradas e nas telas de configuracao.
pub(crate) fn mostra_novo(rota: &Rota) -> bool {
    !matches!(
        rota,
        Rota::Editar { .. }
            | Rota::Mesclar { .. }
            | Rota::Entradas {}
            | Rota::Canais {}
            | Rota::Avisos {}
            | Rota::ConsultaExterna {}
            | Rota::ServidorDeEmail {}
            | Rota::UsoPelaRede {}
            | Rota::FusoHorario {}
            | Rota::Importar {}
            | Rota::ConfigurarCampos {}
            | Rota::Configurar {}
            | Rota::Backup {}
            | Rota::Exemplos {}
            | Rota::Finalidades {}
            | Rota::Titular {}
            | Rota::Livro {}
            | Rota::IncidenteDetalhe { .. }
            | Rota::Trilha {}
            | Rota::TrilhaDaFicha { .. }
            | Rota::ConfiguracoesInicio {}
            | Rota::Preferencias {}
            | Rota::Usuarios {}
    )
}

/// A tela do primeiro segredo que ninguem anotou, se a pessoa nao esta' nela.
fn onde_anotar(s: &Segredos, rota: &Rota) -> Option<Rota> {
    let alvo = s.0.keys().next()?;
    let tela = match alvo {
        Alvo::Canal(_) => Rota::Canais {},
        Alvo::Destino(_) => Rota::Avisos {},
    };
    (tela != *rota).then_some(tela)
}

fn barra_guardada_recolhida() -> bool {
    crate::plataforma::guardado(CHAVE_BARRA).is_some_and(|v| v == "1")
}

fn guardar_barra(recolhida: bool) {
    crate::plataforma::guardar(CHAVE_BARRA, if recolhida { "1" } else { "0" });
}

/// A pessoa mexeu na tela (tecla, toque, rolagem) desde o ultimo pedido que a tela fez sozinha.
static MEXEU: AtomicBool = AtomicBool::new(true);

fn mexeu() {
    MEXEU.store(true, Ordering::Relaxed);
}

#[component]
pub(crate) fn Casca() -> Element {
    let eu = use_eu();
    let api = use_api();
    let mut escuro = use_context::<Signal<bool>>();
    let mut folha = use_context::<Signal<FolhaAberta>>();
    let mut folha_negocio = use_context::<Signal<negocio::FolhaNegocio>>();
    let mut folha_tarefa = use_context::<Signal<tarefa::FolhaTarefa>>();
    let mut rascunho_tarefa = use_context::<Signal<tarefa::RascunhoTarefa>>();
    let recarga_tarefas = use_context::<Signal<tarefa::RecargaTarefas>>();
    let mut menu_novo = use_signal(|| false);
    let mut menu_usuario = use_signal(|| false);
    let mut saindo = use_signal(|| false);
    let sorteada = use_context::<Signal<crate::usuarios::SenhaSorteada>>();
    let segredos = use_context::<Signal<Segredos>>();
    let mut recolhida = use_signal(barra_guardada_recolhida);
    let perfil = textos::nome_do_perfil(eu.perfil);
    // a ficha e' parte de Pessoas: o item continua marcado dentro dela
    let rota = use_route::<Rota>();
    // as telas de administracao marcam a engrenagem, nao o item de onde tambem se chega a elas
    let em_pessoas = matches!(
        rota,
        Rota::Pessoas {}
            | Rota::Ficha { .. }
            | Rota::Editar { .. }
            | Rota::Mesclar { .. }
            | Rota::TrilhaDaFicha { .. }
    );
    let em_funil = matches!(
        rota,
        Rota::Funil {} | Rota::Negocio { .. } | Rota::Negocios {}
    );
    let em_painel = matches!(rota, Rota::Painel {});
    let em_config = em_configuracoes(&rota);
    let em_hoje = matches!(rota, Rota::Hoje {});
    // o numero do menu: relido a cada minuto (a hora marcada chega sem ninguem mexer) e a cada tarefa gravada
    let mut minuto = use_signal(|| 0_u32);
    // ninguem mexeu na tela desde o minuto anterior: o pedido e' so' dela, e a sessao parada continua vencendo
    let mut sem_uso = use_signal(|| false);
    use_hook(|| crate::plataforma::ouvir_uso(mexeu));
    use_future(move || async move {
        // fora do navegador `esperar` nao espera: o laco so' giraria
        if cfg!(not(target_arch = "wasm32")) {
            return;
        }
        loop {
            api::esperar(60_000).await;
            sem_uso.set(!MEXEU.swap(false, Ordering::Relaxed));
            minuto += 1;
        }
    });
    let contagem = use_resource(move || async move {
        let _ = (minuto(), recarga_tarefas());
        let c = api
            .ler_sozinha::<crm360_tipos::tarefa::Contagem>("/tarefas/contagem", *sem_uso.peek())
            .await
            // CALADO-OK: a falha aparece como `?` no numero do menu
            .ok();
        // o administrador mudou o fuso com esta tela aberta: o "hoje" daqui e' o do servidor
        if let Some(m) = c.and_then(|c| c.fuso_minutos) {
            api.mudou_o_fuso(m);
        }
        c
    });
    let (atrasadas, para_hoje) = match *contagem.read() {
        Some(Some(c)) => (c.atrasadas, c.hoje),
        _ => (0, 0),
    };
    // nao deu para contar e' diferente de nenhuma
    let sem_contagem = matches!(*contagem.read(), Some(None));
    let no_menu = atrasadas + para_hoje;
    // as entradas esperando decisao: relidas junto com o minuto e a cada decisao
    let triar = eu.perfil.pode(Permissao::EntradaTriar);
    let recarga_entradas = use_context::<Signal<entradas::RecargaEntradas>>();
    let entradas_novas = use_resource(move || async move {
        let _ = (minuto(), recarga_entradas());
        if !triar {
            return Some(0);
        }
        api.ler_sozinha::<crm360_tipos::entrada::ContagemEntradas>(
            "/entradas/contagem",
            *sem_uso.peek(),
        )
        .await
        .map(|c| c.novas)
        .ok()
    });
    // CALADO-OK: carregando = sem numero; a falha aparece como `?` logo abaixo
    let novas = entradas_novas.read().flatten().unwrap_or(0);
    let sem_contagem_entradas = matches!(*entradas_novas.read(), Some(None));
    // o aviso do que faltou e' da tela de agora
    let mut faltou = use_context::<Signal<api::Faltou>>();
    use_effect(use_reactive!(|rota| {
        // CALADO-OK: so' liga o efeito a' troca de tela
        let _ = rota;
        faltou.set(api::Faltou::default());
        // no aplicativo nao ha' o minuto: a contagem se rele' a cada tela
        if cfg!(app) {
            minuto += 1;
        }
    }));
    let em_entradas = matches!(rota, Rota::Entradas {});
    let rotulo_menu = t("casca.hoje_contagem")
        .replace("{n}", &no_menu.to_string())
        .replace("{a}", &atrasadas.to_string());
    let opcoes = if mostra_novo(&rota) {
        opcoes_do_novo(eu.perfil, &rota)
    } else {
        Vec::new()
    };
    let fuso = eu.fuso_minutos;
    let mut abrir = move |o: OpcaoNovo| {
        menu_novo.set(false);
        match o {
            OpcaoNovo::Negocio => folha_negocio.set(negocio::FolhaNegocio(true)),
            OpcaoNovo::Tarefa => {
                // a folha nova comeca hoje; um rascunho de tarefa nova fica como estava
                if rascunho_tarefa.peek().editando.is_some()
                    || rascunho_tarefa.peek().dia.is_empty()
                {
                    let estava = rascunho_tarefa.peek().clone();
                    rascunho_tarefa.set(estava.dando_lugar_a(tarefa::RascunhoTarefa::para(
                        None,
                        None,
                        hoje_no_fuso(fuso),
                    )));
                }
                folha_tarefa.set(tarefa::FolhaTarefa(true));
            }
            OpcaoNovo::Pessoa => folha.set(FolhaAberta(true)),
        }
    };
    let unica = (opcoes.len() == 1).then(|| opcoes[0]);
    let algum_menu = menu_novo() || menu_usuario();
    let titulo_barra = if recolhida() {
        t("casca.abrir_barra")
    } else {
        t("casca.recolher")
    };
    rsx! {
        div {
            class: if recolhida() { "casca recolhida" } else { "casca" },
            header { class: if algum_menu { "topo com-menu" } else { "topo" },
                Link { class: "marca", to: Rota::Hoje {}, b { "360" } }
                BuscaGlobal { ao_criar: abrir }
                if !opcoes.is_empty() {
                    // o Esc fecha com o foco no botao ou no menu
                    div {
                        class: "ancora",
                        onkeydown: move |e: KeyboardEvent| {
                            if e.key() == Key::Escape && menu_novo() {
                                menu_novo.set(false);
                                crate::focar("novo");
                            }
                        },
                        button {
                            class: "mais",
                            id: "novo",
                            "aria-haspopup": if unica.is_none() { "menu" } else { "false" },
                            "aria-expanded": if menu_novo() { "true" } else { "false" },
                            onclick: move |_| {
                                menu_usuario.set(false);
                                match unica {
                                    // uma escolha so': nao ha' o que perguntar
                                    Some(o) => abrir(o),
                                    None => menu_novo.toggle(),
                                }
                            },
                            Icone { nome: NomeIcone::Mais }
                            span { {t("casca.novo")} }
                        }
                        if menu_novo() {
                            div { class: "veu-menu", onclick: move |_| menu_novo.set(false) }
                            div {
                                class: "menu do-novo",
                                id: "menu-novo",
                                role: "menu",
                                "aria-label": t("casca.novo_menu"),
                                // aberto, o foco vai para o menu: Tab percorre as escolhas
                                tabindex: "-1",
                                onmounted: move |e: MountedEvent| async move {
                                    let _ = e.data().set_focus(true).await;
                                },
                                for o in opcoes.iter().copied() {
                                    button {
                                        class: "item-menu",
                                        role: "menuitem",
                                        id: o.id(),
                                        onclick: move |_| abrir(o),
                                        Icone { nome: o.icone() }
                                        span { {o.texto()} }
                                    }
                                }
                            }
                        }
                    }
                }
                div {
                    class: "ancora",
                    onkeydown: move |e: KeyboardEvent| {
                        if e.key() == Key::Escape && menu_usuario() {
                            menu_usuario.set(false);
                            crate::focar("menu-usuario");
                        }
                    },
                    button {
                        class: "usuario",
                        id: "menu-usuario",
                        "aria-haspopup": "menu",
                        "aria-expanded": if menu_usuario() { "true" } else { "false" },
                        "aria-label": t("casca.menu_usuario").replace("{nome}", &eu.nome),
                        onclick: move |_| {
                            menu_novo.set(false);
                            menu_usuario.toggle();
                        },
                        Icone { nome: NomeIcone::Usuario }
                        div { class: "quem", id: "quem",
                            span { class: "rotulo", "{eu.nome}" }
                            span { class: "legenda", "{perfil}" }
                        }
                    }
                    if menu_usuario() {
                        div { class: "veu-menu", onclick: move |_| menu_usuario.set(false) }
                        div {
                            class: "menu",
                            id: "menu-usuario-lista",
                            role: "menu",
                            tabindex: "-1",
                            onmounted: move |e: MountedEvent| async move {
                                let _ = e.data().set_focus(true).await;
                            },
                            // no celular o botao mostra so' o icone: o nome e o perfil aparecem aqui
                            div { class: "cabeca-menu", role: "presentation",
                                span { class: "rotulo", "{eu.nome}" }
                                span { class: "legenda", "{perfil}" }
                            }
                            Link {
                                class: "item-menu",
                                role: "menuitem",
                                id: "menu-preferencias",
                                to: Rota::Preferencias {},
                                onclick: move |_| menu_usuario.set(false),
                                Icone { nome: NomeIcone::Preferencias }
                                span { {t("cfg.item.preferencias")} }
                            }
                            button {
                                class: "item-menu",
                                role: "menuitem",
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
                                class: "item-menu",
                                role: "menuitem",
                                id: "sair",
                                // a tela sai de qualquer jeito; sem confirmacao do servidor, a saida fica pendente
                                onclick: move |_| async move {
                                    menu_usuario.set(false);
                                    if api.perderia_algo() {
                                        saindo.set(true);
                                    } else {
                                        api.sair().await;
                                    }
                                },
                                {t("casca.sair")}
                            }
                        }
                    }
                }
            }
            main {
                if saindo() {
                    Confirmar {
                        marca: "sair",
                        pergunta: t("casca.sair_pergunta"),
                        sim: t("casca.sair"),
                        desistiu: move |_| saindo.set(false),
                        confirmou: move |_| api.sair(),
                    }
                }
                // o segredo que chegou depois de a pessoa sair da tela: o caminho de volta ate' ele
                if let Some(volta) = onde_anotar(&segredos.read(), &rota) {
                    div { class: "aviso", id: "segredo-esperando", role: "status",
                        {t("segredo.esperando")}
                        " "
                        Link { class: "link", to: volta, {t("segredo.ver")} }
                    }
                }
                if let Some(e) = faltou().0 {
                    div { class: "aviso", id: "faltou", role: "alert",
                        {t("casca.faltou").replace("{erro}", &e.mensagem)}
                        " "
                        button { class: "botao pequeno", onclick: move |_| faltou.set(api::Faltou::default()), {t("geral.fechar")} }
                    }
                }
                Outlet::<Rota> {}
            }
            nav {
                // na mesa a marca mora na barra; no celular fica no topo
                Link { class: "marca-barra", to: Rota::Hoje {}, title: "gaiacrm360", "aria-label": "gaiacrm360",
                    b { "aria-hidden": "true", "360" }
                    span { class: "texto-nav", "gaiacrm360" }
                }
                Link {
                    class: if em_hoje { "ativa" } else { "" },
                    id: "ir-hoje",
                    to: Rota::Hoje {},
                    title: t("casca.hoje"),
                    "aria-label": if no_menu > 0 { rotulo_menu.clone() } else { t("casca.hoje").to_string() },
                    Icone { nome: NomeIcone::Hoje }
                    span { class: "texto-nav", {t("casca.hoje")} }
                    if no_menu > 0 {
                        span {
                            class: if atrasadas > 0 { "contador atrasado" } else { "contador" },
                            id: "contador-hoje",
                            "aria-hidden": "true",
                            "{no_menu}"
                        }
                    } else if sem_contagem {
                        span { class: "contador", id: "sem-contador-hoje", title: t("casca.sem_contagem"), "?" }
                    }
                }
                Link {
                    class: if em_pessoas { "ativa" } else { "" },
                    id: "ir-pessoas",
                    to: Rota::Pessoas {},
                    title: t("casca.pessoas"),
                    Icone { nome: NomeIcone::Pessoas }
                    span { class: "texto-nav", {t("casca.pessoas")} }
                }
                if triar {
                    Link {
                        class: if em_entradas { "ativa" } else { "" },
                        id: "ir-entradas",
                        to: Rota::Entradas {},
                        title: t("casca.entradas"),
                        "aria-label": if novas > 0 { t("casca.entradas_contagem").replace("{n}", &novas.to_string()) } else { t("casca.entradas").to_string() },
                        Icone { nome: NomeIcone::Entradas }
                        span { class: "texto-nav", {t("casca.entradas")} }
                        if novas > 0 {
                            span { class: "contador", id: "contador-entradas", "aria-hidden": "true", "{novas}" }
                        } else if sem_contagem_entradas {
                            span { class: "contador", id: "sem-contador-entradas", title: t("casca.sem_contagem"), "?" }
                        }
                    }
                }
                if eu.perfil.pode(Permissao::NegocioLer) {
                    Link {
                        class: if em_funil { "ativa" } else { "" },
                        id: "ir-funil",
                        to: Rota::Funil {},
                        title: t("casca.funil"),
                        Icone { nome: NomeIcone::Funil }
                        span { class: "texto-nav", {t("casca.funil")} }
                    }
                }
                if eu.perfil.pode(Permissao::NegocioLer) && eu.perfil.pode(Permissao::PessoaLer) {
                    Link {
                        class: if em_painel { "ativa" } else { "" },
                        id: "ir-painel",
                        to: Rota::Painel {},
                        title: t("casca.painel"),
                        Icone { nome: NomeIcone::Painel }
                        span { class: "texto-nav", {t("casca.painel")} }
                    }
                }
                Link {
                    class: if em_config { "ir-config ativa" } else { "ir-config" },
                    id: "ir-configuracoes",
                    to: Rota::ConfiguracoesInicio {},
                    title: t("cfg.titulo"),
                    "aria-label": t("cfg.titulo"),
                    Icone { nome: NomeIcone::Configuracoes }
                    span { class: "texto-nav so-mesa", {t("cfg.titulo")} }
                    span { class: "texto-nav so-celular", "aria-hidden": "true", {t("casca.config_curto")} }
                }
                button {
                    class: "recolher",
                    id: "recolher",
                    title: titulo_barra,
                    "aria-label": titulo_barra,
                    "aria-pressed": if recolhida() { "true" } else { "false" },
                    onclick: move |_| {
                        let nova = !recolhida();
                        recolhida.set(nova);
                        guardar_barra(nova);
                    },
                    Icone { nome: NomeIcone::Recolher }
                    span { class: "texto-nav", {t("casca.recolher")} }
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
            for s in sorteada.read().0.first().cloned() {
                crate::usuarios::FolhaSenha { key: "{s.chave()}", s }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use OpcaoNovo::{Negocio, Pessoa, Tarefa};

    #[test]
    fn o_novo_abre_primeiro_o_da_tela() {
        let adm = Perfil::Administrador;
        assert_eq!(
            opcoes_do_novo(adm, &Rota::Funil {}),
            [Negocio, Pessoa, Tarefa]
        );
        assert_eq!(
            opcoes_do_novo(adm, &Rota::Hoje {}),
            [Tarefa, Pessoa, Negocio]
        );
        assert_eq!(
            opcoes_do_novo(adm, &Rota::Pessoas {}),
            [Pessoa, Tarefa, Negocio]
        );
        for rota in [Rota::Hoje {}, Rota::Pessoas {}, Rota::Funil {}] {
            assert!(opcoes_do_novo(Perfil::Consulta, &rota).is_empty());
        }
        assert_eq!(
            opcoes_do_novo(Perfil::Vendedor, &Rota::Hoje {}),
            [Tarefa, Pessoa, Negocio]
        );
    }

    #[test]
    fn o_novo_some_onde_some_hoje() {
        for rota in [
            Rota::Editar { id: 1 },
            Rota::Mesclar { id: 1 },
            Rota::Backup {},
            Rota::Exemplos {},
            Rota::Importar {},
        ] {
            assert!(!mostra_novo(&rota));
        }
        for rota in [
            Rota::Usuarios {},
            Rota::Preferencias {},
            Rota::ConfiguracoesInicio {},
        ] {
            assert!(!mostra_novo(&rota), "{rota:?}");
        }
        for rota in [
            Rota::Hoje {},
            Rota::Pessoas {},
            Rota::Ficha { id: 1 },
            Rota::Funil {},
        ] {
            assert!(mostra_novo(&rota));
        }
    }
}
