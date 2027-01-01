// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O banco (SQLite) e a configuracao que o nucleo inteiro usa: as regras do pais e o fuso da organizacao.

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sqlx::sqlite::{
    SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqlitePool, SqlitePoolOptions,
    SqliteSynchronous,
};
use sqlx::{AssertSqlSafe, ConnectOptions as _, Connection as _};
use time::UtcOffset;

use crate::anotacao::Fila;
use crate::cofre::{self, Chave, ErroCofre};
use crate::erro::{Erro, Resultado};
use crate::pais::{Brasil, RegrasDoPais};

/// As migracoes, embutidas no executavel.
static MIGRACOES: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// O banco aberto, com as migracoes aplicadas.
#[derive(Clone)]
pub struct Banco {
    pool: SqlitePool,
    pais: Arc<dyn RegrasDoPais>,
    /// Em segundos. Um so' para todas as copias deste banco: trocado na tela, vale na hora.
    fuso: Arc<AtomicI32>,
    /// Quantos bytes os anexos podem ocupar somados; 0 = sem limite.
    teto_de_anexos: i64,
    /// O arquivo e a chave, quando o banco e' um arquivo cifrado (o backup precisa dos dois para conferir a copia).
    arquivo: Option<Arc<(PathBuf, Chave)>>,
    /// A chave das impressoes da lista de supressao: derivada da chave do banco (o backup restaurado tem a mesma);
    /// sorteada no banco em memoria.
    chave_supressao: Arc<[u8; 32]>,
    /// As anotacoes (quem viu, uso da sessao) que esperam o banco desocupar.
    fila: Arc<Fila>,
}

impl std::fmt::Debug for Banco {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Banco")
            .field("fuso", &self.fuso())
            .finish_non_exhaustive()
    }
}

/// Quanto fechar o banco espera as anotacoes que faltam.
const ESPERA_PARA_FECHAR: Duration = Duration::from_secs(15);

/// O uso da chave derivada para a lista de supressao.
const ROTULO_SUPRESSAO: &str = "gaiacrm360 supressao v1";

/// O fuso padrao: horario de Brasilia, sem horario de verao desde 2019.
pub const FUSO_PADRAO: UtcOffset = match UtcOffset::from_hms(-3, 0, 0) {
    Ok(f) => f,
    Err(_) => UtcOffset::UTC,
};

/// Os segundos guardados vieram de um `UtcOffset`.
fn offset(segundos: i32) -> UtcOffset {
    // CALADO-OK: nao acontece, o numero saiu de um fuso que existe
    UtcOffset::from_whole_seconds(segundos).unwrap_or(FUSO_PADRAO)
}

