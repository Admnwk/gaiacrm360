// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que a tela pede ao lugar onde ela roda: a hora, o foco, copiar, abrir fora, o tema do sistema, o que fica
//! guardado no aparelho, as teclas e o ponto sob o dedo no funil. Tres lugares, um modulo so':
//!
//! - **navegador** (wasm): direto pelo `web_sys`, dentro do evento (copiar precisa disso). A politica de conteudo da
//!   pagina proibe `eval`, entao nada de JavaScript montado aqui.
//! - **aplicativo** (feature `mobile`): a tela mora numa WebView e o Rust fora dela; o pedido vai como script pelo
//!   `document::eval` e a resposta volta assincrona. Todo valor entra no script como literal JSON (nunca colado).
//! - **teste** (nem um nem outro): sem pagina; a hora e' a de verdade e o resto nao faz nada.
//!
//! Fora deste arquivo a interface nao usa `web_sys`/`js_sys` (o teste `so_a_plataforma_toca_a_pagina` confere).

use time::OffsetDateTime;

/// O instante agora (UTC).
pub(crate) fn agora() -> OffsetDateTime {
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

/// Leva o foco (e a rolagem) para o elemento `id`.
pub(crate) fn focar(id: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let el = web_sys::window()
            .and_then(|j| j.document())
            .and_then(|d| d.get_element_by_id(id));
        if let Some(el) = el {
            el.scroll_into_view();
            if let Ok(h) = el.dyn_into::<web_sys::HtmlElement>() {
                let _ = h.focus();
            }
        }
    }
    #[cfg(app)]
    app::rodar(&script_focar(id));
    #[cfg(not(any(target_arch = "wasm32", app)))]
    let _ = id;
}

/// Copia o texto para a area de transferencia e diz depois se deu certo (`false` = o lugar nao deixou). No
/// navegador e' dentro do clique (um campo escondido, selecionado e copiado: funciona tambem em http pela rede,
/// onde a API assincrona nao existe). `sensivel` (senha): no Android a copia vai marcada e a previa do sistema nao
/// mostra o texto; o navegador nao tem como marcar.
pub(crate) fn copiar(texto: &str, sensivel: bool, quando: impl FnOnce(bool) + 'static) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = sensivel;
        quando(copiar_no_navegador(texto));
    }
    #[cfg(all(app, target_os = "android"))]
    aparelho::pedir(Pedido::copiar(texto, sensivel), quando);
    #[cfg(all(app, not(target_os = "android")))]
    {
        let _ = sensivel;
        app::perguntar(script_copiar(texto), move |r: Option<bool>| {
            quando(r.unwrap_or(false))
        });
    }
    #[cfg(not(any(target_arch = "wasm32", app)))]
    {
        let _ = (texto, sensivel);
        quando(false);
    }
}

/// O "Ligar" chama o discador pelo aparelho (no aplicativo). Fora dele a tela usa o link `tel:`, que o navegador
/// entrega ao sistema; a WebView do aplicativo nao entrega.
pub(crate) const DISCA: bool = cfg!(app);

/// Compartilhar (a folha do sistema com os aplicativos de mensagem) existe so' no aplicativo.
pub(crate) const COMPARTILHA: bool = cfg!(app);

/// Abre o discador com o numero (a pessoa ainda aperta para ligar). `false` = este lugar nao disca, ou o numero nao
/// tem digito.
pub(crate) fn discar(fone: &str) -> bool {
    #[cfg(all(app, target_os = "android"))]
    {
        match Pedido::discar(fone) {
            Some(p) => {
                aparelho::pedir(p, |_| {});
                true
            }
            None => false,
        }
    }
    #[cfg(not(all(app, target_os = "android")))]
    {
        let _ = fone;
        false
    }
}

/// Abre a folha de compartilhar do sistema com o texto. `false` = este lugar nao compartilha.
pub(crate) fn compartilhar(titulo: &str, texto: &str) -> bool {
    #[cfg(all(app, target_os = "android"))]
    {
        aparelho::pedir(Pedido::compartilhar(titulo, texto), |_| {});
        true
    }
    #[cfg(not(all(app, target_os = "android")))]
    {
        let _ = (titulo, texto);
        false
    }
}

/// A chave que o Android le na descricao da copia para nao mostrar o texto na previa
/// (`ClipDescription.EXTRA_IS_SENSITIVE`, API 33; nas anteriores a chave e' ignorada).
#[cfg(any(test, all(app, target_os = "android")))]
const CHAVE_SENSIVEL: &str = "android.content.extra.IS_SENSITIVE";

/// O que a tela pede ao aparelho, como dado: o executor do Android so' traduz cada um em chamadas ao sistema.
#[cfg(any(test, all(app, target_os = "android")))]
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pedido {
    /// Abrir o discador (`ACTION_DIAL`): `tel:` so' com digitos.
    Discar { uri: String },
    /// A folha de compartilhar (`ACTION_SEND` de texto).
    Compartilhar { titulo: String, texto: String },
    /// Imprimir a pagina pela impressao do sistema.
    Imprimir { nome: String },
    /// Copiar para a area de transferencia.
    Copiar { texto: String, sensivel: bool },
}

