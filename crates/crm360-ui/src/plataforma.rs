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

use std::sync::atomic::{AtomicI64, Ordering};

use time::format_description::well_known::Rfc2822;
use time::{Duration, OffsetDateTime};

/// Quanto o relogio do servidor esta' na frente do deste aparelho, em segundos.
static DIFERENCA: AtomicI64 = AtomicI64::new(0);

/// O instante agora (UTC), pelo relogio do SERVIDOR: "hoje", "venceu" e "atrasada" sao os dele. O relogio do aparelho
/// adiantado ou atrasado diria outra coisa que a lista ao lado.
pub(crate) fn agora() -> OffsetDateTime {
    do_aparelho() + Duration::seconds(DIFERENCA.load(Ordering::Relaxed))
}

/// A diferenca entre o cabecalho `Date` da resposta e o relogio do aparelho. Ate' 2 segundos e' o tempo da resposta e o
/// arredondamento do cabecalho, nao diferenca.
fn diferenca(data: &str, aparelho: OffsetDateTime) -> Option<i64> {
    let servidor = OffsetDateTime::parse(data, &Rfc2822).ok()?;
    let d = (servidor - aparelho).whole_seconds();
    Some(if d.abs() <= 2 { 0 } else { d })
}

/// Acerta a hora da tela pelo cabecalho `Date` de uma resposta do servidor.
pub(crate) fn acertar_relogio(data: Option<&str>) {
    if let Some(d) = data.and_then(|d| diferenca(d, do_aparelho())) {
        DIFERENCA.store(d, Ordering::Relaxed);
    }
}

/// O prazo de um pedido no navegador, que por si espera para sempre: ao passar, larga o pedido. Solto antes, desarma.
#[cfg(target_arch = "wasm32")]
pub(crate) struct Prazo {
    controle: web_sys::AbortController,
    passou: std::rc::Rc<std::cell::Cell<bool>>,
    _relogio: gloo_timers::callback::Timeout,
}

#[cfg(target_arch = "wasm32")]
impl Prazo {
    pub(crate) fn novo(prazo: std::time::Duration) -> Option<Self> {
        let controle = web_sys::AbortController::new().ok()?;
        let passou = std::rc::Rc::new(std::cell::Cell::new(false));
        let ms = u32::try_from(prazo.as_millis()).unwrap_or(u32::MAX);
        let relogio = {
            let (controle, passou) = (controle.clone(), passou.clone());
            gloo_timers::callback::Timeout::new(ms, move || {
                passou.set(true);
                controle.abort();
            })
        };
        Some(Self {
            controle,
            passou,
            _relogio: relogio,
        })
    }

    pub(crate) fn sinal(&self) -> web_sys::AbortSignal {
        self.controle.signal()
    }

    pub(crate) fn passou(&self) -> bool {
        self.passou.get()
    }
}

/// Um texto que nao se repete (a chave de um pedido de criar; nao e' segredo).
pub(crate) fn sorteio() -> String {
    #[cfg(target_arch = "wasm32")]
    let (a, b) = {
        let n = || (js_sys::Math::random() * 4_294_967_296.0) as u64;
        ((n() << 32) | n(), (n() << 32) | n())
    };
    #[cfg(not(target_arch = "wasm32"))]
    let (a, b) = {
        use std::hash::{BuildHasher, Hasher};
        // cada `RandomState` nasce com uma semente do sistema
        let n = || {
            std::collections::hash_map::RandomState::new()
                .build_hasher()
                .finish()
        };
        (n(), n())
    };
    format!("{a:016x}{b:016x}")
}

fn do_aparelho() -> OffsetDateTime {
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

/// O que recebe o foco do teclado, na ordem da pagina.
#[cfg(any(target_arch = "wasm32", test, app))]
const FOCAVEIS: &str = "button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], summary";

#[cfg(target_arch = "wasm32")]
fn elementos(raiz: &web_sys::Element, seletor: &str) -> Vec<web_sys::HtmlElement> {
    use wasm_bindgen::JsCast;
    let Ok(achados) = raiz.query_selector_all(seletor) else {
        return Vec::new();
    };
    (0..achados.length())
        .filter_map(|i| achados.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::HtmlElement>().ok())
        // escondido nao recebe foco
        .filter(|e| e.offset_width() > 0)
        .collect()
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// Onde estava o foco quando cada folha abriu.
    static FOCOS: std::cell::RefCell<Vec<Option<web_sys::HtmlElement>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Uma folha vai abrir: lembra onde estava o foco.
pub(crate) fn guardar_foco() {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let agora = web_sys::window()
            .and_then(|j| j.document())
            .and_then(|d| d.active_element())
            .and_then(|e| e.dyn_into().ok());
        FOCOS.with(|f| f.borrow_mut().push(agora));
    }
    #[cfg(app)]
    app::rodar(SCRIPT_GUARDAR_FOCO);
}

/// A folha fechou: o foco volta para onde estava, se ainda existe.
pub(crate) fn devolver_foco() {
    #[cfg(target_arch = "wasm32")]
    if let Some(e) = FOCOS.with(|f| f.borrow_mut().pop()).flatten() {
        // CALADO-OK: quem abriu a folha saiu da tela; o foco fica na pagina
        let _ = e.focus();
    }
    #[cfg(app)]
    app::rodar(SCRIPT_DEVOLVER_FOCO);
}

/// O foco vai para a folha do veu `id`; com campo recusado, para a caixa dele.
pub(crate) fn focar_na_folha(id: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(veu) = web_sys::window()
            .and_then(|j| j.document())
            .and_then(|d| d.get_element_by_id(id))
        else {
            return;
        };
        if !focar_erro_em(&veu) {
            if let Some(folha) = elementos(&veu, ".folha").first() {
                // CALADO-OK: sem o foco a folha continua na tela e no mouse
                let _ = folha.set_attribute("tabindex", "-1");
                let _ = folha.focus(); // CALADO-OK: idem
            }
        }
    }
    #[cfg(app)]
    app::rodar(&script_focar_na_folha(id));
    #[cfg(not(any(target_arch = "wasm32", app)))]
    let _ = id; // CALADO-OK: fora da pagina nao ha' foco
}

