// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O painel: os numeros do funil, das tarefas e das pessoas, contados ao vivo.
//!
//! Regras:
//! * o periodo e' de dias da organizacao (o fuso da instalacao) e o anterior e' o MESMO trecho: o mes ate' hoje
//!   contra o mes anterior ate' o mesmo dia (o 31 cai no ultimo dia do mes curto), o mes fechado contra o mes
//!   fechado antes dele, o resto contra o mesmo numero de dias logo antes. Ate' [`DIAS_MAX`] dias, ate' hoje;
//! * percentual sem base nao se inventa: anterior zero com atual diferente de zero = sem variacao; conversao sem
//!   negocio fechado = sem conversao. Tudo em inteiro: centavos e milesimos;
//! * cada bloco e' uma consulta agregada; a que falha derruba o painel com erro, nunca vira zero;
//! * ficha excluida (ou anonimizada, ou mesclada) e negocio excluido nao contam em nada;
//! * "vencida" e "dias sem contato" sao as mesmas regras da tela Hoje e da lista de pessoas;
//! * os numeros de cada pessoa da equipe, lado a lado, so' para quem gerencia;
//! * o historico do funil vem da foto diaria ([`fotografar`]): a mesma conta do bloco do funil, guardada por dia,
//!   etapa e responsavel. O dia que corre e' o funil de agora (o bloco do funil); dia que passou sem foto e' "sem
//!   foto", nunca zero;
//! * o tempo medio de cada etapa e' o das passagens que SAIRAM dela no periodo ([`andamento`]): a que ainda corre nao
//!   entra, porque o numero dela muda a cada dia.

use std::collections::BTreeMap;

use crm360_tipos::painel::{
    BuscaPainel, ContatoPainel, Coorte, EtapaPainel, Fechados, FotoFunil, FunilPainel, Janela,
    Medida, MembroPainel, NovasPainel, OrigemPainel, Painel, PerdaPainel, Periodo, Ponto,
    PontoFunil, TarefasPainel,
};
use crm360_tipos::pessoa::FaixaContato;
use sqlx::{Row, SqliteConnection};
use time::{Date, Duration, Month, OffsetDateTime, Time, UtcOffset};

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::{andamento, pessoa, tarefa, tempo};

/// O periodo mais longo, em dias (contando o primeiro e o ultimo).
pub const DIAS_MAX: i64 = 366;

/// Dias depois do fim do periodo em que a conversao dos negocios abertos nele ja' nao deve mudar muito.
pub const COORTE_DIAS: i64 = 30;

/// Quantas origens aparecem; as demais somam numa linha so'.
pub const ORIGENS_MAX: usize = 8;

/// Ate' quantos dias a serie de pessoas novas e' por dia; acima, por semana.
pub const SERIE_DIARIA_MAX: i64 = 31;

// ------------------------------------------------------------------ regras puras

/// Os dias do periodo e do anterior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Dias {
    de: Date,
    ate: Date,
    anterior_de: Date,
    anterior_ate: Date,
}

impl Dias {
    /// O periodo e o mesmo numero de dias logo antes.
    fn logo_antes(de: Date, ate: Date) -> Self {
        let n = (ate - de).whole_days() + 1;
        Self {
            de,
            ate,
            anterior_de: de - Duration::days(n),
            anterior_ate: de - Duration::days(1),
        }
    }

    fn janela(self) -> Janela {
        Janela {
            de: tempo::data_texto(self.de),
            ate: tempo::data_texto(self.ate),
            anterior_de: tempo::data_texto(self.anterior_de),
            anterior_ate: tempo::data_texto(self.anterior_ate),
        }
    }

    fn quantos(self) -> i64 {
        (self.ate - self.de).whole_days() + 1
    }
}

fn primeiro_do_mes(d: Date) -> Date {
    d.replace_day(1).unwrap_or(d)
}

/// O dia 1 do mes anterior ao de `d`.
fn mes_antes(d: Date) -> Date {
    let (ano, mes) = match d.month() {
        Month::January => (d.year() - 1, Month::December),
        m => (d.year(), m.previous()),
    };
    Date::from_calendar_date(ano, mes, 1).unwrap_or(d)
}

