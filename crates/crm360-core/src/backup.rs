// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Backup e restauracao do banco.
//!
//! * O backup e' um `VACUUM INTO` no banco vivo: uma leitura so', consistente, enquanto o sistema segue gravando. A
//!   copia sai cifrada com a mesma chave e o cofre vai junto (sem ele, ela nao abre em outra maquina). O segredo e a
//!   frase nunca vao.
//! * Toda copia e' CONFERIDA antes de valer: abre com a chave, `integrity_check`, `cipher_integrity_check`,
//!   `foreign_key_check` e a contagem por tabela. Copia que nao passa e' apagada.
//! * A rotacao guarda o mais novo de cada um dos ultimos N dias, N semanas e N meses, e nunca apaga o mais novo.
//! * Restaurar e' operacao com o sistema PARADO (a trava do servidor recusa): confere o backup e a versao do banco
//!   dele ANTES de tocar em qualquer coisa, guarda o banco de antes inteiro (com o cofre) e so' entao troca.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions as _, Connection as _};
use time::{OffsetDateTime, UtcOffset};

use crate::banco::{self, Banco};
use crate::cofre::{self, Chave, ErroCofre, Segredo};
use crate::erro::{Erro, Resultado};
use crate::evento::{self, Autor};
use crate::mensagens::Codigo;
use crate::tempo;

/// Tipos de evento do backup (o texto esta no catalogo, com o prefixo `evento.`).
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Backup feito; `dados` = arquivo, tamanho, tabelas, linhas.
    pub const FEITO: Codigo = "backup.feito";
    /// Banco restaurado de um backup; `dados` = arquivo, pasta do banco de antes.
    pub const RESTAURADO: Codigo = "backup.restaurado";
    /// Regra de rotacao mudada; `dados` = diarios, semanais, mensais.
    pub const POLITICA: Codigo = "backup.politica";
}

const PREFIXO: &str = "gaiacrm360_";
const SUFIXO: &str = ".db";

/// O que pode dar errado no backup e na restauracao.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ErroBackup {
    /// O banco nao e' um arquivo (banco em memoria).
    #[error("banco sem arquivo")]
    SemArquivo,
    /// A copia nao passou na conferencia.
    #[error("copia invalida: {0}")]
    Invalido(String),
    /// O backup nao tem o cofre ao lado.
    #[error("backup sem cofre")]
    SemCofre,
    /// O backup e' de uma versao do sistema mais nova que esta.
    #[error("backup da versao {backup}, este programa vai ate' a {programa}")]
    VersaoMaisNova {
        /// A versao do banco do backup.
        backup: i64,
        /// A ultima versao que este programa conhece.
        programa: i64,
    },
    /// O banco esta em uso (servidor no ar).
    #[error("banco em uso")]
    EmUso,
    /// Regra de rotacao fora da faixa.
    #[error("politica invalida")]
    PoliticaInvalida,
    /// Outro backup esta sendo feito agora.
    #[error("backup em andamento")]
    EmAndamento,
    /// O cofre.
    #[error("cofre: {0}")]
    Cofre(#[from] ErroCofre),
    /// Disco.
    #[error("disco: {0}")]
    Disco(String),
}

impl ErroBackup {
    /// O codigo do catalogo de mensagens.
    pub fn codigo(&self) -> Codigo {
        match self {
            ErroBackup::SemArquivo => "backup.sem_arquivo",
            ErroBackup::Invalido(_) => "backup.invalido",
            ErroBackup::SemCofre => "backup.sem_cofre",
            ErroBackup::VersaoMaisNova { .. } => "backup.versao_mais_nova",
            ErroBackup::EmUso => "backup.em_uso",
            ErroBackup::PoliticaInvalida => "backup.politica_invalida",
            ErroBackup::EmAndamento => "backup.em_andamento",
            ErroBackup::Cofre(e) => e.codigo(),
            ErroBackup::Disco(_) => "backup.disco",
        }
    }
}

impl From<std::io::Error> for ErroBackup {
    fn from(e: std::io::Error) -> Self {
        ErroBackup::Disco(e.to_string())
    }
}

