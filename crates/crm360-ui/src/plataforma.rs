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
/// onde a API assincrona nao existe).
pub(crate) fn copiar(texto: &str, quando: impl FnOnce(bool) + 'static) {
    #[cfg(target_arch = "wasm32")]
    quando(copiar_no_navegador(texto));
    #[cfg(app)]
    app::perguntar(script_copiar(texto), move |r: Option<bool>| {
        quando(r.unwrap_or(false))
    });
    #[cfg(not(any(target_arch = "wasm32", app)))]
    {
        let _ = texto;
        quando(false);
    }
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

/// Imprimir (ou salvar em PDF) existe aqui. A WebView do Android nao imprime pela pagina: no aplicativo o botao
/// nao aparece ate' a impressao pelo aparelho (pendente, junto das outras integracoes do aparelho).
pub(crate) const IMPRIME: bool = !cfg!(app);

/// Abre a janela de impressao do navegador.
pub(crate) fn imprimir() {
    #[cfg(target_arch = "wasm32")]
    if let Some(j) = web_sys::window() {
        // sem impressora ou com a janela bloqueada, nada acontece: a pagina continua igual
        let _ = j.print();
    }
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

#[cfg(any(test, app))]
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
