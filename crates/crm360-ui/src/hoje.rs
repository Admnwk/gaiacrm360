// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A tela inicial: o que fazer hoje.
//!
//! Atrasadas (a mais antiga primeiro), de hoje (pela hora), dos proximos 7 dias e as feitas hoje (com desfazer); ao
//! lado, os negocios parados, os negocios sem proxima tarefa e os interessados novos. Cada bloco diz quantos sao
//! ao todo e "e mais N" quando passa do que veio. "Selecionar" marca tarefas para levar a outro dia de uma vez.

use crm360_tipos::acesso::{Permissao, PrimeirosPassos as Passos};
use crm360_tipos::tarefa::{Bloco, Hoje as DadosHoje, Lote, NegocioDoDia, PessoaDoDia, Tarefa};
use dioxus::prelude::*;
use time::Date;

use crate::api::{use_api, ErroApi, Metodo};
use crate::entrar::Falha;
use crate::formato::{dias_na_etapa, ler_dia, reais};
use crate::icones::{Icone, NomeIcone};
use crate::tarefa::{
    abrir_folha, atalhos_de_adiar, FolhaTarefa, LinhaTarefa, RascunhoTarefa, RecargaTarefas,
    Selecao,
};
use crate::textos::t;
use crate::{use_eu, Rota};

/// O filtro "Minhas" x "Da equipe", guardado acima das telas (voltar da ficha encontra o Hoje como estava): o
/// usuario que escolheu e a escolha. Outro usuario na mesma aba (saiu e entrou outro) volta ao padrao do perfil.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct SoMinhas(pub(crate) Option<(i64, bool)>);

impl SoMinhas {
    /// A escolha valida para o usuario; sem escolha dele, o padrao.
    pub(crate) fn para(self, usuario: i64, padrao: bool) -> bool {
        match self.0 {
            Some((u, minhas)) if u == usuario => minhas,
            _ => padrao,
        }
    }
}

const DIAS_DA_SEMANA_LONGO: [&str; 7] = [
    "semana.segunda",
    "semana.terca",
    "semana.quarta",
    "semana.quinta",
    "semana.sexta",
    "semana.sabado",
    "semana.domingo",
];

/// `quinta-feira, 26 de novembro`.
pub(crate) fn data_por_extenso(d: Date) -> String {
    let semana = t(DIAS_DA_SEMANA_LONGO[usize::from(d.weekday().number_days_from_monday())]);
    let mes = t(crate::formato::MESES[usize::from(u8::from(d.month())) - 1]);
    format!("{semana}, {} de {mes}", d.day())
}

/// Bom dia ate' meio-dia, boa tarde ate' as 18h, boa noite depois.
pub(crate) fn saudacao(hora: u8) -> &'static str {
    match hora {
        0..=11 => t("hoje.bom_dia"),
        12..=17 => t("hoje.boa_tarde"),
        _ => t("hoje.boa_noite"),
    }
}

/// O primeiro nome, para a saudacao.
pub(crate) fn primeiro_nome(nome: &str) -> &str {
    nome.split_whitespace().next().unwrap_or("")
}

/// "e mais N" quando o bloco tem mais do que veio.
pub(crate) fn e_mais<T>(b: &Bloco<T>) -> Option<String> {
    let resto = b.total - b.itens.len() as i64;
    (resto > 0).then(|| t("hoje.e_mais").replace("{n}", &resto.to_string()))
}