#[cfg(any(test, all(app, target_os = "android")))]
impl Pedido {
    fn discar(fone: &str) -> Option<Self> {
        uri_de_discar(fone).map(|uri| Pedido::Discar { uri })
    }
    fn compartilhar(titulo: &str, texto: &str) -> Self {
        Pedido::Compartilhar {
            titulo: titulo.into(),
            texto: texto.into(),
        }
    }
    fn imprimir() -> Self {
        Pedido::Imprimir {
            nome: "gaiacrm360".into(),
        }
    }
    fn copiar(texto: &str, sensivel: bool) -> Self {
        Pedido::Copiar {
            texto: texto.into(),
            sensivel,
        }
    }
}

/// `tel:` com os digitos do telefone (e o `+` do comeco, do codigo de pais). Sem `;`, `#`, `*` nem letra: o
/// discador so' recebe o numero. Sem digito, ou com mais de 20, nao e' telefone.
#[cfg(any(test, all(app, target_os = "android")))]
fn uri_de_discar(fone: &str) -> Option<String> {
    let fone = fone.trim();
    let digitos: String = fone.chars().filter(char::is_ascii_digit).collect();
    if digitos.is_empty() || digitos.len() > 20 {
        return None;
    }
    let mais = if fone.starts_with('+') { "+" } else { "" };
    Some(format!("tel:{mais}{digitos}"))
}

#[cfg(target_arch = "wasm32")]
fn copiar_no_navegador(texto: &str) -> bool {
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

/// Imprimir (ou salvar em PDF) existe nos dois lugares: no navegador pela janela dele; no aplicativo pela
/// impressao do sistema (a WebView do Android nao imprime pela pagina).
pub(crate) const IMPRIME: bool = true;

/// Abre a janela de impressao (do navegador, ou do sistema no aplicativo).
pub(crate) fn imprimir() {
    #[cfg(target_arch = "wasm32")]
    if let Some(j) = web_sys::window() {
        // sem impressora ou com a janela bloqueada, nada acontece: a pagina continua igual
        let _ = j.print();
    }
    #[cfg(all(app, target_os = "android"))]
    aparelho::pedir(Pedido::imprimir(), |_| {});
}

/// Abre o endereco fora desta tela (outra aba no navegador; o navegador ou o aplicativo que abre o link no celular).
/// `false` = o navegador bloqueou a janela; a tela mostra o link para tocar.
pub(crate) fn abrir_fora(url: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|j| j.open_with_url_and_target(url, "_blank").ok().flatten())
            .is_some()
    }
    #[cfg(app)]
    {
        // a WebView do aplicativo manda todo http/https para fora (o navegador nunca sai da tela)
        app::rodar(&script_abrir(url));
        true
    }
    #[cfg(not(any(target_arch = "wasm32", app)))]
    {
        let _ = url;
        false
    }
}

/// O endereco do servidor como quem esta do lado de fora o ve (para montar o link do formulario publico). No
/// navegador, a origem da pagina; no aplicativo, o servidor pareado; no teste, nenhum.
pub(crate) fn endereco_do_servidor() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window().and_then(|j| j.location().origin().ok())
    }
    #[cfg(all(not(target_arch = "wasm32"), feature = "nativo"))]
    {
        crate::api::transporte::base_atual()
    }
    #[cfg(not(any(target_arch = "wasm32", feature = "nativo")))]
    {
        None
    }
}

/// O sistema pede o tema escuro, se der para saber sem esperar (no navegador da'; no aplicativo, so' esperando:
/// `escuro_do_sistema`).
pub(crate) fn escuro_do_sistema_ja() -> Option<bool> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|j| j.match_media("(prefers-color-scheme: dark)").ok().flatten())
            .map(|m| m.matches())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// No aplicativo o tema do sistema so' se sabe esperando: chega aqui depois. Nos outros lugares ele ja' veio em
/// `escuro_do_sistema_ja` e nada chega (gravar o tema durante o desenho da tela redesenharia sem fim).
pub(crate) fn escuro_do_sistema_depois(quando: impl FnOnce(bool) + 'static) {
    #[cfg(app)]
    app::perguntar(SCRIPT_ESCURO.to_string(), move |e: Option<bool>| {
        if let Some(e) = e {
            quando(e);
        }
    });
    #[cfg(not(app))]
    let _ = quando;
}

