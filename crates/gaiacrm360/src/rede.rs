// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O uso pela rede: o IP da maquina e o ouvinte HTTPS para os outros computadores. A regra e os certificados sao do
//! nucleo (`crm360_core::rede`).
//!
//! O aperto de mao do TLS acontece numa tarefa por conexao, com prazo: um computador lento (ou alguem que abre a
//! conexao e nao fala) nao segura as outras. So' a conexao cifrada chega ao roteador.

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use crm360_core::rede::Certificados;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Semaphore};
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::server::TlsStream;
use tokio_rustls::TlsAcceptor;

use crate::atendimento::{PorEndereco, UmPorMinuto};

/// Quanto o aperto de mao do TLS pode levar.
pub(crate) const PRAZO_DO_APERTO: Duration = Duration::from_secs(10);

/// Quantos apertos de mao correm ao mesmo tempo; o seguinte espera.
const APERTOS: usize = 256;

/// O IP da maquina na rede: o da rota padrao. O socket UDP so' escolhe a rota; nada sai pela rede. Sem rede, `None`.
pub(crate) fn ip_da_rede() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    // 192.0.2.1 e' de documentacao (TEST-NET-1): nunca recebe nada, so' serve para a escolha da rota
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// Os enderecos para a equipe abrir.
pub(crate) fn enderecos(ip: Option<IpAddr>, porta: u16) -> Vec<String> {
    ip.map(|i| match i {
        IpAddr::V4(v) => format!("https://{v}:{porta}"),
        IpAddr::V6(v) => format!("https://[{v}]:{porta}"),
    })
    .into_iter()
    .collect()
}

fn config_tls(c: &Certificados) -> Result<ServerConfig, String> {
    // aws-lc-rs: inclui a troca de chaves pos-quantica (X25519MLKEM768)
    let provedor = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let mut cfg = ServerConfig::builder_with_provider(provedor)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("tls: {e}"))?
        .with_no_client_auth()
        .with_single_cert(
            vec![
                CertificateDer::from(c.folha.clone()),
                CertificateDer::from(c.autoridade.clone()),
            ],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(c.chave.clone())),
        )
        .map_err(|e| format!("tls: {e}"))?;
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(cfg)
}

/// O ouvinte HTTPS: as conexoes ja' cifradas, com o endereco de quem conectou.
pub(crate) struct OuvinteTls {
    chegadas: mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
    local: SocketAddr,
}

