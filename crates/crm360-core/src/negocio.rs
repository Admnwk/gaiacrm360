// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Negocio: abrir, alterar, mudar de etapa, ganhar, perder, reabrir e excluir.
//!
//! Regras:
//! * toda mudanca leva a revisao que a tela carregou; outra gravacao no meio e' conflito e nada muda;
//! * so' o negocio aberto muda de etapa; ganhar e perder fecham, reabrir volta para a etapa em que estava (ou, se
//!   ela foi arquivada, para a primeira ativa do mesmo funil);
//! * perder exige um motivo ativo da lista, e o texto quando o motivo pede;
//! * a etapa de destino pode ser de outro funil: o evento guarda os dois funis;
//! * o responsavel e' um usuario ativo, conferido so' quando muda (o usuario que saiu continua nos negocios dele);
//! * negocio de ficha excluida nao aparece nem muda;
//! * cada mudanca grava o seu evento na linha do tempo da pessoa, na mesma transacao, e acerta o estagio dela
//!   ([`estagio_apos`]).

use crm360_tipos::campo::AlvoCampo;
use crm360_tipos::negocio::{
    AlteraNegocio, BuscaNegocios, EstadoNegocio, ListaNegocios, Mover, Negocio, NegocioLinha,
    NovoNegocio, Perder,
};
use crm360_tipos::pessoa::{Estagio, Gravado};
use serde_json::{json, Value};
use sqlx::{Row, SqliteConnection};
use time::OffsetDateTime;

use crate::banco::Banco;
use crate::campo::{self, Obrigatorio};
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, tipo, Autor, Novo};
use crate::funil::{self, dias_na_etapa, esta_parado};
use crate::{andamento, tempo, texto};

/// Tamanhos maximos, em caracteres.
const TITULO_MAX: usize = 200;
const MOTIVO_TEXTO_MAX: usize = 500;
/// Valor maximo, em centavos (R$ 10 bilhoes): a soma de um milhao de negocios ainda cabe em 64 bits.
pub const VALOR_MAX: i64 = 1_000_000_000_000;

// ------------------------------------------------------------------ estagio da pessoa

/// O estagio da pessoa depois de uma mudanca nos negocios dela.
///
/// * com negocio ganho, e' cliente;
/// * com negocio aberto, esta em negociacao (o cliente marcado a mao continua cliente);
/// * sem aberto nem ganho, quem estava em negociacao volta a interessado;
/// * `desfez_ganho` (reabriu ou excluiu o ganho): sem outro ganho, o cliente deixa de ser cliente.
///
/// Fora disso, o estagio fica como esta (inclusive o inativo que so' perdeu).
pub fn estagio_apos(atual: Estagio, abertos: i64, ganhos: i64, desfez_ganho: bool) -> Estagio {
    if ganhos > 0 {
        return Estagio::Cliente;
    }
    let deixa_de_ser_cliente = desfez_ganho && atual == Estagio::Cliente;
    if abertos > 0 {
        if atual == Estagio::Cliente && !deixa_de_ser_cliente {
            return Estagio::Cliente;
        }
        return Estagio::EmNegociacao;
    }
    if atual == Estagio::EmNegociacao || deixa_de_ser_cliente {
        return Estagio::Interessado;
    }
    atual
}

/// Recalcula o estagio da pessoa pelos negocios dela; se mudou, grava e registra o evento.
async fn acertar_estagio(
    c: &mut SqliteConnection,
    pessoa_id: i64,
    desfez_ganho: bool,
    autor: &Autor,
    em: &str,
) -> Resultado<()> {
    let atual: Option<String> =
        sqlx::query_scalar("SELECT estagio FROM pessoa WHERE id = ? AND excluido_em IS NULL")
            .bind(pessoa_id)
            .fetch_optional(&mut *c)
            .await?;
    let Some(atual) = atual.and_then(|e| Estagio::do_codigo(&e)) else {
        return Ok(());
    };
    let (abertos, ganhos): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(estado = 'aberto'), 0), COALESCE(SUM(estado = 'ganho'), 0)
         FROM negocio WHERE pessoa_id = ? AND excluido_em IS NULL",
    )
    .bind(pessoa_id)
    .fetch_one(&mut *c)
    .await?;
    let novo = estagio_apos(atual, abertos, ganhos, desfez_ganho);
    if novo == atual {
        return Ok(());
    }
    sqlx::query("UPDATE pessoa SET estagio = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?")
        .bind(novo.codigo())
        .bind(em)
        .bind(pessoa_id)
        .execute(&mut *c)
        .await?;
    evento::registrar(
        c,
        autor,
        em,
        Novo::de_pessoa(
            tipo::PESSOA_ESTAGIO,
            pessoa_id,
            json!({ "de": atual.codigo(), "para": novo.codigo(), "por": "negocio" }),
        ),
    )
    .await?;
    Ok(())
}

