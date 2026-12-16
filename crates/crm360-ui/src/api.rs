// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A conversa com `/api/v1`.
//!
//! Todo pedido passa por [`Api`], que cuida do que vale para qualquer tela: sessao que terminou leva de volta a
//! entrada (sem perder a tela em que a pessoa estava, porque a entrada nao muda o endereco) e senha provisoria leva
//! a troca. Erro sempre chega como [`ErroApi`], com a mensagem do servidor e o codigo do pedido.

// O erro carrega os campos e as fichas parecidas para a tela mostrar; ele so' anda de um pedido para a tela, uma
// vez por pedido, entao o tamanho no `Result` nao pesa.
#![allow(clippy::result_large_err)]

use crm360_tipos::acesso::Eu;
use crm360_tipos::erro::{Envelope, ErroCampo};
use crm360_tipos::pessoa::Parecida;
use dioxus::prelude::*;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::textos::t;

/// Em que pe' esta a sessao.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Situacao {
    /// O aplicativo do celular ainda nao sabe com qual servidor conversar: mostra o pareamento. `aviso` = o que deu
    /// errado ao esquecer o servidor anterior.
    Parear { aviso: Option<ErroApi> },
    /// Conferindo se ha' sessao aberta (a primeira carga).
    Conferindo,
    /// O servidor nao respondeu na primeira carga.
    SemServidor(ErroApi),
    /// Sem sessao: mostra a entrada. `aviso` explica por que (a sessao terminou).
    Fora { aviso: Option<String> },
    /// Logado.
    Dentro(Eu),
}

/// Um erro da API, ou a falta de resposta.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ErroApi {
    /// O status HTTP; 0 = o servidor nao respondeu.
    pub(crate) status: u16,
    /// A chave estavel do erro.
    pub(crate) codigo: String,
    /// O texto para ler.
    pub(crate) mensagem: String,
    /// O codigo do pedido, para quem atende achar no registro do servidor.
    pub(crate) id: String,
    /// Os campos a corrigir.
    pub(crate) campos: Vec<ErroCampo>,
    /// As fichas parecidas, na duplicidade.
    pub(crate) parecidas: Vec<Parecida>,
}

impl ErroApi {
    /// Sem resposta do servidor.
    pub(crate) fn rede() -> Self {
        Self {
            codigo: "rede".into(),
            mensagem: t("erro.rede").into(),
            ..Default::default()
        }
    }

    /// O erro a partir do status e do corpo. Corpo fora do formato unico (proxy no caminho, pagina de erro) vira
    /// um erro generico com o status, sem mostrar o corpo.
    pub(crate) fn da_resposta(status: u16, corpo: &str) -> Self {
        match serde_json::from_str::<Envelope>(corpo) {
            Ok(Envelope { erro }) => Self {
                status,
                codigo: erro.codigo,
                mensagem: erro.mensagem,
                id: erro.id,
                campos: erro.campos,
                parecidas: erro.parecidas,
            },
            Err(_) => Self {
                status,
                codigo: "geral.interno".into(),
                mensagem: t("erro.resposta_estranha").replace("{n}", &status.to_string()),
                ..Default::default()
            },
        }
    }

    /// A mensagem do campo `campo`, se o servidor apontou esse campo.
    pub(crate) fn do_campo(&self, campo: &str) -> Option<&str> {
        self.campos
            .iter()
            .find(|c| c.campo == campo)
            .map(|c| c.mensagem.as_str())
    }

    /// A sessao terminou (e nao e' a resposta da propria entrada, que tambem e' 401).
    pub(crate) fn sessao_terminou(&self) -> bool {
        self.status == 401 && self.codigo != "sessao.credenciais"
    }

    /// A senha e' provisoria: so' a troca funciona.
    pub(crate) fn senha_provisoria(&self) -> bool {
        self.status == 403 && self.codigo == "sessao.senha_provisoria"
    }
}

/// O metodo do pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Metodo {
    Get,
    Post,
    Put,
    Delete,
}

/// O cliente da API de uma tela. E' `Copy`: cada tela pega o seu com [`use_api`].
#[derive(Clone, Copy)]
pub(crate) struct Api {
    situacao: Signal<Situacao>,
    do_usuario: crate::DoUsuario,
}

/// O cliente da API, ligado a situacao da sessao do aplicativo.
pub(crate) fn use_api() -> Api {
    use_context::<Api>()
}

/// Marca, no navegador ou na pasta do aplicativo, o "Sair" que o servidor nao confirmou.
const SAIR_PENDENTE: &str = "crm360_sair_pendente";

/// Ha' um "Sair" que o servidor ainda nao confirmou neste navegador ou aparelho.
fn saida_pendente() -> bool {
    crate::plataforma::guardado(SAIR_PENDENTE).is_some_and(|v| v == "1")
}

impl Api {
    /// O cliente sobre a situacao da sessao (so' a raiz do aplicativo cria).
    pub(crate) fn nova(situacao: Signal<Situacao>, do_usuario: crate::DoUsuario) -> Self {
        Self {
            situacao,
            do_usuario,
        }
    }

