// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O servidor de e-mail (SMTP) que manda os avisos: o administrador preenche, testa a conexao, manda um e-mail de
//! teste para si mesmo e liga. A senha so' entra: a tela sabe se ha' uma gravada, nunca qual.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::email::{
    servidor_normalizado, AvisoEmail, ConfigEmail, EstadoAviso, PreferenciaAvisos, SalvaEmail,
    SalvaPreferenciaAvisos, Seguranca, TesteEmail, TipoAviso,
};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo, ILEGIVEL};
use crate::digitado::{use_digitado, use_revisao};
use crate::entrar::Falha;
use crate::textos::t;
use crate::{use_eu, Catalogo, Rota};

/// Ao trocar a cifra: a porta que era a de costume da outra cifra (ou vazia) vira a de costume da nova; uma porta
/// escolhida a mao fica.
pub(crate) fn porta_ao_trocar(nova: Seguranca, porta: u16) -> u16 {
    let de_costume = Seguranca::TODOS.iter().any(|s| s.porta_padrao() == porta);
    if porta == 0 || de_costume {
        nova.porta_padrao()
    } else {
        porta
    }
}

/// A senha que vai no pedido: apagar = vazia; digitada = ela; nada = ausente (mantem a gravada). Refazendo o que nao
/// se le, nao ha' gravada para manter: nada = vazia (servidor sem senha).
pub(crate) fn senha_do_pedido(apagar: bool, refazendo: bool, digitada: &str) -> Option<String> {
    if apagar {
        Some(String::new())
    } else if digitada.is_empty() {
        refazendo.then(String::new)
    } else {
        Some(digitada.to_string())
    }
}

/// O servidor digitado nao e' o gravado: a senha gravada nao serve para ele (o servidor recusaria o pedido sem senha).
pub(crate) fn outro_servidor(digitado: &str, gravado: &str) -> bool {
    digitado.trim() != gravado && servidor_normalizado(digitado).as_deref() != Some(gravado)
}

/// O pedido tem mudanca em relacao ao gravado (a senha pendente conta).
pub(crate) fn mudou(p: &SalvaEmail, g: &ConfigEmail) -> bool {
    p.senha.is_some()
        || p.ligado != g.ligado
        || p.servidor.trim() != g.servidor
        || p.porta != g.porta
        || p.seguranca != g.seguranca
        || p.usuario.trim() != g.usuario
        || p.remetente.trim() != g.remetente
        || p.nome_remetente.trim() != g.nome_remetente
        || p.hora_resumo != g.hora_resumo
        || p.endereco.trim().trim_end_matches('/') != g.endereco
}

/// A frase do resultado do Testar ou do e-mail de teste: o texto do codigo, o numero da resposta quando o servidor
/// recusou e, no e-mail de teste, para onde foi.
pub(crate) fn frase_do_resultado(r: &TesteEmail, catalogo: &Catalogo) -> String {
    let mut f = catalogo.texto(&r.codigo);
    if let Some(n) = r.resposta {
        f.push_str(&t("email_cfg.resposta").replace("{n}", &n.to_string()));
    }
    if !r.para.is_empty() {
        f.push(' ');
        f.push_str(&t("email_cfg.para").replace("{para}", &r.para));
    }
    f
}

/// Por que nenhum aviso vai chegar (servidor desligado, cadastro sem e-mail), ou nada.
pub(crate) fn por_que_nao_chega(p: &PreferenciaAvisos) -> Option<&'static str> {
    if !p.servidor_ligado {
        Some(t("email_pref.servidor_desligado"))
    } else if p.email.is_none() {
        Some(t("email_pref.sem_email"))
    } else {
        None
    }
}

pub(crate) fn nome_do_tipo(tipo: TipoAviso) -> &'static str {
    match tipo {
        TipoAviso::Lead => t("email_pref.lead"),
        TipoAviso::Resumo => t("email_pref.resumo"),
    }
}