#[component]
pub(crate) fn Hoje() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut so_minhas = use_context::<Signal<SoMinhas>>();
    let recarga = use_context::<Signal<RecargaTarefas>>();
    // quem nao tem tarefa propria (consulta) comeca vendo as de todos
    let tem_tarefa = eu.perfil.pode(Permissao::TarefaEscrever);
    let minhas = so_minhas().para(eu.id, tem_tarefa);
    let eu_id = eu.id;
    let dados = use_resource(move || async move {
        let _ = recarga();
        let minhas = so_minhas().para(eu_id, tem_tarefa);
        let filtro = if minhas {
            format!("?responsavel_id={eu_id}")
        } else {
            String::new()
        };
        api.ler::<DadosHoje>(&format!("/hoje{filtro}")).await
    });
    let selecionando = use_signal(|| false);
    let selecao = use_signal(Selecao::default);
    let aviso_lote = use_signal(|| None::<ErroApi>);

    let estado = dados.read().clone();
    let corpo = match estado {
        None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
        Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
        Some(Ok(h)) => {
            let hoje = ler_dia(&h.dia).unwrap_or_else(|| crate::hoje_no_fuso(eu.fuso_minutos));
            rsx! { Conteudo { h, hoje, minhas, selecionando, selecao, aviso_lote } }
        }
    };
    let hora_local = crate::hora_no_fuso(eu.fuso_minutos);
    let hoje_local = crate::hoje_no_fuso(eu.fuso_minutos);

    rsx! {
        div { class: "cabeca",
            div {
                div { class: "suave", id: "data-hoje", {data_por_extenso(hoje_local)} }
                h1 { "{saudacao(hora_local)}, {primeiro_nome(&eu.nome)}" }
            }

        }
        div { class: "chips", role: "radiogroup", "aria-label": t("hoje.de_quem"),
            button {
                class: if minhas { "chip ativo" } else { "chip" },
                id: "filtro-minhas",
                role: "radio",
                "aria-checked": if minhas { "true" } else { "false" },
                onclick: move |_| so_minhas.set(SoMinhas(Some((eu_id, true)))),
                {t("hoje.minhas")}
            }
            button {
                class: if minhas { "chip" } else { "chip ativo" },
                id: "filtro-todas",
                role: "radio",
                "aria-checked": if minhas { "false" } else { "true" },
                onclick: move |_| so_minhas.set(SoMinhas(Some((eu_id, false)))),
                {t("hoje.todas")}
            }
        }
        crate::titular::AvisoDePedidos {}
        crate::backup::AvisoDoBackup {}
        PrimeirosPassos {}
        {corpo}
    }
}

/// A chave, no armazenamento do navegador, do cartao de primeiros passos dispensado.
pub(crate) const CHAVE_PASSOS: &str = "crm360_passos_dispensados";

/// Quantos dos 3 passos o banco diz que ja' foram feitos.
pub(crate) fn passos_feitos(p: &Passos) -> usize {
    [p.equipe, p.pessoas, p.negocios]
        .into_iter()
        .filter(|feito| *feito)
        .count()
}

