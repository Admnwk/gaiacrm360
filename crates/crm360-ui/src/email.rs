// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O servidor de e-mail (SMTP) que manda os avisos: o administrador preenche, testa a conexao, manda um e-mail de
//! teste para si mesmo e liga. A senha so' entra: a tela sabe se ha' uma gravada, nunca qual.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::email::{ConfigEmail, SalvaEmail, Seguranca, TesteEmail};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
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

/// A senha que vai no pedido: apagar = vazia; digitada = ela; nada = ausente (mantem a gravada).
pub(crate) fn senha_do_pedido(apagar: bool, digitada: &str) -> Option<String> {
    if apagar {
        Some(String::new())
    } else if digitada.is_empty() {
        None
    } else {
        Some(digitada.to_string())
    }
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
    let config = use_resource(move || async move { api.ler::<ConfigEmail>("/email/config").await });
    if !eu.perfil.pode(Permissao::IntegracaoGerir) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("email_cfg.sem_acesso")} }
            }
        };
    }
    let estado = config.read().clone();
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
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(c)) => rsx! { EditorEmail { c } },
        }
    }
}

#[component]
fn EditorEmail(c: ConfigEmail) -> Element {
    let api = use_api();
    let catalogo = use_context::<Signal<Catalogo>>();
    let mut ligado = use_signal(|| c.ligado);
    let mut servidor = use_signal(|| c.servidor.clone());
    let mut porta = use_signal(|| c.porta);
    let mut seguranca = use_signal(|| c.seguranca);
    let mut usuario = use_signal(|| c.usuario.clone());
    let mut senha = use_signal(String::new);
    let mut apagar = use_signal(|| false);
    let mut remetente = use_signal(|| c.remetente.clone());
    let mut nome_remetente = use_signal(|| c.nome_remetente.clone());
    let mut gravada = use_signal(|| c.clone());
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut ok = use_signal(|| false);
    let mut resultado = use_signal(|| None::<Result<TesteEmail, ErroApi>>);
    let mut enviando = use_signal(|| false);
    let pedido = move || SalvaEmail {
        ligado: ligado(),
        servidor: servidor(),
        porta: porta(),
        seguranca: seguranca(),
        usuario: usuario(),
        senha: senha_do_pedido(apagar(), &senha()),
        remetente: remetente(),
        nome_remetente: nome_remetente(),
    };
    let mudou_agora = mudou(&pedido(), &gravada());
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        ok.set(false);
        match api
            .enviar::<ConfigEmail, _>(Metodo::Put, "/email/config", &pedido())
            .await
        {
            Ok(g) => {
                // o que voltou e' o gravado (normalizado): a tela passa a mostrar isso
                servidor.set(g.servidor.clone());
                usuario.set(g.usuario.clone());
                remetente.set(g.remetente.clone());
                nome_remetente.set(g.nome_remetente.clone());
                senha.set(String::new());
                apagar.set(false);
                gravada.set(g);
                ok.set(true);
            }
            Err(e) => erro.set(Some(e)),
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
    let geral = e.clone().filter(|x| x.campos.is_empty());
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
                if g.senha_definida {
                    small { class: "legenda", id: "email-senha-gravada", {t("email_cfg.senha_gravada")} }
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
            if let Some(e) = geral { Falha { erro: e } }
            if ok() && !mudou_agora {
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
        assert_eq!(senha_do_pedido(false, ""), None);
        assert_eq!(senha_do_pedido(false, "x y"), Some("x y".into()));
        assert_eq!(senha_do_pedido(true, "ignorada"), Some(String::new()));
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
    fn toda_cifra_tem_nome() {
        for s in Seguranca::TODOS {
            assert!(!nome_da_seguranca(*s).starts_with("email_cfg."), "{s:?}");
        }
    }
}
