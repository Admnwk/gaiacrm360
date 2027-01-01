// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tarefas, a tela "Hoje" e reprogramar em lote.
//!
//! Regras:
//! * o dia e a hora sao do fuso da organizacao; o dia e' obrigatorio e nao fica no passado ao criar, ao mudar o dia
//!   nem ao reprogramar (a tarefa que ja' atrasou se edita sem mudar o dia); a hora e' opcional;
//! * a pessoa vem do negocio; pessoa e negocio dados juntos tem de bater; ficha excluida esconde as tarefas dela;
//! * o responsavel e' um usuario ativo, conferido so' quando muda; sem permissao de [`Alcance::de_todos`], so' se
//!   cria tarefa para si e so' se mexe na tarefa de que se e' responsavel ou que se criou;
//! * toda mudanca leva a revisao que a tela carregou e confere de novo no UPDATE: concluir duas vezes e' conflito e
//!   grava um evento so';
//! * cada mudanca grava o seu evento na mesma transacao; a tarefa de conversa feita conta como contato com a pessoa
//!   (`tarefa.feita`), a interna nao (`tarefa.concluida`);
//! * "Hoje" e "atrasada" sao contados no fuso da organizacao, com o `agora` de quem chama.

use crm360_tipos::pessoa::Gravado;
use crm360_tipos::tarefa::{
    AlteraTarefa, Bloco, BuscaHoje, Concluir, Contagem, EstadoTarefa, Hoje, ItemLote, Lote,
    NegocioDoDia, NovaTarefa, PessoaDoDia, Reprogramar, Tarefa, TipoTarefa,
};
use serde_json::{json, Value};
use sqlx::sqlite::SqliteQueryResult;
use sqlx::{Row, SqliteConnection};
use time::{Date, Duration, OffsetDateTime, Time, UtcOffset};

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, tipo, Autor, Novo};
use crate::funil::dias_na_etapa;
use crate::mensagens::Codigo;
use crate::tempo::inicio_do_dia;
use crate::{tempo, texto};

/// Tamanhos maximos, em caracteres.
const TITULO_MAX: usize = 200;
const RESULTADO_MAX: usize = 1000;
/// Ate' quantos dias a frente se agenda (mais que isso e' data digitada errado).
const DIAS_A_FRENTE_MAX: i64 = 3650;
/// O bloco "proximos" da tela "Hoje".
const PROXIMOS_DIAS: i64 = 7;
/// Ate' quantos dias depois do cadastro o interessado e' "novo".
const INTERESSADO_NOVO_DIAS: i64 = 7;
/// Quantos itens cada bloco da tela "Hoje" traz (o total conta todos).
pub const ITENS_POR_BLOCO: usize = 50;
/// Quantas tarefas um lote reprograma de uma vez.
pub const LOTE_MAX: usize = 200;

// ------------------------------------------------------------------ quem pode

/// Quem mexe e ate' onde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Alcance {
    /// O autor das mudancas.
    pub autor: Autor,
    /// Pode dar tarefa a outro e mexer em qualquer tarefa.
    pub de_todos: bool,
}

impl Alcance {
    /// O proprio sistema: mexe em tudo, mas nao e' responsavel por nada.
    pub fn sistema() -> Self {
        Self {
            autor: Autor::sistema(),
            de_todos: true,
        }
    }

    /// Um usuario pela interface.
    pub fn usuario(id: i64, de_todos: bool) -> Self {
        Self {
            autor: Autor::usuario(id),
            de_todos,
        }
    }

    pub(crate) fn e_eu(&self, usuario: Option<i64>) -> bool {
        usuario.is_some() && usuario == self.autor.usuario_id
    }

    fn pode_mexer(&self, l: &Linha) -> bool {
        self.de_todos || self.e_eu(Some(l.responsavel_id)) || self.e_eu(l.criado_por)
    }
}

// ------------------------------------------------------------------ regras puras

/// A tarefa aberta do dia `dia` (e hora `hora`, se tiver) ja' atrasou em `hoje` as `agora` (hora local). Sem hora,
/// so' atrasa quando o dia passa; com hora, atrasa depois do minuto marcado (as 14:30 ainda e' a hora dela). As listas
/// e o menu usam a mesma regra em SQL (`ATRASADA`).
pub fn atrasada(dia: &str, hora: &str, hoje: Date, agora: Time) -> bool {
    let Some(d) = tempo::ler_data(dia) else {
        return false;
    };
    if d != hoje {
        return d < hoje;
    }
    ler_hora(hora).is_some_and(|h| (h.hour(), h.minute()) < (agora.hour(), agora.minute()))
}

