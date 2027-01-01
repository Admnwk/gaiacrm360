// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A ficha 360: cabecalho, numeros da relacao, contatos, enderecos, etiquetas, vinculos, a linha do tempo e a nota.
//!
//! A ficha de cada pessoa e' um componente novo (chave = id): abrir outra ficha nunca mostra dado da anterior por
//! cima da nova enquanto ela carrega.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::atencao::Atencao;
use crm360_tipos::pessoa::{
    Estagio, Evento, Ficha as DadosFicha, GrupoEvento, NovaNota, Pagina, Resumo360, TipoContato,
    TipoPessoa, TipoRegistro,
};
use dioxus::prelude::*;
use serde_json::Value;

use crate::api::{use_api, ErroApi, Metodo};
use crate::atencao::{FaixaAtencao, Onde};
use crate::digitado::{use_digitado, Digitados};
use crate::entrar::Falha;
use crate::formato::{
    classe_da_categoria, classe_do_estagio, cor_do_estagio, data, data_do_dia, dias_sem_contato,
    hora, iniciais, nome_da_origem, nome_do_contato, nome_do_dia, nome_do_estagio, por_dia, reais,
    tom_dos_dias,
};
use crate::icones::{Icone, NomeIcone};
use crate::pessoas::Filtro;
use crate::textos::t;
use crate::{hoje_no_fuso, use_eu, Catalogo, Rota};

#[component]
pub(crate) fn Ficha(id: i64) -> Element {
    // a chave so' troca o componente dentro de uma lista; fora dela, ir de uma ficha para outra manteria a
    // consulta (e os eventos carregados) da ficha anterior sob o endereco da nova
    rsx! {
        for id in [id] {
            FichaDe { key: "{id}", id }
        }
    }
}

/// Os eventos que vieram depois dos que a ficha trouxe.
#[derive(Debug, Clone, Default, PartialEq)]
struct Antigos {
    /// Muda a cada recarga da ficha: pagina pedida antes da recarga nao entra depois dela.
    geracao: u32,
    itens: Vec<Evento>,
    /// `None` = ainda nao pediu mais; `Some(cursor)` = o cursor da ultima pagina pedida.
    proxima: Option<Option<i64>>,
}

/// O recorte da linha do tempo: um grupo (notas, mudancas...) e, dentro das notas, um meio.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Corte {
    grupo: Option<GrupoEvento>,
    registro: Option<TipoRegistro>,
}

/// O nome do meio do registro.
pub(crate) fn nome_do_registro(r: TipoRegistro) -> &'static str {
    match r {
        TipoRegistro::Nota => t("ficha.nota"),
        TipoRegistro::Ligacao => t("tarefa.tipo.ligacao"),
        TipoRegistro::Whatsapp => t("tarefa.tipo.whatsapp"),
        TipoRegistro::Email => t("tarefa.tipo.email"),
        TipoRegistro::Reuniao => t("tarefa.tipo.reuniao"),
        TipoRegistro::Visita => t("tarefa.tipo.visita"),
    }
}

/// O icone e a cor de categoria do meio: os mesmos do tipo de tarefa (a ligacao agendada e a feita se parecem).
pub(crate) fn aparencia_do_registro(r: TipoRegistro) -> (NomeIcone, &'static str) {
    use crm360_tipos::tarefa::TipoTarefa;
    let tarefa = match r {
        TipoRegistro::Nota => TipoTarefa::Outra,
        TipoRegistro::Ligacao => TipoTarefa::Ligacao,
        TipoRegistro::Whatsapp => TipoTarefa::Whatsapp,
        TipoRegistro::Email => TipoTarefa::Email,
        TipoRegistro::Reuniao => TipoTarefa::Reuniao,
        TipoRegistro::Visita => TipoTarefa::Visita,
    };
    crate::tarefa::aparencia_do_tipo(tarefa)
}

/// O meio de um evento `pessoa.nota` (sem `dados.tipo`, ou anonimizado: nota).
pub(crate) fn registro_do_evento(ev: &Evento) -> Option<TipoRegistro> {
    (ev.tipo == "pessoa.nota").then(|| {
        ev.dados["tipo"]
            .as_str()
            .and_then(TipoRegistro::do_codigo)
            .unwrap_or_default()
    })
}

/// O titulo e o detalhe de um evento para a linha do tempo.
pub(crate) fn descrever(ev: &Evento, catalogo: &Catalogo) -> (String, Option<String>) {
    let titulo = match registro_do_evento(ev) {
        Some(r) if r != TipoRegistro::Nota => nome_do_registro(r).to_string(),
        _ => catalogo.texto(&format!("evento.{}", ev.tipo)),
    };
    if ev.anonimizado {
        return (titulo, Some(t("ficha.anonimizado").into()));
    }
    let detalhe = match ev.tipo.as_str() {
        "pessoa.nota" => ev.dados["texto"].as_str().map(str::to_string),
        "pessoa.alterada" => ev.dados["campos"].as_array().map(|cs| {
            cs.iter()
                .filter_map(Value::as_str)
                .map(nome_do_campo)
                .collect::<Vec<_>>()
                .join(", ")
        }),
        "pessoa.estagio" => {
            let nome = |chave: &str| {
                ev.dados[chave]
                    .as_str()
                    .and_then(Estagio::do_codigo)
                    .map(nome_do_estagio)
                    .unwrap_or("?")
            };
            Some(
                t("ficha.de_para")
                    .replace("{de}", nome("de"))
                    .replace("{para}", nome("para")),
            )
        }
        "pessoa.cadastrada" => ev.dados["origem"].as_str().map(nome_da_origem),
        tipo if tipo.starts_with("negocio.") => detalhe_do_negocio(ev),
        tipo if tipo.starts_with("tarefa.") => detalhe_da_tarefa(ev),
        "entrada.aceita" | "entrada.juntada" => Some(detalhe_da_entrada(ev)),
        "pessoa.mesclada" => ev.dados["saiu_nome"].as_str().map(|n| {
            let campos: Vec<String> = ev.dados["campos"]
                .as_array()
                .map(|cs| {
                    cs.iter()
                        .filter_map(Value::as_str)
                        .map(nome_do_campo)
                        .collect()
                })
                .unwrap_or_default();
            if campos.is_empty() {
                n.to_string()
            } else {
                t("ficha.mesclada_campos")
                    .replace("{nome}", n)
                    .replace("{campos}", &campos.join(", "))
            }
        }),
        "consentimento.concedido" | "consentimento.revogado" => {
            crate::consentimento::detalhe_do_evento(&ev.dados)
        }
        tipo if tipo.starts_with("titular.pedido_") => {
            crate::titular::detalhe_do_evento(tipo, &ev.dados)
        }
        "anexo.adicionado" | "anexo.removido" => {
            let tipo = ev.dados["tipo"]
                .as_str()
                .and_then(crm360_tipos::anexo::TipoAnexo::do_codigo)
                .map(crate::anexos::nome_do_tipo);
            tipo.map(|t_| match ev.dados["bytes"].as_i64() {
                Some(b) => format!("{t_} · {}", crate::formato::tamanho(b)),
                None => t_.to_string(),
            })
        }
        "mensagem.aberta" => crate::whatsapp::detalhe_do_evento(&ev.dados),
        "pessoa.absorvida" => ev.dados["ficou_nome"]
            .as_str()
            .map(|n| t("ficha.absorvida_em").replace("{nome}", n)),
        _ => None,
    };
    let detalhe = detalhe.filter(|d| !d.is_empty());
    // o servidor tirou o texto livre (perfil que nao ve dado pessoal): diz que tem, sem mostrar
    let detalhe = match (ev.oculto, detalhe) {
        (true, Some(d)) => Some(format!("{d}\n{}", t("ficha.oculto"))),
        (true, None) => Some(t("ficha.oculto").into()),
        (false, d) => d,
    };
    (titulo, detalhe)
}

