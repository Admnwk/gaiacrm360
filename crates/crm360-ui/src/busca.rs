// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A caixa do topo: busca global e paleta de acoes numa caixa so'. Vazia, mostra o que criar e para onde ir; com
//! texto, as acoes que casam e, a partir de 2 caracteres, pessoas, negocios e tarefas (`GET /busca`), cada grupo so'
//! para quem o le. "/" fora de campo de texto e Ctrl+K (ou Cmd+K) em qualquer lugar levam o foco para ela; setas
//! andam pelos grupos, Enter abre e Esc fecha.

use crm360_tipos::acesso::{Perfil, Permissao};
use crm360_tipos::busca::{AchadoTarefa, ResultadoBusca};
use dioxus::prelude::*;

use crate::api::{esperar, use_api, ErroApi};
use crate::casca::OpcaoNovo;
use crate::formato::{classe_do_estagio, codificar, data_do_dia, nome_do_estagio, reais};
use crate::icones::{Icone, NomeIcone};
use crate::negocio::{classe_do_estado, nome_do_estado};
use crate::textos::t;
use crate::{configuracoes, tema, use_eu, Rota};

/// Acoes que casam com o texto, no maximo.
const ACOES_MAX: usize = 6;

/// Com menos de 2 caracteres a busca acharia quase todo mundo: nao busca (as acoes ja' filtram com 1).
pub(crate) fn deve_buscar(texto: &str) -> bool {
    texto.trim().chars().count() >= 2
}

/// "/" leva o foco para a busca so' fora de campo de texto (dentro de um, e' a barra que a pessoa esta digitando);
/// Ctrl+K e Cmd+K em qualquer lugar. Ctrl+Alt (o AltGr do Windows) nao e' Ctrl.
pub(crate) fn atalho_da_busca(
    tecla: &str,
    alvo_editavel: bool,
    ctrl: bool,
    alt: bool,
    meta: bool,
) -> bool {
    let k = tecla.eq_ignore_ascii_case("k");
    if k && (meta || (ctrl && !alt)) {
        return true;
    }
    let altgr = ctrl && alt;
    tecla == "/" && !alvo_editavel && !meta && (altgr || (!ctrl && !alt))
}

/// Sem acento e minusculo, para casar o que se digita com o texto das acoes e das etiquetas. O acento que vem separado
/// da letra (U+0300 a U+036F, texto copiado do macOS, por exemplo) sai tambem.
pub(crate) fn dobrar(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '\u{300}'..='\u{36f}'))
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            outro => outro,
        })
        .collect()
}

/// Os acentos que chegam separados da letra: o acento, as letras e as letras ja' com ele.
const ACENTOS: [(char, &str, &str); 6] = [
    ('\u{300}', "aeiou", "àèìòù"),
    ('\u{301}', "aeiou", "áéíóú"),
    ('\u{302}', "aeiou", "âêîôû"),
    ('\u{303}', "aon", "ãõñ"),
    ('\u{308}', "aeiou", "äëïöü"),
    ('\u{327}', "c", "ç"),
];

/// Junta a' letra minuscula o acento que veio separado dela, como o servidor grava a etiqueta. O que nao esta' em
/// [`ACENTOS`] fica como veio.
pub(crate) fn compor(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len());
    for c in texto.chars() {
        let junta = s.chars().last().and_then(|letra| {
            let (_, soltas, juntas) = ACENTOS.iter().find(|a| a.0 == c)?;
            let i = soltas.chars().position(|x| x == letra)?;
            juntas.chars().nth(i)
        });
        match junta {
            Some(j) => {
                s.pop();
                s.push(j);
            }
            None => s.push(c),
        }
    }
    s
}

/// O que uma acao faz.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Alvo {
    /// Abre a folha do "+ Novo".
    Criar(OpcaoNovo),
    /// Vai para a tela.
    Ir(Rota),
    /// Troca o tema claro/escuro.
    Tema,
}

