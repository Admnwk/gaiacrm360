// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A conversa com o servidor fora do navegador (o aplicativo do celular).
//!
//! No navegador quem conversa e' a propria pagina, que nasceu do servidor. No aplicativo a interface roda no
//! aparelho e o Rust fala direto com o servidor da instalacao, por isso as regras ficam aqui:
//!
//! * pela rede, so' conexao cifrada, e so' com a autoridade desta instalacao: nenhuma raiz publica vale, entao o
//!   aplicativo nao aceita outro servidor que se passe pelo da instalacao;
//! * sem cifra, so' o proprio aparelho (`127.0.0.1`/`localhost`), que e' o caminho do encaminhamento de porta usado
//!   no desenvolvimento;
//! * o cookie da sessao fica com o cliente, como no navegador, e no aparelho ele e' guardado na pasta privada do
//!   aplicativo (`guarda.rs`): fechar e abrir o aplicativo nao pede a senha de novo; "Sair" no servidor o apaga;
//! * o pareamento: a pessoa digita o endereco e o codigo que a tela "Uso pela rede" mostra; o aplicativo baixa a
//!   autoridade sem confiar em ninguem, confere o codigo com a impressao digital dela e so' entao passa a usa-la como
//!   a unica raiz.

// Mesmo motivo do `api.rs`: o erro carrega campos e fichas parecidas para a tela.
#![allow(clippy::result_large_err)]

use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use crm360_tipos::rede::{codigo_confere, PORTA_REDE_PADRAO};
use reqwest::cookie::{CookieStore, Jar};
use reqwest::header::HeaderValue;
use sha2::{Digest, Sha256};

use super::{ErroApi, Metodo};
use crate::guarda::{Guarda, Servidor};
use crate::textos::t;

/// O teto do certificado baixado no pareamento: uma autoridade tem perto de 1 KB.
const TETO_DA_AUTORIDADE: usize = 64 * 1024;

/// A vez do servidor atual: sobe a cada troca de servidor (parear, "Trocar de servidor", partida). Quem grava a sessao
/// na pasta segura esta trava e so' grava se ainda e' a vez do seu servidor: a resposta que chega atrasada do servidor
/// antigo nao regrava o cookie dele depois da troca.
static VEZ: Mutex<u64> = Mutex::new(0);

/// Passa a vez (nenhum cliente antigo grava mais a sessao) e faz `f` com a trava na mao.
fn passar_a_vez<T>(f: impl FnOnce() -> T) -> T {
    let mut v = VEZ.lock().unwrap_or_else(|e| e.into_inner());
    *v += 1;
    f()
}

/// O cookie da sessao: o pote do `reqwest` e, no aparelho, a copia na pasta privada, regravada a cada resposta que
/// mexe nele (entrar grava, "Sair" e sessao vencida apagam).
struct PoteGuardado {
    pote: Jar,
    base: reqwest::Url,
    guarda: Option<Guarda>,
    ultimo: Mutex<Option<String>>,
    vez: u64,
}

impl PoteGuardado {
    fn novo(base: reqwest::Url, guarda: Option<Guarda>) -> Self {
        let pote = Jar::default();
        let guardado = guarda.as_ref().and_then(Guarda::sessao);
        if let Some(c) = &guardado {
            for par in c.split(';').map(str::trim).filter(|p| !p.is_empty()) {
                pote.add_cookie_str(par, &base);
            }
        }
        Self {
            pote,
            base,
            guarda,
            ultimo: Mutex::new(guardado),
            vez: *VEZ.lock().unwrap_or_else(|e| e.into_inner()),
        }
    }
}

impl CookieStore for PoteGuardado {
    fn set_cookies(&self, cabecalhos: &mut dyn Iterator<Item = &HeaderValue>, url: &reqwest::Url) {
        self.pote.set_cookies(cabecalhos, url);
        let Some(g) = &self.guarda else { return };
        let agora = self
            .pote
            .cookies(&self.base)
            .and_then(|v| v.to_str().ok().map(str::to_string));
        let mut ultimo = self.ultimo.lock().unwrap_or_else(|e| e.into_inner());
        let vez = VEZ.lock().unwrap_or_else(|e| e.into_inner());
        if *vez != self.vez {
            return; // o servidor ja' foi trocado: a sessao dele nao volta para a pasta
        }
        if *ultimo != agora {
            // sem conseguir gravar, a sessao vale so' ate' fechar o aplicativo
            let _ = g.gravar_sessao(agora.as_deref());
            *ultimo = agora;
        }
    }

    fn cookies(&self, url: &reqwest::Url) -> Option<HeaderValue> {
        self.pote.cookies(url)
    }
}

