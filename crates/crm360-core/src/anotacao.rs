// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Gravacao que acompanha uma leitura (quem viu o dado). Com o banco ocupado por outra
//! gravacao, a leitura responde assim mesmo e a anotacao espera a vez na fila: quem abre uma ficha nao espera a importacao
//! do colega acabar.
//!
//! O dado pessoal nao sai sem o registro de quem viu: a falha que nao e' de espera sobe, a fila cheia recusa, e fechar o
//! banco espera a fila ([`Banco::fechar`]). Quando a resposta sai antes da gravacao, o registro do servidor guarda na hora
//! quem viu o que: se o processo cair com a fila no meio, e' la' que esta'.
//!
//! O que so' ajuda (a hora do ultimo uso da sessao) nao entra na fila: ver [`tentar`].

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::banco::Banco;
use crate::erro::{Erro, Resultado};

/// Quanto a resposta espera pela anotacao.
const ESPERA: Duration = Duration::from_secs(1);
/// O intervalo entre as tentativas. Cada uma ja' espera o banco por alguns segundos.
const INTERVALO: Duration = Duration::from_millis(200);
/// Quantas esperam ao mesmo tempo. Daqui em diante a leitura e' recusada: "tente de novo em instantes".
const TETO: usize = 500;

/// A fila de um banco. Uma anotacao por vez, na ordem em que chegaram: cada uma segura uma conexao enquanto espera, e sem a
/// fila uma duzia de telas abertas durante uma importacao nao deixava conexao para ler.
#[derive(Debug)]
pub(crate) struct Fila {
    vez: Semaphore,
    esperando: AtomicUsize,
    /// Uma tentativa por vez do que nao precisa de fila.
    tentativa: Arc<Semaphore>,
}

impl Default for Fila {
    fn default() -> Self {
        Self {
            vez: Semaphore::const_new(1),
            esperando: AtomicUsize::new(0),
            tentativa: Arc::new(Semaphore::const_new(1)),
        }
    }
}

/// Um lugar na fila, que se devolve sozinho.
struct Lugar(Arc<Fila>);

impl Lugar {
    fn pegar(fila: &Arc<Fila>) -> Resultado<Self> {
        let lugar = Self(Arc::clone(fila));
        if fila.esperando.fetch_add(1, Ordering::SeqCst) >= TETO {
            return Err(Erro::Ocupado("a fila de anotacoes esta' cheia".into()));
        }
        Ok(lugar)
    }
}

impl Drop for Lugar {
    fn drop(&mut self) {
        self.0.esperando.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Fila {
    /// Espera a fila esvaziar, ate' `prazo`. Devolve quantas sobraram.
    pub(crate) async fn esvaziar(&self, prazo: Duration) -> usize {
        let fim = Instant::now() + prazo;
        loop {
            let n = self.esperando.load(Ordering::SeqCst);
            if n == 0 || Instant::now() >= fim {
                return n;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

/// Grava `anotar` agora, ou assim que o banco desocupar. `o_que` (so' ids e datas) vai para o registro do servidor se a
/// anotacao da fila falhar.
pub(crate) async fn anotar<F, G>(b: &Banco, o_que: String, anotar: F) -> Resultado<()>
where
    F: Fn() -> G + Send + 'static,
    G: Future<Output = Resultado<()>> + Send,
{
    let fila = Arc::clone(b.fila());
    let lugar = Lugar::pegar(&fila)?;
    let descricao = o_que.clone();
    let mut tarefa = tokio::spawn(async move {
        let _lugar = lugar;
        let _vez = fila.vez.acquire().await;
        loop {
            match anotar().await {
                Err(Erro::Ocupado(_)) => tokio::time::sleep(INTERVALO).await,
                Err(e) => {
                    tracing::error!(o_que, causa = %e, "a anotacao nao foi gravada");
                    return Err(e);
                }
                Ok(()) => return Ok(()),
            }
        }
    });
    match tokio::time::timeout(ESPERA, &mut tarefa).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => Err(Erro::Interno(format!("anotacao: {e}"))),
        // segue na fila: soltar o `JoinHandle` nao cancela a tarefa
        Err(_) => {
            tracing::warn!(
                o_que = descricao,
                "banco ocupado: a anotacao espera na fila"
            );
            Ok(())
        }
    }
}

/// Grava se der: uma tentativa, sem fila. Com o banco ocupado, ou com outra tentativa em andamento, desiste calado: o pedido
/// seguinte tenta de novo. Nenhuma falha daqui muda a resposta.
pub(crate) async fn tentar<F>(b: &Banco, o_que: &'static str, gravar: F)
where
    F: Future<Output = Resultado<()>> + Send + 'static,
{
    let Ok(vez) = Arc::clone(&b.fila().tentativa).try_acquire_owned() else {
        return;
    };
    let tarefa = tokio::spawn(async move {
        match gravar.await {
            Ok(()) | Err(Erro::Ocupado(_)) => {}
            Err(e) => tracing::error!(o_que, causa = %e, "nao gravou"),
        }
        drop(vez);
    });
    // no caso comum ja' esta' gravado quando a resposta sai; o estouro do prazo so' deixa a tarefa terminar sozinha
    if let Ok(Err(e)) = tokio::time::timeout(ESPERA, tarefa).await {
        tracing::error!(o_que, causa = %e, "nao gravou");
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// A falha que nao e' de espera sobe na hora: a resposta com o dado pessoal nao sai sem o registro.
    #[tokio::test]
    async fn a_falha_de_verdade_sobe() {
        let b = Banco::em_memoria().await.unwrap();
        let r = anotar(&b, "teste".into(), || async {
            Err(Erro::Interno("disco".into()))
        })
        .await;
        assert!(matches!(r, Err(Erro::Interno(_))), "{r:?}");
        let r = anotar(&b, "teste".into(), || async { Ok(()) }).await;
        assert!(r.is_ok());
        assert_eq!(b.fila().esperando.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_fila_cheia_recusa_e_o_lugar_se_devolve() {
        let fila = Arc::new(Fila::default());
        let lugares: Vec<_> = (0..TETO).map(|_| Lugar::pegar(&fila).unwrap()).collect();
        assert!(matches!(Lugar::pegar(&fila), Err(Erro::Ocupado(_))));
        assert_eq!(fila.esvaziar(Duration::from_millis(30)).await, TETO);
        drop(lugares);
        assert_eq!(fila.esvaziar(Duration::ZERO).await, 0);
    }
}