/// O valor guardado neste navegador (ou na pasta privada do aplicativo), so' para conveniencia de quem usa: barra
/// recolhida, cartao dispensado, colunas, tema. Pode faltar (janela privada, dado bloqueado): devolve `None` e a
/// tela segue no padrao.
pub(crate) fn guardado(chave: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|j| j.local_storage().ok().flatten())
            .and_then(|s| s.get_item(chave).ok().flatten())
    }
    #[cfg(all(not(target_arch = "wasm32"), feature = "nativo"))]
    {
        crate::api::transporte::guarda_atual()?.preferencia(chave)
    }
    #[cfg(not(any(target_arch = "wasm32", feature = "nativo")))]
    {
        let _ = chave;
        None
    }
}

/// Guarda o valor; sem onde guardar, a escolha vale so' ate' fechar.
pub(crate) fn guardar(chave: &str, valor: &str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(s) = web_sys::window().and_then(|j| j.local_storage().ok().flatten()) {
        let _ = s.set_item(chave, valor);
    }
    #[cfg(all(not(target_arch = "wasm32"), feature = "nativo"))]
    if let Some(g) = crate::api::transporte::guarda_atual() {
        let _ = g.gravar_preferencia(chave, valor);
    }
    #[cfg(not(any(target_arch = "wasm32", feature = "nativo")))]
    let _ = (chave, valor);
}

/// Uma tecla apertada na pagina.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub(crate) struct Tecla {
    pub(crate) tecla: String,
    /// O foco esta num campo de digitar.
    pub(crate) editavel: bool,
    pub(crate) ctrl: bool,
    pub(crate) alt: bool,
    pub(crate) meta: bool,
    /// Uma folha esta aberta por cima da tela.
    pub(crate) folha: bool,
}

/// Ouve as teclas da pagina inteira, uma vez so' (a pagina vive o tempo todo). `atalho` diz se a tecla era dele; no
/// navegador a tecla do atalho nao segue adiante (o `/` nao e' escrito no campo que recebe o foco).
pub(crate) fn ouvir_teclas(atalho: impl Fn(&Tecla) -> bool + 'static) {
    use std::cell::Cell;
    thread_local! {
        static LIGADO: Cell<bool> = const { Cell::new(false) };
    }
    if LIGADO.with(|l| l.replace(true)) {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::closure::Closure;
        use wasm_bindgen::JsCast;
        let Some(documento) = web_sys::window().and_then(|j| j.document()) else {
            return;
        };
        let ouvinte =
            Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |e: web_sys::KeyboardEvent| {
                let Some(documento) = web_sys::window().and_then(|j| j.document()) else {
                    return;
                };
                let editavel = e
                    .target()
                    .and_then(|alvo| alvo.dyn_into::<web_sys::Element>().ok())
                    .is_some_and(|el| {
                        matches!(
                            el.tag_name().to_ascii_lowercase().as_str(),
                            "input" | "textarea" | "select"
                        ) || el
                            .dyn_ref::<web_sys::HtmlElement>()
                            .is_some_and(|h| h.is_content_editable())
                    });
                let t = Tecla {
                    tecla: e.key(),
                    editavel,
                    ctrl: e.ctrl_key(),
                    alt: e.alt_key(),
                    meta: e.meta_key(),
                    folha: documento.query_selector(".veu").ok().flatten().is_some(),
                };
                if atalho(&t) {
                    e.prevent_default();
                }
            });
        let _ =
            documento.add_event_listener_with_callback("keydown", ouvinte.as_ref().unchecked_ref());
        // vive enquanto a pagina viver
        ouvinte.forget();
    }
    #[cfg(app)]
    app::ouvir(SCRIPT_TECLAS, move |t: Tecla| {
        let _ = atalho(&t);
    });
    #[cfg(not(any(target_arch = "wasm32", app)))]
    let _ = atalho;
}

/// O que esta sob o ponto da janela: o atributo `data-etapa` ou `data-fechar` (nome sem o `data-`, valor) do
/// elemento mais proximo que tem um deles.
pub(crate) fn sob_o_ponto(x: f64, y: f64, quando: impl FnOnce(Option<(String, String)>) + 'static) {
    #[cfg(target_arch = "wasm32")]
    {
        let achado = (|| {
            let el = web_sys::window()?
                .document()?
                .element_from_point(x as f32, y as f32)?;
            let alvo = el.closest("[data-etapa],[data-fechar]").ok()??;
            ["etapa", "fechar"].into_iter().find_map(|n| {
                alvo.get_attribute(&format!("data-{n}"))
                    .map(|v| (n.to_string(), v))
            })
        })();
        quando(achado);
    }
    #[cfg(app)]
    app::perguntar(
        script_sob_o_ponto(x, y),
        move |r: Option<Option<(String, String)>>| quando(r.flatten()),
    );
    #[cfg(not(any(target_arch = "wasm32", app)))]
    {
        let _ = (x, y);
        quando(None);
    }
}

