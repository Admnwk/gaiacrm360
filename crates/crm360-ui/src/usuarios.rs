// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os usuarios (so' quem gere usuarios): a lista com a situacao de cada um, criar (o servidor sorteia a senha
//! provisoria), editar nome, perfil e situacao, redefinir a senha e desbloquear. A senha sorteada aparece UMA vez:
//! a folha so' fecha pelo "Ja' anotei"; perdeu, o caminho e' redefinir na lista.

use crm360_tipos::acesso::{
    AlteraUsuario, NovoUsuario, Perfil, Permissao, SenhaProvisoria, Usuario, UsuarioCriado,
};
use dioxus::prelude::*;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::api::{use_api, ErroApi, Metodo};
use crate::entrar::Falha;
use crate::textos::{nome_do_perfil, t};
use crate::use_eu;

/// A situacao do usuario na lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SituacaoUsuario {
    /// Entra normalmente.
    Ativo,
    /// Ainda nao trocou a senha provisoria.
    SenhaProvisoria,
    /// Bloqueado por senha errada ate' passar o prazo ou alguem desbloquear.
    Bloqueado,
    /// Desativado: nao entra.
    Inativo,
}

/// Inativo vence tudo; depois o bloqueio que ainda vale; depois a senha provisoria.
pub(crate) fn situacao(u: &Usuario, agora: OffsetDateTime) -> SituacaoUsuario {
    let bloqueado = u
        .bloqueado_ate
        .as_deref()
        .and_then(|b| OffsetDateTime::parse(b, &Rfc3339).ok())
        .is_some_and(|ate| ate > agora);
    if !u.ativo {
        SituacaoUsuario::Inativo
    } else if bloqueado {
        SituacaoUsuario::Bloqueado
    } else if u.trocar_senha {
        SituacaoUsuario::SenhaProvisoria
    } else {
        SituacaoUsuario::Ativo
    }
}

/// A frase do que o perfil pode, para quem escolhe o perfil.
pub(crate) fn descricao_do_perfil(p: Perfil) -> &'static str {
    match p {
        Perfil::Administrador => t("perfil.administrador.descricao"),
        Perfil::Gestor => t("perfil.gestor.descricao"),
        Perfil::Vendedor => t("perfil.vendedor.descricao"),
        Perfil::Consulta => t("perfil.consulta.descricao"),
    }
}

impl SituacaoUsuario {
    fn texto(self) -> &'static str {
        match self {
            SituacaoUsuario::Ativo => t("usuarios.ativo"),
            SituacaoUsuario::SenhaProvisoria => t("usuarios.provisoria"),
            SituacaoUsuario::Bloqueado => t("usuarios.bloqueado"),
            SituacaoUsuario::Inativo => t("usuarios.inativo"),
        }
    }

    fn classe(self) -> &'static str {
        match self {
            SituacaoUsuario::Ativo => "pilula p-cli",
            SituacaoUsuario::SenhaProvisoria => "pilula p-neg",
            SituacaoUsuario::Bloqueado => "pilula p-perigo",
            SituacaoUsuario::Inativo => "pilula p-ina",
        }
    }
}

fn agora() -> OffsetDateTime {
    #[cfg(target_arch = "wasm32")]
    {
        let segundos = (js_sys::Date::now() / 1000.0) as i64;
        OffsetDateTime::from_unix_timestamp(segundos).unwrap_or(OffsetDateTime::UNIX_EPOCH)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        OffsetDateTime::now_utc()
    }
}

/// Copia o texto para a area de transferencia, dentro do clique: um campo escondido, selecionado e copiado. Funciona
/// tambem em http pela rede, onde a API assincrona do navegador nao existe; a politica de seguranca da pagina proibe
/// `eval`, entao nada de JavaScript montado. `false` = o navegador nao deixou.
#[cfg(target_arch = "wasm32")]
fn copiar(texto: &str) -> bool {
    use wasm_bindgen::JsCast;
    let Some(documento) = web_sys::window().and_then(|j| j.document()) else {
        return false;
    };
    let (Some(corpo), Ok(campo)) = (documento.body(), documento.create_element("textarea")) else {
        return false;
    };
    let Ok(campo) = campo.dyn_into::<web_sys::HtmlTextAreaElement>() else {
        return false;
    };
    campo.set_value(texto);
    let _ = campo.set_attribute("readonly", "");
    let _ = campo.set_attribute("aria-hidden", "true");
    let _ = campo.set_attribute(
        "style",
        "position:fixed;top:0;left:0;width:1px;height:1px;opacity:0",
    );
    if corpo.append_child(&campo).is_err() {
        return false;
    }
    campo.select();
    let copiou = documento
        .dyn_into::<web_sys::HtmlDocument>()
        .ok()
        .and_then(|d| d.exec_command("copy").ok())
        .unwrap_or(false);
    let _ = corpo.remove_child(&campo);
    copiou
}

