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

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::task::{Poll, Waker};

use crm360_tipos::acesso::Eu;
use crm360_tipos::erro::{Envelope, ErroCampo};
use crm360_tipos::pessoa::Parecida;
use dioxus::prelude::*;
use serde::de::DeserializeOwned;
use serde::Serialize;
use time::{Duration, OffsetDateTime};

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

/// O codigo da configuracao gravada que nao se le (gravar por cima e' o conserto).
pub(crate) const ILEGIVEL: &str = "configuracao.ilegivel";

impl ErroApi {
    /// Sem resposta do servidor.
    pub(crate) fn rede() -> Self {
        Self {
            codigo: "rede".into(),
            mensagem: t("erro.rede").into(),
            ..Default::default()
        }
    }

    /// O servidor nao respondeu a tempo: o que foi pedido pode ter sido feito.
    pub(crate) fn demorou() -> Self {
        Self {
            codigo: "rede.demorou".into(),
            mensagem: t("erro.demorou").into(),
            ..Default::default()
        }
    }

    /// O servidor respondeu que deu certo e o corpo nao se le (uma versao diferente, um proxy no caminho). O que foi
    /// pedido foi feito: dizer so' "erro" faria a pessoa repetir.
    fn ilegivel(status: u16, metodo: Metodo) -> Self {
        Self {
            status,
            codigo: "resposta.ilegivel".into(),
            mensagem: match metodo {
                Metodo::Get => t("erro.resposta_ilegivel").into(),
                _ => t("erro.feito_sem_resposta").into(),
            },
            ..Default::default()
        }
    }

    /// Nao se sabe se o pedido foi feito (sem resposta, resposta que nao se le, falha do servidor ou de um proxy no
    /// caminho). Recusa do servidor nao e' duvida.
    pub(crate) fn incerto(&self) -> bool {
        self.status == 0 || self.status >= 500 || self.codigo == "resposta.ilegivel"
    }

