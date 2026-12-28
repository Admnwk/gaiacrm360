// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A consulta de CNPJ e CEP pela rede. A regra e' do nucleo (`crm360_core::consulta`); aqui so' se pergunta: a cada
//! servico da [`Pergunta`], na ordem, ate' o primeiro que achar.
//!
//! O cliente so' vai para a internet (a rede segura recusa a rede interna e o proprio computador, inclusive na
//! resolucao do nome), so' por `https`, sem seguir redirecionamento, sem proxy, com tempo curto e lendo no maximo
//! [`BYTES_MAX`] da resposta: servico lento, fora do ar ou que responde demais vira "indisponivel" e o cadastro
//! segue.

use std::sync::Arc;
use std::time::Duration;

use crm360_core::banco::Banco;
use crm360_core::consulta::{self, Leitura, Pergunta, Preparo, Provedor, Resposta, BYTES_MAX};
use crm360_core::erro::Resultado;
use crm360_tipos::consulta::{ConsultaCep, ConsultaCnpj, Situacao, TesteConsulta};
use reqwest::redirect::Policy;
use reqwest::Client;

use crate::rede;

/// Quanto um servico tem para responder.
pub const TEMPO_DE_RESPOSTA: Duration = Duration::from_secs(6);
/// Quanto a conexao tem para abrir.
pub const TEMPO_DE_CONEXAO: Duration = Duration::from_secs(4);

/// A consulta pela rede.
#[derive(Debug, Clone)]
pub struct Consulta {
    cliente: Client,
    local: bool,
    base_de_teste: Option<String>,
}

impl Consulta {
    /// A consulta. `local` = aceita o proprio computador (so' a opcao de console para teste).
    pub fn nova(local: bool) -> Result<Self, String> {
        // aws-lc-rs: inclui a troca de chaves pos-quantica (X25519MLKEM768)
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let cliente = Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .timeout(TEMPO_DE_RESPOSTA)
            .connect_timeout(TEMPO_DE_CONEXAO)
            .https_only(!local)
            .user_agent(concat!("gaiacrm360-consulta/", env!("CARGO_PKG_VERSION")))
            .dns_resolver(Arc::new(rede::Resolvedor {
                rede_interna: false,
                local,
            }))
            .build()
            .map_err(|e| format!("cliente de rede: {e}"))?;
        Ok(Self {
            cliente,
            local,
            base_de_teste: None,
        })
    }

    /// Teste: todo servico vira `<base>/<assunto>/<servico>/<caminho>` (um servidor neste computador). So' vale com
    /// `local`; sem ele, a base e' ignorada.
    pub fn com_base_de_teste(mut self, base: &str) -> Self {
        if self.local {
            self.base_de_teste = Some(base.trim_end_matches('/').to_string());
        }
        self
    }

    /// O endereco perguntado ao servico (o oficial, ou o de teste com `local`).
    pub fn endereco(&self, p: Provedor, chave: &str) -> String {
        match &self.base_de_teste {
            Some(b) => format!(
                "{b}/{}/{}/{}",
                p.assunto().codigo(),
                p.codigo(),
                p.caminho(chave)
            ),
            None => p.endereco(chave),
        }
    }

    /// Pergunta a um servico. `None` = nao respondeu (rede, tempo, recusa da rede segura); o motivo vai para o registro,
    /// sem o que foi perguntado.
    async fn perguntar(&self, p: Provedor, chave: &str) -> Option<Resposta> {
        let url = self.endereco(p, chave);
        let falhou = |motivo: String| {
            tracing::warn!(servico = p.codigo(), motivo, "consulta sem resposta");
        };
        if let Err(e) = rede::conferir_url(&url, false, self.local) {
            falhou(format!("endereco recusado: {e:?}"));
            return None;
        }
        let pedido = self
            .cliente
            .get(url.as_str())
            .header("accept", "application/json");
        let mut r = match pedido.send().await {
            Ok(r) => r,
            Err(e) => {
                falhou(causa(&e.without_url()));
                return None;
            }
        };
        let status = r.status().as_u16();
        Some(Resposta {
            status,
            corpo: match corpo_com_teto(&mut r).await {
                Ok(v) => Some(v),
                Err(motivo) => {
                    falhou(format!("status {status}, {motivo}"));
                    None
                }
            },
        })
    }