#[cfg(not(target_arch = "wasm32"))]
fn copiar(texto: &str) -> bool {
    let _ = texto;
    false
}

/// A folha aberta na tela.
#[derive(Debug, Clone, PartialEq)]
enum Aberta {
    Nenhuma,
    Novo,
    Editar(Usuario),
    Redefinir(Usuario),
    /// A senha que acabou de ser sorteada, para quem criou ou redefiniu entregar.
    Senha {
        nome: String,
        login: String,
        senha: String,
    },
}

#[component]
pub(crate) fn Usuarios() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut recarga = use_signal(|| 0_u32);
    let mut aberta = use_signal(|| Aberta::Nenhuma);
    let mut erro_lista = use_signal(|| None::<ErroApi>);
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Vec<Usuario>>("/usuarios").await
    });
    if !eu.perfil.pode(Permissao::UsuarioGerir) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("usuarios.sem_acesso")} }
            }
        };
    }
    let desbloquear = move |id: i64| async move {
        erro_lista.set(None);
        match api
            .fazer::<()>(Metodo::Post, &format!("/usuarios/{id}/desbloqueio"), None)
            .await
        {
            Ok(()) => recarga += 1,
            Err(e) => erro_lista.set(Some(e)),
        }
    };
    let agora = agora();
    let estado = lista.read().clone();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("usuarios.titulo")} }
                p { class: "suave", {t("usuarios.explica")} }
            }
            button {
                class: "botao cheio",
                id: "novo-usuario",
                onclick: move |_| aberta.set(Aberta::Novo),
                {t("usuarios.novo")}
            }
        }
        if let Some(e) = erro_lista() {
            Falha { erro: e }
        }
        match estado {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(v)) => rsx! {
                div { class: "cartao", id: "lista-usuarios",
                    for u in v {
                        {
                            let s = situacao(&u, agora);
                            let editar = u.clone();
                            let redefinir = u.clone();
                            let id = u.id;
                            rsx! {
                                div { class: "linha linha-usuario", key: "{u.id}", "data-login": "{u.login}",
                                    div { class: "meio",
                                        div { class: "rotulo", "{u.nome}" }
                                        div { class: "legenda", "{u.login} · {nome_do_perfil(u.perfil)}" }
                                    }
                                    span { class: s.classe(), "data-situacao": "{s:?}", {s.texto()} }
                                    div { class: "acoes",
                                        button {
                                            class: "botao contorno pequeno",
                                            id: "editar-{u.login}",
                                            onclick: move |_| aberta.set(Aberta::Editar(editar.clone())),
                                            {t("usuarios.editar")}
                                        }
                                        button {
                                            class: "botao contorno pequeno",
                                            id: "redefinir-{u.login}",
                                            onclick: move |_| aberta.set(Aberta::Redefinir(redefinir.clone())),
                                            {t("usuarios.redefinir")}
                                        }
                                        if s == SituacaoUsuario::Bloqueado {
                                            button {
                                                class: "botao contorno pequeno",
                                                id: "desbloquear-{u.login}",
                                                onclick: move |_| desbloquear(id),
                                                {t("usuarios.desbloquear")}
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            },
        }
        match aberta() {
            Aberta::Nenhuma => rsx! {},
            Aberta::Novo => rsx! { FolhaNovo { aberta } },
            Aberta::Editar(u) => rsx! { FolhaEditar { u, aberta, recarga } },
            Aberta::Redefinir(u) => rsx! { FolhaRedefinir { u, aberta } },
            Aberta::Senha { nome, login, senha } => rsx! { FolhaSenha { nome, login, senha, aberta, recarga } },
        }
    }
}

/// O perfil com a frase do que ele pode.
#[component]
fn EscolhaDoPerfil(id: &'static str, perfil: Signal<Perfil>, erro: Option<String>) -> Element {
    let mut perfil = perfil;
    rsx! {
        label { class: "campo",
            span { {t("usuarios.perfil")} }
            select {
                id,
                value: perfil().codigo(),
                onchange: move |e| {
                    if let Some(p) = Perfil::do_codigo(&e.value()) {
                        perfil.set(p);
                    }
                },
                for p in Perfil::TODOS {
                    option { value: p.codigo(), selected: p == perfil(), {nome_do_perfil(p)} }
                }
            }
            small { class: "legenda", id: "{id}-descricao", {descricao_do_perfil(perfil())} }
            if let Some(m) = erro { small { class: "erro-campo", "{m}" } }
        }
    }
}

#[component]
fn FolhaNovo(aberta: Signal<Aberta>) -> Element {
    let api = use_api();
    let mut aberta = aberta;
    let mut nome = use_signal(String::new);
    let mut login = use_signal(String::new);
    let mut email = use_signal(String::new);
    let perfil = use_signal(|| Perfil::Vendedor);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let criar = move |e: FormEvent| async move {
        e.prevent_default();
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let novo = NovoUsuario {
            login: login().trim().to_string(),
            nome: nome(),
            perfil: perfil(),
            senha: String::new(),
            email: email().trim().to_string(),
        };
        match api
            .enviar::<UsuarioCriado, _>(Metodo::Post, "/usuarios", &novo)
            .await
        {
            Ok(UsuarioCriado {
                senha: Some(senha), ..
            }) => aberta.set(Aberta::Senha {
                nome: nome(),
                login: novo.login,
                senha,
            }),
            // sem senha na resposta nao acontece (o pedido foi sem senha); fecha e a lista mostra o novo
            Ok(_) => aberta.set(Aberta::Nenhuma),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let do_campo = |c: &str| e.as_ref().and_then(|e| e.do_campo(c)).map(str::to_string);
    let erro_nome = do_campo("nome");
    let erro_login = do_campo("login");
    let erro_email = do_campo("email");
    let erro_perfil = do_campo("perfil");
    let geral = e.clone().filter(|e| e.campos.is_empty());
    rsx! {
        div { class: "veu", onclick: move |_| aberta.set(Aberta::Nenhuma),
            form { class: "folha", id: "folha-usuario", role: "dialog", "aria-label": t("usuarios.novo"),
                onclick: move |ev| ev.stop_propagation(),
                onsubmit: criar,
                div { class: "pega" }
                h2 { class: "titulo-folha", {t("usuarios.novo")} }
                p { class: "suave", {t("usuarios.novo_explica")} }
                label { class: "campo",
                    span { {t("usuarios.nome")} }
                    input { id: "usuario-nome", required: true, value: "{nome}", oninput: move |e| nome.set(e.value()) }
                    if let Some(m) = erro_nome { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("usuarios.login")} }
                    input {
                        id: "usuario-login",
                        required: true,
                        autocomplete: "off",
                        autocapitalize: "none",
                        spellcheck: "false",
                        value: "{login}",
                        oninput: move |e| login.set(e.value()),
                    }
                    small { class: "legenda", {t("usuarios.login_regra")} }
                    if let Some(m) = erro_login { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("usuarios.email")} }
                    input { id: "usuario-email", r#type: "email", autocomplete: "off", value: "{email}", oninput: move |e| email.set(e.value()) }
                    small { class: "legenda", {t("usuarios.email_explica")} }
                    if let Some(m) = erro_email { small { class: "erro-campo", "{m}" } }
                }
                EscolhaDoPerfil { id: "usuario-perfil", perfil, erro: erro_perfil }
                if let Some(e) = geral {
                    Falha { erro: e }
                }
                div { class: "acoes fim",
                    button { class: "botao", r#type: "button", onclick: move |_| aberta.set(Aberta::Nenhuma), {t("geral.cancelar")} }
                    button { class: "botao cheio", id: "criar-usuario", r#type: "submit", disabled: enviando(), {t("usuarios.criar")} }
                }
            }
        }
    }
}

#[component]
fn FolhaEditar(u: Usuario, aberta: Signal<Aberta>, recarga: Signal<u32>) -> Element {
    let api = use_api();
    let (mut aberta, mut recarga) = (aberta, recarga);
    let id = u.id;
    let rev = u.rev;
    let mut nome = use_signal(|| u.nome.clone());
    let mut email = use_signal(|| u.email.clone().unwrap_or_default());
    let perfil = use_signal(|| u.perfil);
    let mut ativo = use_signal(|| u.ativo);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let gravar = move |e: FormEvent| async move {
        e.prevent_default();
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let alt = AlteraUsuario {
            nome: nome(),
            perfil: perfil(),
            ativo: ativo(),
            // o campo vai sempre: vazio apaga
            email: Some(email().trim().to_string()),
            rev,
        };
        match api
            .fazer(Metodo::Put, &format!("/usuarios/{id}"), Some(&alt))
            .await
        {
            Ok(()) => {
                recarga += 1;
                aberta.set(Aberta::Nenhuma);
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let do_campo = |c: &str| e.as_ref().and_then(|e| e.do_campo(c)).map(str::to_string);
    let erro_nome = do_campo("nome");
    let erro_email = do_campo("email");
    let erro_perfil = do_campo("perfil");
    let geral = e.clone().filter(|e| e.campos.is_empty());
    rsx! {
        div { class: "veu", onclick: move |_| aberta.set(Aberta::Nenhuma),
            form { class: "folha", id: "folha-editar-usuario", role: "dialog", "aria-label": t("usuarios.editar"),
                onclick: move |ev| ev.stop_propagation(),
                onsubmit: gravar,
                div { class: "pega" }
                h2 { class: "titulo-folha", {t("usuarios.editar_titulo").replace("{login}", &u.login)} }
                label { class: "campo",
                    span { {t("usuarios.nome")} }
                    input { id: "editar-nome", required: true, value: "{nome}", oninput: move |e| nome.set(e.value()) }
                    if let Some(m) = erro_nome { small { class: "erro-campo", "{m}" } }
                }
                label { class: "campo",
                    span { {t("usuarios.email")} }
                    input { id: "editar-email", r#type: "email", autocomplete: "off", value: "{email}", oninput: move |e| email.set(e.value()) }
                    small { class: "legenda", {t("usuarios.email_explica")} }
                    if let Some(m) = erro_email { small { class: "erro-campo", "{m}" } }
                }
                EscolhaDoPerfil { id: "editar-perfil", perfil, erro: erro_perfil }
                label { class: "marcar",
                    input { id: "editar-ativo", r#type: "checkbox", checked: ativo(), onchange: move |e| ativo.set(e.checked()) }
                    span { {t("usuarios.ativo_marcar")} }
                }
                p { class: "legenda", {t("usuarios.ativo_explica")} }
                if let Some(e) = geral {
                    Falha { erro: e }
                }
                div { class: "acoes fim",
                    button { class: "botao", r#type: "button", onclick: move |_| aberta.set(Aberta::Nenhuma), {t("geral.cancelar")} }
                    button { class: "botao cheio", id: "gravar-usuario", r#type: "submit", disabled: enviando(), {t("usuarios.gravar")} }
                }
            }
        }
    }
}

#[component]
fn FolhaRedefinir(u: Usuario, aberta: Signal<Aberta>) -> Element {
    let api = use_api();
    let mut aberta = aberta;
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let id = u.id;
    let nome = u.nome.clone();
    let login = u.login.clone();
    let redefinir = move |_| {
        let (nome, login) = (nome.clone(), login.clone());
        async move {
            if enviando() {
                return;
            }
            enviando.set(true);
            erro.set(None);
            match api
                .enviar::<SenhaProvisoria, _>(
                    Metodo::Post,
                    &format!("/usuarios/{id}/senha"),
                    &serde_json::json!({}),
                )
                .await
            {
                Ok(s) => aberta.set(Aberta::Senha {
                    nome,
                    login,
                    senha: s.senha,
                }),
                Err(e) => erro.set(Some(e)),
            }
            enviando.set(false);
        }
    };
    rsx! {
        div { class: "veu", onclick: move |_| aberta.set(Aberta::Nenhuma),
            div { class: "folha", id: "folha-redefinir", role: "dialog", "aria-label": t("usuarios.redefinir"),
                onclick: move |ev| ev.stop_propagation(),
                div { class: "pega" }
                h2 { class: "titulo-folha", {t("usuarios.redefinir_titulo").replace("{nome}", &u.nome)} }
                p { class: "suave", {t("usuarios.redefinir_explica")} }
                if let Some(e) = erro() {
                    Falha { erro: e }
                }
                div { class: "acoes fim",
                    button { class: "botao", onclick: move |_| aberta.set(Aberta::Nenhuma), {t("geral.cancelar")} }
                    button { class: "botao cheio", id: "confirmar-redefinir", disabled: enviando(), onclick: redefinir, {t("usuarios.redefinir")} }
                }
            }
        }
    }
}

/// A senha sorteada, uma vez. Sem fechar por fora nem por Esc: so' o "Ja' anotei".
#[component]
fn FolhaSenha(
    nome: String,
    login: String,
    senha: String,
    aberta: Signal<Aberta>,
    recarga: Signal<u32>,
) -> Element {
    let (mut aberta, mut recarga) = (aberta, recarga);
    // None = nao tentou; Some(false) = o navegador nao deixou copiar
    let mut copiada = use_signal(|| None::<bool>);
    let para_copiar = senha.clone();
    rsx! {
        div { class: "veu",
            div { class: "folha", id: "folha-senha", role: "alertdialog", "aria-label": t("usuarios.senha_titulo"),
                div { class: "pega" }
                h2 { class: "titulo-folha", {t("usuarios.senha_titulo")} }
                p { {t("usuarios.senha_explica").replace("{nome}", &nome).replace("{login}", &login)} }
                div { class: "senha-sorteada",
                    code { id: "senha-provisoria", "{senha}" }
                    button {
                        class: "botao contorno pequeno",
                        id: "copiar-senha",
                        onclick: move |_| copiada.set(Some(copiar(&para_copiar))),
                        if copiada() == Some(true) { {t("usuarios.copiada")} } else { {t("usuarios.copiar")} }
                    }
                }
                if copiada() == Some(false) {
                    p { class: "t-perigo", id: "copiar-falhou", role: "alert", {t("usuarios.copiar_falhou")} }
                }
                p { class: "t-atencao", role: "note", {t("usuarios.senha_aviso")} }
                div { class: "acoes fim",
                    button {
                        class: "botao cheio",
                        id: "ja-anotei",
                        onclick: move |_| {
                            recarga += 1;
                            aberta.set(Aberta::Nenhuma);
                        },
                        {t("usuarios.ja_anotei")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use time::macros::datetime;

    fn usuario() -> Usuario {
        Usuario {
            id: 1,
            login: "ana".into(),
            nome: "Ana".into(),
            perfil: Perfil::Vendedor,
            ativo: true,
            trocar_senha: false,
            bloqueado_ate: None,
            email: None,
            rev: 1,
        }
    }

    #[test]
    fn situacao_do_usuario() {
        let agora = datetime!(2026-11-29 12:00 UTC);
        assert_eq!(situacao(&usuario(), agora), SituacaoUsuario::Ativo);
        let tudo = Usuario {
            ativo: false,
            trocar_senha: true,
            bloqueado_ate: Some("2026-11-29T13:00:00Z".into()),
            ..usuario()
        };
        assert_eq!(
            situacao(&tudo, agora),
            SituacaoUsuario::Inativo,
            "inativo vence"
        );
        let bloqueado = Usuario {
            ativo: true,
            ..tudo.clone()
        };
        assert_eq!(situacao(&bloqueado, agora), SituacaoUsuario::Bloqueado);
        let vencido = Usuario {
            bloqueado_ate: Some("2026-11-29T11:00:00Z".into()),
            ..bloqueado.clone()
        };
        assert_eq!(situacao(&vencido, agora), SituacaoUsuario::SenhaProvisoria);
        let livre = Usuario {
            trocar_senha: false,
            ..vencido
        };
        assert_eq!(situacao(&livre, agora), SituacaoUsuario::Ativo);
    }

    #[test]
    fn todo_perfil_tem_descricao() {
        let todas: Vec<&str> = Perfil::TODOS.into_iter().map(descricao_do_perfil).collect();
        for (p, d) in Perfil::TODOS.into_iter().zip(&todas) {
            assert!(!d.is_empty() && !d.starts_with("perfil."), "{p:?}: {d:?}");
        }
        let unicas: std::collections::HashSet<_> = todas.iter().collect();
        assert_eq!(unicas.len(), 4);
    }
}
