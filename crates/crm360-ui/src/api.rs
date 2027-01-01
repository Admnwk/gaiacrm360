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
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::rc::Rc;
use std::task::{Poll, Waker};

use crm360_tipos::acesso::Eu;
use crm360_tipos::campo::ValorCampo;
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
    /// Uma tentativa anterior do mesmo pedido ficou sem resposta e pode ter gravado.
    pub(crate) talvez_gravado: bool,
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

    /// Recusado aqui mesmo, sem falar com o servidor.
    pub(crate) fn local(codigo: &str, texto: &'static str) -> Self {
        Self {
            codigo: codigo.into(),
            mensagem: t(texto).into(),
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

    /// A recusa de quem repetiu um pedido que ficou sem resposta: o primeiro pode ter sido feito.
    fn talvez_nosso(mut self) -> Self {
        if self.codigo == "geral.conflito" {
            self.mensagem = t("erro.talvez_gravado").into();
            self.talvez_gravado = true;
        } else if matches!(self.status, 404 | 409) && self.parecidas.is_empty() {
            self.mensagem = format!("{} {}", self.mensagem, t("erro.talvez_gravado"));
            self.talvez_gravado = true;
        }
        self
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
                talvez_gravado: false,
            },
            Err(_) => Self {
                status,
                codigo: "geral.interno".into(),
                mensagem: t("erro.resposta_estranha").replace("{n}", &status.to_string()),
                ..Default::default()
            },
        }
    }

    /// O que mostrar fora das caixas: o erro geral ou o de campo que esta tela nao tem (`caixas` = os que ela tem; `*` vale
    /// por um pedaco do caminho ou pelo resto dele). Sem isto o pedido e' recusado e nada na tela diz por que.
    pub(crate) fn sem_caixa(&self, caixas: &[&str]) -> Option<Self> {
        if self.campos.is_empty() {
            return Some(self.clone());
        }
        let casa = |caixa: &str, campo: &str| {
            let (mut c, mut p) = (caixa.split('.').peekable(), campo.split('.'));
            while let Some(parte) = c.next() {
                match p.next() {
                    Some(_) if parte == "*" && c.peek().is_none() => return true,
                    Some(x) if parte == "*" || parte == x => (),
                    _ => return false,
                }
            }
            p.next().is_none()
        };
        let fora: Vec<String> = self
            .campos
            .iter()
            .filter(|p| !caixas.iter().any(|c| casa(c, &p.campo)))
            .map(|p| {
                let chave = format!("campo.{}", p.campo);
                let nome = t(&chave);
                if let Some(extra) = p.campo.strip_prefix("campos.") {
                    t("erro.campo_extra")
                        .replace("{campo}", extra)
                        .replace("{erro}", &p.mensagem)
                } else if nome == chave {
                    p.mensagem.clone()
                } else {
                    format!("{nome}: {}", p.mensagem)
                }
            })
            .collect();
        (!fora.is_empty()).then(|| Self {
            mensagem: fora.join(" "),
            ..self.clone()
        })
    }

    /// Como [`Self::sem_caixa`], com as caixas dos campos customizados que a tela desenhou (o oculto nao tem).
    pub(crate) fn sem_caixa_com(&self, caixas: &[&str], extras: &[ValorCampo]) -> Option<Self> {
        let extras: Vec<String> = (extras.iter().filter(|c| !c.oculto))
            .map(|c| format!("campos.{}", c.chave))
            .collect();
        let mut todas = caixas.to_vec();
        todas.extend(extras.iter().map(String::as_str));
        self.sem_caixa(&todas)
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

/// As gravacoes que ficaram sem resposta: o registro, a revisao que a tela tinha e o corpo. Se a tentativa seguinte
/// sobre a mesma revisao e' recusada por conflito, quem mudou o registro pode ter sido ela mesma, e nao "outra pessoa".
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Incertos(
    /// O pedido, e se a pessoa ja' foi avisada de que ele pode ter gravado.
    BTreeMap<String, bool>,
);

impl Incertos {
    /// O registro e a revisao do pedido: `/negocios/5/ganhar` e `/negocios/5?rev=3` falam do mesmo negocio. Sem revisao,
    /// o pedido inteiro. `None` = leitura, ou pedido com chave propria (repetir ja' devolve o que foi feito).
    fn qual(metodo: Metodo, caminho: &str, corpo: Option<&str>) -> Option<String> {
        if metodo == Metodo::Get {
            return None;
        }
        let (rota, busca) = caminho.split_once('?').unwrap_or((caminho, ""));
        let json: Option<serde_json::Value> = corpo.and_then(|c| serde_json::from_str(c).ok());
        let do_corpo = |campo: &str| json.as_ref().and_then(|j| j.get(campo));
        if do_corpo("chave_pedido").is_some() {
            return None;
        }
        let da_busca = busca.split('&').find_map(|p| p.strip_prefix("rev="));
        let rev = do_corpo("rev")
            .and_then(serde_json::Value::as_i64)
            .map(|r| r.to_string())
            .or(da_busca.map(str::to_string));
        Some(match rev {
            Some(r) => {
                let registro: Vec<&str> =
                    rota.split('/').filter(|p| !p.is_empty()).take(2).collect();
                format!("{}#{r}", registro.join("/"))
            }
            // CALADO-OK: pedido sem corpo; nada falhou
            None => format!("{caminho}#{}", corpo.unwrap_or_default()),
        })
    }

    /// O pedido vai sair: ate' a resposta chegar ele e' duvida, mesmo que a tela saia antes. Devolve se ja' era.
    fn vai_sair(&mut self, qual: &str) -> bool {
        self.0.insert(qual.to_string(), false).is_some()
    }

    /// Criar de novo o que ficou sem resposta faria dois: avisa uma vez, e o pedido seguinte vai (ainda em duvida: a
    /// recusa dele pode ser por causa do primeiro).
    fn avisar_antes_de_repetir(&mut self, qual: &str) -> bool {
        match self.0.get_mut(qual) {
            Some(avisada) => !std::mem::replace(avisada, true),
            None => false,
        }
    }

    /// Anota como o pedido `qual` terminou (`duvida` = ja' havia um igual sem resposta). Devolve o erro como a pessoa deve ler: o conflito depois de uma tentativa sem
    /// resposta diz que ela mesma pode ter gravado. Fica anotado ate' gravar ou a tela passar a outra revisao.
    fn respondido(
        &mut self,
        qual: &str,
        duvida: bool,
        r: Result<String, ErroApi>,
    ) -> Result<String, ErroApi> {
        match r {
            Ok(v) => {
                self.0.remove(qual);
                Ok(v)
            }
            Err(e) if e.incerto() => {
                self.0.insert(qual.to_string(), false);
                Err(e)
            }
            Err(e) if duvida => {
                // este foi recusado; do primeiro, a pessoa ja' sabe
                self.0.insert(qual.to_string(), true);
                Err(e.talvez_nosso())
            }
            Err(e) => {
                self.0.remove(qual);
                Err(e)
            }
        }
    }
}

/// Os formularios com o pedido no ar, pelo prefixo das caixas deles.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct NoAr(BTreeSet<String>);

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

/// Espera `pedido` e chama `depois` com a resposta. O pedido segue ate' o fim mesmo que quem espera suma (a tela saiu).
/// Entrou outro usuario no meio: `depois` nao roda, porque o que ele guarda seria visto por quem nao pediu.
async fn ate_o_fim<T: 'static>(
    usuario: crate::DoUsuario,
    pedido: impl Future<Output = Result<T, ErroApi>> + 'static,
    depois: impl FnOnce(&Result<T, ErroApi>) + 'static,
) -> Result<T, ErroApi> {
    let resposta = Rc::new(RefCell::new((None, None::<Waker>)));
    let entrega = resposta.clone();
    let quem = usuario.quem();
    dioxus::core::spawn_forever(async move {
        let r = pedido.await;
        if usuario.quem() == quem {
            depois(&r);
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
        ate_o_fim(
            self.do_usuario,
            async move { self.enviar::<T, _>(Metodo::Post, &caminho, &v).await },
            move |r| {
                pendentes.write().respondido(&chave, r.as_ref().err());
                if let Ok(g) = r {
                    gravou(g);
                }
            },
        )
        .await
    }

    /// Como [`Self::enviar`], e segue ate' a resposta mesmo que a tela saia: `gravou` recebe o que so' se mostra uma vez
    /// (senha, segredo) ou limpa o rascunho do que foi gravado. Valem as regras do [`Self::criar_e`].
    pub(crate) async fn enviar_e<T: DeserializeOwned + 'static, C: Serialize>(
        self,
        metodo: Metodo,
        caminho: &str,
        corpo: &C,
        gravou: impl FnOnce(&T) + 'static,
    ) -> Result<T, ErroApi> {
        let v = serde_json::to_value(corpo).map_err(|_| ErroApi::rede())?;
        let caminho = caminho.to_string();
        ate_o_fim(
            self.do_usuario,
            async move { self.enviar::<T, _>(metodo, &caminho, &v).await },
            move |r| {
                if let Ok(g) = r {
                    gravou(g);
                }
            },
        )
        .await
    }

    /// Grava um formulario cujas caixas usam [`crate::digitado::use_digitado`]: gravou, o que estava guardado com o
    /// `prefixo` se esquece, mesmo que a tela ja' tenha saido.
    pub(crate) async fn gravar<T: DeserializeOwned + 'static, C: Serialize>(
        self,
        metodo: Metodo,
        caminho: &str,
        corpo: &C,
        prefixo: impl Into<String>,
    ) -> Result<T, ErroApi> {
        self.gravar_e(metodo, caminho, corpo, prefixo, |_: &T| ())
            .await
    }

    /// Como [`Self::gravar`], e `gravou` recebe a resposta mesmo que a tela ja' tenha saido. Valem as regras do
    /// [`Self::criar_e`].
    pub(crate) async fn gravar_e<T: DeserializeOwned + 'static, C: Serialize>(
        self,
        metodo: Metodo,
        caminho: &str,
        corpo: &C,
        prefixo: impl Into<String>,
        gravou: impl FnOnce(&T) + 'static,
    ) -> Result<T, ErroApi> {
        let prefixo = prefixo.into();
        let v = serde_json::to_value(corpo).map_err(|_| ErroApi::rede())?;
        self.pode_gravar(metodo, caminho, &v.to_string(), &prefixo)?;
        let caminho = caminho.to_string();
        ate_o_fim(
            self.do_usuario,
            async move { self.enviar::<T, _>(metodo, &caminho, &v).await },
            move |r| {
                self.terminou(metodo, &prefixo, r.is_ok());
                if let Ok(g) = r {
                    gravou(g);
                }
            },
        )
        .await
    }

    /// Um formulario de cada vez: quem saiu e voltou com o pedido no ar encontra as caixas cheias, e salvar de novo
    /// criaria outro. O que ficou sem resposta tambem avisa antes de repetir.
    fn pode_gravar(
        self,
        metodo: Metodo,
        caminho: &str,
        corpo: &str,
        prefixo: &str,
    ) -> Result<(), ErroApi> {
        let (mut no_ar, mut incertos) = (self.do_usuario.no_ar, self.do_usuario.incertos);
        if no_ar.peek().0.contains(prefixo) {
            return Err(ErroApi::local("rede.no_ar", "erro.no_ar"));
        }
        let repete = metodo == Metodo::Post
            && Incertos::qual(metodo, caminho, Some(corpo))
                .is_some_and(|q| incertos.write().avisar_antes_de_repetir(&q));
        if repete {
            return Err(ErroApi::local("rede.talvez_criado", "erro.talvez_criado"));
        }
        no_ar.write().0.insert(prefixo.to_string());
        Ok(())
    }

    fn terminou(self, metodo: Metodo, prefixo: &str, gravou: bool) {
        let (mut no_ar, mut digitados) = (self.do_usuario.no_ar, self.do_usuario.digitados);
        no_ar.write().0.remove(prefixo);
        match metodo {
            _ if !gravou => (),
            // criou: o formulario volta ao comeco. Alterou: a tela fica como esta' ate' reler o registro
            Metodo::Post => digitados.write().zerar(prefixo),
            _ => digitados.write().esquecer(prefixo),
        }
    }

    /// Como [`Self::gravar`], quando a resposta nao tem corpo (204).
    pub(crate) async fn gravar_sem_corpo<C: Serialize>(
        self,
        metodo: Metodo,
        caminho: &str,
        corpo: &C,
        prefixo: impl Into<String>,
    ) -> Result<(), ErroApi> {
        let v = serde_json::to_value(corpo).map_err(|_| ErroApi::rede())?;
        let prefixo = prefixo.into();
        self.pode_gravar(metodo, caminho, &v.to_string(), &prefixo)?;
        let caminho = caminho.to_string();
        ate_o_fim(
            self.do_usuario,
            async move { self.fazer(metodo, &caminho, Some(&v)).await },
            move |r| self.terminou(metodo, &prefixo, r.is_ok()),
        )
        .await
    }

    /// Gravou ou desistiu: as caixas guardadas com o `prefixo` somem.
    pub(crate) fn esquecer_digitado(self, prefixo: &str) {
        let mut digitados = self.do_usuario.digitados;
        digitados.write().esquecer(prefixo);
    }

    /// Criou: as caixas guardadas com o `prefixo` voltam ao comeco, tambem na tela que se abriu de novo.
    pub(crate) fn zerar_digitado(self, prefixo: &str) {
        let mut digitados = self.do_usuario.digitados;
        digitados.write().zerar(prefixo);
    }

    /// O fuso da organizacao mudou: esta tela passa a ele na hora.
    pub(crate) fn mudou_o_fuso(mut self, minutos: i32) {
        let e_outro =
            matches!(&*self.situacao.peek(), Situacao::Dentro(eu) if eu.fuso_minutos != minutos);
        if !e_outro {
            return;
        }
        if let Situacao::Dentro(eu) = &mut *self.situacao.write() {
            eu.fuso_minutos = minutos;
        }
    }

    /// A pessoa mudou a revisao do registro sem passar pelo formulario dele: o digitado segue para a nova.
    pub(crate) fn seguir_revisao(self, registro: &str, de: i64, para: i64) {
        let mut digitados = self.do_usuario.digitados;
        digitados.write().mudar_revisao(registro, de, para);
    }

    /// Quem esta' dentro ainda e' o `usuario`.
    pub(crate) fn e_de(self, usuario: i64) -> bool {
        self.do_usuario.quem() == Some(usuario)
    }

    /// Ha' algo que sair (ou recarregar a pagina) perderia: rascunho, texto digitado, senha ou segredo por anotar.
    pub(crate) fn perderia_algo(self) -> bool {
        self.do_usuario.perderia_algo()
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
        let Some(qual) = Incertos::qual(metodo, caminho, corpo.as_deref()) else {
            return self.pedir_de(metodo, caminho, corpo, false).await;
        };
        let mut incertos = self.do_usuario.incertos;
        let quem = self.do_usuario.quem();
        let duvida = incertos.write().vai_sair(&qual);
        let r = self.pedir_de(metodo, caminho, corpo, false).await;
        if self.do_usuario.trocou(quem) {
            return r;
        }
        let r = incertos.write().respondido(&qual, duvida, r);
        r
    }

    async fn pedir_de(
        mut self,
        metodo: Metodo,
        caminho: &str,
        corpo: Option<String>,
        sem_uso: bool,
    ) -> Result<String, ErroApi> {
        let quem = self.do_usuario.quem();
        let resposta =
            transporte::pedir(metodo, &format!("/api/v1{caminho}"), corpo, sem_uso).await;
        // o pedido era de quem saiu: a resposta nao encerra a sessao de quem entrou, nem aparece para ele
        if self.do_usuario.trocou(quem) {
            return Err(ErroApi::rede());
        }
        let (status, texto) = resposta?;
        if (200..300).contains(&status) {
            return Ok(texto);
        }
        Err(self.recusado(status, &texto))
    }

    /// A recusa do servidor, com o que ela muda na sessao desta tela.
    fn recusado(&mut self, status: u16, texto: &str) -> ErroApi {
        let erro = ErroApi::da_resposta(status, texto);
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
        erro
    }

    /// O arquivo de `caminho` (com o `/api/v1`), no aplicativo: o tipo e o conteudo. No navegador quem baixa e' ele.
    pub(crate) async fn baixar(mut self, caminho: &str) -> Result<(String, Vec<u8>), ErroApi> {
        let quem = self.do_usuario.quem();
        let resposta = transporte::baixar(caminho).await;
        // saiu no meio: o arquivo nao se guarda nem se abre na tela de entrada
        if self.do_usuario.quem() != quem {
            return Err(ErroApi::rede());
        }
        let (status, tipo, conteudo) = resposta?;
        if (200..300).contains(&status) {
            return Ok((tipo, conteudo));
        }
        Err(self.recusado(status, &String::from_utf8_lossy(&conteudo)))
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

    /// No navegador o arquivo sai pelo link da pagina.
    pub(super) async fn baixar(_: &str) -> Result<(u16, String, Vec<u8>), ErroApi> {
        Err(ErroApi::rede())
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

    /// No navegador o arquivo sai pelo link da pagina.
    pub(super) async fn baixar(_: &str) -> Result<(u16, String, Vec<u8>), ErroApi> {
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
    use super::{prazo_do_pedido, ErroApi, Incertos, Metodo, Pendentes};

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
    fn conflito_depois_de_tentativa_sem_resposta_nao_culpa_outra_pessoa() {
        let conflito = || ErroApi {
            status: 409,
            codigo: "geral.conflito".into(),
            mensagem: "Outra pessoa mudou.".into(),
            ..Default::default()
        };
        let nosso = crate::textos::t("erro.talvez_gravado");
        let qual =
            |caminho: &str, corpo: &str| Incertos::qual(Metodo::Put, caminho, Some(corpo)).unwrap();
        let mut i = Incertos::default();
        // o pedido sai e a resposta chega
        fn responder(
            i: &mut Incertos,
            q: &str,
            r: Result<String, ErroApi>,
        ) -> Result<String, ErroApi> {
            let duvida = i.vai_sair(q);
            i.respondido(q, duvida, r)
        }
        let q = qual("/pessoas/7", r#"{"nome":"Ana","rev":3}"#);
        // sem tentativa antes, foi mesmo outra pessoa
        let e = responder(&mut i, &q, Err(conflito())).unwrap_err();
        assert!(!e.talvez_gravado && e.mensagem != nosso);
        // ficou sem resposta; a pessoa muda mais uma letra e salva de novo sobre a mesma revisao
        assert!(responder(&mut i, &q, Err(ErroApi::rede())).is_err());
        let q2 = qual("/pessoas/7", r#"{"nome":"Ana S.","rev":3}"#);
        let e = responder(&mut i, &q2, Err(conflito())).unwrap_err();
        assert!(e.talvez_gravado && e.mensagem == nosso, "{e:?}");
        // tentou outra vez sem recarregar: continua valendo
        assert!(
            responder(&mut i, &q2, Err(conflito()))
                .unwrap_err()
                .talvez_gravado
        );
        // recarregou: a revisao e' outra, e o conflito agora e' de outra pessoa
        let q3 = qual("/pessoas/7", r#"{"nome":"Ana S.","rev":4}"#);
        assert!(
            !responder(&mut i, &q3, Err(conflito()))
                .unwrap_err()
                .talvez_gravado
        );
        // gravou: esquece
        assert!(responder(&mut i, &q, Ok(String::new())).is_ok());
        assert!(
            !responder(&mut i, &q, Err(conflito()))
                .unwrap_err()
                .talvez_gravado
        );
        // a tela saiu no meio do pedido e ninguem viu a resposta: e' duvida do mesmo jeito
        let q4 = qual("/negocios/9", r#"{"rev":1}"#);
        i.vai_sair(&q4);
        assert!(
            responder(&mut i, &q4, Err(conflito()))
                .unwrap_err()
                .talvez_gravado
        );
        // criar de novo o que ficou sem resposta avisa uma vez so'
        let novo = Incertos::qual(Metodo::Post, "/canais", Some(r#"{"nome":"Loja"}"#)).unwrap();
        assert!(!i.avisar_antes_de_repetir(&novo));
        assert!(responder(&mut i, &novo, Err(ErroApi::rede())).is_err());
        assert!(i.avisar_antes_de_repetir(&novo));
        assert!(!i.avisar_antes_de_repetir(&novo));
        // o que se repetiu segue em duvida: o conflito pode ser com o primeiro
        let e = responder(&mut i, &novo, Err(conflito())).unwrap_err();
        assert!(e.talvez_gravado);
        // o servidor recusou: nada a avisar de novo
        let recusa = ErroApi::da_resposta(422, "");
        assert!(responder(&mut i, &novo, Err(recusa)).is_err());
        assert!(!i.avisar_antes_de_repetir(&novo));
    }

    #[test]
    fn o_incerto_e_do_registro_e_da_revisao_e_nao_da_rota() {
        let q = |m, c: &str, b: Option<&str>| Incertos::qual(m, c, b);
        let n5 = Some("negocios/5#3".to_string());
        assert_eq!(
            q(Metodo::Post, "/negocios/5/ganhar", Some(r#"{"rev":3}"#)),
            n5
        );
        assert_eq!(q(Metodo::Delete, "/negocios/5?rev=3", None), n5);
        assert_eq!(
            q(Metodo::Delete, "/etapas/5?rev=3&destino=2", None).as_deref(),
            Some("etapas/5#3")
        );
        assert_ne!(q(Metodo::Delete, "/negocios/5?rev=4", None), n5);
        // leitura nao grava, e quem leva chave propria pode repetir sem medo
        assert_eq!(q(Metodo::Get, "/negocios/5", None), None);
        assert_eq!(
            q(Metodo::Post, "/negocios", Some(r#"{"chave_pedido":"k"}"#)),
            None
        );
        // sem revisao, so' o pedido igual
        let lote = |c| q(Metodo::Post, "/entradas/descartar", Some(c));
        assert_eq!(lote(r#"{"itens":[1]}"#), lote(r#"{"itens":[1]}"#));
        assert_ne!(lote(r#"{"itens":[1]}"#), lote(r#"{"itens":[2]}"#));
    }

    #[test]
    fn a_recusa_que_nao_e_conflito_continua_dizendo_o_que_e() {
        let nosso = crate::textos::t("erro.talvez_gravado");
        let e = ErroApi {
            status: 409,
            codigo: "incidente.ja_comunicado".into(),
            mensagem: "Ja' comunicado.".into(),
            ..Default::default()
        }
        .talvez_nosso();
        assert!(e.mensagem.starts_with("Ja' comunicado.") && e.mensagem.ends_with(nosso));
        let e = ErroApi {
            status: 422,
            mensagem: "Confira.".into(),
            ..Default::default()
        }
        .talvez_nosso();
        assert_eq!(e.mensagem, "Confira.");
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
    fn o_erro_de_campo_sem_caixa_na_tela_aparece_fora_dela() {
        let com = |campos: &[&str]| ErroApi {
            mensagem: "Confira os campos.".into(),
            campos: campos
                .iter()
                .map(|c| crm360_tipos::erro::ErroCampo {
                    campo: c.to_string(),
                    codigo: "x".into(),
                    mensagem: "Preencha.".into(),
                })
                .collect(),
            ..Default::default()
        };
        let caixas = ["nome", "campos.*", "enderecos.*.cep"];
        let geral = |campos: &[&str]| com(campos).sem_caixa(&caixas).map(|e| e.mensagem);
        assert_eq!(geral(&[]).as_deref(), Some("Confira os campos."));
        assert_eq!(geral(&["nome", "campos.time", "enderecos.2.cep"]), None);
        assert_eq!(
            geral(&["nome", "origem"]).as_deref(),
            Some("Origem: Preencha.")
        );
        assert_eq!(geral(&["enderecos.2.cidade"]).as_deref(), Some("Preencha."));
        assert_eq!(geral(&["nome.x"]).as_deref(), Some("Preencha."));
        // o campo customizado so' tem caixa se a tela o desenhou
        let extra = |chave: &str, oculto| super::ValorCampo {
            chave: chave.into(),
            oculto,
            ..super::ValorCampo::default()
        };
        let extras = [extra("time", false), extra("renda", true)];
        let geral_com = |campo: &str| {
            let e = com(&[campo]).sem_caixa_com(&["nome"], &extras);
            e.map(|e| e.mensagem)
        };
        assert_eq!(geral_com("campos.time"), None);
        for c in ["renda", "novo"] {
            let m = geral_com(&format!("campos.{c}")).unwrap();
            assert!(m.contains(c) && m.contains("Preencha."), "{m}");
        }
        assert_eq!(geral(&["campos"]).as_deref(), Some("Preencha."));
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