/// Prende o ponteiro no elemento do seletor: soltar fora dele (ou fora da janela) ainda chega a ele.
pub(crate) fn prender_ponteiro(seletor: &str, ponteiro: i32) {
    #[cfg(target_arch = "wasm32")]
    {
        let el = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.query_selector(seletor).ok().flatten());
        if let Some(el) = el {
            let _ = el.set_pointer_capture(ponteiro);
        }
    }
    #[cfg(app)]
    app::rodar(&script_prender(seletor, ponteiro));
    #[cfg(not(any(target_arch = "wasm32", app)))]
    let _ = (seletor, ponteiro);
}

/// Rola o elemento `id` na horizontal pelo que `conta(x, esquerda, direita)` disser (0 = nao rola).
pub(crate) fn rolar_na_borda(id: &str, x: f64, conta: fn(f64, f64, f64) -> f64) {
    #[cfg(target_arch = "wasm32")]
    {
        let el = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(id));
        if let Some(q) = el {
            let r = q.get_bounding_client_rect();
            let dx = conta(x, r.left(), r.right());
            if dx != 0.0 {
                q.scroll_by_with_x_and_y(dx, 0.0);
            }
        }
    }
    #[cfg(app)]
    {
        let id = id.to_string();
        app::perguntar(script_bordas(&id), move |r: Option<Option<(f64, f64)>>| {
            if let Some((esquerda, direita)) = r.flatten() {
                let dx = conta(x, esquerda, direita);
                if dx != 0.0 {
                    app::rodar(&script_rolar(&id, dx));
                }
            }
        });
    }
    #[cfg(not(any(target_arch = "wasm32", app)))]
    let _ = (id, conta(x, 0.0, 0.0));
}

// ---- os scripts do aplicativo (puros: o teste confere o escape) ----

/// O valor como literal de JavaScript: JSON e' JavaScript valido, e aspas, barras e quebras saem escapadas.
#[cfg(any(test, app))]
fn literal(v: impl serde::Serialize) -> String {
    serde_json::to_string(&v).unwrap_or_else(|_| "null".into())
}

#[cfg(any(test, app))]
fn script_focar(id: &str) -> String {
    format!(
        "const el = document.getElementById({}); if (el) {{ el.scrollIntoView(); if (el.focus) el.focus(); }}",
        literal(id)
    )
}

#[cfg(any(test, all(app, not(target_os = "android"))))]
fn script_copiar(texto: &str) -> String {
    format!(
        "const t = {};
try {{ if (navigator.clipboard && window.isSecureContext) {{ await navigator.clipboard.writeText(t); return true; }} }} catch (e) {{}}
const c = document.createElement('textarea'); c.value = t; c.setAttribute('readonly', ''); c.setAttribute('aria-hidden', 'true');
c.style.cssText = 'position:fixed;top:0;left:0;width:1px;height:1px;opacity:0';
document.body.appendChild(c); c.select(); let ok = false; try {{ ok = document.execCommand('copy'); }} catch (e) {{}}
c.remove(); return ok;",
        literal(texto)
    )
}

#[cfg(any(test, app))]
fn script_abrir(url: &str) -> String {
    format!("window.location.assign({});", literal(url))
}

#[cfg(any(test, app))]
const SCRIPT_ESCURO: &str = "return window.matchMedia('(prefers-color-scheme: dark)').matches;";

#[cfg(any(test, app))]
const SCRIPT_TECLAS: &str = "document.addEventListener('keydown', (e) => {
  const a = e.target; const tag = a && a.tagName ? a.tagName.toLowerCase() : '';
  const editavel = tag === 'input' || tag === 'textarea' || tag === 'select' || !!(a && a.isContentEditable);
  dioxus.send({ tecla: e.key, editavel, ctrl: e.ctrlKey, alt: e.altKey, meta: e.metaKey, folha: !!document.querySelector('.veu') });
});
await new Promise(() => {});";

#[cfg(any(test, app))]
fn script_sob_o_ponto(x: f64, y: f64) -> String {
    format!(
        "const el = document.elementFromPoint({}, {}); const a = el && el.closest('[data-etapa],[data-fechar]');
if (!a) return null;
for (const n of ['etapa', 'fechar']) {{ const v = a.getAttribute('data-' + n); if (v !== null) return [n, v]; }}
return null;",
        literal(x),
        literal(y)
    )
}

#[cfg(any(test, app))]
fn script_prender(seletor: &str, ponteiro: i32) -> String {
    format!(
        "const el = document.querySelector({}); if (el) {{ try {{ el.setPointerCapture({}); }} catch (e) {{}} }}",
        literal(seletor),
        literal(ponteiro)
    )
}

#[cfg(any(test, app))]
fn script_bordas(id: &str) -> String {
    format!(
        "const el = document.getElementById({}); if (!el) return null; const r = el.getBoundingClientRect(); return [r.left, r.right];",
        literal(id)
    )
}

#[cfg(any(test, app))]
fn script_rolar(id: &str, dx: f64) -> String {
    format!(
        "const el = document.getElementById({}); if (el) el.scrollBy({}, 0);",
        literal(id),
        literal(dx)
    )
}