/// A regra de [`atrasada`] em SQL, para a tarefa `t` aberta: `?2` = hoje (`AAAA-MM-DD`), `?3` = agora (`HH:MM`).
const ATRASADA: &str = "(t.dia < ?2 OR (t.dia = ?2 AND t.hora <> '' AND t.hora < ?3))";

/// `HH:MM` (aceita `H:MM`), de 00:00 a 23:59.
fn ler_hora(texto: &str) -> Option<Time> {
    let (h, m) = texto.split_once(':')?;
    let digitos = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digitos(h) || !digitos(m) || h.len() > 2 || m.len() != 2 {
        return None;
    }
    Time::from_hms(h.parse().ok()?, m.parse().ok()?, 0).ok()
}

fn hora_texto(t: Time) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

/// O dia conferido: valido, nao passado e nao absurdo. `gravado` = o dia que a tarefa ja' tem (manter o dia de uma
/// tarefa atrasada nao e' mudar para o passado).
pub(crate) fn conferir_dia(
    texto: &str,
    hoje: Date,
    gravado: Option<&str>,
    problemas: &mut Vec<Problema>,
) -> String {
    let t = texto.trim();
    match tempo::data_digitada(t) {
        None => {
            problemas.push(Problema::novo("dia", "tarefa.dia_invalido"));
            t.to_string()
        }
        Some(d) => {
            let normal = d.to_string();
            let mudou = gravado != Some(normal.as_str());
            if mudou && d < hoje {
                problemas.push(Problema::novo("dia", "tarefa.dia_passado"));
            } else if mudou && d > hoje + Duration::days(DIAS_A_FRENTE_MAX) {
                problemas.push(Problema::novo("dia", "tarefa.dia_invalido"));
            }
            normal
        }
    }
}

pub(crate) fn conferir_hora(texto: &str, problemas: &mut Vec<Problema>) -> String {
    let t = texto.trim();
    if t.is_empty() {
        return String::new();
    }
    match ler_hora(t) {
        Some(h) => hora_texto(h),
        None => {
            problemas.push(Problema::novo("hora", "tarefa.hora_invalida"));
            t.to_string()
        }
    }
}

pub(crate) fn conferir_titulo(texto_titulo: &str, problemas: &mut Vec<Problema>) -> String {
    let t = texto::espacos_simples(texto_titulo);
    if t.is_empty() {
        problemas.push(Problema::novo("titulo", "geral.obrigatorio"));
    } else if t.chars().count() > TITULO_MAX {
        problemas.push(Problema::novo("titulo", "geral.muito_longo"));
    }
    t
}

// ------------------------------------------------------------------ leitura

#[derive(sqlx::FromRow)]
struct Linha {
    id: i64,
    titulo: String,
    tipo: String,
    dia: String,
    hora: String,
    pessoa_id: Option<i64>,
    pessoa_nome: String,
    negocio_id: Option<i64>,
    negocio_titulo: String,
    responsavel_id: i64,
    responsavel_nome: String,
    estado: String,
    resultado: String,
    concluida_em: Option<String>,
    rev: i64,
    criado_em: String,
    criado_por: Option<i64>,
    exemplo: i64,
}

const SELECAO: &str = "SELECT t.id, t.titulo, t.tipo, t.dia, t.hora, t.pessoa_id, COALESCE(p.nome, '') AS pessoa_nome,
        t.negocio_id, COALESCE(n.titulo, '') AS negocio_titulo, t.responsavel_id, u.nome AS responsavel_nome,
        t.estado, t.resultado, t.concluida_em, t.rev, t.criado_em, t.criado_por, t.exemplo
    FROM tarefa t
    JOIN usuario u ON u.id = t.responsavel_id
    LEFT JOIN pessoa p ON p.id = t.pessoa_id
    LEFT JOIN negocio n ON n.id = t.negocio_id";

/// A tarefa viva: nao excluida, de ficha viva (ou sem ficha).
pub(crate) const VIVA: &str =
    "t.excluido_em IS NULL AND (t.pessoa_id IS NULL OR p.excluido_em IS NULL)";

/// O "agora" no fuso da organizacao: o dia e a hora.
pub(crate) fn local(agora: OffsetDateTime, fuso: UtcOffset) -> (Date, Time) {
    let l = agora.to_offset(fuso);
    (l.date(), l.time())
}

impl Linha {
    fn estado(&self) -> EstadoTarefa {
        EstadoTarefa::do_codigo(&self.estado).unwrap_or_default()
    }

    fn tipo(&self) -> TipoTarefa {
        TipoTarefa::do_codigo(&self.tipo).unwrap_or_default()
    }

