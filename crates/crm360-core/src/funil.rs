// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Funis, etapas e motivos de perda (a configuracao), o funil pronto da instalacao e o quadro.
//!
//! Regras:
//! * nada se apaga: funil e etapa se arquivam; a etapa arquivada continua sendo a ultima etapa dos negocios
//!   fechados nela;
//! * todo funil ativo tem pelo menos uma etapa ativa, e sempre ha' um funil ativo;
//! * arquivar etapa com negocio aberto pede o destino e move cada negocio, com o seu evento;
//! * o nome de etapa e' unico no funil, o de funil e o de motivo, entre os ativos (sem diferenciar acento nem
//!   maiuscula);
//! * mudar o conjunto ou a ordem das etapas sobe a revisao do funil: a tela que reordena com a lista velha recebe
//!   conflito em vez de perder a etapa nova;
//! * "parado" e' estar na etapa ha' mais dias que o limite dela, contando as datas no fuso da organizacao.

use std::collections::BTreeSet;

use crm360_tipos::negocio::{
    AlteraEtapa, AlteraFunil, ArquivarEtapa, BuscaQuadro, Cartao, Coluna, Etapa, Funil,
    MotivoEntrada, MotivoPerda, NovaEtapa, NovoFunil, OrdemEtapas, Quadro,
};
use serde_json::{json, Value};
use sqlx::{Row, SqliteConnection};
use time::{Date, Duration, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, tipo, Autor, Novo};
use crate::mensagens::{texto as msg, Idioma};
use crate::{atencao, tarefa, tempo, texto};

/// Tamanho maximo de nome de funil, etapa e motivo, em caracteres.
const NOME_MAX: usize = 60;
/// Dias de "parado" aceitos numa etapa.
const DIAS_PARADO_MAX: i64 = 365;
/// Cartoes por coluna no quadro.
const CARTOES_POR_COLUNA: i64 = 100;

// ------------------------------------------------------------------ semente