/// O mesmo dia no mes de `primeiro` (dia 1), cortado no ultimo dia dele.
fn mesmo_dia(primeiro: Date, dia: u8) -> Date {
    let ultimo = primeiro.month().length(primeiro.year());
    primeiro.replace_day(dia.min(ultimo)).unwrap_or(primeiro)
}

/// Os dias do pedido, conferidos. `hoje` e' o dia da organizacao.
fn dias(q: &BuscaPainel, hoje: Date) -> Resultado<Dias> {
    let mut problemas = Vec::new();
    if q.periodo != Periodo::Personalizado {
        for (campo, valor) in [("de", &q.de), ("ate", &q.ate)] {
            if !valor.trim().is_empty() {
                problemas.push(Problema::novo(campo, "painel.datas_so_personalizado"));
            }
        }
        if !problemas.is_empty() {
            return Err(Erro::Campos(problemas));
        }
    }
    Ok(match q.periodo {
        Periodo::Hoje => Dias::logo_antes(hoje, hoje),
        Periodo::Dias7 => Dias::logo_antes(hoje - Duration::days(6), hoje),
        Periodo::Dias30 => Dias::logo_antes(hoje - Duration::days(29), hoje),
        Periodo::Mes => {
            let anterior_de = mes_antes(hoje);
            Dias {
                de: primeiro_do_mes(hoje),
                ate: hoje,
                anterior_de,
                anterior_ate: mesmo_dia(anterior_de, hoje.day()),
            }
        }
        Periodo::MesAnterior => {
            let este = primeiro_do_mes(hoje);
            let de = mes_antes(este);
            Dias {
                de,
                ate: este - Duration::days(1),
                anterior_de: mes_antes(de),
                anterior_ate: de - Duration::days(1),
            }
        }
        Periodo::Personalizado => {
            let mut data = |campo: &'static str, texto: &str| {
                let t = texto.trim();
                if t.is_empty() {
                    problemas.push(Problema::novo(campo, "geral.obrigatorio"));
                    return None;
                }
                let d = tempo::data_digitada(t);
                if d.is_none() {
                    problemas.push(Problema::novo(campo, "painel.data_invalida"));
                }
                d
            };
            let (de, ate) = (data("de", &q.de), data("ate", &q.ate));
            let (Some(de), Some(ate)) = (de, ate) else {
                return Err(Erro::Campos(problemas));
            };
            if ate < de {
                return Err(Erro::campo("ate", "painel.periodo_invertido"));
            }
            if ate > hoje {
                return Err(Erro::campo("ate", "painel.periodo_futuro"));
            }
            let d = Dias::logo_antes(de, ate);
            if d.quantos() > DIAS_MAX {
                return Err(Erro::campo("de", "painel.periodo_longo"));
            }
            d
        }
    })
}

/// Os dias do periodo pedido e do anterior, em `hoje` (o dia da organizacao).
pub fn janela(q: &BuscaPainel, hoje: Date) -> Resultado<Janela> {
    dias(q, hoje).map(Dias::janela)
}

/// `a / b` em milesimos, arredondando o meio para longe do zero; `b` zero = `None`.
fn milesimos(a: i128, b: i128) -> Option<i64> {
    if b == 0 {
        return None;
    }
    let (n, d) = (a * 1000, b.abs());
    let n = if b < 0 { -n } else { n };
    let q = (n.abs() + d / 2) / d;
    i64::try_from(if n < 0 { -q } else { q }).ok()
}

/// Quanto `atual` mudou sobre `anterior`, em milesimos. Os dois zero = 0; so' o anterior zero = sem base (`None`).
pub fn variacao(atual: i64, anterior: i64) -> Option<i64> {
    if anterior == 0 {
        return (atual == 0).then_some(0);
    }
    milesimos(
        i128::from(atual) - i128::from(anterior),
        i128::from(anterior),
    )
}

/// `parte / todo` em milesimos; `todo` zero = `None`.
pub fn proporcao(parte: i64, todo: i64) -> Option<i64> {
    milesimos(i128::from(parte), i128::from(todo))
}

fn medida(atual: i64, anterior: i64) -> Medida {
    Medida {
        atual,
        anterior,
        variacao: variacao(atual, anterior),
    }
}

// ------------------------------------------------------------------ consulta

/// O intervalo de instantes do banco de um trecho de dias: do comeco do primeiro ao comeco do dia seguinte ao ultimo.
#[derive(Clone)]
struct Trecho {
    inicio: String,
    fim: String,
}