type R<T> = Result<T, ErroBackup>;

/// Uma copia feita e conferida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copia {
    /// O nome do arquivo (sem a pasta).
    pub nome: String,
    /// Bytes do arquivo.
    pub bytes: u64,
    /// Tabelas.
    pub tabelas: usize,
    /// Linhas somadas de todas as tabelas.
    pub linhas: i64,
    /// A versao do banco (a ultima migracao aplicada).
    pub versao: i64,
}

/// O resultado da conferencia de uma copia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Laudo {
    /// Tabelas.
    pub tabelas: usize,
    /// Linhas somadas.
    pub linhas: i64,
    /// A versao do banco.
    pub versao: i64,
}

/// Um backup na pasta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// O nome do arquivo.
    pub nome: String,
    /// Quando foi feito (do nome do arquivo).
    pub em: OffsetDateTime,
    /// Bytes.
    pub bytes: u64,
    /// O cofre esta ao lado.
    pub com_cofre: bool,
}

/// Quantos backups guardar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Politica {
    /// O mais novo de cada um dos ultimos N dias.
    pub diarios: u32,
    /// O mais novo de cada uma das ultimas N semanas.
    pub semanais: u32,
    /// O mais novo de cada um dos ultimos N meses.
    pub mensais: u32,
}

impl Default for Politica {
    fn default() -> Self {
        Self {
            diarios: 7,
            semanais: 4,
            mensais: 12,
        }
    }
}

impl Politica {
    /// Confere a faixa: dias ate' 90, semanas ate' 52, meses ate' 120, e pelo menos um dos tres.
    pub fn conferir(&self) -> R<()> {
        let ok = self.diarios <= 90
            && self.semanais <= 52
            && self.mensais <= 120
            && self.diarios + self.semanais + self.mensais > 0;
        if ok {
            Ok(())
        } else {
            Err(ErroBackup::PoliticaInvalida)
        }
    }
}

// ------------------------------------------------------------------ nome do arquivo

/// O nome do arquivo de um backup feito em `em`: `gaiacrm360_AAAAMMDD-HHMMSSZ.db` (UTC: ordena como texto).
pub fn nome_do_arquivo(em: OffsetDateTime) -> String {
    let u = em.to_offset(UtcOffset::UTC);
    format!(
        "{PREFIXO}{:04}{:02}{:02}-{:02}{:02}{:02}Z{SUFIXO}",
        u.year(),
        u8::from(u.month()),
        u.day(),
        u.hour(),
        u.minute(),
        u.second()
    )
}

/// O momento do nome e o numero da copia no segundo; `None` = nao e' um backup do sistema. Sem sufixo = 1, `-N` = N
/// (o `reservar` numera em ordem de criacao, de 2 em diante). Numero que nao cabe em `u64` o `reservar` nunca faz:
/// nao e' backup do sistema (nao entra na lista nem na rotacao, e nao passa a frente dos verdadeiros).
fn momento_e_numero(nome: &str) -> Option<(OffsetDateTime, u64)> {
    let meio = nome.strip_prefix(PREFIXO)?.strip_suffix(SUFIXO)?;
    let (data, resto) = (meio.get(..16)?, meio.get(16..)?);
    let numero = if resto.is_empty() {
        1
    } else {
        let n = resto.strip_prefix('-')?;
        if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        n.parse::<u64>().ok()?
    };
    let b = data.as_bytes();
    if b.len() != 16 || b[8] != b'-' || b[15] != b'Z' {
        return None;
    }
    let num = |de: usize, ate: usize| data.get(de..ate)?.parse::<u32>().ok();
    let mes = time::Month::try_from(u8::try_from(num(4, 6)?).ok()?).ok()?;
    let dia = time::Date::from_calendar_date(
        i32::try_from(num(0, 4)?).ok()?,
        mes,
        u8::try_from(num(6, 8)?).ok()?,
    )
    .ok()?;
    let hora = time::Time::from_hms(
        u8::try_from(num(9, 11)?).ok()?,
        u8::try_from(num(11, 13)?).ok()?,
        u8::try_from(num(13, 15)?).ok()?,
    )
    .ok()?;
    Some((dia.with_time(hora).assume_utc(), numero))
}