/// O cartao de primeiros passos, so' para quem gere usuarios: some com os 3 feitos ou com "Dispensar".
#[component]
fn PrimeirosPassos() -> Element {
    let api = use_api();
    let eu = use_eu();
    let pode = eu.perfil.pode(Permissao::UsuarioGerir);
    let mut dispensado =
        use_signal(|| crate::plataforma::guardado(CHAVE_PASSOS).is_some_and(|v| v == "1"));
    let mut carregando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let navegador = use_navigator();
    let passos = use_resource(move || async move {
        if !pode || dispensado() {
            return None;
        }
        api.ler::<Passos>("/primeiros-passos")
            .await
            .map_err(|e| api.faltou(e))
            .ok()
    });
    let Some(Some(p)) = *passos.read() else {
        return rsx! {};
    };
    let feitos = passos_feitos(&p);
    if feitos == 3 {
        return rsx! {};
    }
    let largura = feitos * 100 / 3;
    let oferece = crate::exemplos::oferece_exemplo(&p, eu.perfil);
    let com_exemplo = p.exemplos > 0 && eu.perfil.pode(Permissao::ExemploGerir);
    let ver_exemplo = move |_| async move {
        if carregando() {
            return;
        }
        carregando.set(true);
        erro.set(None);
        match api
            .enviar::<crm360_tipos::exemplo::Exemplos, _>(
                Metodo::Post,
                "/exemplos",
                &serde_json::json!({}),
            )
            .await
        {
            Ok(_) => {
                navegador.push(Rota::Funil {});
            }
            Err(x) => erro.set(Some(x)),
        }
        carregando.set(false);
    };
    rsx! {
        section { class: "cartao passos", id: "primeiros-passos", "aria-labelledby": "passos-titulo",
            div { class: "secao",
                h2 { id: "passos-titulo", {t("passos.titulo")} }
                span { class: "legenda", id: "passos-contagem", {t("passos.contagem").replace("{n}", &feitos.to_string())} }
            }
            div {
                class: "barra-progresso",
                role: "progressbar",
                "aria-valuemin": "0",
                "aria-valuemax": "3",
                "aria-valuenow": "{feitos}",
                "aria-label": t("passos.titulo"),
                div { class: "barra-feita", style: "width:{largura}%" }
            }
            ol { class: "lista-passos",
                Passo { id: "passo-equipe", feito: p.equipe, texto: t("passos.equipe"),
                    Link { to: Rota::Usuarios {}, {t("passos.equipe_link")} }
                }
                Passo { id: "passo-pessoas", feito: p.pessoas, texto: t("passos.pessoas"),
                    Link { to: Rota::Pessoas {}, {t("passos.pessoas_link")} }
                    if eu.perfil.pode(Permissao::PessoaImportar) {
                        " · "
                        Link { to: Rota::Importar {}, {t("passos.importar_link")} }
                    }
                }
                Passo { id: "passo-negocios", feito: p.negocios, texto: t("passos.negocios"),
                    Link { to: Rota::Funil {}, {t("passos.negocios_link")} }
                }
            }
            if oferece {
                div { class: "exemplo-passos", id: "passos-exemplo",
                    button {
                        class: "botao contorno",
                        id: "ver-exemplo",
                        disabled: carregando(),
                        onclick: ver_exemplo,
                        if carregando() { {t("geral.carregando")} } else { {t("passos.ver_exemplo")} }
                    }
                    span { class: "legenda", {t("passos.ver_exemplo_explica")} }
                }
            }
            if com_exemplo {
                div { class: "legenda", id: "passos-com-exemplo",
                    {t("passos.com_exemplo")}
                    " "
                    Link { to: Rota::Exemplos {}, {t("passos.remover_exemplo")} }
                }
            }
            if let Some(x) = erro() { Falha { erro: x } }
            div { class: "acoes",
                Link { class: "link", id: "passos-ajustar-funil", to: Rota::Configurar {}, {t("passos.ajustar_funil")} }
                div { class: "espaco" }
                button {
                    class: "botao pequeno",
                    id: "dispensar-passos",
                    onclick: move |_| {
                        crate::plataforma::guardar(CHAVE_PASSOS, "1");
                        dispensado.set(true);
                    },
                    {t("passos.dispensar")}
                }
            }
        }
    }
}

#[component]
fn Passo(id: &'static str, feito: bool, texto: &'static str, children: Element) -> Element {
    rsx! {
        li { class: if feito { "passo-inicial feito" } else { "passo-inicial" }, id, "data-feito": if feito { "1" } else { "0" },
            span { class: "marca-passo", "aria-hidden": "true", if feito { "✓" } }
            div {
                div { class: "rotulo", {texto} }
                if feito {
                    span { class: "so-leitor", {t("passos.feito")} }
                } else {
                    div { class: "legenda", {children} }
                }
            }
        }
    }
}