// ------------------------------------------------------------------ leitura

#[derive(sqlx::FromRow)]
struct Linha {
    id: i64,
    pessoa_id: i64,
    pessoa_nome: String,
    funil_id: i64,
    funil_nome: String,
    etapa_id: i64,
    etapa_nome: String,
    dias_parado: i64,
    titulo: String,
    valor_centavos: i64,
    previsao: String,
    responsavel_id: Option<i64>,
    responsavel_nome: String,
    estado: String,
    motivo_perda_id: Option<i64>,
    motivo_perda: String,
    motivo_texto: String,
    fechado_em: Option<String>,
    etapa_desde: String,
    rev: i64,
    criado_em: String,
    exemplo: i64,
}

const SELECAO: &str = "SELECT n.id, n.pessoa_id, p.nome AS pessoa_nome, e.funil_id, f.nome AS funil_nome,
        n.etapa_id, e.nome AS etapa_nome, e.dias_parado, n.titulo, n.valor_centavos, n.previsao, n.responsavel_id,
        COALESCE(u.nome, '') AS responsavel_nome, n.estado, n.motivo_perda_id, COALESCE(m.nome, '') AS motivo_perda,
        n.motivo_texto, n.fechado_em, n.etapa_desde, n.rev, n.criado_em, n.exemplo
    FROM negocio n
    JOIN pessoa p ON p.id = n.pessoa_id
    JOIN etapa e ON e.id = n.etapa_id
    JOIN funil f ON f.id = e.funil_id
    LEFT JOIN usuario u ON u.id = n.responsavel_id
    LEFT JOIN motivo_perda m ON m.id = n.motivo_perda_id";

impl Linha {
    fn negocio(self, agora: OffsetDateTime, fuso: time::UtcOffset) -> Negocio {
        let estado = EstadoNegocio::do_codigo(&self.estado).unwrap_or_default();
        let dias = dias_na_etapa(&self.etapa_desde, agora, fuso);
        Negocio {
            id: self.id,
            pessoa_id: self.pessoa_id,
            pessoa_nome: self.pessoa_nome,
            funil_id: self.funil_id,
            funil_nome: self.funil_nome,
            etapa_id: self.etapa_id,
            etapa_nome: self.etapa_nome,
            titulo: self.titulo,
            valor_centavos: self.valor_centavos,
            previsao: self.previsao,
            responsavel_id: self.responsavel_id,
            responsavel_nome: self.responsavel_nome,
            estado,
            motivo_perda_id: self.motivo_perda_id,
            motivo_perda: self.motivo_perda,
            motivo_texto: self.motivo_texto,
            fechado_em: self.fechado_em,
            etapa_desde: self.etapa_desde,
            dias_na_etapa: dias,
            parado: estado == EstadoNegocio::Aberto && esta_parado(dias, self.dias_parado),
            rev: self.rev,
            criado_em: self.criado_em,
            campos: Vec::new(),
            exemplo: self.exemplo != 0,
        }
    }
}

/// O negocio vivo, de ficha viva.
async fn vivo(c: &mut SqliteConnection, id: i64) -> Resultado<Linha> {
    let sql =
        format!("{SELECAO} WHERE n.id = ? AND n.excluido_em IS NULL AND p.excluido_em IS NULL");
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(Erro::NaoEncontrado)
}