/// O foco vai para a primeira caixa recusada dentro de `id`.
pub(crate) fn focar_no_erro(id: &str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(e) = web_sys::window()
        .and_then(|j| j.document())
        .and_then(|d| d.get_element_by_id(id))
    {
        focar_erro_em(&e);
    }
    #[cfg(app)]
    app::rodar(&script_focar_no_erro(id));
    #[cfg(not(any(target_arch = "wasm32", app)))]
    let _ = id; // CALADO-OK: fora da pagina nao ha' foco
}

/// A caixa do primeiro `.erro-campo` que e' de uma caixa (ha' aviso vermelho solto). `false` = nao ha'.
#[cfg(target_arch = "wasm32")]
fn focar_erro_em(raiz: &web_sys::Element) -> bool {
    let Some(caixa) = elementos(raiz, ".erro-campo").iter().find_map(|m| {
        let c = m.closest(".campo, .linha-ed, .item").ok().flatten()?;
        elementos(&c, "input, select, textarea").into_iter().next()
    }) else {
        return false;
    };
    caixa.focus().is_ok()
}

/// O foco vai para a primeira ou a ultima caixa do veu `id`.
pub(crate) fn focar_ponta(id: &str, ultima: bool) {
    #[cfg(target_arch = "wasm32")]
    if let Some(veu) = web_sys::window()
        .and_then(|j| j.document())
        .and_then(|d| d.get_element_by_id(id))
    {
        let todas = elementos(&veu, FOCAVEIS);
        if let Some(e) = if ultima { todas.last() } else { todas.first() } {
            // CALADO-OK: o foco fica na ponta e o Tab seguinte tenta de novo
            let _ = e.focus();
        }
    }
    #[cfg(app)]
    app::rodar(&script_focar_ponta(id, ultima));
    #[cfg(not(any(target_arch = "wasm32", app)))]
    let _ = (id, ultima); // CALADO-OK: fora da pagina nao ha' foco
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

/// Baixar um arquivo e escrever um e-mail passam pelo aparelho (no aplicativo): a WebView dele nao baixa nem entrega o
/// `mailto:`, e o toque no link nao faria nada.
pub(crate) const PELO_APARELHO: bool = cfg!(app);

/// Abre o aplicativo de e-mail com o endereco. `quando(false)` = nao ha' aplicativo de e-mail, ou nao e' endereco.
pub(crate) fn escrever(email: &str, quando: impl FnOnce(bool) + 'static) {
    #[cfg(all(app, target_os = "android"))]
    match Pedido::escrever(email) {
        Some(p) => aparelho::pedir(p, quando),
        None => quando(false),
    }
    #[cfg(not(all(app, target_os = "android")))]
    {
        // CALADO-OK: fora do aplicativo a tela usa o link `mailto:`
        let _ = email;
        quando(false);
    }
}

/// Guarda o arquivo na pasta Downloads do aparelho; com `abrir`, mostra em seguida no aplicativo que souber abrir.
/// `quando(false)` = nao guardou (Android anterior ao 10, sem espaco).
pub(crate) fn salvar_arquivo(
    nome: &str,
    tipo: &str,
    conteudo: Vec<u8>,
    abrir: bool,
    quando: impl FnOnce(bool) + 'static,
) {
    #[cfg(all(app, target_os = "android"))]
    aparelho::pedir(Pedido::salvar(nome, tipo, conteudo, abrir), quando);
    #[cfg(not(all(app, target_os = "android")))]
    {
        // CALADO-OK: fora do aplicativo quem baixa e' o navegador
        let _ = (nome, tipo, conteudo, abrir);
        quando(false);
    }
}

// ---- arquivo escolhido e camera (no aplicativo, pela pagina) ----

/// No aplicativo o arquivo escolhido e' lido pela pagina: o interpretador do dioxus fora do navegador troca o
/// seletor da pagina pelo do sistema operacional, que no Android nao existe (o campo ficava sem resposta). A pagina
/// do aplicativo deixa a WebView abrir o seletor dela (`preparar_o_app`) e o arquivo volta por aqui.
pub(crate) const ARQUIVO_PELA_PAGINA: bool = cfg!(app);

/// A camera dentro da tela (fotografar para anexar, ler o QR de parear): so' no aplicativo.
pub(crate) const CAMERA: bool = cfg!(app);

/// O arquivo do campo, lido pela pagina. `conteudo` vem vazio (`None`) quando o arquivo passa do teto: a tela avisa
/// sem ler 10 MB a toa.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub(crate) struct ArquivoDaPagina {
    pub(crate) nome: String,
    pub(crate) bytes: u64,
    pub(crate) conteudo: Option<String>,
}

/// Um quadro da camera em tons de cinza (um byte por ponto, linha a linha).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Quadro {
    pub(crate) largura: usize,
    pub(crate) altura: usize,
    pub(crate) cinza: Vec<u8>,
}