    fn tarefa(self, hoje: Date, agora: Time) -> Tarefa {
        let estado = self.estado();
        let tipo = self.tipo();
        let atrasada =
            estado == EstadoTarefa::Aberta && atrasada(&self.dia, &self.hora, hoje, agora);
        Tarefa {
            id: self.id,
            titulo: self.titulo,
            tipo,
            dia: self.dia,
            hora: self.hora,
            pessoa_id: self.pessoa_id,
            pessoa_nome: self.pessoa_nome,
            negocio_id: self.negocio_id,
            negocio_titulo: self.negocio_titulo,
            responsavel_id: self.responsavel_id,
            responsavel_nome: self.responsavel_nome,
            estado,
            resultado: self.resultado,
            concluida_em: self.concluida_em,
            atrasada,
            rev: self.rev,
            criado_em: self.criado_em,
            criado_por: self.criado_por,
            exemplo: self.exemplo != 0,
        }
    }
}

async fn viva(c: &mut SqliteConnection, id: i64) -> Resultado<Linha> {
    let sql = format!("{SELECAO} WHERE t.id = ? AND {VIVA}");
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(Erro::NaoEncontrado)
}

/// A tarefa. `agora` define o "atrasada".
pub async fn por_id(b: &Banco, id: i64, agora: OffsetDateTime) -> Resultado<Tarefa> {
    let mut c = b.pool().acquire().await?;
    let (hoje, hora) = local(agora, b.fuso());
    Ok(viva(&mut c, id).await?.tarefa(hoje, hora))
}

/// As tarefas de um registro (`coluna` = `pessoa_id` ou `negocio_id`): as abertas primeiro, pelo dia e pela hora;
/// depois as feitas, da mais recente.
async fn do_registro(
    b: &Banco,
    coluna: &str,
    id: i64,
    agora: OffsetDateTime,
) -> Resultado<Vec<Tarefa>> {
    let sql = format!(
        "{SELECAO} WHERE t.{coluna} = ? AND {VIVA}
         ORDER BY t.estado <> 'aberta',
                  CASE WHEN t.estado = 'aberta' THEN t.dia END,
                  CASE WHEN t.estado = 'aberta' THEN t.hora = '' END,
                  CASE WHEN t.estado = 'aberta' THEN t.hora END,
                  t.concluida_em DESC, t.id
         LIMIT 100"
    );
    let linhas: Vec<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_all(b.pool())
        .await?;
    let (hoje, hora) = local(agora, b.fuso());
    Ok(linhas.into_iter().map(|l| l.tarefa(hoje, hora)).collect())
}

/// A proxima tarefa aberta da pessoa: a mais atrasada, ou a de dia e hora mais perto (as do dia todo depois das
/// com hora do mesmo dia).
pub(crate) async fn proxima_da_pessoa(
    c: &mut SqliteConnection,
    pessoa_id: i64,
    agora: OffsetDateTime,
    fuso: UtcOffset,
) -> Resultado<Option<Tarefa>> {
    let sql = format!(
        "{SELECAO} WHERE t.pessoa_id = ? AND t.estado = 'aberta' AND {VIVA}
         ORDER BY t.dia, t.hora = '', t.hora, t.id LIMIT 1"
    );
    let linha: Option<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(pessoa_id)
        .fetch_optional(c)
        .await?;
    let (hoje, hora) = local(agora, fuso);
    Ok(linha.map(|l| l.tarefa(hoje, hora)))
}

/// As tarefas da pessoa (ate' 100).
pub async fn da_pessoa(b: &Banco, pessoa_id: i64, agora: OffsetDateTime) -> Resultado<Vec<Tarefa>> {
    do_registro(b, "pessoa_id", pessoa_id, agora).await
}

/// As tarefas do negocio (ate' 100).
pub async fn do_negocio(
    b: &Banco,
    negocio_id: i64,
    agora: OffsetDateTime,
) -> Resultado<Vec<Tarefa>> {
    do_registro(b, "negocio_id", negocio_id, agora).await
}

// ------------------------------------------------------------------ gravar

pub(crate) async fn registrar(
    c: &mut SqliteConnection,
    autor: &Autor,
    em: &str,
    tipo: Codigo,
    pessoa_id: Option<i64>,
    tarefa_id: i64,
    dados: Value,
) -> Resultado<()> {
    evento::registrar(
        c,
        autor,
        em,
        Novo {
            tipo,
            pessoa_id,
            alvo: "tarefa",
            alvo_id: Some(tarefa_id),
            dados,
        },
    )
    .await?;
    Ok(())
}