impl Trecho {
    fn de(de: Date, ate: Date, fuso: UtcOffset) -> Self {
        Self {
            inicio: tempo::inicio_do_dia(de, fuso),
            fim: tempo::inicio_do_dia(ate + Duration::days(1), fuso),
        }
    }
}

/// Filtro comum: a ficha viva (`p`), e o responsavel na coluna dada.
fn viva_e_de(coluna: &str) -> String {
    format!("p.excluido_em IS NULL AND (?1 IS NULL OR {coluna} = ?1)")
}

/// Negocio vivo de ficha viva, do responsavel (`?1`).
fn negocio_vivo() -> String {
    format!(
        "n.excluido_em IS NULL AND {}",
        viva_e_de("n.responsavel_id")
    )
}

const NEGOCIO_E_PESSOA: &str = "FROM negocio n JOIN pessoa p ON p.id = n.pessoa_id";

async fn bloco_funil(
    c: &mut SqliteConnection,
    funil_id: Option<i64>,
    responsavel: Option<i64>,
    hoje: Date,
    fuso: UtcOffset,
) -> Resultado<FunilPainel> {
    let funil: Option<(i64, String)> = match funil_id {
        Some(id) => {
            let f = sqlx::query_as("SELECT id, nome FROM funil WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut *c)
                .await?;
            Some(f.ok_or(Erro::NaoEncontrado)?)
        }
        None => sqlx::query_as(
            "SELECT id, nome FROM funil WHERE arquivado_em IS NULL ORDER BY posicao, id LIMIT 1",
        )
        .fetch_optional(&mut *c)
        .await?,
    };
    let Some((id, nome)) = funil else {
        return Ok(FunilPainel::default());
    };
    // parado: a mesma conta da tela Hoje (dias entre a data local de entrada na etapa e hoje, acima do limite)
    let deslocamento = format!("{:+} minutes", fuso.whole_minutes());
    let sql = format!(
        "SELECT e.id, e.nome, COUNT(n.id), COALESCE(SUM(n.valor_centavos), 0),
                COALESCE(SUM(n.id IS NOT NULL AND e.dias_parado > 0
                             AND julianday(?3) - julianday(date(n.etapa_desde, ?4)) > e.dias_parado), 0)
         FROM etapa e
         LEFT JOIN (SELECT n.id, n.etapa_id, n.valor_centavos, n.etapa_desde {NEGOCIO_E_PESSOA}
                    WHERE n.estado = 'aberto' AND {}) n ON n.etapa_id = e.id
         WHERE e.funil_id = ?2 AND e.arquivada_em IS NULL
         GROUP BY e.id ORDER BY e.posicao, e.id",
        negocio_vivo()
    );
    let linhas = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(responsavel)
        .bind(id)
        .bind(hoje.to_string())
        .bind(&deslocamento)
        .fetch_all(&mut *c)
        .await?;
    Ok(FunilPainel {
        funil_id: Some(id),
        nome,
        etapas: linhas
            .into_iter()
            .map(|r| EtapaPainel {
                etapa_id: r.get(0),
                nome: r.get(1),
                abertos: r.get(2),
                valor_centavos: r.get(3),
                parados: r.get(4),
                tempo: Default::default(),
            })
            .collect(),
    })
}

/// O tempo medio de cada etapa do funil: as passagens que sairam dela no periodo e no anterior.
async fn bloco_tempo(
    c: &mut SqliteConnection,
    funil: &mut FunilPainel,
    responsavel: Option<i64>,
    agora: &Trecho,
    antes: &Trecho,
) -> Resultado<()> {
    if funil.etapas.is_empty() {
        return Ok(());
    }
    let soma = |l: &[(i64, andamento::Trecho)], t: &Trecho| {
        andamento::por_etapa(l.iter().map(|(id, x)| (*id, x)), &t.inicio, &t.fim)
    };
    let a = soma(
        &andamento::sairam(c, responsavel, &agora.inicio, &agora.fim).await?,
        agora,
    );
    let b = soma(
        &andamento::sairam(c, responsavel, &antes.inicio, &antes.fim).await?,
        antes,
    );
    for e in &mut funil.etapas {
        e.tempo = andamento::tempo_da_etapa(a.get(&e.etapa_id), b.get(&e.etapa_id));
    }
    Ok(())
}

/// (ganhos, valor ganho, perdidos, valor perdido) fechados no trecho.
async fn fechados_em(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    t: &Trecho,
) -> Resultado<(i64, i64, i64, i64)> {
    let sql = format!(
        "SELECT COALESCE(SUM(n.estado = 'ganho'), 0),
                COALESCE(SUM(CASE WHEN n.estado = 'ganho' THEN n.valor_centavos END), 0),
                COALESCE(SUM(n.estado = 'perdido'), 0),
                COALESCE(SUM(CASE WHEN n.estado = 'perdido' THEN n.valor_centavos END), 0)
         {NEGOCIO_E_PESSOA}
         WHERE n.estado IN ('ganho', 'perdido') AND n.fechado_em >= ?2 AND n.fechado_em < ?3 AND {}",
        negocio_vivo()
    );
    let r = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(responsavel)
        .bind(&t.inicio)
        .bind(&t.fim)
        .fetch_one(&mut *c)
        .await?;
    Ok((r.get(0), r.get(1), r.get(2), r.get(3)))
}

async fn bloco_fechados(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    agora: &Trecho,
    antes: &Trecho,
) -> Resultado<Fechados> {
    let (g, gv, p, pv) = fechados_em(c, responsavel, agora).await?;
    let (ga, gva, pa, pva) = fechados_em(c, responsavel, antes).await?;
    Ok(Fechados {
        ganhos: medida(g, ga),
        ganhos_valor: medida(gv, gva),
        perdidos: medida(p, pa),
        perdidos_valor: medida(pv, pva),
        conversao: proporcao(g, g + p),
        conversao_anterior: proporcao(ga, ga + pa),
    })
}

async fn bloco_coorte(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    t: &Trecho,
    fim_do_periodo: Date,
    hoje: Date,
) -> Resultado<Coorte> {
    let sql = format!(
        "SELECT COUNT(*), COALESCE(SUM(n.estado = 'ganho'), 0), COALESCE(SUM(n.estado = 'perdido'), 0),
                COALESCE(SUM(n.estado = 'aberto'), 0)
         {NEGOCIO_E_PESSOA} WHERE n.criado_em >= ?2 AND n.criado_em < ?3 AND {}",
        negocio_vivo()
    );
    let r = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(responsavel)
        .bind(&t.inicio)
        .bind(&t.fim)
        .fetch_one(&mut *c)
        .await?;
    let (criados, ganhos, perdidos, abertos): (i64, i64, i64, i64) =
        (r.get(0), r.get(1), r.get(2), r.get(3));
    Ok(Coorte {
        criados,
        ganhos,
        perdidos,
        abertos,
        conversao: proporcao(ganhos, criados),
        madura: abertos == 0 || (hoje - fim_do_periodo).whole_days() >= COORTE_DIAS,
    })
}

async fn bloco_perdas(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    t: &Trecho,
) -> Resultado<Vec<PerdaPainel>> {
    let sql = format!(
        "SELECT m.id, m.nome, COUNT(*), COALESCE(SUM(n.valor_centavos), 0)
         {NEGOCIO_E_PESSOA} JOIN motivo_perda m ON m.id = n.motivo_perda_id
         WHERE n.estado = 'perdido' AND n.fechado_em >= ?2 AND n.fechado_em < ?3 AND {}
         GROUP BY m.id ORDER BY COUNT(*) DESC, SUM(n.valor_centavos) DESC, m.posicao, m.id",
        negocio_vivo()
    );
    let linhas = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(responsavel)
        .bind(&t.inicio)
        .bind(&t.fim)
        .fetch_all(&mut *c)
        .await?;
    Ok(linhas
        .into_iter()
        .map(|r| PerdaPainel {
            motivo_id: r.get(0),
            nome: r.get(1),
            negocios: r.get(2),
            valor_centavos: r.get(3),
        })
        .collect())
}

/// As tarefas abertas que venceram, por responsavel, e quantas sao de hoje e ainda nao venceram. De dias que
/// passaram conta o banco; as de hoje passam pela regra de [`tarefa::atrasada`] (a hora marcada).
async fn tarefas_abertas(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    hoje: Date,
    hora: Time,
) -> Resultado<(BTreeMap<i64, i64>, i64)> {
    let viva = tarefa::VIVA;
    let de = "FROM tarefa t LEFT JOIN pessoa p ON p.id = t.pessoa_id";
    let onde = format!("{viva} AND t.estado = 'aberta' AND (?1 IS NULL OR t.responsavel_id = ?1)");
    let dia = hoje.to_string();
    let antigas: Vec<(i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.responsavel_id, COUNT(*) {de} WHERE {onde} AND t.dia < ?2 GROUP BY t.responsavel_id"
    )))
    .bind(responsavel)
    .bind(&dia)
    .fetch_all(&mut *c)
    .await?;
    let de_hoje: Vec<(i64, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.responsavel_id, t.dia, t.hora {de} WHERE {onde} AND t.dia = ?2"
    )))
    .bind(responsavel)
    .bind(&dia)
    .fetch_all(&mut *c)
    .await?;
    let mut vencidas: BTreeMap<i64, i64> = antigas.into_iter().collect();
    let mut pendentes_hoje = 0;
    for (u, d, h) in de_hoje {
        if tarefa::atrasada(&d, &h, hoje, hora) {
            *vencidas.entry(u).or_default() += 1;
        } else {
            pendentes_hoje += 1;
        }
    }
    Ok((vencidas, pendentes_hoje))
}