    /// A recusa que nada diz sobre uma tentativa anterior do mesmo pedido: a sessao venceu, falta permissao, passou do
    /// limite. O que ficou na duvida continua na duvida.
    fn so_desta_vez(&self) -> bool {
        matches!(self.status, 401 | 403 | 408 | 429)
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

/// Os pedidos de criar que ficaram sem resposta, por caminho e corpo. Repetir o mesmo pedido leva a mesma chave, e o servidor
/// devolve o que ja' fez em vez de fazer de novo; pedido diferente, ou depois de uma resposta, leva chave nova. Mora
/// acima das telas: fechar a folha e abrir de novo ainda e' o mesmo pedido.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Pendentes(BTreeMap<(String, String), Pendente>);

#[derive(Debug, Clone, PartialEq)]
struct Pendente {
    chave: String,
    desde: OffsetDateTime,
}

/// Passado este tempo, o mesmo pedido e' vontade nova da pessoa, nao repeticao.
const REPETE_EM: Duration = Duration::minutes(10);

impl Pendentes {
    fn chave(
        &mut self,
        caminho: &str,
        corpo: &str,
        agora: OffsetDateTime,
        sorteio: impl FnOnce() -> String,
    ) -> String {
        self.0.retain(|_, p| (agora - p.desde).abs() < REPETE_EM);
        let qual = (caminho.to_string(), corpo.to_string());
        if let Some(p) = self.0.get(&qual) {
            return p.chave.clone();
        }
        let chave = sorteio();
        self.0.insert(
            qual,
            Pendente {
                chave: chave.clone(),
                desde: agora,
            },
        );
        chave
    }

    /// A resposta do pedido `chave`: feito ou recusado, sai; na duvida, fica para a repeticao.
    fn respondido(&mut self, chave: &str, erro: Option<&ErroApi>) {
        if !erro.is_some_and(|e| e.incerto() || e.so_desta_vez()) {
            self.0.retain(|_, p| p.chave != chave);
        }
    }
}

/// O que uma tela pediu para se completar (listas de escolha, sugestoes) e nao chegou. A casca avisa.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Faltou(pub(crate) Option<ErroApi>);

/// Pedidos que podem demorar por si (copia do banco inteiro, planilha, arquivo pela rede do celular).
const DEMORADOS: &[&str] = &[
    "/backups",
    "/importacoes",
    "export",
    "/anexos",
    "/anonimizacao",
    "/exemplos",
];

/// Quanto esperar a resposta: o bastante para o corpo subir numa rede lenta, e nunca para sempre (o botao que espera a
/// resposta ficaria preso).
pub(crate) fn prazo_do_pedido(caminho: &str, bytes: usize) -> std::time::Duration {
    let base = if DEMORADOS.iter().any(|d| caminho.contains(d)) {
        600
    } else {
        60
    };
    std::time::Duration::from_secs(base + bytes as u64 / 50_000)
}

/// O cliente da API de uma tela. E' `Copy`: cada tela pega o seu com [`use_api`].
#[derive(Clone, Copy)]
pub(crate) struct Api {
    situacao: Signal<Situacao>,
    faltou: Signal<Faltou>,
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
    pub(crate) fn nova(
        situacao: Signal<Situacao>,
        faltou: Signal<Faltou>,
        do_usuario: crate::DoUsuario,
    ) -> Self {
        Self {
            situacao,
            faltou,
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
        serde_json::from_str(&corpo).map_err(|_| ErroApi::ilegivel(200, Metodo::Get))
    }

    /// GET que a tela faz sozinha, a cada minuto. Com `sem_uso` (ninguem mexeu desde o anterior), ele nao segura a sessao
    /// aberta.
    pub(crate) async fn ler_sozinha<T: DeserializeOwned>(
        self,
        caminho: &str,
        sem_uso: bool,
    ) -> Result<T, ErroApi> {
        let corpo = self.pedir_de(Metodo::Get, caminho, None, sem_uso).await?;
        serde_json::from_str(&corpo).map_err(|_| ErroApi::ilegivel(200, Metodo::Get))
    }

    /// O que a tela pediu para se completar nao chegou: a casca avisa que falta uma parte, em vez de a lista aparecer
    /// vazia como se nao houvesse nada. Sessao que terminou ja' leva a' entrada.
    pub(crate) fn faltou(mut self, e: ErroApi) -> ErroApi {
        if !e.sessao_terminou() {
            self.faltou.set(Faltou(Some(e.clone())));
        }
        e
    }

    /// POST que cria: se a resposta se perder, repetir o mesmo pedido nao cria outro.
    ///
    /// O pedido segue ate' a resposta mesmo que a tela saia: a chave se solta na hora certa, e a mesma nota pedida depois
    /// e' outra nota.
    pub(crate) async fn criar<T: DeserializeOwned + 'static, C: Serialize>(
        self,
        caminho: &str,
        corpo: &C,
    ) -> Result<T, ErroApi> {
        self.criar_e(caminho, corpo, |_| ()).await
    }

    /// Como [`Self::criar`], e chama `gravou` com o que foi criado mesmo que a tela ja' tenha saido. O rascunho que
    /// sobrevive a folha se limpa ali: reabrir e salvar de novo criaria outro. So' mexa em sinal da raiz,
    /// e nao feche a tela ali: quem espera a resposta sumiria antes de seguir (abrir o que foi criado).
    pub(crate) async fn criar_e<T: DeserializeOwned + 'static, C: Serialize>(
        self,
        caminho: &str,
        corpo: &C,
        gravou: impl FnOnce(&T) + 'static,
    ) -> Result<T, ErroApi> {
        let mut pendentes = self.do_usuario.pendentes;
        let mut v = serde_json::to_value(corpo).map_err(|_| ErroApi::rede())?;
        let chave = pendentes.write().chave(
            caminho,
            &v.to_string(),
            crate::plataforma::agora(),
            crate::plataforma::sorteio,
        );
        v["chave_pedido"] = chave.as_str().into();
        let caminho = caminho.to_string();
        let resposta = Rc::new(RefCell::new((None, None::<Waker>)));
        let entrega = resposta.clone();
        dioxus::core::spawn_forever(async move {
            let r = self.enviar::<T, _>(Metodo::Post, &caminho, &v).await;
            pendentes.write().respondido(&chave, r.as_ref().err());
            if let Ok(g) = &r {
                gravou(g);
            }
            let acorda = {
                let mut e = entrega.borrow_mut();
                e.0 = Some(r);
                e.1.take()
            };
            if let Some(w) = acorda {
                w.wake();
            }
        });
        std::future::poll_fn(move |cx| {
            let mut e = resposta.borrow_mut();
            match e.0.take() {
                Some(r) => Poll::Ready(r),
                None => {
                    e.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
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
        serde_json::from_str(&resposta).map_err(|_| ErroApi::ilegivel(200, metodo))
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
        self,
        metodo: Metodo,
        caminho: &str,
        corpo: Option<String>,
    ) -> Result<String, ErroApi> {
        self.pedir_de(metodo, caminho, corpo, false).await
    }

    async fn pedir_de(
        mut self,
        metodo: Metodo,
        caminho: &str,
        corpo: Option<String>,
        sem_uso: bool,
    ) -> Result<String, ErroApi> {
        let (status, texto) =
            transporte::pedir(metodo, &format!("/api/v1{caminho}"), corpo, sem_uso).await?;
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
    use crm360_tipos::acesso::CABECALHO_SEM_USO;
    use gloo_net::http::Request;

    use super::{ErroApi, Metodo};

    pub(super) async fn pedir(
        metodo: Metodo,
        url: &str,
        corpo: Option<String>,
        sem_uso: bool,
    ) -> Result<(u16, String), ErroApi> {
        let b = match metodo {
            Metodo::Get => Request::get(url),
            Metodo::Post => Request::post(url),
            Metodo::Put => Request::put(url),
            Metodo::Delete => Request::delete(url),
        };
        // o navegador esperaria para sempre: passou do prazo, o pedido e' largado e a tela diz
        let prazo = super::prazo_do_pedido(url, corpo.as_ref().map_or(0, String::len));
        let prazo = crate::plataforma::Prazo::novo(prazo).ok_or_else(ErroApi::rede)?;
        let falhou = || {
            if prazo.passou() {
                ErroApi::demorou()
            } else {
                ErroApi::rede()
            }
        };
        let b = b.abort_signal(Some(&prazo.sinal()));
        let b = if sem_uso {
            b.header(CABECALHO_SEM_USO, "1")
        } else {
            b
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
        .map_err(|_| falhou())?;
        let status = r.status();
        crate::plataforma::acertar_relogio(r.headers().get("date").as_deref());
        let texto = r.text().await.map_err(|_| falhou())?;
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
        _: bool,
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
    use super::{prazo_do_pedido, ErroApi, Metodo, Pendentes};

    /// Quem cria registro por um formulario que pode sair segura o formulario ate' a resposta. Sem isso ele sai, o
    /// registro nasce sem ninguem ver, e criar de novo faz outro.
    #[test]
    fn o_formulario_que_cria_fica_parado_enquanto_grava() {
        for (nome, fonte) in [
            ("novo", include_str!("novo.rs")),
            ("negocio", include_str!("negocio.rs")),
            ("tarefa", include_str!("tarefa.rs")),
            ("incidente", include_str!("incidente.rs")),
        ] {
            assert!(
                fonte.contains("api\n            .criar") || fonte.contains("api.criar"),
                "{nome}"
            );
            assert!(
                fonte.contains(r#""inert": enviando().then_some("")"#),
                "{nome}: o formulario nao para enquanto grava"
            );
        }
    }

    #[test]
    fn repetir_o_pedido_sem_resposta_leva_a_mesma_chave_e_depois_da_resposta_outra() {
        let n = std::cell::Cell::new(0);
        let sorteio = || {
            n.set(n.get() + 1);
            format!("k{}", n.get())
        };
        let t0 = time::macros::datetime!(2026-12-27 12:00 UTC);
        let mut p = Pendentes::default();
        assert_eq!(p.chave("/x", "a", t0, sorteio), "k1");
        // sem conexao, demorou ou resposta que nao se le: pode ter sido feito
        for e in [
            ErroApi::rede(),
            ErroApi::demorou(),
            ErroApi::ilegivel(200, Metodo::Post),
        ] {
            p.respondido("k1", Some(&e));
            assert_eq!(p.chave("/x", "a", t0, sorteio), "k1");
        }
        // a sessao venceu na repeticao: nada se sabe da primeira, a chave fica
        p.respondido("k1", Some(&ErroApi::da_resposta(401, "")));
        assert_eq!(p.chave("/x", "a", t0, sorteio), "k1");
        // outra tela nao mexe nesta
        assert_eq!(p.chave("/y", "a", t0, sorteio), "k2");
        assert_eq!(p.chave("/x", "a", t0, sorteio), "k1");
        // mudou o que se pede: outro pedido, e o primeiro continua esperando a repeticao dele
        assert_eq!(p.chave("/x", "b", t0, sorteio), "k3");
        assert_eq!(p.chave("/x", "a", t0, sorteio), "k1");
        // passou muito tempo: e' vontade nova
        let depois = t0 + super::REPETE_EM;
        assert_eq!(p.chave("/x", "b", depois, sorteio), "k4");
        // o servidor recusou, ou fez: o proximo igual e' outro pedido
        p.respondido("k4", Some(&ErroApi::da_resposta(422, "")));
        assert_eq!(p.chave("/x", "b", depois, sorteio), "k5");
        p.respondido("k5", None);
        assert_eq!(p.chave("/x", "b", depois, sorteio), "k6");
        // a resposta atrasada de um pedido anterior nao encerra o de agora
        p.respondido("k5", None);
        assert_eq!(p.chave("/x", "b", depois, sorteio), "k6");
    }

    #[test]
    fn a_resposta_que_nao_se_le_diz_que_foi_feito() {
        let e = ErroApi::ilegivel(200, Metodo::Post);
        assert_eq!(e.mensagem, crate::textos::t("erro.feito_sem_resposta"));
        assert_ne!(ErroApi::ilegivel(200, Metodo::Get).mensagem, e.mensagem);
    }

    #[test]
    fn o_prazo_cobre_o_anexo_de_10_mb_e_nao_e_eterno() {
        assert_eq!(prazo_do_pedido("/api/v1/tarefas", 200).as_secs(), 60);
        assert_eq!(prazo_do_pedido("/api/v1/backups", 2).as_secs(), 600);
        // 10 MB em base64
        assert!(prazo_do_pedido("/api/v1/pessoas/1/anexos", 13_981_016).as_secs() > 800);
    }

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