/// O detalhe de uma entrada aceita ou juntada: o canal, a campanha e, na linha de baixo, o que a pessoa escreveu.
fn detalhe_da_entrada(ev: &Evento) -> String {
    let d = &ev.dados;
    let texto = |chave: &str| d[chave].as_str().unwrap_or("").trim().to_string();
    let campanha = crate::entradas::campanha_texto(&crm360_tipos::entrada::Campanha {
        source: texto("utm_source"),
        medium: texto("utm_medium"),
        campaign: texto("utm_campaign"),
        ..Default::default()
    });
    let origem = texto("origem");
    let mut s = [
        (!origem.is_empty()).then(|| t("entradas.veio_por").replace("{o}", &origem)),
        campanha.map(|c| t("entradas.campanha").replace("{c}", &c)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let mensagem = texto("mensagem");
    if !mensagem.is_empty() {
        s = if s.is_empty() {
            mensagem
        } else {
            format!("{s}\n{mensagem}")
        };
    }
    s
}

/// O detalhe de um evento de tarefa: o que fazer e o que aconteceu (o dia, a mudanca de dia, o resultado).
fn detalhe_da_tarefa(ev: &Evento) -> Option<String> {
    let d = &ev.dados;
    let texto = |chave: &str| d[chave].as_str().unwrap_or("").to_string();
    let titulo = texto("titulo");
    let mais = match ev.tipo.as_str() {
        "tarefa.criada" => {
            let hora = texto("hora");
            let quando = data_do_dia(&texto("dia"));
            Some(if hora.is_empty() {
                quando
            } else {
                format!("{quando}, {}", crate::tarefa::hora_curta(&hora))
            })
        }
        "tarefa.reprogramada" => Some(
            t("ficha.de_para")
                .replace("{de}", &data_do_dia(&texto("de")))
                .replace("{para}", &data_do_dia(&texto("para"))),
        ),
        "tarefa.feita" | "tarefa.concluida" => {
            let r = texto("resultado");
            return Some(if r.is_empty() {
                titulo
            } else {
                format!("{titulo}\n{r}")
            });
        }
        "tarefa.alterada" => d["campos"].as_array().map(|cs| {
            cs.iter()
                .filter_map(Value::as_str)
                .map(nome_do_campo)
                .collect::<Vec<_>>()
                .join(", ")
        }),
        _ => None,
    };
    Some(
        [Some(titulo), mais]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
    )
}

/// O detalhe de um evento de negocio: o titulo e o que aconteceu com ele.
fn detalhe_do_negocio(ev: &Evento) -> Option<String> {
    let d = &ev.dados;
    let texto = |chave: &str| d[chave].as_str().unwrap_or("").to_string();
    let titulo = texto("titulo");
    let valor = d["valor_centavos"].as_i64().filter(|v| *v > 0).map(reais);
    let mais = match ev.tipo.as_str() {
        "negocio.aberto" => Some(
            [Some(texto("etapa")), valor]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
        ),
        "negocio.etapa" => {
            let mut s = t("ficha.de_para")
                .replace("{de}", &texto("de"))
                .replace("{para}", &texto("para"));
            if d.get("funil_para").is_some() {
                s.push_str(
                    &t("negocio.entre_funis")
                        .replace("{de}", &texto("funil_de"))
                        .replace("{para}", &texto("funil_para")),
                );
            }
            Some(s)
        }
        "negocio.ganho" => valor,
        "negocio.perdido" => {
            let mut s = t("negocio.motivo_e").replace("{motivo}", &texto("motivo"));
            let porque = texto("texto");
            if !porque.is_empty() {
                s = format!("{s}\n{porque}");
            }
            Some(s)
        }
        "negocio.reaberto" => Some(t("negocio.volta_para").replace("{etapa}", &texto("etapa"))),
        "negocio.alterado" => d["campos"].as_array().map(|cs| {
            cs.iter()
                .filter_map(Value::as_str)
                .map(nome_do_campo)
                .collect::<Vec<_>>()
                .join(", ")
        }),
        _ => None,
    };
    Some(
        [Some(titulo), mais]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
    )
}

/// O nome de um campo da ficha (o evento de alteracao guarda so' os nomes, nunca os valores).
fn nome_do_campo(campo: &str) -> String {
    if let Some(n) = crate::extras::nome_no_evento(campo) {
        return n;
    }
    let chave = format!("campo.{campo}");
    let nome = t(&chave);
    if nome == chave {
        campo.into()
    } else {
        nome.into()
    }
}

#[component]
fn FichaDe(id: i64) -> Element {
    let api = use_api();
    let recarga_tarefas = use_context::<Signal<crate::tarefa::RecargaTarefas>>();
    // tarefa gravada muda a ficha (proxima tarefa, dias sem contato, linha do tempo)
    let mut ficha = use_resource(move || async move {
        let _ = recarga_tarefas();
        api.ler::<DadosFicha>(&format!("/pessoas/{id}")).await
    });
    // a faixa muda com a tarefa e com o negocio gravados (concluir, mover, ganhar), e com a ficha
    let recarga_negocios = use_context::<Signal<crate::negocio::RecargaNegocios>>();
    let mut atencao = use_resource(move || async move {
        let _ = recarga_tarefas();
        let _ = recarga_negocios();
        api.ler::<Atencao>(&format!("/pessoas/{id}/atencao"))
            .await
            .map_err(|e| api.faltou(e))
    });
    let mut antigos = use_signal(Antigos::default);
    // a aba da linha do tempo sobrevive a recarga da ficha (anotar nao volta para "Tudo")
    let corte = use_signal(Corte::default);

    let recarregar = move |_: ()| {
        let geracao = antigos.peek().geracao.wrapping_add(1);
        antigos.set(Antigos {
            geracao,
            ..Default::default()
        });
        ficha.restart();
        atencao.restart();
    };

    let estado = ficha.read().clone();
    match estado {
        None => {
            rsx! { div { class: "cartao suave", style: "margin-top:8px", {t("geral.carregando")} } }
        }
        Some(Err(e)) if e.status == 404 => rsx! {
            div { class: "cartao estreito", style: "margin-top:24px", id: "ficha-nao-existe",
                h2 { {t("ficha.nao_existe")} }
                Link { class: "botao cheio", to: Rota::Pessoas {}, {t("casca.pessoas")} }
            }
        },
        Some(Err(e)) => rsx! {
            div { class: "cartao", style: "margin-top:8px",
                Falha { erro: e }
                button { class: "botao", onclick: move |_| ficha.restart(), {t("geral.tentar_de_novo")} }
            }
        },
        Some(Ok(f)) => {
            let atencao = match &*atencao.read() {
                Some(Ok(a)) => a.clone(),
                _ => Atencao::default(),
            };
            rsx! {
                Conteudo { f, atencao, antigos, corte, recarregar }
            }
        }
    }
}

#[component]
fn Conteudo(
    f: DadosFicha,
    atencao: Atencao,
    antigos: Signal<Antigos>,
    corte: Signal<Corte>,
    recarregar: Callback<()>,
) -> Element {
    let eu = use_eu();
    let navegador = use_navigator();
    let mut filtro = use_context::<Signal<Filtro>>();
    let p = &f.pessoa;
    let id = p.id;
    let pode_anotar = eu.perfil.pode(Permissao::PessoaEscrever);
    let pode_excluir = eu.perfil.pode(Permissao::PessoaExcluir);
    let folha_tarefa = use_context::<Signal<crate::tarefa::FolhaTarefa>>();
    let rascunho_tarefa = use_context::<Signal<crate::tarefa::RascunhoTarefa>>();
    let nome_para_tarefa = p.nome.clone();
    let digitados = use_context::<Signal<Digitados>>();
    // a mensagem que ficou digitada abre a conversa de novo
    let mut sem_email = use_signal(|| false);
    let mut conversa = use_signal(|| digitados.peek().tem(&format!("whatsapp-{id}-")));
    // a conversa leva o numero e o nome: so' para quem escreve na ficha e ve dado pessoal, e com telefone na ficha
    let pode_whatsapp = pode_anotar
        && eu.perfil.pode(Permissao::DadoPessoalVer)
        && !f.mascarado
        && f.contatos.iter().any(|c| c.tipo.e_telefone());

    let mut subtitulo: Vec<String> = Vec::new();
    if !p.fantasia.is_empty() {
        subtitulo.push(p.fantasia.clone());
    } else if p.tipo == TipoPessoa::Juridica {
        subtitulo.push(t("pessoas.empresa").into());
    }
    if !f.responsavel_nome.is_empty() {
        subtitulo.push(t("ficha.responsavel").replace("{nome}", &f.responsavel_nome));
    }
    let subtitulo = subtitulo.join(" · ");

    // ligar e escrever so' com o valor de verdade (o mascarado nao serve para discar)
    let telefone = f
        .contatos
        .iter()
        .find(|c| c.tipo.e_telefone() && !f.mascarado)
        .map(|c| {
            c.valor
                .chars()
                .filter(|x| x.is_ascii_digit() || *x == '+')
                .collect::<String>()
        });
    let email = f
        .contatos
        .iter()
        .find(|c| c.tipo == TipoContato::Email && !f.mascarado)
        .map(|c| c.valor.clone());

    rsx! {
        div { class: "cartao com-faixa {cor_do_estagio(p.estagio)}", style: "margin-top:8px", id: "cabecalho",
            div { class: "faixa", "aria-hidden": "true" }
            div { class: "miolo-ficha",
            div { class: "cabecalho-ficha",
                div { class: "avatar g {classe_da_categoria(id)}", "aria-hidden": "true", {iniciais(&p.nome)} }
                div { class: "meio",
                    h1 { class: "nome-ficha", id: "nome", "{p.nome}" }
                    if !subtitulo.is_empty() {
                        div { class: "suave", "{subtitulo}" }
                    }
                    div { class: "pilulas",
                        if p.exemplo { crate::exemplos::SeloExemplo {} }
                        span { class: "pilula estagio {classe_do_estagio(p.estagio)} {cor_do_estagio(p.estagio)}", id: "estagio", {nome_do_estagio(p.estagio)} }
                        if !p.origem.is_empty() {
                            span { class: "pilula p-ina", {nome_da_origem(&p.origem)} }
                        }
                        // a etiqueta leva a lista filtrada por ela
                        for tag in f.tags.iter().cloned() {
                            button {
                                class: "pilula p-tag",
                                title: t("ficha.ver_etiqueta"),
                                onclick: move |_| {
                                    filtro.set(Filtro { tag: Some(tag.clone()), ..Default::default() });
                                    navegador.push(Rota::Pessoas {});
                                },
                                "{tag}"
                            }
                        }
                    }
                }
            }
            div { class: "acoes", style: "margin-top:16px",
                if pode_anotar {
                    button {
                        class: "botao cheio",
                        id: "ir-para-nota",
                        onclick: move |_| crate::focar("texto-nota"),
                        Icone { nome: NomeIcone::Nota }
                        {t("ficha.anotar")}
                    }
                    Link { class: "botao", id: "editar", to: Rota::Editar { id }, {t("ficha.editar")} }
                }
                if eu.perfil.pode(Permissao::TarefaEscrever) {
                    button {
                        class: "botao",
                        id: "agendar-ficha",
                        onclick: move |_| crate::tarefa::abrir_folha(
                            folha_tarefa,
                            rascunho_tarefa,
                            crate::tarefa::RascunhoTarefa::para(Some((id, nome_para_tarefa.clone())), None, crate::hoje_no_fuso(eu.fuso_minutos)),
                        ),
                        Icone { nome: NomeIcone::Hoje }
                        {t("ficha.tarefa")}
                    }
                }
                if pode_whatsapp {
                    button {
                        class: if conversa() { "botao ativo" } else { "botao" },
                        id: "whatsapp",
                        "aria-expanded": if conversa() { "true" } else { "false" },
                        onclick: move |_| conversa.toggle(),
                        Icone { nome: NomeIcone::Whatsapp }
                        {t("ficha.whatsapp")}
                    }
                }
                if let Some(fone) = telefone {
                    if crate::plataforma::DISCA {
                        // a WebView do aplicativo nao entrega o `tel:` ao sistema: o discador vem pelo aparelho
                        button {
                            class: "botao",
                            id: "ligar",
                            onclick: { let fone = fone.clone(); move |_| { crate::plataforma::discar(&fone); } },
                            Icone { nome: NomeIcone::Ligacao }
                            {t("ficha.ligar")}
                        }
                    } else {
                        a { class: "botao", id: "ligar", href: "tel:{fone}", Icone { nome: NomeIcone::Ligacao } {t("ficha.ligar")} }
                    }
                }
                if let Some(m) = email {
                    if crate::plataforma::PELO_APARELHO {
                        button {
                            class: "botao",
                            id: "escrever",
                            onclick: { let m = m.clone(); move |_| crate::plataforma::escrever(&m, move |ok| sem_email.set(!ok)) },
                            Icone { nome: NomeIcone::Email }
                            {t("ficha.escrever")}
                        }
                        if sem_email() {
                            small { class: "erro-campo", id: "sem-email", role: "status", {t("app.sem_email")} }
                        }
                    } else {
                        a { class: "botao", id: "escrever", href: "mailto:{m}", Icone { nome: NomeIcone::Email } {t("ficha.escrever")} }
                    }
                }
                if eu.perfil.pode(Permissao::PessoaMesclar) {
                    Link { class: "botao", id: "mesclar", to: Rota::Mesclar { id }, {t("ficha.mesclar")} }
                }
                if eu.perfil.pode(Permissao::TrilhaLer) {
                    Link { class: "botao", id: "quem-viu", to: Rota::TrilhaDaFicha { id }, {t("ficha.quem_viu")} }
                }
            }
            }
        }

        FaixaAtencao { atencao, onde: Onde::Ficha }

        if conversa() {
            div { style: "margin-top:12px",
                crate::whatsapp::Conversa { pessoa_id: id, recarregar, fechar: move |_| conversa.set(false) }
            }
        }

        div { class: "grade g3", style: "margin-top:12px",
            div { class: "cartao", id: "sem-contato",
                div { class: "legenda", {t("ficha.sem_contato_ha")} }
                div { class: "numero {tom_dos_dias(f.resumo.dias_sem_contato)}", {dias_sem_contato(f.resumo.dias_sem_contato)} }
            }
            crate::tarefa::ProximaTarefa { proxima: f.resumo.proxima_tarefa.clone(), pessoa: (id, p.nome.clone()) }
            div { class: "cartao",
                div { class: "legenda", {t("ficha.cadastrada_em")} }
                div { class: "rotulo", style: "margin-top:6px", {data(&p.criado_em, eu.fuso_minutos)} }
            }
        }

        div { class: "grade g2", style: "margin-top:12px",
            div { class: "grade",
                crate::tarefa::ListaTarefas {
                    id: "tarefas-da-pessoa",
                    caminho: format!("/pessoas/{id}/tarefas"),
                    pessoa: Some((id, p.nome.clone())),
                    negocio: None,
                }
                crate::negocio::NegociosDaPessoa { pessoa_id: id, pessoa_nome: p.nome.clone() }
                Dados { f: f.clone() }
                crate::extras::CamposDaFicha { campos: f.campos.clone(), pessoa_id: id }
                crate::anexos::AnexosDaFicha { pessoa_id: id, recarregar }
                crate::consentimento::CartaoDaFicha { pessoa_id: id, recarregar }
                crate::titular::CartaoDaFicha { pessoa_id: id, recarregar }
                crate::mesclar::MesclasDaFicha { id, recarregar }
            }
            div { class: "cartao", id: "linha-do-tempo",
                div { class: "secao", style: "margin-bottom:14px", h2 { {t("ficha.linha_do_tempo")} } }
                if pode_anotar {
                    Nota { id, recarregar }
                }
                Abas { resumo: f.resumo.clone(), corte }
                match corte() {
                    Corte { grupo: None, registro: None } => rsx! {
                        LinhaDoTempo { id, primeiros: f.eventos.clone(), proxima: f.eventos_proxima, antigos }
                    },
                    // o total na chave: a nota nova remonta o recorte e ele pede a primeira pagina de novo
                    c => rsx! {
                        for c in [c] {
                            Recorte { key: "{c:?}-{f.resumo.eventos}", id, corte: c }
                        }
                    },
                }
            }
        }

        if pode_excluir {
            Excluir { id, nome: p.nome.clone(), rev: p.rev }
        }
    }
}

#[component]
fn Dados(f: DadosFicha) -> Element {
    let p = &f.pessoa;
    let documento = if p.tipo == TipoPessoa::Juridica {
        t("ficha.cnpj")
    } else {
        t("ficha.cpf")
    };
    let nascimento = if p.tipo == TipoPessoa::Juridica {
        t("ficha.fundacao")
    } else {
        t("ficha.nascimento")
    };
    rsx! {
        div { class: "cartao", id: "contatos",
            h2 { {t("ficha.contatos")} }
            if f.mascarado {
                p { class: "legenda", id: "mascarado", {t("ficha.mascarado")} }
            }
            if f.contatos.is_empty() {
                p { class: "suave", {t("ficha.sem_contatos")} }
            }
            for c in f.contatos.iter() {
                div { class: "item",
                    span { class: "legenda", {nome_do_contato(c.tipo)} }
                    span { "{c.valor}" }
                    if !c.rotulo.is_empty() { span { class: "legenda", "{c.rotulo}" } }
                }
            }
            if !p.documento.is_empty() {
                div { class: "item",
                    span { class: "legenda", {documento} }
                    span { "{p.documento}" }
                }
            }
            if !p.nascimento.is_empty() {
                div { class: "item",
                    span { class: "legenda", {nascimento} }
                    span { "{p.nascimento}" }
                }
            }
        }
        if !f.enderecos.is_empty() {
            div { class: "cartao", id: "enderecos",
                h2 { {t("ficha.enderecos")} }
                for e in f.enderecos.iter() {
                    div { class: "item",
                        if !e.rotulo.is_empty() { span { class: "legenda", "{e.rotulo}" } }
                        span { {linha_do_endereco(e)} }
                    }
                }
            }
        }
        if !f.vinculos.is_empty() {
            div { class: "cartao", id: "vinculos",
                h2 {
                    if p.tipo == TipoPessoa::Juridica { {t("ficha.pessoas_da_empresa")} } else { {t("ficha.empresas")} }
                }
                for v in f.vinculos.iter() {
                    Link { class: "item", to: Rota::Ficha { id: v.outra_id },
                        span { "{v.outra_nome}" }
                        if !v.cargo.is_empty() { span { class: "legenda", "{v.cargo}" } }
                    }
                }
            }
        }
        if !p.observacao.is_empty() {
            div { class: "cartao",
                h2 { {t("ficha.observacao")} }
                p { class: "texto-livre", "{p.observacao}" }
            }
        }
    }
}

/// O endereco numa linha: `Rua X, 10 - apto 2 - Centro - Uberlandia/MG - 38400-000`, sem os pedacos vazios.
pub(crate) fn linha_do_endereco(e: &crm360_tipos::pessoa::Endereco) -> String {
    let rua = match (e.logradouro.is_empty(), e.numero.is_empty()) {
        (false, false) => format!("{}, {}", e.logradouro, e.numero),
        (false, true) => e.logradouro.clone(),
        _ => String::new(),
    };
    let cidade = match (e.cidade.is_empty(), e.uf.is_empty()) {
        (false, false) => format!("{}/{}", e.cidade, e.uf),
        (false, true) => e.cidade.clone(),
        (true, false) => e.uf.clone(),
        _ => String::new(),
    };
    // o servidor grava o CEP so' com digitos; 8 digitos aparecem como 38400-000
    let cep = if e.cep.len() == 8 && e.cep.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}", &e.cep[..5], &e.cep[5..])
    } else {
        e.cep.clone()
    };
    [rua, e.complemento.clone(), e.bairro.clone(), cidade, cep]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" - ")
}