    /// Quem esta' dentro: o que a tela guardava de OUTRO usuario se apaga antes da primeira tela.
    pub(crate) fn entrou(mut self, eu: Eu) {
        self.do_usuario.entrou(eu.id);
        self.situacao.set(Situacao::Dentro(eu));
    }

    /// "Trocar de servidor" (so' no aplicativo): esquece o servidor e o que foi digitado, e volta ao pareamento.
    pub(crate) fn trocar_servidor(mut self) {
        let aviso = esquecer_servidor().err();
        self.do_usuario.esquecer();
        self.situacao.set(Situacao::Parear { aviso });
    }

    /// "Sair": a tela sai de qualquer jeito. Se o servidor nao confirma (sem conexao, erro dele), a sessao segue
    /// valendo la' e o cookie continua no navegador; a saida fica pendente aqui, a tela avisa, e a proxima abertura
    /// ou entrada encerra a sessao antiga antes de tudo ([`Api::refazer_saida`]).
    pub(crate) async fn sair(mut self) {
        let confirmou = self
            .fazer::<()>(Metodo::Delete, "/sessao", None)
            .await
            .is_ok();
        crate::plataforma::guardar(SAIR_PENDENTE, if confirmou { "0" } else { "1" });
        let aviso = (!confirmou).then(|| t("casca.sair_sem_conexao").to_string());
        self.do_usuario.esquecer();
        self.situacao.set(Situacao::Fora { aviso });
    }

    /// Encerra no servidor a sessao de um "Sair" pendente. Sem pendencia, nao pede nada. Enquanto o servidor nao
    /// confirmar, devolve o erro: quem chama nao segue para dentro.
    pub(crate) async fn refazer_saida(self) -> Result<(), ErroApi> {
        if !saida_pendente() {
            return Ok(());
        }
        self.fazer::<()>(Metodo::Delete, "/sessao", None).await?;
        crate::plataforma::guardar(SAIR_PENDENTE, "0");
        Ok(())
    }

    /// GET com resposta JSON.
    pub(crate) async fn ler<T: DeserializeOwned>(self, caminho: &str) -> Result<T, ErroApi> {
        let corpo = self.pedir(Metodo::Get, caminho, None).await?;
        serde_json::from_str(&corpo).map_err(|_| ErroApi::da_resposta(200, ""))
    }

    /// POST/PUT com corpo e resposta JSON.
    pub(crate) async fn enviar<T: DeserializeOwned, C: Serialize>(
        self,
        metodo: Metodo,
        caminho: &str,
        corpo: &C,
    ) -> Result<T, ErroApi> {
        let json = serde_json::to_string(corpo).map_err(|_| ErroApi::rede())?;
        let resposta = self.pedir(metodo, caminho, Some(json)).await?;
        serde_json::from_str(&resposta).map_err(|_| ErroApi::da_resposta(200, ""))
    }

    /// Pedido cuja resposta nao tem corpo (204).
    pub(crate) async fn fazer<C: Serialize>(
        self,
        metodo: Metodo,
        caminho: &str,
        corpo: Option<&C>,
    ) -> Result<(), ErroApi> {
        let json = match corpo {
            Some(c) => Some(serde_json::to_string(c).map_err(|_| ErroApi::rede())?),
            None => None,
        };
        self.pedir(metodo, caminho, json).await.map(|_| ())
    }

    async fn pedir(
        mut self,
        metodo: Metodo,
        caminho: &str,
        corpo: Option<String>,
    ) -> Result<String, ErroApi> {
        let (status, texto) =
            transporte::pedir(metodo, &format!("/api/v1{caminho}"), corpo).await?;
        if (200..300).contains(&status) {
            return Ok(texto);
        }
        let erro = ErroApi::da_resposta(status, &texto);
        // so' quem estava dentro "perde" a sessao; na primeira carga, 401 e' so' "ainda nao entrou"
        let dentro = matches!(&*self.situacao.peek(), Situacao::Dentro(_));
        if dentro && erro.sessao_terminou() {
            self.situacao.set(Situacao::Fora {
                aviso: Some(erro.mensagem.clone()),
            });
        } else if dentro && erro.senha_provisoria() {
            if let Situacao::Dentro(eu) = &mut *self.situacao.write() {
                eu.trocar_senha = true;
            }
        }
        Err(erro)
    }
}

#[cfg(target_arch = "wasm32")]
mod transporte {
    use gloo_net::http::Request;

    use super::{ErroApi, Metodo};

    pub(super) async fn pedir(
        metodo: Metodo,
        url: &str,
        corpo: Option<String>,
    ) -> Result<(u16, String), ErroApi> {
        let b = match metodo {
            Metodo::Get => Request::get(url),
            Metodo::Post => Request::post(url),
            Metodo::Put => Request::put(url),
            Metodo::Delete => Request::delete(url),
        };
        let r = match corpo {
            Some(c) => {
                b.header("content-type", "application/json")
                    .body(c)
                    .map_err(|_| ErroApi::rede())?
                    .send()
                    .await
            }
            None => b.send().await,
        }
        .map_err(|_| ErroApi::rede())?;
        let status = r.status();
        let texto = r.text().await.map_err(|_| ErroApi::rede())?;
        Ok((status, texto))
    }
}

