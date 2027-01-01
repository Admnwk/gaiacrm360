// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mensagem pelo WhatsApp: o cartao de conversa da ficha e a tela dos modelos.
//!
//! O sistema nao envia nada. A pessoa escolhe o numero e o modelo, confere (e pode mudar) o texto, e "Abrir no
//! WhatsApp" registra na linha do tempo e abre a conversa ja' escrita. Quem envia e' ela, do proprio WhatsApp; ao
//! voltar, "Marquei como enviada" conta o contato.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::consentimento::Finalidade;
use crm360_tipos::mensagem::{
    AbrirConversa, AlteraModelo, ConversaAberta, Modelo, Modelos, NovoModelo, Previa,
};
use dioxus::prelude::*;
use serde_json::{json, Value};

use crate::api::{use_api, ErroApi, Metodo};
use crate::digitado::{use_digitado, use_revisao, Digitados};
use crate::entrar::Falha;
use crate::textos::t;
use crate::{use_eu, Rota};

/// O caminho da previa, com o modelo escolhido.
pub(crate) fn caminho_da_previa(pessoa_id: i64, modelo: Option<i64>) -> String {
    match modelo {
        Some(m) => format!("/pessoas/{pessoa_id}/whatsapp?modelo={m}"),
        None => format!("/pessoas/{pessoa_id}/whatsapp"),
    }
}

/// "12/1000": quantos caracteres o texto tem e o teto.
pub(crate) fn contagem(texto: &str, max: i64) -> String {
    format!("{}/{max}", texto.chars().count())
}