/// O que ficou na caixa e a nota gravada nao levou.
fn o_que_falta_gravar(agora: &str, gravado: &str) -> String {
    agora
        .strip_prefix(gravado)
        .map_or(agora, str::trim_start)
        .to_string()
}

#[component]
fn Nota(id: i64, recarregar: Callback<()>) -> Element {
    let api = use_api();
    // sessao vencida ou outra tela: a nota continua na caixa quando a pessoa volta
    let mut texto = use_digitado(format!("nota-{id}-texto"), String::new);
    let digitados = use_context::<Signal<Digitados>>();
    // o meio fica escolhido depois de gravar: quem registra uma ligacao costuma registrar outra
    let guardado = use_digitado(format!("nota-{id}-meio"), TipoRegistro::default);
    let mut meio = use_signal(|| *guardado.peek());
    use_effect(move || {
        // o meio so' se guarda com texto na caixa: sozinho, nao ha' o que perder
        let agora = if texto.read().trim().is_empty() {
            TipoRegistro::default()
        } else {
            meio()
        };
        if *guardado.peek() != agora {
            let mut guardado = guardado;
            guardado.set(agora);
        }
    });
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);

    // a pessoa mexeu na caixa enquanto gravava: diz que a anterior ja' foi, para nao gravar as duas
    let mut sobrou = use_signal(|| false);
    let anotar = move || async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        sobrou.set(false);
        let nota = NovaNota {
            texto: texto(),
            tipo: meio(),
            // `criar` poe a chave
            chave_pedido: String::new(),
        };
        let enviado = nota.texto.clone();
        let gravou = move |_: &Value| {
            // a tela pode ja' ter saido: na volta, a caixa so' traz o que a nota gravada nao levou
            let mut digitados = digitados;
            let mut d = digitados.write();
            d.mudar_texto(&format!("nota-{id}-texto"), |agora| {
                o_que_falta_gravar(agora, &enviado)
            });
            // sem texto, o meio sozinho nao e' algo por salvar
            if !d.tem(&format!("nota-{id}-texto")) {
                d.esquecer(&format!("nota-{id}-"));
            }
        };
        match api
            .criar_e::<Value, _>(&format!("/pessoas/{id}/notas"), &nota, gravou)
            .await
        {
            Ok(_) => {
                // o texto so' sai da caixa depois de gravado: falhou, continua la' para tentar de novo; e so' sai o
                // que foi gravado, nao o que a pessoa digitou enquanto isso
                let resto = o_que_falta_gravar(&texto.peek(), &nota.texto);
                sobrou.set(!resto.is_empty());
                texto.set(resto);
                recarregar.call(());
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };

    let e = erro();
    let erro_texto = e
        .as_ref()
        .and_then(|e| e.do_campo("texto"))
        .map(str::to_string);
    let geral = e.and_then(|e| e.sem_caixa(&["texto"]));
    rsx! {
        form {
            class: "nota",
            id: "nota",
            onsubmit: move |ev: FormEvent| async move {
                ev.prevent_default();
                anotar().await;
            },
            div { class: "chips seletor-meio", role: "radiogroup", id: "meio", "aria-label": t("ficha.meio"),
                for m in TipoRegistro::TODOS {
                    {
                        let (icone, cor) = aparencia_do_registro(m);
                        let marcado = meio() == m;
                        rsx! {
                            button {
                                r#type: "button",
                                class: if marcado { "chip meio ativo {cor}" } else { "chip meio {cor}" },
                                role: "radio",
                                "data-meio": m.codigo(),
                                "aria-checked": if marcado { "true" } else { "false" },
                                onclick: move |_| meio.set(m),
                                Icone { nome: icone }
                                {nome_do_registro(m)}
                            }
                        }
                    }
                }
            }
            label { class: "campo",
                span { class: "so-leitor", {t("ficha.nota")} }
                textarea {
                    id: "texto-nota",
                    rows: "3",
                    placeholder: t("ficha.nota_dica"),
                    value: "{texto}",
                    oninput: move |e| texto.set(e.value()),
                    onkeydown: move |e: KeyboardEvent| async move {
                        if e.key() == Key::Enter && e.modifiers().contains(Modifiers::CONTROL) {
                            e.prevent_default();
                            anotar().await;
                        }
                    },
                }
                if let Some(m) = erro_texto { small { class: "erro-campo", id: "erro-nota", "{m}" } }
            }
            if sobrou() { div { class: "aviso", id: "nota-sobrou", role: "status", {t("ficha.nota_sobrou")} } }
            if let Some(e) = geral {
                Falha { erro: e }
            }
            div { class: "acoes fim",
                span { class: "legenda", {t("ficha.nota_atalho")} }
                button {
                    class: "botao cheio",
                    id: "anotar",
                    r#type: "submit",
                    disabled: enviando(),
                    if meio() == TipoRegistro::Nota { {t("ficha.anotar")} } else { {t("ficha.registrar")} }
                }
            }
        }
    }
}