pub(crate) fn nome_do_estado(e: EstadoAviso) -> &'static str {
    match e {
        EstadoAviso::Pendente => t("email_avisos.pendente"),
        EstadoAviso::Enviando => t("email_avisos.enviando"),
        EstadoAviso::Enviado => t("email_avisos.enviado"),
        EstadoAviso::Falhou => t("email_avisos.falhou"),
        EstadoAviso::Cancelado => t("email_avisos.cancelado"),
    }
}

/// Os ultimos avisos por e-mail (para o administrador ver se estao saindo e por que nao).
#[component]
fn UltimosAvisos() -> Element {
    let api = use_api();
    let eu = use_eu();
    let catalogo = use_context::<Signal<Catalogo>>();
    let mut recarga = use_signal(|| 0u32);
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Vec<AvisoEmail>>("/email/avisos").await
    });
    let estado = lista.read().clone();
    rsx! {
        section { class: "cartao", id: "email-avisos",
            div { class: "cabeca quebra",
                h2 { {t("email_avisos.titulo")} }
                button { r#type: "button", class: "botao contorno pequeno", id: "email-avisos-recarregar",
                    onclick: move |_| recarga += 1, {t("email_avisos.recarregar")} }
            }
            match estado {
                None => rsx! { p { class: "suave", {t("geral.carregando")} } },
                Some(Err(e)) => rsx! { Falha { erro: e } },
                Some(Ok(v)) if v.is_empty() => rsx! { p { class: "suave", id: "email-avisos-vazio", {t("email_avisos.vazio")} } },
                Some(Ok(v)) => rsx! {
                    ul { class: "lista-simples",
                        for a in v {
                            li { key: "{a.id}", "data-estado": a.estado.codigo(), "data-tipo": a.tipo.codigo(),
                                b { {nome_do_tipo(a.tipo)} }
                                " · {a.usuario} · "
                                span { {nome_do_estado(a.estado)} }
                                if a.tentativas > 0 { " · {a.tentativas}x" }
                                if !a.codigo.is_empty() {
                                    small { class: "legenda", " {catalogo.read().texto(&a.codigo)}" }
                                }
                                small { class: "legenda", " {crate::formato::data(&a.criado_em, eu.fuso_minutos)} {crate::formato::hora(&a.criado_em, eu.fuso_minutos)}" }
                            }
                        }
                    }
                },
            }
        }
    }
}

/// Os avisos por e-mail de quem esta logado (Minhas preferencias): cada um liga e desliga os seus.
#[component]
pub(crate) fn MeusAvisos() -> Element {
    let api = use_api();
    let estado =
        use_resource(move || async move { api.ler::<PreferenciaAvisos>("/eu/avisos").await });
    let atual = estado.read().clone();
    rsx! {
        section { class: "cartao", id: "pref-avisos",
            h2 { {t("email_pref.titulo")} }
            match atual {
                None => rsx! { p { class: "suave", {t("geral.carregando")} } },
                Some(Err(e)) => rsx! { Falha { erro: e } },
                Some(Ok(p)) => rsx! { EditorMeusAvisos { p } },
            }
        }
    }
}