/// Uma acao da paleta.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Acao {
    /// O texto.
    pub(crate) texto: String,
    /// Outras palavras que acham a acao.
    pub(crate) palavras: &'static str,
    /// O icone.
    pub(crate) icone: NomeIcone,
    /// O que faz.
    pub(crate) alvo: Alvo,
    /// Aparece com a caixa vazia (as de Configuracoes so' aparecem digitando).
    pub(crate) sempre: bool,
}

/// As acoes que o perfil pode, na ordem da paleta: criar, as telas da barra, o tema e as telas de Configuracoes.
pub(crate) fn acoes(perfil: Perfil) -> Vec<Acao> {
    let mut v = Vec::new();
    for (o, texto, palavras) in [
        (
            OpcaoNovo::Pessoa,
            t("busca.criar_pessoa"),
            "novo cadastrar cliente empresa ficha",
        ),
        (
            OpcaoNovo::Negocio,
            t("busca.criar_negocio"),
            "novo abrir oportunidade venda",
        ),
        (
            OpcaoNovo::Tarefa,
            t("busca.criar_tarefa"),
            "novo nova agendar ligacao lembrete",
        ),
    ] {
        if perfil.pode(o.porta()) {
            v.push(Acao {
                texto: texto.into(),
                palavras,
                icone: o.icone(),
                alvo: Alvo::Criar(o),
                sempre: true,
            });
        }
    }
    let le_pessoas = perfil.pode(Permissao::PessoaLer);
    let le_negocios = perfil.pode(Permissao::NegocioLer);
    for (rota, texto, palavras, icone, pode) in [
        (
            Rota::Hoje {},
            t("casca.hoje"),
            "inicio agenda tarefas dia",
            NomeIcone::Hoje,
            true,
        ),
        (
            Rota::Pessoas {},
            t("casca.pessoas"),
            "lista clientes contatos",
            NomeIcone::Pessoas,
            le_pessoas,
        ),
        (
            Rota::Entradas {},
            t("casca.entradas"),
            "fila leads triagem interessados",
            NomeIcone::Entradas,
            perfil.pode(Permissao::EntradaTriar),
        ),
        (
            Rota::Funil {},
            t("casca.funil"),
            "quadro kanban etapas",
            NomeIcone::Funil,
            le_negocios,
        ),
        (
            Rota::Negocios {},
            t("lista_negocios.titulo"),
            "lista oportunidades vendas",
            NomeIcone::Funil,
            le_negocios,
        ),
        (
            Rota::Painel {},
            t("casca.painel"),
            "dashboard numeros indicadores relatorio",
            NomeIcone::Painel,
            le_negocios && le_pessoas,
        ),
        (
            Rota::ConfiguracoesInicio {},
            t("cfg.titulo"),
            "ajustes opcoes",
            NomeIcone::Configuracoes,
            true,
        ),
    ] {
        if pode {
            v.push(Acao {
                texto: texto.into(),
                palavras,
                icone,
                alvo: Alvo::Ir(rota),
                sempre: true,
            });
        }
    }
    v.push(Acao {
        texto: t("casca.tema").into(),
        palavras: "escuro claro modo noturno cor",
        icone: NomeIcone::Preferencias,
        alvo: Alvo::Tema,
        sempre: true,
    });
    for (rota, texto) in configuracoes::telas_do_perfil(perfil) {
        v.push(Acao {
            texto: texto.into(),
            palavras: "configuracoes ajustes",
            icone: NomeIcone::Configuracoes,
            alvo: Alvo::Ir(rota),
            sempre: false,
        });
    }
    v
}

/// As acoes que casam com `texto`: todas as palavras digitadas aparecem no texto ou nas palavras da acao. Vazio = as
/// que aparecem sempre.
pub(crate) fn filtrar(acoes: &[Acao], texto: &str) -> Vec<Acao> {
    let digitado = dobrar(texto);
    let palavras: Vec<&str> = digitado.split_whitespace().collect();
    if palavras.is_empty() {
        return acoes.iter().filter(|a| a.sempre).cloned().collect();
    }
    acoes
        .iter()
        .filter(|a| {
            let alvo = dobrar(&format!("{} {}", a.texto, a.palavras));
            palavras.iter().all(|p| alvo.contains(p))
        })
        .take(ACOES_MAX)
        .cloned()
        .collect()
}

