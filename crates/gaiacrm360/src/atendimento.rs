// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O laco que atende as conexoes, no lugar do `axum::serve`: ele nao da' prazo ao cabecalho nem limite de conexoes, e
//! quem abre varias e manda um byte de cada vez segura o servidor inteiro (o formulario publico nao pede login).

use std::convert::Infallible;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::response::Response;
use axum::serve::Listener;
use axum::Router;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use tokio::sync::Semaphore;
use tower::ServiceExt as _;

/// Quanto o servidor aguenta de cada vez.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limites {
    /// Conexoes abertas ao mesmo tempo; a seguinte espera uma vaga.
    pub(crate) conexoes: usize,
    /// O prazo para o cabecalho chegar inteiro, que vale tambem para a conexao parada entre dois pedidos.
    pub(crate) cabecalho: Duration,
    /// Ao parar, quanto esperar pelos pedidos em andamento.
    pub(crate) despedida: Duration,
}

impl Default for Limites {
    fn default() -> Self {
        Self {
            conexoes: 512,
            cabecalho: Duration::from_secs(30),
            despedida: Duration::from_secs(15),
        }
    }
}

/// Atende ate' `parar`; depois nao aceita mais ninguem e espera os pedidos em andamento, com prazo.
pub(crate) async fn atender<L>(
    mut ouvinte: L,
    app: Router,
    l: Limites,
    parar: impl Future<Output = ()>,
) where
    L: Listener<Addr = SocketAddr>,
{
    let vagas = Arc::new(Semaphore::new(l.conexoes));
    let fim = GracefulShutdown::new();
    let mut construtor = http1::Builder::new();
    construtor
        .timer(TokioTimer::new())
        .header_read_timeout(l.cabecalho);
    let mut parar = pin!(parar);
    loop {
        let chegada = async {
            // a vaga antes de aceitar: sem vaga, a conexao espera na fila do sistema, sem ocupar memoria daqui
            let vaga = vagas.clone().acquire_owned().await;
            (vaga, ouvinte.accept().await)
        };
        let (vaga, (conexao, de)) = tokio::select! {
            () = &mut parar => break,
            c = chegada => c,
        };
        let app = app.clone();
        let servico = service_fn(move |pedido: Request<Incoming>| {
            let app = app.clone();
            async move {
                let mut pedido = pedido.map(Body::new);
                pedido.extensions_mut().insert(ConnectInfo(de));
                Ok::<Response, Infallible>(match app.oneshot(pedido).await {
                    Ok(r) => r,
                    Err(nunca) => match nunca {},
                })
            }
        });
        let conversa = fim.watch(construtor.serve_connection(TokioIo::new(conexao), servico));
        tokio::spawn(async move {
            if let Err(e) = conversa.await {
                tracing::debug!(de = %de, erro = %e, "conexao encerrada");
            }
            drop(vaga);
        });
    }
    drop(ouvinte);
    if tokio::time::timeout(l.despedida, fim.shutdown())
        .await
        .is_err()
    {
        tracing::warn!("pedidos em andamento passaram do prazo de parar e foram largados");
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use axum::routing::get;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::oneshot;
    use tokio::time::timeout;

    const FOLGA: Duration = Duration::from_secs(10);

    async fn no_ar(l: Limites) -> (SocketAddr, oneshot::Sender<()>, tokio::task::JoinHandle<()>) {
        let o = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let end = o.local_addr().unwrap();
        let app = Router::new().route(
            "/quem",
            get(|ConnectInfo(de): ConnectInfo<SocketAddr>| async move { de.ip().to_string() }),
        );
        let (parar, parou) = oneshot::channel();
        let t = tokio::spawn(atender(o, app, l, async {
            parou.await.ok();
        }));
        (end, parar, t)
    }

    async fn pedir(end: SocketAddr) -> String {
        let mut s = TcpStream::connect(end).await.unwrap();
        s.write_all(b"GET /quem HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut r = String::new();
        s.read_to_string(&mut r).await.unwrap();
        r
    }

    #[tokio::test]
    async fn cabecalho_que_nao_termina_perde_a_conexao_e_libera_a_vaga() {
        let l = Limites {
            conexoes: 1,
            cabecalho: Duration::from_millis(400),
            ..Limites::default()
        };
        let (end, _parar, _t) = no_ar(l).await;
        let mut lenta = TcpStream::connect(end).await.unwrap();
        lenta.write_all(b"GET /quem HTTP/1.1\r\nho").await.unwrap();
        // a unica vaga esta' com a lenta: a outra e' atendida quando o prazo da lenta passa
        let r = timeout(FOLGA, pedir(end)).await.expect("a vaga nao voltou");
        assert!(
            r.starts_with("HTTP/1.1 200") && r.ends_with("127.0.0.1"),
            "{r}"
        );
        let mut resto = Vec::new();
        timeout(FOLGA, lenta.read_to_end(&mut resto))
            .await
            .expect("a conexao lenta continua aberta")
            .ok();
    }

    #[tokio::test]
    async fn conexao_parada_depois_da_resposta_tambem_sai() {
        let l = Limites {
            cabecalho: Duration::from_millis(300),
            ..Limites::default()
        };
        let (end, _parar, _t) = no_ar(l).await;
        let mut s = TcpStream::connect(end).await.unwrap();
        s.write_all(b"GET /quem HTTP/1.1\r\nhost: x\r\n\r\n")
            .await
            .unwrap();
        let mut r = Vec::new();
        timeout(FOLGA, s.read_to_end(&mut r))
            .await
            .expect("a conexao parada continua aberta")
            .unwrap();
        assert!(r.starts_with(b"HTTP/1.1 200"));
    }

    #[tokio::test]
    async fn parar_nao_espera_para_sempre_quem_ficou_com_a_conexao_aberta() {
        let l = Limites {
            despedida: Duration::from_millis(500),
            ..Limites::default()
        };
        let (end, parar, t) = no_ar(l).await;
        assert!(pedir(end).await.starts_with("HTTP/1.1 200"));
        let mut lenta = TcpStream::connect(end).await.unwrap();
        lenta.write_all(b"GET /quem").await.unwrap();
        parar.send(()).unwrap();
        timeout(FOLGA, t).await.expect("nao parou").unwrap();
    }
}