/// O cartao de conversa da ficha.
#[component]
pub(crate) fn Conversa(pessoa_id: i64, recarregar: Callback<()>, fechar: Callback<()>) -> Element {
    let api = use_api();
    // so' se guarda o que a pessoa escreveu, com o modelo e o numero escolhidos: o texto que o modelo poe na caixa muda
    // com ele (um preco corrigido), e nao ha' o que perder
    let digitados = use_context::<Signal<crate::digitado::Digitados>>();
    let seu_texto = use_digitado(format!("whatsapp-{pessoa_id}-texto"), String::new);
    let seu_modelo = use_digitado(format!("whatsapp-{pessoa_id}-modelo"), || None::<i64>);
    let seu_numero = use_digitado(format!("whatsapp-{pessoa_id}-numero"), || None::<i64>);
    let mut modelo = use_signal(|| *seu_modelo.peek());
    let mut contato = use_signal(|| *seu_numero.peek());
    let mut texto = use_signal(|| seu_texto.peek().clone());
    // registrada com a pessoa noutra tela: o WhatsApp nao abriu, e na volta o link esta' aqui
    let aberta = use_digitado(format!("whatsapp-{pessoa_id}-aberta"), || {
        None::<ConversaAberta>
    });
    // a da tela: aberto o WhatsApp, nao ha' mais o que guardar, e ela segue aqui ate' a pessoa dizer se enviou
    let mut mostrada = use_signal(|| aberta.peek().clone());
    use_effect(move || {
        if let Some(a) = aberta() {
            mostrada.set(Some(a));
        }
    });
    let mut abriu = use_signal(|| false);
    let mut modelo_saiu = use_signal(|| false);
    // texto guardado sem numero: o que se escolheu saiu da ficha, e a pessoa ainda nao escolheu outro
    let mut numero_saiu =
        use_signal(|| !seu_texto.peek().is_empty() && seu_numero.peek().is_none());
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let previa = use_resource(move || async move {
        api.ler::<Previa>(&caminho_da_previa(pessoa_id, modelo()))
            .await
    });
    // o texto do modelo escolhido entra na caixa uma vez (a pessoa pode mudar antes de abrir); o que ficou digitado da
    // outra vez nao se troca pelo do modelo
    let mut posto = use_signal(|| (!texto.peek().is_empty()).then_some(modelo()));
    use_effect(move || {
        if let Some(Ok(p)) = &*previa.read() {
            let m = *modelo.peek();
            if m.is_some() && p.modelo_id.is_none() {
                // o modelo escolhido saiu da lista: fica so' o que a pessoa escreveu, e a tela diz
                if seu_texto.peek().is_empty() {
                    texto.set(String::new());
                }
                posto.set(Some(None));
                modelo.set(None);
                modelo_saiu.set(true);
            } else if p.modelo_id == m && *posto.peek() != Some(m) {
                texto.set(p.texto.clone());
                posto.set(Some(m));
            }
            // o numero guardado pode ter saido da ficha
            let tem = |c: i64| p.numeros.iter().any(|n| n.contato_id == c);
            let escolhido = *contato.peek();
            if escolhido.is_some_and(|c| !tem(c)) {
                contato.set(None);
                numero_saiu.set(true);
            } else if escolhido.is_none() && !*numero_saiu.peek() {
                contato.set(p.numeros.first().map(|n| n.contato_id));
            }
        }
    });
    let do_modelo = move || match &*previa.read() {
        Some(Ok(p)) if p.modelo_id == modelo() => Some(p.texto.clone()),
        _ => None,
    };
    use_effect(move || {
        let (agora, m, n) = (texto(), modelo(), contato());
        let Some(do_modelo) = do_modelo() else {
            return;
        };
        let (mut seu_texto, mut seu_modelo, mut seu_numero) = (seu_texto, seu_modelo, seu_numero);
        let escreveu = !agora.trim().is_empty() && agora != do_modelo;
        let (agora, m, n) = if escreveu {
            (agora, m, n)
        } else {
            Default::default()
        };
        if *seu_texto.peek() != agora {
            seu_texto.set(agora);
        }
        if *seu_modelo.peek() != m {
            seu_modelo.set(m);
        }
        if *seu_numero.peek() != n {
            seu_numero.set(n);
        }
    });
    // registrou enquanto a pessoa estava noutra tela: a caixa aberta de novo nao repete o que ja' foi
    use_effect(move || {
        let foi = seu_texto.read().is_empty();
        let ficou = texto.peek().clone();
        if foi && !ficou.trim().is_empty() && do_modelo().is_some_and(|m| m != ficou) {
            texto.set(String::new());
        }
    });
    let p = match &*previa.read() {
        Some(Ok(p)) => p.clone(),
        Some(Err(e)) => {
            return rsx! { div { class: "cartao", id: "whatsapp-conversa", Falha { erro: e.clone() } } }
        }
        None => {
            return rsx! { div { class: "cartao suave", id: "whatsapp-conversa", {t("geral.carregando")} } }
        }
    };
    let abrir = move |_| async move {
        if enviando() {
            return;
        }
        let Some(c) = contato() else { return };
        enviando.set(true);
        erro.set(None);
        let pedido = AbrirConversa {
            contato_id: c,
            modelo_id: modelo(),
            texto: texto(),
        };
        let gravou = move |r: &ConversaAberta| {
            let mut digitados = digitados;
            let chave = format!("whatsapp-{pessoa_id}-aberta");
            digitados.write().por(&chave, &Some(r.clone()));
        };
        match api
            .gravar_e::<ConversaAberta, _>(
                Metodo::Post,
                &format!("/pessoas/{pessoa_id}/whatsapp"),
                &pedido,
                format!("whatsapp-{pessoa_id}-"),
                gravou,
            )
            .await
        {
            Ok(r) => {
                let ok = crate::plataforma::abrir_fora(&r.url);
                mostrada.set(Some(r));
                abriu.set(ok);
                if ok {
                    api.esquecer_digitado(&format!("whatsapp-{pessoa_id}-"));
                }
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let marcar = move |_| async move {
        if enviando() {
            return;
        }
        let Some(a) = mostrada() else { return };
        enviando.set(true);
        erro.set(None);
        // `gravar`: marcou com a pessoa noutra tela, e o link nao volta
        match api
            .gravar::<Value, _>(
                Metodo::Post,
                &format!("/pessoas/{pessoa_id}/whatsapp/{}/enviada", a.evento_id),
                &json!({}),
                format!("whatsapp-{pessoa_id}-"),
            )
            .await
        {
            Ok(_) => {
                fechar.call(());
                recarregar.call(());
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let sair = move |_| {
        let abriu = mostrada().is_some();
        api.esquecer_digitado(&format!("whatsapp-{pessoa_id}-"));
        fechar.call(());
        if abriu {
            recarregar.call(());
        }
    };
    let e = erro();
    let do_campo = |campo: &str| {
        e.as_ref()
            .and_then(|e| e.do_campo(campo))
            .map(str::to_string)
    };
    let geral = e
        .clone()
        .and_then(|e| e.sem_caixa(&["contato_id", "modelo_id", "texto"]));
    let bloqueados: Vec<String> = p
        .modelos
        .iter()
        .filter(|m| !m.bloqueio.is_empty())
        .map(|m| format!("{}: {}", m.nome, m.motivo))
        .collect();
    rsx! {
        div { class: "cartao", id: "whatsapp-conversa",
            div { class: "secao",
                h2 { {t("wa.titulo")} }
                button { class: "botao pequeno", id: "wa-fechar", onclick: sair, {t("geral.fechar")} }
            }
            if p.numeros.is_empty() {
                p { class: "suave", id: "wa-sem-numero", {t("wa.sem_numero")} }
            } else if let Some(a) = mostrada() {
                div { id: "wa-aberta",
                    p { {t("wa.aberta")} }
                    if !abriu() {
                        p {
                            a { class: "botao cheio", id: "wa-link", href: "{a.url}", target: "_blank", rel: "noopener noreferrer",
                                onclick: move |_| api.esquecer_digitado(&format!("whatsapp-{pessoa_id}-")),
                                {t("wa.ir")}
                            }
                        }
                    }
                    p { class: "legenda", {t("wa.aberta_explica")} }
                    if let Some(g) = geral.clone() { Falha { erro: g } }
                    div { class: "acoes",
                        button { class: "botao cheio", id: "wa-enviada", disabled: enviando(), onclick: marcar, {t("wa.enviada")} }
                        button { class: "botao", id: "wa-nao-enviei", onclick: sair, {t("wa.nao_enviei")} }
                    }
                }
            } else {
                div { class: "grade",
                    label { class: "campo",
                        span { {t("wa.numero")} }
                        select { id: "wa-numero",
                            onchange: move |ev| {
                                numero_saiu.set(false);
                                contato.set(ev.value().parse().ok());
                            },
                            if contato().is_none() {
                                option { value: "", selected: true, disabled: true, {t("wa.escolha_numero")} }
                            }
                            for n in p.numeros.clone() {
                                option { value: "{n.contato_id}", selected: contato() == Some(n.contato_id),
                                    {if n.rotulo.is_empty() { n.valor.clone() } else { format!("{} · {}", n.valor, n.rotulo) }}
                                }
                            }
                        }
                        if numero_saiu() {
                            small { class: "erro-campo", id: "wa-numero-saiu", role: "status", {t("wa.numero_saiu")} }
                        }
                        if let Some(m) = do_campo("contato_id") { small { class: "erro-campo", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("wa.modelo")} }
                        select { id: "wa-modelo",
                            onchange: move |ev| {
                                let v: Option<i64> = ev.value().parse().ok();
                                if v.is_none() {
                                    texto.set(String::new());
                                }
                                modelo_saiu.set(false);
                                modelo.set(v);
                            },
                            option { value: "", selected: modelo().is_none(), {t("wa.sem_modelo")} }
                            for m in p.modelos.clone() {
                                option { value: "{m.id}", selected: modelo() == Some(m.id), disabled: !m.bloqueio.is_empty(),
                                    {format!("{} · {}", m.nome, m.finalidade_nome)}
                                }
                            }
                        }
                        if modelo_saiu() {
                            small { class: "erro-campo", id: "wa-modelo-saiu", role: "status", {t("wa.modelo_saiu")} }
                        }
                        if !bloqueados.is_empty() {
                            div { id: "wa-bloqueados",
                                for b in bloqueados { small { class: "legenda", "{b}" } }
                            }
                        }
                        if let Some(m) = do_campo("modelo_id") { small { class: "erro-campo", "{m}" } }
                    }
                    label { class: "campo",
                        span { {t("wa.texto")} }
                        textarea { id: "wa-texto", rows: "5", maxlength: "{p.texto_max}", value: "{texto}",
                            placeholder: t("wa.texto_dica"),
                            oninput: move |ev| texto.set(ev.value()) }
                        small { class: "legenda", id: "wa-conta", {contagem(&texto(), p.texto_max)} }
                        if let Some(m) = do_campo("texto") { small { class: "erro-campo", "{m}" } }
                    }
                    if let Some(g) = geral { Falha { erro: g } }
                    div { class: "acoes",
                        button { class: "botao cheio", id: "wa-abrir",
                            disabled: enviando() || texto().trim().is_empty() || contato().is_none(),
                            onclick: abrir, {t("wa.abrir")} }
                    }
                    p { class: "legenda", {t("wa.explica")} }
                }
            }
        }
    }
}

/// O detalhe da conversa na linha do tempo: o modelo e a finalidade (o texto nao se guarda).
pub(crate) fn detalhe_do_evento(dados: &Value) -> Option<String> {
    let modelo = dados["modelo"].as_str().unwrap_or("").trim();
    let finalidade = dados["finalidade"].as_str().unwrap_or("").trim();
    match (modelo.is_empty(), finalidade.is_empty()) {
        (false, false) => Some(format!("{modelo} · {finalidade}")),
        (false, true) => Some(modelo.to_string()),
        (true, false) => Some(t("wa.sem_modelo_evento").replace("{finalidade}", finalidade)),
        (true, true) => None,
    }
}

/// Insere `{{chave}}` no fim do texto (com espaco, se precisar).
pub(crate) fn com_variavel(texto: &str, chave: &str) -> String {
    let mut s = texto.to_string();
    if !s.is_empty() && !s.ends_with([' ', '\n']) {
        s.push(' ');
    }
    s.push_str(&format!("{{{{{chave}}}}}"));
    s
}

// ------------------------------------------------------------------ os modelos

/// A tela dos modelos de mensagem (gestor e administrador).
#[component]
pub(crate) fn ConfigurarModelos() -> Element {
    let eu = use_eu();
    if !eu.perfil.pode(Permissao::ModeloGerir) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px", id: "sem-permissao",
                h2 { {t("wa.sem_permissao")} }
                Link { class: "botao cheio", to: Rota::Pessoas {}, {t("casca.pessoas")} }
            }
        };
    }
    rsx! { ListaModelos {} }
}

#[component]
fn ListaModelos() -> Element {
    let api = use_api();
    let mut recarga = use_signal(|| 0_u32);
    let dados = use_resource(move || async move {
        let _ = recarga();
        let m = api.ler::<Modelos>("/modelos").await?;
        let f = api.ler::<Vec<Finalidade>>("/finalidades").await?;
        Ok::<_, ErroApi>((m, f))
    });
    let mudou = move |_: ()| recarga += 1;
    let (m, f) = match &*dados.read() {
        Some(Ok(v)) => v.clone(),
        Some(Err(e)) => {
            return rsx! { div { class: "cartao", style: "margin-top:8px", Falha { erro: e.clone() } } }
        }
        None => {
            return rsx! { div { class: "cartao suave", style: "margin-top:8px", {t("geral.carregando")} } }
        }
    };
    let ativas: Vec<(i64, String)> = f
        .into_iter()
        .filter(|x| x.ativo)
        .map(|x| (x.id, x.nome))
        .collect();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("wa.modelos_titulo")} }
                span { class: "suave", {t("wa.modelos_explica")} }
            }
        }
        div { class: "grade g2", style: "margin-top:4px",
            div { class: "cartao", id: "lista-modelos",
                div { class: "secao", h2 { {t("wa.os_modelos")} } }
                if m.itens.is_empty() {
                    p { class: "suave", id: "sem-modelos", {t("wa.nenhum_modelo")} }
                }
                for x in m.itens.clone() {
                    LinhaModelo { key: "{x.id}-{x.rev}", m: x.clone(), finalidades: ativas.clone(),
                        variaveis: m.variaveis.iter().map(|v| v.chave.clone()).collect::<Vec<_>>(),
                        corpo_max: m.corpo_max, mudou }
                }
            }
            div { class: "grade",
                NovoModeloForm { finalidades: ativas.clone(),
                    variaveis: m.variaveis.iter().map(|v| v.chave.clone()).collect::<Vec<_>>(),
                    corpo_max: m.corpo_max, mudou }
                div { class: "cartao", id: "variaveis",
                    h2 { {t("wa.variaveis")} }
                    for v in m.variaveis.clone() {
                        div { class: "item variavel",
                            div { code { {format!("{{{{{}}}}}", v.chave)} } }
                            div { class: "legenda", "{v.descricao}" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn LinhaModelo(
    m: Modelo,
    finalidades: Vec<(i64, String)>,
    variaveis: Vec<String>,
    corpo_max: i64,
    mudou: Callback<()>,
) -> Element {
    let api = use_api();
    let chave = use_revisao(&format!("modelo-{}", m.id), m.rev);
    let digitados = use_context::<Signal<Digitados>>();
    // o que ficou digitado abre o editor de novo
    let mut aberto = use_signal(|| digitados.peek().tem(&chave));
    let mut nome = use_digitado(format!("{chave}nome"), || m.nome.clone());
    let mut guardada = use_digitado(format!("{chave}finalidade"), || m.finalidade_id);
    // a escolhida da outra vez pode ter sido desativada: a tela pede outra, em vez de trocar calada
    let existe = guardada() == m.finalidade_id || finalidades.iter().any(|f| f.0 == guardada());
    let finalidade = guardada();
    let mut corpo = use_digitado(format!("{chave}corpo"), || m.corpo.clone());
    let mut ativo = use_digitado(format!("{chave}ativo"), || m.ativo);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let id = m.id;
    let rev = m.rev;
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let pedido = AlteraModelo {
            nome: nome(),
            finalidade_id: finalidade,
            corpo: corpo(),
            ativo: ativo(),
            rev,
        };
        match api
            .gravar_sem_corpo(
                Metodo::Put,
                &format!("/modelos/{id}"),
                &pedido,
                format!("modelo-{id}-"),
            )
            .await
        {
            Ok(()) => mudou.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let do_campo = |campo: &str| {
        e.as_ref()
            .and_then(|e| e.do_campo(campo))
            .map(str::to_string)
    };
    let geral = e
        .clone()
        .and_then(|e| e.sem_caixa(&["corpo", "finalidade_id", "nome"]));
    // a finalidade desativada some da lista; a do modelo continua aparecendo para ele
    let mut opcoes = finalidades.clone();
    if !opcoes.iter().any(|(fid, _)| *fid == m.finalidade_id) {
        opcoes.push((m.finalidade_id, m.finalidade_nome.clone()));
    }
    let mut resumo = vec![m.finalidade_nome.clone()];
    if !m.ativo {
        resumo.push(t("wa.desativado").into());
    } else if !m.finalidade_ativa {
        resumo.push(t("wa.finalidade_desligada").into());
    }
    rsx! {
        div { class: if m.ativo { "item modelo-config" } else { "item modelo-config inativo" }, "data-modelo": "{m.id}",
            div { class: "secao",
                div { class: "meio",
                    b { "{m.nome}" }
                    div { class: "legenda", {resumo.join(" · ")} }
                }
                button { class: "botao pequeno editar-modelo", "aria-expanded": if aberto() { "true" } else { "false" },
                    onclick: move |_| aberto.toggle(),
                    if aberto() { {t("geral.fechar")} } else { {t("wa.editar")} }
                }
            }
            if !aberto() {
                p { class: "legenda corpo-modelo", "{m.corpo}" }
            } else {
                div { class: "grade editor-modelo",
                    label { class: "campo",
                        span { {t("wa.nome")} }
                        input { class: "nome-modelo", value: "{nome}", maxlength: "60", oninput: move |ev| nome.set(ev.value()) }
                        if let Some(x) = do_campo("nome") { small { class: "erro-campo", "{x}" } }
                    }
                    label { class: "campo",
                        span { {t("wa.finalidade")} }
                        select { class: "finalidade-modelo",
                            onchange: move |ev| if let Ok(v) = ev.value().parse() { guardada.set(v) },
                    if !existe { option { value: "", selected: true, disabled: true, {t("fuso.escolha")} } }
                            for (fid, fnome) in opcoes {
                                option { value: "{fid}", selected: finalidade == fid, "{fnome}" }
                            }
                        }
                        if !existe { small { class: "erro-campo", role: "status", {t("wa.finalidade_saiu")} } }
                if let Some(x) = do_campo("finalidade_id") { small { class: "erro-campo", "{x}" } }
                    }
                    label { class: "campo",
                        span { {t("wa.texto")} }
                        textarea { class: "corpo-modelo-ed", rows: "5", maxlength: "{corpo_max}", value: "{corpo}",
                            oninput: move |ev| corpo.set(ev.value()) }
                        small { class: "legenda", {contagem(&corpo(), corpo_max)} }
                        if let Some(x) = do_campo("corpo") { small { class: "erro-campo", "{x}" } }
                    }
                    div { class: "acoes variaveis-modelo",
                        for v in variaveis.clone() {
                            button { r#type: "button", class: "botao pequeno contorno",
                                onclick: move |_| corpo.set(com_variavel(&corpo(), &v)),
                                {format!("{{{{{v}}}}}")}
                            }
                        }
                    }
                    label { class: "marcar",
                        input { r#type: "checkbox", class: "ativo-modelo", checked: ativo(), onchange: move |ev| ativo.set(ev.checked()) }
                        span { {t("wa.ativo")} }
                    }
                    if let Some(g) = geral { Falha { erro: g } }
                    div { class: "acoes",
                        button { class: "botao cheio salvar-modelo", disabled: enviando() || !existe, onclick: salvar, {t("wa.salvar")} }
                    }
                }
            }
        }
    }
}

#[component]
fn NovoModeloForm(
    finalidades: Vec<(i64, String)>,
    variaveis: Vec<String>,
    corpo_max: i64,
    mudou: Callback<()>,
) -> Element {
    let api = use_api();
    let primeira = finalidades.first().map_or(0, |f| f.0);
    let mut nome = use_digitado("modelo-novo-nome", String::new);
    // 0 = ainda nao escreveu: vale a primeira
    let mut guardada = use_digitado("modelo-novo-finalidade", || 0_i64);
    let finalidade = if guardada() == 0 {
        primeira
    } else {
        guardada()
    };
    // a finalidade guardada pode ter sido desativada: a tela pede outra, em vez de trocar calada
    let existe = finalidades.iter().any(|f| f.0 == finalidade);
    let mut corpo = use_digitado("modelo-novo-corpo", String::new);
    // escreveu: a que estava na tela e' a dele, mesmo que seja a primeira
    use_effect(move || {
        let escreveu = !nome.read().is_empty() || !corpo.read().is_empty();
        let agora = *guardada.peek();
        if escreveu && agora == 0 {
            guardada.set(primeira);
        } else if !escreveu && agora == primeira {
            guardada.set(0);
        }
    });
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let criar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let pedido = NovoModelo {
            nome: nome(),
            finalidade_id: finalidade,
            corpo: corpo(),
        };
        match api
            .gravar::<Value, _>(Metodo::Post, "/modelos", &pedido, "modelo-novo-")
            .await
        {
            Ok(_) => mudou.call(()),
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let e = erro();
    let do_campo = |campo: &str| {
        e.as_ref()
            .and_then(|e| e.do_campo(campo))
            .map(str::to_string)
    };
    let geral = e
        .clone()
        .and_then(|e| e.sem_caixa(&["corpo", "finalidade_id", "nome"]));
    rsx! {
        div { class: "cartao", id: "novo-modelo",
            h2 { {t("wa.novo")} }
            label { class: "campo",
                span { {t("wa.nome")} }
                input { id: "novo-modelo-nome", value: "{nome}", maxlength: "60", placeholder: t("wa.nome_dica"),
                    oninput: move |ev| nome.set(ev.value()) }
                if let Some(x) = do_campo("nome") { small { class: "erro-campo", "{x}" } }
            }
            label { class: "campo",
                span { {t("wa.finalidade")} }
                select { id: "novo-modelo-finalidade",
                    onchange: move |ev| if let Ok(v) = ev.value().parse() { guardada.set(v) },
                    if !existe { option { value: "", selected: true, disabled: true, {t("fuso.escolha")} } }
                    for (fid, fnome) in finalidades.clone() {
                        option { value: "{fid}", selected: finalidade == fid, "{fnome}" }
                    }
                }
                small { class: "legenda", {t("wa.finalidade_explica")} }
                if !existe {
                    small { class: "erro-campo", id: "novo-modelo-aviso", role: "status",
                        {if finalidades.is_empty() { t("wa.sem_finalidade") } else { t("wa.finalidade_saiu") }}
                    }
                }
                if let Some(x) = do_campo("finalidade_id") { small { class: "erro-campo", "{x}" } }
            }
            label { class: "campo",
                span { {t("wa.texto")} }
                textarea { id: "novo-modelo-corpo", rows: "5", maxlength: "{corpo_max}", value: "{corpo}",
                    placeholder: t("wa.corpo_dica"),
                    oninput: move |ev| corpo.set(ev.value()) }
                small { class: "legenda", {contagem(&corpo(), corpo_max)} }
                if let Some(x) = do_campo("corpo") { small { class: "erro-campo", "{x}" } }
            }
            div { class: "acoes variaveis-modelo",
                for v in variaveis {
                    button { r#type: "button", class: "botao pequeno contorno", "data-variavel": "{v}",
                        onclick: move |_| corpo.set(com_variavel(&corpo(), &v)),
                        {format!("{{{{{v}}}}}")}
                    }
                }
            }
            if let Some(g) = geral { Falha { erro: g } }
            div { class: "acoes fim",
                button { class: "botao cheio", id: "criar-modelo",
                    disabled: enviando() || !existe || nome().trim().is_empty() || corpo().trim().is_empty(),
                    onclick: criar, {t("wa.criar")} }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_previa_leva_o_modelo_so_quando_ha_um() {
        assert_eq!(caminho_da_previa(7, None), "/pessoas/7/whatsapp");
        assert_eq!(
            caminho_da_previa(7, Some(3)),
            "/pessoas/7/whatsapp?modelo=3"
        );
    }

    #[test]
    fn a_variavel_entra_no_fim_com_espaco() {
        assert_eq!(com_variavel("", "nome"), "{{nome}}");
        assert_eq!(com_variavel("Oi", "nome"), "Oi {{nome}}");
        assert_eq!(com_variavel("Oi ", "nome"), "Oi {{nome}}");
        assert_eq!(com_variavel("Oi\n", "nome"), "Oi\n{{nome}}");
    }

    #[test]
    fn a_contagem_e_por_caractere() {
        assert_eq!(contagem("Olá", 1000), "3/1000");
    }

    #[test]
    fn o_evento_diz_o_modelo_e_a_finalidade_sem_o_texto() {
        assert_eq!(
            detalhe_do_evento(&json!({"modelo": "Retorno", "finalidade": "Atendimento"}))
                .as_deref(),
            Some("Retorno · Atendimento")
        );
        assert_eq!(
            detalhe_do_evento(&json!({"modelo": "", "finalidade": "Atendimento"})).as_deref(),
            Some("Sem modelo · Atendimento")
        );
        assert_eq!(detalhe_do_evento(&json!({})), None);
    }
}
