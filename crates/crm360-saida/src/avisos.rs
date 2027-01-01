// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A rotina dos avisos por e-mail para a equipe. A regra e' do nucleo (`crm360_core::aviso_email`): aqui so' se anda
//! a fila (enfileirar, reservar, montar, enviar, registrar) e se apaga o que venceu.

use std::sync::Arc;
use std::time::Duration;

use crm360_core::aviso_email::{self as aviso, Montagem, Reserva, Resultado as Envio};
use crm360_core::banco::Banco;
use crm360_core::email;
use crm360_core::erro::Resultado;
use crm360_core::panico::SemPanico;
use time::OffsetDateTime;

use crate::email::Email;
use crate::rotina::Rotina;

/// De quanto em quanto tempo a rotina olha a fila.
pub const INTERVALO: Duration = Duration::from_secs(30);
/// Quantos avisos uma rodada leva (um de cada vez: a equipe e' pequena e o servidor agradece).
pub const POR_RODADA: i64 = 10;

/// Uma volta: cria o que chegou a vez, envia o reservado e registra cada resultado. Devolve quantos tentou enviar.
/// O aviso que da' erro (montar, ler o servidor, gravar) fica no registro de erros e na reserva, que vence e gasta a
/// tentativa dele; os outros da rodada seguem.
pub async fn rodada(b: &Banco, e: &Email, agora: OffsetDateTime) -> Resultado<usize> {
    rodada_ate(b, e, agora, || false).await
}

/// A [`rodada`] que acaba antes do proximo aviso quando `parar` diz que sim. Cada aviso so' e' reservado na vez dele: o
/// que fica para depois continua na fila, sem gastar tentativa.
async fn rodada_ate(
    b: &Banco,
    e: &Email,
    agora: OffsetDateTime,
    parar: impl Fn() -> bool,
) -> Resultado<usize> {
    aviso::expurgar(b, agora).await?;
    aviso::enfileirar(b, agora).await?;
    let mut enviados = 0;
    for _ in 0..POR_RODADA {
        if parar() {
            break;
        }
        let Some(r) = aviso::reservar(b, agora, 1).await?.pop() else {
            break;
        };
        enviados += usize::from(isolado(r.id, um(b, e, &r, agora)).await);
    }
    Ok(enviados)
}

/// O erro e o panico de um aviso ficam nele: os outros ja' reservados na rodada seguem.
async fn isolado(aviso: i64, um: impl std::future::Future<Output = Resultado<bool>>) -> bool {
    let codigo = match SemPanico::novo(um).await {
        Ok(Ok(tentou)) => return tentou,
        Ok(Err(err)) => err.codigo().to_string(),
        Err(texto) => format!("panico: {texto}"),
    };
    tracing::error!(
        aviso,
        codigo,
        "aviso por e-mail com erro; volta quando a reserva vencer"
    );
    false
}

/// Um aviso reservado: monta, envia e registra. `true` = tentou enviar.
async fn um(b: &Banco, e: &Email, r: &Reserva, agora: OffsetDateTime) -> Resultado<bool> {
    let (para, mensagem, message_id) = match aviso::montar(b, r, agora).await? {
        Montagem::Cancelar(motivo) => {
            aviso::cancelar(b, r, motivo, agora).await?;
            return Ok(false);
        }
        Montagem::Enviar {
            para,
            mensagem,
            message_id,
        } => (para, mensagem, message_id),
    };
    let servidor = email::servidor(b).await?;
    let t = e
        .enviar_com_id(&servidor, &para, &mensagem, message_id.clone())
        .await;
    let codigo = email::codigo::RESULTADOS
        .iter()
        .copied()
        .find(|c| *c == t.codigo)
        .unwrap_or(email::codigo::PROTOCOLO);
    let envio = Envio {
        ok: t.ok,
        codigo,
        resposta: t.resposta,
        message_id,
    };
    if let Err(err) = aviso::registrar(b, r, &envio, agora).await {
        // o e-mail pode ter saido: a reserva vence, o aviso volta gastando a tentativa e desiste na ultima
        tracing::error!(
            aviso = r.id,
            codigo = err.codigo(),
            "resultado do aviso por e-mail nao gravado"
        );
    } else if !t.ok {
        tracing::warn!(aviso = r.id, codigo = t.codigo, "aviso por e-mail nao saiu");
    }
    Ok(true)
}

/// A rotina: uma [`rodada`] a cada [`INTERVALO`]. Ao parar, termina o e-mail que esta' no ar e deixa os outros na fila.
pub fn iniciar(b: Banco, e: Arc<Email>) -> Rotina {
    Rotina::nova("fila de avisos por e-mail", INTERVALO, move |parada| {
        let (b, e) = (b.clone(), Arc::clone(&e));
        async move {
            let agora = crm360_core::tempo::agora();
            if let Err(err) = rodada_ate(&b, &e, agora, || parada.pedida()).await {
                tracing::error!(codigo = err.codigo(), "fila de avisos por e-mail falhou");
            }
        }
    })
}

#[cfg(test)]
mod testes {
    use super::isolado;

    #[tokio::test]
    async fn o_panico_de_um_aviso_nao_para_os_outros() {
        let mut enviados = 0;
        for id in 1..=3 {
            let um = async move {
                assert!(id != 1, "conta estourou");
                Ok(true)
            };
            enviados += usize::from(isolado(id, um).await);
        }
        assert_eq!(enviados, 2);
    }
}