/// O responsavel novo e' um usuario ativo.
pub(crate) async fn conferir_responsavel(
    c: &mut SqliteConnection,
    responsavel: i64,
    problemas: &mut Vec<Problema>,
) -> Resultado<()> {
    let ativo: Option<i64> = sqlx::query_scalar("SELECT ativo FROM usuario WHERE id = ?")
        .bind(responsavel)
        .fetch_optional(c)
        .await?;
    if ativo != Some(1) {
        problemas.push(Problema::novo(
            "responsavel_id",
            "pessoa.responsavel_invalido",
        ));
    }
    Ok(())
}

/// Agenda uma tarefa. O mesmo pedido de novo (a mesma `chave_pedido`) devolve a que ja' foi criada.
pub async fn criar(b: &Banco, n: &NovaTarefa, a: &Alcance) -> Resultado<Gravado> {
    let agora = tempo::agora();
    let em = tempo::texto(agora);
    let (hoje, _) = local(agora, b.fuso());
    let pedido = evento::pedido(&n.chave_pedido, n)?;
    let mut problemas = Vec::new();
    let titulo = conferir_titulo(&n.titulo, &mut problemas);
    let dia = conferir_dia(&n.dia, hoje, None, &mut problemas);
    let hora = conferir_hora(&n.hora, &mut problemas);
    let responsavel = n.responsavel_id.or(a.autor.usuario_id);
    if responsavel.is_some() && !a.e_eu(responsavel) && !a.de_todos {
        return Err(Erro::SemPermissao);
    }
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    if let Some(id) = evento::ja_criado(&mut tx, tipo::TAREFA_CRIADA, &a.autor, &pedido).await? {
        let rev = sqlx::query_scalar("SELECT rev FROM tarefa WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        return Ok(Gravado { id, rev });
    }
    match responsavel {
        None => problemas.push(Problema::novo(
            "responsavel_id",
            "tarefa.responsavel_obrigatorio",
        )),
        Some(r) if !a.e_eu(Some(r)) => conferir_responsavel(&mut tx, r, &mut problemas).await?,
        Some(_) => {}
    }
    let mut pessoa_id = n.pessoa_id;
    if let Some(nid) = n.negocio_id {
        let pessoa_do_negocio: Option<i64> = sqlx::query_scalar(
            "SELECT n.pessoa_id FROM negocio n JOIN pessoa p ON p.id = n.pessoa_id
             WHERE n.id = ? AND n.excluido_em IS NULL AND p.excluido_em IS NULL",
        )
        .bind(nid)
        .fetch_optional(&mut *tx)
        .await?;
        match pessoa_do_negocio {
            None => problemas.push(Problema::novo("negocio_id", "tarefa.negocio_invalido")),
            Some(d) if pessoa_id.is_some_and(|p| p != d) => {
                problemas.push(Problema::novo("negocio_id", "tarefa.negocio_de_outra"));
            }
            Some(d) => pessoa_id = Some(d),
        }
    } else if let Some(pid) = pessoa_id {
        let viva: Option<i64> =
            sqlx::query_scalar("SELECT id FROM pessoa WHERE id = ? AND excluido_em IS NULL")
                .bind(pid)
                .fetch_optional(&mut *tx)
                .await?;
        if viva.is_none() {
            problemas.push(Problema::novo("pessoa_id", "tarefa.pessoa_invalida"));
        }
    }
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let Some(responsavel) = responsavel else {
        return Err(Erro::Interno("responsavel conferido e ausente".into()));
    };
    let exemplo = crate::exemplo::marca_de(&mut tx, pessoa_id, n.negocio_id).await?;
    let id = sqlx::query(
        "INSERT INTO tarefa (titulo, titulo_busca, tipo, dia, hora, pessoa_id, negocio_id, responsavel_id, criado_em,
                             criado_por, atualizado_em, exemplo)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&titulo)
    .bind(texto::comparavel(&titulo))
    .bind(n.tipo.codigo())
    .bind(&dia)
    .bind(&hora)
    .bind(pessoa_id)
    .bind(n.negocio_id)
    .bind(responsavel)
    .bind(&em)
    .bind(a.autor.usuario_id)
    .bind(&em)
    .bind(exemplo)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    registrar(
        &mut tx,
        &a.autor,
        &em,
        tipo::TAREFA_CRIADA,
        pessoa_id,
        id,
        evento::com_chave(
            json!({
                "titulo": titulo, "tipo": n.tipo.codigo(), "dia": dia, "hora": hora, "responsavel_id": responsavel,
            }),
            &pedido,
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(Gravado { id, rev: 1 })
}

/// A tarefa viva que o alcance pode mexer, na revisao que a tela carregou.
async fn para_mexer(c: &mut SqliteConnection, id: i64, rev: i64, a: &Alcance) -> Resultado<Linha> {
    let l = viva(c, id).await?;
    if !a.pode_mexer(&l) {
        return Err(Erro::SemPermissao);
    }
    if l.rev != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    Ok(l)
}

/// O UPDATE confere a revisao (e o estado) de novo: se outra gravacao passou no meio, nada mudou e e' conflito.
fn uma_linha(r: SqliteQueryResult) -> Resultado<()> {
    if r.rows_affected() == 1 {
        Ok(())
    } else {
        Err(Erro::Conflito("geral.conflito"))
    }
}

/// Muda titulo, tipo, dia, hora e responsavel da tarefa aberta. Sem mudanca, nao grava nada.
pub async fn alterar(
    b: &Banco,
    id: i64,
    t: &AlteraTarefa,
    a: &Alcance,
    agora: OffsetDateTime,
) -> Resultado<Gravado> {
    let em = tempo::texto(agora);
    let (hoje, _) = local(agora, b.fuso());
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = para_mexer(&mut tx, id, t.rev, a).await?;
    if atual.estado() == EstadoTarefa::Feita {
        return Err(Erro::Conflito("tarefa.feita"));
    }
    let mut problemas = Vec::new();
    let titulo = conferir_titulo(&t.titulo, &mut problemas);
    let dia = conferir_dia(&t.dia, hoje, Some(&atual.dia), &mut problemas);
    let hora = conferir_hora(&t.hora, &mut problemas);
    let muda_responsavel = t.responsavel_id != atual.responsavel_id;
    if muda_responsavel {
        if !a.e_eu(Some(t.responsavel_id)) && !a.de_todos {
            return Err(Erro::SemPermissao);
        }
        conferir_responsavel(&mut tx, t.responsavel_id, &mut problemas).await?;
    }
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let campos: Vec<&str> = [
        (titulo != atual.titulo, "titulo"),
        (t.tipo != atual.tipo(), "tipo"),
        (dia != atual.dia, "dia"),
        (hora != atual.hora, "hora"),
        (muda_responsavel, "responsavel_id"),
    ]
    .into_iter()
    .filter_map(|(mudou, nome)| mudou.then_some(nome))
    .collect();
    if campos.is_empty() {
        return Ok(Gravado { id, rev: atual.rev });
    }
    uma_linha(
        sqlx::query(
            "UPDATE tarefa SET titulo = ?, titulo_busca = ?, tipo = ?, dia = ?, hora = ?, responsavel_id = ?,
                    atualizado_em = ?, rev = rev + 1
             WHERE id = ? AND rev = ?",
        )
        .bind(&titulo)
        .bind(texto::comparavel(&titulo))
        .bind(t.tipo.codigo())
        .bind(&dia)
        .bind(&hora)
        .bind(t.responsavel_id)
        .bind(&em)
        .bind(id)
        .bind(atual.rev)
        .execute(&mut *tx)
        .await?,
    )?;
    registrar(
        &mut tx,
        &a.autor,
        &em,
        tipo::TAREFA_ALTERADA,
        atual.pessoa_id,
        id,
        json!({ "titulo": titulo, "campos": campos }),
    )
    .await?;
    tx.commit().await?;
    Ok(Gravado {
        id,
        rev: atual.rev + 1,
    })
}

/// Conclui a tarefa aberta, com o que aconteceu.
pub async fn concluir(b: &Banco, id: i64, c: &Concluir, a: &Alcance) -> Resultado<Gravado> {
    let em = tempo::agora_texto();
    let resultado = c.resultado.trim().to_string();
    if resultado.chars().count() > RESULTADO_MAX {
        return Err(Erro::campo("resultado", "geral.muito_longo"));
    }
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = para_mexer(&mut tx, id, c.rev, a).await?;
    if atual.estado() == EstadoTarefa::Feita {
        return Err(Erro::Conflito("tarefa.feita"));
    }
    uma_linha(
        sqlx::query(
            "UPDATE tarefa SET estado = 'feita', resultado = ?, concluida_em = ?, concluida_por = ?,
                    atualizado_em = ?, rev = rev + 1
             WHERE id = ? AND rev = ? AND estado = 'aberta'",
        )
        .bind(&resultado)
        .bind(&em)
        .bind(a.autor.usuario_id)
        .bind(&em)
        .bind(id)
        .bind(atual.rev)
        .execute(&mut *tx)
        .await?,
    )?;
    let tipo_tarefa = atual.tipo();
    let tipo_evento = if tipo_tarefa.e_conversa() {
        tipo::TAREFA_FEITA
    } else {
        tipo::TAREFA_CONCLUIDA
    };
    registrar(
        &mut tx,
        &a.autor,
        &em,
        tipo_evento,
        atual.pessoa_id,
        id,
        json!({ "titulo": atual.titulo, "tipo": tipo_tarefa.codigo(), "resultado": resultado }),
    )
    .await?;
    tx.commit().await?;
    Ok(Gravado {
        id,
        rev: atual.rev + 1,
    })
}

/// Desfaz a conclusao: a tarefa volta a ficar aberta (o evento da conclusao fica na linha do tempo).
pub async fn reabrir(b: &Banco, id: i64, rev: i64, a: &Alcance) -> Resultado<Gravado> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = para_mexer(&mut tx, id, rev, a).await?;
    if atual.estado() == EstadoTarefa::Aberta {
        return Err(Erro::Conflito("tarefa.aberta"));
    }
    uma_linha(
        sqlx::query(
            "UPDATE tarefa SET estado = 'aberta', resultado = '', concluida_em = NULL, concluida_por = NULL,
                    atualizado_em = ?, rev = rev + 1
             WHERE id = ? AND rev = ? AND estado = 'feita'",
        )
        .bind(&em)
        .bind(id)
        .bind(atual.rev)
        .execute(&mut *tx)
        .await?,
    )?;
    registrar(
        &mut tx,
        &a.autor,
        &em,
        tipo::TAREFA_REABERTA,
        atual.pessoa_id,
        id,
        json!({ "titulo": atual.titulo }),
    )
    .await?;
    tx.commit().await?;
    Ok(Gravado {
        id,
        rev: atual.rev + 1,
    })
}

/// Exclusao logica: sai de todas as listas; o que aconteceu continua na linha do tempo.
pub async fn excluir(b: &Banco, id: i64, rev: i64, a: &Alcance) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = para_mexer(&mut tx, id, rev, a).await?;
    uma_linha(
        sqlx::query(
            "UPDATE tarefa SET excluido_em = ?, atualizado_em = ?, rev = rev + 1 WHERE id = ? AND rev = ?",
        )
        .bind(&em)
        .bind(&em)
        .bind(id)
        .bind(atual.rev)
        .execute(&mut *tx)
        .await?,
    )?;
    registrar(
        &mut tx,
        &a.autor,
        &em,
        tipo::TAREFA_EXCLUIDA,
        atual.pessoa_id,
        id,
        json!({ "titulo": atual.titulo }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Leva as tarefas abertas para o dia dado (de hoje em diante), mantendo a hora de cada uma. Tudo ou nada: uma
/// tarefa que nao pode (feita, revisao velha, de outro) e' o erro do lote inteiro, e nada muda.
pub async fn reprogramar(
    b: &Banco,
    r: &Reprogramar,
    a: &Alcance,
    agora: OffsetDateTime,
) -> Resultado<Lote> {
    let em = tempo::texto(agora);
    let (hoje, _) = local(agora, b.fuso());
    let mut problemas = Vec::new();
    let mut vistos = std::collections::BTreeSet::new();
    let repetido = r.itens.iter().any(|i| !vistos.insert(i.id));
    if r.itens.is_empty() || r.itens.len() > LOTE_MAX || repetido {
        problemas.push(Problema::novo("itens", "tarefa.lote_invalido"));
    }
    let dia = conferir_dia(&r.dia, hoje, None, &mut problemas);
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let mut atuais = Vec::with_capacity(r.itens.len());
    for i in &r.itens {
        let l = para_mexer(&mut tx, i.id, i.rev, a).await?;
        if l.estado() == EstadoTarefa::Feita {
            return Err(Erro::Conflito("tarefa.feita"));
        }
        atuais.push(l);
    }
    let mut itens = Vec::with_capacity(atuais.len());
    for l in atuais {
        if l.dia == dia {
            itens.push(ItemLote {
                id: l.id,
                rev: l.rev,
            });
            continue;
        }
        uma_linha(
            sqlx::query(
                "UPDATE tarefa SET dia = ?, atualizado_em = ?, rev = rev + 1
                 WHERE id = ? AND rev = ? AND estado = 'aberta'",
            )
            .bind(&dia)
            .bind(&em)
            .bind(l.id)
            .bind(l.rev)
            .execute(&mut *tx)
            .await?,
        )?;
        registrar(
            &mut tx,
            &a.autor,
            &em,
            tipo::TAREFA_REPROGRAMADA,
            l.pessoa_id,
            l.id,
            json!({ "titulo": l.titulo, "de": l.dia, "para": dia }),
        )
        .await?;
        itens.push(ItemLote {
            id: l.id,
            rev: l.rev + 1,
        });
    }
    tx.commit().await?;
    Ok(Lote { itens })
}

// ------------------------------------------------------------------ Hoje

/// As tarefas que cumprem `condicao` (com `?2` e `?3` = `a` e `b`; `?1` = o responsavel ou vazio), na `ordem`.
async fn bloco_de_tarefas(
    c: &mut SqliteConnection,
    condicao: &str,
    ordem: &str,
    responsavel: Option<i64>,
    (a, b): (&str, &str),
    (hoje, hora): (Date, Time),
) -> Resultado<Bloco<Tarefa>> {
    let onde = format!(
        "{VIVA} AND (?1 IS NULL OR t.responsavel_id = ?1) AND ?2 IS NOT NULL AND ?3 IS NOT NULL AND {condicao}"
    );
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM tarefa t LEFT JOIN pessoa p ON p.id = t.pessoa_id WHERE {onde}"
    )))
    .bind(responsavel)
    .bind(a)
    .bind(b)
    .fetch_one(&mut *c)
    .await?;
    let linhas: Vec<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECAO} WHERE {onde} ORDER BY {ordem} LIMIT {ITENS_POR_BLOCO}"
    )))
    .bind(responsavel)
    .bind(a)
    .bind(b)
    .fetch_all(&mut *c)
    .await?;
    Ok(Bloco {
        total,
        itens: linhas.into_iter().map(|l| l.tarefa(hoje, hora)).collect(),
    })
}

