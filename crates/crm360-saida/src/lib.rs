// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A borda da rede de saida. Avisos para outro sistema (webhook de saida): a regra da fila e o corpo sao do nucleo
//! (`crm360_core::saida`); aqui ficam a rede segura ([`rede`]), o envio assinado ([`Saida::enviar`]) e a rotina que
//! anda a fila ([`rodada`], [`iniciar`]). Consulta de CNPJ e CEP num servico publico: [`consulta`]. O servidor de
//! e-mail (SMTP): [`email`]; a rotina dos avisos por e-mail para a equipe: [`avisos`].
//!
//! Este e' o unico crate do workspace que abre conexao para fora.

pub mod avisos;
pub mod consulta;
pub mod email;
pub mod rede;

use std::sync::Arc;
use std::time::{Duration, Instant};

use crm360_core::banco::Banco;
use crm360_core::entrada;
use crm360_core::erro::Resultado;
use crm360_core::mensagens::Codigo;
use crm360_core::saida::{self, Desfecho, Pacote, Tentou};
use reqwest::redirect::Policy;
use reqwest::Client;
use time::OffsetDateTime;

/// Quanto o outro sistema tem para responder.
pub const TEMPO_DE_RESPOSTA: Duration = Duration::from_secs(10);
/// Quanto a conexao tem para abrir.
pub const TEMPO_DE_CONEXAO: Duration = Duration::from_secs(5);
/// De quanto em quanto tempo a rotina olha a fila.
pub const INTERVALO: Duration = Duration::from_secs(5);
/// Quantas entregas uma rodada leva.
pub const POR_RODADA: i64 = 20;

/// O envio: um cliente para a internet e um para a rede interna, cada um com a sua resolucao conferida.
#[derive(Debug, Clone)]
pub struct Saida {
    local: bool,
    publico: Client,
    interno: Client,
}

fn cliente(rede_interna: bool, local: bool) -> Result<Client, String> {
    Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .timeout(TEMPO_DE_RESPOSTA)
        .connect_timeout(TEMPO_DE_CONEXAO)
        .https_only(!(rede_interna || local))
        .user_agent(concat!("gaiacrm360-avisos/", env!("CARGO_PKG_VERSION")))
        .dns_resolver(Arc::new(rede::Resolvedor {
            rede_interna,
            local,
        }))
        .build()
        .map_err(|e| format!("cliente de rede: {e}"))
}

impl Saida {
    /// O envio. `local` = aceita o proprio computador como destino (so' a opcao de console para teste).
    pub fn nova(local: bool) -> Result<Self, String> {
        // o provedor de cifra do TLS: ja' instalado por outra parte do programa = segue com aquele
        // aws-lc-rs: inclui a troca de chaves pos-quantica (X25519MLKEM768)
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        Ok(Self {
            local,
            publico: cliente(false, local)?,
            interno: cliente(true, local)?,
        })
    }

    /// Se aceita o proprio computador (teste).
    pub fn local(&self) -> bool {
        self.local
    }

    /// Confere o endereco antes de gravar o destino.
    pub fn conferir(&self, url: &str, rede_interna: bool) -> Result<(), Codigo> {
        rede::conferir_url(url, rede_interna, self.local).map(|_| ())
    }

    /// Envia o pacote assinado (Standard Webhooks: `webhook-id`, `webhook-timestamp` com a hora deste envio e
    /// `webhook-signature` com uma assinatura por segredo valido) e diz o que aconteceu. Nao segue redirecionamento
    /// e nao le o corpo da resposta.
    pub async fn enviar(&self, p: &Pacote, agora: OffsetDateTime) -> Tentou {
        let inicio = Instant::now();
        let fim = |resposta: Option<u16>, codigo: Codigo| Tentou {
            resposta,
            codigo,
            duracao_ms: i64::try_from(inicio.elapsed().as_millis()).unwrap_or(i64::MAX),
        };
        if let Err(c) = rede::conferir_url(&p.url, p.rede_interna, self.local) {
            return fim(None, c);
        }
        let horario = agora.unix_timestamp();
        let assinaturas: Vec<String> = p
            .segredos
            .iter()
            .filter_map(|s| entrada::assinar(s, &p.msg_id, horario, &p.corpo))
            .collect();
        if assinaturas.is_empty() {
            // sem assinatura o outro sistema nao confere de onde veio: o dado nao sai
            return fim(None, saida::codigo::SEM_SEGREDO);
        }
        let c = if p.rede_interna {
            &self.interno
        } else {
            &self.publico
        };
        let r = c
            .post(p.url.as_str())
            .header("content-type", "application/json")
            .header("webhook-id", p.msg_id.as_str())
            .header("webhook-timestamp", horario.to_string())
            .header("webhook-signature", assinaturas.join(" "))
            .body(p.corpo.clone())
            .send()
            .await;
        match r {
            Ok(resp) => {
                let n = resp.status().as_u16();
                let codigo = match n {
                    200..=299 => "saida.entregue",
                    300..=399 => "saida.redirecionou",
                    410 => "saida.removido",
                    _ => "saida.recusada",
                };
                fim(Some(n), codigo)
            }
            Err(e) => fim(None, codigo_do_erro(&e)),
        }
    }
}