/// O maior lado de um quadro aceito (o script reduz antes; acima disso a resposta e' outra coisa).
#[cfg(any(test, app))]
const LADO_MAXIMO: usize = 2000;

/// O que o script do quadro devolve (o cinza em base64).
#[cfg(any(test, app))]
#[derive(Debug, serde::Deserialize)]
struct QuadroDaPagina {
    w: usize,
    h: usize,
    cinza: String,
}

#[cfg(any(test, app))]
impl QuadroDaPagina {
    /// O quadro so' se o tamanho bate com o que veio (largura x altura bytes, dentro do limite).
    fn quadro(self) -> Option<Quadro> {
        use base64::Engine as _;
        if self.w == 0 || self.h == 0 || self.w > LADO_MAXIMO || self.h > LADO_MAXIMO {
            return None;
        }
        let cinza = base64::engine::general_purpose::STANDARD
            .decode(self.cinza.as_bytes())
            .ok()?;
        (cinza.len() == self.w * self.h).then_some(Quadro {
            largura: self.w,
            altura: self.h,
            cinza,
        })
    }
}

/// Prepara a pagina do aplicativo (uma vez, na primeira tela): o clique num campo de arquivo segue para a WebView,
/// que abre o seletor do sistema (galeria, arquivos, Drive), em vez de ir ao interpretador do dioxus.
pub(crate) fn preparar_o_app() {
    #[cfg(app)]
    app::rodar(SCRIPT_SELETOR);
}

/// O arquivo escolhido no campo `id`, lido pela pagina (so' no aplicativo; fora dele `None`).
pub(crate) async fn arquivo_do_campo(id: &str, teto: i64) -> Option<ArquivoDaPagina> {
    #[cfg(app)]
    {
        app::perguntar_ja(script_arquivo(id, teto)).await
    }
    #[cfg(not(app))]
    {
        let _ = (id, teto);
        None
    }
}

/// As caixas de data e hora digitadas pela metade dentro destes `ids` (ou os proprios): o `data-campo` de cada uma.
/// O navegador entrega essas caixas como vazias.
pub(crate) async fn datas_pela_metade(ids: &[&str]) -> Vec<String> {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let Some(pagina) = web_sys::window().and_then(|j| j.document()) else {
            return Vec::new();
        };
        let mut metade = Vec::new();
        for raiz in ids.iter().filter_map(|id| pagina.get_element_by_id(id)) {
            let mut caixas = vec![raiz.clone()];
            if let Ok(dentro) = raiz.query_selector_all("input") {
                caixas.extend(
                    (0..dentro.length())
                        .filter_map(|i| dentro.item(i))
                        .filter_map(|n| n.dyn_into::<web_sys::Element>().ok()),
                );
            }
            metade.extend(
                caixas
                    .iter()
                    .filter_map(|c| c.dyn_ref::<web_sys::HtmlInputElement>())
                    .filter(|c| c.validity().bad_input())
                    // CALADO-OK: caixa sem nome: a tela mostra a mensagem geral
                    .map(|c| c.get_attribute("data-campo").unwrap_or_default()),
            );
        }
        metade
    }
    #[cfg(app)]
    {
        let achadas = app::perguntar_ja(script_pela_metade(ids)).await;
        // CALADO-OK: a pagina do aplicativo que nao responde tambem nao mostra nem salva nada
        achadas.unwrap_or_default()
    }
    #[cfg(not(any(target_arch = "wasm32", app)))]
    {
        // CALADO-OK: fora da pagina nao ha' caixa nenhuma
        let _ = ids;
        Vec::new()
    }
}

/// A caixa `id` esta' mesmo vazia: nada digitado, nem pela metade.
pub(crate) async fn caixa_vazia(id: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        web_sys::window()
            .and_then(|j| j.document())
            .and_then(|d| d.get_element_by_id(id))
            .and_then(|c| c.dyn_into::<web_sys::HtmlInputElement>().ok())
            .is_some_and(|c| c.value().is_empty() && !c.validity().bad_input())
    }
    #[cfg(app)]
    {
        app::perguntar_ja::<bool>(script_caixa_vazia(id)).await == Some(true)
    }
    #[cfg(not(any(target_arch = "wasm32", app)))]
    {
        id.is_empty()
    }
}

/// Liga a camera de tras no `video` `id`. `Err` leva o nome do erro do navegador (`NotAllowedError`...).
pub(crate) async fn camera_ligar(id: &str) -> Result<(), String> {
    #[cfg(app)]
    {
        match app::perguntar_ja::<String>(script_camera_ligar(id)).await {
            Some(r) if r == "ok" => Ok(()),
            Some(r) => Err(r),
            None => Err(String::new()),
        }
    }
    #[cfg(not(app))]
    {
        let _ = id;
        Err("NotFoundError".into())
    }
}

/// A foto do que o `video` `id` mostra agora, em JPEG (base64). `None` = a camera ainda nao mostra nada.
pub(crate) async fn camera_foto(id: &str) -> Option<String> {
    #[cfg(app)]
    {
        app::perguntar_ja(script_camera_foto(id)).await
    }
    #[cfg(not(app))]
    {
        let _ = id;
        None
    }
}

/// O proximo quadro da camera, reduzido para `lado` pontos no lado maior (espera um pouco antes: o laco de leitura do
/// QR nao fica girando).
pub(crate) async fn camera_quadro(id: &str, lado: u32) -> Option<Quadro> {
    #[cfg(app)]
    {
        app::perguntar_ja::<QuadroDaPagina>(script_camera_quadro(id, lado))
            .await
            .and_then(QuadroDaPagina::quadro)
    }
    #[cfg(not(app))]
    {
        let _ = (id, lado);
        None
    }
}

