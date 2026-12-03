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
//! * o cookie da sessao fica com o cliente, como no navegador.

// Mesmo motivo do `api.rs`: o erro carrega campos e fichas parecidas para a tela.
#![allow(clippy::result_large_err)]

use std::sync::RwLock;
use std::time::Duration;

use super::{ErroApi, Metodo};
use crate::textos::t;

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
    /// Cliente para `base` (`https://...` com a autoridade da instalacao em DER, ou `http://127.0.0.1:porta`).
    pub(crate) fn novo(base: &str, autoridade_der: Option<&[u8]>) -> Result<Self, ErroApi> {
        let base = base.trim().trim_end_matches('/');
        let url = reqwest::Url::parse(base).map_err(|_| erro_endereco("app.endereco_invalido"))?;
        let so_o_servidor = url.path() == "/" && url.query().is_none() && url.fragment().is_none();
        if url.host().is_none() || !so_o_servidor {
            return Err(erro_endereco("app.endereco_invalido"));
        }
        let _ = rustls::crypto::ring::default_provider().install_default();
        let construtor = reqwest::Client::builder()
            .cookie_store(true)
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
        let url = format!("{}{caminho}", self.base);
        let pedido = match metodo {
            Metodo::Get => self.http.get(url),
            Metodo::Post => self.http.post(url),
            Metodo::Put => self.http.put(url),
            Metodo::Delete => self.http.delete(url),
        };
        let pedido = match corpo {
            Some(c) => pedido.header("content-type", "application/json").body(c),
            None => pedido,
        };
        let r = pedido.send().await.map_err(|_| ErroApi::rede())?;
        let status = r.status().as_u16();
        let texto = r.text().await.map_err(|_| ErroApi::rede())?;
        Ok((status, texto))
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

static ATUAL: RwLock<Option<Cliente>> = RwLock::new(None);

/// Passa a conversar com `base`; sem chamar antes, todo pedido da' "sem conexao".
pub(crate) fn configurar(base: &str, autoridade_der: Option<&[u8]>) -> Result<(), ErroApi> {
    let c = Cliente::novo(base, autoridade_der)?;
    *ATUAL.write().unwrap_or_else(|e| e.into_inner()) = Some(c);
    Ok(())
}

pub(super) async fn pedir(
    metodo: Metodo,
    url: &str,
    corpo: Option<String>,
) -> Result<(u16, String), ErroApi> {
    let c = ATUAL.read().unwrap_or_else(|e| e.into_inner()).clone();
    match c {
        Some(c) => c.pedir(metodo, url, corpo).await,
        None => Err(ErroApi::rede()),
    }
}

#[cfg(test)]
mod testes {
    use std::sync::{Arc, Mutex};

    use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use tokio_rustls::rustls::{self, ServerConfig};
    use tokio_rustls::TlsAcceptor;

    use super::{Cliente, Metodo};

    struct Autoridade {
        raiz: Vec<u8>,
        servidor: Arc<ServerConfig>,
    }

    /// Autoridade nova e o certificado do servidor (`localhost` e `127.0.0.1`) assinado por ela.
    fn autoridade() -> Autoridade {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca = CertifiedIssuer::self_signed(ca, KeyPair::generate().unwrap()).unwrap();
        let chave = KeyPair::generate().unwrap();
        let folha = CertificateParams::new(vec!["localhost".to_string(), "127.0.0.1".to_string()])
            .unwrap()
            .signed_by(&chave, &ca)
            .unwrap();
        let config = ServerConfig::builder()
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
        let c = Cliente::novo(&format!("http://127.0.0.1:{porta}"), None).unwrap();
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
        assert!(Cliente::novo("http://localhost:8360", None).is_ok());
        assert!(Cliente::novo("http://127.0.0.1:8360/", None).is_ok());
    }

    #[test]
    fn pela_rede_sem_cifra_e_recusado() {
        for base in [
            "http://192.168.0.10:8361",
            "http://10.0.2.2:8360",
            "http://exemplo.com.br",
            "http://127.0.0.1.exemplo.com.br:80",
        ] {
            let e = Cliente::novo(base, None).unwrap_err();
            assert_eq!(e.codigo, "app.endereco", "{base}");
            assert!(
                !e.mensagem.is_empty() && e.mensagem != "app.endereco_sem_cifra",
                "{base}"
            );
        }
    }

    #[test]
    fn com_cifra_sem_a_autoridade_da_instalacao_e_recusado() {
        let e = Cliente::novo("https://192.168.0.10:8361", None).unwrap_err();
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
                Cliente::novo(base, Some(b"x")).unwrap_err().codigo,
                "app.endereco",
                "{base}"
            );
        }
    }

    #[test]
    fn autoridade_que_nao_e_certificado_e_recusada() {
        let e = Cliente::novo("https://192.168.0.10:8361", Some(b"nao e certificado")).unwrap_err();
        assert_eq!(e.codigo, "app.autoridade");
    }

    #[tokio::test]
    async fn com_a_autoridade_da_instalacao_a_conexao_cifrada_fecha() {
        let a = autoridade();
        let (porta, pedidos) = servidor(Some(a.servidor.clone())).await;
        let c = Cliente::novo(&format!("https://127.0.0.1:{porta}"), Some(&a.raiz)).unwrap();
        let (status, _) = c.pedir(Metodo::Get, "/api/v1/saude", None).await.unwrap();
        assert_eq!(status, 200);
        assert!(pedidos.lock().unwrap()[0].starts_with("GET /api/v1/saude "));
    }

    #[tokio::test]
    async fn com_outra_autoridade_a_conexao_nao_fecha() {
        let a = autoridade();
        let outra = autoridade();
        let (porta, pedidos) = servidor(Some(a.servidor.clone())).await;
        let c = Cliente::novo(&format!("https://127.0.0.1:{porta}"), Some(&outra.raiz)).unwrap();
        let e = c
            .pedir(Metodo::Get, "/api/v1/saude", None)
            .await
            .unwrap_err();
        assert_eq!(e.codigo, "rede");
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
        let c = Cliente::novo(&format!("http://127.0.0.1:{porta}"), None).unwrap();
        assert_eq!(
            c.pedir(Metodo::Get, "/api/v1/saude", None)
                .await
                .unwrap_err()
                .codigo,
            "rede"
        );
    }
}