/// O negocio, com os campos customizados (inteiros: a rota passa [`crate::mascara::negocio`] para quem nao ve dado
/// pessoal). `agora` define o "hoje" dos dias na etapa (no fuso da organizacao).
pub async fn por_id(b: &Banco, id: i64, agora: OffsetDateTime) -> Resultado<Negocio> {
    let mut c = b.pool().acquire().await?;
    let mut n = vivo(&mut c, id).await?.negocio(agora, b.fuso());
    n.campos = campo::do_negocio(&mut c, id).await?;
    Ok(n)
}

/// A lista de negocios vivos de fichas vivas, do mais novo para o mais antigo, com filtro e cursor. `quantidade` e
/// `total_centavos` contam tudo que o filtro pega. "Parado" e' a conta do quadro e do painel (dias entre a data
/// local de entrada na etapa e hoje, acima do limite da etapa), so' nos abertos.
pub async fn listar(
    b: &Banco,
    q: &BuscaNegocios,
    agora: OffsetDateTime,
) -> Resultado<ListaNegocios> {
    let fuso = b.fuso();
    if q.sem_responsavel && q.responsavel_id.is_some() {
        return Err(Erro::campo("sem_responsavel", "negocio.responsavel_duplo"));
    }
    let datas = |de: (&'static str, &str), ate: (&'static str, &str)| {
        tempo::intervalo_de_dias(
            de,
            ate,
            ("negocio.data_invalida", "negocio.periodo_invertido"),
            fuso,
        )
    };
    let fechado = datas(
        ("fechado_de", &q.fechado_de),
        ("fechado_ate", &q.fechado_ate),
    );
    let criado = datas(("criado_de", &q.criado_de), ("criado_ate", &q.criado_ate));
    let saiu = datas(("saiu_de", &q.saiu_de), ("saiu_ate", &q.saiu_ate));
    let (fechado, criado, saiu) = match (fechado, criado, saiu) {
        (Ok(f), Ok(c), Ok(s)) => (f, c, s),
        (f, c, s) => {
            let mut problemas = Vec::new();
            for r in [f.err(), c.err(), s.err()].into_iter().flatten() {
                match r {
                    Erro::Campos(p) => problemas.extend(p),
                    outro => return Err(outro),
                }
            }
            return Err(Erro::Campos(problemas));
        }
    };
    let limite = if q.limite <= 0 { 50 } else { q.limite.min(200) };
    let hoje = tempo::data_local(agora, fuso);
    let mut onde = vec![
        "n.excluido_em IS NULL".to_string(),
        "p.excluido_em IS NULL".to_string(),
    ];
    let mut binds: Vec<Valor> = Vec::new();
    if let Some(e) = q.estado {
        onde.push("n.estado = ?".into());
        binds.push(Valor::Texto(e.codigo().into()));
    }
    for (coluna, id) in [
        ("e.funil_id", q.funil_id),
        ("n.etapa_id", q.etapa_id),
        ("n.motivo_perda_id", q.motivo_perda_id),
        ("n.responsavel_id", q.responsavel_id),
    ] {
        if let Some(id) = id {
            onde.push(format!("{coluna} = ?"));
            binds.push(Valor::Inteiro(id));
        }
    }
    for (sql, valor) in [
        ("n.fechado_em >= ?", fechado.0),
        ("n.fechado_em < ?", fechado.1),
        ("n.criado_em >= ?", criado.0),
        ("n.criado_em < ?", criado.1),
    ] {
        if let Some(v) = valor {
            onde.push(sql.into());
            binds.push(Valor::Texto(v));
        }
    }
    if q.sem_responsavel {
        onde.push("n.responsavel_id IS NULL".into());
    }
    if q.parado {
        // a conta do painel: dias entre a data local de entrada na etapa e hoje, acima do limite da etapa
        onde.push(
            "n.estado = 'aberto' AND e.dias_parado > 0
             AND julianday(?) - julianday(date(n.etapa_desde, ?)) > e.dias_parado"
                .into(),
        );
        binds.push(Valor::Texto(hoje.to_string()));
        binds.push(Valor::Texto(format!("{:+} minutes", fuso.whole_minutes())));
    }
    let mut c = b.pool().acquire().await?;
    if q.saiu_etapa_id.is_some() || saiu.0.is_some() || saiu.1.is_some() {
        // a conta do tempo medio do painel: os negocios com passagem que saiu da etapa no periodo
        let ids = andamento::ids_que_sairam(
            &mut c,
            q.saiu_etapa_id,
            saiu.0.as_deref().unwrap_or(""),
            saiu.1.as_deref().unwrap_or("~"),
        )
        .await?;
        // num parametro so': a lista cresce com o periodo, e o texto do SQL tem teto
        onde.push("n.id IN (SELECT value FROM json_each(?))".into());
        binds.push(Valor::Texto(serde_json::to_string(&ids)?));
    }
    let onde = onde.join(" AND ");
    let base =
        "FROM negocio n JOIN pessoa p ON p.id = n.pessoa_id JOIN etapa e ON e.id = n.etapa_id";
    let mut contar = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*), COALESCE(SUM(n.valor_centavos), 0) {base} WHERE {onde}"
    )));
    for v in &binds {
        contar = match v {
            Valor::Texto(t) => contar.bind(t.clone()),
            Valor::Inteiro(i) => contar.bind(*i),
        };
    }
    let r = contar.fetch_one(&mut *c).await?;
    let (quantidade, total_centavos): (i64, i64) = (r.get(0), r.get(1));
    let cursor = if q.antes_de.is_some() {
        " AND n.id < ?"
    } else {
        ""
    };
    let mut ler = sqlx::query_as::<_, Linha>(sqlx::AssertSqlSafe(format!(
        "{SELECAO} WHERE {onde}{cursor} ORDER BY n.id DESC LIMIT ?"
    )));
    for v in &binds {
        ler = match v {
            Valor::Texto(t) => ler.bind(t.clone()),
            Valor::Inteiro(i) => ler.bind(*i),
        };
    }
    if let Some(a) = q.antes_de {
        ler = ler.bind(a);
    }
    let linhas = ler.bind(limite + 1).fetch_all(&mut *c).await?;
    let mais = linhas.len() as i64 > limite;
    let itens: Vec<NegocioLinha> = linhas
        .into_iter()
        .take(limite as usize)
        .map(|l| {
            let n = l.negocio(agora, fuso);
            NegocioLinha {
                id: n.id,
                titulo: n.titulo,
                pessoa_id: n.pessoa_id,
                pessoa_nome: n.pessoa_nome,
                funil_nome: n.funil_nome,
                etapa_nome: n.etapa_nome,
                estado: n.estado,
                valor_centavos: n.valor_centavos,
                responsavel_id: n.responsavel_id,
                responsavel_nome: n.responsavel_nome,
                motivo_perda: n.motivo_perda,
                criado_em: n.criado_em,
                fechado_em: n.fechado_em,
                dias_na_etapa: n.dias_na_etapa,
                parado: n.parado,
                exemplo: n.exemplo,
            }
        })
        .collect();
    let proxima = if mais {
        itens.last().map(|n| n.id)
    } else {
        None
    };
    Ok(ListaNegocios {
        itens,
        proxima,
        quantidade,
        total_centavos,
    })
}