#[component]
fn LinhaDoTempo(
    id: i64,
    primeiros: Vec<Evento>,
    proxima: Option<i64>,
    antigos: Signal<Antigos>,
) -> Element {
    let api = use_api();
    let eu = use_eu();
    let catalogo = use_context::<Signal<Catalogo>>();
    let mut carregando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);

    let a = antigos();
    let cursor = match a.proxima {
        Some(c) => c,
        None => proxima,
    };
    let todos: Vec<Evento> = primeiros.into_iter().chain(a.itens).collect();

    let mais = move |c: i64| async move {
        if carregando() {
            return;
        }
        carregando.set(true);
        erro.set(None);
        let geracao = antigos.peek().geracao;
        match api
            .ler::<Pagina<Evento>>(&format!("/pessoas/{id}/eventos?antes_de={c}&limite=30"))
            .await
        {
            Ok(p) => {
                let mut w = antigos.write();
                // a pagina so' entra se a ficha nao foi recarregada enquanto ela vinha
                if w.geracao == geracao {
                    w.itens.extend(p.itens);
                    w.proxima = Some(p.proxima);
                }
            }
            Err(e) => erro.set(Some(e)),
        }
        carregando.set(false);
    };

    rsx! {
        PorDia { eventos: todos, fuso: eu.fuso_minutos, catalogo: catalogo() }
        if let Some(c) = cursor {
            div { class: "acoes centro-h",
                button {
                    class: "botao",
                    id: "mais-antigos",
                    disabled: carregando(),
                    onclick: move |_| mais(c),
                    {t("ficha.mais_antigos")}
                }
            }
        }
        if let Some(e) = erro() {
            Falha { erro: e }
        }
    }
}

