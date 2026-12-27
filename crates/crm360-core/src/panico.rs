// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O panico capturado: a rota responde 500 e a rotina de fundo tenta de novo na proxima volta, em vez de o panico fechar
//! a conexao ou encerrar a rotina calada ate' o programa abrir de novo.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::task::{Context, Poll};

/// O futuro com o panico capturado: `Err` leva o texto do panico, que vai so' para o registro do servidor.
pub struct SemPanico<F>(Pin<Box<F>>);

impl<F: Future> SemPanico<F> {
    /// Embrulha o futuro.
    pub fn novo(f: F) -> Self {
        Self(Box::pin(f))
    }
}

impl<F: Future> Future for SemPanico<F> {
    type Output = Result<F::Output, String>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let f = &mut self.get_mut().0;
        match std::panic::catch_unwind(AssertUnwindSafe(|| f.as_mut().poll(cx))) {
            Ok(Poll::Ready(v)) => Poll::Ready(Ok(v)),
            Ok(Poll::Pending) => Poll::Pending,
            Err(p) => {
                let texto = p
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_string())
                    .or_else(|| p.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "panico sem texto".to_string());
                Poll::Ready(Err(texto))
            }
        }
    }
}

/// Uma volta de rotina de fundo. O panico dela fica no registro com o nome da rotina, e a rotina segue viva: o laco
/// chama de novo na proxima volta.
pub async fn volta<F: Future<Output = ()>>(rotina: &'static str, f: F) {
    if let Err(texto) = SemPanico::novo(f).await {
        tracing::error!(
            rotina,
            causa = texto.as_str(),
            "a rotina entrou em panico; tenta de novo na proxima volta"
        );
    }
}

#[cfg(test)]
mod testes {
    use super::{volta, SemPanico};

    #[tokio::test]
    async fn a_rotina_segue_viva_depois_de_uma_volta_em_panico() {
        let mut feitas = 0;
        for n in 0..3 {
            let feitas = &mut feitas;
            volta("teste", async move {
                tokio::task::yield_now().await;
                assert!(n != 1, "conta estourou");
                *feitas += 1;
            })
            .await;
        }
        assert_eq!(feitas, 2);
    }

    #[tokio::test]
    async fn o_texto_do_panico_volta_no_erro() {
        let r = SemPanico::novo(async { panic!("na volta {}", 7) }).await;
        assert_eq!(r, Err::<(), _>("na volta 7".to_string()));
        let r = SemPanico::novo(async { std::panic::panic_any(7_u8) }).await;
        assert_eq!(r, Err::<(), _>("panico sem texto".to_string()));
        assert_eq!(SemPanico::novo(async { 5 }).await, Ok(5));
    }
}