enum Valor {
    Texto(String),
    Inteiro(i64),
}

/// Os negocios da pessoa: os abertos primeiro (do mais antigo na etapa), depois os fechados (do mais recente).
pub async fn da_pessoa(
    b: &Banco,
    pessoa_id: i64,
    agora: OffsetDateTime,
) -> Resultado<Vec<Negocio>> {
    let sql = format!(
        "{SELECAO} WHERE n.pessoa_id = ? AND n.excluido_em IS NULL AND p.excluido_em IS NULL
         ORDER BY n.estado <> 'aberto', CASE WHEN n.estado = 'aberto' THEN n.etapa_desde END,
                  n.fechado_em DESC, n.id DESC
         LIMIT 100"
    );
    let mut c = b.pool().acquire().await?;
    let linhas: Vec<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(pessoa_id)
        .fetch_all(&mut *c)
        .await?;
    let ids: Vec<i64> = linhas.iter().map(|l| l.id).collect();
    let mut campos = campo::dos_negocios_da_pessoa(&mut c, pessoa_id, &ids).await?;
    Ok(linhas
        .into_iter()
        .map(|l| {
            let id = l.id;
            let mut n = l.negocio(agora, b.fuso());
            n.campos = campos.remove(&id).unwrap_or_default();
            n
        })
        .collect())
}

