// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O consentimento: o cartao da ficha (por finalidade, com o historico, conceder e revogar) e a pagina "Finalidades
//! e bases" (a base legal e o registro da operacao de cada finalidade, o texto com versoes, para imprimir).

use crm360_tipos::acesso::Permissao;
use crm360_tipos::consentimento::{
    Acao, AlteraFinalidade, BaseLegal, Canal, CartaoConsentimento, ConsentimentosDaPessoa,
    EstadoConsentimento, Finalidade, MotivoRevogacao, NovaFinalidade, NovoConsentimento, NovoTermo,
    Registro, Termo,
};
use crm360_tipos::pessoa::Gravado;
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::digitado::{use_digitado, use_revisao};
use crate::entrar::Falha;
use crate::formato::data;
use crate::textos::t;
use crate::use_eu;

/// O nome da base legal, com o inciso do art. 7.
pub(crate) fn nome_da_base(b: BaseLegal) -> String {
    t(&format!("base.{}", b.codigo())).to_string()
}

/// O nome do canal.
pub(crate) fn nome_do_canal(c: Canal) -> String {
    t(&format!("canal.{}", c.codigo())).to_string()
}

/// O motivo da revogacao.
pub(crate) fn nome_do_motivo(m: MotivoRevogacao) -> String {
    t(&format!("revogacao.{}", m.codigo())).to_string()
}

/// O estado, para a pilula.
pub(crate) fn nome_do_estado(e: EstadoConsentimento) -> String {
    t(&format!("consentimento.estado.{}", e.codigo())).to_string()
}

/// A cor da pilula: so' o que autoriza e' verde; "renovar" chama a atencao.
pub(crate) fn classe_do_estado(e: EstadoConsentimento) -> &'static str {
    match e {
        EstadoConsentimento::Concedido => "p-cli",
        EstadoConsentimento::Renovar => "p-parado",
        EstadoConsentimento::Revogado => "p-perdido",
        EstadoConsentimento::Nunca => "p-ina",
    }
}

/// O registro numa linha: o que, por onde, a versao do texto (ou o motivo) e quem.
pub(crate) fn resumo_do_registro(r: &Registro, fuso: i32) -> String {
    let acao = match r.acao {
        Acao::Concede => t("consentimento.concedeu"),
        Acao::Revoga => t("consentimento.revogou"),
    };
    let mut partes = vec![
        format!("{acao} {}", data(&r.em, fuso)),
        t("consentimento.por").replace("{canal}", &nome_do_canal(r.canal)),
    ];
    if let Some(v) = r.termo_versao {
        partes.push(t("consentimento.versao").replace("{v}", &v.to_string()));
    }
    if let Some(m) = r.motivo {
        partes.push(nome_do_motivo(m));
    }
    if !r.usuario_nome.is_empty() {
        partes.push(t("consentimento.registrou").replace("{nome}", &r.usuario_nome));
    }
    partes.join(" · ")
}

/// O detalhe do evento de consentimento na linha do tempo.
pub(crate) fn detalhe_do_evento(dados: &serde_json::Value) -> Option<String> {
    let finalidade = dados["finalidade"].as_str()?;
    let mut partes = vec![finalidade.to_string()];
    if let Some(v) = dados["versao"].as_i64() {
        partes.push(t("consentimento.versao").replace("{v}", &v.to_string()));
    }
    if let Some(c) = dados["canal"].as_str().and_then(Canal::do_codigo) {
        partes.push(t("consentimento.por").replace("{canal}", &nome_do_canal(c)));
    }
    if let Some(m) = dados["motivo"]
        .as_str()
        .and_then(MotivoRevogacao::do_codigo)
    {
        partes.push(nome_do_motivo(m));
    }
    Some(partes.join(" · "))
}

/// O comeco da impressao do texto, para conferir de olho (os 64 caracteres ficam no titulo).
pub(crate) fn impressao_curta(impressao: &str) -> String {
    impressao.chars().take(16).collect()
}

// ------------------------------------------------------------------ cartao da ficha

/// O que o formulario do cartao esta fazendo.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Abrindo {
    Conceder(i64),
    Revogar(i64),
}

