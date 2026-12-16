// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Usuarios: cadastro, perfil, senha e o primeiro administrador.
//!
//! Toda mudanca vai para a trilha (tabela `evento`, alvo `usuario`) na mesma transacao, sem senha nem hash.
//! Sempre sobra pelo menos um administrador ativo.

use crm360_tipos::acesso::{AlteraUsuario, NovoUsuario, Perfil, TrocaSenha, Usuario};
use crm360_tipos::pessoa::Responsavel;
use serde_json::json;

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, Autor};
use crate::sessao::{alvo_usuario as evento_de_usuario, Sessao};
use crate::{senha, tempo, texto};

/// Tipos de evento de usuario.
pub mod tipo {
    use crate::mensagens::Codigo;
    /// Criado.
    pub const CRIADO: Codigo = "usuario.criado";
    /// Alterado; `dados.campos`.
    pub const ALTERADO: Codigo = "usuario.alterado";
    /// Trocou a propria senha.
    pub const SENHA_TROCADA: Codigo = "usuario.senha_trocada";
    /// Senha redefinida pela administracao ou pela console.
    pub const SENHA_REDEFINIDA: Codigo = "usuario.senha_redefinida";
    /// Desbloqueado pela administracao.
    pub const DESBLOQUEADO: Codigo = "usuario.desbloqueado";
}

const LOGIN_MAXIMO: usize = 40;

/// O login como fica gravado: minusculo e sem espaco nas pontas; `None` se tiver caractere fora de
/// `a-z 0-9 . _ - @` ou tamanho fora de 2 a 40.
pub fn login_normalizado(login: &str) -> Option<String> {
    let l = login.trim().to_lowercase();
    let n = l.chars().count();
    let ok = (2..=LOGIN_MAXIMO).contains(&n)
        && l.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-@".contains(c));
    ok.then_some(l)
}

#[cfg(test)]
mod testes {
    use super::Linha;

    fn com_bloqueio(ate: &str) -> Linha {
        Linha {
            id: 1,
            login: "ana".into(),
            nome: "Ana".into(),
            perfil: "vendedor".into(),
            ativo: 1,
            trocar_senha: 0,
            bloqueado_ate: Some(ate.into()),
            email: None,
            rev: 1,
        }
    }

    #[test]
    fn o_bloqueio_que_termina_agora_ja_nao_vale() {
        // a mesma fronteira do login (`bloqueado_ate <= agora` entra): no instante exato a conta ja' esta' livre
        let agora = "2026-12-16T12:00:00Z";
        assert_eq!(com_bloqueio(agora).usuario(agora).bloqueado_ate, None);
        assert_eq!(
            com_bloqueio("2026-12-16T12:00:01Z")
                .usuario(agora)
                .bloqueado_ate
                .as_deref(),
            Some("2026-12-16T12:00:01Z")
        );
        assert_eq!(
            com_bloqueio("2026-12-16T11:59:59Z")
                .usuario(agora)
                .bloqueado_ate,
            None
        );
    }
}

#[derive(sqlx::FromRow)]
struct Linha {
    id: i64,
    login: String,
    nome: String,
    perfil: String,
    ativo: i64,
    trocar_senha: i64,
    bloqueado_ate: Option<String>,
    email: Option<String>,
    rev: i64,
}

impl Linha {
    fn usuario(self, agora: &str) -> Usuario {
        Usuario {
            id: self.id,
            login: self.login,
            nome: self.nome,
            perfil: Perfil::do_codigo(&self.perfil).unwrap_or(Perfil::Consulta),
            ativo: self.ativo == 1,
            trocar_senha: self.trocar_senha == 1,
            bloqueado_ate: self.bloqueado_ate.filter(|a| a.as_str() > agora),
            email: self.email,
            rev: self.rev,
        }
    }
}

const COLUNAS: &str = "id, login, nome, perfil, ativo, trocar_senha, bloqueado_ate, email, rev";

/// Um usuario.
pub async fn por_id(b: &Banco, id: i64) -> Resultado<Usuario> {
    let sql = format!("SELECT {COLUNAS} FROM usuario WHERE id = ?");
    let l: Option<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(b.pool())
        .await?;
    Ok(l.ok_or(Erro::NaoEncontrado)?.usuario(&tempo::agora_texto()))
}

/// Todos, por nome.
pub async fn listar(b: &Banco) -> Resultado<Vec<Usuario>> {
    let agora = tempo::agora_texto();
    let sql = format!("SELECT {COLUNAS} FROM usuario ORDER BY nome, id");
    let l: Vec<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(b.pool())
        .await?;
    Ok(l.into_iter().map(|x| x.usuario(&agora)).collect())
}