/// Abre o ouvinte em `endereco` com os certificados.
pub(crate) async fn ouvinte(endereco: SocketAddr, c: &Certificados) -> Result<OuvinteTls, String> {
    let aceitador = TlsAcceptor::from(Arc::new(config_tls(c)?));
    let tcp = TcpListener::bind(endereco)
        .await
        .map_err(|e| format!("nao consegui abrir {endereco}: {e}"))?;
    let local = tcp.local_addr().map_err(|e| e.to_string())?;
    let (envia, chegadas) = mpsc::channel(64);
    let apertos = Arc::new(Semaphore::new(APERTOS));
    let por_endereco = PorEndereco::novo(APERTOS / 4);
    tokio::spawn(async move {
        let mut demais = UmPorMinuto::default();
        loop {
            let vez = apertos.clone().acquire_owned().await;
            let (conexao, de) = match tcp.accept().await {
                Ok(x) => x,
                Err(e) => {
                    tracing::warn!(erro = %e, "conexao da rede recusada");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            };
            // um endereco so' nao segura todos os apertos
            let Some(do_endereco) = por_endereco.entrar(de.ip()) else {
                if demais.agora() {
                    tracing::warn!(de = %de.ip(), "apertos de mao demais do mesmo endereco: recusado");
                }
                continue;
            };
            let aceitador = aceitador.clone();
            let entrega = envia.clone();
            tokio::spawn(async move {
                let _vez = (vez, do_endereco);
                match tokio::time::timeout(PRAZO_DO_APERTO, aceitador.accept(conexao)).await {
                    Ok(Ok(cifrada)) => {
                        if entrega.send((cifrada, de)).await.is_err() {
                            tracing::debug!(de = %de, "conexao chegou com o servidor parando");
                        }
                    }
                    // certificado que o navegador ainda nao conhece, porta varrida, conexao lenta: so' fecha
                    Ok(Err(e)) => tracing::debug!(de = %de, erro = %e, "aperto de mao recusado"),
                    Err(_) => tracing::debug!(de = %de, "aperto de mao sem resposta"),
                }
            });
            if envia.is_closed() {
                return;
            }
        }
    });
    Ok(OuvinteTls { chegadas, local })
}

impl axum::serve::Listener for OuvinteTls {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            if let Some(x) = self.chegadas.recv().await {
                return x;
            }
            // o laco de aceite acabou (nao acontece com o servidor no ar): espera sem girar
            std::future::pending::<()>().await;
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        Ok(self.local)
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use axum::extract::ConnectInfo;
    use axum::routing::get;
    use crm360_core::banco::Banco;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_rustls::rustls::{ClientConfig, RootCertStore};
    use tokio_rustls::TlsConnector;

    async fn certificados() -> Certificados {
        let b = Banco::em_memoria().await.unwrap();
        crm360_core::rede::certificados(&b, None, crm360_core::tempo::agora())
            .await
            .unwrap()
    }

    async fn no_ar(c: &Certificados) -> SocketAddr {
        let o = ouvinte("127.0.0.1:0".parse().unwrap(), c).await.unwrap();
        let end = o.local;
        let app = axum::Router::new().route(
            "/quem",
            get(|ConnectInfo(de): ConnectInfo<SocketAddr>| async move { de.ip().to_string() }),
        );
        tokio::spawn(async move {
            crate::atendimento::atender(o, app, Default::default(), std::future::pending()).await;
        });
        end
    }

    /// Um pedido HTTPS confiando so' na autoridade `raiz`, pelo nome `nome`. Devolve a resposta inteira.
    async fn pedir(end: SocketAddr, raiz: &[u8], nome: &str) -> Result<String, String> {
        let mut raizes = RootCertStore::empty();
        raizes.add(CertificateDer::from(raiz.to_vec())).unwrap();
        // aws-lc-rs: inclui a troca de chaves pos-quantica (X25519MLKEM768)
        let provedor = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
        let cfg = ClientConfig::builder_with_provider(provedor)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(raizes)
            .with_no_client_auth();
        let tcp = TcpStream::connect(end).await.map_err(|e| e.to_string())?;
        let nome = tokio_rustls::rustls::pki_types::ServerName::try_from(nome.to_string()).unwrap();
        let mut s = TlsConnector::from(Arc::new(cfg))
            .connect(nome, tcp)
            .await
            .map_err(|e| e.to_string())?;
        s.write_all(b"GET /quem HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .await
            .map_err(|e| e.to_string())?;
        let mut r = String::new();
        s.read_to_string(&mut r).await.map_err(|e| e.to_string())?;
        Ok(r)
    }

    #[tokio::test]
    async fn atende_cifrado_pela_autoridade_e_o_roteador_sabe_quem_pediu() {
        let c = certificados().await;
        let end = no_ar(&c).await;
        for nome in ["127.0.0.1", "localhost"] {
            let r = pedir(end, &c.autoridade, nome).await.unwrap();
            assert!(r.starts_with("HTTP/1.1 200"), "{r}");
            assert!(r.ends_with("127.0.0.1"), "{r}");
        }
    }

    #[tokio::test]
    async fn a_troca_de_chaves_e_pos_quantica() {
        let c = certificados().await;
        let end = no_ar(&c).await;
        let mut raizes = RootCertStore::empty();
        raizes
            .add(CertificateDer::from(c.autoridade.clone()))
            .unwrap();
        let provedor = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
        let cfg = ClientConfig::builder_with_provider(provedor)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(raizes)
            .with_no_client_auth();
        let tcp = TcpStream::connect(end).await.unwrap();
        let nome = tokio_rustls::rustls::pki_types::ServerName::try_from("127.0.0.1").unwrap();
        let s = TlsConnector::from(Arc::new(cfg))
            .connect(nome, tcp)
            .await
            .unwrap();
        let grupo = s
            .get_ref()
            .1
            .negotiated_key_exchange_group()
            .map(|g| g.name());
        assert_eq!(
            grupo,
            Some(tokio_rustls::rustls::NamedGroup::X25519MLKEM768)
        );
    }

    #[tokio::test]
    async fn outra_autoridade_nao_fecha_o_aperto_de_mao() {
        let c = certificados().await;
        let outra = certificados().await;
        let end = no_ar(&c).await;
        assert!(pedir(end, &outra.autoridade, "127.0.0.1").await.is_err());
        // o servidor segue atendendo quem confia nele
        assert!(pedir(end, &c.autoridade, "127.0.0.1").await.is_ok());
    }

    #[tokio::test]
    async fn conexao_muda_nao_segura_as_outras() {
        let c = certificados().await;
        let end = no_ar(&c).await;
        // abre e nao fala nada (o aperto de mao fica pendurado ate' o prazo)
        let _muda = TcpStream::connect(end).await.unwrap();
        let r = tokio::time::timeout(
            Duration::from_secs(3),
            pedir(end, &c.autoridade, "127.0.0.1"),
        )
        .await
        .expect("a conexao muda segurou a fila")
        .unwrap();
        assert!(r.starts_with("HTTP/1.1 200"), "{r}");
    }

    #[test]
    fn os_enderecos_para_a_equipe() {
        assert_eq!(
            enderecos(Some("192.168.0.10".parse().unwrap()), 8361),
            ["https://192.168.0.10:8361"]
        );
        assert_eq!(
            enderecos(Some("fd00::5".parse().unwrap()), 8443),
            ["https://[fd00::5]:8443"]
        );
        assert!(enderecos(None, 8361).is_empty());
    }

    #[test]
    fn o_ip_da_rede_nunca_e_o_proprio_computador_nem_vazio() {
        if let Some(ip) = ip_da_rede() {
            assert!(!ip.is_loopback() && !ip.is_unspecified(), "{ip}");
        }
    }
}
