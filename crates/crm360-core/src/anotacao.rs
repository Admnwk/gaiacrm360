// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Gravacao que acompanha uma leitura (quem viu o dado, quando a sessao foi usada). Com o banco ocupado por outra
//! gravacao, a leitura responde assim mesmo e a anotacao continua tentando por tras: quem abre uma ficha nao espera a
//! importacao do colega acabar. Qualquer outra falha sobe: o dado pessoal nao sai sem o registro de quem viu.

use std::future::Future;
use std::time::Duration;

use tokio::sync::Semaphore;

use crate::erro::{Erro, Resultado};

/// Quantas anotacoes gravam ao mesmo tempo. Cada uma segura uma conexao enquanto espera o banco: sem o limite, bastava uma
/// duzia de telas abertas durante uma importacao para nao sobrar conexao para ler.
static VAGAS: Semaphore = Semaphore::const_new(2);

/// Quanto a resposta espera pela anotacao.
const ESPERA: Duration = Duration::from_secs(1);
/// Quantas vezes tenta. Cada tentativa ja' espera o banco por alguns segundos.
const TENTATIVAS: u32 = 60;
/// O intervalo entre as tentativas.
const INTERVALO: Duration = Duration::from_secs(1);

/// Grava `anotar` agora, ou por tras se o banco esta' ocupado. `o_que` vai para o registro do servidor se nem assim
/// gravou.
pub async fn anotar<F, G>(o_que: &'static str, anotar: F) -> Resultado<()>
where
    F: Fn() -> G + Send + 'static,
    G: Future<Output = Resultado<()>> + Send,
{
    let mut tarefa = tokio::spawn(async move {
        for n in 1..=TENTATIVAS {
            let vez = VAGAS.acquire().await;
            let r = anotar().await;
            drop(vez);
            match r {
                Err(Erro::Ocupado) if n < TENTATIVAS => tokio::time::sleep(INTERVALO).await,
                Err(e) => {
                    tracing::error!(o_que, causa = %e, "a anotacao nao foi gravada");
                    return Err(e);
                }
                Ok(()) => return Ok(()),
            }
        }
        Err(Erro::Ocupado)
    });
    match tokio::time::timeout(ESPERA, &mut tarefa).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => Err(Erro::Interno(format!("{o_que}: {e}"))),
        // segue por tras: soltar o `JoinHandle` nao cancela a tarefa
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// A falha que nao e' de espera sobe na hora: a resposta com o dado pessoal nao sai sem o registro.
    #[tokio::test]
    async fn a_falha_de_verdade_sobe() {
        let r = anotar("teste", || async { Err(Erro::Interno("disco".into())) }).await;
        assert!(matches!(r, Err(Erro::Interno(_))), "{r:?}");
        assert!(anotar("teste", || async { Ok(()) }).await.is_ok());
    }
}