/// Cada evento do laco de eventos do aplicativo passa por aqui (`Config::with_custom_event_handler`, na thread do
/// laco).
///
/// No Android o laco do tao 0.34 so' esvazia a fila dos eventos do usuario (o `Poll` que acorda a tela) quando o
/// looper volta com "acordado". Se o despertar chega junto com um evento do ciclo de vida (sair para o compartilhar
/// ou a impressao e voltar), o looper devolve o do ciclo de vida, o despertar se perde e o `Poll` fica na fila; a
/// tela nao redesenha mais, embora o toque chegue ao Rust. Aqui o looper e' acordado de novo depois de todo evento
/// que nao e' do proprio laco: a volta seguinte volta "acordada" e esvazia a fila. A versao 0.37 do tao corrigiu no
/// proprio laco; sai daqui quando a interface chegar nela.
#[cfg(app)]
pub(crate) fn no_laco<T>(evento: &dioxus::mobile::tao::event::Event<'_, T>) {
    #[cfg(target_os = "android")]
    if acordar_de_novo(evento) {
        use dioxus::mobile::tao::platform::android::prelude::ndk::looper::ForeignLooper;
        if let Some(looper) = ForeignLooper::for_thread() {
            looper.wake();
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = evento;
}

/// Se o looper precisa de outro despertar depois deste evento: todos menos os que o laco entrega a cada volta e o
/// do usuario (acordar neles faria o laco girar sem parar).
#[cfg(all(app, any(test, target_os = "android")))]
fn acordar_de_novo<T>(evento: &dioxus::mobile::tao::event::Event<'_, T>) -> bool {
    use dioxus::mobile::tao::event::Event;
    !matches!(
        evento,
        Event::NewEvents(_)
            | Event::MainEventsCleared
            | Event::RedrawRequested(_)
            | Event::RedrawEventsCleared
            | Event::UserEvent(_)
            | Event::LoopDestroyed
    )
}

/// A conversa com a WebView do aplicativo.
#[cfg(app)]
mod app {
    use dioxus::prelude::*;
    use serde::de::DeserializeOwned;

    /// Roda o script e nao espera nada.
    pub(super) fn rodar(script: &str) {
        let _ = document::eval(script);
    }

    /// Roda o script e entrega o que ele devolver (`None` = nao respondeu ou respondeu outra coisa).
    pub(super) fn perguntar<T: DeserializeOwned + 'static>(
        script: String,
        quando: impl FnOnce(Option<T>) + 'static,
    ) {
        spawn(async move {
            quando(document::eval(&script).join::<T>().await.ok());
        });
    }

    /// Roda o script que fica ouvindo e entrega cada `dioxus.send` dele, enquanto o aplicativo viver.
    pub(super) fn ouvir<T: DeserializeOwned + 'static>(
        script: &'static str,
        cada: impl Fn(T) + 'static,
    ) {
        dioxus::core::spawn_forever(async move {
            let mut e = document::eval(script);
            while let Ok(v) = e.recv::<T>().await {
                cada(v);
            }
        });
    }
}

/// O Android pelo Java: cada `Pedido` vira chamadas ao sistema, na thread da tela (o `dispatch` do wry entrega o
/// ambiente, a atividade e a WebView; nada de `unsafe`). A resposta volta para a tela por um canal.
#[cfg(all(app, target_os = "android"))]
mod aparelho {
    use super::{Pedido, CHAVE_SENSIVEL};
    use dioxus::mobile::wry::prelude::dispatch;
    use jni::objects::{JObject, JValue};
    use jni::JNIEnv;

    /// Pede e entrega `true` se o sistema aceitou o pedido sem erro.
    pub(super) fn pedir(p: Pedido, quando: impl FnOnce(bool) + 'static) {
        let (tx, rx) = tokio::sync::oneshot::channel();
        dispatch(move |env, atividade, webview| {
            let ok = env
                .with_local_frame(16, |env| atender(env, atividade, webview, &p))
                .is_ok();
            if !ok {
                // uma excecao do Java fica pendente no ambiente ate' ser limpa
                let _ = env.exception_clear();
            }
            let _ = tx.send(ok);
        });
        dioxus::prelude::spawn(async move {
            quando(rx.await.unwrap_or(false));
        });
    }