async fn feitas_em(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    t: &Trecho,
) -> Resultado<i64> {
    let sql = format!(
        "SELECT COUNT(*) FROM tarefa t LEFT JOIN pessoa p ON p.id = t.pessoa_id
         WHERE {} AND t.estado = 'feita' AND t.concluida_em >= ?2 AND t.concluida_em < ?3
           AND (?1 IS NULL OR t.responsavel_id = ?1)",
        tarefa::VIVA
    );
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(responsavel)
        .bind(&t.inicio)
        .bind(&t.fim)
        .fetch_one(&mut *c)
        .await?)
}

async fn bloco_contato(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    hoje: Date,
    fuso: UtcOffset,
) -> Resultado<ContatoPainel> {
    let sql = format!(
        "SELECT {} FROM pessoa p WHERE p.estagio IN ({}) AND {}",
        pessoa::sql_ultimo_contato(),
        pessoa::ACOMPANHADAS,
        viva_e_de("p.responsavel_id")
    );
    let ultimos: Vec<Option<String>> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(responsavel)
        .fetch_all(&mut *c)
        .await?;
    let mut f = ContatoPainel::default();
    for u in ultimos {
        *match FaixaContato::de(pessoa::dias_sem_contato(u.as_deref(), hoje, fuso)) {
            FaixaContato::Ate7 => &mut f.ate_7,
            FaixaContato::De8a30 => &mut f.de_8_a_30,
            FaixaContato::De31a90 => &mut f.de_31_a_90,
            FaixaContato::MaisDe90 => &mut f.mais_de_90,
            FaixaContato::Nunca => &mut f.nunca,
        } += 1;
    }
    Ok(f)
}