#[component]
fn EditorMeusAvisos(p: PreferenciaAvisos) -> Element {
    let api = use_api();
    let mut lead = use_signal(|| p.lead);
    let mut resumo = use_signal(|| p.resumo);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut gravado = use_signal(|| false);
    let mut no_servidor = use_signal(|| (p.lead, p.resumo));
    let mut enviando = use_signal(|| false);
    // a caixa muda na hora e vai um pedido de cada vez: o clique feito com um pedido no ar segue no proximo, entao a
    // resposta velha nunca fica por cima da nova
    let mut gravar = move |novo_lead: bool, novo_resumo: bool| {
        lead.set(novo_lead);
        resumo.set(novo_resumo);
        erro.set(None);
        gravado.set(false);
        if enviando() {
            return;
        }
        enviando.set(true);
        spawn(async move {
            loop {
                let pedido = SalvaPreferenciaAvisos {
                    lead: lead(),
                    resumo: resumo(),
                };
                match api
                    .enviar::<PreferenciaAvisos, _>(Metodo::Put, "/eu/avisos", &pedido)
                    .await
                {
                    Ok(g) => {
                        no_servidor.set((g.lead, g.resumo));
                        if (lead(), resumo()) != (pedido.lead, pedido.resumo) {
                            continue;
                        }
                        lead.set(g.lead);
                        resumo.set(g.resumo);
                        gravado.set(true);
                    }
                    Err(e) => {
                        // o que nao gravou nao fica marcado na tela
                        let (l, r) = no_servidor();
                        lead.set(l);
                        resumo.set(r);
                        erro.set(Some(e));
                    }
                }
                break;
            }
            enviando.set(false);
        });
    };
    let hora = format!("{:02}:00", p.hora_resumo);
    rsx! {
        p { class: "suave", {t("email_pref.explica")} }
        if let Some(m) = por_que_nao_chega(&p) {
            p { class: "aviso", id: "pref-avisos-nao-chega", role: "status", {m} }
        } else if let Some(e) = &p.email {
            p { class: "legenda", id: "pref-avisos-para", {t("email_pref.para").replace("{email}", e)} }
        }
        if p.pode_lead {
            label { class: "marcar",
                input { r#type: "checkbox", id: "pref-aviso-lead", checked: lead(),
                    onchange: move |ev| gravar(ev.checked(), resumo()) }
                span { {t("email_pref.lead_explica")} }
            }
        }
        label { class: "marcar",
            input { r#type: "checkbox", id: "pref-aviso-resumo", checked: resumo(),
                onchange: move |ev| gravar(lead(), ev.checked()) }
            span { {t("email_pref.resumo_explica").replace("{hora}", &hora)} }
        }
        if let Some(e) = erro() { Falha { erro: e } }
        if gravado() {
            p { class: "t-informacao", id: "pref-avisos-gravado", role: "status", {t("email_pref.gravado")} }
        }
    }
}

fn nome_da_seguranca(s: Seguranca) -> &'static str {
    match s {
        Seguranca::Tls => t("email_cfg.seguranca.tls"),
        Seguranca::Starttls => t("email_cfg.seguranca.starttls"),
    }
}

#[component]
pub(crate) fn ServidorDeEmail() -> Element {
    let api = use_api();
    let eu = use_eu();
    // fora do editor: depois de um conflito ele nasce de novo com o gravado, e a pessoa ainda le o porque
    let (recarga, erro) = (use_signal(|| 0u32), use_signal(|| None::<ErroApi>));
    // a revisao que acabou de ser gravada: o aviso aparece no formulario ja' montado sobre ela
    let ok = use_signal(|| None::<i64>);
    // a resposta do Salvar ja' e' o gravado: vale sem reler, e a leitura que falhasse depois pareceria falha de gravar
    let gravado = use_signal(|| None::<ConfigEmail>);
    let config = use_resource(move || async move {
        recarga();
        api.ler::<ConfigEmail>("/email/config").await
    });
    if !eu.perfil.pode(Permissao::IntegracaoGerir) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("email_cfg.sem_acesso")} }
            }
        };
    }
    let estado = match gravado() {
        Some(c) => Some(Ok(c)),
        None => config.read().clone(),
    };
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("email_cfg.titulo")} }
                p { class: "suave", {t("email_cfg.explica")} }
            }
            Link { class: "botao contorno pequeno", id: "voltar-canais", to: Rota::Canais {}, {t("avisos.voltar")} }
        }
        match estado {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) if e.codigo == ILEGIVEL => rsx! {
                div { class: "cartao", Falha { erro: e } p { class: "legenda", {t("geral.refazer_config")} } }
                EditorEmail { c: ConfigEmail::default(), refazer: true, recarga, erro, ok, gravado }
            },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(c)) => rsx! {
                for c in [c] {
                    EditorEmail { key: "{c.rev}", c, refazer: false, recarga, erro, ok, gravado }
                }
            },
        }
        UltimosAvisos {}
    }
}

