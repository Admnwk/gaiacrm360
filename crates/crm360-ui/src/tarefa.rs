// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A tarefa na tela: a folha de agendar e de editar, o concluir com o que aconteceu, a linha de uma tarefa e as
//! regras de dia e de texto (testadas fora do navegador).
//!
//! A folha guarda o que foi digitado num rascunho acima das telas, como o cadastro rapido: fechar nao perde nada.
//! Sem titulo, a tarefa leva o verbo do tipo ("Ligar"): escolher o tipo e o dia basta.

use std::collections::BTreeMap;

use crm360_tipos::acesso::Permissao;
use crm360_tipos::pessoa::{Gravado, Pagina, PessoaResumo, Responsavel, Revisao};
use crm360_tipos::tarefa::{AlteraTarefa, Concluir, EstadoTarefa, NovaTarefa, Tarefa, TipoTarefa};
use dioxus::prelude::*;
use time::{Date, Duration, Weekday};

use crate::api::{esperar, use_api, ErroApi, Metodo};
use crate::confirmar::Confirmar;
use crate::digitado::{use_digitado, Digitados};
use crate::entrar::Falha;
use crate::formato::{codificar, hora as hora_do_instante, ler_dia};
use crate::icones::{Icone, NomeIcone};
use crate::textos::t;
use crate::use_eu;

/// Sobe a cada tarefa gravada: o Hoje, o numero do menu e as listas recarregam.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct RecargaTarefas(pub(crate) u32);

/// A folha de tarefa esta aberta.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct FolhaTarefa(pub(crate) bool);

/// O que ja' foi digitado na folha.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct RascunhoTarefa {
    /// A tarefa sendo editada (id, revisao); vazio = tarefa nova.
    pub(crate) editando: Option<(i64, i64)>,
    pub(crate) pessoa: Option<(i64, String)>,
    pub(crate) negocio: Option<(i64, String)>,
    pub(crate) busca: String,
    pub(crate) titulo: String,
    pub(crate) tipo: TipoTarefa,
    /// `AAAA-MM-DD`.
    pub(crate) dia: String,
    /// `HH:MM` ou vazio.
    pub(crate) hora: String,
    /// `None` = quem esta logado.
    pub(crate) responsavel: Option<i64>,
    /// Como a folha abriu: a tarefa gravada, ou a nova em branco.
    como_veio: Option<Box<RascunhoTarefa>>,
    /// As tarefas novas pela metade que deram lugar a esta: voltam quando ela se resolve.
    guardadas: Vec<RascunhoTarefa>,
}

impl RascunhoTarefa {
    /// Tarefa nova para o dia, ja' ligada a pessoa e ao negocio (quando ha').
    pub(crate) fn para(
        pessoa: Option<(i64, String)>,
        negocio: Option<(i64, String)>,
        dia: Date,
    ) -> Self {
        Self {
            pessoa,
            negocio,
            dia: dia.to_string(),
            ..Default::default()
        }
        .lembrando_como_veio()
    }

    /// A tarefa gravada, para editar.
    pub(crate) fn de(t: &Tarefa) -> Self {
        Self {
            editando: Some((t.id, t.rev)),
            pessoa: t.pessoa_id.map(|id| (id, t.pessoa_nome.clone())),
            negocio: t.negocio_id.map(|id| (id, t.negocio_titulo.clone())),
            busca: String::new(),
            titulo: t.titulo.clone(),
            tipo: t.tipo,
            dia: t.dia.clone(),
            hora: t.hora.clone(),
            responsavel: Some(t.responsavel_id),
            como_veio: None,
            guardadas: Vec::new(),
        }
        .lembrando_como_veio()
    }

    /// Da' lugar ao `novo`; a tarefa nova em que ja' se escreveu fica guardada. Para a mesma pessoa e o mesmo negocio, e'
    /// a guardada que abre: outra em branco convidaria a escrever tudo de novo.
    pub(crate) fn dando_lugar_a(mut self, novo: Self) -> Self {
        let mut guardadas = std::mem::take(&mut self.guardadas);
        if self.editando.is_none() && self.digitou() {
            guardadas.push(self);
        }
        let a_mesma = |g: &Self| (&g.pessoa, &g.negocio) == (&novo.pessoa, &novo.negocio);
        if novo.editando.is_none() {
            if let Some(onde) = guardadas.iter().rposition(a_mesma) {
                let volta = guardadas.remove(onde);
                return Self { guardadas, ..volta };
            }
        }
        Self { guardadas, ..novo }
    }

    /// Esta se resolveu (gravada, excluida ou descartada): volta a que estava pela metade, ou uma folha limpa.
    fn a_de_antes(mut self) -> Self {
        // CALADO-OK: nenhuma guardada e' o caso comum, e a folha volta limpa
        let volta = self.guardadas.pop().unwrap_or_default();
        Self {
            guardadas: self.guardadas,
            ..volta
        }
    }

    /// Ha' tarefa nova pela metade, ou mudanca por salvar, nesta ou nas guardadas.
    pub(crate) fn perderia_algo(&self) -> bool {
        self.digitou() || !self.guardadas.is_empty()
    }

    fn lembrando_como_veio(self) -> Self {
        Self {
            como_veio: Some(Box::new(self.clone())),
            ..self
        }
    }

    /// O titulo que vai: o digitado ou, sem ele, o verbo do tipo.
    pub(crate) fn titulo_final(&self) -> String {
        let t = self.titulo.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.is_empty() {
            verbo_do_tipo(self.tipo).into()
        } else {
            t
        }
    }

    /// A pessoa ja' escreveu alguma coisa na tarefa nova, ou mudou a que esta' editando.
    pub(crate) fn digitou(&self) -> bool {
        match &self.como_veio {
            Some(antes) => {
                let agora = Self {
                    como_veio: None,
                    // na edicao a busca aberta nao muda a tarefa; na nova, e' a pessoa que se procurava
                    busca: if self.editando.is_some() {
                        String::new()
                    } else {
                        self.busca.clone()
                    },
                    guardadas: Vec::new(),
                    ..self.clone()
                };
                agora != **antes
            }
            None => !(self.titulo.trim().is_empty() && self.hora.is_empty()),
        }
    }

