// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A rotina de fundo que envia: ao parar o programa, ela termina o que esta' no ar e grava o resultado. Largada no meio,
//! o e-mail sai e o banco nao fica sabendo: na proxima partida ele sairia de novo.

use std::future::Future;
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinHandle;

/// O pedido de parar, do lado da rotina.
#[derive(Debug, Clone)]
pub struct Parada(watch::Receiver<bool>);

impl Parada {
    /// Ja' pediram para parar (ou quem pede saiu).
    pub fn pedida(&self) -> bool {
        *self.0.borrow() || self.0.has_changed().is_err()
    }

    /// Espera o pedido de parar.
    async fn esperar(&mut self) {
        // o erro e' quem pede ter saido: para tambem
        drop(self.0.wait_for(|p| *p).await);
    }
}

/// Uma rotina no ar. Solta sem [`Rotina::parar`], ela termina a volta que corre e para.
#[derive(Debug)]
#[must_use = "a rotina para quando este valor sai"]
pub struct Rotina {
    nome: &'static str,
    pedido: watch::Sender<bool>,
    tarefa: JoinHandle<()>,
}

impl Rotina {
    /// Sobe a rotina: `volta` a cada `intervalo` (a primeira na hora), ate' pedirem para parar. O panico de uma volta
    /// fica no registro e a seguinte tenta de novo.
    pub(crate) fn nova<F, V>(nome: &'static str, intervalo: Duration, volta: F) -> Self
    where
        F: Fn(Parada) -> V + Send + 'static,
        V: Future<Output = ()> + Send + 'static,
    {
        let (pedido, ouvido) = watch::channel(false);
        let mut parada = Parada(ouvido);
        let tarefa = tokio::spawn(async move {
            let mut relogio = tokio::time::interval(intervalo);
            relogio.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    biased;
                    () = parada.esperar() => break,
                    _ = relogio.tick() => {}
                }
                crm360_core::panico::volta(nome, volta(parada.clone())).await;
            }
        });
        Self {
            nome,
            pedido,
            tarefa,
        }
    }

    /// Pede para parar e espera o envio que esta' no ar terminar e ser gravado, no maximo `prazo`. Devolve se terminou.
    pub async fn parar(mut self, prazo: Duration) -> bool {
        self.pedido.send_replace(true);
        let terminou = tokio::time::timeout(prazo, &mut self.tarefa).await.is_ok();
        if !terminou {
            self.tarefa.abort();
            tracing::warn!(
                rotina = self.nome,
                "envio em andamento passou do prazo de parar: pode sair de novo na proxima partida"
            );
        }
        terminou
    }
}