#[component]
fn EditorEmail(
    c: ConfigEmail,
    refazer: bool,
    recarga: Signal<u32>,
    erro: Signal<Option<ErroApi>>,
    ok: Signal<Option<i64>>,
    gravado: Signal<Option<ConfigEmail>>,
) -> Element {
    let api = use_api();
    crate::folha::use_foco_no_erro("email-config", erro);
    let chave = use_revisao("email", c.rev);
    let catalogo = use_context::<Signal<Catalogo>>();
    let mut ligado = use_digitado(format!("{chave}ligado"), || c.ligado);
    let mut servidor = use_digitado(format!("{chave}servidor"), || c.servidor.clone());
    let mut porta = use_digitado(format!("{chave}porta"), || c.porta);
    let mut seguranca = use_digitado(format!("{chave}seguranca"), || c.seguranca);
    let mut usuario = use_digitado(format!("{chave}usuario"), || c.usuario.clone());
    let mut senha = use_signal(String::new);
    let mut apagar = use_signal(|| false);
    let mut remetente = use_digitado(format!("{chave}remetente"), || c.remetente.clone());
    let mut nome_remetente = use_digitado(format!("{chave}nome_remetente"), || {
        c.nome_remetente.clone()
    });
    let mut hora_resumo = use_digitado(format!("{chave}hora_resumo"), || c.hora_resumo);
    let mut endereco = use_digitado(format!("{chave}endereco"), || c.endereco.clone());
    let gravada = use_signal(|| c.clone());
    let (mut recarga, mut erro, mut ok, mut gravado) = (recarga, erro, ok, gravado);
    let mut resultado = use_signal(|| None::<Result<TesteEmail, ErroApi>>);
    let mut enviando = use_signal(|| false);
    let pedido = move || SalvaEmail {
        ligado: ligado(),
        servidor: servidor(),
        porta: porta(),
        seguranca: seguranca(),
        usuario: usuario(),
        senha: senha_do_pedido(apagar(), refazer, &senha()),
        remetente: remetente(),
        nome_remetente: nome_remetente(),
        hora_resumo: hora_resumo(),
        endereco: endereco(),
        rev: gravada().rev,
    };
    let mudou_agora = refazer || mudou(&pedido(), &gravada());
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        ok.set(None);
        match api
            .gravar::<ConfigEmail, _>(Metodo::Put, "/email/config", &pedido(), "email-")
            .await
        {
            // o que voltou e' o gravado (arrumado): o formulario nasce de novo sobre ele
            Ok(g) => {
                ok.set(Some(g.rev));
                gravado.set(Some(g));
            }
            Err(e) => {
                if e.status == 409 {
                    gravado.set(None);
                    recarga += 1;
                }
                erro.set(Some(e));
            }
        }
        enviando.set(false);
    };
    let pedir = move |rota: &'static str| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        resultado.set(None);
        let r = api
            .enviar::<TesteEmail, _>(Metodo::Post, rota, &serde_json::json!({}))
            .await;
        resultado.set(Some(r));
        enviando.set(false);
    };
    let e = erro();
    let erro_de = |campo: &str| {
        e.as_ref()
            .and_then(|x| x.do_campo(campo).map(str::to_string))
    };
    let geral = e.clone().and_then(|x| {
        x.sem_caixa(&[
            "endereco",
            "hora_resumo",
            "nome_remetente",
            "porta",
            "remetente",
            "senha",
            "servidor",
            "usuario",
        ])
    });
    let g = gravada();
    rsx! {
        div { class: "cartao", id: "email-config",
            label { class: "marcar",
                input { r#type: "checkbox", id: "email-ligado", checked: ligado(), onchange: move |ev| ligado.set(ev.checked()) }
                b { {t("email_cfg.ligado")} }
            }
            label { class: "campo",
                span { {t("email_cfg.servidor")} }
                input { id: "email-servidor", autocomplete: "off", autocapitalize: "none", spellcheck: "false",
                    placeholder: t("email_cfg.servidor_exemplo"), value: "{servidor}",
                    oninput: move |ev| servidor.set(ev.value()) }
                if let Some(m) = erro_de("servidor") { small { class: "erro-campo", id: "erro-servidor", "{m}" } }
            }
            div { class: "lado-a-lado",
                label { class: "campo",
                    span { {t("email_cfg.seguranca")} }
                    select { id: "email-seguranca",
                        onchange: move |ev| {
                            if let Some(s) = Seguranca::do_codigo(&ev.value()) {
                                porta.set(porta_ao_trocar(s, porta()));
                                seguranca.set(s);
                            }
                        },
                        for s in Seguranca::TODOS.iter().copied() {
                            option { value: s.codigo(), selected: seguranca() == s, {nome_da_seguranca(s)} }
                        }
                    }
                }
                label { class: "campo",
                    span { {t("email_cfg.porta")} }
                    input { id: "email-porta", r#type: "number", min: "1", max: "65535", value: "{porta}",
                        oninput: move |ev| porta.set(ev.value().trim().parse().unwrap_or(0)) }
                    if let Some(m) = erro_de("porta") { small { class: "erro-campo", id: "erro-porta", "{m}" } }
                }
            }
            p { class: "legenda", {t("email_cfg.sempre_cifrado")} }
            label { class: "campo",
                span { {t("email_cfg.usuario")} }
                input { id: "email-usuario", autocomplete: "off", autocapitalize: "none", spellcheck: "false",
                    value: "{usuario}", oninput: move |ev| usuario.set(ev.value()) }
                if let Some(m) = erro_de("usuario") { small { class: "erro-campo", id: "erro-usuario", "{m}" } }
            }
            label { class: "campo",
                span { {t("email_cfg.senha")} }
                input { id: "email-senha", r#type: "password", autocomplete: "new-password", disabled: apagar(),
                    value: "{senha}", oninput: move |ev| senha.set(ev.value()) }
                if g.senha_definida && erro_de("senha").is_none() {
                    if outro_servidor(&servidor(), &g.servidor) && !apagar() {
                        small { class: "legenda", id: "email-senha-de-outro", {t("email_cfg.senha_de_outro")} }
                    } else {
                        small { class: "legenda", id: "email-senha-gravada", {t("email_cfg.senha_gravada")} }
                    }
                }
                if let Some(m) = erro_de("senha") { small { class: "erro-campo", id: "erro-senha", "{m}" } }
            }
            if g.senha_definida {
                label { class: "marcar",
                    input { r#type: "checkbox", id: "email-apagar-senha", checked: apagar(),
                        onchange: move |ev| { apagar.set(ev.checked()); senha.set(String::new()); } }
                    span { {t("email_cfg.apagar_senha")} }
                }
            }
            label { class: "campo",
                span { {t("email_cfg.remetente")} }
                input { id: "email-remetente", r#type: "email", autocomplete: "off", value: "{remetente}",
                    oninput: move |ev| remetente.set(ev.value()) }
                if let Some(m) = erro_de("remetente") { small { class: "erro-campo", id: "erro-remetente", "{m}" } }
            }
            label { class: "campo",
                span { {t("email_cfg.nome_remetente")} }
                input { id: "email-nome-remetente", value: "{nome_remetente}",
                    oninput: move |ev| nome_remetente.set(ev.value()) }
                if let Some(m) = erro_de("nome_remetente") { small { class: "erro-campo", "{m}" } }
            }
            div { class: "lado-a-lado",
                label { class: "campo",
                    span { {t("email_cfg.hora_resumo")} }
                    select { id: "email-hora-resumo",
                        onchange: move |ev| { if let Ok(h) = ev.value().parse() { hora_resumo.set(h); } },
                        for h in 0u8..24 {
                            option { value: "{h}", selected: hora_resumo() == h, "{h:02}:00" }
                        }
                    }
                    if let Some(m) = erro_de("hora_resumo") { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("email_cfg.endereco")} }
                    input { id: "email-endereco", autocomplete: "off", autocapitalize: "none", spellcheck: "false",
                        placeholder: "http://192.168.0.10:8530", value: "{endereco}",
                        oninput: move |ev| endereco.set(ev.value()) }
                    if let Some(m) = erro_de("endereco") { small { class: "erro-campo", id: "erro-endereco", "{m}" } }
                }
            }
            p { class: "legenda", {t("email_cfg.avisos_explica")} }
            if let Some(e) = geral { Falha { erro: e } }
            if ok() == Some(gravada().rev) && !mudou_agora {
                p { class: "legenda", id: "email-gravada", {t("email_cfg.gravada")} }
            }
            div { class: "acoes",
                button { r#type: "button", class: "botao cheio", id: "email-salvar", disabled: enviando() || !mudou_agora,
                    onclick: salvar, {t("avisos.salvar")} }
                button { r#type: "button", class: "botao contorno", id: "email-testar", disabled: enviando() || mudou_agora,
                    title: if mudou_agora { t("avisos.salve_antes") } else { "" },
                    onclick: move |_| pedir("/email/testar"), {t("email_cfg.testar")} }
                button { r#type: "button", class: "botao contorno", id: "email-enviar-teste", disabled: enviando() || mudou_agora,
                    title: if mudou_agora { t("avisos.salve_antes") } else { "" },
                    onclick: move |_| pedir("/email/teste"), {t("email_cfg.enviar_teste")} }
            }
            p { class: "legenda", {t("email_cfg.teste_explica")} }
            match resultado() {
                None => rsx! {},
                Some(Err(e)) => rsx! { Falha { erro: e } },
                Some(Ok(r)) => rsx! {
                    div { class: if r.ok { "aviso ok" } else { "falha" }, id: "email-resultado", role: "status",
                        "data-ok": if r.ok { "sim" } else { "nao" }, "data-codigo": "{r.codigo}",
                        {frase_do_resultado(&r, &catalogo.read())}
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn trocar_a_cifra_troca_a_porta_de_costume_e_mantem_a_escolhida() {
        assert_eq!(porta_ao_trocar(Seguranca::Starttls, 465), 587);
        assert_eq!(porta_ao_trocar(Seguranca::Tls, 587), 465);
        assert_eq!(porta_ao_trocar(Seguranca::Tls, 0), 465);
        assert_eq!(porta_ao_trocar(Seguranca::Starttls, 2525), 2525);
    }

    #[test]
    fn a_senha_em_branco_mantem_e_apagar_manda_vazia() {
        assert_eq!(senha_do_pedido(false, false, ""), None);
        assert_eq!(senha_do_pedido(false, false, "x y"), Some("x y".into()));
        assert_eq!(
            senha_do_pedido(true, false, "ignorada"),
            Some(String::new())
        );
        // refazendo, o servidor sem senha tambem grava
        assert_eq!(senha_do_pedido(false, true, ""), Some(String::new()));
        assert_eq!(senha_do_pedido(false, true, "x y"), Some("x y".into()));
    }

    #[test]
    fn o_servidor_escrito_de_outro_jeito_e_o_mesmo() {
        assert!(!outro_servidor(
            " SMTP.Exemplo.com.br. ",
            "smtp.exemplo.com.br"
        ));
        assert!(outro_servidor("smtp.outro.com.br", "smtp.exemplo.com.br"));
        assert!(outro_servidor("", "smtp.exemplo.com.br"));
        assert!(!outro_servidor("[::1]", "::1"));
        assert!(!outro_servidor("0:0:0:0:0:0:0:1", "::1"));
    }

    #[test]
    fn mudou_compara_com_o_gravado_e_a_senha_pendente_conta() {
        let g = ConfigEmail {
            servidor: "smtp.exemplo.com.br".into(),
            remetente: "a@exemplo.com.br".into(),
            ..ConfigEmail::default()
        };
        let p = SalvaEmail {
            servidor: " smtp.exemplo.com.br ".into(),
            remetente: "a@exemplo.com.br".into(),
            ..SalvaEmail::default()
        };
        assert!(!mudou(&p, &g));
        assert!(mudou(
            &SalvaEmail {
                senha: Some("s".into()),
                ..p.clone()
            },
            &g
        ));
        assert!(mudou(
            &SalvaEmail {
                porta: 587,
                ..p.clone()
            },
            &g
        ));
        assert!(mudou(
            &SalvaEmail {
                ligado: true,
                ..p.clone()
            },
            &g
        ));
        assert!(mudou(
            &SalvaEmail {
                seguranca: Seguranca::Starttls,
                ..p
            },
            &g
        ));
    }

    #[test]
    fn a_frase_diz_o_codigo_a_resposta_e_para_onde_foi() {
        let cat = Catalogo(BTreeMap::from([
            ("email.auth".to_string(), "Login recusado.".to_string()),
            ("email.enviado".to_string(), "Aceito.".to_string()),
        ]));
        let r = TesteEmail {
            ok: false,
            codigo: "email.auth".into(),
            resposta: Some(535),
            para: String::new(),
        };
        assert_eq!(
            frase_do_resultado(&r, &cat),
            "Login recusado. (resposta 535 do servidor)"
        );
        let r = TesteEmail {
            ok: true,
            codigo: "email.enviado".into(),
            resposta: None,
            para: "ana@exemplo.com.br".into(),
        };
        assert_eq!(
            frase_do_resultado(&r, &cat),
            "Aceito. Para: ana@exemplo.com.br."
        );
    }

    #[test]
    fn hora_e_endereco_contam_como_mudanca_e_a_barra_final_nao() {
        let g = ConfigEmail {
            endereco: "http://crm".into(),
            ..ConfigEmail::default()
        };
        let p = SalvaEmail {
            endereco: "http://crm/".into(),
            ..SalvaEmail::default()
        };
        assert!(!mudou(&p, &g));
        assert!(mudou(
            &SalvaEmail {
                hora_resumo: 8,
                ..p.clone()
            },
            &g
        ));
        assert!(mudou(
            &SalvaEmail {
                endereco: "http://outro".into(),
                ..p
            },
            &g
        ));
    }

    #[test]
    fn diz_por_que_nenhum_aviso_chega() {
        let p = PreferenciaAvisos {
            servidor_ligado: true,
            email: Some("a@exemplo.com.br".into()),
            ..PreferenciaAvisos::default()
        };
        assert_eq!(por_que_nao_chega(&p), None);
        let sem = PreferenciaAvisos {
            email: None,
            ..p.clone()
        };
        assert_eq!(por_que_nao_chega(&sem), Some(t("email_pref.sem_email")));
        let desligado = PreferenciaAvisos {
            servidor_ligado: false,
            ..p
        };
        assert_eq!(
            por_que_nao_chega(&desligado),
            Some(t("email_pref.servidor_desligado"))
        );
    }

    #[test]
    fn todo_tipo_e_estado_de_aviso_tem_nome() {
        for e in EstadoAviso::TODOS {
            assert!(!nome_do_estado(*e).starts_with("email_"), "{e:?}");
        }
        for x in TipoAviso::TODOS {
            assert!(!nome_do_tipo(*x).starts_with("email_"), "{x:?}");
        }
    }

    #[test]
    fn toda_cifra_tem_nome() {
        for s in Seguranca::TODOS {
            assert!(!nome_da_seguranca(*s).starts_with("email_cfg."), "{s:?}");
        }
    }
}