#[component]
fn Conteudo(
    h: DadosHoje,
    hoje: Date,
    minhas: bool,
    selecionando: Signal<bool>,
    selecao: Signal<Selecao>,
    aviso_lote: Signal<Option<ErroApi>>,
) -> Element {
    let eu = use_eu();
    let pode_marcar = eu.perfil.pode(Permissao::TarefaEscrever);
    let sel = if selecionando() { Some(selecao) } else { None };
    let nada = h.atrasadas.total + h.para_hoje.total + h.proximas.total + h.feitas_hoje.total == 0;
    rsx! {
        div { class: "grade g4",
            Numero { id: "num-atrasadas", alvo: "bloco-atrasadas", rotulo: t("hoje.atrasadas"), valor: h.atrasadas.total, papel: "perigo", icone: NomeIcone::Atrasada }
            Numero { id: "num-hoje", alvo: "bloco-hoje", rotulo: t("hoje.para_hoje"), valor: h.para_hoje.total, papel: "primaria", icone: NomeIcone::Hoje }
            Numero { id: "num-parados", alvo: "bloco-parados", rotulo: t("hoje.parados"), valor: h.negocios_parados.total, papel: "atencao", icone: NomeIcone::Parado }
            Numero { id: "num-novos", alvo: "bloco-novos", rotulo: t("hoje.novos"), valor: h.interessados_novos.total, papel: "informacao", icone: NomeIcone::Novo }
        }
        div { class: "grade g2", style: "margin-top:12px",
            div { class: "cartao", id: "o-que-fazer",
                div { class: "secao",
                    h2 { {t("hoje.o_que_fazer")} }
                    if pode_marcar && !nada {
                        button {
                            class: "botao contorno pequeno",
                            id: "selecionar",
                            "aria-pressed": if selecionando() { "true" } else { "false" },
                            onclick: move |_| {
                                let novo = !selecionando();
                                selecionando.set(novo);
                                aviso_lote.set(None);
                                if !novo {
                                    selecao.set(Selecao::default());
                                }
                            },
                            if selecionando() { {t("hoje.parar_selecao")} } else { {t("hoje.selecionar")} }
                        }
                    }
                }
                if let Some(e) = aviso_lote() {
                    div { id: "aviso-lote", Falha { erro: e } }
                }
                if nada {
                    p { class: "suave vazio", id: "dia-livre", {t("hoje.nada")} }
                }
                BlocoTarefas { id: "bloco-atrasadas", titulo: t("hoje.atrasadas"), bloco: h.atrasadas.clone(), hoje, selecao: sel, mostrar_quem: !minhas }
                BlocoTarefas { id: "bloco-hoje", titulo: t("hoje.para_hoje"), bloco: h.para_hoje.clone(), hoje, selecao: sel, mostrar_quem: !minhas }
                BlocoTarefas { id: "bloco-proximas", titulo: t("hoje.proximas"), bloco: h.proximas.clone(), hoje, selecao: sel, mostrar_quem: !minhas }
                BlocoTarefas { id: "bloco-feitas", titulo: t("hoje.feitas"), bloco: h.feitas_hoje.clone(), hoje, selecao: None, mostrar_quem: !minhas }
            }
            div { class: "grade",
                Negocios { id: "bloco-parados", titulo: t("hoje.parados"), explica: t("hoje.parados_explica"), bloco: h.negocios_parados.clone(), agendar: false }
                Negocios { id: "bloco-sem-tarefa", titulo: t("hoje.sem_tarefa"), explica: t("hoje.sem_tarefa_explica"), bloco: h.negocios_sem_tarefa.clone(), agendar: pode_marcar }
                Interessados { bloco: h.interessados_novos.clone(), hoje, agendar: pode_marcar }
            }
        }
        if selecionando() && !selecao.read().0.is_empty() {
            BarraDoLote { hoje, selecao, selecionando, aviso: aviso_lote }
        }
    }
}

#[component]
fn Numero(
    id: String,
    alvo: String,
    rotulo: String,
    valor: i64,
    papel: &'static str,
    icone: NomeIcone,
) -> Element {
    // o numero so' ganha a cor do papel quando ha' o que olhar; o ladrilho tem a cor sempre
    let tom = if valor > 0 {
        format!("t-{papel}")
    } else {
        String::new()
    };
    rsx! {
        button { class: "cartao numero-do-dia papel-{papel}", id: "{id}", onclick: move |_| crate::focar(&alvo),
            span { class: "ladrilho", Icone { nome: icone } }
            div {
                div { class: "legenda", "{rotulo}" }
                div { class: "numero {tom}", "{valor}" }
            }
        }
    }
}

#[component]
fn BlocoTarefas(
    id: String,
    titulo: String,
    bloco: Bloco<Tarefa>,
    hoje: Date,
    selecao: Option<Signal<Selecao>>,
    mostrar_quem: bool,
) -> Element {
    if bloco.total == 0 {
        return rsx! {};
    }
    let mais = e_mais(&bloco);
    rsx! {
        section { class: "bloco-dia", id: "{id}", tabindex: "-1",
            h3 { class: "nome-dia", "{titulo} " span { class: "legenda", "{bloco.total}" } }
            for tarefa in bloco.itens {
                LinhaTarefa { key: "{tarefa.id}-{tarefa.rev}", tarefa, hoje, selecao, mostrar_quem }
            }
            if let Some(m) = mais { p { class: "legenda mais-no-bloco", "{m}" } }
        }
    }
}