async fn bloco_origens(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    t: &Trecho,
) -> Resultado<Vec<OrigemPainel>> {
    let novas: Vec<(String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.origem, COUNT(*) FROM pessoa p WHERE p.criado_em >= ?2 AND p.criado_em < ?3 AND {}
         GROUP BY p.origem",
        viva_e_de("p.responsavel_id")
    )))
    .bind(responsavel)
    .bind(&t.inicio)
    .bind(&t.fim)
    .fetch_all(&mut *c)
    .await?;
    let ganhos: Vec<(String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.origem, COUNT(*) {NEGOCIO_E_PESSOA}
         WHERE n.estado = 'ganho' AND n.fechado_em >= ?2 AND n.fechado_em < ?3 AND {}
         GROUP BY p.origem",
        negocio_vivo()
    )))
    .bind(responsavel)
    .bind(&t.inicio)
    .bind(&t.fim)
    .fetch_all(&mut *c)
    .await?;
    let mut por: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for (o, n) in novas {
        por.entry(o).or_default().0 += n;
    }
    for (o, n) in ganhos {
        por.entry(o).or_default().1 += n;
    }
    let mut linhas: Vec<OrigemPainel> = por
        .into_iter()
        .map(|(origem, (novas, ganhos))| OrigemPainel {
            origem,
            outras: false,
            novas,
            ganhos,
        })
        .collect();
    linhas.sort_by(|a, b| {
        b.novas
            .cmp(&a.novas)
            .then(b.ganhos.cmp(&a.ganhos))
            .then(a.origem.cmp(&b.origem))
    });
    if linhas.len() > ORIGENS_MAX {
        let resto = linhas.split_off(ORIGENS_MAX);
        linhas.push(OrigemPainel {
            origem: String::new(),
            outras: true,
            novas: resto.iter().map(|o| o.novas).sum(),
            ganhos: resto.iter().map(|o| o.ganhos).sum(),
        });
    }
    Ok(linhas)
}