    fn atender(
        env: &mut JNIEnv,
        atividade: &JObject,
        webview: &JObject,
        p: &Pedido,
    ) -> jni::errors::Result<()> {
        match p {
            Pedido::Discar { uri } => {
                let texto = env.new_string(uri)?;
                let uri = env
                    .call_static_method(
                        "android/net/Uri",
                        "parse",
                        "(Ljava/lang/String;)Landroid/net/Uri;",
                        &[(&texto).into()],
                    )?
                    .l()?;
                let acao = env.new_string("android.intent.action.DIAL")?;
                let intencao = env.new_object(
                    "android/content/Intent",
                    "(Ljava/lang/String;Landroid/net/Uri;)V",
                    &[(&acao).into(), (&uri).into()],
                )?;
                abrir(env, atividade, &intencao)
            }
            Pedido::Compartilhar { titulo, texto } => {
                let acao = env.new_string("android.intent.action.SEND")?;
                let intencao = env.new_object(
                    "android/content/Intent",
                    "(Ljava/lang/String;)V",
                    &[(&acao).into()],
                )?;
                let tipo = env.new_string("text/plain")?;
                env.call_method(
                    &intencao,
                    "setType",
                    "(Ljava/lang/String;)Landroid/content/Intent;",
                    &[(&tipo).into()],
                )?;
                let chave = env.new_string("android.intent.extra.TEXT")?;
                let texto = env.new_string(texto)?;
                env.call_method(
                    &intencao,
                    "putExtra",
                    "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
                    &[(&chave).into(), (&texto).into()],
                )?;
                let titulo = env.new_string(titulo)?;
                let escolha = env
                    .call_static_method(
                        "android/content/Intent",
                        "createChooser",
                        "(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;",
                        &[(&intencao).into(), (&titulo).into()],
                    )?
                    .l()?;
                abrir(env, atividade, &escolha)
            }
            Pedido::Imprimir { nome } => {
                if webview.is_null() {
                    return Err(jni::errors::Error::NullPtr("webview"));
                }
                let impressao = servico(env, atividade, "print")?;
                let nome = env.new_string(nome)?;
                let adaptador = env
                    .call_method(
                        webview,
                        "createPrintDocumentAdapter",
                        "(Ljava/lang/String;)Landroid/print/PrintDocumentAdapter;",
                        &[(&nome).into()],
                    )?
                    .l()?;
                env.call_method(
                    &impressao,
                    "print",
                    "(Ljava/lang/String;Landroid/print/PrintDocumentAdapter;Landroid/print/PrintAttributes;)Landroid/print/PrintJob;",
                    &[(&nome).into(), (&adaptador).into(), (&JObject::null()).into()],
                )?;
                Ok(())
            }
            Pedido::Copiar { texto, sensivel } => {
                let area = servico(env, atividade, "clipboard")?;
                let rotulo = env.new_string("gaiacrm360")?;
                let texto = env.new_string(texto)?;
                let copia = env
                    .call_static_method(
                        "android/content/ClipData",
                        "newPlainText",
                        "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;",
                        &[(&rotulo).into(), (&texto).into()],
                    )?
                    .l()?;
                if *sensivel {
                    let descricao = env
                        .call_method(
                            &copia,
                            "getDescription",
                            "()Landroid/content/ClipDescription;",
                            &[],
                        )?
                        .l()?;
                    let extras = env.new_object("android/os/PersistableBundle", "()V", &[])?;
                    let chave = env.new_string(CHAVE_SENSIVEL)?;
                    env.call_method(
                        &extras,
                        "putBoolean",
                        "(Ljava/lang/String;Z)V",
                        &[(&chave).into(), JValue::Bool(1)],
                    )?;
                    env.call_method(
                        &descricao,
                        "setExtras",
                        "(Landroid/os/PersistableBundle;)V",
                        &[(&extras).into()],
                    )?;
                }
                env.call_method(
                    &area,
                    "setPrimaryClip",
                    "(Landroid/content/ClipData;)V",
                    &[(&copia).into()],
                )?;
                Ok(())
            }
        }
    }

    /// `activity.startActivity(intencao)`.
    fn abrir(env: &mut JNIEnv, atividade: &JObject, intencao: &JObject) -> jni::errors::Result<()> {
        env.call_method(
            atividade,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[intencao.into()],
        )?;
        Ok(())
    }