/// Os usuarios ativos que podem ser responsaveis por uma pessoa, por nome (so' id e nome: quem escolhe o
/// responsavel nao precisa ver login nem perfil).
pub async fn responsaveis(b: &Banco) -> Resultado<Vec<Responsavel>> {
    let l: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, nome FROM usuario WHERE ativo = 1 ORDER BY nome, id")
            .fetch_all(b.pool())
            .await?;
    Ok(l.into_iter()
        .map(|(id, nome)| Responsavel { id, nome })
        .collect())
}

fn nome_valido(nome: &str, problemas: &mut Vec<Problema>) -> String {
    let n = texto::espacos_simples(nome);
    if n.is_empty() {
        problemas.push(Problema::novo("nome", "geral.obrigatorio"));
    } else if n.chars().count() > 120 {
        problemas.push(Problema::novo("nome", "geral.muito_longo"));
    }
    n
}

/// O e-mail como fica gravado: vazio = nenhum; senao, o e-mail normalizado (minuscula) ou um problema no campo.
fn email_valido(b: &Banco, texto: &str, problemas: &mut Vec<Problema>) -> Option<String> {
    if texto.trim().is_empty() {
        return None;
    }
    let e = b.pais().email_chave(texto);
    if e.is_none() {
        problemas.push(Problema::novo("email", "usuario.email_invalido"));
    }
    e
}

/// Outro usuario (que nao `fora_id`) ja' tem o e-mail.
async fn email_de_outro(
    c: &mut sqlx::SqliteConnection,
    email: &str,
    fora_id: i64,
) -> Resultado<bool> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM usuario WHERE email = ? COLLATE NOCASE AND id <> ?",
    )
    .bind(email)
    .bind(fora_id)
    .fetch_one(c)
    .await?;
    Ok(n > 0)
}

/// Cria o usuario com senha provisoria (troca no primeiro acesso). Devolve o id.
pub async fn criar(b: &Banco, novo: NovoUsuario, autor: &Autor) -> Resultado<i64> {
    let mut problemas = Vec::new();
    let login = login_normalizado(&novo.login);
    if login.is_none() {
        problemas.push(Problema::novo("login", "usuario.login_invalido"));
    }
    let nome = nome_valido(&novo.nome, &mut problemas);
    if let Err(c) = senha::politica(login.as_deref().unwrap_or(""), &novo.senha) {
        problemas.push(Problema::novo("senha", c));
    }
    let email = email_valido(b, &novo.email, &mut problemas);
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let login = login.unwrap_or_default();
    let hash = senha::hash(&novo.senha)?;
    inserir(
        b,
        &login,
        &nome,
        novo.perfil,
        email.as_deref(),
        &hash,
        autor,
    )
    .await
}

/// Cria o usuario com senha provisoria sorteada pelo sistema (a mesma regra da redefinicao). Devolve o id e a senha,
/// que volta UMA vez, para quem criou entregar ao usuario. `email` vazio = nenhum.
pub async fn criar_sorteando(
    b: &Banco,
    login: &str,
    nome: &str,
    perfil: Perfil,
    email: &str,
    autor: &Autor,
) -> Resultado<(i64, String)> {
    let mut problemas = Vec::new();
    let login = login_normalizado(login);
    if login.is_none() {
        problemas.push(Problema::novo("login", "usuario.login_invalido"));
    }
    let nome = nome_valido(nome, &mut problemas);
    let email = email_valido(b, email, &mut problemas);
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let login = login.unwrap_or_default();
    let nova = senha::sortear()?;
    let hash = senha::hash(&nova)?;
    let id = inserir(b, &login, &nome, perfil, email.as_deref(), &hash, autor).await?;
    Ok((id, nova))
}