async fn novas_em(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    t: &Trecho,
) -> Resultado<i64> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM pessoa p WHERE p.criado_em >= ?2 AND p.criado_em < ?3 AND {}",
        viva_e_de("p.responsavel_id")
    )))
    .bind(responsavel)
    .bind(&t.inicio)
    .bind(&t.fim)
    .fetch_one(&mut *c)
    .await?)
}

async fn bloco_novas(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    d: Dias,
    agora: &Trecho,
    antes: &Trecho,
    fuso: UtcOffset,
) -> Resultado<NovasPainel> {
    let total = medida(
        novas_em(c, responsavel, agora).await?,
        novas_em(c, responsavel, antes).await?,
    );
    let deslocamento = format!("{:+} minutes", fuso.whole_minutes());
    let por_dia: Vec<(String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT date(p.criado_em, ?4), COUNT(*) FROM pessoa p
         WHERE p.criado_em >= ?2 AND p.criado_em < ?3 AND {} GROUP BY 1",
        viva_e_de("p.responsavel_id")
    )))
    .bind(responsavel)
    .bind(&agora.inicio)
    .bind(&agora.fim)
    .bind(&deslocamento)
    .fetch_all(&mut *c)
    .await?;
    let por_semana = d.quantos() > SERIE_DIARIA_MAX;
    let passo = if por_semana { 7 } else { 1 };
    let pontos = (d.quantos() + passo - 1) / passo;
    let mut serie: Vec<Ponto> = (0..pontos)
        .map(|i| Ponto {
            dia: tempo::data_texto(d.de + Duration::days(i * passo)),
            valor: 0,
        })
        .collect();
    for (dia, n) in por_dia {
        let Some(dia) = tempo::ler_data(&dia) else {
            continue;
        };
        let i = (dia - d.de).whole_days() / passo;
        if let Some(p) = usize::try_from(i).ok().and_then(|i| serie.get_mut(i)) {
            p.valor += n;
        }
    }
    Ok(NovasPainel {
        total,
        por_semana,
        serie,
    })
}