#[component]
fn Negocios(
    id: String,
    titulo: String,
    explica: String,
    bloco: Bloco<NegocioDoDia>,
    agendar: bool,
) -> Element {
    let folha = use_context::<Signal<FolhaTarefa>>();
    let rascunho = use_context::<Signal<RascunhoTarefa>>();
    let eu = use_eu();
    let mais = e_mais(&bloco);
    rsx! {
        div { class: "cartao", id: "{id}", tabindex: "-1",
            div { class: "secao", h2 { "{titulo}" } span { class: "legenda", "{bloco.total}" } }
            if bloco.total == 0 {
                p { class: "suave", "{explica}" }
            }
            for n in bloco.itens {
                div { class: "linha",
                    Link { class: "meio", to: Rota::Negocio { id: n.id },
                        div { b { "{n.titulo}" } " · {n.pessoa_nome}" }
                        div { class: "legenda",
                            if n.exemplo { crate::exemplos::SeloExemplo {} " " }
                            "{n.etapa_nome} · {dias_na_etapa(n.dias_na_etapa)} · {reais(n.valor_centavos)}" }
                    }
                    if agendar {
                        button {
                            class: "botao pequeno",
                            "data-agendar-negocio": "{n.id}",
                            onclick: move |_| {
                                let amanha = crate::hoje_no_fuso(eu.fuso_minutos) + time::Duration::days(1);
                                abrir_folha(folha, rascunho, RascunhoTarefa::para(
                                    Some((n.pessoa_id, n.pessoa_nome.clone())),
                                    Some((n.id, n.titulo.clone())),
                                    amanha,
                                ));
                            },
                            {t("hoje.agendar")}
                        }
                    }
                }
            }
            if let Some(m) = mais { p { class: "legenda", "{m}" } }
        }
    }
}

#[component]
fn Interessados(bloco: Bloco<PessoaDoDia>, hoje: Date, agendar: bool) -> Element {
    let folha = use_context::<Signal<FolhaTarefa>>();
    let rascunho = use_context::<Signal<RascunhoTarefa>>();
    let eu = use_eu();
    let mais = e_mais(&bloco);
    rsx! {
        div { class: "cartao", id: "bloco-novos", tabindex: "-1",
            div { class: "secao", h2 { {t("hoje.novos")} } span { class: "legenda", "{bloco.total}" } }
            if bloco.total == 0 {
                p { class: "suave", {t("hoje.novos_explica")} }
            }
            for p in bloco.itens {
                div { class: "linha",
                    Link { class: "meio", to: Rota::Ficha { id: p.id },
                        div { b { "{p.nome}" } if p.exemplo { " " crate::exemplos::SeloExemplo {} } }
                        div { class: "legenda", {crate::formato::nome_do_dia(crate::formato::dia_local(&p.criado_em, eu.fuso_minutos), hoje).to_lowercase()} }
                    }
                    if agendar {
                        button {
                            class: "botao pequeno",
                            "data-agendar-pessoa": "{p.id}",
                            onclick: move |_| abrir_folha(folha, rascunho, RascunhoTarefa::para(Some((p.id, p.nome.clone())), None, hoje)),
                            {t("hoje.agendar")}
                        }
                    }
                }
            }
            if let Some(m) = mais { p { class: "legenda", "{m}" } }
        }
    }
}