#[component]
pub(crate) fn CartaoDaFicha(pessoa_id: i64, recarregar: Callback<()>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut recarga = use_signal(|| 0_u32);
    let dados = use_resource(move || async move {
        let _ = recarga();
        api.ler::<ConsentimentosDaPessoa>(&format!("/pessoas/{pessoa_id}/consentimentos"))
            .await
    });
    let mut abrindo = use_signal(|| None::<Abrindo>);
    let pode = eu.perfil.pode(Permissao::PessoaEscrever);
    let gravado = move |_: ()| {
        abrindo.set(None);
        recarga += 1;
        recarregar.call(());
    };
    let estado = dados.read().clone();
    rsx! {
        div { class: "cartao", id: "consentimentos",
            h2 { {t("consentimento.titulo")} }
            match estado {
                None => rsx! { p { class: "suave", {t("geral.carregando")} } },
                Some(Err(e)) => rsx! { Falha { erro: e } },
                Some(Ok(d)) => rsx! {
                    if d.cartoes.is_empty() {
                        p { class: "suave", id: "sem-finalidades", {t("consentimento.nenhuma")} }
                    }
                    for c in d.cartoes.iter().cloned() {
                        div { class: "item lote", key: "{c.finalidade_id}", "data-finalidade": "{c.finalidade_id}",
                            div { class: "secao",
                                div { class: "meio",
                                    b { "{c.nome}" }
                                    if let Some(u) = &c.ultimo {
                                        div { class: "legenda", "data-ultimo": "{c.finalidade_id}", {resumo_do_registro(u, eu.fuso_minutos)} }
                                    }
                                }
                                span { class: "pilula {classe_do_estado(c.estado)}", "data-estado": "{c.finalidade_id}", {nome_do_estado(c.estado)} }
                            }
                            if c.estado == EstadoConsentimento::Renovar {
                                p { class: "legenda", {t("consentimento.renovar_explica")} }
                            }
                            if pode {
                                match abrindo() {
                                    Some(Abrindo::Conceder(f)) if f == c.finalidade_id => rsx! {
                                        Conceder { pessoa_id, c: c.clone(), gravado, cancelar: move |_| abrindo.set(None) }
                                    },
                                    Some(Abrindo::Revogar(f)) if f == c.finalidade_id => rsx! {
                                        Revogar { pessoa_id, finalidade_id: f, gravado, cancelar: move |_| abrindo.set(None) }
                                    },
                                    _ => rsx! {
                                        div { class: "acoes",
                                            if c.estado != EstadoConsentimento::Concedido {
                                                button {
                                                    class: "botao pequeno",
                                                    "data-conceder": "{c.finalidade_id}",
                                                    onclick: move |_| abrindo.set(Some(Abrindo::Conceder(c.finalidade_id))),
                                                    {t("consentimento.registrar")}
                                                }
                                            }
                                            if c.estado != EstadoConsentimento::Revogado {
                                                button {
                                                    class: "botao pequeno contorno",
                                                    "data-revogar": "{c.finalidade_id}",
                                                    onclick: move |_| abrindo.set(Some(Abrindo::Revogar(c.finalidade_id))),
                                                    {t("consentimento.revogar")}
                                                }
                                            }
                                        }
                                    },
                                }
                            }
                        }
                    }
                    if !d.historico.is_empty() {
                        details { id: "historico-consentimento",
                            summary { class: "legenda", {t("consentimento.historico").replace("{n}", &d.historico.len().to_string())} }
                            for r in d.historico.iter() {
                                div { class: "legenda", key: "{r.id}", "data-registro": "{r.id}",
                                    b { "{r.finalidade_nome}" } " · " {resumo_do_registro(r, eu.fuso_minutos)}
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

/// O canal escolhido numa lista: so' os da equipe.
#[component]
fn EscolherCanal(canal: Signal<Canal>, id: String) -> Element {
    rsx! {
        label { class: "campo",
            span { {t("consentimento.canal")} }
            select {
                id: "{id}",
                onchange: move |ev| {
                    if let Some(c) = Canal::do_codigo(&ev.value()) {
                        canal.set(c);
                    }
                },
                for c in Canal::DA_EQUIPE.iter().copied() {
                    option { value: c.codigo(), selected: canal() == c, {nome_do_canal(c)} }
                }
            }
        }
    }
}

#[component]
fn Conceder(
    pessoa_id: i64,
    c: CartaoConsentimento,
    gravado: Callback<()>,
    cancelar: Callback<()>,
) -> Element {
    let api = use_api();
    let canal = use_signal(|| Canal::Presencial);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let Some(termo) = c.termo.clone() else {
        return rsx! {
            div { class: "aviso", id: "sem-texto", role: "status", {t("consentimento.sem_texto")} }
            button { class: "botao pequeno", onclick: move |_| cancelar.call(()), {t("geral.cancelar")} }
        };
    };
    let termo_id = termo.id;
    let finalidade_id = c.finalidade_id;
    let confirmar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let n = NovoConsentimento {
            finalidade_id,
            acao: Acao::Concede,
            canal: canal(),
            termo_id: Some(termo_id),
            motivo: None,
        };
        match api
            .enviar::<Registro, _>(
                Metodo::Post,
                &format!("/pessoas/{pessoa_id}/consentimentos"),
                &n,
            )
            .await
        {
            Ok(_) => gravado.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    rsx! {
        div { class: "concluindo", id: "conceder-{finalidade_id}",
            p { class: "legenda", {t("consentimento.leia").replace("{v}", &termo.versao.to_string())} }
            blockquote { class: "termo", id: "texto-para-ler", "{termo.texto}" }
            EscolherCanal { canal, id: "canal-conceder" }
            if let Some(e) = erro() { Falha { erro: e } }
            div { class: "acoes",
                button { class: "botao cheio pequeno", id: "confirmar-conceder", disabled: enviando(), onclick: confirmar, {t("consentimento.confirmar")} }
                button { class: "botao pequeno", onclick: move |_| cancelar.call(()), {t("geral.cancelar")} }
            }
        }
    }
}

#[component]
fn Revogar(
    pessoa_id: i64,
    finalidade_id: i64,
    gravado: Callback<()>,
    cancelar: Callback<()>,
) -> Element {
    let api = use_api();
    let canal = use_signal(|| Canal::Telefone);
    let mut motivo = use_signal(|| MotivoRevogacao::PedidoDoTitular);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let confirmar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let n = NovoConsentimento {
            finalidade_id,
            acao: Acao::Revoga,
            canal: canal(),
            termo_id: None,
            motivo: Some(motivo()),
        };
        match api
            .enviar::<Registro, _>(
                Metodo::Post,
                &format!("/pessoas/{pessoa_id}/consentimentos"),
                &n,
            )
            .await
        {
            Ok(_) => gravado.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    rsx! {
        div { class: "concluindo", id: "revogar-{finalidade_id}",
            p { class: "legenda", {t("consentimento.revogar_explica")} }
            EscolherCanal { canal, id: "canal-revogar" }
            label { class: "campo",
                span { {t("consentimento.motivo")} }
                select {
                    id: "motivo-revogar",
                    onchange: move |ev| {
                        if let Some(m) = MotivoRevogacao::do_codigo(&ev.value()) {
                            motivo.set(m);
                        }
                    },
                    for m in MotivoRevogacao::TODOS.iter().copied() {
                        option { value: m.codigo(), selected: motivo() == m, {nome_do_motivo(m)} }
                    }
                }
            }
            if let Some(e) = erro() { Falha { erro: e } }
            div { class: "acoes",
                button { class: "botao perigo pequeno", id: "confirmar-revogar", disabled: enviando(), onclick: confirmar, {t("consentimento.confirmar_revogar")} }
                button { class: "botao pequeno", onclick: move |_| cancelar.call(()), {t("geral.cancelar")} }
            }
        }
    }
}

// ------------------------------------------------------------------ pagina Finalidades e bases

/// Muda a cada gravacao: a pagina rele.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Recarga(u32);

#[component]
pub(crate) fn Finalidades() -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_signal(Recarga::default);
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Vec<Finalidade>>("/finalidades").await
    });
    let gerir = eu.perfil.pode(Permissao::FinalidadeGerir);
    let estado = lista.read().clone();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("finalidades.titulo")} }
                p { class: "suave", {t("finalidades.explica")} }
            }
            div { class: "acoes nao-imprime",
                if eu.perfil.pode(Permissao::TitularAtender) {
                    Link { class: "botao contorno pequeno", id: "ir-titular", to: crate::Rota::Titular {}, {t("titular.titulo")} }
                }
                if eu.perfil.pode(Permissao::IncidenteGerir) {
                    Link { class: "botao contorno pequeno", id: "ir-incidentes", to: crate::Rota::Livro {}, {t("incidente.titulo")} }
                }
                if eu.perfil.pode(Permissao::TrilhaLer) {
                    Link { class: "botao contorno pequeno", id: "ir-trilha", to: crate::Rota::Trilha {}, {t("trilha.titulo")} }
                }
                if crate::plataforma::IMPRIME {
                    button { class: "botao contorno pequeno", id: "imprimir", onclick: move |_| crate::plataforma::imprimir(), {t("finalidades.imprimir")} }
                }
            }
        }
        if gerir {
            NovaFinalidadeForm { recarga }
        }
        match estado {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(v)) => rsx! {
                div { class: "grade", id: "finalidades",
                    for f in v {
                        if gerir {
                            EditorFinalidade { key: "{f.id}-{f.rev}-{f.termo.as_ref().map_or(0, |x| x.versao)}", f, recarga }
                        } else {
                            Registro37 { key: "{f.id}", f }
                        }
                    }
                }
            },
        }
    }
}

/// A finalidade so' para ler (e para imprimir).
#[component]
fn Registro37(f: Finalidade) -> Element {
    let eu = use_eu();
    let linhas = [
        ("finalidades.descricao", f.descricao.clone()),
        ("finalidades.dados", f.dados.clone()),
        ("finalidades.retencao", f.retencao.clone()),
        ("finalidades.acesso", f.acesso.clone()),
        ("finalidades.compartilhamento", f.compartilhamento.clone()),
    ];
    rsx! {
        article { class: "cartao", "data-finalidade": "{f.id}",
            div { class: "secao",
                div { class: "meio",
                    h2 { "{f.nome}" }
                    div { class: "legenda", {nome_da_base(f.base_legal)} }
                }
                if !f.ativo { span { class: "pilula p-ina", {t("finalidades.desligada")} } }
            }
            for (rotulo, valor) in linhas {
                if !valor.is_empty() {
                    div { class: "campo-lido",
                        div { class: "legenda", {t(rotulo)} }
                        div { "{valor}" }
                    }
                }
            }
            if let Some(tm) = &f.termo {
                TermoVigente { termo: tm.clone(), fuso: eu.fuso_minutos }
            }
        }
    }
}

#[component]
fn TermoVigente(termo: Termo, fuso: i32) -> Element {
    rsx! {
        div { class: "campo-lido", "data-termo-vigente": "{termo.finalidade_id}",
            div { class: "legenda",
                {t("finalidades.texto_vigente")
                    .replace("{v}", &termo.versao.to_string())
                    .replace("{quando}", &data(&termo.publicado_em, fuso))}
            }
            blockquote { class: "termo", "{termo.texto}" }
            div { class: "legenda", title: "{termo.impressao}",
                {t("finalidades.impressao").replace("{h}", &impressao_curta(&termo.impressao))}
            }
        }
    }
}

#[component]
fn NovaFinalidadeForm(recarga: Signal<Recarga>) -> Element {
    let api = use_api();
    let mut nome = use_digitado("finalidade-nova-nome", String::new);
    let base = use_digitado("finalidade-nova-base", || BaseLegal::Consentimento);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let criar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let n = NovaFinalidade {
            nome: nome().trim().to_string(),
            base_legal: base(),
            ..Default::default()
        };
        match api
            .gravar::<Finalidade, _>(Metodo::Post, "/finalidades", &n, "finalidade-nova-")
            .await
        {
            Ok(_) => recarga.write().0 += 1,
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let do_nome = e
        .as_ref()
        .and_then(|x| x.do_campo("nome").map(str::to_string));
    rsx! {
        div { class: "cartao nao-imprime", id: "nova-finalidade", style: "margin-bottom:12px",
            h2 { {t("finalidades.nova")} }
            div { class: "linha-campo",
                label { class: "campo",
                    span { {t("finalidades.nome")} }
                    input { id: "nome-nova-finalidade", value: "{nome}", oninput: move |ev| nome.set(ev.value()) }
                    if let Some(m) = do_nome { small { class: "erro-campo", "{m}" } }
                }
                EscolherBase { base, id: "base-nova-finalidade", fixa: false }
            }
            if let Some(x) = e.and_then(|x| x.sem_caixa(&["nome"])) { Falha { erro: x } }
            div { class: "acoes",
                button { class: "botao cheio", id: "criar-finalidade", disabled: enviando() || nome().trim().is_empty(), onclick: criar, {t("finalidades.criar")} }
            }
        }
    }
}

#[component]
fn EscolherBase(base: Signal<BaseLegal>, id: String, fixa: bool) -> Element {
    rsx! {
        label { class: "campo",
            span { {t("finalidades.base")} }
            select {
                id: "{id}",
                disabled: fixa,
                onchange: move |ev| {
                    if let Some(b) = BaseLegal::do_codigo(&ev.value()) {
                        base.set(b);
                    }
                },
                for b in BaseLegal::TODOS.iter().copied() {
                    option { value: b.codigo(), selected: base() == b, {nome_da_base(b)} }
                }
            }
            if fixa { small { class: "legenda", {t("finalidades.base_fixa")} } }
        }
    }
}

#[component]
fn EditorFinalidade(f: Finalidade, recarga: Signal<Recarga>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let id = f.id;
    let rev = f.rev;
    let chave = use_revisao(&format!("finalidade-{id}"), rev);
    let mut nome = use_digitado(format!("{chave}nome"), || f.nome.clone());
    let descricao = use_digitado(format!("{chave}descricao"), || f.descricao.clone());
    let dados = use_digitado(format!("{chave}dados"), || f.dados.clone());
    let base = use_digitado(format!("{chave}base"), || f.base_legal);
    let retencao = use_digitado(format!("{chave}retencao"), || f.retencao.clone());
    let acesso = use_digitado(format!("{chave}acesso"), || f.acesso.clone());
    let compartilhamento = use_digitado(format!("{chave}compartilhamento"), || {
        f.compartilhamento.clone()
    });
    let mut ativo = use_digitado(format!("{chave}ativo"), || f.ativo);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let original = (
        f.nome.clone(),
        f.descricao.clone(),
        f.dados.clone(),
        f.base_legal,
        f.retencao.clone(),
        f.acesso.clone(),
        f.compartilhamento.clone(),
        f.ativo,
    );
    let atual = (
        nome(),
        descricao(),
        dados(),
        base(),
        retencao(),
        acesso(),
        compartilhamento(),
        ativo(),
    );
    let mudou = atual != original;
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let a = AlteraFinalidade {
            nome: nome().trim().to_string(),
            descricao: descricao(),
            dados: dados(),
            base_legal: base(),
            retencao: retencao(),
            acesso: acesso(),
            compartilhamento: compartilhamento(),
            ativo: ativo(),
            rev,
        };
        match api
            .gravar::<Gravado, _>(
                Metodo::Put,
                &format!("/finalidades/{id}"),
                &a,
                format!("finalidade-{id}-"),
            )
            .await
        {
            Ok(_) => recarga.write().0 += 1,
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let erro_de = |campo: &str| {
        e.as_ref()
            .and_then(|x| x.do_campo(campo).map(str::to_string))
    };
    let campo_texto = |rotulo: &'static str,
                       campo: &'static str,
                       mut s: Signal<String>,
                       erro: Option<String>| {
        rsx! {
            label { class: "campo",
                span { {t(rotulo)} }
                textarea { "data-campo": "{campo}", rows: "2", value: "{s}", oninput: move |ev| s.set(ev.value()) }
                if let Some(m) = erro { small { class: "erro-campo", "{m}" } }
            }
        }
    };
    let consentimento = f.base_legal == BaseLegal::Consentimento && f.ativo;
    rsx! {
        article { class: "cartao", id: "finalidade-{id}", "data-finalidade": "{id}",
            div { class: "secao",
                div { class: "meio",
                    h2 { "{f.nome}" }
                    div { class: "legenda", {nome_da_base(f.base_legal)} }
                }
                if !f.ativo { span { class: "pilula p-ina", {t("finalidades.desligada")} } }
            }
            div { class: "nao-imprime",
                label { class: "campo",
                    span { {t("finalidades.nome")} }
                    input { "data-campo": "nome", value: "{nome}", oninput: move |ev| nome.set(ev.value()) }
                    if let Some(m) = erro_de("nome") { small { class: "erro-campo", "{m}" } }
                }
                EscolherBase { base, id: "base-{id}", fixa: f.base_fixa }
                if let Some(m) = erro_de("base_legal") { small { class: "erro-campo", "{m}" } }
                {campo_texto("finalidades.descricao", "descricao", descricao, erro_de("descricao"))}
                {campo_texto("finalidades.dados", "dados", dados, erro_de("dados"))}
                {campo_texto("finalidades.retencao", "retencao", retencao, erro_de("retencao"))}
                {campo_texto("finalidades.acesso", "acesso", acesso, erro_de("acesso"))}
                {campo_texto("finalidades.compartilhamento", "compartilhamento", compartilhamento, erro_de("compartilhamento"))}
                if f.sistema.is_none() {
                    label { class: "marcar",
                        input { r#type: "checkbox", "data-ativa": "{id}", checked: ativo(), onchange: move |ev| ativo.set(ev.checked()) }
                        {t("finalidades.ativa")}
                    }
                }
                if let Some(x) = e.clone().and_then(|x| x.sem_caixa(&["acesso", "base_legal", "compartilhamento", "dados", "descricao", "nome", "retencao"])) { Falha { erro: x } }
                div { class: "acoes",
                    button { class: "botao cheio", "data-salvar-finalidade": "{id}", disabled: enviando() || !mudou, onclick: salvar, {t("finalidades.salvar")} }
                }
            }
            // na impressao, o registro sai como texto (os campos de edicao ficam de fora)
            div { class: "so-imprime",
                for (rotulo, valor) in [
                    ("finalidades.descricao", f.descricao.clone()),
                    ("finalidades.dados", f.dados.clone()),
                    ("finalidades.retencao", f.retencao.clone()),
                    ("finalidades.acesso", f.acesso.clone()),
                    ("finalidades.compartilhamento", f.compartilhamento.clone()),
                ] {
                    if !valor.is_empty() {
                        div { class: "campo-lido", div { class: "legenda", {t(rotulo)} } div { "{valor}" } }
                    }
                }
            }
            if let Some(tm) = &f.termo {
                TermoVigente { termo: tm.clone(), fuso: eu.fuso_minutos }
            } else if consentimento {
                div { class: "aviso", "data-sem-texto": "{id}", role: "status", {t("finalidades.sem_texto")} }
            }
            if consentimento {
                PublicarTermo { finalidade_id: id, versao_atual: f.termo.as_ref().map_or(0, |x| x.versao), recarga }
                if f.termo.as_ref().is_some_and(|x| x.versao > 1) {
                    Versoes { finalidade_id: id }
                }
            }
        }
    }
}

#[component]
fn PublicarTermo(finalidade_id: i64, versao_atual: i64, recarga: Signal<Recarga>) -> Element {
    let api = use_api();
    let mut texto = use_digitado(format!("termo-{finalidade_id}-texto"), String::new);
    let mut pede_renovar = use_digitado(format!("termo-{finalidade_id}-renovar"), || false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let publicar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let n = NovoTermo {
            texto: texto(),
            pede_renovar: pede_renovar(),
            versao_atual,
        };
        match api
            .gravar::<Termo, _>(
                Metodo::Post,
                &format!("/finalidades/{finalidade_id}/termos"),
                &n,
                format!("termo-{finalidade_id}-"),
            )
            .await
        {
            Ok(_) => recarga.write().0 += 1,
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let do_texto = e
        .as_ref()
        .and_then(|x| x.do_campo("texto").map(str::to_string));
    rsx! {
        div { class: "nao-imprime", "data-publicar": "{finalidade_id}",
            label { class: "campo",
                span { if versao_atual == 0 { {t("finalidades.primeiro_texto")} } else { {t("finalidades.novo_texto")} } }
                textarea { "data-novo-texto": "{finalidade_id}", rows: "3", placeholder: t("finalidades.texto_dica"), value: "{texto}", oninput: move |ev| texto.set(ev.value()) }
                if let Some(m) = do_texto { small { class: "erro-campo", "{m}" } }
            }
            if versao_atual > 0 {
                label { class: "marcar",
                    input { r#type: "checkbox", "data-pede-renovar": "{finalidade_id}", checked: pede_renovar(), onchange: move |ev| pede_renovar.set(ev.checked()) }
                    {t("finalidades.pede_renovar")}
                }
            }
            p { class: "legenda", {t("finalidades.publicar_explica")} }
            if let Some(x) = e.and_then(|x| x.sem_caixa(&["texto"])) { Falha { erro: x } }
            div { class: "acoes",
                button { class: "botao", "data-publicar-texto": "{finalidade_id}", disabled: enviando() || texto().trim().is_empty(), onclick: publicar, {t("finalidades.publicar")} }
            }
        }
    }
}

#[component]
fn Versoes(finalidade_id: i64) -> Element {
    let api = use_api();
    let eu = use_eu();
    let lista = use_resource(move || async move {
        api.ler::<Vec<Termo>>(&format!("/finalidades/{finalidade_id}/termos"))
            .await
    });
    let estado = lista.read().clone();
    let fuso = eu.fuso_minutos;
    match estado {
        None => rsx! { p { class: "suave", {t("geral.carregando")} } },
        Some(Err(e)) => rsx! { Falha { erro: e } },
        // na tela, fechadas; na impressao, todas abertas (o registro impresso leva cada versao)
        Some(Ok(v)) => rsx! {
            details { class: "nao-imprime", "data-versoes": "{finalidade_id}",
                summary { class: "legenda", {t("finalidades.versoes")} }
                ListaVersoes { v: v.clone(), fuso }
            }
            div { class: "so-imprime",
                div { class: "legenda", {t("finalidades.versoes")} }
                ListaVersoes { v, fuso }
            }
        },
    }
}

#[component]
fn ListaVersoes(v: Vec<Termo>, fuso: i32) -> Element {
    rsx! {
        for tm in v.into_iter().skip(1) {
            div { class: "campo-lido", key: "{tm.id}",
                div { class: "legenda",
                    {t("finalidades.versao_de")
                        .replace("{v}", &tm.versao.to_string())
                        .replace("{quando}", &data(&tm.publicado_em, fuso))}
                    if tm.pede_renovar { " · " {t("finalidades.pediu_renovar")} }
                }
                blockquote { class: "termo", "{tm.texto}" }
                div { class: "legenda", title: "{tm.impressao}",
                    {t("finalidades.impressao").replace("{h}", &impressao_curta(&tm.impressao))}
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn registro(acao: Acao) -> Registro {
        Registro {
            id: 1,
            finalidade_id: 2,
            finalidade_nome: "Marketing".into(),
            acao,
            canal: Canal::Telefone,
            motivo: None,
            termo_versao: Some(3),
            entrada_id: None,
            em: "2026-11-27T15:00:00Z".into(),
            usuario_nome: "Ana".into(),
        }
    }

    #[test]
    fn resumo_do_conceder_tem_canal_versao_e_quem() {
        let s = resumo_do_registro(&registro(Acao::Concede), -180);
        assert!(
            s.contains("telefone") && s.contains('3') && s.contains("Ana"),
            "{s}"
        );
    }

    #[test]
    fn resumo_do_revogar_tem_o_motivo_e_nao_a_versao() {
        let mut r = registro(Acao::Revoga);
        r.termo_versao = None;
        r.motivo = Some(MotivoRevogacao::Descadastro);
        r.usuario_nome = String::new();
        let s = resumo_do_registro(&r, -180);
        assert!(
            s.contains(&nome_do_motivo(MotivoRevogacao::Descadastro)),
            "{s}"
        );
        assert!(!s.contains("versão"), "{s}");
    }

    #[test]
    fn todo_codigo_tem_nome_na_tela() {
        for b in BaseLegal::TODOS {
            assert!(!nome_da_base(*b).starts_with("base."), "{b:?}");
        }
        for c in Canal::TODOS {
            assert!(!nome_do_canal(*c).starts_with("canal."), "{c:?}");
        }
        for m in MotivoRevogacao::TODOS {
            assert!(!nome_do_motivo(*m).starts_with("revogacao."), "{m:?}");
        }
        for e in EstadoConsentimento::TODOS {
            assert!(!nome_do_estado(*e).starts_with("consentimento."), "{e:?}");
        }
    }

    #[test]
    fn so_o_concedido_e_verde() {
        assert_eq!(classe_do_estado(EstadoConsentimento::Concedido), "p-cli");
        for e in [
            EstadoConsentimento::Nunca,
            EstadoConsentimento::Revogado,
            EstadoConsentimento::Renovar,
        ] {
            assert_ne!(classe_do_estado(e), "p-cli");
        }
    }

    #[test]
    fn detalhe_do_evento_na_linha_do_tempo() {
        let d = json!({"finalidade": "Marketing", "versao": 2, "canal": "formulario"});
        let s = detalhe_do_evento(&d).unwrap();
        assert!(s.starts_with("Marketing") && s.contains('2'), "{s}");
        assert_eq!(detalhe_do_evento(&json!({})), None);
    }

    #[test]
    fn impressao_curta_tem_16_caracteres() {
        assert_eq!(impressao_curta(&"a".repeat(64)).len(), 16);
    }
}