/// Os negocios abertos de ficha viva que cumprem `condicao` (`?1` = o responsavel ou vazio; `?2` = hoje; `?3` = o
/// deslocamento do fuso para o `date()` do SQLite), do que esta ha' mais tempo na etapa.
async fn bloco_de_negocios(
    c: &mut SqliteConnection,
    condicao: &str,
    responsavel: Option<i64>,
    hoje: Date,
    agora: OffsetDateTime,
    fuso: UtcOffset,
) -> Resultado<Bloco<NegocioDoDia>> {
    let deslocamento = format!("{:+} minutes", fuso.whole_minutes());
    let onde = format!(
        "n.estado = 'aberto' AND n.excluido_em IS NULL AND p.excluido_em IS NULL
         AND (?1 IS NULL OR n.responsavel_id = ?1) AND ?2 IS NOT NULL AND ?3 IS NOT NULL AND {condicao}"
    );
    let de = "FROM negocio n JOIN pessoa p ON p.id = n.pessoa_id JOIN etapa e ON e.id = n.etapa_id";
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) {de} WHERE {onde}"
    )))
    .bind(responsavel)
    .bind(hoje.to_string())
    .bind(&deslocamento)
    .fetch_one(&mut *c)
    .await?;
    let linhas = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT n.id, n.titulo, n.pessoa_id, p.nome, e.nome, n.valor_centavos, n.etapa_desde, n.rev, n.exemplo {de}
         WHERE {onde} ORDER BY n.etapa_desde, n.id LIMIT {ITENS_POR_BLOCO}"
    )))
    .bind(responsavel)
    .bind(hoje.to_string())
    .bind(&deslocamento)
    .fetch_all(&mut *c)
    .await?;
    let itens = linhas
        .into_iter()
        .map(|r| {
            let desde: String = r.get(6);
            NegocioDoDia {
                id: r.get(0),
                titulo: r.get(1),
                pessoa_id: r.get(2),
                pessoa_nome: r.get(3),
                etapa_nome: r.get(4),
                valor_centavos: r.get(5),
                dias_na_etapa: dias_na_etapa(&desde, agora, fuso),
                rev: r.get(7),
                exemplo: r.get::<i64, _>(8) == 1,
            }
        })
        .collect();
    Ok(Bloco { total, itens })
}