/// O cliente de um servidor: endereco base (sem `/` no fim) e a conexao configurada.
#[derive(Clone)]
pub(crate) struct Cliente {
    base: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for Cliente {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cliente")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl Cliente {
    /// Cliente para `base` (`https://...` com a autoridade da instalacao em DER, ou `http://127.0.0.1:porta`). Com
    /// `guarda`, o cookie da sessao sobrevive a fechar o aplicativo.
    pub(crate) fn novo(
        base: &str,
        autoridade_der: Option<&[u8]>,
        guarda: Option<Guarda>,
    ) -> Result<Self, ErroApi> {
        let base = base.trim().trim_end_matches('/');
        let url = reqwest::Url::parse(base).map_err(|_| erro_endereco("app.endereco_invalido"))?;
        let so_o_servidor = url.path() == "/" && url.query().is_none() && url.fragment().is_none();
        if url.host().is_none() || !so_o_servidor {
            return Err(erro_endereco("app.endereco_invalido"));
        }
        // aws-lc-rs: inclui a troca de chaves pos-quantica (X25519MLKEM768)
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let construtor = reqwest::Client::builder()
            .cookie_provider(Arc::new(PoteGuardado::novo(url.clone(), guarda)))
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy();
        let construtor = match (url.scheme(), autoridade_der) {
            ("http", _) if eh_o_proprio_aparelho(&url) => construtor,
            ("https", Some(der)) => {
                // a autoridade tem de ser um certificado de verdade antes de virar a unica raiz aceita
                let mut raizes = rustls::RootCertStore::empty();
                raizes
                    .add(rustls::pki_types::CertificateDer::from(der.to_vec()))
                    .map_err(|_| erro_autoridade())?;
                let cert = reqwest::Certificate::from_der(der).map_err(|_| erro_autoridade())?;
                construtor.https_only(true).tls_certs_only([cert])
            }
            ("http" | "https", _) => return Err(erro_endereco("app.endereco_sem_cifra")),
            _ => return Err(erro_endereco("app.endereco_invalido")),
        };
        let http = construtor.build().map_err(|_| ErroApi::rede())?;
        Ok(Self {
            base: base.to_string(),
            http,
        })
    }

    /// Um pedido a `caminho` (`/api/v1/...`): status e corpo.
    pub(crate) async fn pedir(
        &self,
        metodo: Metodo,
        caminho: &str,
        corpo: Option<String>,
    ) -> Result<(u16, String), ErroApi> {
        self.pedir_de(metodo, caminho, corpo, false).await
    }

    /// [`Self::pedir`]; com `sem_uso`, o que a tela faz sozinha, que nao segura a sessao aberta.
    async fn pedir_de(
        &self,
        metodo: Metodo,
        caminho: &str,
        corpo: Option<String>,
        sem_uso: bool,
    ) -> Result<(u16, String), ErroApi> {
        let url = format!("{}{caminho}", self.base);
        let pedido = match metodo {
            Metodo::Get => self.http.get(url),
            Metodo::Post => self.http.post(url),
            Metodo::Put => self.http.put(url),
            Metodo::Delete => self.http.delete(url),
        };
        let prazo = super::prazo_do_pedido(caminho, corpo.as_ref().map_or(0, String::len));
        let pedido = pedido.timeout(prazo);
        let pedido = if sem_uso {
            pedido.header(crm360_tipos::acesso::CABECALHO_SEM_USO, "1")
        } else {
            pedido
        };
        let pedido = match corpo {
            Some(c) => pedido.header("content-type", "application/json").body(c),
            None => pedido,
        };
        let r = pedido.send().await.map_err(|e| erro_da_conexao(&e))?;
        let status = r.status().as_u16();
        crate::plataforma::acertar_relogio(r.headers().get("date").and_then(|v| v.to_str().ok()));
        let texto = r.text().await.map_err(|e| erro_da_conexao(&e))?;
        Ok((status, texto))
    }
}

impl Cliente {
    /// Um arquivo de `caminho`: status, tipo e conteudo.
    async fn baixar(&self, caminho: &str) -> Result<(u16, String, Vec<u8>), ErroApi> {
        let r = self
            .http
            .get(format!("{}{caminho}", self.base))
            .timeout(super::prazo_do_pedido(caminho, 0))
            .send()
            .await
            .map_err(|e| erro_da_conexao(&e))?;
        let status = r.status().as_u16();
        let tipo = r
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            // CALADO-OK: sem o tipo, o Android guarda como arquivo qualquer
            .unwrap_or("application/octet-stream")
            .trim()
            .to_string();
        let corpo = r.bytes().await.map_err(|e| erro_da_conexao(&e))?;
        Ok((status, tipo, corpo.to_vec()))
    }
}

/// `127.0.0.1`, `::1` ou `localhost`: o proprio aparelho (o encaminhamento de porta do desenvolvimento).
fn eh_o_proprio_aparelho(url: &reqwest::Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        None => false,
    }
}