/// As abas da linha do tempo, com quantos eventos cada uma tem.
#[component]
fn Abas(resumo: Resumo360, corte: Signal<Corte>) -> Element {
    let abas = [
        (None, t("ficha.aba_tudo"), resumo.eventos),
        (Some(GrupoEvento::Notas), t("ficha.aba_notas"), resumo.notas),
        (
            Some(GrupoEvento::Mudancas),
            t("ficha.aba_mudancas"),
            resumo.mudancas,
        ),
        (
            Some(GrupoEvento::Negocios),
            t("ficha.aba_negocios"),
            resumo.negocios,
        ),
        (
            Some(GrupoEvento::Tarefas),
            t("ficha.aba_tarefas"),
            resumo.tarefas,
        ),
    ];
    let atual = corte();
    // o filtro por meio so' aparece quando ha' mais de um meio para separar
    let meios = if resumo.registros.len() > 1 {
        resumo.registros.clone()
    } else {
        Vec::new()
    };
    rsx! {
        div { class: "chips abas", role: "tablist", id: "abas",
            for (g, nome, n) in abas {
                button {
                    class: if atual == (Corte { grupo: g, registro: None }) { "chip ativo" } else { "chip" },
                    role: "tab",
                    "aria-selected": if atual == (Corte { grupo: g, registro: None }) { "true" } else { "false" },
                    onclick: move |_| corte.set(Corte { grupo: g, registro: None }),
                    "{nome} ({n})"
                }
            }
        }
        if !meios.is_empty() {
            div { class: "chips meios", role: "tablist", id: "meios", "aria-label": t("ficha.por_meio"),
                for m in meios {
                    {
                        let (icone, cor) = aparencia_do_registro(m.tipo);
                        let este = Corte { grupo: Some(GrupoEvento::Notas), registro: Some(m.tipo) };
                        let nome = nome_do_registro(m.tipo);
                        rsx! {
                            button {
                                class: if atual == este { "chip meio ativo {cor}" } else { "chip meio {cor}" },
                                role: "tab",
                                "data-meio": m.tipo.codigo(),
                                "aria-selected": if atual == este { "true" } else { "false" },
                                onclick: move |_| corte.set(este),
                                Icone { nome: icone }
                                "{nome} ({m.quantos})"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Um recorte da linha do tempo (so' notas, so' mudancas), com a sua propria paginacao. Trocar de aba monta um
/// recorte novo: pagina pedida numa aba nunca entra em outra.
#[component]
fn Recorte(id: i64, corte: Corte) -> Element {
    let filtro = filtro_do_corte(corte);
    rsx! {
        Historia { caminho: format!("/pessoas/{id}/eventos?{filtro}") }
    }
}

/// Os eventos de `caminho` (ja' com o `?`), por dia, com "mais antigos". Quem usa troca a chave para reler.
#[component]
pub(crate) fn Historia(caminho: String) -> Element {
    let api = use_api();
    let eu = use_eu();
    let catalogo = use_context::<Signal<Catalogo>>();
    // em sinal: a String nao deixaria o `mais` ser Copy
    let caminho = use_signal(|| caminho);
    let primeira = use_resource(move || async move {
        api.ler::<Pagina<Evento>>(&format!("{caminho}limite=20"))
            .await
    });
    let mut seguintes = use_signal(|| (Vec::<Evento>::new(), None::<Option<i64>>));
    let mut carregando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);

    let mais = move |c: i64| async move {
        if carregando() {
            return;
        }
        carregando.set(true);
        erro.set(None);
        match api
            .ler::<Pagina<Evento>>(&format!("{caminho}antes_de={c}&limite=30"))
            .await
        {
            Ok(p) => {
                let mut w = seguintes.write();
                w.0.extend(p.itens);
                w.1 = Some(p.proxima);
            }
            Err(e) => erro.set(Some(e)),
        }
        carregando.set(false);
    };

    let estado = primeira.read().clone();
    match estado {
        None => rsx! { p { class: "suave", {t("geral.carregando")} } },
        Some(Err(e)) => rsx! { Falha { erro: e } },
        Some(Ok(p)) => {
            let (resto, cursor_seguinte) = seguintes();
            let cursor = cursor_seguinte.unwrap_or(p.proxima);
            let todos: Vec<Evento> = p.itens.into_iter().chain(resto).collect();
            rsx! {
                if todos.is_empty() {
                    p { class: "suave", id: "recorte-vazio", {t("ficha.recorte_vazio")} }
                }
                PorDia { eventos: todos, fuso: eu.fuso_minutos, catalogo: catalogo() }
                if let Some(c) = cursor {
                    div { class: "acoes centro-h",
                        button { class: "botao", id: "mais-antigos", disabled: carregando(),
                            onclick: move |_| mais(c), {t("ficha.mais_antigos")} }
                    }
                }
                if let Some(e) = erro() {
                    Falha { erro: e }
                }
            }
        }
    }
}

/// O pedaco da URL do recorte (`grupo=notas&registro=ligacao&`); vazio = tudo.
fn filtro_do_corte(c: Corte) -> String {
    let mut s = String::new();
    if let Some(g) = c.grupo {
        let codigo = match g {
            GrupoEvento::Notas => "notas",
            GrupoEvento::Mudancas => "mudancas",
            GrupoEvento::Negocios => "negocios",
            GrupoEvento::Tarefas => "tarefas",
        };
        s.push_str(&format!("grupo={codigo}&"));
    }
    if let Some(r) = c.registro {
        s.push_str(&format!("registro={}&", r.codigo()));
    }
    s
}

/// Os eventos em dias: `Hoje`, `Ontem`, `24 de novembro`; em cada evento, so' a hora.
#[component]
pub(crate) fn PorDia(eventos: Vec<Evento>, fuso: i32, catalogo: Catalogo) -> Element {
    let hoje = hoje_no_fuso(fuso);
    let dias = por_dia(eventos, |e| e.em.as_str(), fuso);
    rsx! {
        div { id: "eventos",
            for (dia, evs) in dias {
                div { class: "dia", key: "{evs[0].id}",
                    h3 { class: "nome-dia", {nome_do_dia(dia, hoje)} }
                    div { class: "tempo",
                        for ev in evs {
                            Acontecimento { key: "{ev.id}", ev, fuso, catalogo: catalogo.clone() }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Acontecimento(ev: Evento, fuso: i32, catalogo: Catalogo) -> Element {
    let (titulo, detalhe) = descrever(&ev, &catalogo);
    let meio = registro_do_evento(&ev).map(aparencia_do_registro);
    let classe = if meio.is_some() {
        "evento nota com-ladrilho"
    } else {
        "evento"
    };
    let mut rodape = hora(&ev.em, fuso);
    if !ev.autor.is_empty() {
        rodape = format!("{rodape} · {}", ev.autor);
    }
    rsx! {
        div { class: "{classe}",
            if let Some((icone, cor)) = meio {
                span { class: "tipo-ladrilho {cor}", "aria-hidden": "true", Icone { nome: icone } }
            }
            div { b { "{titulo}" } }
            if let Some(d) = detalhe {
                div { class: "suave texto-livre", "{d}" }
            }
            div { class: "legenda", "{rodape}" }
        }
    }
}

#[component]
fn Excluir(id: i64, nome: String, rev: i64) -> Element {
    let api = use_api();
    let navegador = use_navigator();
    let mut confirmando = use_signal(|| false);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);

    let excluir = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .fazer::<()>(Metodo::Delete, &format!("/pessoas/{id}?rev={rev}"), None)
            .await
        {
            Ok(()) => {
                navegador.push(Rota::Pessoas {});
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };

    rsx! {
        div { class: "perigo-zona",
            if confirmando() {
                div { class: "cartao", id: "confirmar-exclusao",
                    p { {t("ficha.excluir_pergunta").replace("{nome}", &nome)} }
                    p { class: "legenda", {t("ficha.excluir_explica")} }
                    if let Some(e) = erro() {
                        Falha { erro: e }
                    }
                    div { class: "acoes fim",
                        button { class: "botao", onclick: move |_| confirmando.set(false), {t("geral.cancelar")} }
                        button {
                            class: "botao perigo",
                            id: "confirmar-excluir",
                            disabled: enviando(),
                            onclick: excluir,
                            {t("ficha.excluir")}
                        }
                    }
                }
            } else {
                button { class: "botao contorno", id: "excluir", onclick: move |_| confirmando.set(true), {t("ficha.excluir")} }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn evento(tipo: &str, dados: Value) -> Evento {
        Evento {
            id: 1,
            em: "2026-11-24T19:12:00Z".into(),
            tipo: tipo.into(),
            pessoa_id: Some(1),
            usuario_id: None,
            autor: String::new(),
            dados,
            origem: "humano".into(),
            anonimizado: false,
            oculto: false,
        }
    }

    fn catalogo() -> Catalogo {
        Catalogo(
            [
                ("evento.pessoa.nota", "Nota"),
                ("evento.pessoa.alterada", "Ficha alterada"),
                ("evento.pessoa.estagio", "Mudou de estagio"),
                ("evento.pessoa.cadastrada", "Cadastro"),
            ]
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect(),
        )
    }

    #[test]
    fn a_nota_gravada_so_tira_da_caixa_o_que_levou() {
        assert_eq!(o_que_falta_gravar("Ligou", "Ligou"), "");
        assert_eq!(o_que_falta_gravar("Ligou\nPediu", "Ligou"), "Pediu");
        assert_eq!(o_que_falta_gravar("Outra", "Ligou"), "Outra");
    }

    #[test]
    fn o_registro_mostra_o_meio_no_titulo_e_a_nota_segue_nota() {
        let (t1, d) = descrever(
            &evento(
                "pessoa.nota",
                json!({"texto": "Confirmou", "tipo": "ligacao"}),
            ),
            &catalogo(),
        );
        assert_eq!(t1, "Ligação");
        assert_eq!(d.as_deref(), Some("Confirmou"));
        // meio desconhecido (versao futura) e anonimizado: nota
        let (t2, _) = descrever(
            &evento("pessoa.nota", json!({"tipo": "telegrama"})),
            &catalogo(),
        );
        assert_eq!(t2, "Nota");
        let mut anon = evento("pessoa.nota", json!({}));
        anon.anonimizado = true;
        assert_eq!(registro_do_evento(&anon), Some(TipoRegistro::Nota));
        assert_eq!(
            registro_do_evento(&evento("pessoa.cadastrada", json!({"tipo": "ligacao"}))),
            None
        );
        assert_eq!(
            registro_do_evento(&evento("pessoa.nota", json!({"tipo": "visita"}))),
            Some(TipoRegistro::Visita)
        );
    }

    #[test]
    fn cada_meio_tem_nome_icone_e_cor_proprios() {
        let nomes: std::collections::BTreeSet<&str> = TipoRegistro::TODOS
            .into_iter()
            .map(nome_do_registro)
            .collect();
        let icones: std::collections::BTreeSet<String> = TipoRegistro::TODOS
            .into_iter()
            .map(|r| format!("{:?}", aparencia_do_registro(r).0))
            .collect();
        let cores: std::collections::BTreeSet<&str> = TipoRegistro::TODOS
            .into_iter()
            .map(|r| aparencia_do_registro(r).1)
            .collect();
        assert_eq!(nomes.len(), TipoRegistro::TODOS.len());
        assert_eq!(icones.len(), TipoRegistro::TODOS.len());
        assert_eq!(
            cores.len(),
            TipoRegistro::TODOS.len(),
            "a nota e' a neutra, cada meio a sua cor"
        );
    }

    #[test]
    fn o_recorte_vira_a_consulta_da_url() {
        assert_eq!(filtro_do_corte(Corte::default()), "");
        assert_eq!(
            filtro_do_corte(Corte {
                grupo: Some(GrupoEvento::Mudancas),
                registro: None
            }),
            "grupo=mudancas&"
        );
        assert_eq!(
            filtro_do_corte(Corte {
                grupo: Some(GrupoEvento::Notas),
                registro: Some(TipoRegistro::Whatsapp)
            }),
            "grupo=notas&registro=whatsapp&"
        );
    }

    #[test]
    fn a_nota_mostra_o_texto() {
        let (t, d) = descrever(
            &evento("pessoa.nota", json!({"texto": "Ligou"})),
            &catalogo(),
        );
        assert_eq!(t, "Nota");
        assert_eq!(d.as_deref(), Some("Ligou"));
    }

    #[test]
    fn texto_oculto_pelo_servidor_diz_que_tem_sem_mostrar() {
        let mut nota = evento("pessoa.nota", json!({}));
        nota.oculto = true;
        let (_, d) = descrever(&nota, &catalogo());
        assert_eq!(d.as_deref(), Some("Texto oculto para o seu perfil."));
        let mut feita = evento("tarefa.feita", json!({"titulo": "Ligar"}));
        feita.oculto = true;
        let (_, d) = descrever(&feita, &catalogo());
        assert_eq!(d.as_deref(), Some("Ligar\nTexto oculto para o seu perfil."));
    }

    #[test]
    fn a_alteracao_mostra_o_nome_dos_campos_e_nunca_o_valor() {
        let ev = evento(
            "pessoa.alterada",
            json!({"campos": ["nome", "contatos", "campo_novo"]}),
        );
        let (t, d) = descrever(&ev, &catalogo());
        assert_eq!(t, "Ficha alterada");
        assert_eq!(d.as_deref(), Some("Nome, Contatos, campo_novo"));
    }

    #[test]
    fn a_mudanca_de_estagio_diz_de_onde_para_onde() {
        let ev = evento(
            "pessoa.estagio",
            json!({"de": "interessado", "para": "cliente"}),
        );
        let (_, d) = descrever(&ev, &catalogo());
        assert_eq!(d.as_deref(), Some("de Interessado para Cliente"));
    }

    #[test]
    fn mescla_diz_quem_veio_e_o_que_veio_dela() {
        let d = |tipo: &str, dados: Value| descrever(&evento(tipo, dados), &catalogo()).1;
        assert_eq!(
            d(
                "pessoa.mesclada",
                json!({"saiu_nome": "Ana S.", "campos": ["nome", "documento"]})
            )
            .as_deref(),
            Some("Ana S. (vieram dela: Nome, Documento)")
        );
        assert_eq!(
            d(
                "pessoa.mesclada",
                json!({"saiu_nome": "Ana S.", "campos": []})
            )
            .as_deref(),
            Some("Ana S.")
        );
        assert_eq!(
            d("pessoa.absorvida", json!({"ficou_nome": "Ana Souza"})).as_deref(),
            Some("mesclada em Ana Souza")
        );
    }

    #[test]
    fn entrada_aceita_diz_o_canal_a_campanha_e_a_mensagem() {
        let d = |dados: Value| descrever(&evento("entrada.aceita", dados), &catalogo()).1;
        assert_eq!(
            d(json!({"origem": "Site", "utm_source": "google", "utm_campaign": "natal", "mensagem": "Quero orçamento"}))
                .as_deref(),
            Some("pelo canal Site · Campanha: google · natal\nQuero orçamento")
        );
        assert_eq!(
            d(json!({"origem": "Loja"})).as_deref(),
            Some("pelo canal Loja")
        );
        let j = descrever(
            &evento("entrada.juntada", json!({"mensagem": "Oi"})),
            &catalogo(),
        )
        .1;
        assert_eq!(j.as_deref(), Some("Oi"));
    }

    #[test]
    fn evento_de_negocio_diz_o_titulo_e_o_que_aconteceu() {
        let d = |tipo: &str, dados: Value| descrever(&evento(tipo, dados), &catalogo()).1;
        assert_eq!(
            d(
                "negocio.aberto",
                json!({"titulo": "Kit", "etapa": "Novo contato", "valor_centavos": 280000})
            )
            .as_deref(),
            Some("Kit · Novo contato · R$ 2.800,00")
        );
        assert_eq!(
            d(
                "negocio.aberto",
                json!({"titulo": "Kit", "etapa": "Novo contato", "valor_centavos": 0})
            )
            .as_deref(),
            Some("Kit · Novo contato")
        );
        assert_eq!(
            d(
                "negocio.etapa",
                json!({"titulo": "Kit", "de": "Novo contato", "para": "Proposta"})
            )
            .as_deref(),
            Some("Kit · de Novo contato para Proposta")
        );
        assert_eq!(
            d("negocio.etapa", json!({"titulo": "Kit", "de": "A", "para": "B", "funil_de": "Vendas", "funil_para": "Pós-venda"}))
                .as_deref(),
            Some("Kit · de A para B (do funil Vendas para Pós-venda)")
        );
        assert_eq!(
            d(
                "negocio.perdido",
                json!({"titulo": "Kit", "motivo": "Outro", "texto": "Mudou de cidade"})
            )
            .as_deref(),
            Some("Kit · motivo: Outro\nMudou de cidade")
        );
        assert_eq!(
            d(
                "negocio.ganho",
                json!({"titulo": "Kit", "valor_centavos": 100})
            )
            .as_deref(),
            Some("Kit · R$ 1,00")
        );
        assert_eq!(
            d(
                "negocio.alterado",
                json!({"titulo": "Kit", "campos": ["valor_centavos", "previsao"]})
            )
            .as_deref(),
            Some("Kit · Valor, Previsão")
        );
        assert_eq!(
            d("negocio.excluido", json!({"titulo": "Kit"})).as_deref(),
            Some("Kit")
        );
    }

    #[test]
    fn evento_de_tarefa_diz_o_titulo_o_dia_e_o_resultado() {
        let d = |tipo: &str, dados: Value| descrever(&evento(tipo, dados), &catalogo()).1;
        assert_eq!(
            d(
                "tarefa.criada",
                json!({"titulo": "Ligar", "dia": "2026-11-27", "hora": "09:30"})
            )
            .as_deref(),
            Some("Ligar · 27/11/2026, 9h30")
        );
        assert_eq!(
            d(
                "tarefa.criada",
                json!({"titulo": "Ligar", "dia": "2026-11-27", "hora": ""})
            )
            .as_deref(),
            Some("Ligar · 27/11/2026")
        );
        assert_eq!(
            d(
                "tarefa.reprogramada",
                json!({"titulo": "Ligar", "de": "2026-11-20", "para": "2026-11-27"})
            )
            .as_deref(),
            Some("Ligar · de 20/11/2026 para 27/11/2026")
        );
        assert_eq!(
            d(
                "tarefa.feita",
                json!({"titulo": "Ligar", "resultado": "Atendeu"})
            )
            .as_deref(),
            Some("Ligar\nAtendeu")
        );
        assert_eq!(
            d(
                "tarefa.concluida",
                json!({"titulo": "Preparar", "resultado": ""})
            )
            .as_deref(),
            Some("Preparar")
        );
        assert_eq!(
            d(
                "tarefa.alterada",
                json!({"titulo": "Ligar", "campos": ["dia", "hora"]})
            )
            .as_deref(),
            Some("Ligar · Dia, Hora")
        );
    }

    #[test]
    fn evento_anonimizado_nao_mostra_conteudo() {
        let mut ev = evento("pessoa.nota", json!({}));
        ev.anonimizado = true;
        let (_, d) = descrever(&ev, &catalogo());
        assert_eq!(d.as_deref(), Some("Conteúdo apagado a pedido do titular."));
    }

    #[test]
    fn tipo_sem_texto_no_catalogo_aparece_pelo_codigo() {
        let (t, d) = descrever(&evento("pessoa.mesclada", json!({})), &catalogo());
        assert_eq!(t, "evento.pessoa.mesclada");
        assert_eq!(d, None);
    }

    #[test]
    fn endereco_em_uma_linha_sem_pedaco_vazio() {
        let e = crm360_tipos::pessoa::Endereco {
            logradouro: "Rua das Flores".into(),
            numero: "10".into(),
            bairro: "Centro".into(),
            cidade: "Uberlândia".into(),
            uf: "MG".into(),
            cep: "38400-000".into(),
            ..Default::default()
        };
        assert_eq!(
            linha_do_endereco(&e),
            "Rua das Flores, 10 - Centro - Uberlândia/MG - 38400-000"
        );
        assert_eq!(linha_do_endereco(&Default::default()), "");
    }

    #[test]
    fn o_cep_gravado_so_com_digitos_aparece_com_o_traco() {
        let e = |cep: &str| crm360_tipos::pessoa::Endereco {
            cep: cep.into(),
            ..Default::default()
        };
        assert_eq!(linha_do_endereco(&e("38400000")), "38400-000");
        assert_eq!(linha_do_endereco(&e("38400-000")), "38400-000");
        // fora do formato de 8 digitos, como veio (mascarado, de outro pais)
        assert_eq!(linha_do_endereco(&e("384*****")), "384*****");
        assert_eq!(linha_do_endereco(&e("1234")), "1234");
    }
}