/// A tela "Hoje" (sem responsavel no filtro, de todos).
pub async fn hoje(b: &Banco, busca: &BuscaHoje, agora: OffsetDateTime) -> Resultado<Hoje> {
    let fuso = b.fuso();
    let (dia, hora) = local(agora, fuso);
    let quando = (dia, hora);
    let hoje_txt = dia.to_string();
    let limite_proximos = (dia + Duration::days(PROXIMOS_DIAS)).to_string();
    let inicio_hoje = inicio_do_dia(dia, fuso);
    let agora_txt = hora_texto(hora);
    let r = busca.responsavel_id;
    // numa leitura so': os blocos sao do mesmo instante
    let mut c = b.pool().begin().await?;
    let aberta = "t.estado = 'aberta'";
    let atrasadas = bloco_de_tarefas(
        &mut c,
        &format!("{aberta} AND {ATRASADA}"),
        "t.dia, t.hora = '', t.hora, t.id",
        r,
        (&hoje_txt, &agora_txt),
        quando,
    )
    .await?;
    let para_hoje = bloco_de_tarefas(
        &mut c,
        &format!("{aberta} AND t.dia = ?2 AND NOT {ATRASADA}"),
        "t.hora = '', t.hora, t.id",
        r,
        (&hoje_txt, &agora_txt),
        quando,
    )
    .await?;
    let proximas = bloco_de_tarefas(
        &mut c,
        &format!("{aberta} AND t.dia > ?2 AND t.dia <= ?3"),
        "t.dia, t.hora = '', t.hora, t.id",
        r,
        (&hoje_txt, &limite_proximos),
        quando,
    )
    .await?;
    let feitas_hoje = bloco_de_tarefas(
        &mut c,
        "t.estado = 'feita' AND t.concluida_em >= ?2",
        "t.concluida_em DESC, t.id DESC",
        r,
        (&inicio_hoje, ""),
        quando,
    )
    .await?;
    let negocios_parados = bloco_de_negocios(
        &mut c,
        "e.dias_parado > 0 AND julianday(?2) - julianday(date(n.etapa_desde, ?3)) > e.dias_parado",
        r,
        dia,
        agora,
        fuso,
    )
    .await?;
    let negocios_sem_tarefa = bloco_de_negocios(
        &mut c,
        "NOT EXISTS (SELECT 1 FROM tarefa t WHERE t.negocio_id = n.id AND t.estado = 'aberta'
                     AND t.excluido_em IS NULL)",
        r,
        dia,
        agora,
        fuso,
    )
    .await?;
    let interessados_novos = interessados_novos(&mut c, r, dia, fuso).await?;
    Ok(Hoje {
        dia: hoje_txt,
        atrasadas,
        para_hoje,
        proximas,
        feitas_hoje,
        negocios_parados,
        negocios_sem_tarefa,
        interessados_novos,
    })
}

