// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os canais de entrada: o formulario do site e a integracao com outro sistema.
//!
//! Todo canal nasce desligado. O formulario mostra o link e o trecho para colar no site (e a lista de sites que
//! podem mostra-lo dentro da pagina); o outro sistema mostra o endereco, o formato da assinatura e o segredo, que
//! aparece uma vez so' (ao criar e ao girar). O botao Testar passa um envio de exemplo pelo mesmo caminho de um de
//! verdade, sem gravar nada.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::entrada::{
    AlteraOrigem, NovaOrigem, Origem, OrigemCriada, SegredoGirado, TesteCanal, TipoOrigem,
};
use crm360_tipos::pessoa::{Gravado, Revisao};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::confirmar::Confirmar;
use crate::digitado::{use_digitado, use_revisao};
use crate::entrar::Falha;
use crate::segredo::{Dono, Segredo, SegredoNovo, Segredos};
use crate::textos::t;
use crate::{use_eu, Catalogo, Rota};

/// O endereco deste servidor, como quem esta fora o ve (`https://crm.exemplo.com.br`): a origem da pagina no
/// navegador, o servidor pareado no aplicativo.
pub(crate) fn base() -> String {
    // no teste nao ha' servidor: o endereco de quando ele roda na propria maquina
    crate::plataforma::endereco_do_servidor().unwrap_or_else(|| "http://127.0.0.1:8360".into())
}

/// O link do formulario.
pub(crate) fn endereco_do_formulario(base: &str, chave: &str) -> String {
    format!("{}/f/{chave}", base.trim_end_matches('/'))
}

/// O endereco que o outro sistema chama.
pub(crate) fn endereco_do_webhook(base: &str, chave: &str) -> String {
    format!(
        "{}/api/v1/entrada/webhook/{chave}",
        base.trim_end_matches('/')
    )
}

/// O trecho para colar na pagina do site: o formulario dentro de um quadro.
pub(crate) fn trecho_para_colar(base: &str, chave: &str, nome: &str) -> String {
    let mut titulo = String::with_capacity(nome.len());
    for c in nome.chars() {
        match c {
            '&' => titulo.push_str("&amp;"),
            '"' => titulo.push_str("&quot;"),
            '<' => titulo.push_str("&lt;"),
            '>' => titulo.push_str("&gt;"),
            c if c.is_control() => titulo.push(' '),
            c => titulo.push(c),
        }
    }
    format!(
        "<iframe src=\"{}\" title=\"{titulo}\" style=\"width:100%;min-height:860px;border:0\" loading=\"lazy\"></iframe>",
        endereco_do_formulario(base, chave)
    )
}

/// Os sites digitados (um por linha) como lista.
pub(crate) fn sites_do_texto(texto: &str) -> Vec<String> {
    texto
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// O nome do tipo de canal.
pub(crate) fn nome_do_tipo(t_: TipoOrigem) -> &'static str {
    match t_ {
        TipoOrigem::Formulario => t("canais.tipo.formulario"),
        TipoOrigem::Webhook => t("canais.tipo.webhook"),
    }
}

/// Muda a cada canal criado ou gravado: a lista rele.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Recarga(u32);

#[component]
pub(crate) fn Canais() -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_signal(Recarga::default);
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Vec<Origem>>("/canais").await
    });
    let pode = eu.perfil.pode(Permissao::EntradaConfigurar);
    // a versao vigente do texto de marketing (o canal so' diz se pede; o texto e' o da finalidade)
    let finalidades = use_resource(move || async move {
        // rele junto com a lista: o texto pode ter sido publicado depois que a tela abriu
        let _ = recarga();
        if !pode {
            return Ok(Vec::new());
        }
        api.ler::<Vec<crm360_tipos::consentimento::Finalidade>>("/finalidades")
            .await
            .map_err(|e| api.faltou(e))
    });
    let marketing = finalidades
        .read()
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .and_then(|v| v.iter().find(|f| f.sistema.as_deref() == Some("marketing")))
        .and_then(|f| f.termo.as_ref().map(|t| t.versao));
    if !pode {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("canais.sem_acesso")} }
            }
        };
    }
    let estado = lista.read().clone();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("canais.titulo")} }
                p { class: "suave", {t("canais.explica")} }
            }
            div { class: "acoes",
                if eu.perfil.pode(Permissao::IntegracaoGerir) {
                    Link { class: "botao contorno pequeno", id: "ir-avisos", to: Rota::Avisos {}, {t("canais.avisos")} }
                Link { class: "botao contorno pequeno", id: "ir-consulta", to: Rota::ConsultaExterna {}, {t("canais.consulta")} }
                Link { class: "botao contorno pequeno", id: "ir-email", to: Rota::ServidorDeEmail {}, {t("canais.email")} }
                }
                Link { class: "botao contorno pequeno", id: "voltar-entradas", to: Rota::Entradas {}, {t("canais.voltar")} }
            }
        }
        NovoCanal { recarga }
        match estado {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(v)) => rsx! {
                if v.is_empty() {
                    div { class: "cartao vazio", id: "sem-canais", p { class: "suave", {t("canais.nenhum")} } }
                }
                div { class: "grade", id: "canais",
                    for o in v {
                        EditorCanal { key: "{o.id}-{o.rev}", o, marketing, recarga }
                    }
                }
            },
        }
    }
}