    /// `activity.getSystemService(nome)`.
    fn servico<'a>(
        env: &mut JNIEnv<'a>,
        atividade: &JObject,
        nome: &str,
    ) -> jni::errors::Result<JObject<'a>> {
        let nome = env.new_string(nome)?;
        let s = env
            .call_method(
                atividade,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[(&nome).into()],
            )?
            .l()?;
        if s.is_null() {
            return Err(jni::errors::Error::NullPtr("servico"));
        }
        Ok(s)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const MALVADO: &str = "x\"); alert(1); //\n</script>'\\";

    /// O valor so' aparece dentro do literal JSON: nenhuma aspa sai sem escape.
    fn so_como_literal(script: &str, valor: &str) {
        let lit = serde_json::to_string(valor).unwrap();
        assert!(script.contains(&lit), "{script}");
        assert!(!script.contains(valor), "valor cru no script: {script}");
    }

    #[test]
    fn os_scripts_so_levam_o_valor_como_literal() {
        so_como_literal(&script_focar(MALVADO), MALVADO);
        so_como_literal(&script_copiar(MALVADO), MALVADO);
        so_como_literal(&script_abrir(MALVADO), MALVADO);
        so_como_literal(&script_prender(MALVADO, 3), MALVADO);
        so_como_literal(&script_bordas(MALVADO), MALVADO);
        so_como_literal(&script_rolar(MALVADO, -12.5), MALVADO);
    }

    #[test]
    fn os_scripts_levam_os_numeros() {
        assert!(script_sob_o_ponto(12.5, 300.0).contains("elementFromPoint(12.5, 300.0)"));
        assert!(script_prender("[data-negocio=\"7\"]", 42).contains("setPointerCapture(42)"));
        assert!(script_rolar("quadro", -8.0).contains("scrollBy(-8.0, 0)"));
        assert!(script_focar("busca-global").contains("getElementById(\"busca-global\")"));
        assert!(script_abrir("https://wa.me/5511").contains("assign(\"https://wa.me/5511\")"));
        assert!(SCRIPT_ESCURO.contains("matchMedia('(prefers-color-scheme: dark)').matches"));
    }

    #[test]
    fn as_teclas_chegam_com_os_nomes_da_estrutura() {
        // o objeto que o script manda vira `Tecla`: um nome trocado de um lado so' cala o atalho no aplicativo
        let t: Tecla = serde_json::from_str(
            r#"{"tecla":"k","editavel":false,"ctrl":true,"alt":false,"meta":false,"folha":false}"#,
        )
        .unwrap();
        assert!(t.ctrl && t.tecla == "k");
        for campo in ["tecla:", "editavel", "ctrl:", "alt:", "meta:", "folha:"] {
            assert!(SCRIPT_TECLAS.contains(campo), "{campo}");
        }
        assert!(SCRIPT_TECLAS.contains("dioxus.send"));
    }

    #[test]
    fn fora_do_navegador_a_hora_e_a_de_verdade() {
        let antes = OffsetDateTime::now_utc();
        let a = agora();
        let depois = OffsetDateTime::now_utc();
        assert!(antes <= a && a <= depois);
    }

    #[test]
    fn hoje_e_a_hora_sao_os_de_agora_no_fuso_da_organizacao() {
        // +14h e -12h: a cada instante pelo menos um dos dois esta num dia diferente do de Greenwich
        for minutos in [840, -720] {
            let antes = OffsetDateTime::now_utc().to_offset(crate::formato::fuso(minutos));
            let (dia, hora) = (crate::hoje_no_fuso(minutos), crate::hora_no_fuso(minutos));
            let depois = OffsetDateTime::now_utc().to_offset(crate::formato::fuso(minutos));
            assert!(
                [antes.date(), depois.date()].contains(&dia),
                "{minutos}: {dia}"
            );
            assert!(
                [antes.hour(), depois.hour()].contains(&hora),
                "{minutos}: {hora}"
            );
        }
    }

    /// O aplicativo guarda a preferencia na pasta privada e monta o link com o servidor com quem conversa (o
    /// mesmo codigo do celular, no computador: so' muda a pasta).
    #[cfg(feature = "nativo")]
    #[test]
    fn no_aplicativo_a_preferencia_fica_na_pasta_e_o_endereco_e_o_do_servidor() {
        let pasta = std::env::temp_dir().join(format!("crm360_plataforma_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        assert!(crate::api::transporte::iniciar(
            Some(crate::guarda::Guarda::em(&pasta)),
            Some("http://127.0.0.1:8360/")
        ));
        assert_eq!(
            endereco_do_servidor().as_deref(),
            Some("http://127.0.0.1:8360")
        );
        assert_eq!(guardado("crm360_tema"), None);
        guardar("crm360_tema", "escuro");
        assert_eq!(guardado("crm360_tema").as_deref(), Some("escuro"));
        assert!(pasta.join("pref_crm360_tema").exists());
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn o_numero_para_discar_so_leva_digitos_e_o_mais_do_comeco() {
        assert_eq!(
            uri_de_discar("(11) 98765-4321").as_deref(),
            Some("tel:11987654321")
        );
        assert_eq!(
            uri_de_discar(" +55 (11) 3333-4444 ").as_deref(),
            Some("tel:+551133334444")
        );
        // o mais no meio nao e' codigo de pais; letra, `#`, `*` e `;` (que encadeiam pedidos ao discador) saem
        assert_eq!(uri_de_discar("11+22").as_deref(), Some("tel:1122"));
        assert_eq!(uri_de_discar("1;2#3*4w5").as_deref(), Some("tel:12345"));
        assert_eq!(uri_de_discar(""), None);
        assert_eq!(uri_de_discar("+"), None);
        assert_eq!(uri_de_discar("sem numero"), None);
        // mais de 20 digitos nao e' telefone
        assert_eq!(uri_de_discar(&"9".repeat(21)), None);
        assert_eq!(
            uri_de_discar(&"9".repeat(20)).as_deref(),
            Some(format!("tel:{}", "9".repeat(20)).as_str())
        );
    }

    #[test]
    fn fora_do_aplicativo_o_aparelho_nao_atende_e_a_tela_usa_o_link() {
        // no navegador o "Ligar" e' o link `tel:` e o compartilhar nao aparece; imprimir existe nos dois
        assert_eq!([DISCA, COMPARTILHA, IMPRIME], [false, false, true]);
        assert!(!discar("11 98765-4321"));
        assert!(!compartilhar(
            "Formulario",
            "https://crm.exemplo.com.br/f/abc"
        ));
        let respondeu = std::rc::Rc::new(std::cell::Cell::new(None));
        let r = respondeu.clone();
        copiar("segredo", true, move |ok| r.set(Some(ok)));
        assert_eq!(respondeu.get(), Some(false));
    }

    #[test]
    fn o_pedido_ao_aparelho_leva_o_que_a_tela_pediu() {
        assert_eq!(
            Pedido::discar("(11) 2222-3333"),
            Some(Pedido::Discar {
                uri: "tel:1122223333".into()
            })
        );
        assert_eq!(Pedido::discar("x"), None);
        assert_eq!(
            Pedido::copiar("abc", true),
            Pedido::Copiar {
                texto: "abc".into(),
                sensivel: true
            }
        );
        // o texto sai inteiro: o aparelho recebe a String, sem script no meio
        assert_eq!(
            Pedido::compartilhar("T", MALVADO),
            Pedido::Compartilhar {
                titulo: "T".into(),
                texto: MALVADO.into()
            }
        );
        // o nome do trabalho de impressao e' o do programa, nao o titulo da pagina
        assert_eq!(
            Pedido::imprimir(),
            Pedido::Imprimir {
                nome: "gaiacrm360".into()
            }
        );
        // a chave que o Android le para esconder a copia na previa (ClipDescription.EXTRA_IS_SENSITIVE)
        assert_eq!(CHAVE_SENSIVEL, "android.content.extra.IS_SENSITIVE");
    }

    /// So' com a feature `mobile` (`teste -p crm360-ui --features mobile -- laco`): o evento do tao so' existe nela.
    #[cfg(app)]
    #[test]
    fn o_laco_acorda_de_novo_depois_de_todo_evento_que_nao_e_dele_mesmo() {
        use dioxus::mobile::tao::event::{Event, StartCause};
        // ciclo de vida (e janela, foco, toque: o mesmo braco) pode ter engolido o despertar do `Poll`
        assert!(acordar_de_novo::<()>(&Event::Suspended));
        assert!(acordar_de_novo::<()>(&Event::Resumed));
        // o que o proprio laco entrega a cada volta, e o evento do usuario (a fila ja' esta' sendo esvaziada), nao:
        // acordar neles faria o laco girar sem parar
        assert!(!acordar_de_novo(&Event::UserEvent(())));
        assert!(!acordar_de_novo::<()>(&Event::NewEvents(StartCause::Poll)));
        assert!(!acordar_de_novo::<()>(&Event::MainEventsCleared));
        assert!(!acordar_de_novo::<()>(&Event::RedrawEventsCleared));
        assert!(!acordar_de_novo::<()>(&Event::LoopDestroyed));
    }

    #[test]
    fn so_a_plataforma_fala_com_o_android() {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut fora = Vec::new();
        for e in std::fs::read_dir(&pasta).unwrap() {
            let p = e.unwrap().path();
            let nome = p.file_name().unwrap().to_string_lossy().into_owned();
            if nome == "plataforma.rs" || p.extension().is_none_or(|x| x != "rs") {
                continue;
            }
            let texto = std::fs::read_to_string(&p).unwrap();
            for (n, l) in texto.lines().enumerate() {
                if l.contains("jni")
                    || l.contains("JNIEnv")
                    || l.contains("dispatch(")
                    || l.contains("looper")
                {
                    fora.push(format!("{nome}:{}", n + 1));
                }
            }
        }
        assert!(
            fora.is_empty(),
            "android tocado fora da plataforma: {fora:?}"
        );
    }

    #[test]
    fn so_a_plataforma_toca_a_pagina() {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut fora = Vec::new();
        for e in std::fs::read_dir(&pasta).unwrap() {
            let p = e.unwrap().path();
            let nome = p.file_name().unwrap().to_string_lossy().into_owned();
            if nome == "plataforma.rs" || p.extension().is_none_or(|x| x != "rs") {
                continue;
            }
            let texto = std::fs::read_to_string(&p).unwrap();
            for (n, l) in texto.lines().enumerate() {
                if l.contains("web_sys") || l.contains("js_sys") || l.contains("document::eval") {
                    fora.push(format!("{nome}:{}", n + 1));
                }
            }
        }
        assert!(
            fora.is_empty(),
            "pagina tocada fora da plataforma: {fora:?}"
        );
    }
}