    /// Os campos a corrigir antes de mandar (campo, chave do texto) e a hora arrumada.
    fn conferir(&self) -> Result<String, Vec<(&'static str, &'static str)>> {
        let mut erros = Vec::new();
        if ler_dia(&self.dia).is_none() {
            erros.push(("dia", "tarefa.escolha_dia"));
        }
        let hora = match hora_digitada(&self.hora) {
            Some(h) => h,
            None => {
                erros.push(("hora", "tarefa.hora_invalida"));
                String::new()
            }
        };
        if erros.is_empty() {
            Ok(hora)
        } else {
            Err(erros)
        }
    }

    /// O pedido de tarefa nova.
    pub(crate) fn pedido(&self, eu: i64) -> Result<NovaTarefa, Vec<(&'static str, &'static str)>> {
        let hora = self.conferir()?;
        let negocio_id = self.negocio.as_ref().map(|n| n.0);
        Ok(NovaTarefa {
            titulo: self.titulo_final(),
            tipo: self.tipo,
            dia: self.dia.clone(),
            hora,
            // com negocio, a pessoa vem dele
            pessoa_id: if negocio_id.is_some() {
                None
            } else {
                self.pessoa.as_ref().map(|p| p.0)
            },
            negocio_id,
            responsavel_id: Some(self.responsavel.unwrap_or(eu)),
            // quem poe e' `Api::criar`
            chave_pedido: String::new(),
        })
    }

    /// A alteracao da tarefa editada (id e pedido).
    pub(crate) fn alteracao(
        &self,
        eu: i64,
    ) -> Result<(i64, AlteraTarefa), Vec<(&'static str, &'static str)>> {
        let hora = self.conferir()?;
        let Some((id, rev)) = self.editando else {
            return Err(vec![("dia", "tarefa.escolha_dia")]);
        };
        Ok((
            id,
            AlteraTarefa {
                rev,
                titulo: self.titulo_final(),
                tipo: self.tipo,
                dia: self.dia.clone(),
                hora,
                responsavel_id: self.responsavel.unwrap_or(eu),
            },
        ))
    }
}

/// A hora digitada arrumada (`9:5` nao, `9:05` vira `09:05`); vazia vale (o dia todo); `None` = invalida.
pub(crate) fn hora_digitada(texto: &str) -> Option<String> {
    let t = texto.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    let (h, m) = t.split_once(':')?;
    let so_digitos = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !so_digitos(h) || !so_digitos(m) || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

/// O nome do tipo (na escolha e na lista).
pub(crate) fn nome_do_tipo(tipo: TipoTarefa) -> &'static str {
    match tipo {
        TipoTarefa::Ligacao => t("tarefa.tipo.ligacao"),
        TipoTarefa::Whatsapp => t("tarefa.tipo.whatsapp"),
        TipoTarefa::Email => t("tarefa.tipo.email"),
        TipoTarefa::Reuniao => t("tarefa.tipo.reuniao"),
        TipoTarefa::Visita => t("tarefa.tipo.visita"),
        TipoTarefa::Outra => t("tarefa.tipo.outra"),
    }
}

/// O icone e a cor de categoria do tipo (o ladrilho na lista). "Outra" fica neutra: nao e' conversa.
pub(crate) fn aparencia_do_tipo(tipo: TipoTarefa) -> (NomeIcone, &'static str) {
    match tipo {
        TipoTarefa::Ligacao => (NomeIcone::Ligacao, "c1"),
        TipoTarefa::Email => (NomeIcone::Email, "c2"),
        TipoTarefa::Visita => (NomeIcone::Visita, "c4"),
        TipoTarefa::Whatsapp => (NomeIcone::Whatsapp, "c6"),
        TipoTarefa::Reuniao => (NomeIcone::Reuniao, "c7"),
        TipoTarefa::Outra => (NomeIcone::Nota, ""),
    }
}

/// O titulo de quem nao escreveu titulo.
pub(crate) fn verbo_do_tipo(tipo: TipoTarefa) -> &'static str {
    match tipo {
        TipoTarefa::Ligacao => t("tarefa.verbo.ligacao"),
        TipoTarefa::Whatsapp => t("tarefa.verbo.whatsapp"),
        TipoTarefa::Email => t("tarefa.verbo.email"),
        TipoTarefa::Reuniao => t("tarefa.verbo.reuniao"),
        TipoTarefa::Visita => t("tarefa.verbo.visita"),
        TipoTarefa::Outra => t("tarefa.verbo.outra"),
    }
}

/// A proxima segunda-feira depois de hoje (na segunda, a da semana que vem).
pub(crate) fn proxima_segunda(hoje: Date) -> Date {
    hoje.next_occurrence(Weekday::Monday)
}