/// Para onde a tarefa achada leva: o negocio dela, senao a ficha, senao o Hoje.
pub(crate) fn destino_da_tarefa(a: &AchadoTarefa) -> Rota {
    match (a.negocio_id, a.pessoa_id) {
        (Some(id), _) => Rota::Negocio { id },
        (None, Some(id)) => Rota::Ficha { id },
        (None, None) => Rota::Hoje {},
    }
}

/// Um item que as setas alcancam, na ordem da lista.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Item {
    Acao(Alvo),
    Abrir(Rota),
}

/// Os itens na ordem em que aparecem: acoes, pessoas, negocios, tarefas.
pub(crate) fn itens(acoes: &[Acao], r: Option<&ResultadoBusca>) -> Vec<Item> {
    let mut v: Vec<Item> = acoes.iter().map(|a| Item::Acao(a.alvo.clone())).collect();
    if let Some(r) = r {
        if let Some(g) = &r.pessoas {
            v.extend(
                g.itens
                    .iter()
                    .map(|p| Item::Abrir(Rota::Ficha { id: p.id })),
            );
        }
        if let Some(g) = &r.negocios {
            v.extend(
                g.itens
                    .iter()
                    .map(|n| Item::Abrir(Rota::Negocio { id: n.id })),
            );
        }
        if let Some(g) = &r.tarefas {
            v.extend(g.itens.iter().map(|a| Item::Abrir(destino_da_tarefa(a))));
        }
    }
    v
}

/// O ouvinte das teclas da pagina: `/` ou Ctrl+K (Cmd+K) levam a busca, menos com uma folha aberta (a busca
/// ficaria escondida atras dela).
fn ouvir_os_atalhos() {
    crate::plataforma::ouvir_teclas(|t| {
        if t.folha || !atalho_da_busca(&t.tecla, t.editavel, t.ctrl, t.alt, t.meta) {
            return false;
        }
        crate::focar("busca-global");
        true
    });
}

/// O titulo de um grupo da lista.
fn titulo_do_grupo(texto: &'static str) -> Element {
    rsx! {
        li { class: "grupo-busca", role: "presentation", {texto} }
    }
}