/// O que impediu a conversa: o certificado do servidor nao e' o da instalacao pareada (tentar de novo nao resolve), o
/// prazo que passou depois de conectar (pode ter sido feito), ou falta de conexao.
fn erro_da_conexao(e: &reqwest::Error) -> ErroApi {
    let mut causa: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(c) = causa {
        if matches!(
            c.downcast_ref::<rustls::Error>(),
            Some(rustls::Error::InvalidCertificate(_))
        ) {
            return ErroApi {
                codigo: "app.certificado".into(),
                mensagem: t("app.certificado_nao_confere").into(),
                ..Default::default()
            };
        }
        // o rustls chega dentro de erros de entrada e saida, um dentro do outro, que `source` pula
        let dentro = c
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
            .map(|x| x as &(dyn std::error::Error + 'static));
        causa = dentro.or_else(|| c.source());
    }
    if e.is_timeout() && !e.is_connect() {
        ErroApi::demorou()
    } else {
        ErroApi::rede()
    }
}

fn erro_autoridade() -> ErroApi {
    ErroApi {
        codigo: "app.autoridade".into(),
        mensagem: t("app.autoridade_invalida").into(),
        ..Default::default()
    }
}

fn erro_endereco(chave: &str) -> ErroApi {
    ErroApi {
        codigo: "app.endereco".into(),
        mensagem: t(chave).into(),
        ..Default::default()
    }
}

/// O endereco como a pessoa digitou (`192.168.0.10:8361`, `https://192.168.0.10:8361/`) no formato do cliente:
/// sem esquema vira `https://`, sem porta vira a do uso pela rede. Sem cifra, so' o proprio aparelho.
pub(crate) fn endereco_digitado(digitado: &str) -> Result<String, ErroApi> {
    let d = digitado.trim();
    if d.is_empty() {
        return Err(erro_endereco("app.endereco_invalido"));
    }
    let com_esquema = if d.contains("://") {
        d.to_string()
    } else {
        format!("https://{d}")
    };
    let mut url =
        reqwest::Url::parse(&com_esquema).map_err(|_| erro_endereco("app.endereco_invalido"))?;
    let autoridade = com_esquema
        .split_once("://")
        .map_or("", |(_, resto)| resto.split('/').next().unwrap_or(""));
    // o `Url` esconde a porta 443 digitada: quem decide se houve porta e' o texto
    if url.scheme() == "https" && !digitou_porta(autoridade) {
        let _ = url.set_port(Some(PORTA_REDE_PADRAO));
    }
    let base = url.as_str().trim_end_matches('/').to_string();
    // a mesma regra do cliente: endereco so' do servidor, e sem cifra so' o proprio aparelho
    let so_o_servidor = url.path() == "/" && url.query().is_none() && url.fragment().is_none();
    match url.scheme() {
        _ if url.host().is_none() || !so_o_servidor => Err(erro_endereco("app.endereco_invalido")),
        "https" => Ok(base),
        "http" if eh_o_proprio_aparelho(&url) => Ok(base),
        "http" => Err(erro_endereco("app.endereco_sem_cifra")),
        _ => Err(erro_endereco("app.endereco_invalido")),
    }
}

/// `host:porta` (inclusive `[::1]:8361`) traz porta; `host` e `[::1]` nao.
fn digitou_porta(autoridade: &str) -> bool {
    autoridade
        .rsplit_once(':')
        .is_some_and(|(_, p)| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// O certificado em PEM (o `.crt` do servidor) em DER. So' o primeiro bloco `CERTIFICATE`.
pub(crate) fn pem_para_der(pem: &str) -> Option<Vec<u8>> {
    let (_, resto) = pem.split_once("-----BEGIN CERTIFICATE-----")?;
    let (corpo, _) = resto.split_once("-----END CERTIFICATE-----")?;
    let b64: String = corpo.chars().filter(|c| !c.is_whitespace()).collect();
    let der = STANDARD.decode(b64).ok()?;
    (!der.is_empty()).then_some(der)
}

/// A impressao digital SHA-256 (`AA:BB:...`), a mesma que a tela "Uso pela rede" mostra.
pub(crate) fn impressao(der: &[u8]) -> String {
    Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn erro_app(codigo: &str, chave: &str) -> ErroApi {
    ErroApi {
        codigo: codigo.into(),
        mensagem: t(chave).into(),
        ..Default::default()
    }
}

/// Pareia com o servidor do `endereco`: baixa a autoridade sem confiar (ainda nao ha' em quem confiar), confere o
/// `codigo` com a impressao digital dela e exige que o servidor feche a conexao cifrada com ela. Devolve o que o
/// aplicativo passa a lembrar. No proprio aparelho, sem cifra, o codigo nao entra.
pub(crate) async fn parear(endereco: &str, codigo: &str) -> Result<Servidor, ErroApi> {
    let base = endereco_digitado(endereco)?;
    if base.starts_with("http://") {
        let c = Cliente::novo(&base, None, None)?;
        exigir_saude(&c).await?;
        return Ok(Servidor {
            base,
            autoridade: None,
        });
    }
    // aws-lc-rs: inclui a troca de chaves pos-quantica (X25519MLKEM768)
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    // so' para baixar o certificado publico: o que chega so' vale depois de o codigo conferir
    let sem_confianca = reqwest::Client::builder()
        .tls_danger_accept_invalid_certs(true)
        .https_only(true)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
        .map_err(|_| ErroApi::rede())?;
    let mut r = sem_confianca
        .get(format!("{base}/api/v1/rede/autoridade.crt"))
        .send()
        .await
        .map_err(|_| ErroApi::rede())?;
    if r.status().as_u16() != 200 {
        return Err(erro_app("app.sem_autoridade", "app.sem_autoridade"));
    }
    let mut corpo = Vec::new();
    while let Some(pedaco) = r.chunk().await.map_err(|_| ErroApi::rede())? {
        corpo.extend_from_slice(&pedaco);
        if corpo.len() > TETO_DA_AUTORIDADE {
            return Err(erro_autoridade());
        }
    }
    let der = std::str::from_utf8(&corpo)
        .ok()
        .and_then(pem_para_der)
        .ok_or_else(erro_autoridade)?;
    if !codigo_confere(&impressao(&der), codigo) {
        return Err(erro_app("app.codigo", "app.codigo_nao_confere"));
    }
    let c = Cliente::novo(&base, Some(&der), None)?;
    exigir_saude(&c).await?;
    Ok(Servidor {
        base,
        autoridade: Some(der),
    })
}

/// O servidor responde a saude pela conexao que o cliente aceita.
async fn exigir_saude(c: &Cliente) -> Result<(), ErroApi> {
    match c.pedir(Metodo::Get, "/api/v1/saude", None).await? {
        (200, _) => Ok(()),
        _ => Err(erro_app("app.sem_autoridade", "app.sem_autoridade")),
    }
}

/// Com quem o aplicativo conversa agora e onde ele guarda o que lembra.
struct Atual {
    cliente: Option<Cliente>,
    guarda: Option<Guarda>,
}

static ATUAL: RwLock<Atual> = RwLock::new(Atual {
    cliente: None,
    guarda: None,
});

/// Passa a conversar com `base`; sem chamar antes, todo pedido da' "sem conexao".
pub(crate) fn configurar(base: &str, autoridade_der: Option<&[u8]>) -> Result<(), ErroApi> {
    let mut a = ATUAL.write().unwrap_or_else(|e| e.into_inner());
    passar_a_vez(|| ());
    a.cliente = Some(Cliente::novo(base, autoridade_der, a.guarda.clone())?);
    Ok(())
}

/// A partida do aplicativo: o servidor pareado (com a sessao lembrada); sem ele, o `reserva` (o endereco dado na
/// compilacao, para o desenvolvimento). `false` = precisa parear.
pub(crate) fn iniciar(guarda: Option<Guarda>, reserva: Option<&str>) -> bool {
    let pareado = guarda.as_ref().and_then(Guarda::servidor);
    ATUAL.write().unwrap_or_else(|e| e.into_inner()).guarda = guarda;
    match (pareado, reserva) {
        (Some(s), _) => configurar(&s.base, s.autoridade.as_deref()).is_ok(),
        (None, Some(r)) => configurar(r, None).is_ok(),
        (None, None) => false,
    }
}

/// O endereco do servidor com quem o aplicativo conversa agora.
pub(crate) fn base_atual() -> Option<String> {
    ATUAL
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .cliente
        .as_ref()
        .map(|c| c.base.clone())
}

/// A pasta privada do aplicativo, se houver (no Android).
pub(crate) fn guarda_atual() -> Option<Guarda> {
    ATUAL
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .guarda
        .clone()
}

/// Ha' com quem conversar.
pub(crate) fn configurado() -> bool {
    ATUAL
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .cliente
        .is_some()
}

/// Lembra o servidor recem-pareado e passa a conversar com ele (sem sessao: a pessoa entra de novo).
pub(crate) fn lembrar(s: &Servidor) -> Result<(), ErroApi> {
    let guarda = ATUAL
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .guarda
        .clone();
    if let Some(g) = &guarda {
        guardar_troca(g, s).map_err(|_| erro_app("app.nao_gravou", "app.nao_gravou"))?;
    }
    configurar(&s.base, s.autoridade.as_deref())
}

/// Grava o servidor novo na pasta. A sessao do antigo sai ANTES: se ficasse, na proxima partida o cookie dela iria
/// para o novo.
fn guardar_troca(g: &Guarda, s: &Servidor) -> std::io::Result<()> {
    passar_a_vez(|| g.gravar_sessao(None).and_then(|()| g.gravar_servidor(s)))
}

/// "Trocar de servidor": esquece o servidor e a sessao; o proximo passo e' parear de novo. `Err` = a pasta nao
/// apagou: fechado sem parear, o aplicativo voltaria ao servidor antigo (a tela de parear avisa).
pub(crate) fn esquecer() -> Result<(), ErroApi> {
    let mut a = ATUAL.write().unwrap_or_else(|e| e.into_inner());
    a.cliente = None;
    match &a.guarda {
        Some(g) => passar_a_vez(|| g.esquecer())
            .map_err(|_| erro_app("app.nao_esqueceu", "app.nao_esqueceu")),
        None => {
            passar_a_vez(|| ());
            Ok(())
        }
    }
}

pub(super) async fn pedir(
    metodo: Metodo,
    url: &str,
    corpo: Option<String>,
    sem_uso: bool,
) -> Result<(u16, String), ErroApi> {
    let c = ATUAL
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .cliente
        .clone();
    match c {
        Some(c) => c.pedir_de(metodo, url, corpo, sem_uso).await,
        None => Err(ErroApi::rede()),
    }
}

/// Um arquivo do servidor atual: status, tipo e conteudo.
pub(super) async fn baixar(caminho: &str) -> Result<(u16, String, Vec<u8>), ErroApi> {
    let c = ATUAL
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .cliente
        .clone();
    match c {
        Some(c) => c.baixar(caminho).await,
        None => Err(ErroApi::rede()),
    }
}

#[cfg(test)]
mod testes {
    use super::erro_da_conexao;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use tokio_rustls::rustls::{self, ServerConfig};
    use tokio_rustls::TlsAcceptor;

    use super::{
        endereco_digitado, guardar_troca, impressao, parear, passar_a_vez, pem_para_der, Cliente,
        Metodo, PoteGuardado,
    };
    use crate::guarda::{Guarda, Servidor};
    use reqwest::cookie::CookieStore;
    use reqwest::header::HeaderValue;

    /// Os testes que passam a vez rodam um de cada vez (a vez e' do processo inteiro).
    static UM_DE_CADA_VEZ: Mutex<()> = Mutex::new(());
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use crm360_tipos::rede::codigo_de_pareamento;

    struct Autoridade {
        raiz: Vec<u8>,
        servidor: Arc<ServerConfig>,
    }

    /// Autoridade nova e o certificado do servidor (`localhost` e `127.0.0.1`) assinado por ela.
    fn autoridade() -> Autoridade {
        // aws-lc-rs: inclui a troca de chaves pos-quantica (X25519MLKEM768)
        let provedor = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let _ = provedor.as_ref().clone().install_default();
        let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca = CertifiedIssuer::self_signed(ca, KeyPair::generate().unwrap()).unwrap();
        let chave = KeyPair::generate().unwrap();
        let folha = CertificateParams::new(vec!["localhost".to_string(), "127.0.0.1".to_string()])
            .unwrap()
            .signed_by(&chave, &ca)
            .unwrap();
        let config = ServerConfig::builder_with_provider(provedor)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![folha.der().clone(), ca.der().clone()],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(chave.serialize_der())),
            )
            .unwrap();
        Autoridade {
            raiz: ca.der().to_vec(),
            servidor: Arc::new(config),
        }
    }

    /// Le um pedido HTTP/1.1 inteiro (cabecalho + corpo pelo `content-length`).
    async fn ler_pedido<S: AsyncRead + Unpin>(s: &mut S) -> String {
        let mut dados = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = s.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            dados.extend_from_slice(&buf[..n]);
            let texto = String::from_utf8_lossy(&dados).to_string();
            if let Some(fim) = texto.find("\r\n\r\n") {
                let tamanho = texto[..fim]
                    .lines()
                    .find_map(|l| {
                        let l = l.to_ascii_lowercase();
                        l.strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if dados.len() >= fim + 4 + tamanho {
                    return texto;
                }
            }
        }
        String::from_utf8_lossy(&dados).to_string()
    }

    /// Responde cada pedido com `status` e um corpo JSON; o 1o leva um cookie de sessao. Guarda os pedidos.
    async fn atender<S: AsyncRead + AsyncWrite + Unpin>(
        mut s: S,
        n: usize,
        pedidos: Arc<Mutex<Vec<String>>>,
    ) {
        let p = ler_pedido(&mut s).await;
        pedidos.lock().unwrap().push(p);
        let corpo = r#"{"ok":true}"#;
        let cookie = if n == 0 {
            "set-cookie: crm360=abc123; Path=/; HttpOnly\r\n"
        } else {
            ""
        };
        let r = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n{cookie}content-length: {}\r\nconnection: close\r\n\r\n{corpo}",
            corpo.len()
        );
        s.write_all(r.as_bytes()).await.unwrap();
        s.shutdown().await.ok();
    }

    async fn servidor(tls: Option<Arc<ServerConfig>>) -> (u16, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let porta = l.local_addr().unwrap().port();
        let pedidos = Arc::new(Mutex::new(Vec::new()));
        let p = pedidos.clone();
        tokio::spawn(async move {
            let mut n = 0;
            while let Ok((s, _)) = l.accept().await {
                match &tls {
                    Some(cfg) => {
                        if let Ok(s) = TlsAcceptor::from(cfg.clone()).accept(s).await {
                            atender(s, n, p.clone()).await;
                        }
                    }
                    None => atender(s, n, p.clone()).await,
                }
                n += 1;
            }
        });
        (porta, pedidos)
    }

    #[tokio::test]
    async fn no_proprio_aparelho_sem_cifra_conversa_e_guarda_o_cookie_da_sessao() {
        let (porta, pedidos) = servidor(None).await;
        let c = Cliente::novo(&format!("http://127.0.0.1:{porta}"), None, None).unwrap();
        let (status, corpo) = c
            .pedir(
                Metodo::Post,
                "/api/v1/sessao",
                Some(r#"{"login":"admin"}"#.into()),
            )
            .await
            .unwrap();
        assert_eq!((status, corpo.as_str()), (200, r#"{"ok":true}"#));
        c.pedir(Metodo::Get, "/api/v1/eu", None).await.unwrap();
        let p = pedidos.lock().unwrap().clone();
        assert!(p[0].starts_with("POST /api/v1/sessao "), "{}", p[0]);
        assert!(
            p[0].to_ascii_lowercase()
                .contains("content-type: application/json"),
            "{}",
            p[0]
        );
        assert!(p[0].ends_with(r#"{"login":"admin"}"#), "{}", p[0]);
        assert!(p[1].starts_with("GET /api/v1/eu "), "{}", p[1]);
        assert!(
            p[1].contains("crm360=abc123"),
            "o 2o pedido nao levou o cookie: {}",
            p[1]
        );
        assert!(!p[0].contains("crm360=abc123"), "{}", p[0]);
    }

    #[tokio::test]
    async fn localhost_sem_cifra_tambem_vale() {
        assert!(Cliente::novo("http://localhost:8360", None, None).is_ok());
        assert!(Cliente::novo("http://127.0.0.1:8360/", None, None).is_ok());
    }

    #[test]
    fn pela_rede_sem_cifra_e_recusado() {
        for base in [
            "http://192.168.0.10:8361",
            "http://10.0.2.2:8360",
            "http://exemplo.com.br",
            "http://127.0.0.1.exemplo.com.br:80",
        ] {
            let e = Cliente::novo(base, None, None).unwrap_err();
            assert_eq!(e.codigo, "app.endereco", "{base}");
            assert!(
                !e.mensagem.is_empty() && e.mensagem != "app.endereco_sem_cifra",
                "{base}"
            );
        }
    }

    #[test]
    fn com_cifra_sem_a_autoridade_da_instalacao_e_recusado() {
        let e = Cliente::novo("https://192.168.0.10:8361", None, None).unwrap_err();
        assert_eq!(e.codigo, "app.endereco");
    }

    #[test]
    fn endereco_que_nao_e_endereco_e_recusado() {
        for base in [
            "",
            "192.168.0.10:8361",
            "ftp://192.168.0.10",
            "https://",
            "https://192.168.0.10:8361/outro",
            "https://192.168.0.10:8361/?x=1",
            "https://192.168.0.10:8361/#a",
        ] {
            assert_eq!(
                Cliente::novo(base, Some(b"x"), None).unwrap_err().codigo,
                "app.endereco",
                "{base}"
            );
        }
    }

    #[test]
    fn autoridade_que_nao_e_certificado_e_recusada() {
        let e = Cliente::novo(
            "https://192.168.0.10:8361",
            Some(b"nao e certificado"),
            None,
        )
        .unwrap_err();
        assert_eq!(e.codigo, "app.autoridade");
    }

    #[tokio::test]
    async fn com_a_autoridade_da_instalacao_a_conexao_cifrada_fecha() {
        let a = autoridade();
        let (porta, pedidos) = servidor(Some(a.servidor.clone())).await;
        let c = Cliente::novo(&format!("https://127.0.0.1:{porta}"), Some(&a.raiz), None).unwrap();
        let (status, _) = c.pedir(Metodo::Get, "/api/v1/saude", None).await.unwrap();
        assert_eq!(status, 200);
        assert!(pedidos.lock().unwrap()[0].starts_with("GET /api/v1/saude "));
    }

    #[tokio::test]
    async fn com_outra_autoridade_a_conexao_nao_fecha() {
        let a = autoridade();
        let outra = autoridade();
        let (porta, pedidos) = servidor(Some(a.servidor.clone())).await;
        let c = Cliente::novo(
            &format!("https://127.0.0.1:{porta}"),
            Some(&outra.raiz),
            None,
        )
        .unwrap();
        let e = c
            .pedir(Metodo::Get, "/api/v1/saude", None)
            .await
            .unwrap_err();
        // nao e' "sem conexao": tentar de novo nao resolve, e pode ser outra rede
        assert_eq!(e.codigo, "app.certificado");
        assert!(
            pedidos.lock().unwrap().is_empty(),
            "o pedido nao pode sair sem a cadeia fechar"
        );
    }

    #[tokio::test]
    async fn servidor_que_nao_responde_vira_sem_conexao() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let porta = l.local_addr().unwrap().port();
        drop(l);
        let c = Cliente::novo(&format!("http://127.0.0.1:{porta}"), None, None).unwrap();
        assert_eq!(
            c.pedir(Metodo::Get, "/api/v1/saude", None)
                .await
                .unwrap_err()
                .codigo,
            "rede"
        );
    }

    #[tokio::test]
    async fn servidor_que_atende_e_nao_responde_a_tempo_diz_que_pode_ter_sido_feito() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let porta = l.local_addr().unwrap().port();
        // aceita a conexao e fica quieto
        let quieto = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(30)).await;
            drop(s);
        });
        let e = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(format!("http://127.0.0.1:{porta}/"))
            .timeout(Duration::from_millis(300))
            .send()
            .await
            .unwrap_err();
        let e = erro_da_conexao(&e);
        assert_eq!(e.codigo, "rede.demorou");
        assert!(e.incerto());
        quieto.abort();
    }

    /// O `.crt` como o servidor entrega (PEM em linhas de 64).
    fn pem(der: &[u8]) -> String {
        let b64 = STANDARD.encode(der);
        let mut s = String::from("-----BEGIN CERTIFICATE-----\n");
        for l in b64.as_bytes().chunks(64) {
            s.push_str(std::str::from_utf8(l).unwrap());
            s.push('\n');
        }
        s + "-----END CERTIFICATE-----\n"
    }

    /// Servidor que responde pelo caminho: `rota(caminho, n)` da' (status, cabecalhos extras, corpo).
    type Rota = Arc<dyn Fn(&str, usize) -> (u16, String, String) + Send + Sync>;

    async fn servidor_de_rotas(
        tls: Option<Arc<ServerConfig>>,
        rota: Rota,
    ) -> (u16, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let porta = l.local_addr().unwrap().port();
        let pedidos = Arc::new(Mutex::new(Vec::new()));
        let p = pedidos.clone();
        tokio::spawn(async move {
            let mut n = 0;
            while let Ok((s, _)) = l.accept().await {
                let (p, rota) = (p.clone(), rota.clone());
                let responder = move |pedido: String| {
                    let caminho = pedido.split(' ').nth(1).unwrap_or("").to_string();
                    p.lock().unwrap().push(pedido);
                    let (status, extra, corpo) = rota(&caminho, n);
                    format!(
                        "HTTP/1.1 {status} X\r\ncontent-length: {}\r\n{extra}connection: close\r\n\r\n{corpo}",
                        corpo.len()
                    )
                };
                match &tls {
                    Some(cfg) => {
                        if let Ok(mut s) = TlsAcceptor::from(cfg.clone()).accept(s).await {
                            let r = responder(ler_pedido(&mut s).await);
                            s.write_all(r.as_bytes()).await.ok();
                            s.shutdown().await.ok();
                        }
                    }
                    None => {
                        let mut s = s;
                        let r = responder(ler_pedido(&mut s).await);
                        s.write_all(r.as_bytes()).await.ok();
                        s.shutdown().await.ok();
                    }
                }
                n += 1;
            }
        });
        (porta, pedidos)
    }

    /// O servidor da instalacao: entrega `crt` como a autoridade e responde a saude.
    fn rotas_da_instalacao(crt: String) -> Rota {
        Arc::new(move |caminho, _| match caminho {
            "/api/v1/rede/autoridade.crt" => (200, String::new(), crt.clone()),
            "/api/v1/saude" => (200, String::new(), r#"{"ok":true}"#.into()),
            _ => (404, String::new(), String::new()),
        })
    }

    fn pasta(nome: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("crm360_nativo_{nome}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn sem_apagar_a_sessao_antiga_o_servidor_novo_nao_fica_gravado() {
        let _serie = UM_DE_CADA_VEZ.lock().unwrap_or_else(|e| e.into_inner());
        let p = pasta("troca");
        let g = Guarda::em(&p);
        // a sessao que nao se apaga: no lugar do arquivo, uma pasta com algo dentro
        std::fs::create_dir_all(p.join("sessao").join("preso")).unwrap();
        let novo = Servidor {
            base: "https://192.168.0.20:8361".into(),
            autoridade: Some(vec![1, 2, 3]),
        };
        assert!(guardar_troca(&g, &novo).is_err());
        assert_eq!(
            g.servidor(),
            None,
            "o cookie do antigo iria para o novo na proxima partida"
        );
        std::fs::remove_dir_all(p.join("sessao")).unwrap();
        guardar_troca(&g, &novo).unwrap();
        assert_eq!(g.servidor(), Some(novo));
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn resposta_atrasada_do_servidor_antigo_nao_regrava_a_sessao() {
        let _serie = UM_DE_CADA_VEZ.lock().unwrap_or_else(|e| e.into_inner());
        let p = pasta("atrasada");
        let g = Guarda::em(&p);
        let url = reqwest::Url::parse("https://192.168.0.10:8361").unwrap();
        let pote = PoteGuardado::novo(url.clone(), Some(g.clone()));
        let cookie = |v: &str| {
            HeaderValue::from_str(&format!("__Host-crm360_sessao={v}; Path=/; Secure")).unwrap()
        };
        pote.set_cookies(&mut [&cookie("a")].into_iter(), &url);
        assert!(
            g.sessao().is_some_and(|s| s.contains("=a")),
            "{:?}",
            g.sessao()
        );
        // "Trocar de servidor" apaga a pasta; depois chega a resposta que estava a caminho
        passar_a_vez(|| g.esquecer()).unwrap();
        pote.set_cookies(&mut [&cookie("b")].into_iter(), &url);
        assert_eq!(g.sessao(), None);
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn o_endereco_digitado_vira_https_com_a_porta_da_rede() {
        for (d, esperado) in [
            ("192.168.0.10:8361", "https://192.168.0.10:8361"),
            ("192.168.0.10", "https://192.168.0.10:8361"),
            (" https://192.168.0.10:9000/ ", "https://192.168.0.10:9000"),
            ("https://192.168.0.10:443", "https://192.168.0.10"),
            ("crm.exemplo.com.br", "https://crm.exemplo.com.br:8361"),
            ("[fd00::5]:8361", "https://[fd00::5]:8361"),
            ("[fd00::5]", "https://[fd00::5]:8361"),
            ("http://127.0.0.1:8360", "http://127.0.0.1:8360"),
        ] {
            assert_eq!(endereco_digitado(d).as_deref(), Ok(esperado), "{d}");
        }
        for d in [
            "",
            "   ",
            "http://192.168.0.10:8361",
            "192.168.0.10:8361/outro",
            "192.168.0.10:8361?x=1",
            "ftp://192.168.0.10",
            "https://",
        ] {
            assert_eq!(
                endereco_digitado(d).unwrap_err().codigo,
                "app.endereco",
                "{d}"
            );
        }
    }

    #[test]
    fn o_pem_volta_ao_der_e_lixo_nao() {
        let a = autoridade();
        assert_eq!(pem_para_der(&pem(&a.raiz)), Some(a.raiz.clone()));
        let crlf = pem(&a.raiz).replace('\n', "\r\n");
        assert_eq!(pem_para_der(&crlf), Some(a.raiz.clone()));
        for ruim in [
            "",
            "nao e certificado",
            "-----BEGIN CERTIFICATE-----\n%%%\n-----END CERTIFICATE-----\n",
            "-----BEGIN CERTIFICATE-----\n\n-----END CERTIFICATE-----\n",
            "-----BEGIN CERTIFICATE-----\nAAAA\n",
        ] {
            assert_eq!(pem_para_der(ruim), None, "{ruim}");
        }
    }

    #[tokio::test]
    async fn com_o_codigo_certo_pareia_e_lembra_a_autoridade() {
        let a = autoridade();
        let (porta, pedidos) =
            servidor_de_rotas(Some(a.servidor.clone()), rotas_da_instalacao(pem(&a.raiz))).await;
        let codigo = codigo_de_pareamento(&impressao(&a.raiz));
        let s = parear(&format!("127.0.0.1:{porta}"), &codigo.to_lowercase())
            .await
            .unwrap();
        assert_eq!(s.base, format!("https://127.0.0.1:{porta}"));
        assert_eq!(s.autoridade.as_deref(), Some(a.raiz.as_slice()));
        let p = pedidos.lock().unwrap().clone();
        assert!(
            p[0].starts_with("GET /api/v1/rede/autoridade.crt "),
            "{}",
            p[0]
        );
        assert!(p[1].starts_with("GET /api/v1/saude "), "{}", p[1]);
    }

    #[tokio::test]
    async fn com_o_codigo_errado_nao_pareia_nem_pergunta_mais_nada() {
        let a = autoridade();
        let (porta, pedidos) =
            servidor_de_rotas(Some(a.servidor.clone()), rotas_da_instalacao(pem(&a.raiz))).await;
        let outro = codigo_de_pareamento(&impressao(&autoridade().raiz));
        let e = parear(&format!("127.0.0.1:{porta}"), &outro)
            .await
            .unwrap_err();
        assert_eq!(e.codigo, "app.codigo");
        assert!(!e.mensagem.is_empty() && e.mensagem != "app.codigo_nao_confere");
        assert_eq!(pedidos.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn autoridade_entregue_que_nao_e_a_do_servidor_nao_pareia() {
        // quem esta no meio entrega a propria autoridade (e o codigo dela), mas o servidor de verdade e' outro
        let verdadeira = autoridade();
        let falsa = autoridade();
        let (porta, _) = servidor_de_rotas(
            Some(verdadeira.servidor.clone()),
            rotas_da_instalacao(pem(&falsa.raiz)),
        )
        .await;
        let codigo = codigo_de_pareamento(&impressao(&falsa.raiz));
        let e = parear(&format!("127.0.0.1:{porta}"), &codigo)
            .await
            .unwrap_err();
        assert_eq!(e.codigo, "app.certificado");
    }

    #[tokio::test]
    async fn sem_autoridade_ou_com_certificado_ruim_nao_pareia() {
        let a = autoridade();
        let codigo = codigo_de_pareamento(&impressao(&a.raiz));
        let sem: Rota = Arc::new(|_, _| (404, String::new(), String::new()));
        let (porta, _) = servidor_de_rotas(Some(a.servidor.clone()), sem).await;
        let e = parear(&format!("127.0.0.1:{porta}"), &codigo)
            .await
            .unwrap_err();
        assert_eq!(e.codigo, "app.sem_autoridade");
        assert!(!e.mensagem.is_empty() && e.mensagem != "app.sem_autoridade");

        let (porta, _) = servidor_de_rotas(
            Some(a.servidor.clone()),
            rotas_da_instalacao("nao e certificado".into()),
        )
        .await;
        let e = parear(&format!("127.0.0.1:{porta}"), &codigo)
            .await
            .unwrap_err();
        assert_eq!(e.codigo, "app.autoridade");

        // o teto: um corpo enorme nao enche a memoria do celular
        let grande = format!("{}{}", pem(&a.raiz), "x".repeat(70 * 1024));
        let (porta, _) =
            servidor_de_rotas(Some(a.servidor.clone()), rotas_da_instalacao(grande)).await;
        let e = parear(&format!("127.0.0.1:{porta}"), &codigo)
            .await
            .unwrap_err();
        assert_eq!(e.codigo, "app.autoridade");
    }

    #[tokio::test]
    async fn no_proprio_aparelho_sem_cifra_pareia_sem_codigo() {
        let (porta, _) = servidor_de_rotas(None, rotas_da_instalacao(String::new())).await;
        let s = parear(&format!("http://127.0.0.1:{porta}"), "")
            .await
            .unwrap();
        assert_eq!(s.base, format!("http://127.0.0.1:{porta}"));
        assert_eq!(s.autoridade, None);
    }

    #[tokio::test]
    async fn a_sessao_sobrevive_a_fechar_o_aplicativo_e_sair_apaga() {
        let rota: Rota = Arc::new(|caminho, _| match caminho {
            "/api/v1/sessao" => (
                200,
                "set-cookie: crm360=abc123; Path=/; HttpOnly; SameSite=Strict; Max-Age=3600\r\n"
                    .into(),
                "{}".into(),
            ),
            "/api/v1/sair" => (
                200,
                "set-cookie: crm360=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0\r\n".into(),
                "{}".into(),
            ),
            _ => (200, String::new(), "{}".into()),
        });
        let (porta, pedidos) = servidor_de_rotas(None, rota).await;
        let base = format!("http://127.0.0.1:{porta}");
        let p = pasta("sessao");
        let c = Cliente::novo(&base, None, Some(Guarda::em(&p))).unwrap();
        c.pedir(Metodo::Post, "/api/v1/sessao", Some("{}".into()))
            .await
            .unwrap();
        assert_eq!(Guarda::em(&p).sessao().as_deref(), Some("crm360=abc123"));
        drop(c);
        // o aplicativo abre de novo: o 1o pedido ja' leva a sessao
        let c = Cliente::novo(&base, None, Some(Guarda::em(&p))).unwrap();
        c.pedir(Metodo::Get, "/api/v1/eu", None).await.unwrap();
        let segundo = pedidos.lock().unwrap()[1].clone();
        assert!(segundo.contains("crm360=abc123"), "{segundo}");
        c.pedir(Metodo::Post, "/api/v1/sair", None).await.unwrap();
        assert_eq!(Guarda::em(&p).sessao(), None);
        let c = Cliente::novo(&base, None, Some(Guarda::em(&p))).unwrap();
        c.pedir(Metodo::Get, "/api/v1/eu", None).await.unwrap();
        let quarto = pedidos.lock().unwrap()[3].clone();
        assert!(!quarto.contains("crm360="), "{quarto}");
        let _ = std::fs::remove_dir_all(&p);
    }
}