/// O funil pronto e os motivos de perda de uma instalacao nova, com os textos do catalogo. So' semeia o que esta
/// vazio: rodar de novo nao duplica nada.
pub(crate) async fn semear(pool: &sqlx::SqlitePool) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let funis: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM funil")
        .fetch_one(&mut *tx)
        .await?;
    if funis == 0 {
        criar_da_semente(&mut tx, &em).await?;
    }
    let motivos: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM motivo_perda")
        .fetch_one(&mut *tx)
        .await?;
    if motivos == 0 {
        let lista = [
            ("semente.motivo.preco", false),
            ("semente.motivo.concorrente", false),
            ("semente.motivo.sem_resposta", false),
            ("semente.motivo.sem_orcamento", false),
            ("semente.motivo.prazo", false),
            ("semente.motivo.perfil", false),
            ("semente.motivo.outro", true),
        ];
        for (i, (nome, pede)) in lista.iter().enumerate() {
            sqlx::query("INSERT INTO motivo_perda (nome, posicao, pede_texto) VALUES (?, ?, ?)")
                .bind(msg(nome, Idioma::PtBr))
                .bind(i as i64)
                .bind(i64::from(*pede))
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// Cria o funil da semente (nome e etapas do catalogo) depois dos que existem e devolve o id. Usado na instalacao
/// nova e pelos dados de exemplo quando nao ha' funil ativo: so' acrescenta, nunca mexe no que existe.
pub(crate) async fn criar_da_semente(c: &mut SqliteConnection, em: &str) -> Resultado<i64> {
    let posicao: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(posicao) + 1, 0) FROM funil")
        .fetch_one(&mut *c)
        .await?;
    let id = sqlx::query(
        "INSERT INTO funil (nome, posicao, criado_em, atualizado_em) VALUES (?, ?, ?, ?)",
    )
    .bind(msg("semente.funil", Idioma::PtBr))
    .bind(posicao)
    .bind(em)
    .bind(em)
    .execute(&mut *c)
    .await?
    .last_insert_rowid();
    let etapas = [
        ("semente.etapa.novo", 3),
        ("semente.etapa.qualificado", 7),
        ("semente.etapa.proposta", 7),
        ("semente.etapa.negociacao", 10),
    ];
    for (i, (nome, dias)) in etapas.iter().enumerate() {
        sqlx::query("INSERT INTO etapa (funil_id, nome, posicao, dias_parado) VALUES (?, ?, ?, ?)")
            .bind(id)
            .bind(msg(nome, Idioma::PtBr))
            .bind(i as i64)
            .bind(dias)
            .execute(&mut *c)
            .await?;
    }
    Ok(id)
}

// ------------------------------------------------------------------ leitura

#[derive(sqlx::FromRow)]
pub(crate) struct LinhaEtapa {
    pub(crate) id: i64,
    pub(crate) funil_id: i64,
    pub(crate) nome: String,
    pub(crate) posicao: i64,
    pub(crate) dias_parado: i64,
    pub(crate) arquivada_em: Option<String>,
    pub(crate) rev: i64,
}

impl LinhaEtapa {
    fn etapa(self) -> Etapa {
        Etapa {
            id: self.id,
            funil_id: self.funil_id,
            nome: self.nome,
            posicao: self.posicao,
            dias_parado: self.dias_parado,
            arquivada: self.arquivada_em.is_some(),
            rev: self.rev,
        }
    }
}

const COLUNAS_ETAPA: &str = "id, funil_id, nome, posicao, dias_parado, arquivada_em, rev";

#[derive(sqlx::FromRow)]
struct LinhaFunil {
    id: i64,
    nome: String,
    posicao: i64,
    arquivado_em: Option<String>,
    rev: i64,
}

/// A etapa ativa de um funil ativo, com o nome do funil.
pub(crate) async fn etapa_ativa(
    c: &mut SqliteConnection,
    id: i64,
) -> Resultado<Option<(LinhaEtapa, String)>> {
    let linha: Option<LinhaEtapa> = sqlx::query_as(
        "SELECT e.id, e.funil_id, e.nome, e.posicao, e.dias_parado, e.arquivada_em, e.rev
         FROM etapa e JOIN funil f ON f.id = e.funil_id
         WHERE e.id = ? AND e.arquivada_em IS NULL AND f.arquivado_em IS NULL",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    match linha {
        None => Ok(None),
        Some(e) => {
            let nome: String = sqlx::query_scalar("SELECT nome FROM funil WHERE id = ?")
                .bind(e.funil_id)
                .fetch_one(&mut *c)
                .await?;
            Ok(Some((e, nome)))
        }
    }
}

/// A primeira etapa ativa do funil `funil_id` (ou, sem ele ou com ele arquivado, do primeiro funil ativo).
pub(crate) async fn primeira_etapa(
    c: &mut SqliteConnection,
    funil_id: Option<i64>,
) -> Resultado<Option<(LinhaEtapa, String)>> {
    let id: Option<i64> = sqlx::query_scalar(
        "SELECT e.id FROM etapa e JOIN funil f ON f.id = e.funil_id
         WHERE e.arquivada_em IS NULL AND f.arquivado_em IS NULL
         ORDER BY (f.id IS NOT ?1), f.posicao, f.id, e.posicao, e.id LIMIT 1",
    )
    .bind(funil_id)
    .fetch_optional(&mut *c)
    .await?;
    match id {
        Some(id) => etapa_ativa(c, id).await,
        None => Ok(None),
    }
}

/// Os funis, na ordem, com as etapas na ordem. Sem `arquivados`, so' os ativos e as etapas ativas.
pub async fn funis(b: &Banco, arquivados: bool) -> Resultado<Vec<Funil>> {
    let mut c = b.pool().acquire().await?;
    let linhas: Vec<LinhaFunil> = sqlx::query_as(
        "SELECT id, nome, posicao, arquivado_em, rev FROM funil
         WHERE (?1 OR arquivado_em IS NULL) ORDER BY posicao, id",
    )
    .bind(arquivados)
    .fetch_all(&mut *c)
    .await?;
    let mut v = Vec::with_capacity(linhas.len());
    for f in linhas {
        let sql = format!(
            "SELECT {COLUNAS_ETAPA} FROM etapa WHERE funil_id = ?1 AND (?2 OR arquivada_em IS NULL)
             ORDER BY arquivada_em IS NOT NULL, posicao, id"
        );
        let etapas: Vec<LinhaEtapa> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(f.id)
            .bind(arquivados)
            .fetch_all(&mut *c)
            .await?;
        v.push(Funil {
            id: f.id,
            nome: f.nome,
            posicao: f.posicao,
            arquivado: f.arquivado_em.is_some(),
            rev: f.rev,
            etapas: etapas.into_iter().map(LinhaEtapa::etapa).collect(),
        });
    }
    Ok(v)
}

/// Os motivos de perda, na ordem (os inativos tambem: a tela de perda mostra so' os ativos).
pub async fn motivos(b: &Banco) -> Resultado<Vec<MotivoPerda>> {
    let linhas: Vec<(i64, String, i64, i64)> =
        sqlx::query_as("SELECT id, nome, pede_texto, ativo FROM motivo_perda ORDER BY posicao, id")
            .fetch_all(b.pool())
            .await?;
    Ok(linhas
        .into_iter()
        .map(|(id, nome, pede, ativo)| MotivoPerda {
            id,
            nome,
            pede_texto: pede == 1,
            ativo: ativo == 1,
        })
        .collect())
}

// ------------------------------------------------------------------ parado

/// Dias entre a entrada na etapa e `agora`, nas datas do fuso (nunca negativo).
pub(crate) fn dias_na_etapa(etapa_desde: &str, agora: OffsetDateTime, fuso: UtcOffset) -> i64 {
    match tempo::ler(etapa_desde) {
        Some(t) => (tempo::data_local(agora, fuso) - tempo::data_local(t, fuso))
            .whole_days()
            .max(0),
        None => 0,
    }
}

/// Parado: na etapa ha' MAIS dias que o limite dela; limite 0 = nunca.
pub fn esta_parado(dias: i64, dias_parado: i64) -> bool {
    dias_parado > 0 && dias > dias_parado
}

/// O ultimo dia na etapa antes de contar como parado (o dia seguinte ja' passa do limite, como em
/// [`esta_parado`]): o dia local da entrada mais o limite. Limite 0 = sem prazo.
pub fn mover_ate(entrada: Date, dias_parado: i64) -> Option<Date> {
    (dias_parado > 0).then(|| entrada + Duration::days(dias_parado))
}

/// O instante (UTC, texto do banco) antes do qual a entrada na etapa ja' conta como parado: o comeco do dia local
/// `hoje - dias_parado`. Entrar antes desse instante e' ter `dias > dias_parado`.
fn corte_de_parado(dias_parado: i64, agora: OffsetDateTime, fuso: UtcOffset) -> Option<String> {
    if dias_parado <= 0 {
        return None;
    }
    let dia = tempo::data_local(agora, fuso) - Duration::days(dias_parado);
    let inicio = PrimitiveDateTime::new(dia, Time::MIDNIGHT).assume_offset(fuso);
    Some(tempo::texto(inicio))
}

// ------------------------------------------------------------------ quadro

/// O quadro do funil (sem `funil_id`, o primeiro ativo): uma coluna por etapa ativa, com os negocios abertos de
/// fichas vivas. Os numeros da coluna contam todos; os cartoes vem do que esta ha' mais tempo na etapa.
pub async fn quadro(
    b: &Banco,
    funil_id: Option<i64>,
    busca: &BuscaQuadro,
    agora: OffsetDateTime,
) -> Resultado<Quadro> {
    // numa leitura so': as colunas, os numeros e os cartoes sao do mesmo instante
    let mut c = b.pool().begin().await?;
    let funil: Option<(i64, String)> = match funil_id {
        Some(id) => {
            sqlx::query_as("SELECT id, nome FROM funil WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut *c)
                .await?
        }
        None => sqlx::query_as(
            "SELECT id, nome FROM funil WHERE arquivado_em IS NULL ORDER BY posicao, id LIMIT 1",
        )
        .fetch_optional(&mut *c)
        .await?,
    };
    let (fid, fnome) = funil.ok_or(Erro::NaoEncontrado)?;
    let sql = format!(
        "SELECT {COLUNAS_ETAPA} FROM etapa WHERE funil_id = ? AND arquivada_em IS NULL ORDER BY posicao, id"
    );
    let etapas: Vec<LinhaEtapa> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(fid)
        .fetch_all(&mut *c)
        .await?;
    let fuso = b.fuso();
    let (hoje, hora) = tarefa::local(agora, fuso);
    // os negocios abertos do funil com tarefa atrasada: a regra do "Hoje", aplicada a cada tarefa aberta
    let abertas: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT t.negocio_id, t.dia, t.hora FROM tarefa t
         JOIN negocio n ON n.id = t.negocio_id JOIN etapa e ON e.id = n.etapa_id
         WHERE e.funil_id = ? AND n.estado = 'aberto' AND t.estado = 'aberta' AND t.excluido_em IS NULL",
    )
    .bind(fid)
    .fetch_all(&mut *c)
    .await?;
    let com_atraso: BTreeSet<i64> = abertas
        .into_iter()
        .filter(|(_, dia, h)| tarefa::atrasada(dia, h, hoje, hora))
        .map(|(id, _, _)| id)
        .collect();
    let mut colunas = Vec::with_capacity(etapas.len());
    let (mut quantidade, mut total) = (0_i64, 0_i64);
    for e in etapas {
        let corte = corte_de_parado(e.dias_parado, agora, fuso);
        let r = sqlx::query(
            "SELECT COUNT(*), COALESCE(SUM(n.valor_centavos), 0),
                    COALESCE(SUM(CASE WHEN ?3 IS NOT NULL AND n.etapa_desde < ?3 THEN 1 ELSE 0 END), 0)
             FROM negocio n JOIN pessoa p ON p.id = n.pessoa_id
             WHERE n.etapa_id = ?1 AND n.estado = 'aberto' AND n.excluido_em IS NULL AND p.excluido_em IS NULL
               AND (?2 IS NULL OR n.responsavel_id = ?2)",
        )
        .bind(e.id)
        .bind(busca.responsavel_id)
        .bind(&corte)
        .fetch_one(&mut *c)
        .await?;
        let (n, soma, parados): (i64, i64, i64) = (r.get(0), r.get(1), r.get(2));
        let linhas = sqlx::query(
            "SELECT n.id, n.titulo, n.pessoa_id, p.nome, n.valor_centavos, n.previsao, n.responsavel_id,
                    COALESCE(u.nome, ''), n.etapa_desde, n.rev,
                    NOT EXISTS (SELECT 1 FROM tarefa t WHERE t.negocio_id = n.id AND t.estado = 'aberta'
                                AND t.excluido_em IS NULL),
                    n.exemplo, n.criado_em
             FROM negocio n JOIN pessoa p ON p.id = n.pessoa_id LEFT JOIN usuario u ON u.id = n.responsavel_id
             WHERE n.etapa_id = ?1 AND n.estado = 'aberto' AND n.excluido_em IS NULL AND p.excluido_em IS NULL
               AND (?2 IS NULL OR n.responsavel_id = ?2)
             ORDER BY n.etapa_desde, n.id LIMIT ?3",
        )
        .bind(e.id)
        .bind(busca.responsavel_id)
        .bind(CARTOES_POR_COLUNA)
        .fetch_all(&mut *c)
        .await?;
        let cartoes = linhas
            .into_iter()
            .map(|r| {
                let desde: String = r.get(8);
                let dias = dias_na_etapa(&desde, agora, fuso);
                let id: i64 = r.get(0);
                let previsao: String = r.get(5);
                let dia_local = |texto: &str| tempo::ler(texto).map(|t| tempo::data_local(t, fuso));
                let aberto = dia_local(&r.get::<String, _>(12));
                Cartao {
                    id,
                    titulo: r.get(1),
                    pessoa_id: r.get(2),
                    pessoa_nome: r.get(3),
                    valor_centavos: r.get(4),
                    tarefa_atrasada: com_atraso.contains(&id),
                    previsao_vencida: atencao::previsao_vencida_ha(&previsao, hoje).is_some(),
                    mover_ate: dia_local(&desde)
                        .and_then(|d| mover_ate(d, e.dias_parado))
                        .map(|d| d.to_string())
                        .unwrap_or_default(),
                    previsao_pct: aberto
                        .and_then(|a| atencao::progresso_previsao(a, &previsao, hoje)),
                    previsao,
                    responsavel_id: r.get(6),
                    responsavel_nome: r.get(7),
                    dias_na_etapa: dias,
                    parado: esta_parado(dias, e.dias_parado),
                    sem_tarefa: r.get(10),
                    rev: r.get(9),
                    exemplo: r.get::<i64, _>(11) != 0,
                }
            })
            .collect();
        quantidade += n;
        total = total.saturating_add(soma);
        colunas.push(Coluna {
            etapa: e.etapa(),
            quantidade: n,
            total_centavos: soma,
            parados,
            cartoes,
        });
    }
    Ok(Quadro {
        funil_id: fid,
        funil_nome: fnome,
        colunas,
        quantidade,
        total_centavos: total,
    })
}

// ------------------------------------------------------------------ configuracao

fn nome_ok(problemas: &mut Vec<Problema>, campo: &str, bruto: &str) -> String {
    let nome = texto::espacos_simples(bruto);
    if nome.is_empty() {
        problemas.push(Problema::novo(campo, "geral.obrigatorio"));
    } else if nome.chars().count() > NOME_MAX {
        problemas.push(Problema::novo(campo, "geral.muito_longo"));
    }
    nome
}

fn dias_ok(problemas: &mut Vec<Problema>, dias: i64) {
    if !(0..=DIAS_PARADO_MAX).contains(&dias) {
        problemas.push(Problema::novo("dias_parado", "funil.dias_invalidos"));
    }
}

fn falhar_se(problemas: Vec<Problema>) -> Resultado<()> {
    if problemas.is_empty() {
        Ok(())
    } else {
        Err(Erro::Campos(problemas))
    }
}

/// Onde um nome tem de ser unico.
#[derive(Clone, Copy)]
enum Escopo {
    /// Entre os funis ativos.
    Funis,
    /// Entre as etapas ativas do funil.
    Etapas(i64),
    /// Entre os motivos ativos.
    Motivos,
}

/// `true` se o nome (sem diferenciar acento nem maiuscula) ja' esta em uso no escopo, fora o registro `fora`.
async fn em_uso(
    c: &mut SqliteConnection,
    escopo: Escopo,
    nome: &str,
    fora: i64,
) -> Resultado<bool> {
    let nomes: Vec<String> =
        match escopo {
            Escopo::Funis => {
                sqlx::query_scalar("SELECT nome FROM funil WHERE arquivado_em IS NULL AND id <> ?")
                    .bind(fora)
                    .fetch_all(c)
                    .await?
            }
            Escopo::Etapas(funil) => sqlx::query_scalar(
                "SELECT nome FROM etapa WHERE funil_id = ? AND arquivada_em IS NULL AND id <> ?",
            )
            .bind(funil)
            .bind(fora)
            .fetch_all(c)
            .await?,
            Escopo::Motivos => {
                sqlx::query_scalar("SELECT nome FROM motivo_perda WHERE ativo = 1 AND id <> ?")
                    .bind(fora)
                    .fetch_all(c)
                    .await?
            }
        };
    let alvo = texto::comparavel(nome);
    Ok(!alvo.is_empty() && nomes.iter().any(|n| texto::comparavel(n) == alvo))
}

async fn configurado(
    c: &mut SqliteConnection,
    autor: &Autor,
    em: &str,
    alvo: &'static str,
    alvo_id: i64,
    dados: Value,
) -> Resultado<()> {
    evento::registrar(
        c,
        autor,
        em,
        Novo {
            tipo: tipo::FUNIL_CONFIGURADO,
            pessoa_id: None,
            alvo,
            alvo_id: Some(alvo_id),
            dados,
        },
    )
    .await?;
    Ok(())
}

async fn subir_rev_do_funil(c: &mut SqliteConnection, id: i64, em: &str) -> Resultado<()> {
    sqlx::query("UPDATE funil SET rev = rev + 1, atualizado_em = ? WHERE id = ?")
        .bind(em)
        .bind(id)
        .execute(c)
        .await?;
    Ok(())
}

/// Cria um funil, no fim da lista, com as etapas na ordem dada (pelo menos uma). Devolve o id.
pub async fn criar_funil(b: &Banco, f: &NovoFunil, autor: &Autor) -> Resultado<i64> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let mut problemas = Vec::new();
    let nome = nome_ok(&mut problemas, "nome", &f.nome);
    if em_uso(&mut tx, Escopo::Funis, &nome, 0).await? {
        problemas.push(Problema::novo("nome", "funil.nome_repetido"));
    }
    if f.etapas.is_empty() {
        problemas.push(Problema::novo("etapas", "funil.precisa_etapa"));
    }
    let mut etapas: Vec<String> = Vec::new();
    for (i, bruto) in f.etapas.iter().enumerate() {
        let campo = format!("etapas.{i}");
        let n = nome_ok(&mut problemas, &campo, bruto);
        if !n.is_empty()
            && etapas
                .iter()
                .any(|x| texto::comparavel(x) == texto::comparavel(&n))
        {
            problemas.push(Problema::novo(campo, "funil.etapa_repetida"));
        }
        etapas.push(n);
    }
    falhar_se(problemas)?;
    let posicao: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(posicao) + 1, 0) FROM funil")
        .fetch_one(&mut *tx)
        .await?;
    let id = sqlx::query(
        "INSERT INTO funil (nome, posicao, criado_em, atualizado_em) VALUES (?, ?, ?, ?)",
    )
    .bind(&nome)
    .bind(posicao)
    .bind(&em)
    .bind(&em)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    for (i, e) in etapas.iter().enumerate() {
        sqlx::query("INSERT INTO etapa (funil_id, nome, posicao) VALUES (?, ?, ?)")
            .bind(id)
            .bind(e)
            .bind(i as i64)
            .execute(&mut *tx)
            .await?;
    }
    configurado(
        &mut tx,
        autor,
        &em,
        "funil",
        id,
        json!({ "acao": "funil_criado", "nome": nome, "etapas": etapas }),
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

async fn funil_ativo(c: &mut SqliteConnection, id: i64) -> Resultado<LinhaFunil> {
    sqlx::query_as(
        "SELECT id, nome, posicao, arquivado_em, rev FROM funil WHERE id = ? AND arquivado_em IS NULL",
    )
    .bind(id)
    .fetch_optional(c)
    .await?
    .ok_or(Erro::NaoEncontrado)
}

/// Renomeia o funil. Sem mudanca, nao grava nada.
pub async fn alterar_funil(b: &Banco, id: i64, f: &AlteraFunil, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = funil_ativo(&mut tx, id).await?;
    if atual.rev != f.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let mut problemas = Vec::new();
    let nome = nome_ok(&mut problemas, "nome", &f.nome);
    if em_uso(&mut tx, Escopo::Funis, &nome, id).await? {
        problemas.push(Problema::novo("nome", "funil.nome_repetido"));
    }
    falhar_se(problemas)?;
    if nome == atual.nome {
        return Ok(());
    }
    sqlx::query("UPDATE funil SET nome = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?")
        .bind(&nome)
        .bind(&em)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    configurado(
        &mut tx,
        autor,
        &em,
        "funil",
        id,
        json!({ "acao": "funil_renomeado", "de": atual.nome, "para": nome }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Arquiva o funil: so' sem negocio aberto e se sobrar outro funil ativo.
pub async fn arquivar_funil(b: &Banco, id: i64, rev: i64, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = funil_ativo(&mut tx, id).await?;
    if atual.rev != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let outros: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM funil WHERE arquivado_em IS NULL AND id <> ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if outros == 0 {
        return Err(Erro::campo("funil", "funil.ultimo"));
    }
    let abertos: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM negocio n JOIN etapa e ON e.id = n.etapa_id
         WHERE e.funil_id = ? AND n.estado = 'aberto' AND n.excluido_em IS NULL",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if abertos > 0 {
        return Err(Erro::campo("funil", "funil.com_negocios"));
    }
    sqlx::query("UPDATE funil SET arquivado_em = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?")
        .bind(&em)
        .bind(&em)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    configurado(
        &mut tx,
        autor,
        &em,
        "funil",
        id,
        json!({ "acao": "funil_arquivado", "nome": atual.nome }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Etapa nova no fim do funil. Devolve o id.
pub async fn nova_etapa(b: &Banco, funil_id: i64, e: &NovaEtapa, autor: &Autor) -> Resultado<i64> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    funil_ativo(&mut tx, funil_id).await?;
    let mut problemas = Vec::new();
    let nome = nome_ok(&mut problemas, "nome", &e.nome);
    if em_uso(&mut tx, Escopo::Etapas(funil_id), &nome, 0).await? {
        problemas.push(Problema::novo("nome", "funil.etapa_repetida"));
    }
    dias_ok(&mut problemas, e.dias_parado);
    falhar_se(problemas)?;
    let posicao: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(posicao) + 1, 0) FROM etapa WHERE funil_id = ? AND arquivada_em IS NULL",
    )
    .bind(funil_id)
    .fetch_one(&mut *tx)
    .await?;
    let id =
        sqlx::query("INSERT INTO etapa (funil_id, nome, posicao, dias_parado) VALUES (?, ?, ?, ?)")
            .bind(funil_id)
            .bind(&nome)
            .bind(posicao)
            .bind(e.dias_parado)
            .execute(&mut *tx)
            .await?
            .last_insert_rowid();
    subir_rev_do_funil(&mut tx, funil_id, &em).await?;
    configurado(
        &mut tx,
        autor,
        &em,
        "etapa",
        id,
        json!({ "acao": "etapa_criada", "nome": nome, "funil_id": funil_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

async fn etapa_viva(c: &mut SqliteConnection, id: i64) -> Resultado<LinhaEtapa> {
    let sql = format!(
        "SELECT {COLUNAS_ETAPA} FROM etapa e WHERE id = ? AND arquivada_em IS NULL
         AND EXISTS (SELECT 1 FROM funil f WHERE f.id = e.funil_id AND f.arquivado_em IS NULL)"
    );
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(Erro::NaoEncontrado)
}

/// Renomeia a etapa e muda o limite de "parado". Sem mudanca, nao grava nada.
pub async fn alterar_etapa(b: &Banco, id: i64, e: &AlteraEtapa, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = etapa_viva(&mut tx, id).await?;
    if atual.rev != e.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let mut problemas = Vec::new();
    let nome = nome_ok(&mut problemas, "nome", &e.nome);
    if em_uso(&mut tx, Escopo::Etapas(atual.funil_id), &nome, id).await? {
        problemas.push(Problema::novo("nome", "funil.etapa_repetida"));
    }
    dias_ok(&mut problemas, e.dias_parado);
    falhar_se(problemas)?;
    if nome == atual.nome && e.dias_parado == atual.dias_parado {
        return Ok(());
    }
    sqlx::query("UPDATE etapa SET nome = ?, dias_parado = ?, rev = rev + 1 WHERE id = ?")
        .bind(&nome)
        .bind(e.dias_parado)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    configurado(
        &mut tx,
        autor,
        &em,
        "etapa",
        id,
        json!({ "acao": "etapa_alterada", "de": atual.nome, "para": nome, "dias_parado": e.dias_parado }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A ordem nova das etapas ativas: a lista tem de ter cada etapa ativa do funil uma vez, e so' elas.
pub async fn ordenar_etapas(
    b: &Banco,
    funil_id: i64,
    o: &OrdemEtapas,
    autor: &Autor,
) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let f = funil_ativo(&mut tx, funil_id).await?;
    if f.rev != o.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let mut ativas: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM etapa WHERE funil_id = ? AND arquivada_em IS NULL ORDER BY id",
    )
    .bind(funil_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut pedidas = o.etapas.clone();
    pedidas.sort_unstable();
    ativas.sort_unstable();
    if pedidas != ativas {
        return Err(Erro::campo("etapas", "funil.ordem_invalida"));
    }
    for (i, id) in o.etapas.iter().enumerate() {
        sqlx::query("UPDATE etapa SET posicao = ? WHERE id = ?")
            .bind(i as i64)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    subir_rev_do_funil(&mut tx, funil_id, &em).await?;
    configurado(
        &mut tx,
        autor,
        &em,
        "funil",
        funil_id,
        json!({ "acao": "etapas_ordenadas", "etapas": o.etapas }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Arquiva a etapa. Com negocio aberto nela, `destino` e' obrigatorio (uma etapa ativa, de qualquer funil) e cada
/// negocio vai para la' com o seu evento. A ultima etapa ativa do funil nao se arquiva.
pub async fn arquivar_etapa(b: &Banco, id: i64, a: &ArquivarEtapa, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = etapa_viva(&mut tx, id).await?;
    if atual.rev != a.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let irmas: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM etapa WHERE funil_id = ? AND arquivada_em IS NULL AND id <> ?",
    )
    .bind(atual.funil_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if irmas == 0 {
        return Err(Erro::campo("etapa", "funil.ultima_etapa"));
    }
    let abertos: Vec<(i64, i64, String)> = sqlx::query_as(
        "SELECT id, pessoa_id, titulo FROM negocio WHERE etapa_id = ? AND estado = 'aberto'
         AND excluido_em IS NULL ORDER BY id",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    if !abertos.is_empty() {
        let destino = match a.destino.filter(|d| *d != id) {
            Some(d) => etapa_ativa(&mut tx, d).await?,
            None if a.destino.is_none() => {
                return Err(Erro::campo("destino", "funil.etapa_com_negocios"))
            }
            None => None,
        };
        let Some((dest, dest_funil)) = destino else {
            return Err(Erro::campo("destino", "funil.destino_invalido"));
        };
        let funil_de: String = sqlx::query_scalar("SELECT nome FROM funil WHERE id = ?")
            .bind(atual.funil_id)
            .fetch_one(&mut *tx)
            .await?;
        for (nid, pessoa_id, titulo) in abertos {
            sqlx::query(
                "UPDATE negocio SET etapa_id = ?, etapa_desde = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?",
            )
            .bind(dest.id)
            .bind(&em)
            .bind(&em)
            .bind(nid)
            .execute(&mut *tx)
            .await?;
            let mut dados = json!({
                "titulo": titulo, "de_id": atual.id, "de": atual.nome, "para_id": dest.id, "para": dest.nome,
            });
            if dest.funil_id != atual.funil_id {
                dados["funil_de"] = Value::from(funil_de.clone());
                dados["funil_para"] = Value::from(dest_funil.clone());
            }
            evento::registrar(
                &mut tx,
                autor,
                &em,
                Novo {
                    tipo: tipo::NEGOCIO_ETAPA,
                    pessoa_id: Some(pessoa_id),
                    alvo: "negocio",
                    alvo_id: Some(nid),
                    dados,
                },
            )
            .await?;
        }
        if dest.funil_id != atual.funil_id {
            subir_rev_do_funil(&mut tx, dest.funil_id, &em).await?;
        }
    }
    sqlx::query("UPDATE etapa SET arquivada_em = ?, rev = rev + 1 WHERE id = ?")
        .bind(&em)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    subir_rev_do_funil(&mut tx, atual.funil_id, &em).await?;
    configurado(
        &mut tx,
        autor,
        &em,
        "etapa",
        id,
        json!({ "acao": "etapa_arquivada", "nome": atual.nome, "destino": a.destino }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Motivo de perda novo, no fim da lista. Devolve o id.
pub async fn criar_motivo(b: &Banco, m: &MotivoEntrada, autor: &Autor) -> Resultado<i64> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let mut problemas = Vec::new();
    let nome = nome_ok(&mut problemas, "nome", &m.nome);
    if em_uso(&mut tx, Escopo::Motivos, &nome, 0).await? {
        problemas.push(Problema::novo("nome", "motivo.nome_repetido"));
    }
    falhar_se(problemas)?;
    let posicao: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(posicao) + 1, 0) FROM motivo_perda")
        .fetch_one(&mut *tx)
        .await?;
    let id = sqlx::query("INSERT INTO motivo_perda (nome, posicao, pede_texto) VALUES (?, ?, ?)")
        .bind(&nome)
        .bind(posicao)
        .bind(i64::from(m.pede_texto))
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    configurado(
        &mut tx,
        autor,
        &em,
        "motivo_perda",
        id,
        json!({ "acao": "motivo_criado", "nome": nome }),
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Altera o motivo (nome, "pede texto", ativo). O ultimo motivo ativo nao se desativa: perder sempre tem motivo.
pub async fn alterar_motivo(b: &Banco, id: i64, m: &MotivoEntrada, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual: (String, i64, i64) =
        sqlx::query_as("SELECT nome, pede_texto, ativo FROM motivo_perda WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Erro::NaoEncontrado)?;
    let mut problemas = Vec::new();
    let nome = nome_ok(&mut problemas, "nome", &m.nome);
    if m.ativo && em_uso(&mut tx, Escopo::Motivos, &nome, id).await? {
        problemas.push(Problema::novo("nome", "motivo.nome_repetido"));
    }
    if !m.ativo && atual.2 == 1 {
        let outros: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM motivo_perda WHERE ativo = 1 AND id <> ?")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        if outros == 0 {
            problemas.push(Problema::novo("ativo", "motivo.ultimo"));
        }
    }
    falhar_se(problemas)?;
    if nome == atual.0 && i64::from(m.pede_texto) == atual.1 && i64::from(m.ativo) == atual.2 {
        return Ok(());
    }
    sqlx::query("UPDATE motivo_perda SET nome = ?, pede_texto = ?, ativo = ? WHERE id = ?")
        .bind(&nome)
        .bind(i64::from(m.pede_texto))
        .bind(i64::from(m.ativo))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    configurado(
        &mut tx,
        autor,
        &em,
        "motivo_perda",
        id,
        json!({ "acao": "motivo_alterado", "nome": nome, "ativo": m.ativo, "pede_texto": m.pede_texto }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use time::macros::date;

    #[test]
    fn mover_ate_e_o_ultimo_dia_antes_de_parar() {
        let entrou = date!(2026 - 12 - 10);
        assert_eq!(mover_ate(entrou, 3), Some(date!(2026 - 12 - 13)));
        assert_eq!(mover_ate(entrou, 0), None);
        // no dia do prazo ainda nao parou; no seguinte, parou
        assert!(!esta_parado(
            (date!(2026 - 12 - 13) - entrou).whole_days(),
            3
        ));
        assert!(esta_parado(
            (date!(2026 - 12 - 14) - entrou).whole_days(),
            3
        ));
    }
}