/// Os atalhos de dia: hoje, amanha, proxima segunda, daqui a uma semana.
pub(crate) fn atalhos(hoje: Date) -> [(&'static str, Date); 4] {
    [
        ("tarefa.atalho.hoje", hoje),
        ("tarefa.atalho.amanha", hoje + Duration::days(1)),
        ("tarefa.atalho.segunda", proxima_segunda(hoje)),
        ("tarefa.atalho.semana", hoje + Duration::days(7)),
    ]
}

/// Os atalhos para levar tarefas: amanha, proxima segunda, daqui a uma semana (hoje nao: e' onde ja' estao).
pub(crate) fn atalhos_de_adiar(hoje: Date) -> [(&'static str, Date); 3] {
    let [_, amanha, segunda, semana] = atalhos(hoje);
    [amanha, segunda, semana]
}

/// `09:30` -> `9h30`; `10:00` -> `10h`.
pub(crate) fn hora_curta(hora: &str) -> String {
    let partes = hora
        .split_once(':')
        .and_then(|(h, m)| Some((h.parse::<u8>().ok()?, m)));
    match partes {
        Some((h, "00")) => format!("{h}h"),
        Some((h, m)) => format!("{h}h{m}"),
        None => hora.to_string(),
    }
}

const DIAS_DA_SEMANA: [&str; 7] = [
    "semana.seg",
    "semana.ter",
    "semana.qua",
    "semana.qui",
    "semana.sex",
    "semana.sab",
    "semana.dom",
];

/// Quando e' a tarefa, para ler: `atrasada há 3 dias`, `atrasada desde ontem`, `hoje, 10h30`, `atrasada, era às
/// 10h`, `amanhã`, `sex., 28/11, 9h`. A feita diz quando foi feita.
pub(crate) fn quando(tarefa: &Tarefa, hoje: Date, fuso_minutos: i32) -> String {
    if tarefa.estado == EstadoTarefa::Feita {
        let h = tarefa
            .concluida_em
            .as_deref()
            .map(|c| hora_do_instante(c, fuso_minutos))
            .unwrap_or_default();
        return t("tarefa.feita_as").replace("{hora}", &h);
    }
    let Some(dia) = ler_dia(&tarefa.dia) else {
        return tarefa.dia.clone();
    };
    let com_hora = |base: String| {
        if tarefa.hora.is_empty() {
            base
        } else {
            format!("{base}, {}", hora_curta(&tarefa.hora))
        }
    };
    let dias = (dia - hoje).whole_days();
    match dias {
        d if d < -1 => t("tarefa.atrasada_ha").replace("{n}", &(-d).to_string()),
        -1 => t("tarefa.atrasada_ontem").into(),
        0 if tarefa.atrasada && !tarefa.hora.is_empty() => {
            t("tarefa.atrasada_hora").replace("{hora}", &hora_curta(&tarefa.hora))
        }
        0 => com_hora(t("dia.hoje").to_lowercase()),
        1 => com_hora(t("tarefa.amanha").into()),
        _ => {
            let semana = t(DIAS_DA_SEMANA[usize::from(dia.weekday().number_days_from_monday())]);
            com_hora(format!(
                "{semana}, {:02}/{:02}",
                dia.day(),
                u8::from(dia.month())
            ))
        }
    }
}

/// O nome do dia escolhido na folha (`amanhã`, `seg., 30/11`), para a pessoa conferir o atalho.
pub(crate) fn dia_escolhido(dia: &str, hoje: Date) -> String {
    let Some(d) = ler_dia(dia) else {
        return String::new();
    };
    let falso = Tarefa {
        id: 0,
        titulo: String::new(),
        tipo: TipoTarefa::Outra,
        dia: d.to_string(),
        hora: String::new(),
        pessoa_id: None,
        pessoa_nome: String::new(),
        negocio_id: None,
        negocio_titulo: String::new(),
        responsavel_id: 0,
        responsavel_nome: String::new(),
        estado: EstadoTarefa::Aberta,
        resultado: String::new(),
        concluida_em: None,
        atrasada: false,
        rev: 0,
        criado_em: String::new(),
        criado_por: None,
        exemplo: false,
    };
    quando(&falso, hoje, 0)
}

/// As tarefas marcadas para levar a outro dia: id -> revisao carregada.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Selecao(pub(crate) BTreeMap<i64, i64>);

impl Selecao {
    /// Marca ou desmarca.
    pub(crate) fn alternar(&mut self, id: i64, rev: i64) {
        if self.0.remove(&id).is_none() {
            self.0.insert(id, rev);
        }
    }

    /// Esta marcada.
    pub(crate) fn tem(&self, id: i64) -> bool {
        self.0.contains_key(&id)
    }

    /// O pedido do lote para o dia.
    pub(crate) fn lote(&self, dia: Date) -> crm360_tipos::tarefa::Reprogramar {
        crm360_tipos::tarefa::Reprogramar {
            itens: self
                .0
                .iter()
                .map(|(id, rev)| crm360_tipos::tarefa::ItemLote { id: *id, rev: *rev })
                .collect(),
            dia: dia.to_string(),
        }
    }
}

/// O texto do campo apontado pelo erro da tela (antes de mandar) ou do servidor.
fn erro_do(campo: &str, local: &[(&str, &str)], servidor: Option<&ErroApi>) -> Option<String> {
    if let Some((_, chave)) = local.iter().find(|(c, _)| *c == campo) {
        return Some(t(chave).into());
    }
    servidor.and_then(|e| e.do_campo(campo)).map(str::to_string)
}

/// Abre a folha com o rascunho dado. A tarefa nova que estava pela metade fica guardada, e a edicao nao fecha com mudancas
/// por salvar sem perguntar: aqui nada do que alguem escreveu se perde.
pub(crate) fn abrir_folha(
    mut folha: Signal<FolhaTarefa>,
    mut rascunho: Signal<RascunhoTarefa>,
    novo: RascunhoTarefa,
) {
    let estava = rascunho.peek().clone();
    rascunho.set(estava.dando_lugar_a(novo));
    folha.set(FolhaTarefa(true));
}

// ------------------------------------------------------------------ folha

#[component]
pub(crate) fn Folha() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut folha = use_context::<Signal<FolhaTarefa>>();
    let mut rascunho = use_context::<Signal<RascunhoTarefa>>();
    let mut recarga = use_context::<Signal<RecargaTarefas>>();
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut locais = use_signal(Vec::<(&'static str, &'static str)>::new);
    let mut excluindo = use_signal(|| false);
    let mut descartando = use_signal(|| false);
    let mut atalho = use_signal(|| 0_u32);
    let de_todos = eu.perfil.pode(Permissao::TarefaDeTodos);
    let hoje = crate::hoje_no_fuso(eu.fuso_minutos);

    let responsaveis = use_resource(move || async move {
        if !de_todos {
            return Vec::new();
        }
        api.ler::<Vec<Responsavel>>("/responsaveis")
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });
    let achadas = use_resource(move || async move {
        let busca = rascunho().busca;
        if busca.trim().chars().count() < 2 || rascunho.peek().pessoa.is_some() {
            return Vec::new();
        }
        esperar(300).await;
        api.ler::<Pagina<PessoaResumo>>(&format!(
            "/pessoas?texto={}&limite=6",
            codificar(busca.trim())
        ))
        .await
        .map_err(|e| api.faltou(e))
        .map(|p| p.itens)
        .unwrap_or_default()
    });

    // com o pedido no ar a folha nao fecha nem muda (`inert`): o que se digitasse ali nao iria, e salvar de novo criaria outro
    // a edicao com mudancas pergunta antes de fechar: guardada com a folha fechada, ela voltaria como se fosse da tarefa
    let mut resolver = move || {
        let estava = rascunho.peek().clone();
        rascunho.set(estava.a_de_antes());
    };
    let mut fechar = move || {
        if enviando() {
            return;
        }
        let editando = rascunho.peek().editando.is_some();
        if editando && rascunho.peek().digitou() {
            excluindo.set(false);
            descartando.set(true);
            return;
        }
        let outra_espera = !rascunho.peek().guardadas.is_empty() && !rascunho.peek().digitou();
        if editando || outra_espera {
            resolver();
        }
        folha.set(FolhaTarefa(false));
    };
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        erro.set(None);
        enviando.set(true);
        let meia = crate::datas::conferir(&["folha-tarefa"]).await;
        enviando.set(false);
        if let Err(e) = meia {
            locais.set(Vec::new());
            erro.set(Some(e));
            return;
        }
        let r = rascunho.peek().clone();
        let resposta = if r.editando.is_some() {
            match r.alteracao(eu.id) {
                Ok((id, a)) => {
                    locais.set(Vec::new());
                    enviando.set(true);
                    api.enviar::<Gravado, _>(Metodo::Put, &format!("/tarefas/{id}"), &a)
                        .await
                }
                Err(v) => {
                    locais.set(v);
                    return;
                }
            }
        } else {
            match r.pedido(eu.id) {
                Ok(p) => {
                    locais.set(Vec::new());
                    enviando.set(true);
                    // a folha pode fechar antes da resposta: o rascunho gravado sai mesmo assim
                    let gravou = move |_: &Gravado| {
                        if *rascunho.peek() == r {
                            resolver();
                        }
                        recarga.write().0 += 1;
                    };
                    let feito = api.criar_e::<Gravado, _>("/tarefas", &p, gravou).await;
                    match feito {
                        Ok(_) => folha.set(FolhaTarefa(false)),
                        Err(e) => erro.set(Some(e)),
                    }
                    enviando.set(false);
                    return;
                }
                Err(v) => {
                    locais.set(v);
                    return;
                }
            }
        };
        match resposta {
            Ok(_) => {
                resolver();
                folha.set(FolhaTarefa(false));
                recarga.write().0 += 1;
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let excluir = move |_| async move {
        let Some((id, rev)) = rascunho.peek().editando else {
            return;
        };
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .fazer::<()>(Metodo::Delete, &format!("/tarefas/{id}?rev={rev}"), None)
            .await
        {
            Ok(()) => {
                resolver();
                folha.set(FolhaTarefa(false));
                recarga.write().0 += 1;
            }
            Err(e) => erro.set(Some(e)),
        }
        excluindo.set(false);
        enviando.set(false);
    };

    let r = rascunho();
    let e = erro();
    let l = locais();
    let erro_de = |campo: &str| erro_do(campo, &l, e.as_ref());
    let geral = e.clone().and_then(|e| {
        e.sem_caixa(&[
            "dia",
            "hora",
            "negocio_id",
            "pessoa_id",
            "responsavel_id",
            "titulo",
        ])
    });
    let editando = r.editando.is_some();
    let lista_achadas = achadas.read().clone().unwrap_or_default();
    let pessoas = responsaveis.read().clone().unwrap_or_default();
    let responsavel = r.responsavel.unwrap_or(eu.id);
    let titulo_folha = if editando {
        t("tarefa.editar")
    } else {
        t("tarefa.nova")
    };
    let escolhido = dia_escolhido(&r.dia, hoje);

    rsx! {
        crate::folha::Veu { fechar: move |_| fechar(), enviando,
            div { class: "folha", id: "folha-tarefa", role: "dialog", "aria-label": titulo_folha,
                "inert": enviando().then_some(""),
                onclick: move |ev| ev.stop_propagation(),
                div { class: "pega" }
                h2 { class: "titulo-folha", {titulo_folha} }
                if !r.guardadas.is_empty() {
                    p { class: "legenda", id: "tarefa-outra-espera", role: "status", {t("tarefa.outra_espera")} }
                }
                div { class: "campo",
                    span { {t("tarefa.tipo")} }
                    div { class: "chips", role: "radiogroup", "aria-label": t("tarefa.tipo"),
                        for tipo in TipoTarefa::TODOS {
                            button {
                                class: if r.tipo == tipo { "chip ativo" } else { "chip" },
                                role: "radio",
                                "aria-checked": if r.tipo == tipo { "true" } else { "false" },
                                "data-tipo": tipo.codigo(),
                                onclick: move |_| rascunho.write().tipo = tipo,
                                {nome_do_tipo(tipo)}
                            }
                        }
                    }
                }
                label { class: "campo",
                    span { {t("tarefa.titulo")} }
                    input {
                        id: "tarefa-titulo",
                        autocomplete: "off",
                        placeholder: verbo_do_tipo(r.tipo),
                        value: "{r.titulo}",
                        oninput: move |ev| rascunho.write().titulo = ev.value(),
                    }
                    if let Some(m) = erro_de("titulo") { small { class: "erro-campo", "{m}" } }
                }
                div { class: "campo",
                    span { {t("tarefa.dia")} }
                    div { class: "chips",
                        for (chave, d) in atalhos(hoje) {
                            button {
                                class: if r.dia == d.to_string() { "chip ativo" } else { "chip" },
                                "data-atalho": chave,
                                onclick: move |_| { rascunho.write().dia = d.to_string(); atalho += 1; },
                                {t(chave)}
                            }
                        }
                    }
                    div { class: "lado-a-lado",
                        label { class: "campo",
                            span { class: "so-leitor", {t("tarefa.dia")} }
                            crate::datas::CaixaData {
                                id: "tarefa-dia",
                                campo: "dia",
                                min: hoje.to_string(),
                                valor: r.dia.clone(),
                                atalho: atalho(),
                                erro: erro_de("dia"),
                                ao_mudar: move |v| rascunho.write().dia = v,
                            }
                            if !escolhido.is_empty() { small { class: "legenda", id: "dia-escolhido", "{escolhido}" } }
                        }
                        label { class: "campo",
                            span { {t("tarefa.hora")} }
                            crate::datas::CaixaData {
                                id: "tarefa-hora",
                                campo: "hora",
                                hora: true,
                                valor: r.hora.clone(),
                                erro: erro_de("hora"),
                                ao_mudar: move |v| rascunho.write().hora = v,
                            }
                            small { class: "legenda", {t("tarefa.hora_dica")} }
                        }
                    }
                }
                div { class: "campo",
                    span { {t("tarefa.com_quem")} }
                    if let Some((_, titulo)) = r.negocio.clone() {
                        div { class: "acoes", id: "tarefa-negocio",
                            span { class: "pilula p-neg", "{titulo}" }
                            if let Some((_, nome)) = r.pessoa.clone() { span { class: "legenda", "{nome}" } }
                        }
                    } else if let Some((_, nome)) = r.pessoa.clone() {
                        div { class: "acoes", id: "tarefa-pessoa",
                            span { class: "pilula p-tag", "{nome}" }
                            if !editando {
                                button { class: "link", id: "tarefa-trocar-pessoa", onclick: move |_| { let mut w = rascunho.write(); w.pessoa = None; w.busca.clear(); }, {t("negocio.trocar")} }
                            }
                        }
                    } else if editando {
                        span { class: "legenda", {t("tarefa.pessoal")} }
                    } else {
                        input {
                            id: "tarefa-busca",
                            autocomplete: "off",
                            placeholder: t("tarefa.pessoa_dica"),
                            value: "{r.busca}",
                            oninput: move |ev| rascunho.write().busca = ev.value(),
                        }
                        for p in lista_achadas {
                            button {
                                class: "item achada",
                                onclick: move |_| { let mut w = rascunho.write(); w.pessoa = Some((p.id, p.nome.clone())); w.busca.clear(); },
                                span { "{p.nome}" }
                                if !p.fantasia.is_empty() { span { class: "legenda", "{p.fantasia}" } }
                            }
                        }
                    }
                    if let Some(m) = erro_de("pessoa_id").or_else(|| erro_de("negocio_id")) { small { class: "erro-campo", "{m}" } }
                }
                if de_todos {
                    label { class: "campo",
                        span { {t("tarefa.responsavel")} }
                        select {
                            id: "tarefa-responsavel",
                            onchange: move |ev| rascunho.write().responsavel = ev.value().parse().ok(),
                            if pessoas.iter().all(|p| p.id != responsavel) {
                                option { value: "{responsavel}", selected: true, {t("tarefa.eu")} }
                            }
                            for p in pessoas {
                                option { value: "{p.id}", selected: responsavel == p.id, "{p.nome}" }
                            }
                        }
                        if let Some(m) = erro_de("responsavel_id") { small { class: "erro-campo", "{m}" } }
                    }
                }
                if let Some(e) = geral {
                    Falha { erro: e }
                }
                if excluindo() {
                    Confirmar {
                        marca: "tarefa-excluir",
                        pergunta: t("tarefa.excluir_pergunta").replace("{titulo}", &r.titulo),
                        sim: t("tarefa.excluir"),
                        ocupado: enviando(),
                        desistiu: move |_| excluindo.set(false),
                        confirmou: excluir,
                    }
                }
                if descartando() {
                    Confirmar {
                        marca: "tarefa-descartar",
                        pergunta: t("edicao.descartar_pergunta"),
                        sim: t("edicao.descartar"),
                        ocupado: enviando(),
                        desistiu: move |_| descartando.set(false),
                        confirmou: move |_| {
                            resolver();
                            folha.set(FolhaTarefa(false));
                        },
                    }
                }
                div { class: "acoes fim",
                    if editando {
                        button { class: "botao", id: "tarefa-excluir", disabled: enviando() || excluindo(), onclick: move |_| { descartando.set(false); excluindo.set(true); }, {t("tarefa.excluir")} }
                        div { class: "espaco" }
                    }
                    button { class: "botao", id: "tarefa-fechar", onclick: move |_| fechar(), {t("geral.fechar")} }
                    button {
                        class: "botao cheio",
                        id: "tarefa-salvar",
                        disabled: enviando(),
                        onclick: salvar,
                        if editando { {t("tarefa.salvar")} } else { {t("tarefa.agendar")} }
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ uma tarefa na lista

/// Uma tarefa: o circulo de concluir a esquerda, o que fazer e quando; tocar no texto abre a edicao. Com
/// `selecao`, aparece a caixa de marcar para levar a outro dia.
#[component]
pub(crate) fn LinhaTarefa(
    tarefa: Tarefa,
    hoje: Date,
    selecao: Option<Signal<Selecao>>,
    mostrar_quem: bool,
) -> Element {
    let eu = use_eu();
    let api = use_api();
    let folha = use_context::<Signal<FolhaTarefa>>();
    let rascunho = use_context::<Signal<RascunhoTarefa>>();
    let mut recarga = use_context::<Signal<RecargaTarefas>>();
    let digitados = use_context::<Signal<Digitados>>();
    // o "como foi?" que ficou digitado abre de novo
    let mut concluindo = use_signal(|| digitados.peek().tem(&format!("resultado-{}-", tarefa.id)));
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let pode = eu.perfil.pode(Permissao::TarefaEscrever)
        && (eu.perfil.pode(Permissao::TarefaDeTodos)
            || tarefa.responsavel_id == eu.id
            || tarefa.criado_por == Some(eu.id));
    let feita = tarefa.estado == EstadoTarefa::Feita;
    let id = tarefa.id;
    let rev = tarefa.rev;
    let texto_quando = quando(&tarefa, hoje, eu.fuso_minutos);
    let tom = if tarefa.atrasada {
        "legenda t-perigo"
    } else {
        "legenda"
    };
    let rotulo_concluir = t("tarefa.concluir_rotulo").replace("{titulo}", &tarefa.titulo);
    let para_editar = tarefa.clone();
    let desfazer = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        match api
            .enviar::<Gravado, _>(
                Metodo::Post,
                &format!("/tarefas/{id}/reabrir"),
                &Revisao { rev },
            )
            .await
        {
            Ok(_) => recarga.write().0 += 1,
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let marcada = selecao.is_some_and(|s| s.read().tem(id));

    rsx! {
        div { class: if feita { "linha tarefa feita" } else { "linha tarefa" }, "data-tarefa": "{id}",
            if let Some(mut s) = selecao.filter(|_| !feita && pode) {
                label { class: "marcar",
                    input {
                        r#type: "checkbox",
                        checked: marcada,
                        "aria-label": t("tarefa.marcar_rotulo").replace("{titulo}", &tarefa.titulo),
                        onchange: move |_| s.write().alternar(id, rev),
                    }
                }
            } else if !feita && pode {
                button {
                    class: "concluir",
                    "aria-label": "{rotulo_concluir}",
                    title: "{rotulo_concluir}",
                    "aria-expanded": if concluindo() { "true" } else { "false" },
                    onclick: move |_| concluindo.toggle(),
                }
            } else if feita {
                span { class: "concluir feito", "aria-hidden": "true" }
            }
            // o tipo tambem vai escrito na linha: o ladrilho so' ajuda o olho
            {
                let (icone, cor) = aparencia_do_tipo(tarefa.tipo);
                rsx! { span { class: "tipo-ladrilho {cor}", "aria-hidden": "true", Icone { nome: icone } } }
            }
            button {
                class: "meio texto-tarefa",
                disabled: !pode || feita,
                onclick: move |_| abrir_folha(folha, rascunho, RascunhoTarefa::de(&para_editar)),
                div {
                    b { "{tarefa.titulo}" }
                    if !tarefa.pessoa_nome.is_empty() { " · {tarefa.pessoa_nome}" }
                }
                div { class: "{tom}",
                    if tarefa.exemplo { crate::exemplos::SeloExemplo {} " " }
                    if tarefa.atrasada { span { class: "so-leitor", {t("tarefa.atrasada")} } }
                    "{texto_quando} · {nome_do_tipo(tarefa.tipo)}"
                    if mostrar_quem { " · {tarefa.responsavel_nome}" }
                    if !tarefa.negocio_titulo.is_empty() { " · {tarefa.negocio_titulo}" }
                }
                if feita && !tarefa.resultado.is_empty() {
                    div { class: "legenda resultado", "{tarefa.resultado}" }
                }
            }
            if feita && pode {
                button { class: "botao pequeno", "data-desfazer": "{id}", disabled: enviando(), onclick: desfazer, {t("tarefa.desfazer")} }
            }
        }
        if concluindo() {
            ConcluirTarefa { tarefa: tarefa.clone(), ao_terminar: move |_| concluindo.set(false) }
        }
        if let Some(e) = erro() {
            Falha { erro: e }
        }
    }
}

/// O "como foi?" do concluir: o resultado e opcional; "concluir e agendar a proxima" abre a folha ja' ligada a
/// mesma pessoa e ao mesmo negocio, para amanha.
#[component]
fn ConcluirTarefa(tarefa: Tarefa, ao_terminar: EventHandler<()>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let folha = use_context::<Signal<FolhaTarefa>>();
    let rascunho = use_context::<Signal<RascunhoTarefa>>();
    let mut recarga = use_context::<Signal<RecargaTarefas>>();
    let mut resultado = use_digitado(format!("resultado-{}-texto", tarefa.id), String::new);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let id = tarefa.id;
    let rev = tarefa.rev;
    let pessoa = tarefa.pessoa_id.map(|p| (p, tarefa.pessoa_nome.clone()));
    let negocio = tarefa
        .negocio_id
        .map(|n| (n, tarefa.negocio_titulo.clone()));
    let campo = format!("resultado-{id}");
    let foco = campo.clone();
    use_effect(move || crate::focar(&foco));
    let concluir = move |proxima: bool| {
        let pessoa = pessoa.clone();
        let negocio = negocio.clone();
        async move {
            if enviando() {
                return;
            }
            enviando.set(true);
            let pedido = Concluir {
                rev,
                resultado: resultado.peek().clone(),
            };
            match api
                .gravar::<Gravado, _>(
                    Metodo::Post,
                    &format!("/tarefas/{id}/concluir"),
                    &pedido,
                    format!("resultado-{id}-"),
                )
                .await
            {
                Ok(_) => {
                    recarga.write().0 += 1;
                    ao_terminar.call(());
                    if proxima {
                        let amanha = crate::hoje_no_fuso(eu.fuso_minutos) + Duration::days(1);
                        abrir_folha(
                            folha,
                            rascunho,
                            RascunhoTarefa::para(pessoa, negocio, amanha),
                        );
                    }
                }
                Err(e) => erro.set(Some(e)),
            }
            enviando.set(false);
        }
    };
    let concluir_so = concluir.clone();
    let concluir_tecla = concluir.clone();
    rsx! {
        div { class: "concluindo", id: "concluindo-{id}",
            label { class: "campo",
                span { {t("tarefa.como_foi")} }
                textarea {
                    id: "{campo}",
                    rows: "2",
                    placeholder: t("tarefa.como_foi_dica"),
                    value: "{resultado}",
                    oninput: move |ev| resultado.set(ev.value()),
                    onkeydown: move |ev| {
                        if ev.key() == Key::Enter && ev.modifiers().ctrl() {
                            spawn(concluir_tecla(false));
                        }
                    },
                }
            }
            if let Some(e) = erro() {
                Falha { erro: e }
            }
            div { class: "acoes",
                button { class: "botao cheio", id: "concluir-{id}", disabled: enviando(), onclick: move |_| concluir_so(false), {t("tarefa.concluir")} }
                button { class: "botao", id: "concluir-proxima-{id}", disabled: enviando(), onclick: move |_| concluir(true), {t("tarefa.concluir_e_agendar")} }
                button { class: "link", onclick: move |_| { api.esquecer_digitado(&format!("resultado-{id}-")); ao_terminar.call(()); }, {t("geral.cancelar")} }
            }
        }
    }
}

// ------------------------------------------------------------------ lista na ficha e no negocio

/// Quantas feitas a lista mostra (as mais recentes; o resto fica na linha do tempo).
const FEITAS_NA_LISTA: usize = 5;

/// As abertas (na ordem que vieram) e as feitas mais recentes.
pub(crate) fn separar(itens: Vec<Tarefa>) -> (Vec<Tarefa>, Vec<Tarefa>) {
    let (abertas, feitas): (Vec<Tarefa>, Vec<Tarefa>) = itens
        .into_iter()
        .partition(|t| t.estado == EstadoTarefa::Aberta);
    (abertas, feitas.into_iter().take(FEITAS_NA_LISTA).collect())
}

/// As tarefas de uma pessoa ou de um negocio: as abertas, depois as feitas (as 5 mais recentes), com "Agendar".
/// `caminho` = o endereco da API da lista; `pessoa` e `negocio` = o que a tarefa nova leva.
#[component]
pub(crate) fn ListaTarefas(
    id: String,
    caminho: String,
    pessoa: Option<(i64, String)>,
    negocio: Option<(i64, String)>,
) -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_context::<Signal<RecargaTarefas>>();
    let folha = use_context::<Signal<FolhaTarefa>>();
    let rascunho = use_context::<Signal<RascunhoTarefa>>();
    // a tela que mostra a lista e' montada de novo para outra pessoa ou outro negocio: o caminho e' fixo aqui
    let lista = use_resource(move || {
        let c = caminho.clone();
        async move {
            let _ = recarga();
            api.ler::<Vec<Tarefa>>(&c).await
        }
    });
    let hoje = crate::hoje_no_fuso(eu.fuso_minutos);
    let pode = eu.perfil.pode(Permissao::TarefaEscrever);
    let (itens, lida, falhou) = match &*lista.read() {
        Some(Ok(v)) => (v.clone(), true, None),
        Some(Err(e)) => (Vec::new(), false, Some(e.clone())),
        None => (Vec::new(), false, None),
    };
    let (abertas, feitas) = separar(itens);

    rsx! {
        div { class: "cartao", id: "{id}", tabindex: "-1",
            div { class: "secao",
                h2 { {t("tarefa.da_lista")} }
                if pode {
                    button {
                        class: "botao contorno pequeno",
                        id: "{id}-agendar",
                        onclick: move |_| abrir_folha(folha, rascunho, RascunhoTarefa::para(pessoa.clone(), negocio.clone(), hoje)),
                        {t("hoje.agendar")}
                    }
                }
            }
            if let Some(e) = falhou { Falha { erro: e } }
            if lida && abertas.is_empty() && feitas.is_empty() {
                p { class: "suave", {t("tarefa.nenhuma")} }
            }
            for tarefa in abertas {
                LinhaTarefa { key: "{tarefa.id}-{tarefa.rev}", tarefa, hoje, selecao: None, mostrar_quem: true }
            }
            if !feitas.is_empty() {
                h3 { class: "nome-dia", {t("tarefa.feitas")} }
                for tarefa in feitas {
                    LinhaTarefa { key: "{tarefa.id}-{tarefa.rev}", tarefa, hoje, selecao: None, mostrar_quem: true }
                }
            }
        }
    }
}

/// O cartao "Proxima tarefa" da ficha: o que fazer e quando (em vermelho e com texto quando atrasou); sem
/// nenhuma, "Agendar".
#[component]
pub(crate) fn ProximaTarefa(proxima: Option<Tarefa>, pessoa: (i64, String)) -> Element {
    let eu = use_eu();
    let folha = use_context::<Signal<FolhaTarefa>>();
    let rascunho = use_context::<Signal<RascunhoTarefa>>();
    let hoje = crate::hoje_no_fuso(eu.fuso_minutos);
    let pode = eu.perfil.pode(Permissao::TarefaEscrever);
    rsx! {
        div { class: "cartao", id: "proxima-tarefa",
            div { class: "legenda", {t("tarefa.proxima")} }
            match proxima {
                Some(p) => {
                    let tom = if p.atrasada { "legenda t-perigo" } else { "legenda" };
                    let quando_txt = quando(&p, hoje, eu.fuso_minutos);
                    let para_editar = p.clone();
                    let pode_esta = pode
                        && (eu.perfil.pode(Permissao::TarefaDeTodos)
                            || p.responsavel_id == eu.id
                            || p.criado_por == Some(eu.id));
                    rsx! {
                        button {
                            class: "texto-tarefa",
                            disabled: !pode_esta,
                            onclick: move |_| abrir_folha(folha, rascunho, RascunhoTarefa::de(&para_editar)),
                            div { class: "rotulo", style: "margin-top:6px", "{p.titulo}" }
                            div { class: "{tom}",
                                if p.atrasada { span { class: "so-leitor", {t("tarefa.atrasada")} } }
                                "{quando_txt} · {nome_do_tipo(p.tipo)}"
                            }
                        }
                    }
                }
                None => rsx! {
                    div { class: "rotulo suave", style: "margin-top:6px", {t("tarefa.nenhuma_agendada")} }
                    if pode {
                        button {
                            class: "link",
                            id: "agendar-proxima",
                            onclick: move |_| abrir_folha(folha, rascunho, RascunhoTarefa::para(Some(pessoa.clone()), None, hoje)),
                            {t("hoje.agendar")}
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
    use time::macros::date;

    #[test]
    fn cada_conversa_tem_icone_e_cor_proprios_e_outra_fica_neutra() {
        let conversas: Vec<_> = TipoTarefa::TODOS
            .into_iter()
            .filter(|t| t.e_conversa())
            .collect();
        let icones: std::collections::BTreeSet<String> = conversas
            .iter()
            .map(|t| format!("{:?}", aparencia_do_tipo(*t).0))
            .collect();
        let cores: std::collections::BTreeSet<&str> =
            conversas.iter().map(|t| aparencia_do_tipo(*t).1).collect();
        assert_eq!(icones.len(), conversas.len(), "icone repetido");
        assert_eq!(cores.len(), conversas.len(), "cor repetida");
        assert!(
            cores.iter().all(|c| c.starts_with('c') && c.len() == 2),
            "{cores:?}"
        );
        assert_eq!(aparencia_do_tipo(TipoTarefa::Outra).1, "");
    }

    fn tarefa(dia: &str, hora: &str, atrasada: bool) -> Tarefa {
        Tarefa {
            id: 1,
            titulo: "Ligar".into(),
            tipo: TipoTarefa::Ligacao,
            dia: dia.into(),
            hora: hora.into(),
            pessoa_id: None,
            pessoa_nome: String::new(),
            negocio_id: None,
            negocio_titulo: String::new(),
            responsavel_id: 1,
            responsavel_nome: "Ana".into(),
            estado: EstadoTarefa::Aberta,
            resultado: String::new(),
            concluida_em: None,
            atrasada,
            rev: 1,
            criado_em: String::new(),
            criado_por: Some(1),
            exemplo: false,
        }
    }

    const QUINTA: Date = date!(2026 - 11 - 26);

    #[test]
    fn quando_diz_o_atraso_em_dias_e_a_hora_do_dia() {
        assert_eq!(
            quando(&tarefa("2026-11-23", "", true), QUINTA, -180),
            "atrasada há 3 dias"
        );
        assert_eq!(
            quando(&tarefa("2026-11-25", "09:00", true), QUINTA, -180),
            "atrasada desde ontem"
        );
        assert_eq!(
            quando(&tarefa("2026-11-26", "10:30", false), QUINTA, -180),
            "hoje, 10h30"
        );
        assert_eq!(
            quando(&tarefa("2026-11-26", "", false), QUINTA, -180),
            "hoje"
        );
        assert_eq!(
            quando(&tarefa("2026-11-26", "10:00", true), QUINTA, -180),
            "atrasada, era às 10h"
        );
        assert_eq!(
            quando(&tarefa("2026-11-27", "09:05", false), QUINTA, -180),
            "amanhã, 9h05"
        );
        assert_eq!(
            quando(&tarefa("2026-11-30", "", false), QUINTA, -180),
            "seg., 30/11"
        );
    }

    #[test]
    fn a_feita_diz_a_hora_em_que_foi_feita_no_fuso() {
        let mut f = tarefa("2026-11-26", "", false);
        f.estado = EstadoTarefa::Feita;
        f.concluida_em = Some("2026-11-26T11:40:00Z".into());
        assert_eq!(quando(&f, QUINTA, -180), "feita às 8h40");
    }

    #[test]
    fn proxima_segunda_e_sempre_depois_de_hoje() {
        assert_eq!(proxima_segunda(QUINTA), date!(2026 - 11 - 30));
        // na propria segunda, a da semana que vem
        assert_eq!(
            proxima_segunda(date!(2026 - 11 - 30)),
            date!(2026 - 12 - 07)
        );
        let [h, a, s, sem] = atalhos(QUINTA);
        assert_eq!(
            [h.1, a.1, s.1, sem.1],
            [
                QUINTA,
                date!(2026 - 11 - 27),
                date!(2026 - 11 - 30),
                date!(2026 - 12 - 03)
            ]
        );
        assert_eq!(atalhos_de_adiar(QUINTA)[0].1, date!(2026 - 11 - 27));
    }

    #[test]
    fn hora_digitada_aceita_h_mm_e_recusa_o_resto() {
        assert_eq!(hora_digitada(""), Some(String::new()));
        assert_eq!(hora_digitada("9:05"), Some("09:05".into()));
        assert_eq!(hora_digitada("23:59"), Some("23:59".into()));
        for ruim in ["24:00", "12:60", "1200", "12h", "9:5", ":30"] {
            assert_eq!(hora_digitada(ruim), None, "{ruim}");
        }
        assert_eq!(hora_curta("09:30"), "9h30");
        assert_eq!(hora_curta("10:00"), "10h");
        assert_eq!(hora_curta("00:15"), "0h15");
    }

    #[test]
    fn sem_titulo_vai_o_verbo_do_tipo_e_com_negocio_a_pessoa_vem_dele() {
        let mut r = RascunhoTarefa::para(Some((7, "Helena".into())), None, QUINTA);
        r.tipo = TipoTarefa::Whatsapp;
        r.titulo = "   ".into();
        let p = r.pedido(3).unwrap();
        assert_eq!(p.titulo, "Mandar WhatsApp");
        assert_eq!(p.pessoa_id, Some(7));
        assert_eq!(p.responsavel_id, Some(3));
        assert_eq!(p.dia, "2026-11-26");
        let r = RascunhoTarefa::para(Some((7, "Helena".into())), Some((9, "Kit".into())), QUINTA);
        let p = r.pedido(3).unwrap();
        assert_eq!((p.pessoa_id, p.negocio_id), (None, Some(9)));
        assert_eq!(p.titulo, "Ligar");
    }

    #[test]
    fn a_tarefa_nova_pela_metade_espera_a_outra_se_resolver() {
        let para = |titulo: &str, pessoa: Option<(i64, String)>| RascunhoTarefa {
            titulo: titulo.into(),
            ..RascunhoTarefa::para(pessoa, None, QUINTA)
        };
        let nova = |titulo: &str| para(titulo, None);
        let da_ana = |titulo: &str| para(titulo, Some((7, "Ana".into())));
        let gravada = RascunhoTarefa::de(&tarefa("2026-11-26", "10:00", false));
        // comecei uma, editei outra, e no meio agendei uma terceira
        let r = nova("primeira").dando_lugar_a(da_ana("segunda"));
        let r = r.dando_lugar_a(gravada.clone());
        // a edicao sem mudanca nao pergunta ao fechar, mas ha' o que perder ao sair
        assert_eq!((r.digitou(), r.perderia_algo()), (false, true));
        let r = r.a_de_antes();
        assert_eq!((r.titulo.as_str(), r.perderia_algo()), ("segunda", true));
        let r = r.a_de_antes();
        assert_eq!(r, nova("primeira"));
        assert_eq!(r.a_de_antes(), RascunhoTarefa::default());
        // a que nao tem nada escrito, e a edicao, nao ficam guardadas
        let r = nova("").dando_lugar_a(gravada.clone());
        assert_eq!(r.dando_lugar_a(nova("x")), nova("x"));
        // agendar de novo para a mesma pessoa abre a que estava pela metade, mesmo com outra na frente
        let r = da_ana("pela metade").dando_lugar_a(da_ana(""));
        assert_eq!(r, da_ana("pela metade"));
        let r = r.dando_lugar_a(nova("")).dando_lugar_a(da_ana(""));
        assert_eq!(r, da_ana("pela metade"));
    }

    #[test]
    fn sem_dia_ou_com_hora_ruim_nao_manda() {
        let r = RascunhoTarefa {
            hora: "25:00".into(),
            ..Default::default()
        };
        assert_eq!(
            r.pedido(1).unwrap_err(),
            [
                ("dia", "tarefa.escolha_dia"),
                ("hora", "tarefa.hora_invalida")
            ]
        );
    }

    #[test]
    fn editar_leva_a_revisao_e_o_responsavel_gravado() {
        let mut t = tarefa("2026-11-26", "10:00", false);
        t.responsavel_id = 5;
        t.rev = 4;
        let r = RascunhoTarefa::de(&t);
        let (id, a) = r.alteracao(1).unwrap();
        assert_eq!(
            (id, a.rev, a.responsavel_id, a.hora.as_str()),
            (1, 4, 5, "10:00")
        );
    }

    #[test]
    fn a_lista_mostra_as_abertas_e_as_cinco_feitas_mais_recentes() {
        let mut v = vec![tarefa("2026-11-27", "", false)];
        for i in 0..7 {
            let mut f = tarefa("2026-11-20", "", false);
            f.id = 10 + i;
            f.estado = EstadoTarefa::Feita;
            v.push(f);
        }
        let mut aberta2 = tarefa("2026-11-28", "", false);
        aberta2.id = 2;
        v.push(aberta2);
        let (abertas, feitas) = separar(v);
        assert_eq!(abertas.iter().map(|t| t.id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(
            feitas.iter().map(|t| t.id).collect::<Vec<_>>(),
            [10, 11, 12, 13, 14]
        );
    }

    #[test]
    fn a_selecao_alterna_e_monta_o_lote_com_as_revisoes() {
        let mut s = Selecao::default();
        s.alternar(3, 2);
        s.alternar(1, 5);
        s.alternar(3, 2);
        assert!(!s.tem(3));
        s.alternar(2, 1);
        let l = s.lote(date!(2026 - 11 - 27));
        assert_eq!(l.dia, "2026-11-27");
        assert_eq!(
            l.itens.iter().map(|i| (i.id, i.rev)).collect::<Vec<_>>(),
            [(1, 5), (2, 1)]
        );
    }
}