/// Desliga a camera (a luz do aparelho apaga).
pub(crate) fn camera_desligar() {
    #[cfg(app)]
    app::rodar(SCRIPT_CAMERA_DESLIGAR);
}

/// A chave do texto para o erro da camera.
pub(crate) fn erro_da_camera(nome: &str) -> &'static str {
    match nome {
        "NotAllowedError" | "SecurityError" => "camera.sem_permissao",
        "NotFoundError" | "OverconstrainedError" | "TypeError" => "camera.sem_camera",
        "NotReadableError" | "AbortError" => "camera.ocupada",
        _ => "camera.erro",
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
    /// Abrir o aplicativo de e-mail (`ACTION_SENDTO`): `mailto:` so' com o endereco.
    Escrever { uri: String },
    /// Guardar em Downloads (`MediaStore`, Android 10 em diante) e, se pedido, abrir.
    Salvar {
        nome: String,
        tipo: String,
        conteudo: Vec<u8>,
        abrir: bool,
    },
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
    fn escrever(email: &str) -> Option<Self> {
        uri_de_escrever(email).map(|uri| Pedido::Escrever { uri })
    }
    fn salvar(nome: &str, tipo: &str, conteudo: Vec<u8>, abrir: bool) -> Self {
        Pedido::Salvar {
            nome: nome_de_arquivo(nome),
            tipo: tipo.into(),
            conteudo,
            abrir,
        }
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

/// `mailto:` com o endereco e nada mais: `?` e `&` (que acrescentariam copia, assunto e corpo) vao codificados.
#[cfg(any(test, all(app, target_os = "android")))]
fn uri_de_escrever(email: &str) -> Option<String> {
    let (nome, dominio) = email.trim().split_once('@')?;
    (!nome.is_empty() && !dominio.is_empty()).then(|| {
        format!(
            "mailto:{}@{}",
            crate::formato::codificar(nome),
            crate::formato::codificar(dominio)
        )
    })
}

/// O nome do arquivo sem pedaco de caminho nem caractere que o sistema de arquivos recusa.
#[cfg(any(test, all(app, target_os = "android")))]
fn nome_de_arquivo(nome: &str) -> String {
    let limpo: String = nome
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if r#"/\:*?"<>|"#.contains(c) { '_' } else { c })
        .collect();
    let limpo = limpo.trim().trim_start_matches('.');
    if limpo.is_empty() {
        "arquivo".into()
    } else {
        limpo.into()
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

/// So' endereco da web sai desta tela: `javascript:` rodaria aqui dentro, e `file:` abriria arquivo do aparelho.
fn endereco_da_web(url: &str) -> bool {
    ["https://", "http://"].iter().any(|e| {
        url.get(..e.len())
            .is_some_and(|inicio| inicio.eq_ignore_ascii_case(e))
    })
}

/// Abre o endereco fora desta tela (outra aba no navegador; o navegador ou o aplicativo que abre o link no celular).
/// `false` = o navegador bloqueou a janela; a tela mostra o link para tocar.
pub(crate) fn abrir_fora(url: &str) -> bool {
    if !endereco_da_web(url) {
        return false;
    }
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|j| j.open_with_url_and_target(url, "_blank").ok().flatten())
            .map(|nova| {
                // a pagina aberta nao fica com a mao nesta (com `noopener` o navegador nao diria se bloqueou a janela).
                // CALADO-OK: falhou, a politica `Cross-Origin-Opener-Policy` da pagina ja' separa as duas
                let _ = nova.set_opener(&wasm_bindgen::JsValue::NULL);
            })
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

/// O nome antigo da preferencia no navegador, para quem ja' tinha escolhido nao perder a escolha.
#[cfg(any(target_arch = "wasm32", test))]
fn chave_antiga(chave: &str) -> Option<&'static str> {
    match chave {
        crate::casca::CHAVE_BARRA => Some("crm360.barra_recolhida"),
        crate::hoje::CHAVE_PASSOS => Some("crm360.passos_dispensados"),
        crate::pessoas::CHAVE_COLUNAS => Some("crm360.pessoas.colunas"),
        _ => None,
    }
}

/// O valor guardado neste navegador (ou na pasta privada do aplicativo), so' para conveniencia de quem usa: barra
/// recolhida, cartao dispensado, colunas, tema. Pode faltar (janela privada, dado bloqueado): devolve `None` e a
/// tela segue no padrao.
pub(crate) fn guardado(chave: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|j| j.local_storage().ok().flatten())
            .and_then(|s| {
                let ler = |k: &str| s.get_item(k).ok().flatten();
                // ate' a 0.7.1 o navegador guardava com ponto no nome, que a pasta do aplicativo recusa
                ler(chave).or_else(|| ler(chave_antiga(chave)?))
            })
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

/// Avisa que a pessoa mexeu na pagina (tecla, toque ou rolagem, em qualquer lugar dela), uma vez so' ligado. Ouve o
/// documento, na descida: a tecla com o foco fora dos campos nao passa por elemento nenhum da tela.
pub(crate) fn ouvir_uso(mexeu: impl Fn() + 'static) {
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
        let ouvinte = Closure::<dyn FnMut()>::new(mexeu);
        for evento in EVENTOS_DE_USO {
            // CALADO-OK: sem o ouvinte, a sessao parada pede a senha de novo; o que a pessoa faz na tela ainda conta
            let _ = documento.add_event_listener_with_callback_and_bool(
                evento,
                ouvinte.as_ref().unchecked_ref(),
                true,
            );
        }
        // vive enquanto a pagina viver
        ouvinte.forget();
    }
    #[cfg(app)]
    app::ouvir(SCRIPT_USO, move |_: bool| mexeu());
    #[cfg(not(any(target_arch = "wasm32", app)))]
    drop(mexeu);
}

/// Ha' algo na tela que recarregar a pagina perderia.
static PERDERIA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A tela diz se ha' algo por salvar ([`segurar_a_pagina`] pergunta antes de perder).
pub(crate) fn ha_o_que_perder(ha: bool) {
    PERDERIA.store(ha, std::sync::atomic::Ordering::Relaxed);
}

/// No navegador, F5 e fechar a aba com algo por salvar: ele pergunta antes. O texto da pergunta e' do navegador. No
/// aplicativo nao ha' recarregar.
pub(crate) fn segurar_a_pagina() {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::closure::Closure;
        use wasm_bindgen::JsCast;
        let Some(janela) = web_sys::window() else {
            return;
        };
        let ouvinte = Closure::<dyn FnMut(web_sys::BeforeUnloadEvent)>::new(
            |e: web_sys::BeforeUnloadEvent| {
                if PERDERIA.load(std::sync::atomic::Ordering::Relaxed) {
                    e.prevent_default();
                    // navegador antigo so' pergunta com isto
                    e.set_return_value("1");
                }
            },
        );
        // CALADO-OK: sem o ouvinte o navegador recarrega sem perguntar, como sempre fez
        let _ = janela
            .add_event_listener_with_callback("beforeunload", ouvinte.as_ref().unchecked_ref());
        // vive enquanto a pagina viver
        ouvinte.forget();
    }
}

/// O que conta como mexer na tela.
#[cfg(any(test, target_arch = "wasm32"))]
const EVENTOS_DE_USO: [&str; 3] = ["keydown", "pointerdown", "wheel"];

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
fn script_pela_metade(ids: &[&str]) -> String {
    let ids: Vec<String> = ids.iter().copied().map(literal).collect();
    format!(
        "return [{}].map(i => document.getElementById(i)).filter(r => r).flatMap(r => [r, ...r.querySelectorAll('input')]).filter(c => c.validity && c.validity.badInput).map(c => c.getAttribute('data-campo') || '');",
        ids.join(",")
    )
}

#[cfg(any(test, app))]
fn script_caixa_vazia(id: &str) -> String {
    format!(
        "const c = document.getElementById({}); return !!c && c.value === '' && !c.validity.badInput;",
        literal(id)
    )
}

#[cfg(app)]
const SCRIPT_GUARDAR_FOCO: &str = "(window.crm360Focos ||= []).push(document.activeElement);";

#[cfg(app)]
const SCRIPT_DEVOLVER_FOCO: &str =
    "const e = (window.crm360Focos || []).pop(); if (e && e.isConnected && e.focus) e.focus();";

/// `erro` = a caixa do primeiro campo recusado dentro de `raiz`.
#[cfg(any(test, app))]
const JS_CAIXA_DO_ERRO: &str = "const erro = raiz && [...raiz.querySelectorAll('.erro-campo')].filter(x => x.offsetWidth > 0).map(m => m.closest('.campo, .linha-ed, .item')).map(c => c && c.querySelector('input, select, textarea')).find(c => c);";

#[cfg(any(test, app))]
fn script_focar_na_folha(id: &str) -> String {
    format!(
        "const raiz = document.getElementById({}); {JS_CAIXA_DO_ERRO} const f = raiz && raiz.querySelector('.folha'); if (erro) erro.focus(); else if (f) {{ f.tabIndex = -1; f.focus(); }}",
        literal(id)
    )
}

#[cfg(any(test, app))]
fn script_focar_no_erro(id: &str) -> String {
    format!(
        "const raiz = document.getElementById({}); {JS_CAIXA_DO_ERRO} if (erro) erro.focus();",
        literal(id)
    )
}

#[cfg(any(test, app))]
fn script_focar_ponta(id: &str, ultima: bool) -> String {
    format!(
        "const raiz = document.getElementById({}); const t = raiz ? [...raiz.querySelectorAll({})].filter(x => x.offsetWidth > 0) : []; const e = {ultima} ? t[t.length - 1] : t[0]; if (e) e.focus();",
        literal(id),
        literal(FOCAVEIS)
    )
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

/// Um aviso por segundo basta (a rolagem dispara dezenas).
#[cfg(any(test, app))]
const SCRIPT_USO: &str = "let antes = 0;
const mexeu = () => { const t = Date.now(); if (t - antes >= 1000) { antes = t; dioxus.send(true); } };
for (const n of ['keydown', 'pointerdown', 'wheel']) document.addEventListener(n, mexeu, true);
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

/// O clique num campo de arquivo para na fase de captura do documento: o ouvinte do interpretador (na janela, na
/// volta) nao o ve e o seletor da WebView abre. Uma vez so' por pagina.
#[cfg(any(test, app))]
const SCRIPT_SELETOR: &str = "if (!window.__crm360Seletor) { window.__crm360Seletor = true;
document.addEventListener('click', (e) => { const a = e.target;
  if (a instanceof HTMLInputElement && a.type === 'file') e.stopPropagation(); }, true); }";

/// Os bytes em base64, aos pedacos (o `apply` com o arquivo inteiro estoura a pilha).
#[cfg(any(test, app))]
const JS_BASE64: &str = "const b64 = (b) => { let s = ''; for (let k = 0; k < b.length; k += 0x8000) s += String.fromCharCode.apply(null, b.subarray(k, k + 0x8000)); return btoa(s); };";

#[cfg(any(test, app))]
fn script_arquivo(id: &str, teto: i64) -> String {
    format!(
        "{JS_BASE64}
const i = document.getElementById({}); const f = i && i.files && i.files[0];
if (!f) return null;
const teto = {};
if (teto > 0 && f.size > teto) return {{ nome: f.name, bytes: f.size, conteudo: null }};
return {{ nome: f.name, bytes: f.size, conteudo: b64(new Uint8Array(await f.arrayBuffer())) }};",
        literal(id),
        literal(teto)
    )
}

#[cfg(any(test, app))]
fn script_camera_ligar(id: &str) -> String {
    format!(
        "const id = {};
if (!document.getElementById(id)) return 'fechada';
if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) return 'NotFoundError';
let s;
try {{ s = await navigator.mediaDevices.getUserMedia({{ video: {{ facingMode: {{ ideal: 'environment' }}, width: {{ ideal: 1920 }} }}, audio: false }}); }}
catch (e) {{ return (e && e.name) ? e.name : 'erro'; }}
const v = document.getElementById(id);
if (!v) {{ s.getTracks().forEach((t) => t.stop()); return 'fechada'; }}
if (window.__crm360Camera) window.__crm360Camera.getTracks().forEach((t) => t.stop());
window.__crm360Camera = s; v.srcObject = s;
try {{ await v.play(); }} catch (e) {{}}
return 'ok';",
        literal(id)
    )
}