// ------------------------------------------------------------------ gravar

/// Titulo, valor e previsao conferidos.
struct Dados {
    titulo: String,
    valor_centavos: i64,
    previsao: String,
    responsavel_id: Option<i64>,
}

fn limpar(
    titulo: &str,
    valor: i64,
    previsao: &str,
    responsavel_id: Option<i64>,
    problemas: &mut Vec<Problema>,
) -> Dados {
    let titulo = texto::espacos_simples(titulo);
    if titulo.is_empty() {
        problemas.push(Problema::novo("titulo", "geral.obrigatorio"));
    } else if titulo.chars().count() > TITULO_MAX {
        problemas.push(Problema::novo("titulo", "geral.muito_longo"));
    }
    if !(0..=VALOR_MAX).contains(&valor) {
        problemas.push(Problema::novo("valor_centavos", "negocio.valor_invalido"));
    }
    let previsao = previsao.trim().to_string();
    if !previsao.is_empty() && tempo::data_digitada(&previsao).is_none() {
        problemas.push(Problema::novo("previsao", "negocio.previsao_invalida"));
    }
    Dados {
        titulo,
        valor_centavos: valor,
        previsao,
        responsavel_id,
    }
}

async fn conferir_responsavel(
    c: &mut SqliteConnection,
    responsavel: Option<i64>,
    gravado: Option<i64>,
    problemas: &mut Vec<Problema>,
) -> Resultado<()> {
    if let Some(u) = responsavel.filter(|u| Some(*u) != gravado) {
        let ativo: Option<i64> = sqlx::query_scalar("SELECT ativo FROM usuario WHERE id = ?")
            .bind(u)
            .fetch_optional(c)
            .await?;
        if ativo != Some(1) {
            problemas.push(Problema::novo(
                "responsavel_id",
                "pessoa.responsavel_invalido",
            ));
        }
    }
    Ok(())
}

async fn registrar(
    c: &mut SqliteConnection,
    autor: &Autor,
    em: &str,
    tipo: crate::mensagens::Codigo,
    pessoa_id: i64,
    negocio_id: i64,
    dados: Value,
) -> Resultado<()> {
    evento::registrar(
        c,
        autor,
        em,
        Novo {
            tipo,
            pessoa_id: Some(pessoa_id),
            alvo: "negocio",
            alvo_id: Some(negocio_id),
            dados,
        },
    )
    .await?;
    Ok(())
}

/// Abre um negocio. Sem etapa, nasce na primeira etapa do primeiro funil. O mesmo pedido de novo (a mesma
/// `chave_pedido`) devolve o que ja' foi aberto.
pub async fn criar(b: &Banco, n: &NovoNegocio, autor: &Autor) -> Resultado<Gravado> {
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let g = criar_em(&mut tx, n, Obrigatorio::Exigir, autor).await?;
    tx.commit().await?;
    Ok(g)
}

