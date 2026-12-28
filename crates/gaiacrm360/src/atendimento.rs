// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O laco que atende as conexoes, no lugar do `axum::serve`: ele nao da' prazo ao cabecalho nem limite de conexoes, e
//! quem abre varias e manda um byte de cada vez segura o servidor inteiro (o formulario publico nao pede login).

use std::collections::HashMap;
use std::convert::Infallible;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::{pin, Pin};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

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
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Semaphore;
use tokio::time::Sleep;
use tower::ServiceExt as _;

/// Quanto o servidor aguenta de cada vez.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limites {
    /// Conexoes abertas ao mesmo tempo; a seguinte espera uma vaga.
    pub(crate) conexoes: usize,
    /// Quantas dessas um endereco so' pode ter. O proprio computador (e o proxy que roda nele) fica de fora.
    pub(crate) por_endereco: usize,
    /// O prazo para o cabecalho chegar inteiro, que vale tambem para a conexao parada entre dois pedidos.
    pub(crate) cabecalho: Duration,
    /// Quanto a resposta pode ficar parada porque o outro lado nao le.
    pub(crate) escrita: Duration,
    /// Ao parar, quanto esperar pelos pedidos em andamento.
    pub(crate) despedida: Duration,
}

impl Default for Limites {
    fn default() -> Self {
        Self {
            conexoes: 512,
            por_endereco: 128,
            cabecalho: Duration::from_secs(30),
            escrita: Duration::from_secs(60),
            despedida: Duration::from_secs(15),
        }
    }
}

/// Quantas conexoes cada endereco tem abertas: um so' nao pode ficar com todas as vagas.
#[derive(Clone)]
pub(crate) struct PorEndereco {
    maximo: usize,
    abertas: Arc<Mutex<HashMap<IpAddr, usize>>>,
}

/// A conexao contada; ao sair, devolve a vez do endereco.
pub(crate) struct Vez {
    de: IpAddr,
    abertas: Arc<Mutex<HashMap<IpAddr, usize>>>,
}

impl PorEndereco {
    pub(crate) fn novo(maximo: usize) -> Self {
        Self {
            maximo,
            abertas: Arc::default(),
        }
    }

    /// Conta mais uma do endereco; `None` = ele ja' tem o maximo.
    pub(crate) fn entrar(&self, de: IpAddr) -> Option<Vez> {
        let de = de.to_canonical();
        let mut a = self.abertas.lock().unwrap_or_else(PoisonError::into_inner);
        let n = a.entry(de).or_default();
        if *n >= self.maximo && !de.is_loopback() {
            return None;
        }
        *n += 1;
        Some(Vez {
            de,
            abertas: self.abertas.clone(),
        })
    }
}

impl Drop for Vez {
    fn drop(&mut self) {
        let mut a = self.abertas.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = a.get_mut(&self.de) {
            *n -= 1;
            if *n == 0 {
                a.remove(&self.de);
            }
        }
    }
}

/// O aviso que se repete no maximo uma vez por minuto: quem abre conexao sem parar nao enche o registro.
#[derive(Default)]
pub(crate) struct UmPorMinuto(Option<Instant>);

impl UmPorMinuto {
    pub(crate) fn agora(&mut self) -> bool {
        let pode = self
            .0
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(60));
        if pode {
            self.0 = Some(Instant::now());
        }
        pode
    }
}

/// A conexao que cai quando a escrita fica parada mais que o prazo. O `hyper` so' tem prazo para o cabecalho: quem pede
/// um arquivo grande e nao le seguraria a vaga para sempre.
struct ComPrazo<C> {
    conexao: C,
    prazo: Duration,
    parada: Option<Pin<Box<Sleep>>>,
}

impl<C> ComPrazo<C> {
    fn novo(conexao: C, prazo: Duration) -> Self {
        Self {
            conexao,
            prazo,
            parada: None,
        }
    }

    /// O resultado de uma escrita: andou, o relogio zera; parada, ele corre.
    fn conferir<T>(
        &mut self,
        cx: &mut Context<'_>,
        r: Poll<std::io::Result<T>>,
    ) -> Poll<std::io::Result<T>> {
        if r.is_ready() {
            self.parada = None;
            return r;
        }
        let prazo = self.prazo;
        let relogio = self
            .parada
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(prazo)));
        relogio
            .as_mut()
            .poll(cx)
            .map(|()| Err(std::io::ErrorKind::TimedOut.into()))
    }
}

impl<C: AsyncRead + Unpin> AsyncRead for ComPrazo<C> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        b: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.conexao).poll_read(cx, b)
    }
}

