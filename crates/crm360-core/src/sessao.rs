// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Entrada, sessao e bloqueio por tentativas.
//!
//! * O token tem 256 bits do gerador do sistema; o banco guarda so' o SHA-256 dele.
//! * A sessao vence por ociosidade ([`OCIOSIDADE_MAXIMA`]) e por tempo total ([`DURACAO_MAXIMA`]), conferidos no
//!   servidor a cada pedido.
//! * Senha errada, login inexistente, usuario inativo e usuario bloqueado dao o MESMO erro
//!   (`sessao.credenciais`), e o login inexistente gasta o mesmo tempo de um hash de verdade: a resposta nao diz
//!   quais logins existem.
//! * O bloqueio e' da conta: a 5a tentativa errada seguida bloqueia por 1 minuto, e cada erro depois dele dobra o
//!   tempo, ate' 30 minutos. A tentativa e' contada ANTES de conferir a senha, e a contagem e o bloqueio entram na
//!   mesma transacao de escrita: pedidos em paralelo nao passam do limite. Acertar zera a contagem. Falha de banco
//!   no meio = nao entra.
//! * A trilha guarda o motivo da recusa, nunca o login digitado que nao existe (pode ser um CPF ou a senha no campo
//!   errado). Login inexistente e conta bloqueada entram uma vez por [`FALHA_REPETIDA`] e por conta.

use crm360_tipos::acesso::{Entrar, Eu, Perfil, Permissao};
use serde_json::json;
use time::{Duration, OffsetDateTime};

