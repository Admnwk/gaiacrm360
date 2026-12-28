// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Apoio dos testes de disputa: um banco em ARQUIVO (o pool tem varias conexoes, como no programa) e N operacoes que
//! saem juntas. O banco em memoria tem uma conexao so', que enfileira tudo e esconde a disputa.
#![allow(dead_code, unreachable_pub)]

use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use crm360_core::banco::Banco;
use crm360_core::cofre::{self, Chave, Segredo};
use crm360_core::erro::Erro;
use tokio::sync::Barrier;

static NUMERO: AtomicU32 = AtomicU32::new(0);

/// Uma pasta so' deste teste, apagada no fim.
pub struct Pasta(pub PathBuf);

impl Pasta {
    pub fn nova(nome: &str) -> Self {
        let n = NUMERO.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("crm360-{nome}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    pub fn arq(&self, nome: &str) -> PathBuf {
        self.0.join(nome)
    }
}

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// O banco cifrado em arquivo, com a chave para abrir de novo.
pub async fn em_arquivo(nome: &str) -> (Pasta, Banco, Chave) {
    let p = Pasta::nova(nome);
    let s = Segredo::novo_em_arquivo(&p.arq("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&p.arq("crm.db"), &s).unwrap();
    let b = Banco::abrir_cifrado(&p.arq("crm.db"), &chave)
        .await
        .unwrap();
    (p, b, chave)
}

/// Roda `n` operacoes ao mesmo tempo (cada uma na sua tarefa, soltas juntas) e devolve os resultados.
pub async fn simultaneo<T, F, Fut>(n: usize, operacao: F) -> Vec<Result<T, Erro>>
where
    F: Fn(usize) -> Fut,
    Fut: Future<Output = Result<T, Erro>> + Send + 'static,
    T: Send + 'static,
{
    let largada = Arc::new(Barrier::new(n));
    let tarefas: Vec<_> = (0..n)
        .map(|i| {
            let (largada, f) = (largada.clone(), operacao(i));
            tokio::spawn(async move {
                largada.wait().await;
                f.await
            })
        })
        .collect();
    let mut v = Vec::with_capacity(n);
    for t in tarefas {
        v.push(t.await.unwrap());
    }
    v
}

/// Quantas passaram; as outras tem de ter dado conflito (nunca banco ocupado nem erro interno).
pub fn passaram<T: std::fmt::Debug>(r: &[Result<T, Erro>]) -> usize {
    for x in r {
        assert!(
            matches!(
                x,
                Ok(_) | Err(Erro::Conflito(_) | Erro::Campos(_) | Erro::NaoEncontrado)
            ),
            "{x:?}"
        );
    }
    r.iter().filter(|x| x.is_ok()).count()
}

/// Uma conta no banco.
pub async fn contar(b: &Banco, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(b.pool()).await.unwrap()
}