/// O mesmo que [`criar`], dentro da transacao de quem chama (que ja' tem a trava de escrita). `regra` diz se o
/// campo obrigatorio vale (a pessoa digitou) ou se o negocio nasce pendente (a triagem abriu).
pub(crate) async fn criar_em(
    tx: &mut SqliteConnection,
    n: &NovoNegocio,
    regra: Obrigatorio,
    autor: &Autor,
) -> Resultado<Gravado> {
    let em = tempo::agora_texto();
    let pedido = evento::pedido(&n.chave_pedido, n)?;
    if let Some(id) = evento::ja_criado(&mut *tx, tipo::NEGOCIO_ABERTO, autor, &pedido).await? {
        let rev = sqlx::query_scalar("SELECT rev FROM negocio WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        return Ok(Gravado { id, rev });
    }
    let mut problemas = Vec::new();
    let d = limpar(
        &n.titulo,
        n.valor_centavos,
        &n.previsao,
        n.responsavel_id,
        &mut problemas,
    );
    let pessoa: Option<i64> =
        sqlx::query_scalar("SELECT id FROM pessoa WHERE id = ? AND excluido_em IS NULL")
            .bind(n.pessoa_id)
            .fetch_optional(&mut *tx)
            .await?;
    if pessoa.is_none() {
        problemas.push(Problema::novo("pessoa_id", "negocio.pessoa_invalida"));
    }
    conferir_responsavel(&mut *tx, d.responsavel_id, None, &mut problemas).await?;
    let etapa = match n.etapa_id {
        Some(id) => funil::etapa_ativa(&mut *tx, id).await?,
        None => funil::primeira_etapa(&mut *tx, None).await?,
    };
    if etapa.is_none() {
        let codigo = if n.etapa_id.is_some() {
            "negocio.etapa_invalida"
        } else {
            "funil.sem_etapa"
        };
        problemas.push(Problema::novo("etapa_id", codigo));
    }
    let extras = campo::conferir(
        &mut *tx,
        AlvoCampo::Negocio,
        None,
        &n.campos,
        regra,
        &mut problemas,
    )
    .await?;
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let Some((etapa, funil_nome)) = etapa else {
        return Err(Erro::Interno("etapa conferida e ausente".into()));
    };
    let exemplo = crate::exemplo::marca_de(&mut *tx, Some(n.pessoa_id), None).await?;
    let id = sqlx::query(
        "INSERT INTO negocio (pessoa_id, etapa_id, titulo, titulo_busca, valor_centavos, previsao, responsavel_id,
                              etapa_desde, criado_em, criado_por, atualizado_em, exemplo)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(n.pessoa_id)
    .bind(etapa.id)
    .bind(&d.titulo)
    .bind(texto::comparavel(&d.titulo))
    .bind(d.valor_centavos)
    .bind(&d.previsao)
    .bind(d.responsavel_id)
    .bind(&em)
    .bind(&em)
    .bind(autor.usuario_id)
    .bind(&em)
    .bind(exemplo)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    campo::gravar(&mut *tx, AlvoCampo::Negocio, id, &extras).await?;
    let dados = json!({
        "titulo": d.titulo, "valor_centavos": d.valor_centavos, "etapa_id": etapa.id, "etapa": etapa.nome,
        "funil": funil_nome,
    });
    let dados = evento::com_chave(dados, &pedido);
    registrar(
        &mut *tx,
        autor,
        &em,
        tipo::NEGOCIO_ABERTO,
        n.pessoa_id,
        id,
        dados,
    )
    .await?;
    acertar_estagio(&mut *tx, n.pessoa_id, false, autor, &em).await?;
    Ok(Gravado { id, rev: 1 })
}

/// O negocio vivo na revisao que a tela carregou.
async fn na_revisao(c: &mut SqliteConnection, id: i64, rev: i64) -> Resultado<Linha> {
    let l = vivo(c, id).await?;
    if l.rev != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    Ok(l)
}

fn estado_de(l: &Linha) -> EstadoNegocio {
    EstadoNegocio::do_codigo(&l.estado).unwrap_or_default()
}

/// Altera titulo, valor, previsao e responsavel (tambem no negocio fechado: corrigir o valor da venda). Sem
/// mudanca, nao grava nada.
pub async fn alterar(b: &Banco, id: i64, a: &AlteraNegocio, autor: &Autor) -> Resultado<Gravado> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = na_revisao(&mut tx, id, a.rev).await?;
    let mut problemas = Vec::new();
    let d = limpar(
        &a.titulo,
        a.valor_centavos,
        &a.previsao,
        a.responsavel_id,
        &mut problemas,
    );
    conferir_responsavel(
        &mut tx,
        d.responsavel_id,
        atual.responsavel_id,
        &mut problemas,
    )
    .await?;
    let extras = campo::conferir(
        &mut tx,
        AlvoCampo::Negocio,
        Some(id),
        &a.campos,
        Obrigatorio::Exigir,
        &mut problemas,
    )
    .await?;
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let mut campos: Vec<String> = Vec::new();
    for (mudou, nome) in [
        (d.titulo != atual.titulo, "titulo"),
        (d.valor_centavos != atual.valor_centavos, "valor_centavos"),
        (d.previsao != atual.previsao, "previsao"),
        (d.responsavel_id != atual.responsavel_id, "responsavel_id"),
    ] {
        if mudou {
            campos.push(nome.into());
        }
    }
    // o evento leva a chave do campo customizado, nunca o valor
    campos.extend(extras.iter().map(|m| format!("campo:{}", m.chave)));
    if campos.is_empty() {
        return Ok(Gravado { id, rev: atual.rev });
    }
    sqlx::query(
        "UPDATE negocio SET titulo = ?, titulo_busca = ?, valor_centavos = ?, previsao = ?, responsavel_id = ?,
                rev = rev + 1, atualizado_em = ? WHERE id = ?",
    )
    .bind(&d.titulo)
    .bind(texto::comparavel(&d.titulo))
    .bind(d.valor_centavos)
    .bind(&d.previsao)
    .bind(d.responsavel_id)
    .bind(&em)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    campo::gravar(&mut tx, AlvoCampo::Negocio, id, &extras).await?;
    registrar(
        &mut tx,
        autor,
        &em,
        tipo::NEGOCIO_ALTERADO,
        atual.pessoa_id,
        id,
        json!({ "titulo": d.titulo, "campos": campos }),
    )
    .await?;
    tx.commit().await?;
    Ok(Gravado {
        id,
        rev: atual.rev + 1,
    })
}