impl<C: AsyncWrite + Unpin> AsyncWrite for ComPrazo<C> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        b: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let r = Pin::new(&mut self.conexao).poll_write(cx, b);
        self.conferir(cx, r)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        b: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        let r = Pin::new(&mut self.conexao).poll_write_vectored(cx, b);
        self.conferir(cx, r)
    }

    fn is_write_vectored(&self) -> bool {
        self.conexao.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let r = Pin::new(&mut self.conexao).poll_flush(cx);
        self.conferir(cx, r)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let r = Pin::new(&mut self.conexao).poll_shutdown(cx);
        self.conferir(cx, r)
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
    let por_endereco = PorEndereco::novo(l.por_endereco);
    let (mut cheio, mut demais) = (UmPorMinuto::default(), UmPorMinuto::default());
    loop {
        if vagas.available_permits() == 0 && cheio.agora() {
            tracing::warn!(
                conexoes = l.conexoes,
                "todas as conexoes ocupadas: quem chega espera"
            );
        }
        let chegada = async {
            // a vaga antes de aceitar: sem vaga, a conexao espera na fila do sistema, sem ocupar memoria daqui
            let vaga = vagas.clone().acquire_owned().await;
            (vaga, ouvinte.accept().await)
        };
        let (vaga, (conexao, de)) = tokio::select! {
            () = &mut parar => break,
            c = chegada => c,
        };
        let Some(vez) = por_endereco.entrar(de.ip()) else {
            if demais.agora() {
                tracing::warn!(de = %de.ip(), maximo = l.por_endereco, "conexoes demais do mesmo endereco: recusada");
            }
            continue;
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
        let conversa = fim.watch(
            construtor.serve_connection(TokioIo::new(ComPrazo::novo(conexao, l.escrita)), servico),
        );
        tokio::spawn(async move {
            if let Err(e) = conversa.await {
                tracing::debug!(de = %de, erro = %e, "conexao encerrada");
            }
            drop((vaga, vez));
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
        let app = Router::new()
            .route(
                "/quem",
                get(|ConnectInfo(de): ConnectInfo<SocketAddr>| async move { de.ip().to_string() }),
            )
            .route("/grande", get(|| async { Body::from_stream(SemFim) }))
            .route("/nunca", get(std::future::pending::<String>));
        let (parar, parou) = oneshot::channel();
        let t = tokio::spawn(atender(o, app, l, async {
            parou.await.ok();
        }));
        (end, parar, t)
    }

    /// Uma resposta que nao acaba, em pedacos: um envio grande de uma vez so' o Windows aceita inteiro.
    struct SemFim;

    impl futures_core::Stream for SemFim {
        type Item = std::io::Result<Vec<u8>>;

        fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Self::Item>> {
            Poll::Ready(Some(Ok(vec![b'x'; 64 * 1024])))
        }
    }

    #[test]
    fn um_endereco_nao_fica_com_todas_as_vagas() {
        let p = PorEndereco::novo(2);
        let (um, outro): (IpAddr, IpAddr) = (
            "192.168.0.7".parse().unwrap(),
            "192.168.0.8".parse().unwrap(),
        );
        let a = p.entrar(um).unwrap();
        // o mesmo endereco escrito em IPv6 conta junto
        let _b = p.entrar("::ffff:192.168.0.7".parse().unwrap()).unwrap();
        assert!(p.entrar(um).is_none());
        assert!(p.entrar(outro).is_some(), "o outro entra");
        drop(a);
        assert!(p.entrar(um).is_some(), "saiu uma, entra outra");
        // o proprio computador (e o proxy nele) nao tem esse teto
        let local: IpAddr = "127.0.0.1".parse().unwrap();
        let locais: Vec<_> = (0..5).map(|_| p.entrar(local)).collect();
        assert!(locais.iter().all(Option::is_some));
        drop(locais);
        assert_eq!(
            p.abertas.lock().unwrap().len(),
            1,
            "so' sobra o que esta aberto"
        );
    }

    #[test]
    fn o_aviso_repetido_espera_um_minuto() {
        let mut m = UmPorMinuto::default();
        assert!(m.agora() && !m.agora(), "o segundo aviso espera");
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
    async fn quem_nao_le_a_resposta_perde_a_vaga() {
        let l = Limites {
            conexoes: 1,
            escrita: Duration::from_millis(400),
            ..Limites::default()
        };
        let (end, _parar, _t) = no_ar(l).await;
        let mut surda = TcpStream::connect(end).await.unwrap();
        surda
            .write_all(b"GET /grande HTTP/1.1\r\nhost: x\r\n\r\n")
            .await
            .unwrap();
        let r = timeout(FOLGA, pedir(end)).await.expect("a vaga nao voltou");
        assert!(r.starts_with("HTTP/1.1 200"), "{r}");
        drop(surda);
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
        // um pedido que o servidor nunca responde: nao e' o prazo do cabecalho que solta esta conexao
        let mut presa = TcpStream::connect(end).await.unwrap();
        presa
            .write_all(b"GET /nunca HTTP/1.1\r\nhost: x\r\n\r\n")
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        parar.send(()).unwrap();
        timeout(FOLGA, t).await.expect("nao parou").unwrap();
    }
}