/// O codigo de um envio que nao teve resposta: a recusa da resolucao vem dentro da cadeia de erros.
fn codigo_do_erro(e: &reqwest::Error) -> Codigo {
    let mut fonte: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(f) = fonte {
        if let Some(r) = f.downcast_ref::<rede::Recusa>() {
            return r.0;
        }
        fonte = f.source();
    }
    if e.is_timeout() {
        "saida.tempo_esgotado"
    } else {
        "saida.sem_resposta"
    }
}

/// Uma volta da fila: enfileira os eventos novos, reserva o que chegou a vez, envia (varios ao mesmo tempo) e
/// registra cada resultado. Devolve quantas entregas tentou.
pub async fn rodada(b: &Banco, s: &Arc<Saida>) -> Resultado<usize> {
    let agora = crm360_core::tempo::agora();
    saida::enfileirar(b, agora).await?;
    let pacotes = saida::reservar(b, agora, POR_RODADA).await?;
    let n = pacotes.len();
    let mut tarefas = tokio::task::JoinSet::new();
    for p in pacotes {
        let s = Arc::clone(s);
        tarefas.spawn(async move {
            let t = s.enviar(&p, crm360_core::tempo::agora()).await;
            (p, t)
        });
    }
    while let Some(r) = tarefas.join_next().await {
        let (p, t) = match r {
            Ok(x) => x,
            Err(e) => {
                // a tarefa do envio caiu: a entrega volta quando a reserva vencer, gastando a tentativa
                tracing::error!(erro = %e, "envio de aviso caiu no meio");
                continue;
            }
        };
        // o panico ao gravar um resultado nao pode largar os envios que ainda estao no ar
        let gravado = crm360_core::panico::SemPanico::novo(saida::registrar(
            b,
            &p,
            t,
            crm360_core::tempo::agora(),
        ))
        .await
        .unwrap_or_else(|texto| Err(crm360_core::erro::Erro::Interno(texto)));
        match gravado {
            Ok(Desfecho::Entregue) => {}
            Ok(d) => {
                tracing::warn!(destino = p.destino_id, codigo = t.codigo, desfecho = ?d, "aviso nao entregue")
            }
            Err(e) => tracing::error!(
                destino = p.destino_id,
                codigo = e.codigo(),
                causa = %e,
                "resultado do aviso nao gravado"
            ),
        }
    }
    Ok(n)
}

/// O botao Testar: um aviso `teste` agora, uma tentativa so', mesmo com o destino desligado.
pub async fn testar(b: &Banco, s: &Saida, destino_id: i64) -> Resultado<(Desfecho, Tentou)> {
    let p = saida::teste(b, destino_id, crm360_core::tempo::agora()).await?;
    let t = s.enviar(&p, crm360_core::tempo::agora()).await;
    let d = saida::registrar(b, &p, t, crm360_core::tempo::agora()).await?;
    Ok((d, t))
}

/// A rotina: uma [`rodada`] a cada [`INTERVALO`], ate' o programa sair.
pub fn iniciar(b: Banco, s: Arc<Saida>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut relogio = tokio::time::interval(INTERVALO);
        relogio.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            relogio.tick().await;
            crm360_core::panico::volta("fila de avisos", async {
                if let Err(e) = rodada(&b, &s).await {
                    tracing::error!(codigo = e.codigo(), "fila de avisos falhou");
                }
            })
            .await;
        }
    })
}