/// Muda o negocio aberto de etapa (pode ser de outro funil). Para a mesma etapa, nao grava nada.
pub async fn mover(b: &Banco, id: i64, m: &Mover, autor: &Autor) -> Resultado<Gravado> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = na_revisao(&mut tx, id, m.rev).await?;
    if estado_de(&atual) != EstadoNegocio::Aberto {
        return Err(Erro::Conflito("negocio.fechado"));
    }
    if m.etapa_id == atual.etapa_id {
        return Ok(Gravado { id, rev: atual.rev });
    }
    let Some((para, funil_para)) = funil::etapa_ativa(&mut tx, m.etapa_id).await? else {
        return Err(Erro::campo("etapa_id", "negocio.etapa_invalida"));
    };
    sqlx::query(
        "UPDATE negocio SET etapa_id = ?, etapa_desde = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?",
    )
    .bind(para.id)
    .bind(&em)
    .bind(&em)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let mut dados = json!({
        "titulo": atual.titulo, "de_id": atual.etapa_id, "de": atual.etapa_nome, "para_id": para.id,
        "para": para.nome,
    });
    if para.funil_id != atual.funil_id {
        dados["funil_de"] = Value::from(atual.funil_nome.clone());
        dados["funil_para"] = Value::from(funil_para);
    }
    registrar(
        &mut tx,
        autor,
        &em,
        tipo::NEGOCIO_ETAPA,
        atual.pessoa_id,
        id,
        dados,
    )
    .await?;
    tx.commit().await?;
    Ok(Gravado {
        id,
        rev: atual.rev + 1,
    })
}

/// Fecha o negocio aberto com venda. A pessoa vira cliente.
pub async fn ganhar(b: &Banco, id: i64, rev: i64, autor: &Autor) -> Resultado<Gravado> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = na_revisao(&mut tx, id, rev).await?;
    if estado_de(&atual) != EstadoNegocio::Aberto {
        return Err(Erro::Conflito("negocio.fechado"));
    }
    sqlx::query(
        "UPDATE negocio SET estado = 'ganho', fechado_em = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?",
    )
    .bind(&em)
    .bind(&em)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    registrar(
        &mut tx,
        autor,
        &em,
        tipo::NEGOCIO_GANHO,
        atual.pessoa_id,
        id,
        json!({ "titulo": atual.titulo, "valor_centavos": atual.valor_centavos }),
    )
    .await?;
    acertar_estagio(&mut tx, atual.pessoa_id, false, autor, &em).await?;
    tx.commit().await?;
    Ok(Gravado { id, rev: rev + 1 })
}