/// A barra de levar as tarefas marcadas: amanha, proxima segunda, em 7 dias ou o dia escolhido.
#[component]
fn BarraDoLote(
    hoje: Date,
    selecao: Signal<Selecao>,
    selecionando: Signal<bool>,
    aviso: Signal<Option<ErroApi>>,
) -> Element {
    let api = use_api();
    let mut recarga = use_context::<Signal<RecargaTarefas>>();
    let mut outro_dia = use_signal(String::new);
    let mut enviando = use_signal(|| false);
    let levar = move |dia: Date| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        aviso.set(None);
        let pedido = selecao.peek().lote(dia);
        match api
            .enviar::<Lote, _>(Metodo::Post, "/tarefas/reprogramar", &pedido)
            .await
        {
            Ok(_) => {
                selecao.set(Selecao::default());
                selecionando.set(false);
                recarga.write().0 += 1;
            }
            // revisao velha ou tarefa feita no meio: o lote nao mudou nada; desmarca e recarrega para a pessoa
            // ver como esta e marcar de novo (o aviso fica na lista, a barra some com a selecao)
            Err(e) => {
                if e.status == 409 {
                    selecao.set(Selecao::default());
                    recarga.write().0 += 1;
                }
                aviso.set(Some(e));
            }
        }
        enviando.set(false);
    };
    let n = selecao.read().0.len();
    let rotulo = if n == 1 {
        t("hoje.uma_marcada").to_string()
    } else {
        t("hoje.n_marcadas").replace("{n}", &n.to_string())
    };
    rsx! {
        div { class: "barra-lote", id: "barra-lote", role: "region", "aria-label": t("hoje.levar_para"),
            div { class: "secao",
                b { id: "quantas-marcadas", "{rotulo}" }
                span { class: "legenda", {t("hoje.levar_para")} }
            }
            div { class: "acoes",
                for (chave, d) in atalhos_de_adiar(hoje) {
                    button {
                        class: "botao pequeno",
                        "data-levar": chave,
                        disabled: enviando(),
                        onclick: move |_| levar(d),
                        {t(chave)}
                    }
                }
                input {
                    r#type: "date",
                    id: "levar-dia",
                    "aria-label": t("hoje.outro_dia"),
                    min: "{hoje}",
                    value: "{outro_dia}",
                    oninput: move |ev| outro_dia.set(ev.value()),
                }
                button {
                    class: "botao cheio pequeno",
                    id: "levar-outro-dia",
                    disabled: enviando() || ler_dia(&outro_dia()).is_none(),
                    onclick: move |_| {
                        let dia = ler_dia(&outro_dia.peek());
                        async move {
                            if let Some(d) = dia {
                                levar(d).await;
                            }
                        }
                    },
                    {t("hoje.levar")}
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use time::macros::date;

    #[test]
    fn passos_contam_o_que_o_banco_diz() {
        let p = |equipe, pessoas, negocios| Passos {
            equipe,
            pessoas,
            negocios,
            exemplos: 0,
        };
        assert_eq!(passos_feitos(&p(false, false, false)), 0);
        assert_eq!(passos_feitos(&p(true, false, true)), 2);
        assert_eq!(passos_feitos(&p(true, true, true)), 3);
    }

    #[test]
    fn data_por_extenso_e_saudacao_pela_hora() {
        assert_eq!(
            data_por_extenso(date!(2026 - 11 - 26)),
            "quinta-feira, 26 de novembro"
        );
        assert_eq!(
            data_por_extenso(date!(2026 - 11 - 29)),
            "domingo, 29 de novembro"
        );
        assert_eq!(saudacao(0), "Bom dia");
        assert_eq!(saudacao(11), "Bom dia");
        assert_eq!(saudacao(12), "Boa tarde");
        assert_eq!(saudacao(17), "Boa tarde");
        assert_eq!(saudacao(18), "Boa noite");
        assert_eq!(primeiro_nome("Marina Souza"), "Marina");
        assert_eq!(primeiro_nome(""), "");
    }

    #[test]
    fn a_escolha_minhas_ou_da_equipe_vale_so_para_quem_escolheu() {
        let s = SoMinhas(Some((1, false)));
        assert!(!s.para(1, true));
        assert!(s.para(2, true));
        assert!(!s.para(2, false));
        assert!(SoMinhas::default().para(1, true));
    }

    #[test]
    fn e_mais_so_quando_o_total_passa_dos_itens() {
        let b = Bloco {
            total: 52,
            itens: vec![1; 50],
        };
        assert_eq!(e_mais(&b).as_deref(), Some("e mais 2"));
        let b = Bloco {
            total: 3,
            itens: vec![1; 3],
        };
        assert_eq!(e_mais(&b), None);
    }
}