#[component]
fn NovoCanal(recarga: Signal<Recarga>) -> Element {
    let api = use_api();
    let mut tipo = use_signal(|| TipoOrigem::Formulario);
    let mut nome = use_digitado("canal-novo-nome", String::new);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut segredos = use_context::<Signal<Segredos>>();
    let mut enviando = use_signal(|| false);
    let criar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let n = NovaOrigem {
            tipo: tipo(),
            nome: nome().trim().to_string(),
            ..NovaOrigem::default()
        };
        match api
            .enviar_e::<OrigemCriada, _>(Metodo::Post, "/canais", &n, move |c| {
                api.esquecer_digitado("canal-novo-");
                if !c.segredo.is_empty() {
                    let novo = SegredoNovo {
                        nome: c.origem.nome.clone(),
                        segredo: c.segredo.clone(),
                        anterior_ate: None,
                    };
                    segredos.write().0.insert(Dono::Canal(c.origem.id), novo);
                }
            })
            .await
        {
            Ok(_) => {
                nome.set(String::new());
                recarga.write().0 += 1;
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let erro_nome = e
        .as_ref()
        .and_then(|x| x.do_campo("nome").map(str::to_string));
    rsx! {
        div { class: "cartao", id: "novo-canal", style: "margin-bottom:12px",
            h2 { {t("canais.novo")} }
            div { class: "chips", role: "radiogroup", "aria-label": t("canais.tipo"),
                for x in [TipoOrigem::Formulario, TipoOrigem::Webhook] {
                    button {
                        class: if tipo() == x { "chip ativo" } else { "chip" },
                        role: "radio",
                        "data-tipo-canal": "{x.codigo()}",
                        "aria-checked": if tipo() == x { "true" } else { "false" },
                        onclick: move |_| tipo.set(x),
                        {nome_do_tipo(x)}
                    }
                }
            }
            div { class: "linha-campo",
                label { class: "campo",
                    span { {t("canais.nome")} }
                    input {
                        id: "novo-canal-nome",
                        placeholder: t("canais.nome_dica"),
                        value: "{nome}",
                        oninput: move |ev| nome.set(ev.value()),
                    }
                    if let Some(m) = erro_nome { small { class: "erro-campo", "{m}" } }
                }
                button {
                    class: "botao cheio",
                    id: "criar-canal",
                    disabled: enviando() || nome().trim().is_empty(),
                    onclick: criar,
                    {t("canais.criar")}
                }
            }
            p { class: "legenda", {t("canais.nasce_desligado")} }
            if let Some(x) = e.filter(|x| x.campos.is_empty()) { Falha { erro: x } }
            for (dono, s) in segredos.read().recentes(true) {
                Segredo { key: "{dono:?}", dono, s }
            }
        }
    }
}

#[component]
fn EditorCanal(o: Origem, marketing: Option<i64>, recarga: Signal<Recarga>) -> Element {
    let api = use_api();
    let catalogo = use_context::<Signal<Catalogo>>();
    let id = o.id;
    // girar o segredo muda a revisao sem reler a lista (relida, o que se digitou no cartao sumiria)
    let mut rev = use_signal(|| o.rev);
    let chave = use_revisao(&format!("canal-{id}"), o.rev);
    let mut nome = use_digitado(format!("{chave}nome"), || o.nome.clone());
    let mut ativo = use_digitado(format!("{chave}ativo"), || o.ativo);
    let mut pede = use_digitado(format!("{chave}pede"), || o.pede_marketing);
    let mut sites = use_digitado(format!("{chave}sites"), || o.sites.join("\n"));
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut teste = use_signal(|| None::<TesteCanal>);
    let mut segredos = use_context::<Signal<Segredos>>();
    let girado = segredos.read().girado(Dono::Canal(id));
    let mut girando = use_signal(|| false);
    let nome_de_agora = o.nome.clone();
    let mut enviando = use_signal(|| false);
    let original = (
        o.nome.clone(),
        o.ativo,
        o.pede_marketing,
        o.sites.join("\n"),
    );
    let mudou = (nome(), ativo(), pede(), sites()) != original;

    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let a = AlteraOrigem {
            nome: nome().trim().to_string(),
            ativo: ativo(),
            pede_marketing: pede(),
            sites: sites_do_texto(&sites()),
            rev: rev(),
        };
        match api
            .gravar::<Gravado, _>(
                Metodo::Put,
                &format!("/canais/{id}"),
                &a,
                format!("canal-{id}-"),
            )
            .await
        {
            Ok(_) => recarga.write().0 += 1,
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let testar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        teste.set(None);
        match api
            .enviar::<TesteCanal, _>(Metodo::Post, &format!("/canais/{id}/testar"), &())
            .await
        {
            Ok(r) => teste.set(Some(r)),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let girar = move |_| {
        let nome = nome_de_agora.clone();
        async move {
            if enviando() {
                return;
            }
            enviando.set(true);
            erro.set(None);
            let gravou = move |g: &SegredoGirado| {
                let novo = SegredoNovo {
                    nome,
                    segredo: g.segredo.clone(),
                    anterior_ate: Some(g.anterior_ate.clone()),
                };
                segredos.write().0.insert(Dono::Canal(id), novo);
            };
            match api
                .enviar_e::<SegredoGirado, _>(
                    Metodo::Post,
                    &format!("/canais/{id}/segredo"),
                    &Revisao { rev: rev() },
                    gravou,
                )
                .await
            {
                Ok(g) => rev.set(g.rev),
                Err(e) => erro.set(Some(e)),
            }
            girando.set(false);
            enviando.set(false);
        }
    };

    let b = base();
    let e = erro();
    let erro_de = |campo: &str| {
        e.as_ref()
            .and_then(|x| x.do_campo(campo).map(str::to_string))
    };
    // o erro de um site aponta a linha (`sites.2`)
    let erro_sites = e.as_ref().and_then(|x| {
        x.campos
            .iter()
            .find(|c| c.campo.starts_with("sites"))
            .map(|c| c.mensagem.clone())
    });
    let geral = e.clone().filter(|x| x.campos.is_empty());
    let cat = catalogo.read().clone();
    let formulario = o.tipo == TipoOrigem::Formulario;
    rsx! {
        article { class: "cartao canal", id: "canal-{id}", "data-canal": "{id}",
            div { class: "secao",
                div { class: "meio",
                    b { class: "nome-canal", "{o.nome}" }
                    div { class: "legenda", {nome_do_tipo(o.tipo)} " · " {t("canais.novas").replace("{n}", &o.novas.to_string())} }
                }
                span { class: if o.ativo { "pilula p-cli" } else { "pilula p-ina" }, "data-situacao": "{id}",
                    if o.ativo { {t("canais.recebendo")} } else { {t("canais.desligado")} }
                }
            }
            if formulario {
                div { class: "campo",
                    span { {t("canais.link")} }
                    a { class: "link quebra", href: "{endereco_do_formulario(&b, &o.chave)}", target: "_blank", rel: "noopener", "data-endereco": "{id}",
                        {endereco_do_formulario(&b, &o.chave)}
                    }
                    if crate::plataforma::COMPARTILHA {
                        button {
                            class: "botao contorno pequeno",
                            "data-compartilhar": "{id}",
                            onclick: {
                                let link = endereco_do_formulario(&b, &o.chave);
                                move |_| { crate::plataforma::compartilhar(t("canais.compartilhar_titulo"), &link); }
                            },
                            {t("canais.compartilhar")}
                        }
                    }
                }
                label { class: "campo",
                    span { {t("canais.trecho")} }
                    textarea { class: "codigo", readonly: true, rows: "3", "data-trecho": "{id}",
                        value: "{trecho_para_colar(&b, &o.chave, &o.nome)}",
                    }
                }
            } else {
                div { class: "campo",
                    span { {t("canais.endereco_webhook")} }
                    code { class: "copiar", "data-endereco": "{id}", {endereco_do_webhook(&b, &o.chave)} }
                    p { class: "legenda", {t("canais.como_assinar")} }
                }
            }
            label { class: "marcar",
                input { r#type: "checkbox", "data-ligado": "{id}", checked: ativo(), onchange: move |ev| ativo.set(ev.checked()) }
                {t("canais.ligado")}
            }
            label { class: "campo",
                span { {t("canais.nome")} }
                input { "data-nome-canal": "{id}", value: "{nome}", oninput: move |ev| nome.set(ev.value()) }
                if let Some(m) = erro_de("nome") { small { class: "erro-campo", "{m}" } }
            }
            label { class: "marcar",
                input { r#type: "checkbox", "data-pede-marketing": "{id}", checked: pede(), onchange: move |ev| pede.set(ev.checked()) }
                {t("canais.pede_marketing")}
            }
            small { class: "legenda", "data-legenda-marketing": "{id}",
                match marketing {
                    Some(v) => t("canais.marketing_versao").replace("{v}", &v.to_string()),
                    None => t("canais.marketing_sem_texto").to_string(),
                }
                " "
                Link { class: "link", to: Rota::Finalidades {}, {t("canais.ver_finalidades")} }
            }
            if formulario {
                label { class: "campo",
                    span { {t("canais.sites")} }
                    textarea { "data-sites": "{id}", rows: "2", placeholder: "https://www.exemplo.com.br", value: "{sites}", oninput: move |ev| sites.set(ev.value()) }
                    small { class: "legenda", {t("canais.sites_explica")} }
                    if let Some(m) = erro_sites { small { class: "erro-campo", "data-erro-sites": "{id}", "{m}" } }
                }
            }
            if let Some(x) = geral { Falha { erro: x } }
            if let Some(r) = teste() {
                div { class: if r.ok { "aviso ok" } else { "aviso" }, "data-resultado-teste": "{id}", role: "status", {cat.texto(&r.codigo)} }
            }
            if let Some(s) = girado.clone() {
                Segredo { dono: Dono::Canal(id), s }
            }
            div { class: "acoes",
                button { class: "botao cheio", "data-salvar-canal": "{id}", disabled: enviando() || !mudou, onclick: salvar, {t("canais.salvar")} }
                button { class: "botao", "data-testar-canal": "{id}", disabled: enviando(), onclick: testar, {t("canais.testar")} }
                if !formulario {
                    button { class: "botao", "data-girar": "{id}", disabled: enviando() || girado.is_some() || girando(), onclick: move |_| girando.set(true), {t("canais.girar")} }
                }
            }
            if girando() {
                Confirmar {
                    marca: "segredo-{id}",
                    pergunta: t("segredo.girar_pergunta").replace("{nome}", &o.nome),
                    sim: t("canais.girar"),
                    ocupado: enviando(),
                    desistiu: move |_| girando.set(false),
                    confirmou: girar,
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn enderecos_do_canal_saem_da_base_sem_barra_dupla() {
        assert_eq!(
            endereco_do_formulario("https://crm.exemplo.com.br/", "ab12"),
            "https://crm.exemplo.com.br/f/ab12"
        );
        assert_eq!(
            endereco_do_webhook("https://crm.exemplo.com.br", "ab12"),
            "https://crm.exemplo.com.br/api/v1/entrada/webhook/ab12"
        );
    }

    #[test]
    fn o_trecho_para_colar_nao_quebra_com_aspas_no_nome() {
        let t = trecho_para_colar(
            "https://crm.exemplo.com.br",
            "ab12",
            "Loja \"Boa\" <x> & Cia\nCentro",
        );
        assert!(
            t.starts_with(
                "<iframe src=\"https://crm.exemplo.com.br/f/ab12\" title=\"Loja &quot;Boa&quot; &lt;x&gt; &amp; Cia Centro\""
            ),
            "{t}"
        );
        assert!(t.ends_with("></iframe>"));
    }

    #[test]
    fn sites_um_por_linha_sem_linha_vazia() {
        assert_eq!(
            sites_do_texto(" https://a.exemplo.com.br \n\n https://b.exemplo.com.br\r\n"),
            vec!["https://a.exemplo.com.br", "https://b.exemplo.com.br"]
        );
        assert!(sites_do_texto("  \n").is_empty());
    }

    #[test]
    fn todo_tipo_tem_nome() {
        for x in [TipoOrigem::Formulario, TipoOrigem::Webhook] {
            assert!(!nome_do_tipo(x).starts_with("canais."));
        }
    }
}