async fn bloco_equipe(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    t: &Trecho,
    vencidas: &BTreeMap<i64, i64>,
) -> Resultado<Vec<MembroPainel>> {
    let abertos: Vec<(Option<i64>, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT n.responsavel_id, COUNT(*) {NEGOCIO_E_PESSOA} WHERE n.estado = 'aberto' AND {}
         GROUP BY n.responsavel_id",
        negocio_vivo()
    )))
    .bind(responsavel)
    .fetch_all(&mut *c)
    .await?;
    let fechados: Vec<(Option<i64>, i64, i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT n.responsavel_id, COALESCE(SUM(n.estado = 'ganho'), 0),
                COALESCE(SUM(CASE WHEN n.estado = 'ganho' THEN n.valor_centavos END), 0),
                COALESCE(SUM(n.estado = 'perdido'), 0)
         {NEGOCIO_E_PESSOA}
         WHERE n.estado IN ('ganho', 'perdido') AND n.fechado_em >= ?2 AND n.fechado_em < ?3 AND {}
         GROUP BY n.responsavel_id",
        negocio_vivo()
    )))
    .bind(responsavel)
    .bind(&t.inicio)
    .bind(&t.fim)
    .fetch_all(&mut *c)
    .await?;
    let mut por: BTreeMap<Option<i64>, MembroPainel> = BTreeMap::new();
    // quem trabalha a carteira aparece mesmo zerado; quem so' consulta, ou ja' saiu, so' com numero
    let ativos: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, nome FROM usuario WHERE ativo = 1 AND perfil <> 'consulta' AND (?1 IS NULL OR id = ?1)",
    )
    .bind(responsavel)
    .fetch_all(&mut *c)
    .await?;
    for (id, _) in &ativos {
        por.entry(Some(*id)).or_default();
    }
    for (u, n) in abertos {
        por.entry(u).or_default().abertos = n;
    }
    for (u, g, gv, p) in fechados {
        let m = por.entry(u).or_default();
        m.ganhos = g;
        m.ganhos_valor = gv;
        m.perdidos = p;
    }
    for (u, n) in vencidas {
        por.entry(Some(*u)).or_default().tarefas_vencidas = *n;
    }
    // nomes de quem tem numero mas nao esta ativo
    let nomes: BTreeMap<i64, String> = {
        let mut m: BTreeMap<i64, String> = ativos.into_iter().collect();
        let faltam: Vec<i64> = por
            .keys()
            .flatten()
            .filter(|id| !m.contains_key(id))
            .copied()
            .collect();
        for id in faltam {
            let nome: Option<String> = sqlx::query_scalar("SELECT nome FROM usuario WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut *c)
                .await?;
            m.insert(id, nome.unwrap_or_default());
        }
        m
    };
    let mut linhas: Vec<MembroPainel> = por
        .into_iter()
        .filter(|(u, m)| u.is_some() || m.abertos + m.ganhos + m.perdidos + m.tarefas_vencidas > 0)
        .map(|(u, mut m)| {
            m.usuario_id = u;
            m.nome = u.and_then(|id| nomes.get(&id).cloned()).unwrap_or_default();
            m
        })
        .collect();
    linhas.sort_by(|a, b| {
        a.usuario_id
            .is_none()
            .cmp(&b.usuario_id.is_none())
            .then(b.ganhos_valor.cmp(&a.ganhos_valor))
            .then(b.ganhos.cmp(&a.ganhos))
            .then(b.abertos.cmp(&a.abertos))
            .then(a.nome.cmp(&b.nome))
    });
    Ok(linhas)
}

/// Tira a foto do funil no dia da organizacao de `agora`: abertos, valor e parados por etapa ativa e responsavel, a
/// mesma conta do bloco do funil (ficha e negocio vivos). A foto do mesmo dia e' trocada (a ultima do dia fica).
/// Devolve o dia.
pub async fn fotografar(b: &Banco, agora: OffsetDateTime) -> Resultado<String> {
    let fuso = b.fuso();
    let hoje = tempo::data_local(agora, fuso);
    let dia = tempo::data_texto(hoje);
    let deslocamento = format!("{:+} minutes", fuso.whole_minutes());
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("DELETE FROM painel_dia WHERE dia = ?")
        .bind(&dia)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO painel_foto (dia, tirada_em) VALUES (?1, ?2)
         ON CONFLICT (dia) DO UPDATE SET tirada_em = excluded.tirada_em",
    )
    .bind(&dia)
    .bind(tempo::texto(agora))
    .execute(&mut *tx)
    .await?;
    // parado: a conta do bloco do funil, com o dia da foto no lugar de hoje
    let sql = format!(
        "INSERT INTO painel_dia (dia, funil_id, etapa_id, responsavel_id, abertos, valor_centavos, parados)
         SELECT ?1, e.funil_id, e.id, n.responsavel_id, COUNT(*), COALESCE(SUM(n.valor_centavos), 0),
                COALESCE(SUM(e.dias_parado > 0
                             AND julianday(?2) - julianday(date(n.etapa_desde, ?3)) > e.dias_parado), 0)
         {NEGOCIO_E_PESSOA} JOIN etapa e ON e.id = n.etapa_id
         WHERE n.estado = 'aberto' AND n.excluido_em IS NULL AND p.excluido_em IS NULL AND e.arquivada_em IS NULL
           AND n.exemplo = 0
         GROUP BY e.id, n.responsavel_id"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&dia)
        .bind(hoje.to_string())
        .bind(&deslocamento)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(dia)
}