#[cfg(any(test, app))]
const SCRIPT_CAMERA_DESLIGAR: &str =
    "const s = window.__crm360Camera; window.__crm360Camera = null;
if (s) s.getTracks().forEach((t) => t.stop());";

#[cfg(any(test, app))]
fn script_camera_foto(id: &str) -> String {
    format!(
        "const v = document.getElementById({}); if (!v || !v.videoWidth) return null;
const c = document.createElement('canvas'); c.width = v.videoWidth; c.height = v.videoHeight;
c.getContext('2d').drawImage(v, 0, 0); const u = c.toDataURL('image/jpeg', 0.85);
return u.slice(u.indexOf(',') + 1);",
        literal(id)
    )
}

#[cfg(any(test, app))]
fn script_camera_quadro(id: &str, lado: u32) -> String {
    format!(
        "{JS_BASE64}
await new Promise((r) => setTimeout(r, 250));
const v = document.getElementById({}); if (!v || !v.videoWidth) return null;
const k = Math.min(1, {} / Math.max(v.videoWidth, v.videoHeight));
const w = Math.max(1, Math.round(v.videoWidth * k)), h = Math.max(1, Math.round(v.videoHeight * k));
const c = document.createElement('canvas'); c.width = w; c.height = h;
const x = c.getContext('2d', {{ willReadFrequently: true }}); x.drawImage(v, 0, 0, w, h);
const d = x.getImageData(0, 0, w, h).data; const g = new Uint8Array(w * h);
for (let i = 0, j = 0; j < g.length; i += 4, j++) g[j] = (d[i] * 77 + d[i + 1] * 150 + d[i + 2] * 29) >> 8;
return {{ w, h, cinza: b64(g) }};",
        literal(id),
        literal(lado)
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

    /// Roda o script e espera o que ele devolver (`None` = nao respondeu ou respondeu outra coisa).
    pub(super) async fn perguntar_ja<T: DeserializeOwned + 'static>(script: String) -> Option<T> {
        document::eval(&script).join::<T>().await.ok()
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
                .with_local_frame(32, |env| atender(env, atividade, webview, &p))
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
            Pedido::Discar { uri } => abrir_uri(env, atividade, "android.intent.action.DIAL", uri),
            Pedido::Escrever { uri } => {
                abrir_uri(env, atividade, "android.intent.action.SENDTO", uri)
            }
            Pedido::Salvar {
                nome,
                tipo,
                conteudo,
                abrir,
            } => {
                let uri = salvar(env, atividade, nome, tipo, conteudo)?;
                if *abrir && mostrar(env, atividade, &uri, tipo).is_err() {
                    // nenhum aplicativo abre este tipo: o arquivo esta' guardado, e e' o que a tela diz
                    env.exception_clear()?;
                }
                Ok(())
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

    /// Uma intencao com a `acao` sobre a `uri`.
    fn abrir_uri(
        env: &mut JNIEnv,
        atividade: &JObject,
        acao: &str,
        uri: &str,
    ) -> jni::errors::Result<()> {
        let texto = env.new_string(uri)?;
        let uri = env
            .call_static_method(
                "android/net/Uri",
                "parse",
                "(Ljava/lang/String;)Landroid/net/Uri;",
                &[(&texto).into()],
            )?
            .l()?;
        let acao = env.new_string(acao)?;
        let intencao = env.new_object(
            "android/content/Intent",
            "(Ljava/lang/String;Landroid/net/Uri;)V",
            &[(&acao).into(), (&uri).into()],
        )?;
        abrir(env, atividade, &intencao)
    }

    /// Grava em Downloads e devolve o endereco do arquivo. Falhou no meio: o pedaco gravado sai.
    fn salvar<'a>(
        env: &mut JNIEnv<'a>,
        atividade: &JObject,
        nome: &str,
        tipo: &str,
        conteudo: &[u8],
    ) -> jni::errors::Result<JObject<'a>> {
        let pasta = env
            .get_static_field(
                "android/provider/MediaStore$Downloads",
                "EXTERNAL_CONTENT_URI",
                "Landroid/net/Uri;",
            )?
            .l()?;
        let valores = env.new_object("android/content/ContentValues", "()V", &[])?;
        for (chave, valor) in [("_display_name", nome), ("mime_type", tipo)] {
            let (chave, valor) = (env.new_string(chave)?, env.new_string(valor)?);
            env.call_method(
                &valores,
                "put",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[(&chave).into(), (&valor).into()],
            )?;
        }
        let arquivos = env
            .call_method(
                atividade,
                "getContentResolver",
                "()Landroid/content/ContentResolver;",
                &[],
            )?
            .l()?;
        let uri = env
            .call_method(
                &arquivos,
                "insert",
                "(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;",
                &[(&pasta).into(), (&valores).into()],
            )?
            .l()?;
        if uri.is_null() {
            return Err(jni::errors::Error::NullPtr("insert"));
        }
        if let Err(e) = escrever_em(env, &arquivos, &uri, conteudo) {
            env.exception_clear()?;
            env.call_method(
                &arquivos,
                "delete",
                "(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I",
                &[
                    (&uri).into(),
                    (&JObject::null()).into(),
                    (&JObject::null()).into(),
                ],
            )?;
            return Err(e);
        }
        Ok(uri)
    }

    fn escrever_em(
        env: &mut JNIEnv,
        arquivos: &JObject,
        uri: &JObject,
        conteudo: &[u8],
    ) -> jni::errors::Result<()> {
        let saida = env
            .call_method(
                arquivos,
                "openOutputStream",
                "(Landroid/net/Uri;)Ljava/io/OutputStream;",
                &[uri.into()],
            )?
            .l()?;
        if saida.is_null() {
            return Err(jni::errors::Error::NullPtr("openOutputStream"));
        }
        let bytes = env.byte_array_from_slice(conteudo)?;
        env.call_method(&saida, "write", "([B)V", &[(&bytes).into()])?;
        env.call_method(&saida, "close", "()V", &[])?;
        Ok(())
    }

    /// Mostra o arquivo no aplicativo que souber abrir o tipo dele (so' leitura).
    fn mostrar(
        env: &mut JNIEnv,
        atividade: &JObject,
        uri: &JObject,
        tipo: &str,
    ) -> jni::errors::Result<()> {
        // Intent.FLAG_GRANT_READ_URI_PERMISSION
        const SO_LER: i32 = 1;
        let acao = env.new_string("android.intent.action.VIEW")?;
        let intencao = env.new_object(
            "android/content/Intent",
            "(Ljava/lang/String;)V",
            &[(&acao).into()],
        )?;
        let tipo = env.new_string(tipo)?;
        env.call_method(
            &intencao,
            "setDataAndType",
            "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
            &[uri.into(), (&tipo).into()],
        )?;
        env.call_method(
            &intencao,
            "addFlags",
            "(I)Landroid/content/Intent;",
            &[JValue::Int(SO_LER)],
        )?;
        abrir(env, atividade, &intencao)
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
        so_como_literal(&script_pela_metade(&[MALVADO]), MALVADO);
        so_como_literal(&script_caixa_vazia(MALVADO), MALVADO);
        so_como_literal(&script_focar_na_folha(MALVADO), MALVADO);
        so_como_literal(&script_focar_no_erro(MALVADO), MALVADO);
        so_como_literal(&script_focar_ponta(MALVADO, true), MALVADO);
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
    fn o_aplicativo_ouve_os_mesmos_eventos_de_uso() {
        for evento in super::EVENTOS_DE_USO {
            assert!(
                super::SCRIPT_USO.contains(&format!("'{evento}'")),
                "{evento}"
            );
        }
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

    #[cfg(feature = "nativo")]
    #[test]
    fn toda_preferencia_tem_nome_que_o_aplicativo_guarda() {
        let p = std::env::temp_dir().join(format!("crm360_chaves_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        let g = crate::guarda::Guarda::em(&p);
        for chave in [
            crate::casca::CHAVE_BARRA,
            crate::hoje::CHAVE_PASSOS,
            crate::pessoas::CHAVE_COLUNAS,
        ] {
            g.gravar_preferencia(chave, "1").unwrap();
            assert_eq!(g.preferencia(chave).as_deref(), Some("1"), "{chave}");
            assert!(chave_antiga(chave).is_some(), "{chave}");
        }
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn so_endereco_da_web_abre_fora() {
        assert!(endereco_da_web("https://wa.me/5534999990000"));
        assert!(endereco_da_web("HTTP://exemplo.com.br"));
        for ruim in [
            "javascript:alert(1)",
            "file:///etc/hosts",
            " https://x",
            "",
            "ç",
        ] {
            assert!(!endereco_da_web(ruim), "{ruim}");
        }
    }

    #[test]
    fn a_diferenca_sai_do_cabecalho_date_da_resposta() {
        let aparelho = time::macros::datetime!(2026-12-27 23:59:58 UTC);
        let d = |s: &str| diferenca(s, aparelho);
        assert_eq!(d("Mon, 28 Dec 2026 00:04:58 GMT"), Some(300));
        assert_eq!(d("Sat, 26 Dec 2026 23:59:58 GMT"), Some(-86_400));
        assert_eq!(d("Sun, 27 Dec 2026 23:59:59 GMT"), Some(0));
        assert_eq!(d("ontem"), None);
    }

    #[test]
    fn o_sorteio_nao_se_repete_e_cabe_na_chave_do_pedido() {
        let v: std::collections::BTreeSet<String> = (0..1000).map(|_| sorteio()).collect();
        assert_eq!(v.len(), 1000);
        assert!(v.iter().all(|s| s.len() == 32));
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
        assert_eq!(
            [DISCA, COMPARTILHA, PELO_APARELHO, IMPRIME],
            [false, false, false, true]
        );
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
        assert_eq!(
            Pedido::escrever(" ana+loja@exemplo.com.br "),
            Some(Pedido::Escrever {
                uri: "mailto:ana%2Bloja@exemplo.com.br".into()
            })
        );
        // nada do endereco vira copia, assunto ou corpo
        assert_eq!(
            uri_de_escrever("a@b.com?bcc=x@y.com&body=oi").as_deref(),
            Some("mailto:a@b.com%3Fbcc%3Dx%40y.com%26body%3Doi")
        );
        assert_eq!(
            [uri_de_escrever("ana"), uri_de_escrever("@b.com")],
            [None, None]
        );
        for (nome, fica) in [
            ("contrato assinado.pdf", "contrato assinado.pdf"),
            ("../../etc/passwd", "_.._etc_passwd"),
            ("a\\b:c*?.pdf", "a_b_c__.pdf"),
            (" \n", "arquivo"),
            ("...", "arquivo"),
        ] {
            assert_eq!(nome_de_arquivo(nome), fica);
        }
        assert_eq!(
            Pedido::salvar("a/b.pdf", "application/pdf", vec![1, 2], true),
            Pedido::Salvar {
                nome: "a_b.pdf".into(),
                tipo: "application/pdf".into(),
                conteudo: vec![1, 2],
                abrir: true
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
    fn os_scripts_da_camera_e_do_arquivo_so_levam_o_valor_como_literal() {
        so_como_literal(&script_arquivo(MALVADO, 10), MALVADO);
        so_como_literal(&script_camera_ligar(MALVADO), MALVADO);
        so_como_literal(&script_camera_foto(MALVADO), MALVADO);
        so_como_literal(&script_camera_quadro(MALVADO, 800), MALVADO);
        let a = script_arquivo("anexar", 10_485_760);
        assert!(a.contains("const teto = 10485760;"), "{a}");
        assert!(a.contains("conteudo: null"), "acima do teto nao le: {a}");
        assert!(script_camera_quadro("camera-video", 800).contains("Math.min(1, 800 /"));
        assert!(script_camera_ligar("v").contains("facingMode: { ideal: 'environment' }"));
        assert!(SCRIPT_CAMERA_DESLIGAR.contains("t.stop()"));
        // o clique no campo de arquivo para na captura (o seletor da WebView abre) e o ouvinte entra uma vez so'
        assert!(SCRIPT_SELETOR.contains("e.stopPropagation(); }, true)"));
        assert!(SCRIPT_SELETOR.starts_with("if (!window.__crm360Seletor)"));
    }

    #[test]
    fn o_quadro_so_vale_com_o_tamanho_que_diz() {
        use base64::Engine as _;
        let b = |v: &[u8]| base64::engine::general_purpose::STANDARD.encode(v);
        let q = QuadroDaPagina {
            w: 3,
            h: 2,
            cinza: b(&[1, 2, 3, 4, 5, 6]),
        }
        .quadro()
        .unwrap();
        assert_eq!((q.largura, q.altura, q.cinza.len()), (3, 2, 6));
        assert!(
            QuadroDaPagina {
                w: 3,
                h: 2,
                cinza: b(&[1, 2, 3])
            }
            .quadro()
            .is_none(),
            "faltando"
        );
        assert!(
            QuadroDaPagina {
                w: 0,
                h: 2,
                cinza: String::new()
            }
            .quadro()
            .is_none(),
            "vazio"
        );
        assert!(
            QuadroDaPagina {
                w: 2001,
                h: 1,
                cinza: b(&[0; 2001])
            }
            .quadro()
            .is_none(),
            "grande"
        );
        assert!(
            QuadroDaPagina {
                w: 1,
                h: 1,
                cinza: "!!".into()
            }
            .quadro()
            .is_none(),
            "base64 torto"
        );
        // o que o script manda vira `QuadroDaPagina`: um nome trocado de um lado so' cala a leitura do QR
        let j: QuadroDaPagina = serde_json::from_str(r#"{"w":1,"h":1,"cinza":"AA=="}"#).unwrap();
        assert!(j.quadro().is_some());
        let s = script_camera_quadro("v", 800);
        assert!(s.contains("return { w, h, cinza: b64(g) };"), "{s}");
        let a: ArquivoDaPagina =
            serde_json::from_str(r#"{"nome":"rg.pdf","bytes":12,"conteudo":null}"#).unwrap();
        assert_eq!(a.conteudo, None);
    }

    #[test]
    fn o_erro_da_camera_diz_o_que_fazer() {
        assert_eq!(erro_da_camera("NotAllowedError"), "camera.sem_permissao");
        assert_eq!(erro_da_camera("SecurityError"), "camera.sem_permissao");
        assert_eq!(erro_da_camera("NotFoundError"), "camera.sem_camera");
        assert_eq!(erro_da_camera("NotReadableError"), "camera.ocupada");
        assert_eq!(erro_da_camera(""), "camera.erro");
        assert_eq!(erro_da_camera("fechada"), "camera.erro");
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