async fn inserir(
    b: &Banco,
    login: &str,
    nome: &str,
    perfil: Perfil,
    email: Option<&str>,
    hash: &str,
    autor: &Autor,
) -> Resultado<i64> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let existe: Option<i64> = sqlx::query_scalar("SELECT id FROM usuario WHERE login = ?")
        .bind(login)
        .fetch_optional(&mut *tx)
        .await?;
    if existe.is_some() {
        return Err(Erro::campo("login", "usuario.login_repetido"));
    }
    if let Some(e) = email {
        if email_de_outro(&mut tx, e, 0).await? {
            return Err(Erro::campo("email", "usuario.email_repetido"));
        }
    }
    let id = sqlx::query(
        "INSERT INTO usuario (login, nome, perfil, senha_hash, trocar_senha, email, criado_em, atualizado_em)
         VALUES (?, ?, ?, ?, 1, ?, ?, ?)",
    )
    .bind(login)
    .bind(nome)
    .bind(perfil.codigo())
    .bind(hash)
    .bind(email)
    .bind(&em)
    .bind(&em)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    let dados = json!({ "login": login, "perfil": perfil.codigo() });
    evento::registrar(
        &mut tx,
        autor,
        &em,
        evento_de_usuario(tipo::CRIADO, id, dados),
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Altera nome, perfil e situacao. Desativar derruba as sessoes; o ultimo administrador ativo nao sai.
pub async fn alterar(b: &Banco, id: i64, alt: AlteraUsuario, autor: &Autor) -> Resultado<()> {
    let mut problemas = Vec::new();
    let nome = nome_valido(&alt.nome, &mut problemas);
    // ausente = mantem; vazio = apaga
    let email_pedido = alt
        .email
        .as_deref()
        .map(|e| email_valido(b, e, &mut problemas));
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual: Option<(String, String, i64, Option<String>, i64)> =
        sqlx::query_as("SELECT nome, perfil, ativo, email, rev FROM usuario WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let (nome_antes, perfil_antes, ativo_antes, email_antes, rev) =
        atual.ok_or(Erro::NaoEncontrado)?;
    if rev != alt.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let email = email_pedido.unwrap_or_else(|| email_antes.clone());
    if let Some(e) = &email {
        if email_de_outro(&mut tx, e, id).await? {
            return Err(Erro::campo("email", "usuario.email_repetido"));
        }
    }
    let era_admin = perfil_antes == Perfil::Administrador.codigo() && ativo_antes == 1;
    let segue_admin = alt.perfil == Perfil::Administrador && alt.ativo;
    if era_admin && !segue_admin {
        let outros: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM usuario WHERE perfil = 'administrador' AND ativo = 1 AND id <> ?",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if outros == 0 {
            return Err(Erro::campo("perfil", "usuario.ultimo_administrador"));
        }
    }
    let mut campos = Vec::new();
    if nome != nome_antes {
        campos.push("nome");
    }
    if alt.perfil.codigo() != perfil_antes {
        campos.push("perfil");
    }
    if i64::from(alt.ativo) != ativo_antes {
        campos.push("ativo");
    }
    // o e-mail entra na lista sem o valor: a trilha diz que mudou, nao para onde
    if email != email_antes {
        campos.push("email");
    }
    if campos.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE usuario SET nome = ?, perfil = ?, ativo = ?, email = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?",
    )
        .bind(&nome)
        .bind(alt.perfil.codigo())
        .bind(i64::from(alt.ativo))
        .bind(&email)
        .bind(&em)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if !alt.ativo || alt.perfil.codigo() != perfil_antes {
        // sessao aberta com o perfil antigo nao continua valendo
        sqlx::query("DELETE FROM sessao WHERE usuario_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let mut dados = json!({ "campos": campos });
    if campos.contains(&"perfil") {
        dados["perfil"] = json!({ "de": perfil_antes, "para": alt.perfil.codigo() });
    }
    evento::registrar(
        &mut tx,
        autor,
        &em,
        evento_de_usuario(tipo::ALTERADO, id, dados),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Troca a propria senha. Encerra as outras sessoes do usuario e mantem a desta.
pub async fn trocar_senha(b: &Banco, s: &Sessao, troca: &TrocaSenha) -> Resultado<()> {
    let hash_atual: String = sqlx::query_scalar("SELECT senha_hash FROM usuario WHERE id = ?")
        .bind(s.eu.id)
        .fetch_optional(b.pool())
        .await?
        .ok_or(Erro::NaoEncontrado)?;
    if !senha::confere(&troca.atual, &hash_atual) {
        return Err(Erro::campo("atual", "usuario.senha_atual_errada"));
    }
    if troca.nova == troca.atual {
        return Err(Erro::campo("nova", "usuario.senha_igual"));
    }
    if let Err(c) = senha::politica(&s.eu.login, &troca.nova) {
        return Err(Erro::campo("nova", c));
    }
    let hash = senha::hash(&troca.nova)?;
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    // so' grava se o hash ainda e' o conferido: outra troca ou a redefinicao do admin no meio fazem a atual nao valer
    let n = sqlx::query(
        "UPDATE usuario SET senha_hash = ?, trocar_senha = 0, rev = rev + 1, atualizado_em = ?
          WHERE id = ? AND senha_hash = ?",
    )
    .bind(&hash)
    .bind(&em)
    .bind(s.eu.id)
    .bind(&hash_atual)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(Erro::campo("atual", "usuario.senha_atual_errada"));
    }
    sqlx::query("DELETE FROM sessao WHERE usuario_id = ? AND token_hash <> ?")
        .bind(s.eu.id)
        .bind(&s.token_hash)
        .execute(&mut *tx)
        .await?;
    evento::registrar(
        &mut tx,
        &s.autor(),
        &em,
        evento_de_usuario(tipo::SENHA_TROCADA, s.eu.id, json!({})),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Sorteia uma senha provisoria para o usuario, derruba as sessoes dele e tira o bloqueio. A senha volta UMA vez,
/// para quem redefiniu entregar ao usuario.
pub async fn redefinir_senha(b: &Banco, id: i64, autor: &Autor) -> Resultado<String> {
    let nova = senha::sortear()?;
    let hash = senha::hash(&nova)?;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    gravar_redefinicao(&mut tx, id, autor, &hash).await?;
    tx.commit().await?;
    Ok(nova)
}

/// A redefinicao na transacao de quem chama: senha provisoria, sem bloqueio, sessoes derrubadas, trilha.
async fn gravar_redefinicao(
    c: &mut sqlx::SqliteConnection,
    id: i64,
    autor: &Autor,
    hash: &str,
) -> Resultado<()> {
    let em = tempo::agora_texto();
    let n = sqlx::query(
        "UPDATE usuario SET senha_hash = ?, trocar_senha = 1, falhas = 0, bloqueado_ate = NULL, rev = rev + 1,
                atualizado_em = ? WHERE id = ?",
    )
    .bind(hash)
    .bind(&em)
    .bind(id)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(Erro::NaoEncontrado);
    }
    sqlx::query("DELETE FROM sessao WHERE usuario_id = ?")
        .bind(id)
        .execute(&mut *c)
        .await?;
    evento::registrar(
        c,
        autor,
        &em,
        evento_de_usuario(tipo::SENHA_REDEFINIDA, id, json!({})),
    )
    .await?;
    Ok(())
}

/// Tira o bloqueio por tentativas.
pub async fn desbloquear(b: &Banco, id: i64, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let n = sqlx::query("UPDATE usuario SET falhas = 0, bloqueado_ate = NULL WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(Erro::NaoEncontrado);
    }
    evento::registrar(
        &mut tx,
        autor,
        &em,
        evento_de_usuario(tipo::DESBLOQUEADO, id, json!({})),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Ha' administrador ativo que ainda nao trocou a senha provisoria (o aviso da tela de entrar).
pub async fn admin_com_senha_provisoria(b: &Banco) -> Resultado<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM usuario WHERE perfil = 'administrador' AND ativo = 1 AND trocar_senha = 1)",
    )
    .fetch_one(b.pool())
    .await?)
}

/// No banco sem nenhum usuario, cria o administrador `admin` com senha sorteada e provisoria e a devolve (para
/// mostrar uma vez, na console). Com usuario ja' cadastrado, nao faz nada. Conferir e criar estao na mesma
/// transacao: duas partidas ao mesmo tempo nao criam dois.
pub async fn semear_administrador(b: &Banco) -> Resultado<Option<String>> {
    let nova = senha::sortear()?;
    let hash = senha::hash(&nova)?;
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM usuario")
        .fetch_one(&mut *tx)
        .await?;
    if total > 0 {
        return Ok(None);
    }
    let id = sqlx::query(
        "INSERT INTO usuario (login, nome, perfil, senha_hash, trocar_senha, criado_em, atualizado_em)
         VALUES ('admin', 'Administrador', 'administrador', ?, 1, ?, ?)",
    )
    .bind(&hash)
    .bind(&em)
    .bind(&em)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    let dados = json!({ "login": "admin", "perfil": "administrador" });
    evento::registrar(
        &mut tx,
        &Autor::sistema(),
        &em,
        evento_de_usuario(tipo::CRIADO, id, dados),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(nova))
}

/// Pela console do servidor (sem rota na API): senha provisoria nova para o login, ativo e desbloqueado.
pub async fn redefinir_pela_console(b: &Banco, login: &str) -> Resultado<String> {
    let nova = senha::sortear()?;
    let hash = senha::hash(&nova)?;
    // achar, reativar e redefinir na mesma transacao: nada fica pela metade
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let (id, ativo): (i64, i64) = sqlx::query_as("SELECT id, ativo FROM usuario WHERE login = ?")
        .bind(login.trim())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erro::NaoEncontrado)?;
    if ativo != 1 {
        sqlx::query("UPDATE usuario SET ativo = 1 WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        // a reativacao e' alteracao do usuario como a da tela: entra na trilha
        evento::registrar(
            &mut tx,
            &Autor::sistema(),
            &tempo::agora_texto(),
            evento_de_usuario(tipo::ALTERADO, id, json!({ "campos": ["ativo"] })),
        )
        .await?;
    }
    gravar_redefinicao(&mut tx, id, &Autor::sistema(), &hash).await?;
    tx.commit().await?;
    Ok(nova)
}