#[component]
pub(crate) fn BuscaGlobal(ao_criar: EventHandler<OpcaoNovo>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let navegador = use_navigator();
    let mut escuro = use_context::<Signal<bool>>();
    let mut texto = use_signal(String::new);
    let mut aberta = use_signal(|| false);
    let mut marcado = use_signal(|| 0_usize);
    // cada letra abre uma geracao nova; a resposta de uma geracao velha e' descartada quando chega
    let mut geracao = use_signal(|| 0_u32);
    let mut resultado = use_signal(|| None::<Result<ResultadoBusca, ErroApi>>);
    use_hook(ouvir_os_atalhos);
    let todas = acoes(eu.perfil);

    let mut buscar = move |valor: String| {
        let g = geracao.peek().wrapping_add(1);
        geracao.set(g);
        marcado.set(0);
        aberta.set(true);
        resultado.set(None);
        let pronto = deve_buscar(&valor);
        texto.set(valor.clone());
        if !pronto {
            return;
        }
        spawn(async move {
            esperar(300).await;
            if *geracao.peek() != g {
                return;
            }
            let caminho = format!("/busca?q={}", codificar(valor.trim()));
            let r = api.ler::<ResultadoBusca>(&caminho).await;
            if *geracao.peek() == g {
                resultado.set(Some(r));
            }
        });
    };
    let mut fechar = move || {
        aberta.set(false);
        texto.set(String::new());
        resultado.set(None);
        let g = geracao.peek().wrapping_add(1);
        geracao.set(g);
    };
    let mut fazer = move |item: Item| {
        fechar();
        match item {
            Item::Abrir(rota) | Item::Acao(Alvo::Ir(rota)) => {
                navegador.push(rota);
            }
            Item::Acao(Alvo::Criar(o)) => ao_criar.call(o),
            Item::Acao(Alvo::Tema) => {
                let novo = !escuro();
                escuro.set(novo);
                tema::guardar(novo);
            }
        }
    };

    let digitado = texto();
    let visiveis = filtrar(&todas, &digitado);
    let buscando = deve_buscar(&digitado);
    let lido = resultado.read().clone();
    let achados = match (&lido, buscando) {
        (Some(Ok(r)), true) => Some(r.clone()),
        _ => None,
    };
    let lista = itens(&visiveis, achados.as_ref());
    let total = lista.len();
    let mostrar = aberta();
    let marcado_agora = if total == 0 {
        0
    } else {
        marcado().min(total - 1)
    };
    let ativo = (mostrar && total > 0).then(|| format!("busca-item-{marcado_agora}"));
    let nada = buscando
        && visiveis.is_empty()
        && achados.as_ref().is_some_and(|r| {
            r.pessoas.as_ref().is_none_or(|g| g.itens.is_empty())
                && r.negocios.as_ref().is_none_or(|g| g.itens.is_empty())
                && r.tarefas.as_ref().is_none_or(|g| g.itens.is_empty())
        });
    let lista_teclas = lista.clone();
    // o indice de cada item na lista inteira, para as setas e o `aria-activedescendant`
    let contador = std::cell::Cell::new(0_usize);
    let proximo = || {
        let atual = contador.get();
        contador.set(atual + 1);
        atual
    };

    rsx! {
        div { class: "busca-global", role: "search",
            label { class: "so-leitor", r#for: "busca-global", {t("busca.rotulo")} }
            Icone { nome: NomeIcone::Buscar }
            input {
                id: "busca-global",
                r#type: "search",
                placeholder: t("busca.dica"),
                autocomplete: "off",
                role: "combobox",
                "aria-autocomplete": "list",
                "aria-controls": "busca-resultados",
                "aria-expanded": if mostrar { "true" } else { "false" },
                "aria-activedescendant": ativo.clone().unwrap_or_default(),
                value: "{texto}",
                oninput: move |e| buscar(e.value()),
                onfocus: move |_| aberta.set(true),
                onkeydown: move |e: KeyboardEvent| match e.key() {
                    Key::ArrowDown if total > 0 => {
                        e.prevent_default();
                        aberta.set(true);
                        marcado.set((marcado_agora + 1).min(total - 1));
                    }
                    Key::ArrowUp if total > 0 => {
                        e.prevent_default();
                        marcado.set(marcado_agora.saturating_sub(1));
                    }
                    // com a lista fechada, Enter nao abre o que nao se ve
                    Key::Enter if mostrar => {
                        if let Some(item) = lista_teclas.get(marcado_agora) {
                            e.prevent_default();
                            fazer(item.clone());
                        }
                    }
                    Key::Escape => aberta.set(false),
                    _ => {}
                },
            }
            if mostrar {
                div { class: "veu-menu", onclick: move |_| aberta.set(false) }
                ul { class: "menu resultados-busca", id: "busca-resultados", role: "listbox",
                    if !visiveis.is_empty() {
                        {titulo_do_grupo(if digitado.trim().is_empty() { t("busca.grupo.acoes") } else { t("busca.grupo.acoes_achadas") })}
                        for a in visiveis.iter() {
                            {
                                let n = proximo();
                                let alvo = a.alvo.clone();
                                rsx! {
                                    li {
                                        key: "acao-{n}",
                                        id: "busca-item-{n}",
                                        class: if n == marcado_agora { "item-menu marcado" } else { "item-menu" },
                                        role: "option",
                                        "aria-selected": if n == marcado_agora { "true" } else { "false" },
                                        "data-acao": "{a.texto}",
                                        onmousedown: move |e| e.prevent_default(),
                                        onclick: move |_| fazer(Item::Acao(alvo.clone())),
                                        span { class: "acao-busca",
                                            Icone { nome: a.icone }
                                            span { class: "nome-busca", "{a.texto}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if buscando {
                        match &lido {
                            None => rsx! { li { class: "nota-busca suave", role: "presentation", {t("busca.buscando")} } },
                            Some(Err(_)) => rsx! { li { class: "nota-busca t-perigo", role: "presentation", {t("busca.erro")} } },
                            Some(Ok(r)) => rsx! {
                                if let Some(g) = &r.pessoas {
                                    if !g.itens.is_empty() || g.erro.is_some() {
                                        {titulo_do_grupo(t("busca.grupo.pessoas"))}
                                    }
                                    if g.erro.is_some() {
                                        li { class: "nota-busca t-perigo", role: "presentation", {t("busca.erro_grupo")} }
                                    }
                                    for p in g.itens.iter() {
                                        {
                                            let n = proximo();
                                            let id = p.id;
                                            rsx! {
                                                li {
                                                    key: "pessoa-{id}",
                                                    id: "busca-item-{n}",
                                                    class: if n == marcado_agora { "item-menu marcado" } else { "item-menu" },
                                                    role: "option",
                                                    "aria-selected": if n == marcado_agora { "true" } else { "false" },
                                                    "data-pessoa": "{id}",
                                                    onmousedown: move |e| e.prevent_default(),
                                                    onclick: move |_| fazer(Item::Abrir(Rota::Ficha { id })),
                                                    span { class: "nome-busca", "{p.nome}" }
                                                    if p.exemplo { crate::exemplos::SeloExemplo {} }
                                                    span { class: "pilula {classe_do_estagio(p.estagio)}", {nome_do_estagio(p.estagio)} }
                                                }
                                            }
                                        }
                                    }
                                    if g.mais {
                                        li { class: "nota-busca suave", role: "presentation", {t("busca.mais")} }
                                    }
                                }
                                if let Some(g) = &r.negocios {
                                    if !g.itens.is_empty() || g.erro.is_some() {
                                        {titulo_do_grupo(t("busca.grupo.negocios"))}
                                    }
                                    if g.erro.is_some() {
                                        li { class: "nota-busca t-perigo", role: "presentation", {t("busca.erro_grupo")} }
                                    }
                                    for ng in g.itens.iter() {
                                        {
                                            let n = proximo();
                                            let id = ng.id;
                                            rsx! {
                                                li {
                                                    key: "negocio-{id}",
                                                    id: "busca-item-{n}",
                                                    class: if n == marcado_agora { "item-menu marcado" } else { "item-menu" },
                                                    role: "option",
                                                    "aria-selected": if n == marcado_agora { "true" } else { "false" },
                                                    "data-negocio": "{id}",
                                                    onmousedown: move |e| e.prevent_default(),
                                                    onclick: move |_| fazer(Item::Abrir(Rota::Negocio { id })),
                                                    span { class: "nome-busca",
                                                        "{ng.titulo}"
                                                        span { class: "suave", " · {ng.pessoa} · {reais(ng.valor_centavos)}" }
                                                    }
                                                    if ng.exemplo { crate::exemplos::SeloExemplo {} }
                                                    span { class: "pilula {classe_do_estado(ng.estado)}", {nome_do_estado(ng.estado)} }
                                                }
                                            }
                                        }
                                    }
                                    if g.mais {
                                        li { class: "nota-busca suave", role: "presentation", {t("busca.mais")} }
                                    }
                                }
                                if let Some(g) = &r.tarefas {
                                    if !g.itens.is_empty() || g.erro.is_some() {
                                        {titulo_do_grupo(t("busca.grupo.tarefas"))}
                                    }
                                    if g.erro.is_some() {
                                        li { class: "nota-busca t-perigo", role: "presentation", {t("busca.erro_grupo")} }
                                    }
                                    for ta in g.itens.iter() {
                                        {
                                            let n = proximo();
                                            let destino = destino_da_tarefa(ta);
                                            let feita = ta.estado == crm360_tipos::tarefa::EstadoTarefa::Feita;
                                            rsx! {
                                                li {
                                                    key: "tarefa-{ta.id}",
                                                    id: "busca-item-{n}",
                                                    class: if n == marcado_agora { "item-menu marcado" } else { "item-menu" },
                                                    role: "option",
                                                    "aria-selected": if n == marcado_agora { "true" } else { "false" },
                                                    "data-tarefa": "{ta.id}",
                                                    onmousedown: move |e| e.prevent_default(),
                                                    onclick: move |_| fazer(Item::Abrir(destino.clone())),
                                                    span { class: "nome-busca",
                                                        "{ta.titulo}"
                                                        span { class: "suave", " · {data_do_dia(&ta.dia)}" }
                                                    }
                                                    if ta.exemplo { crate::exemplos::SeloExemplo {} }
                                                    if feita {
                                                        span { class: "pilula p-cli", {t("busca.feita")} }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if g.mais {
                                        li { class: "nota-busca suave", role: "presentation", {t("busca.mais")} }
                                    }
                                }
                                if nada {
                                    li { class: "nota-busca suave", role: "presentation", {t("busca.nada")} }
                                }
                            },
                        }
                    } else if visiveis.is_empty() {
                        li { class: "nota-busca suave", role: "presentation", {t("busca.nada")} }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::busca::{
        AchadoNegocio, AchadoPessoa, GrupoNegocios, GrupoPessoas, GrupoTarefas,
    };
    use crm360_tipos::negocio::EstadoNegocio;
    use crm360_tipos::pessoa::{Estagio, TipoPessoa};
    use crm360_tipos::tarefa::EstadoTarefa;

    #[test]
    fn busca_so_com_dois_caracteres() {
        for curto in ["a", "  a ", ""] {
            assert!(!deve_buscar(curto), "{curto:?}");
        }
        for bom in ["an", " 34 "] {
            assert!(deve_buscar(bom), "{bom:?}");
        }
    }

    #[test]
    fn barra_fora_de_campo_e_ctrl_k_em_qualquer_lugar() {
        // tecla, editavel, ctrl, alt, meta
        assert!(atalho_da_busca("/", false, false, false, false));
        assert!(!atalho_da_busca("/", true, false, false, false));
        // a barra pelo AltGr do teclado ABNT2 chega como Ctrl+Alt
        assert!(atalho_da_busca("/", false, true, true, false));
        assert!(!atalho_da_busca("/", false, true, false, false));
        assert!(!atalho_da_busca("a", false, false, false, false));
        for editavel in [false, true] {
            assert!(atalho_da_busca("k", editavel, true, false, false));
            assert!(atalho_da_busca("K", editavel, true, false, false));
            assert!(atalho_da_busca("k", editavel, false, false, true));
        }
        assert!(!atalho_da_busca("k", false, false, false, false));
        assert!(!atalho_da_busca("k", false, true, true, false));
    }

    #[test]
    fn dobrar_tira_acento_e_caixa() {
        assert_eq!(dobrar("Configurações"), "configuracoes");
        assert_eq!(dobrar("NEGÓCIO"), "negocio");
        assert_eq!(dobrar("Ação"), "acao");
        // o acento separado da letra (texto copiado do macOS, por exemplo) da' na mesma forma
        assert_eq!(dobrar("Nego\u{301}cio"), "negocio");
        assert_eq!(compor("ac\u{327}a\u{303}o fami\u{301}lia"), "ação família");
        assert_eq!(compor("\u{301}x\u{301}"), "\u{301}x\u{301}");
        assert_eq!(dobrar("CONFIGURAC\u{327}O\u{303}ES"), "configuracoes");
    }

    fn textos(v: &[Acao]) -> Vec<String> {
        v.iter().map(|a| a.texto.clone()).collect()
    }

    #[test]
    fn acoes_seguem_o_perfil() {
        let adm = acoes(Perfil::Administrador);
        let consulta = acoes(Perfil::Consulta);
        assert!(adm.iter().any(|a| a.alvo == Alvo::Criar(OpcaoNovo::Pessoa)));
        assert!(adm.iter().any(|a| a.alvo == Alvo::Ir(Rota::Usuarios {})));
        assert!(adm.iter().any(|a| a.alvo == Alvo::Ir(Rota::Backup {})));
        // quem consulta nao cria nada nem administra
        assert!(!consulta.iter().any(|a| matches!(a.alvo, Alvo::Criar(_))));
        assert!(!consulta
            .iter()
            .any(|a| a.alvo == Alvo::Ir(Rota::Usuarios {})));
        assert!(!consulta
            .iter()
            .any(|a| a.alvo == Alvo::Ir(Rota::Entradas {})));
        assert!(consulta.iter().any(|a| a.alvo == Alvo::Ir(Rota::Painel {})));
        assert!(consulta.iter().any(|a| a.alvo == Alvo::Tema));
        let vendedor = acoes(Perfil::Vendedor);
        assert!(vendedor
            .iter()
            .any(|a| a.alvo == Alvo::Ir(Rota::Entradas {})));
        assert!(!vendedor.iter().any(|a| a.alvo == Alvo::Ir(Rota::Backup {})));
    }

    #[test]
    fn filtrar_pelas_palavras_sem_acento() {
        let adm = acoes(Perfil::Administrador);
        // vazia: so' as de sempre (criar, telas da barra, tema); Configuracoes so' digitando
        let vazia = filtrar(&adm, "  ");
        assert!(vazia.iter().all(|a| a.sempre));
        assert!(!vazia.iter().any(|a| a.alvo == Alvo::Ir(Rota::Backup {})));
        assert_eq!(textos(&filtrar(&adm, "backup")), ["Backup"]);
        assert!(filtrar(&adm, "NEGOCIO")
            .iter()
            .any(|a| a.alvo == Alvo::Criar(OpcaoNovo::Negocio)));
        assert!(filtrar(&adm, "dashboard")
            .iter()
            .any(|a| a.alvo == Alvo::Ir(Rota::Painel {})));
        // todas as palavras
        assert!(filtrar(&adm, "backup pessoa").is_empty());
        assert!(filtrar(&adm, "e").len() <= ACOES_MAX);
    }

    #[test]
    fn tarefa_abre_o_negocio_senao_a_ficha_senao_o_hoje() {
        let mut a = AchadoTarefa {
            id: 1,
            titulo: "Ligar".into(),
            dia: "2026-12-01".into(),
            estado: EstadoTarefa::Aberta,
            pessoa_id: Some(7),
            negocio_id: Some(9),
            exemplo: false,
        };
        assert_eq!(destino_da_tarefa(&a), Rota::Negocio { id: 9 });
        a.negocio_id = None;
        assert_eq!(destino_da_tarefa(&a), Rota::Ficha { id: 7 });
        a.pessoa_id = None;
        assert_eq!(destino_da_tarefa(&a), Rota::Hoje {});
    }

    #[test]
    fn setas_andam_por_acoes_pessoas_negocios_e_tarefas_nessa_ordem() {
        let adm = acoes(Perfil::Administrador);
        let so_backup = filtrar(&adm, "backup");
        let r = ResultadoBusca {
            pessoas: Some(GrupoPessoas {
                itens: vec![AchadoPessoa {
                    id: 3,
                    tipo: TipoPessoa::Fisica,
                    nome: "Ana".into(),
                    estagio: Estagio::Cliente,
                    exemplo: false,
                }],
                ..Default::default()
            }),
            negocios: Some(GrupoNegocios {
                itens: vec![AchadoNegocio {
                    id: 5,
                    titulo: "Plano".into(),
                    pessoa_id: 3,
                    pessoa: "Ana".into(),
                    estado: EstadoNegocio::Aberto,
                    valor_centavos: 0,
                    exemplo: false,
                }],
                ..Default::default()
            }),
            tarefas: Some(GrupoTarefas {
                itens: vec![AchadoTarefa {
                    id: 8,
                    titulo: "Ligar".into(),
                    dia: "2026-12-01".into(),
                    estado: EstadoTarefa::Aberta,
                    pessoa_id: Some(3),
                    negocio_id: None,
                    exemplo: false,
                }],
                ..Default::default()
            }),
        };
        assert_eq!(
            itens(&so_backup, Some(&r)),
            [
                Item::Acao(Alvo::Ir(Rota::Backup {})),
                Item::Abrir(Rota::Ficha { id: 3 }),
                Item::Abrir(Rota::Negocio { id: 5 }),
                Item::Abrir(Rota::Ficha { id: 3 }),
            ]
        );
        assert_eq!(
            itens(&so_backup, None),
            [Item::Acao(Alvo::Ir(Rota::Backup {}))]
        );
    }
}