    /// Pergunta na ordem e para no primeiro que achou.
    pub async fn ler(&self, p: &Pergunta) -> Vec<(Provedor, Leitura)> {
        let mut leituras = Vec::new();
        for &prov in &p.provedores {
            let r = self.perguntar(prov, &p.chave).await;
            let l = consulta::ler(prov, r.as_ref(), p);
            let fim = l.achou();
            leituras.push((prov, l));
            if fim {
                break;
            }
        }
        leituras
    }

    /// Consulta o CNPJ (memoria local primeiro).
    pub async fn cnpj(&self, b: &Banco, texto: &str) -> Resultado<ConsultaCnpj> {
        let agora = crm360_core::tempo::agora();
        match consulta::preparar_cnpj(b, texto, agora).await? {
            Preparo::Pronto(r) => Ok(r),
            Preparo::Perguntar(p) => {
                let leituras = self.ler(&p).await;
                consulta::concluir_cnpj(b, &p, &leituras, crm360_core::tempo::agora()).await
            }
        }
    }

    /// Consulta o CEP (memoria local primeiro).
    pub async fn cep(&self, b: &Banco, texto: &str) -> Resultado<ConsultaCep> {
        let agora = crm360_core::tempo::agora();
        match consulta::preparar_cep(b, texto, agora).await? {
            Preparo::Pronto(r) => Ok(r),
            Preparo::Perguntar(p) => {
                let leituras = self.ler(&p).await;
                consulta::concluir_cep(b, &p, &leituras, crm360_core::tempo::agora()).await
            }
        }
    }

    /// O botao Testar: o CNPJ e o CEP publicos, agora, pelos servicos configurados (ligada ou nao, sem a memoria
    /// local e sem guardar).
    pub async fn testar(&self, b: &Banco) -> Resultado<TesteConsulta> {
        let (pc, pe) = consulta::perguntas_do_teste(b).await?;
        let (lc, le) = tokio::join!(self.ler(&pc), self.ler(&pe));
        let c = consulta::resultado_cnpj(&lc);
        let e = consulta::resultado_cep(&le);
        Ok(TesteConsulta {
            ok: c.situacao == Situacao::Ok && e.situacao == Situacao::Ok,
            cnpj: c.situacao,
            provedor_cnpj: c.provedor,
            cep: e.situacao,
            provedor_cep: e.provedor,
        })
    }
}

/// O erro e o que o causou (o `reqwest` so' diz "error sending request"; o DNS, o TLS e o prazo vem de dentro).
fn causa(e: &dyn std::error::Error) -> String {
    let mut s = e.to_string();
    let mut dentro = e.source();
    while let Some(d) = dentro {
        s.push_str(": ");
        s.push_str(&d.to_string());
        dentro = d.source();
    }
    s
}

/// O corpo como JSON, lido aos pedacos ate' [`BYTES_MAX`]; senao, o motivo (nunca o conteudo).
async fn corpo_com_teto(r: &mut reqwest::Response) -> Result<serde_json::Value, String> {
    if r.content_length().is_some_and(|n| n > BYTES_MAX as u64) {
        return Err("corpo grande demais".into());
    }
    let mut bytes: Vec<u8> = Vec::new();
    loop {
        match r.chunk().await {
            Ok(Some(pedaco)) => {
                if bytes.len() + pedaco.len() > BYTES_MAX {
                    return Err("corpo grande demais".into());
                }
                bytes.extend_from_slice(&pedaco);
            }
            Ok(None) => break,
            Err(e) => return Err(causa(&e.without_url())),
        }
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| format!("corpo que nao e' JSON ({:?})", e.classify()))
}