/// Interessados cadastrados nos ultimos dias, sem tarefa aberta, do que espera ha' mais tempo.
async fn interessados_novos(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    hoje: Date,
    fuso: UtcOffset,
) -> Resultado<Bloco<PessoaDoDia>> {
    let desde = inicio_do_dia(hoje - Duration::days(INTERESSADO_NOVO_DIAS - 1), fuso);
    let onde = "p.estagio = 'interessado' AND p.excluido_em IS NULL AND p.criado_em >= ?2
         AND (?1 IS NULL OR p.responsavel_id = ?1)
         AND NOT EXISTS (SELECT 1 FROM tarefa t WHERE t.pessoa_id = p.id AND t.estado = 'aberta'
                         AND t.excluido_em IS NULL)";
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM pessoa p WHERE {onde}"
    )))
    .bind(responsavel)
    .bind(&desde)
    .fetch_one(&mut *c)
    .await?;
    let itens: Vec<(i64, String, String, String, i64)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT p.id, p.nome, p.origem, p.criado_em, p.exemplo FROM pessoa p WHERE {onde}
         ORDER BY p.criado_em, p.id LIMIT {ITENS_POR_BLOCO}"
        )))
        .bind(responsavel)
        .bind(&desde)
        .fetch_all(&mut *c)
        .await?;
    Ok(Bloco {
        total,
        itens: itens
            .into_iter()
            .map(|(id, nome, origem, criado_em, exemplo)| PessoaDoDia {
                id,
                nome,
                origem,
                criado_em,
                exemplo: exemplo == 1,
            })
            .collect(),
    })
}

/// O que o menu e o resumo por e-mail mostram para o usuario: as tarefas abertas dele que atrasaram e as que faltam hoje.
pub async fn contagem(b: &Banco, usuario_id: i64, agora: OffsetDateTime) -> Resultado<Contagem> {
    let fuso = b.fuso();
    let (dia, hora) = local(agora, fuso);
    let sql = format!(
        "SELECT COALESCE(SUM({ATRASADA}), 0), COALESCE(SUM(NOT {ATRASADA}), 0)
         FROM tarefa t LEFT JOIN pessoa p ON p.id = t.pessoa_id
         WHERE {VIVA} AND t.estado = 'aberta' AND t.responsavel_id = ?1 AND t.dia <= ?2"
    );
    let (atrasadas, hoje): (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(usuario_id)
        .bind(dia.to_string())
        .bind(hora_texto(hora))
        .fetch_one(b.pool())
        .await?;
    Ok(Contagem {
        atrasadas,
        hoje,
        fuso_minutos: Some(fuso.whole_seconds() / 60),
    })
}
