// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Quem viu dado pessoal sem mascara: a ficha aberta, a lista de pessoas e as entradas da fila, por usuario e por dia
//! (LGPD arts. 37 e 46). Responde "quem acessou o que" num incidente ou num pedido do titular.
//!
//! Uma linha por usuario, ficha e dia, com a primeira e a ultima vez e quantas vezes; da lista, uma linha por usuario
//! e dia com quantas paginas e quantas linhas. So' ids, datas e contas: a trilha nao repete o dado que protege. O
//! banco recusa diminuir as contas, mudar o usuario, a ficha ou o dia e apagar antes de um ano (gatilhos da migracao 11). O
//! primeiro registro de cada dia leva os de mais de um ano.
//!
//! Quem chama registra DEPOIS de ler e ANTES de responder: se o registro falha, a resposta nao sai. Com o banco so' ocupado,
//! a resposta sai e o registro entra em seguida, na ordem em que chegou.

use crm360_tipos::acesso::{BuscaVistos, VistoEntrada, VistoFicha, VistoLista, Vistos};
use sqlx::SqliteConnection;
use time::{OffsetDateTime, UtcOffset};

use crate::anotacao::anotar;
use crate::banco::Banco;
use crate::erro::{Erro, Resultado};
use crate::pessoa::IDS_DA_FICHA;
use crate::tempo;

/// Quantos dias o registro fica, no minimo (e no maximo: o expurgo tira o resto).
pub const GUARDA_DIAS: i64 = 365;

/// Linhas por resposta do relatorio, em cada lista.
const LIMITE: i64 = 500;

/// A ficha `pessoa_id` foi aberta sem mascara por `usuario_id` em `agora`.
pub async fn ficha(
    b: &Banco,
    usuario_id: i64,
    pessoa_id: i64,
    agora: OffsetDateTime,
) -> Resultado<()> {
    let o_que = format!(
        "quem viu: usuario {usuario_id}, ficha {pessoa_id}, {}",
        tempo::texto(agora)
    );
    let c = b.clone();
    anotar(b, o_que, move || {
        let b = c.clone();
        async move { gravar_ficha(&b, usuario_id, pessoa_id, agora).await }
    })
    .await
}