#[cfg(all(not(target_arch = "wasm32"), feature = "nativo"))]
#[path = "nativo.rs"]
pub(crate) mod transporte;

#[cfg(all(not(target_arch = "wasm32"), not(feature = "nativo")))]
mod transporte {
    use super::{ErroApi, Metodo};

    /// Fora do navegador nao ha' servidor para conversar (o teste das regras de tela nao precisa dele).
    pub(super) async fn pedir(
        _: Metodo,
        _: &str,
        _: Option<String>,
    ) -> Result<(u16, String), ErroApi> {
        Err(ErroApi::rede())
    }
}

/// Roda no aplicativo do celular: a pagina nao nasceu do servidor (e da' para trocar de servidor).
pub(crate) const NO_APP: bool = cfg!(all(not(target_arch = "wasm32"), feature = "nativo"));

/// O aplicativo ainda nao tem servidor (nem pareado, nem dado na compilacao). No navegador, nunca.
pub(crate) fn precisa_parear() -> bool {
    #[cfg(all(not(target_arch = "wasm32"), feature = "nativo"))]
    {
        !transporte::configurado()
    }
    #[cfg(not(all(not(target_arch = "wasm32"), feature = "nativo")))]
    {
        false
    }
}

/// Pareia com o servidor do `endereco` conferindo o `codigo` e passa a conversar com ele. Fora do aplicativo nao ha'
/// o que parear.
pub(crate) async fn parear(endereco: &str, codigo: &str) -> Result<(), ErroApi> {
    #[cfg(all(not(target_arch = "wasm32"), feature = "nativo"))]
    {
        let s = transporte::parear(endereco, codigo).await?;
        transporte::lembrar(&s)
    }
    #[cfg(not(all(not(target_arch = "wasm32"), feature = "nativo")))]
    {
        let _ = (endereco, codigo);
        Err(ErroApi::rede())
    }
}

/// "Trocar de servidor": o aplicativo esquece o servidor e a sessao.
pub(crate) fn esquecer_servidor() -> Result<(), ErroApi> {
    #[cfg(all(not(target_arch = "wasm32"), feature = "nativo"))]
    {
        transporte::esquecer()
    }
    #[cfg(not(all(not(target_arch = "wasm32"), feature = "nativo")))]
    {
        Ok(())
    }
}

/// Espera `ms` milissegundos (no navegador e no aplicativo); no teste das regras de tela, nao espera.
pub(crate) async fn esperar(ms: u32) {
    #[cfg(target_arch = "wasm32")]
    gloo_timers::future::TimeoutFuture::new(ms).await;
    #[cfg(all(not(target_arch = "wasm32"), feature = "mobile"))]
    tokio::time::sleep(std::time::Duration::from_millis(u64::from(ms))).await;
    #[cfg(all(not(target_arch = "wasm32"), not(feature = "mobile")))]
    let _ = ms;
}

#[cfg(test)]
mod testes {
    use super::ErroApi;

    #[test]
    fn le_o_envelope_com_campos_e_parecidas() {
        let corpo = r#"{"erro":{"codigo":"geral.duplicidade","mensagem":"Ja existe","id":"ab12",
            "campos":[{"campo":"contatos.0.valor","codigo":"pessoa.email_invalido","mensagem":"E-mail invalido."}],
            "parecidas":[{"id":7,"nome":"Helena Prado","motivo":"duplicidade.email"}]}}"#;
        let e = ErroApi::da_resposta(409, corpo);
        assert_eq!(e.status, 409);
        assert_eq!(e.codigo, "geral.duplicidade");
        assert_eq!(e.id, "ab12");
        assert_eq!(e.do_campo("contatos.0.valor"), Some("E-mail invalido."));
        assert_eq!(e.do_campo("nome"), None);
        assert_eq!(e.parecidas[0].id, 7);
    }

    #[test]
    fn corpo_fora_do_formato_nao_aparece_na_tela() {
        let e = ErroApi::da_resposta(502, "<html>Bad Gateway nginx/1.2 /srv/app</html>");
        assert_eq!(e.status, 502);
        assert!(e.mensagem.contains("502"), "{}", e.mensagem);
        assert!(!e.mensagem.contains("nginx"), "{}", e.mensagem);
    }

    #[test]
    fn so_o_401_que_nao_e_da_entrada_encerra_a_sessao() {
        let e = |status, codigo: &str| ErroApi {
            status,
            codigo: codigo.into(),
            ..Default::default()
        };
        assert!(e(401, "sessao.expirada").sessao_terminou());
        assert!(!e(401, "sessao.credenciais").sessao_terminou());
        assert!(!e(403, "geral.sem_permissao").sessao_terminou());
        assert!(e(403, "sessao.senha_provisoria").senha_provisoria());
        assert!(!e(403, "geral.sem_permissao").senha_provisoria());
        assert!(!ErroApi::rede().sessao_terminou());
    }
}