use crate::anotacao::tentar;
use crate::banco::Banco;
use crate::erro::{Erro, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::pessoa::Visao;
use crate::{acaso, senha, tempo};

/// Sem uso por este tempo, a sessao vence.
pub const OCIOSIDADE_MAXIMA: Duration = Duration::minutes(60);
/// Com uso ou sem, a sessao vence depois deste tempo.
pub const DURACAO_MAXIMA: Duration = Duration::hours(12);
/// Tentativas erradas seguidas antes do bloqueio.
pub const TENTATIVAS: i64 = 5;
/// Teto do bloqueio.
pub const BLOQUEIO_MAXIMO: Duration = Duration::minutes(30);
/// Sessoes abertas por usuario; a mais antiga sai quando passa disto.
pub const SESSOES_POR_USUARIO: i64 = 10;
/// O uso da sessao e' regravado no maximo uma vez por este intervalo.
const REGRAVAR_USO: Duration = Duration::seconds(60);
/// A mesma recusa sem senha conferida (login inexistente; conta bloqueada) entra na trilha uma vez por este
/// intervalo e por conta.
pub const FALHA_REPETIDA: Duration = Duration::minutes(10);

/// Tipos de evento de acesso.
pub mod tipo {
    use crate::mensagens::Codigo;
    /// Entrou.
    pub const ENTRADA: Codigo = "sessao.entrada";
    /// Tentativa recusada; `dados.motivo`.
    pub const FALHA: Codigo = "sessao.falha";
    /// Saiu.
    pub const SAIDA: Codigo = "sessao.saida";
}

/// O resultado de entrar: o token (so' o cliente fica com ele) e quem entrou.
#[derive(Debug, Clone)]
pub struct Entrada {
    /// O token da sessao.
    pub token: String,
    /// Quem entrou.
    pub eu: Eu,
}

/// Uma sessao valida.
#[derive(Debug, Clone)]
pub struct Sessao {
    /// Quem esta logado.
    pub eu: Eu,
    pub(crate) token_hash: String,
}

impl Sessao {
    /// Com senha provisoria, so' se troca a senha: nada mais passa. Para a rota que nao exige uma permissao so'.
    pub fn exigir_senha_propria(&self) -> Resultado<()> {
        if self.eu.trocar_senha {
            return Err(Erro::NaoAutenticado("sessao.senha_provisoria"));
        }
        Ok(())
    }

    /// Passa se o perfil tem a permissao; com senha provisoria, nada passa.
    pub fn exigir(&self, p: Permissao) -> Resultado<()> {
        self.exigir_senha_propria()?;
        if self.eu.perfil.pode(p) {
            Ok(())
        } else {
            Err(Erro::SemPermissao)
        }
    }

    /// O autor das mudancas feitas nesta sessao.
    pub fn autor(&self) -> Autor {
        Autor::usuario(self.eu.id)
    }

    /// Ate' onde esta sessao mexe nas tarefas.
    pub fn alcance(&self) -> crate::tarefa::Alcance {
        crate::tarefa::Alcance::usuario(self.eu.id, self.eu.perfil.pode(Permissao::TarefaDeTodos))
    }

    /// Quem roda e configura os segmentos.
    pub fn quem(&self) -> crate::segmento::Quem {
        crate::segmento::Quem {
            usuario_id: Some(self.eu.id),
            visao: self.visao(),
            de_todos: self.eu.perfil.pode(Permissao::SegmentoDeTodos),
        }
    }

    /// O que esta sessao ve de dado pessoal.
    pub fn visao(&self) -> Visao {
        Visao {
            ver_pii: self.eu.perfil.pode(Permissao::DadoPessoalVer),
        }
    }
}

#[derive(sqlx::FromRow)]
struct LinhaUsuario {
    id: i64,
    login: String,
    nome: String,
    perfil: String,
    senha_hash: String,
    trocar_senha: i64,
    ativo: i64,
}

impl LinhaUsuario {
    fn eu(&self, fuso: time::UtcOffset) -> Eu {
        Eu {
            fuso_minutos: fuso.whole_minutes() as i32,
            id: self.id,
            login: self.login.clone(),
            nome: self.nome.clone(),
            perfil: Perfil::do_codigo(&self.perfil).unwrap_or(Perfil::Consulta),
            trocar_senha: self.trocar_senha == 1,
        }
    }
}

const CREDENCIAIS: Erro = Erro::NaoAutenticado("sessao.credenciais");

/// Confere login e senha e abre a sessao.
pub async fn entrar(b: &Banco, pedido: &Entrar, agora: OffsetDateTime) -> Resultado<Entrada> {
    let agora = agora.replace_nanosecond(0).unwrap_or(agora);
    let em = tempo::texto(agora);
    let login = pedido.login.trim();
    let u: Option<LinhaUsuario> = sqlx::query_as(
        "SELECT id, login, nome, perfil, senha_hash, trocar_senha, ativo FROM usuario WHERE login = ?",
    )
    .bind(login)
    .fetch_optional(b.pool())
    .await?;
    let Some(u) = u else {
        senha::conferir_em_vao(&pedido.senha);
        // o que foi digitado (um CPF, a senha no campo errado) nao vai para a trilha, que nao se apaga
        falha_sem_repetir(b, None, agora, "login_inexistente").await?;
        return Err(CREDENCIAIS);
    };

    // conta a tentativa antes de conferir; ja' bloqueia na que atinge o limite
    let fim_do_bloqueio = |falhas: i64| -> String {
        let passos = (falhas - TENTATIVAS).clamp(0, 10) as u32;
        let minutos = Duration::minutes(1i64 << passos).min(BLOQUEIO_MAXIMO);
        tempo::texto(agora + minutos)
    };
    // contagem e bloqueio na MESMA transacao de escrita: entre os dois, outro pedido nao conta nem confere
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let falhas: Option<i64> = sqlx::query_scalar(
        "UPDATE usuario SET falhas = falhas + 1 WHERE id = ? AND (bloqueado_ate IS NULL OR bloqueado_ate <= ?)
         RETURNING falhas",
    )
    .bind(u.id)
    .bind(&em)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(n) = falhas.filter(|n| *n >= TENTATIVAS) {
        sqlx::query("UPDATE usuario SET bloqueado_ate = ? WHERE id = ?")
            .bind(fim_do_bloqueio(n))
            .bind(u.id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if falhas.is_none() {
        senha::conferir_em_vao(&pedido.senha);
        falha_sem_repetir(b, Some(u.id), agora, "bloqueado").await?;
        return Err(CREDENCIAIS);
    }

    let certa = senha::confere(&pedido.senha, &u.senha_hash);
    if !certa || u.ativo != 1 {
        let motivo = if certa { "inativo" } else { "senha" };
        falha(b, Some(u.id), &em, json!({ "motivo": motivo })).await?;
        return Err(CREDENCIAIS);
    }

    let token = acaso::token()?;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("UPDATE usuario SET falhas = 0, bloqueado_ate = NULL WHERE id = ?")
        .bind(u.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO sessao (token_hash, usuario_id, criada_em, usada_em, expira_em) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(acaso::hash_do_token(&token))
    .bind(u.id)
    .bind(&em)
    .bind(&em)
    .bind(tempo::texto(agora + DURACAO_MAXIMA))
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "DELETE FROM sessao WHERE usuario_id = ?1 AND token_hash NOT IN
           (SELECT token_hash FROM sessao WHERE usuario_id = ?1 ORDER BY criada_em DESC, rowid DESC LIMIT ?2)",
    )
    .bind(u.id)
    .bind(SESSOES_POR_USUARIO)
    .execute(&mut *tx)
    .await?;
    let autor = Autor::usuario(u.id);
    evento::registrar(
        &mut tx,
        &autor,
        &em,
        alvo_usuario(tipo::ENTRADA, u.id, json!({})),
    )
    .await?;
    tx.commit().await?;
    Ok(Entrada {
        token,
        eu: u.eu(b.fuso()),
    })
}

pub(crate) fn alvo_usuario(
    t: crate::mensagens::Codigo,
    id: i64,
    dados: serde_json::Value,
) -> Novo<'static> {
    Novo {
        tipo: t,
        pessoa_id: None,
        alvo: "usuario",
        alvo_id: Some(id),
        dados,
    }
}

async fn falha(
    b: &Banco,
    usuario: Option<i64>,
    em: &str,
    dados: serde_json::Value,
) -> Resultado<()> {
    let mut c = b.pool().acquire().await?;
    let novo = Novo {
        tipo: tipo::FALHA,
        pessoa_id: None,
        alvo: "usuario",
        alvo_id: usuario,
        dados,
    };
    evento::registrar(&mut c, &Autor::sistema(), em, novo).await?;
    Ok(())
}

/// A recusa entra na trilha se a mesma (motivo e conta) nao entrou nos ultimos [`FALHA_REPETIDA`]: sem sessao, quem
/// martela o login nao enche a trilha. Conferir e gravar na mesma transacao de escrita: em paralelo entra 1.
async fn falha_sem_repetir(
    b: &Banco,
    usuario: Option<i64>,
    agora: OffsetDateTime,
    motivo: &str,
) -> Resultado<()> {
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let ja: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM evento WHERE alvo = 'usuario' AND alvo_id IS ? AND tipo = ? AND em > ?
           AND json_extract(dados, '$.motivo') = ? LIMIT 1",
    )
    .bind(usuario)
    .bind(tipo::FALHA)
    .bind(tempo::texto(agora - FALHA_REPETIDA))
    .bind(motivo)
    .fetch_optional(&mut *tx)
    .await?;
    if ja.is_none() {
        let novo = Novo {
            tipo: tipo::FALHA,
            pessoa_id: None,
            alvo: "usuario",
            alvo_id: usuario,
            dados: json!({ "motivo": motivo }),
        };
        evento::registrar(&mut tx, &Autor::sistema(), &tempo::texto(agora), novo).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// A sessao do token, se valida agora. Regrava o uso (no maximo uma vez por minuto) e apaga a vencida.
pub async fn validar(b: &Banco, token: &str, agora: OffsetDateTime) -> Resultado<Sessao> {
    conferir(b, token, agora, true).await
}

/// Como [`validar`], para o pedido que a tela faz sozinha: ele nao conta como uso. Contando, a aba esquecida aberta nunca
/// venceria por ociosidade.
pub async fn validar_sem_uso(b: &Banco, token: &str, agora: OffsetDateTime) -> Resultado<Sessao> {
    conferir(b, token, agora, false).await
}

async fn conferir(
    b: &Banco,
    token: &str,
    agora: OffsetDateTime,
    em_uso: bool,
) -> Resultado<Sessao> {
    let h = acaso::hash_do_token(token);
    let linha: Option<(String, String, i64)> =
        sqlx::query_as("SELECT usada_em, expira_em, usuario_id FROM sessao WHERE token_hash = ?")
            .bind(&h)
            .fetch_optional(b.pool())
            .await?;
    let Some((usada, expira, usuario_id)) = linha else {
        return Err(Erro::NaoAutenticado("sessao.expirada"));
    };
    let usada =
        tempo::ler(&usada).ok_or_else(|| Erro::Interno("sessao com data ilegivel".into()))?;
    let expira =
        tempo::ler(&expira).ok_or_else(|| Erro::Interno("sessao com data ilegivel".into()))?;
    if agora >= expira || agora - usada > OCIOSIDADE_MAXIMA {
        apagar_por_tras(b, &h).await;
        return Err(Erro::NaoAutenticado("sessao.expirada"));
    }
    let u: Option<LinhaUsuario> = sqlx::query_as(
        "SELECT id, login, nome, perfil, senha_hash, trocar_senha, ativo FROM usuario WHERE id = ?",
    )
    .bind(usuario_id)
    .fetch_optional(b.pool())
    .await?;
    let Some(u) = u.filter(|u| u.ativo == 1) else {
        apagar_por_tras(b, &h).await;
        return Err(Erro::NaoAutenticado("sessao.expirada"));
    };
    if em_uso && agora - usada >= REGRAVAR_USO {
        let (c, h) = (b.clone(), h.clone());
        tentar(b, "uso da sessao", async move {
            // a tentativa atrasada nao volta a hora de um uso mais novo
            sqlx::query("UPDATE sessao SET usada_em = max(usada_em, ?) WHERE token_hash = ?")
                .bind(tempo::texto(agora))
                .bind(&h)
                .execute(c.pool())
                .await?;
            Ok(())
        })
        .await;
    }
    Ok(Sessao {
        eu: u.eu(b.fuso()),
        token_hash: h,
    })
}

/// Apaga a sessao que nao vale mais. Ela ja' foi recusada: se nao der agora, a limpeza das vencidas tira.
async fn apagar_por_tras(b: &Banco, token_hash: &str) {
    let (c, h) = (b.clone(), token_hash.to_string());
    tentar(b, "sessao vencida", async move { apagar(&c, &h).await }).await;
}

async fn apagar(b: &Banco, token_hash: &str) -> Resultado<()> {
    sqlx::query("DELETE FROM sessao WHERE token_hash = ?")
        .bind(token_hash)
        .execute(b.pool())
        .await?;
    Ok(())
}

/// Encerra a sessao do token (sair). Token desconhecido nao e' erro.
pub async fn sair(b: &Banco, token: &str) -> Resultado<()> {
    let h = acaso::hash_do_token(token);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let usuario_da_sessao: Option<i64> =
        sqlx::query_scalar("DELETE FROM sessao WHERE token_hash = ? RETURNING usuario_id")
            .bind(&h)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(id) = usuario_da_sessao {
        let em = tempo::agora_texto();
        evento::registrar(
            &mut tx,
            &Autor::usuario(id),
            &em,
            alvo_usuario(tipo::SAIDA, id, json!({})),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Apaga as sessoes vencidas (rotina de limpeza). Devolve quantas.
pub async fn limpar_vencidas(b: &Banco, agora: OffsetDateTime) -> Resultado<u64> {
    Ok(
        sqlx::query("DELETE FROM sessao WHERE expira_em <= ? OR usada_em < ?")
            .bind(tempo::texto(agora))
            .bind(tempo::texto(agora - OCIOSIDADE_MAXIMA))
            .execute(b.pool())
            .await?
            .rows_affected(),
    )
}