async fn gravar_ficha(
    b: &Banco,
    usuario_id: i64,
    pessoa_id: i64,
    agora: OffsetDateTime,
) -> Resultado<()> {
    let dia = tempo::data_texto(tempo::data_local(agora, b.fuso()));
    let em = tempo::texto(agora);
    // o registro e o expurgo entram juntos: a tentativa repetida pelo banco ocupado nao conta duas vezes
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let vezes: i64 = sqlx::query_scalar(
        "INSERT INTO visto_ficha (dia, usuario_id, pessoa_id, vezes, primeiro_em, ultimo_em)
         VALUES (?1, ?2, ?3, 1, ?4, ?4)
         ON CONFLICT (dia, usuario_id, pessoa_id) DO UPDATE
            SET vezes = vezes + 1, ultimo_em = max(ultimo_em, excluded.ultimo_em)
         RETURNING vezes",
    )
    .bind(&dia)
    .bind(usuario_id)
    .bind(pessoa_id)
    .bind(&em)
    .fetch_one(&mut *tx)
    .await?;
    if vezes == 1 {
        expurgar_em(&mut tx, b.fuso(), agora).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Uma pagina da lista de pessoas com `linhas` linhas sem mascara foi pedida por `usuario_id` em `agora`.
pub async fn lista(
    b: &Banco,
    usuario_id: i64,
    linhas: i64,
    agora: OffsetDateTime,
) -> Resultado<()> {
    let o_que = format!(
        "quem viu: usuario {usuario_id}, lista de {linhas}, {}",
        tempo::texto(agora)
    );
    let c = b.clone();
    anotar(b, o_que, move || {
        let b = c.clone();
        async move { gravar_lista(&b, usuario_id, linhas, agora).await }
    })
    .await
}

async fn gravar_lista(
    b: &Banco,
    usuario_id: i64,
    linhas: i64,
    agora: OffsetDateTime,
) -> Resultado<()> {
    let dia = tempo::data_texto(tempo::data_local(agora, b.fuso()));
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let consultas: i64 = sqlx::query_scalar(
        "INSERT INTO visto_lista (dia, usuario_id, consultas, linhas, primeiro_em, ultimo_em)
         VALUES (?1, ?2, 1, ?3, ?4, ?4)
         ON CONFLICT (dia, usuario_id) DO UPDATE
            SET consultas = consultas + 1, linhas = linhas + excluded.linhas,
                ultimo_em = max(ultimo_em, excluded.ultimo_em)
         RETURNING consultas",
    )
    .bind(&dia)
    .bind(usuario_id)
    .bind(linhas.max(0))
    .bind(&em)
    .fetch_one(&mut *tx)
    .await?;
    if consultas == 1 {
        expurgar_em(&mut tx, b.fuso(), agora).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// As entradas `ids` da fila vieram na tela de `usuario_id` em `agora` (a fila mostra o contato de quem mandou). A
/// anonimizada nao conta (nao mostra mais nada) e id que nao existe e' ignorado.
pub async fn entradas(
    b: &Banco,
    usuario_id: i64,
    ids: &[i64],
    agora: OffsetDateTime,
) -> Resultado<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let o_que = format!(
        "quem viu: usuario {usuario_id}, entradas {ids:?}, {}",
        tempo::texto(agora)
    );
    let (c, ids) = (b.clone(), ids.to_vec());
    anotar(b, o_que, move || {
        let (b, ids) = (c.clone(), ids.clone());
        async move { gravar_entradas(&b, usuario_id, &ids, agora).await }
    })
    .await
}

async fn gravar_entradas(
    b: &Banco,
    usuario_id: i64,
    ids: &[i64],
    agora: OffsetDateTime,
) -> Resultado<()> {
    let dia = tempo::data_texto(tempo::data_local(agora, b.fuso()));
    let em = tempo::texto(agora);
    let lista = format!(
        "[{}]",
        ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
    );
    // `WHERE true` antes do ON CONFLICT: sem ele o SQLite le o ON como parte de um JOIN
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let vezes: Vec<i64> = sqlx::query_scalar(
        "INSERT INTO visto_entrada (dia, usuario_id, entrada_id, vezes, primeiro_em, ultimo_em)
         SELECT ?1, ?2, e.id, 1, ?3, ?3 FROM entrada e
          WHERE e.id IN (SELECT value FROM json_each(?4)) AND e.anonimizada_em IS NULL AND true
         ON CONFLICT (dia, usuario_id, entrada_id) DO UPDATE
            SET vezes = vezes + 1, ultimo_em = max(ultimo_em, excluded.ultimo_em)
         RETURNING vezes",
    )
    .bind(&dia)
    .bind(usuario_id)
    .bind(&em)
    .bind(&lista)
    .fetch_all(&mut *tx)
    .await?;
    if vezes.contains(&1) {
        expurgar_em(&mut tx, b.fuso(), agora).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Tira os registros de mais de [`GUARDA_DIAS`] contados de `agora` e do registro mais novo de cada tabela (o que
/// vier antes: o banco recusa apagar o que esta' na guarda do mais novo). Devolve quantos saiu.
pub async fn expurgar(b: &Banco, agora: OffsetDateTime) -> Resultado<u64> {
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let n = expurgar_em(&mut tx, b.fuso(), agora).await?;
    tx.commit().await?;
    Ok(n)
}

async fn expurgar_em(
    c: &mut SqliteConnection,
    fuso: UtcOffset,
    agora: OffsetDateTime,
) -> Resultado<u64> {
    let hoje = tempo::data_texto(tempo::data_local(agora, fuso));
    let mut n = 0;
    for t in ["visto_ficha", "visto_lista", "visto_entrada"] {
        let sql = format!(
            "DELETE FROM {t} WHERE dia < date(?1, '-{GUARDA_DIAS} days')
               AND dia < date((SELECT MAX(dia) FROM {t}), '-{GUARDA_DIAS} days')"
        );
        n += sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(&hoje)
            .execute(&mut *c)
            .await?
            .rows_affected();
    }
    Ok(n)
}

fn dia_do_filtro(campo: &str, v: &Option<String>) -> Resultado<Option<String>> {
    match v.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(d) => tempo::data_digitada(d)
            .map(|x| Some(tempo::data_texto(x)))
            .ok_or_else(|| Erro::campo(campo, "geral.requisicao_invalida")),
    }
}

/// Quem viu o que, do dia mais novo para o mais antigo (ate' 500 linhas em cada lista; `cortado` diz se havia
/// mais). Com filtro por ficha, a lista de pessoas nao vem (ela nao diz que ficha foi vista) e as entradas sao as que
/// viraram ou foram juntadas a ela.
pub async fn relatorio(b: &Banco, busca: &BuscaVistos) -> Resultado<Vistos> {
    let desde = dia_do_filtro("desde", &busca.desde)?;
    let ate = dia_do_filtro("ate", &busca.ate)?;
    // quem viu a ficha que se juntou a ela numa mescla tambem viu a pessoa
    let da_pessoa = IDS_DA_FICHA.replace("?1", "?2");
    let sql = format!("SELECT v.dia, v.usuario_id, COALESCE(u.nome, ''), v.pessoa_id, COALESCE(p.nome, ''), v.vezes,
                v.primeiro_em, v.ultimo_em
         FROM visto_ficha v LEFT JOIN usuario u ON u.id = v.usuario_id LEFT JOIN pessoa p ON p.id = v.pessoa_id
         WHERE (?1 IS NULL OR v.usuario_id = ?1) AND (?2 IS NULL OR v.pessoa_id IN {da_pessoa})
           AND (?3 IS NULL OR v.dia >= ?3) AND (?4 IS NULL OR v.dia <= ?4)
         ORDER BY v.dia DESC, v.ultimo_em DESC, v.usuario_id, v.pessoa_id LIMIT ?5"
    );
    type LinhaFicha = (String, i64, String, i64, String, i64, String, String);
    let mut fichas: Vec<VistoFicha> = sqlx::query_as::<_, LinhaFicha>(sqlx::AssertSqlSafe(sql))
        .bind(busca.usuario_id)
        .bind(busca.pessoa_id)
        .bind(&desde)
        .bind(&ate)
        .bind(LIMITE + 1)
        .fetch_all(b.pool())
        .await?
        .into_iter()
        .map(
            |(
                dia,
                usuario_id,
                usuario_nome,
                pessoa_id,
                pessoa_nome,
                vezes,
                primeiro_em,
                ultimo_em,
            )| VistoFicha {
                dia,
                usuario_id,
                usuario_nome,
                pessoa_id,
                pessoa_nome,
                vezes,
                primeiro_em,
                ultimo_em,
            },
        )
        .collect();
    let mut cortado = fichas.len() as i64 > LIMITE;
    fichas.truncate(LIMITE as usize);
    let mut listas = Vec::new();
    if busca.pessoa_id.is_none() {
        listas = sqlx::query_as::<_, (String, i64, String, i64, i64, String, String)>(
            "SELECT v.dia, v.usuario_id, COALESCE(u.nome, ''), v.consultas, v.linhas, v.primeiro_em, v.ultimo_em
             FROM visto_lista v LEFT JOIN usuario u ON u.id = v.usuario_id
             WHERE (?1 IS NULL OR v.usuario_id = ?1) AND (?2 IS NULL OR v.dia >= ?2) AND (?3 IS NULL OR v.dia <= ?3)
             ORDER BY v.dia DESC, v.ultimo_em DESC, v.usuario_id LIMIT ?4",
        )
        .bind(busca.usuario_id)
        .bind(&desde)
        .bind(&ate)
        .bind(LIMITE + 1)
        .fetch_all(b.pool())
        .await?
        .into_iter()
        .map(|(dia, usuario_id, usuario_nome, consultas, linhas, primeiro_em, ultimo_em)| VistoLista {
            dia,
            usuario_id,
            usuario_nome,
            consultas,
            linhas,
            primeiro_em,
            ultimo_em,
        })
        .collect::<Vec<_>>();
        cortado |= listas.len() as i64 > LIMITE;
        listas.truncate(LIMITE as usize);
    }
    type LinhaEntrada = (
        String,
        i64,
        String,
        i64,
        String,
        Option<i64>,
        i64,
        String,
        String,
    );
    let mut entradas: Vec<VistoEntrada> = sqlx::query_as::<_, LinhaEntrada>(
        "SELECT v.dia, v.usuario_id, COALESCE(u.nome, ''), v.entrada_id, COALESCE(e.nome, ''), e.pessoa_id, v.vezes,
                v.primeiro_em, v.ultimo_em
         FROM visto_entrada v LEFT JOIN usuario u ON u.id = v.usuario_id LEFT JOIN entrada e ON e.id = v.entrada_id
         WHERE (?1 IS NULL OR v.usuario_id = ?1) AND (?2 IS NULL OR e.pessoa_id = ?2)
           AND (?3 IS NULL OR v.dia >= ?3) AND (?4 IS NULL OR v.dia <= ?4)
         ORDER BY v.dia DESC, v.ultimo_em DESC, v.usuario_id, v.entrada_id LIMIT ?5",
    )
    .bind(busca.usuario_id)
    .bind(busca.pessoa_id)
    .bind(&desde)
    .bind(&ate)
    .bind(LIMITE + 1)
    .fetch_all(b.pool())
    .await?
    .into_iter()
    .map(
        |(dia, usuario_id, usuario_nome, entrada_id, entrada_nome, pessoa_id, vezes, primeiro_em, ultimo_em)| {
            VistoEntrada {
                dia,
                usuario_id,
                usuario_nome,
                entrada_id,
                entrada_nome,
                pessoa_id,
                vezes,
                primeiro_em,
                ultimo_em,
            }
        },
    )
    .collect();
    cortado |= entradas.len() as i64 > LIMITE;
    entradas.truncate(LIMITE as usize);
    Ok(Vistos {
        fichas,
        listas,
        entradas,
        cortado,
    })
}