impl Banco {
    /// Abre (ou cria) o arquivo cifrado com a chave do cofre e aplica as migracoes que faltam.
    ///
    /// Recusa o banco em claro (ele passa antes pela copia cifrada, [`Banco::cifrar_copia`]) e a chave que nao o
    /// abre. Depois de abrir, confere que o SQLite em uso cifra de verdade: um SQLite comum ignoraria a chave em
    /// silencio e gravaria tudo legivel.
    pub async fn abrir_cifrado(caminho: &Path, chave: &Chave) -> Result<Self, ErroCofre> {
        if cofre::esta_em_claro(caminho)? {
            return Err(ErroCofre::BancoEmClaro);
        }
        let opcoes = com_chave(SqliteConnectOptions::new().filename(caminho), chave)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal);
        // a chave e' crua (sem derivacao): reabrir conexao nao custa, mas nao ha por que reciclar
        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(comuns(opcoes))
            .await
            .map_err(chave_nao_abre)?;
        let cifra: Option<String> = sqlx::query_scalar("PRAGMA cipher_version")
            .fetch_optional(&pool)
            .await?;
        if cifra.unwrap_or_default().is_empty() {
            pool.close().await;
            return Err(ErroCofre::SemCifra);
        }
        if let Err(e) = conferir_inteiro(&pool).await {
            pool.close().await;
            return Err(e);
        }
        let mut banco = match Self::preparar(pool.clone()).await {
            Ok(b) => b,
            Err(e) => {
                pool.close().await;
                return Err(match e {
                    Erro::Danificado(d) => ErroCofre::Danificado(d),
                    Erro::SoLeitura => ErroCofre::SoLeitura,
                    e => ErroCofre::Banco(e.to_string()),
                });
            }
        };
        if cofre::esta_em_claro(caminho)? {
            banco.fechar().await;
            return Err(ErroCofre::SemCifra);
        }
        banco.arquivo = Some(Arc::new((caminho.to_path_buf(), chave.duplicar())));
        banco.chave_supressao = Arc::new(chave_da_lista(chave));
        // a lista de supressao do arquivo ao lado entra no banco e quem voltou com um backup de antes e' anonimizado
        // de novo, antes de qualquer pedido chegar
        if let Err(e) = crate::titular::sincronizar(&banco).await {
            banco.fechar().await;
            return Err(ErroCofre::Banco(e.to_string()));
        }
        // o livro de incidentes do arquivo ao lado volta inteiro (o registro e' de 5 anos, backup restaurado nao o
        // encurta)
        if let Err(e) = crate::incidente::sincronizar(&banco).await {
            banco.fechar().await;
            return Err(ErroCofre::Banco(e.to_string()));
        }
        Ok(banco)
    }

    /// Copia um banco EM CLARO para um arquivo novo cifrado com a chave, e confere a copia: as mesmas tabelas com o
    /// mesmo numero de linhas, e o arquivo novo ilegivel sem a chave. A origem so' e' lida; o destino nao pode
    /// existir e some se a conferencia falhar. Devolve `(tabela, linhas)` em ordem de nome.
    pub async fn cifrar_copia(
        origem: &Path,
        destino: &Path,
        chave: &Chave,
    ) -> Result<Vec<(String, i64)>, ErroCofre> {
        if destino.exists() {
            return Err(ErroCofre::DestinoExiste);
        }
        if !cofre::esta_em_claro(origem)? {
            return Err(ErroCofre::OrigemNaoEmClaro);
        }
        let r = copiar_cifrando(origem, destino, chave).await;
        if r.is_err() {
            for sufixo in ["", "-wal", "-shm", "-journal"] {
                let mut p = destino.as_os_str().to_owned();
                p.push(sufixo);
                let _ = std::fs::remove_file(PathBuf::from(p));
            }
        }
        r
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
        crate::consentimento::semear(&pool).await?;
        crate::busca::preencher_pool(&pool).await?;
        crate::pessoa::juntar_etiquetas_pool(&pool).await?;
        crate::mescla::completar_registros_pool(&pool).await?;
        crate::evento::preparar(&pool).await?;
        let fuso = crate::fuso::ao_abrir(&pool).await?;
        let mut chave_supressao = [0u8; 32];
        crate::acaso::encher(&mut chave_supressao)?;
        Ok(Self {
            pool,
            pais: Arc::new(Brasil),
            fuso: Arc::new(AtomicI32::new(fuso.whole_seconds())),
            teto_de_anexos: 0,
            arquivo: None,
            chave_supressao: Arc::new(chave_supressao),
            fila: Arc::default(),
        })
    }

    /// O arquivo do banco e a chave dele; `None` no banco em memoria.
    pub(crate) fn arquivo(&self) -> Option<(&Path, &Chave)> {
        self.arquivo.as_deref().map(|(p, c)| (p.as_path(), c))
    }

    /// A chave das impressoes da lista de supressao.
    pub(crate) fn chave_supressao(&self) -> &[u8; 32] {
        &self.chave_supressao
    }

    /// O mesmo banco com outro fuso (o que define "hoje" e "dias sem contato"), sem gravar.
    pub fn com_fuso(mut self, fuso: UtcOffset) -> Self {
        self.fuso = Arc::new(AtomicI32::new(fuso.whole_seconds()));
        self
    }

    /// Troca o fuso em todas as copias deste banco. Devolve o de antes.
    pub(crate) fn trocar_fuso(&self, fuso: UtcOffset) -> UtcOffset {
        offset(self.fuso.swap(fuso.whole_seconds(), Ordering::Relaxed))
    }

    /// Limita quanto os anexos podem ocupar somados (0 = sem limite): eles moram no banco, e cada backup leva todos.
    pub fn com_teto_de_anexos(mut self, bytes: i64) -> Self {
        self.teto_de_anexos = bytes;
        self
    }

    pub(crate) fn fila(&self) -> &Arc<Fila> {
        &self.fila
    }

    /// O limite dos anexos somados, em bytes; 0 = sem limite.
    pub(crate) fn teto_de_anexos(&self) -> i64 {
        self.teto_de_anexos
    }

    /// As regras do pais.
    pub fn pais(&self) -> &dyn RegrasDoPais {
        self.pais.as_ref()
    }

    /// O fuso da organizacao.
    pub fn fuso(&self) -> UtcOffset {
        offset(self.fuso.load(Ordering::Relaxed))
    }

    /// O pool, para os modulos do nucleo e para o teste que precisa provar uma regra do proprio banco.
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Fecha as conexoes.
    pub async fn fechar(&self) {
        let sobraram = self.fila.esvaziar(ESPERA_PARA_FECHAR).await;
        if sobraram > 0 {
            tracing::error!(sobraram, "o banco fechou com anotacoes por gravar");
        }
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

/// A chave que marca as linhas dos arquivos ao lado do banco (a lista de eliminacoes).
pub(crate) fn chave_da_lista(chave: &Chave) -> [u8; 32] {
    chave.derivar(ROTULO_SUPRESSAO)
}

/// O banco esta inteiro e e' de uma versao que este programa conhece? Le o arquivo todo (`quick_check`), antes de qualquer
/// gravacao: um banco danificado que subisse seguiria aceitando dado novo por cima do estrago.
async fn conferir_inteiro(pool: &SqlitePool) -> Result<(), ErroCofre> {
    let achados: Vec<String> = sqlx::query_scalar("PRAGMA quick_check(3)")
        .fetch_all(pool)
        .await
        .map_err(falha_de_leitura)?;
    if achados != ["ok"] {
        return Err(ErroCofre::Danificado(achados.join("; ")));
    }
    let programa = versao_do_programa();
    match versao_aplicada(&mut *pool.acquire().await?)
        .await
        .map_err(falha_de_leitura)?
    {
        Some(banco) if banco > programa => Err(ErroCofre::VersaoMaisNova { banco, programa }),
        _ => Ok(()),
    }
}

/// A ultima migracao aplicada no banco; `None` = banco novo.
pub(crate) async fn versao_aplicada(c: &mut SqliteConnection) -> Result<Option<i64>, sqlx::Error> {
    let tem: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sqlite_master WHERE name = '_sqlx_migrations'")
            .fetch_one(&mut *c)
            .await?;
    if tem == 0 {
        return Ok(None);
    }
    sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success = 1")
        .fetch_one(c)
        .await
}

fn comuns(o: SqliteConnectOptions) -> SqliteConnectOptions {
    o.foreign_keys(true).busy_timeout(Duration::from_secs(5))
}

/// A ultima versao do banco que este programa conhece (a migracao mais nova embutida).
pub(crate) fn versao_do_programa() -> i64 {
    MIGRACOES.iter().map(|m| m.version).max().unwrap_or(0)
}

/// A chave vai no `PRAGMA key`, que o sqlx roda primeiro. O registro de comandos fica desligado nesta conexao: o
/// sqlx registraria o PRAGMA com a chave em claro.
pub(crate) fn com_chave(o: SqliteConnectOptions, chave: &Chave) -> SqliteConnectOptions {
    o.pragma("key", chave.pragma()).disable_statement_logging()
}

/// Por que o banco, ja' aberto, nao se leu. So' 11 (CORRUPT) e 26 (NOTADB: a pagina nao decifra) sao estrago; uma falha
/// passageira do disco nao pode mandar ninguem restaurar um backup e perder o que entrou depois dele.
pub(crate) fn falha_de_leitura(e: sqlx::Error) -> ErroCofre {
    match crate::erro::codigo_do_sqlite(&e) {
        Some(8) => ErroCofre::SoLeitura,
        Some(11 | 26) => ErroCofre::Danificado(e.to_string()),
        _ => ErroCofre::Banco(e.to_string()),
    }
}

/// O que o SQLite responde ao abrir: 26 (NOTADB) = a chave nao decifra a primeira pagina; 11 (CORRUPT) = arquivo cortado;
/// 8 (READONLY) = o arquivo nao aceita gravacao.
pub(crate) fn chave_nao_abre(e: sqlx::Error) -> ErroCofre {
    match crate::erro::codigo_do_sqlite(&e) {
        Some(8) => ErroCofre::SoLeitura,
        Some(11) => ErroCofre::Danificado(e.to_string()),
        Some(26) => ErroCofre::ChaveNaoAbre,
        _ => ErroCofre::Banco(e.to_string()),
    }
}

pub(crate) fn aspas(nome: &str) -> String {
    format!("\"{}\"", nome.replace('"', "\"\""))
}

pub(crate) async fn contagens(c: &mut SqliteConnection) -> Result<Vec<(String, i64)>, ErroCofre> {
    let nomes: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    .fetch_all(&mut *c)
    .await?;
    let mut v = Vec::with_capacity(nomes.len());
    for n in nomes {
        let q = format!("SELECT count(*) FROM {}", aspas(&n));
        let linhas: i64 = sqlx::query_scalar(AssertSqlSafe(q))
            .fetch_one(&mut *c)
            .await?;
        v.push((n, linhas));
    }
    Ok(v)
}

async fn copiar_cifrando(
    origem: &Path,
    destino: &Path,
    chave: &Chave,
) -> Result<Vec<(String, i64)>, ErroCofre> {
    // o ATTACH herda as opcoes de abertura desta conexao: sem "criar se faltar" o arquivo novo nao nasce (a origem
    // existe: foi conferida acima)
    let mut c = SqliteConnectOptions::new()
        .filename(origem)
        .create_if_missing(true)
        .disable_statement_logging()
        .connect()
        .await?;
    let antes = contagens(&mut c).await?;
    let caminho = destino.to_string_lossy().to_string();
    // a chave crua no formato que o SQLCipher reconhece (`x'<hex>'`), passada como parametro
    let valor = chave.pragma();
    let valor = valor.trim_matches('"').to_string();
    sqlx::query("ATTACH DATABASE ? AS cifrado KEY ?")
        .bind(&caminho)
        .bind(&valor)
        .execute(&mut c)
        .await?;
    sqlx::query("SELECT sqlcipher_export('cifrado')")
        .execute(&mut c)
        .await?;
    sqlx::query("DETACH DATABASE cifrado")
        .execute(&mut c)
        .await?;
    c.close().await?;

    let mut d = com_chave(SqliteConnectOptions::new().filename(destino), chave)
        .connect()
        .await
        .map_err(chave_nao_abre)?;
    let depois = contagens(&mut d).await;
    d.close().await?;
    let depois = depois?;
    if depois != antes {
        return Err(ErroCofre::CopiaDiferente(format!(
            "origem {antes:?}, copia {depois:?}"
        )));
    }
    if cofre::esta_em_claro(destino)? {
        return Err(ErroCofre::SemCifra);
    }
    Ok(depois)
}

#[cfg(test)]
mod testes {
    use std::borrow::Cow;
    use std::error::Error;

    use super::*;

    #[derive(Debug)]
    struct Falha(&'static str);

    impl std::fmt::Display for Falha {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }

    impl Error for Falha {}

    impl sqlx::error::DatabaseError for Falha {
        fn message(&self) -> &str {
            self.0
        }
        fn code(&self) -> Option<Cow<'_, str>> {
            Some(self.0.into())
        }
        fn as_error(&self) -> &(dyn Error + Send + Sync + 'static) {
            self
        }
        fn as_error_mut(&mut self) -> &mut (dyn Error + Send + Sync + 'static) {
            self
        }
        fn into_error(self: Box<Self>) -> Box<dyn Error + Send + Sync + 'static> {
            self
        }
        fn kind(&self) -> sqlx::error::ErrorKind {
            sqlx::error::ErrorKind::Other
        }
    }

    /// 266 = IOERR_READ, 14 = CANTOPEN, 7 = NOMEM, 5 = BUSY, 13 = FULL: passam. 11 e 26 (e os estendidos) sao estrago.
    #[test]
    fn so_o_banco_estragado_e_chamado_de_danificado() {
        let le = |c| falha_de_leitura(sqlx::Error::Database(Box::new(Falha(c))));
        for c in ["10", "266", "14", "7", "5", "13"] {
            assert!(matches!(le(c), ErroCofre::Banco(_)), "{c}");
        }
        for c in ["11", "267", "26"] {
            assert!(matches!(le(c), ErroCofre::Danificado(_)), "{c}");
        }
        assert!(matches!(le("8"), ErroCofre::SoLeitura));
    }
}