/// Fecha o negocio aberto sem venda, com um motivo ativo (e o texto, quando o motivo pede).
pub async fn perder(b: &Banco, id: i64, p: &Perder, autor: &Autor) -> Resultado<Gravado> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = na_revisao(&mut tx, id, p.rev).await?;
    if estado_de(&atual) != EstadoNegocio::Aberto {
        return Err(Erro::Conflito("negocio.fechado"));
    }
    let motivo: Option<(String, i64)> =
        sqlx::query_as("SELECT nome, pede_texto FROM motivo_perda WHERE id = ? AND ativo = 1")
            .bind(p.motivo_id)
            .fetch_optional(&mut *tx)
            .await?;
    let texto_perda = p.texto.trim().to_string();
    let mut problemas = Vec::new();
    match &motivo {
        None => problemas.push(Problema::novo("motivo_id", "negocio.motivo_invalido")),
        Some((_, pede)) if *pede == 1 && texto_perda.is_empty() => {
            problemas.push(Problema::novo("texto", "negocio.motivo_texto"));
        }
        Some(_) => {}
    }
    if texto_perda.chars().count() > MOTIVO_TEXTO_MAX {
        problemas.push(Problema::novo("texto", "geral.muito_longo"));
    }
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let nome_motivo = motivo.map(|m| m.0).unwrap_or_default();
    sqlx::query(
        "UPDATE negocio SET estado = 'perdido', motivo_perda_id = ?, motivo_texto = ?, fechado_em = ?,
                rev = rev + 1, atualizado_em = ? WHERE id = ?",
    )
    .bind(p.motivo_id)
    .bind(&texto_perda)
    .bind(&em)
    .bind(&em)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    registrar(
        &mut tx,
        autor,
        &em,
        tipo::NEGOCIO_PERDIDO,
        atual.pessoa_id,
        id,
        json!({ "titulo": atual.titulo, "motivo_id": p.motivo_id, "motivo": nome_motivo, "texto": texto_perda }),
    )
    .await?;
    acertar_estagio(&mut tx, atual.pessoa_id, false, autor, &em).await?;
    tx.commit().await?;
    Ok(Gravado { id, rev: p.rev + 1 })
}

/// Reabre o negocio ganho ou perdido, na etapa em que estava (arquivada: a primeira ativa do mesmo funil, ou do
/// primeiro funil). O motivo e a data de fechamento saem; o evento da perda continua na linha do tempo.
pub async fn reabrir(b: &Banco, id: i64, rev: i64, autor: &Autor) -> Resultado<Gravado> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = na_revisao(&mut tx, id, rev).await?;
    let estado = estado_de(&atual);
    if estado == EstadoNegocio::Aberto {
        return Err(Erro::Conflito("negocio.aberto"));
    }
    let etapa = match funil::etapa_ativa(&mut tx, atual.etapa_id).await? {
        Some(e) => Some(e),
        None => funil::primeira_etapa(&mut tx, Some(atual.funil_id)).await?,
    };
    let Some((etapa, _)) = etapa else {
        return Err(Erro::campo("etapa_id", "funil.sem_etapa"));
    };
    sqlx::query(
        "UPDATE negocio SET estado = 'aberto', etapa_id = ?, etapa_desde = ?, motivo_perda_id = NULL,
                motivo_texto = '', fechado_em = NULL, rev = rev + 1, atualizado_em = ? WHERE id = ?",
    )
    .bind(etapa.id)
    .bind(&em)
    .bind(&em)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    registrar(
        &mut tx,
        autor,
        &em,
        tipo::NEGOCIO_REABERTO,
        atual.pessoa_id,
        id,
        json!({ "titulo": atual.titulo, "de": estado.codigo(), "etapa_id": etapa.id, "etapa": etapa.nome }),
    )
    .await?;
    acertar_estagio(
        &mut tx,
        atual.pessoa_id,
        estado == EstadoNegocio::Ganho,
        autor,
        &em,
    )
    .await?;
    tx.commit().await?;
    Ok(Gravado { id, rev: rev + 1 })
}

/// Exclusao logica: sai do quadro e da ficha; o que aconteceu continua na linha do tempo.
pub async fn excluir(b: &Banco, id: i64, rev: i64, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = na_revisao(&mut tx, id, rev).await?;
    sqlx::query(
        "UPDATE negocio SET excluido_em = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?",
    )
    .bind(&em)
    .bind(&em)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    registrar(
        &mut tx,
        autor,
        &em,
        tipo::NEGOCIO_EXCLUIDO,
        atual.pessoa_id,
        id,
        json!({ "titulo": atual.titulo }),
    )
    .await?;
    acertar_estagio(
        &mut tx,
        atual.pessoa_id,
        estado_de(&atual) == EstadoNegocio::Ganho,
        autor,
        &em,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
