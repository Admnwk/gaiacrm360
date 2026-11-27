// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O banco (SQLite) e a configuracao que o nucleo inteiro usa: as regras do pais e o fuso da organizacao.

use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteSynchronous,
};
use time::UtcOffset;

use crate::erro::Resultado;
use crate::pais::{Brasil, RegrasDoPais};

/// As migracoes, embutidas no executavel.
static MIGRACOES: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// O banco aberto, com as migracoes aplicadas.
#[derive(Clone)]
pub struct Banco {
    pool: SqlitePool,
    pais: Arc<dyn RegrasDoPais>,
    fuso: UtcOffset,
}

impl std::fmt::Debug for Banco {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Banco")
            .field("fuso", &self.fuso)
            .finish_non_exhaustive()
    }
}

/// O fuso padrao: horario de Brasilia, sem horario de verao desde 2019.
pub const FUSO_PADRAO: UtcOffset = match UtcOffset::from_hms(-3, 0, 0) {
    Ok(f) => f,
    Err(_) => UtcOffset::UTC,
};

impl Banco {
    /// Abre (ou cria) o arquivo e aplica as migracoes que faltam.
    pub async fn abrir(caminho: &Path) -> Resultado<Self> {
        let opcoes = SqliteConnectOptions::new()
            .filename(caminho)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal);
        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(comuns(opcoes))
            .await?;
        Self::preparar(pool).await
    }

    /// Banco novo so' em memoria (testes e demonstracao). Uma conexao so': cada conexao em memoria seria outro
    /// banco.
    pub async fn em_memoria() -> Resultado<Self> {
        let opcoes = SqliteConnectOptions::from_str("sqlite::memory:")?;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(comuns(opcoes))
            .await?;
        Self::preparar(pool).await
    }

    async fn preparar(pool: SqlitePool) -> Resultado<Self> {
        MIGRACOES.run(&pool).await?;
        crate::funil::semear(&pool).await?;
        Ok(Self {
            pool,
            pais: Arc::new(Brasil),
            fuso: FUSO_PADRAO,
        })
    }

    /// Troca o fuso da organizacao (o que define "hoje" e "dias sem contato").
    pub fn com_fuso(mut self, fuso: UtcOffset) -> Self {
        self.fuso = fuso;
        self
    }

    /// As regras do pais.
    pub fn pais(&self) -> &dyn RegrasDoPais {
        self.pais.as_ref()
    }

    /// O fuso da organizacao.
    pub fn fuso(&self) -> UtcOffset {
        self.fuso
    }

    /// O pool, para os modulos do nucleo e para o teste que precisa provar uma regra do proprio banco.
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Fecha as conexoes.
    pub async fn fechar(&self) {
        self.pool.close().await;
    }

    /// So' para teste: cria um usuario minimo e devolve o id.
    #[doc(hidden)]
    pub async fn criar_usuario_para_teste(&self, login: &str, ativo: bool) -> Resultado<i64> {
        let agora = crate::tempo::agora_texto();
        Ok(sqlx::query(
            "INSERT INTO usuario (login, nome, perfil, senha_hash, ativo, criado_em, atualizado_em)
             VALUES (?, ?, 'vendedor', '-', ?, ?, ?)",
        )
        .bind(login)
        .bind(login)
        .bind(i64::from(ativo))
        .bind(&agora)
        .bind(&agora)
        .execute(&self.pool)
        .await?
        .last_insert_rowid())
    }

    /// So' para teste: grava uma nota com a hora dada.
    #[doc(hidden)]
    pub async fn registrar_nota_em_para_teste(&self, pessoa_id: i64, em: &str) -> Resultado<()> {
        sqlx::query(
            "INSERT INTO evento (em, tipo, pessoa_id, dados) VALUES (?, 'pessoa.nota', ?, '{\"texto\":\"x\"}')",
        )
        .bind(em)
        .bind(pessoa_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

fn comuns(o: SqliteConnectOptions) -> SqliteConnectOptions {
    o.foreign_keys(true).busy_timeout(Duration::from_secs(5))
}