fn com_sufixo(p: &Path, sufixo: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(sufixo);
    PathBuf::from(s)
}

fn apagar_copia(arquivo: &Path) {
    for s in ["", "-wal", "-shm", "-journal", ".cofre"] {
        let _ = std::fs::remove_file(com_sufixo(arquivo, s));
    }
}

// ------------------------------------------------------------------ fazer e conferir

/// Reserva o nome da copia criando o arquivo vazio com `create_new`, que falha se outro processo ja' o criou: a
/// linha de comando e a rotina do servidor fazem backup do mesmo banco e, no mesmo segundo, escolhiam o mesmo nome
/// (os dois `VACUUM INTO` escreviam no mesmo arquivo, e o erro de um apagava a copia do outro). O `VACUUM INTO`
/// aceita arquivo existente e vazio: so' recusa tamanho > 0 (sqlcipher-src 4.21.0, `sqlcipher.c`, "output file
/// already exists"). Um `.cofre` solto com o nome tambem pula para o proximo.
fn reservar(pasta: &Path, agora: OffsetDateTime) -> R<(String, PathBuf)> {
    let base = nome_do_arquivo(agora);
    let mut nome = base.clone();
    let mut n = 2;
    loop {
        let destino = pasta.join(&nome);
        if !com_sufixo(&destino, ".cofre").exists() {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destino)
            {
                Ok(_) => return Ok((nome, destino)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        nome = format!("{}-{n}{SUFIXO}", base.trim_end_matches(SUFIXO));
        n += 1;
    }
}

/// Faz o backup do banco na pasta, confere, poe o cofre ao lado e anota na trilha. Devolve a copia; se a conferencia
/// falhar, a copia sai da pasta e o erro volta.
pub async fn fazer(banco: &Banco, pasta: &Path, agora: OffsetDateTime, autor: &Autor) -> R<Copia> {
    let (caminho, chave) = banco.arquivo().ok_or(ErroBackup::SemArquivo)?;
    std::fs::create_dir_all(pasta)?;
    let (nome, destino) = reservar(pasta, agora)?;
    // Daqui em diante o nome e' deste processo: se a copia falhar, apagar so' apaga o que ele mesmo reservou.
    let laudo = match copiar_e_conferir(banco, caminho, chave, &destino).await {
        Ok(l) => l,
        Err(e) => {
            apagar_copia(&destino);
            return Err(e);
        }
    };
    let copia = Copia {
        nome,
        bytes: std::fs::metadata(&destino)?.len(),
        tabelas: laudo.tabelas,
        linhas: laudo.linhas,
        versao: laudo.versao,
    };
    let mut c = banco.pool().acquire().await.map_err(disco)?;
    evento::registrar(
        &mut c,
        autor,
        &tempo::texto(agora),
        evento::Novo {
            tipo: tipo::FEITO,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: serde_json::json!({
                "arquivo": copia.nome,
                "bytes": copia.bytes,
                "tabelas": copia.tabelas,
                "linhas": copia.linhas,
            }),
        },
    )
    .await
    .map_err(|e| ErroBackup::Disco(e.to_string()))?;
    Ok(copia)
}

fn disco(e: sqlx::Error) -> ErroBackup {
    ErroBackup::Disco(e.to_string())
}

async fn copiar_e_conferir(
    banco: &Banco,
    caminho: &Path,
    chave: &Chave,
    destino: &Path,
) -> R<Laudo> {
    sqlx::query("VACUUM INTO ?")
        .bind(destino.to_string_lossy().to_string())
        .execute(banco.pool())
        .await
        .map_err(|e| ErroBackup::Invalido(e.to_string()))?;
    let cofre_do_banco = std::fs::read(cofre::caminho_do_cofre(caminho))?;
    let cofre_da_copia = cofre::caminho_do_cofre(destino);
    std::fs::write(&cofre_da_copia, &cofre_do_banco)?;
    if std::fs::read(&cofre_da_copia)? != cofre_do_banco {
        return Err(ErroBackup::Disco("o cofre copiado nao confere".into()));
    }
    conferir(destino, chave).await
}

/// Confere uma copia: abre com a chave, so' leitura, e roda as conferencias do SQLite e do SQLCipher.
pub async fn conferir(arquivo: &Path, chave: &Chave) -> R<Laudo> {
    let invalido = |e: sqlx::Error| ErroBackup::Invalido(e.to_string());
    if cofre::esta_em_claro(arquivo)? {
        return Err(ErroBackup::Invalido("a copia esta em claro".into()));
    }
    let mut c = banco::com_chave(SqliteConnectOptions::new().filename(arquivo), chave)
        .read_only(true)
        .connect()
        .await
        .map_err(invalido)?;
    let r = laudo(&mut c).await;
    let _ = c.close().await;
    r
}

async fn laudo(c: &mut sqlx::SqliteConnection) -> R<Laudo> {
    let invalido = |e: sqlx::Error| ErroBackup::Invalido(e.to_string());
    let integridade: Vec<String> = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_all(&mut *c)
        .await
        .map_err(invalido)?;
    if integridade != ["ok"] {
        return Err(ErroBackup::Invalido(integridade.join("; ")));
    }
    let cifra: Vec<String> = sqlx::query_scalar("PRAGMA cipher_integrity_check")
        .fetch_all(&mut *c)
        .await
        .map_err(invalido)?;
    if !cifra.is_empty() {
        return Err(ErroBackup::Invalido(cifra.join("; ")));
    }
    let chaves = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(&mut *c)
        .await
        .map_err(invalido)?;
    if !chaves.is_empty() {
        return Err(ErroBackup::Invalido(format!(
            "{} referencia(s) quebrada(s)",
            chaves.len()
        )));
    }
    let contagem = banco::contagens(&mut *c)
        .await
        .map_err(|e| ErroBackup::Invalido(e.to_string()))?;
    if contagem.is_empty() {
        return Err(ErroBackup::Invalido("sem tabelas".into()));
    }
    let versao: Option<i64> =
        sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(&mut *c)
            .await
            .map_err(invalido)?;
    Ok(Laudo {
        tabelas: contagem.len(),
        linhas: contagem.iter().map(|(_, n)| n).sum(),
        versao: versao.ok_or_else(|| ErroBackup::Invalido("sem versao do banco".into()))?,
    })
}

// ------------------------------------------------------------------ pasta, rotacao e espelho

/// Os backups da pasta, do mais novo ao mais velho. Pasta que nao existe = lista vazia.
pub fn listar(pasta: &Path) -> R<Vec<Item>> {
    let entradas = match std::fs::read_dir(pasta) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut v = Vec::new();
    for e in entradas {
        let e = e?;
        let nome = e.file_name().to_string_lossy().to_string();
        let Some((em, numero)) = momento_e_numero(&nome) else {
            continue;
        };
        if !e.file_type()?.is_file() {
            continue;
        }
        let item = Item {
            bytes: e.metadata()?.len(),
            com_cofre: com_sufixo(&e.path(), ".cofre").exists(),
            nome,
            em,
        };
        v.push((numero, item));
    }
    // no mesmo segundo, o numero maior e' a copia mais nova (`-10` depois de `-2`, que a ordem de texto inverte)
    v.sort_by(|(na, a), (nb, b)| b.em.cmp(&a.em).then_with(|| nb.cmp(na)));
    Ok(v.into_iter().map(|(_, i)| i).collect())
}

/// Tudo o que saiu nas 24 horas antes do backup mais novo fica, alem da regra: o backup pedido a tarde nao apaga o
/// automatico da manha (o erro feito entre os dois ainda tem volta).
pub const RECENTES: time::Duration = time::Duration::hours(24);

/// Apaga os backups que a politica nao guarda (com o cofre de cada um) e devolve os nomes apagados. Ficam o mais
/// novo, todos os das 24 horas antes dele ([`RECENTES`]) e o mais novo de cada dia, semana e mes da regra, contados
/// no fuso da organizacao.
pub fn expurgar(pasta: &Path, politica: &Politica, fuso: UtcOffset) -> R<Vec<String>> {
    let itens = listar(pasta)?;
    let mut fica: HashSet<String> = HashSet::new();
    if let Some(primeiro) = itens.first() {
        let referencia = primeiro.em;
        for i in itens.iter().filter(|i| referencia - i.em < RECENTES) {
            fica.insert(i.nome.clone());
        }
    }
    let mut guardar = |limite: u32, chave: &dyn Fn(&OffsetDateTime) -> (i32, u32)| {
        let mut vistos: HashSet<(i32, u32)> = HashSet::new();
        for i in &itens {
            let k = chave(&i.em.to_offset(fuso));
            if vistos.contains(&k) {
                continue;
            }
            if vistos.len() >= limite as usize {
                break;
            }
            vistos.insert(k);
            fica.insert(i.nome.clone());
        }
    };
    guardar(politica.diarios, &|d| (d.year(), u32::from(d.ordinal())));
    guardar(politica.semanais, &|d| {
        let (ano, semana, _) = d.to_iso_week_date();
        (ano, u32::from(semana))
    });
    guardar(politica.mensais, &|d| {
        (d.year(), u32::from(u8::from(d.month())))
    });
    let mut removidos = Vec::new();
    for i in itens.into_iter().filter(|i| !fica.contains(&i.nome)) {
        let arquivo = pasta.join(&i.nome);
        std::fs::remove_file(&arquivo)?;
        let _ = std::fs::remove_file(com_sufixo(&arquivo, ".cofre"));
        removidos.push(i.nome);
    }
    Ok(removidos)
}

/// Copia o backup e o cofre dele para outra pasta (outro disco, pasta de rede) e confere byte a byte.
pub fn espelhar(copia: &Path, pasta: &Path) -> R<()> {
    std::fs::create_dir_all(pasta)?;
    let nome = copia
        .file_name()
        .ok_or_else(|| ErroBackup::Disco("backup sem nome".into()))?;
    for (de, para) in [
        (copia.to_path_buf(), pasta.join(nome)),
        (
            cofre::caminho_do_cofre(copia),
            cofre::caminho_do_cofre(&pasta.join(nome)),
        ),
    ] {
        let tmp = com_sufixo(&para, ".tmp");
        std::fs::copy(&de, &tmp)?;
        if std::fs::read(&tmp)? != std::fs::read(&de)? {
            let _ = std::fs::remove_file(&tmp);
            return Err(ErroBackup::Disco("a copia do espelho nao confere".into()));
        }
        std::fs::rename(&tmp, &para)?;
    }
    Ok(())
}

// ------------------------------------------------------------------ regra de rotacao guardada

const CHAVE_POLITICA: &str = "backup.politica";

#[derive(serde::Serialize, serde::Deserialize)]
struct PoliticaGravada {
    diarios: u32,
    semanais: u32,
    mensais: u32,
}

/// A regra de rotacao em vigor (a padrao, se ninguem mudou).
pub async fn politica(banco: &Banco) -> Resultado<Politica> {
    let valor: Option<String> =
        sqlx::query_scalar("SELECT valor FROM configuracao WHERE chave = ?")
            .bind(CHAVE_POLITICA)
            .fetch_optional(banco.pool())
            .await?;
    Ok(
        match valor.and_then(|v| serde_json::from_str::<PoliticaGravada>(&v).ok()) {
            Some(g) => Politica {
                diarios: g.diarios,
                semanais: g.semanais,
                mensais: g.mensais,
            },
            None => Politica::default(),
        },
    )
}

/// Muda a regra de rotacao: confere a faixa, grava e anota na trilha, numa transacao.
pub async fn salvar_politica(banco: &Banco, p: &Politica, usuario_id: i64) -> Resultado<()> {
    if p.conferir().is_err() {
        return Err(Erro::campo("politica", "backup.politica_invalida"));
    }
    let agora = tempo::agora_texto();
    let valor = serde_json::to_string(&PoliticaGravada {
        diarios: p.diarios,
        semanais: p.semanais,
        mensais: p.mensais,
    })?;
    let mut tx = banco.pool().begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "INSERT INTO configuracao (chave, valor, atualizado_em, atualizado_por) VALUES (?, ?, ?, ?)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor, atualizado_em = excluded.atualizado_em,
             atualizado_por = excluded.atualizado_por",
    )
    .bind(CHAVE_POLITICA)
    .bind(&valor)
    .bind(&agora)
    .bind(usuario_id)
    .execute(&mut *tx)
    .await?;
    evento::registrar(
        &mut tx,
        &Autor::usuario(usuario_id),
        &agora,
        evento::Novo {
            tipo: tipo::POLITICA,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: serde_json::json!({"diarios": p.diarios, "semanais": p.semanais, "mensais": p.mensais}),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// ------------------------------------------------------------------ a rotina

/// Como foi a ultima rodada de backup (automatica ou pedida).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rodada {
    /// Quando.
    pub em: OffsetDateTime,
    /// A copia feita; `None` = o backup falhou.
    pub copia: Option<Copia>,
    /// Por que o backup falhou.
    pub erro: Option<Codigo>,
    /// O backup saiu, mas o espelho ou a rotacao falhou.
    pub aviso: Option<Codigo>,
    /// Backups apagados pela rotacao (na pasta e no espelho).
    pub removidos: usize,
}

/// A rotina de backup do servidor: a pasta, o espelho opcional e a ultima rodada. Uma rodada de cada vez.
#[derive(Debug)]
pub struct Agenda {
    pasta: PathBuf,
    espelho: Option<PathBuf>,
    ultima: std::sync::Mutex<Option<Rodada>>,
    correndo: std::sync::atomic::AtomicBool,
}

impl Agenda {
    /// A rotina com a pasta dos backups e, se houver, a pasta do espelho (outro disco).
    pub fn nova(pasta: PathBuf, espelho: Option<PathBuf>) -> Self {
        Self {
            pasta,
            espelho,
            ultima: std::sync::Mutex::new(None),
            correndo: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Tem espelho configurado.
    pub fn tem_espelho(&self) -> bool {
        self.espelho.is_some()
    }

    /// A ultima rodada desde que o servidor subiu.
    pub fn ultima(&self) -> Option<Rodada> {
        self.ultima.lock().map(|u| u.clone()).unwrap_or(None)
    }

    /// Os backups da pasta.
    pub fn listar(&self) -> R<Vec<Item>> {
        listar(&self.pasta)
    }

    /// O backup mais novo tem mais de `intervalo` (ou nao ha nenhum).
    pub fn vencida(&self, agora: OffsetDateTime, intervalo: time::Duration) -> bool {
        match self.listar() {
            Ok(l) => l.first().is_none_or(|i| agora - i.em >= intervalo),
            Err(_) => true,
        }
    }

    /// Uma rodada: backup conferido, espelho e rotacao das duas pastas. A falha do espelho ou da rotacao nao desfaz
    /// o backup: vira aviso.
    pub async fn rodar(&self, banco: &Banco, agora: OffsetDateTime, autor: &Autor) -> R<Rodada> {
        use std::sync::atomic::Ordering;
        if self.correndo.swap(true, Ordering::AcqRel) {
            return Err(ErroBackup::EmAndamento);
        }
        let r = self.rodar_uma(banco, agora, autor).await;
        let rodada = match &r {
            Ok(rodada) => rodada.clone(),
            Err(e) => Rodada {
                em: agora,
                copia: None,
                erro: Some(e.codigo()),
                aviso: None,
                removidos: 0,
            },
        };
        if let Ok(mut u) = self.ultima.lock() {
            *u = Some(rodada);
        }
        self.correndo.store(false, Ordering::Release);
        r
    }

    async fn rodar_uma(&self, banco: &Banco, agora: OffsetDateTime, autor: &Autor) -> R<Rodada> {
        let p = politica(banco)
            .await
            .map_err(|e| ErroBackup::Disco(e.to_string()))?;
        let copia = fazer(banco, &self.pasta, agora, autor).await?;
        let mut aviso = None;
        let mut removidos = 0;
        if let Some(espelho) = &self.espelho {
            match espelhar(&self.pasta.join(&copia.nome), espelho)
                .and_then(|()| expurgar(espelho, &p, banco.fuso()))
            {
                Ok(r) => removidos += r.len(),
                Err(_) => aviso = Some("backup.espelho_falhou"),
            }
        }
        match expurgar(&self.pasta, &p, banco.fuso()) {
            Ok(r) => removidos += r.len(),
            Err(_) => aviso = aviso.or(Some("backup.rotacao_falhou")),
        }
        Ok(Rodada {
            em: agora,
            copia: Some(copia),
            erro: None,
            aviso,
            removidos,
        })
    }
}

// ------------------------------------------------------------------ trava e restauracao

/// A trava do banco: o servidor a segura enquanto roda; a restauracao (e um segundo servidor no mesmo banco) e'
/// recusada enquanto ela existe. E' uma trava do sistema operacional sobre `<banco>.trava`: some sozinha se o
/// processo morrer.
#[derive(Debug)]
pub struct Trava {
    _arquivo: std::fs::File,
}

impl Trava {
    /// Toma a trava; `EmUso` se outro processo (ou outra trava deste) ja' a tem.
    pub fn tomar(banco: &Path) -> R<Self> {
        let f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(com_sufixo(banco, ".trava"))?;
        match f.try_lock() {
            Ok(()) => Ok(Self { _arquivo: f }),
            Err(std::fs::TryLockError::WouldBlock) => Err(ErroBackup::EmUso),
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
}

/// O que a restauracao fez.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restauracao {
    /// A pasta onde o banco de antes ficou guardado (com o cofre).
    pub guardado_em: PathBuf,
    /// A versao do banco restaurado (antes das migracoes que este programa aplica).
    pub versao: i64,
}

/// Restaura o banco a partir de um backup. O `segredo` e' o que abre o cofre DO BACKUP (o segredo de quando ele foi
/// feito). Recusa com o sistema no ar, sem cofre, com backup que nao passa na conferencia ou de versao mais nova, e
/// em nenhum desses casos toca no banco.
pub async fn restaurar(
    backup: &Path,
    banco: &Path,
    segredo: &Segredo,
    agora: OffsetDateTime,
) -> R<Restauracao> {
    let _trava = Trava::tomar(banco)?;
    if !cofre::caminho_do_cofre(backup).exists() {
        return Err(ErroBackup::SemCofre);
    }
    let chave = cofre::abrir(backup, segredo)?;
    let laudo = conferir(backup, &chave).await?;
    let programa = banco::versao_do_programa();
    if laudo.versao > programa {
        return Err(ErroBackup::VersaoMaisNova {
            backup: laudo.versao,
            programa,
        });
    }
    let pasta_do_banco = banco
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let nome = banco
        .file_name()
        .ok_or_else(|| ErroBackup::Disco("banco sem nome".into()))?;

    // a copia nova vem primeiro, ao lado: se faltar disco, nada do que existe mudou
    let novo = com_sufixo(banco, ".restaurando");
    let cofre_novo = com_sufixo(banco, ".restaurando.cofre");
    std::fs::copy(backup, &novo)?;
    std::fs::copy(cofre::caminho_do_cofre(backup), &cofre_novo)?;

    // guarda o de agora inteiro
    let carimbo = nome_do_arquivo(agora)
        .trim_start_matches(PREFIXO)
        .trim_end_matches(SUFIXO)
        .to_string();
    let mut guardado = pasta_do_banco.join(format!("antes_da_restauracao_{carimbo}"));
    let mut n = 2;
    while guardado.exists() {
        guardado = pasta_do_banco.join(format!("antes_da_restauracao_{carimbo}_{n}"));
        n += 1;
    }
    std::fs::create_dir_all(&guardado)?;
    let mut movidos = Vec::new();
    for sufixo in ["", "-wal", "-shm", ".cofre"] {
        let de = com_sufixo(banco, sufixo);
        if de.exists() {
            let mut alvo = nome.to_owned();
            alvo.push(sufixo);
            let para = guardado.join(alvo);
            if let Err(e) = std::fs::rename(&de, &para) {
                // devolve o que ja' saiu e desiste; o que nao voltou e' dito, com a pasta onde ficou
                let presos = devolver(&movidos);
                let _ = std::fs::remove_file(&novo);
                let _ = std::fs::remove_file(&cofre_novo);
                if presos.is_empty() {
                    return Err(e.into());
                }
                return Err(ErroBackup::Disco(format!(
                    "{e}; nao voltaram ao lugar {presos} arquivo(s), que ficaram em {}",
                    guardado.display(),
                    presos = presos.len()
                )));
            }
            movidos.push((de, para));
        }
    }
    std::fs::rename(&novo, banco)?;
    std::fs::rename(&cofre_novo, cofre::caminho_do_cofre(banco))?;

    // reabre: aplica as migracoes que o backup nao tinha e anota na trilha
    let b = Banco::abrir_cifrado(banco, &chave).await?;
    let mut c = b
        .pool()
        .acquire()
        .await
        .map_err(|e| ErroBackup::Disco(e.to_string()))?;
    let registro = crate::evento::registrar(
        &mut c,
        &crate::evento::Autor::sistema(),
        &crate::tempo::texto(agora),
        crate::evento::Novo {
            tipo: tipo::RESTAURADO,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: serde_json::json!({
                "arquivo": backup.file_name().map(|n| n.to_string_lossy().to_string()),
                "guardado": guardado.file_name().map(|n| n.to_string_lossy().to_string()),
                "versao": laudo.versao,
            }),
        },
    )
    .await;
    drop(c);
    b.fechar().await;
    registro.map_err(|e| ErroBackup::Disco(e.to_string()))?;
    Ok(Restauracao {
        guardado_em: guardado,
        versao: laudo.versao,
    })
}

/// Devolve cada arquivo guardado (`(origem, guardado)`) ao lugar de origem, do ultimo ao primeiro. Devolve os que
/// nao voltaram (o caminho onde ficaram).
fn devolver(movidos: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
    movidos
        .iter()
        .rev()
        .filter(|(origem, guardado)| std::fs::rename(guardado, origem).is_err())
        .map(|(_, guardado)| guardado.clone())
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn devolver_diz_o_que_nao_voltou() {
        let pasta = std::env::temp_dir().join(format!("crm360-devolver-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(pasta.join("guardado")).unwrap();
        let volta = (
            pasta.join("banco.db"),
            pasta.join("guardado").join("banco.db"),
        );
        std::fs::write(&volta.1, b"x").unwrap();
        // o guardado sumiu: este nao tem como voltar
        let sumiu = (
            pasta.join("banco.db-wal"),
            pasta.join("guardado").join("banco.db-wal"),
        );
        let presos = devolver(&[volta.clone(), sumiu.clone()]);
        assert_eq!(presos, [sumiu.1]);
        assert!(volta.0.exists() && !volta.1.exists());
        std::fs::remove_dir_all(&pasta).unwrap();
    }

    #[test]
    fn nome_ida_e_volta() {
        let em = datetime!(2026-11-27 15:04:05 UTC);
        let n = nome_do_arquivo(em);
        assert_eq!(n, "gaiacrm360_20261127-150405Z.db");
        assert_eq!(momento_e_numero(&n), Some((em, 1)));
        assert_eq!(
            momento_e_numero("gaiacrm360_20261127-150405Z-2.db"),
            Some((em, 2))
        );
        assert_eq!(
            momento_e_numero("gaiacrm360_20261127-150405Z-10.db"),
            Some((em, 10))
        );
        for ruim in [
            "gaiacrm360_20261127-150405Z-.db",
            "gaiacrm360_20261127-150405Z-999999999999999999999.db",
            "gaiacrm360_20261127-150405Zx.db",
            "gaiacrm360_20261327-150405Z.db",
            "gaiacrm360_lixo.db",
            "outro_20261127-150405Z.db",
            "gaiacrm360_20261127-150405Z.db.cofre",
        ] {
            assert_eq!(momento_e_numero(ruim), None, "{ruim}");
        }
    }
}