/// O funil `funil_id` em cada dia de `de` a `ate`, pelas fotos; so' do responsavel `?` quando pedido.
async fn bloco_historico(
    c: &mut SqliteConnection,
    funil_id: Option<i64>,
    responsavel: Option<i64>,
    de: Date,
    ate: Date,
) -> Resultado<Vec<PontoFunil>> {
    let Some(funil_id) = funil_id else {
        return Ok(Vec::new());
    };
    let linhas = sqlx::query(
        "SELECT f.dia, COALESCE(SUM(x.abertos), 0), COALESCE(SUM(x.valor_centavos), 0), COALESCE(SUM(x.parados), 0)
         FROM painel_foto f
         LEFT JOIN painel_dia x ON x.dia = f.dia AND x.funil_id = ?1 AND (?2 IS NULL OR x.responsavel_id = ?2)
         WHERE f.dia BETWEEN ?3 AND ?4
         GROUP BY f.dia",
    )
    .bind(funil_id)
    .bind(responsavel)
    .bind(tempo::data_texto(de))
    .bind(tempo::data_texto(ate))
    .fetch_all(&mut *c)
    .await?;
    let mut fotos: BTreeMap<String, FotoFunil> = linhas
        .into_iter()
        .map(|r| {
            (
                r.get(0),
                FotoFunil {
                    abertos: r.get(1),
                    valor_centavos: r.get(2),
                    parados: r.get(3),
                },
            )
        })
        .collect();
    let mut pontos = Vec::new();
    let mut d = de;
    while d <= ate {
        let dia = tempo::data_texto(d);
        let foto = fotos.remove(&dia);
        pontos.push(PontoFunil { dia, foto });
        d += Duration::days(1);
    }
    Ok(pontos)
}

/// O painel do periodo pedido. `equipe` = quem pede compara as pessoas da equipe (o bloco `equipe`).
pub async fn ler(
    b: &Banco,
    q: &BuscaPainel,
    equipe: bool,
    agora: OffsetDateTime,
) -> Resultado<Painel> {
    let fuso = b.fuso();
    let (hoje, hora) = tarefa::local(agora, fuso);
    let d = dias(q, hoje)?;
    let periodo = Trecho::de(d.de, d.ate, fuso);
    let anterior = Trecho::de(d.anterior_de, d.anterior_ate, fuso);
    let r = q.responsavel_id;
    // uma transacao de leitura: os blocos leem a mesma foto do banco (WAL), e um negocio fechado no meio da
    // conta nao cai em dois blocos nem em nenhum
    let mut leitura = b.pool().begin().await?;
    let c: &mut SqliteConnection = &mut leitura;
    let mut funil = bloco_funil(c, q.funil_id, r, hoje, fuso).await?;
    bloco_tempo(c, &mut funil, r, &periodo, &anterior).await?;
    let mut historico = bloco_historico(c, funil.funil_id, r, d.de, d.ate).await?;
    // o dia que corre e' o funil de agora: a foto dele so' fica quando o dia acaba
    if d.ate == hoje {
        if let Some(ultimo) = historico.last_mut() {
            let e = &funil.etapas;
            ultimo.foto = Some(FotoFunil {
                abertos: e.iter().map(|x| x.abertos).sum(),
                valor_centavos: e.iter().map(|x| x.valor_centavos).sum(),
                parados: e.iter().map(|x| x.parados).sum(),
            });
        }
    }
    let fechados = bloco_fechados(c, r, &periodo, &anterior).await?;
    let coorte = bloco_coorte(c, r, &periodo, d.ate, hoje).await?;
    let perdas = bloco_perdas(c, r, &periodo).await?;
    let (vencidas, pendentes_hoje) = tarefas_abertas(c, r, hoje, hora).await?;
    let tarefas = TarefasPainel {
        vencidas: vencidas.values().sum(),
        hoje: pendentes_hoje,
        feitas: medida(
            feitas_em(c, r, &periodo).await?,
            feitas_em(c, r, &anterior).await?,
        ),
    };
    let contato = bloco_contato(c, r, hoje, fuso).await?;
    let origens = bloco_origens(c, r, &periodo).await?;
    let novas = bloco_novas(c, r, d, &periodo, &anterior, fuso).await?;
    let equipe_linhas = if equipe {
        bloco_equipe(c, r, &periodo, &vencidas).await?
    } else {
        Vec::new()
    };
    let painel = Painel {
        janela: d.janela(),
        funil,
        fechados,
        coorte,
        perdas,
        tarefas,
        contato,
        origens,
        novas,
        equipe_visivel: equipe,
        equipe: equipe_linhas,
        historico,
    };
    leitura.commit().await?;
    Ok(painel)
}
