// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Direitos do titular (LGPD arts. 16, 18 e 19).
//!
//! Regras:
//! * o pedido do titular e' registrado com o dia em que chegou e o prazo (15 dias corridos, art. 19 II; a organizacao
//!   muda de 1 a 30). Nao tem texto livre (quem identifica a pessoa e' a ficha) e nunca se apaga; atender ou recusar
//!   (com o motivo) e' uma vez so'. A eliminacao so' se atende anonimizando;
//! * a pessoa e' o GRUPO da mescla: a ficha pedida e as mescladas com ela nos dois sentidos (as que ela absorveu e a
//!   que a absorveu, em cadeia), porque o dado pode ter passado de uma para a outra. Os envios dela sao os das fichas
//!   e os sem ficha com o mesmo documento, telefone ou e-mail;
//! * exportar leva tudo o que o sistema tem do grupo, tabela por tabela, com as colunas do [`MAPA`];
//! * anonimizar e' em dois passos: a previa diz o que some, o que fica sem identificar a pessoa e o que fica guardado
//!   (art. 16); a confirmacao leva o hash da previa e o pedido de eliminacao aberto. Tudo numa transacao. Contatos,
//!   enderecos, etiquetas e vinculos somem; nome, documento e texto livre viram o marcador ou vazio; os eventos perdem
//!   o conteudo (o fato e a data ficam); negocio fechado fica com valor e datas, o aberto sai do funil; a mescla perde
//!   o registro e nao se desfaz mais; consentimentos e pedidos ficam (sao a prova e nao tem dado pessoal);
//! * o [`MAPA`] declara o destino de TODA coluna de TODA tabela: coluna nova sem destino reprova o teste `titular`;
//! * a lista de supressao guarda impressoes (HMAC) do documento e dos contatos e as fichas anonimizadas: a planilha
//!   nao traz a pessoa de volta, o envio novo dela chega com aviso, e o banco aberto depois de restaurar um backup de
//!   antes refaz a anonimizacao (a lista tambem fica no arquivo `<banco>.supressao`, que a restauracao nao troca).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crm360_tipos::titular::{
    AcaoPedido, Anonimizacao, CanalPedido, EnvioEmDuvida, EstadoPedido, FichaDoTitular,
    FormatoExportacao, GuardaDeEnvios, MotivoRecusa, NovoPedido, Pedido, PedidoAnonimizacao,
    Pedidos, PrazoTitular, PreviaAnonimizacao, RespostaPedido, TipoPedido,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqliteConnection};
use time::{Date, Duration, OffsetDateTime};

use crate::banco::{aspas, Banco};
use crate::erro::{Erro, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::mensagens::{texto as msg, Idioma};
use crate::{acaso, arquivo_ao_lado, configuracao, entrada, importacao, mescla, tempo, texto};

/// Tipos de evento.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Pedido registrado; `dados`: `pedido_id`, `tipo`, `canal`, `prazo`.
    pub const PEDIDO_ABERTO: Codigo = "titular.pedido_aberto";
    /// Pedido atendido; `dados`: `pedido_id`, `tipo`.
    pub const PEDIDO_ATENDIDO: Codigo = "titular.pedido_atendido";
    /// Pedido recusado; `dados`: `pedido_id`, `tipo`, `motivo`.
    pub const PEDIDO_RECUSADO: Codigo = "titular.pedido_recusado";
    /// Tudo o que o sistema tem da pessoa foi exportado (trilha); `dados`: `formato`, `fichas`.
    pub const EXPORTADO: Codigo = "titular.exportado";
    /// A ficha foi anonimizada a pedido da pessoa; `dados`: `pedido_id`, `fichas`.
    pub const ANONIMIZADA: Codigo = "titular.anonimizada";
    /// A ficha voltou com um backup de antes da eliminacao e foi anonimizada de novo; `dados`: `fichas`.
    pub const REAPLICADA: Codigo = "titular.reaplicada";
    /// O arquivo da lista de supressao tem linhas que nao se leem (trilha); `dados.linhas`.
    pub const SUPRESSAO_ILEGIVEL: Codigo = "titular.supressao_ilegivel";
    /// A ficha foi aberta a partir de um envio, para atender o pedido de quem o mandou; `dados`: nenhum.
    pub const FICHA_DO_ENVIO: Codigo = "titular.ficha_do_envio";
    /// Por quanto tempo guardar os envios descartados mudou (trilha); `dados.dias`.
    pub const GUARDA: Codigo = "titular.guarda_de_envios";
    /// Os envios descartados ha' mais tempo que o prazo perderam o que identifica a pessoa (trilha); `dados.quantos`.
    pub const EXPURGO: Codigo = "titular.envios_expurgados";
    /// O prazo para responder mudou (trilha); `dados.dias`.
    pub const PRAZO: Codigo = "titular.prazo";
}

/// O que fica no lugar do nome (e dos titulos) da ficha anonimizada.
pub const MARCADOR: &str = "[anonimizado]";

/// Chave da configuracao do prazo.
const CHAVE_PRAZO: &str = "titular.prazo";

mod mapa;
use mapa::lista;
pub use mapa::{Destino, Tabela, MAPA};

// ------------------------------------------------------------------ o grupo da pessoa

/// A pessoa por inteiro: as fichas (a pedida e as mescladas com ela), os envios e as mesclas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Grupo {
    /// As fichas.
    pub pessoas: Vec<i64>,
    /// Os envios: os das fichas e os sem ficha com o mesmo documento, ou com o mesmo contato e o mesmo nome (sem documento
    /// que diga outra coisa).
    pub entradas: Vec<i64>,
    /// Os envios sem ficha com o contato da pessoa e outro nome ou documento: a casa, a empresa e a familia dividem telefone
    /// e e-mail, e a pessoa pode ter mandado com o CNPJ dela.
    /// Quem atende diz quais sao dela.
    pub em_duvida: Vec<i64>,
    /// As mesclas de que alguma das fichas participou (valendo ou desfeitas).
    pub mesclas: Vec<i64>,
    /// Os valores que identificam a pessoa e vao para a lista de supressao (`doc:`, `contato:`).
    pub chaves: BTreeSet<String>,
    /// Os documentos das fichas e dos envios, para limpar a consulta de CNPJ guardada.
    documentos: BTreeSet<String>,
}

/// As fichas mescladas com `id` nos dois sentidos, em cadeia, so' pelas mesclas que valem.
async fn fichas(c: &mut SqliteConnection, id: i64) -> Resultado<Vec<i64>> {
    Ok(sqlx::query_scalar(
        "WITH RECURSIVE f(id) AS (
             SELECT ?1
             UNION SELECT m.saiu_id FROM mescla m JOIN f ON m.ficou_id = f.id WHERE m.desfeita_em IS NULL
             UNION SELECT m.ficou_id FROM mescla m JOIN f ON m.saiu_id = f.id WHERE m.desfeita_em IS NULL
         ) SELECT id FROM f ORDER BY id",
    )
    .bind(id)
    .fetch_all(c)
    .await?)
}

/// `(envio, ficha)` de cada envio que abriu uma ficha para um pedido. A que saiu numa mescla vale pela que ficou; a excluida
/// nao conta.
fn sql_envios_com_ficha() -> String {
    format!(
        "WITH RECURSIVE v(envio, id) AS (
             SELECT alvo_id, pessoa_id FROM evento
             WHERE alvo = 'entrada' AND tipo = '{}' AND alvo_id IS NOT NULL AND pessoa_id IS NOT NULL
             UNION SELECT v.envio, x.mesclada_em FROM v JOIN pessoa x ON x.id = v.id WHERE x.mesclada_em IS NOT NULL)
         SELECT v.envio, v.id FROM v JOIN pessoa x ON x.id = v.id WHERE x.excluido_em IS NULL",
        tipo::FICHA_DO_ENVIO
    )
}

/// O grupo da ficha `id` (que pode estar excluida ou anonimizada), sem os envios em duvida.
pub async fn grupo(c: &mut SqliteConnection, id: i64) -> Resultado<Grupo> {
    grupo_com(c, id, &[]).await
}

/// O grupo da ficha `id` com os envios em duvida que quem atende confirmou. Um que nao esta' (mais) em duvida e' conflito:
/// a tela mostrou outra coisa.
async fn grupo_com(c: &mut SqliteConnection, id: i64, confirmados: &[i64]) -> Resultado<Grupo> {
    let existe: Option<i64> = sqlx::query_scalar("SELECT id FROM pessoa WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *c)
        .await?;
    if existe.is_none() {
        return Err(Erro::NaoEncontrado);
    }
    let pessoas = fichas(&mut *c, id).await?;
    let p = lista(&pessoas);
    let docs: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT documento FROM pessoa WHERE id IN {p} AND documento <> '' ORDER BY 1"
    )))
    .fetch_all(&mut *c)
    .await?;
    let contatos: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT chave FROM pessoa_contato WHERE pessoa_id IN {p} AND chave <> '' ORDER BY 1"
    )))
    .fetch_all(&mut *c)
    .await?;
    let nomes: BTreeSet<String> = sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(
        format!("SELECT nome, fantasia FROM pessoa WHERE id IN {p} AND anonimizada_em IS NULL"),
    ))
    .fetch_all(&mut *c)
    .await?
    .into_iter()
    .flat_map(|(n, f)| [texto::comparavel(&n), texto::comparavel(&f)])
    .filter(|n| !n.is_empty())
    .collect();
    let ficha_do_envio = tipo::FICHA_DO_ENVIO;
    let com_ficha = sql_envios_com_ficha();
    let sql = format!(
        "SELECT id, documento, nome,
                pessoa_id IS NOT NULL OR id IN (SELECT alvo_id FROM evento WHERE alvo = 'entrada' AND tipo = '{ficha_do_envio}'
                                                AND pessoa_id IN {p}) AS dela
         FROM entrada
         WHERE pessoa_id IN {p}
            OR (pessoa_id IS NULL AND (
                   (telefone_chave <> '' AND telefone_chave IN (SELECT value FROM json_each(?1)))
                OR (email_chave <> '' AND email_chave IN (SELECT value FROM json_each(?1)))
                OR (documento <> '' AND documento IN (SELECT value FROM json_each(?2)))
                OR id IN (SELECT alvo_id FROM evento WHERE alvo = 'entrada' AND tipo = '{ficha_do_envio}'
                          AND pessoa_id IN {p}))
                -- quem mandou ja' tem a ficha dele, aberta para um pedido: nao e' desta
                AND id NOT IN (SELECT envio FROM ({com_ficha}) WHERE id NOT IN {p}))
         ORDER BY id"
    );
    let achados: Vec<(i64, String, String, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(serde_json::to_string(&contatos)?)
        .bind(serde_json::to_string(&docs)?)
        .fetch_all(&mut *c)
        .await?;
    let mut entradas = Vec::new();
    let mut em_duvida = Vec::new();
    for (envio, doc, nome, dela) in achados {
        // sem documento que diga outra coisa, o mesmo contato e o mesmo nome bastam
        let mesmo_nome =
            (doc.is_empty() || docs.is_empty()) && nomes.contains(&texto::comparavel(&nome));
        if dela || docs.contains(&doc) || mesmo_nome || confirmados.contains(&envio) {
            entradas.push(envio);
        } else {
            em_duvida.push(envio);
        }
    }
    if confirmados.iter().any(|e| !entradas.contains(e)) {
        return Err(Erro::Conflito("titular.previa_mudou"));
    }
    let mesclas: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM mescla WHERE ficou_id IN {p} OR saiu_id IN {p} ORDER BY id"
    )))
    .fetch_all(&mut *c)
    .await?;
    let mut documentos: BTreeSet<String> = docs.iter().cloned().collect();
    let mut chaves: BTreeSet<String> = docs.iter().map(|d| format!("doc:{d}")).collect();
    chaves.extend(contatos.iter().map(|k| format!("contato:{k}")));
    // de cada envio: o que ele traz, se esta' ligado a' ficha, e o que ja' e' de outra ficha ativa
    let de_outra = |condicao: &str| {
        format!(
            "EXISTS (SELECT 1 FROM pessoa x WHERE x.excluido_em IS NULL AND x.id NOT IN {p} AND {condicao})"
        )
    };
    let contato_de_outra = |coluna: &str| {
        de_outra(&format!(
            "x.id IN (SELECT pessoa_id FROM pessoa_contato WHERE chave = e.{coluna})"
        ))
    };
    let dos_envios = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT e.documento, e.nome,
                COALESCE(e.pessoa_id IN {p}, 0)
                    OR e.id IN (SELECT alvo_id FROM evento WHERE alvo = 'entrada' AND tipo = '{ficha_do_envio}'
                                AND pessoa_id IN {p}),
                {}, e.telefone_chave, {}, e.email_chave, {}
         FROM entrada e WHERE e.id IN {}",
        de_outra("x.documento = e.documento"),
        contato_de_outra("telefone_chave"),
        contato_de_outra("email_chave"),
        lista(&entradas)
    )))
    .fetch_all(&mut *c)
    .await?;
    for r in dos_envios {
        let (d, nome): (String, String) = (r.get(0), r.get(1));
        let dela = r.get::<bool, _>(2) || nomes.contains(&texto::comparavel(&nome));
        if !d.is_empty() {
            // o documento de outro (a empresa em que trabalha) nao vai para a lista: quem pediu foi a pessoa, e a empresa
            // continua podendo ser cadastrada. Sem documento na ficha, o do envio com o nome dela, ou um CPF, e' dela
            let doc_dela = docs.contains(&d)
                || (docs.is_empty() && !r.get::<bool, _>(3) && (dela || d.len() == 11));
            if doc_dela {
                chaves.insert(format!("doc:{d}"));
            }
            documentos.insert(d);
            if !doc_dela && !dela {
                // e o contato que veio junto e' da empresa
                continue;
            }
        }
        for (chave, de_outra_ficha) in [(4, 5), (6, 7)] {
            let k: String = r.get(chave);
            if !k.is_empty() && !r.get::<bool, _>(de_outra_ficha) {
                chaves.insert(format!("contato:{k}"));
            }
        }
    }
    Ok(Grupo {
        pessoas,
        entradas,
        em_duvida,
        mesclas,
        chaves,
        documentos,
    })
}

// ------------------------------------------------------------------ prazo

const PRAZO_FAIXA: std::ops::RangeInclusive<i64> = 1..=30;

/// O que fica gravado do prazo.
#[derive(serde::Serialize, serde::Deserialize)]
struct PrazoGravado {
    dias: i64,
}

/// Os dias para responder (15 se ninguem mudou). O gravado que nao se le, ou fora da faixa, e' erro: o prazo e' da
/// lei, e a organizacao escolheu outro.
pub async fn prazo(b: &Banco) -> Resultado<PrazoTitular> {
    let mut c = b.pool().acquire().await?;
    let (gravado, rev) = configuracao::ler_com_rev::<PrazoGravado>(b, &mut c, CHAVE_PRAZO).await?;
    let dias = match gravado {
        None => PrazoTitular::default().dias,
        Some(g) if PRAZO_FAIXA.contains(&g.dias) => g.dias,
        Some(_) => return Err(configuracao::ilegivel(CHAVE_PRAZO, "fora da faixa")),
    };
    Ok(PrazoTitular { dias, rev })
}

/// Muda os dias para responder (1 a 30), com o registro na trilha. `rev` velha = conflito. Devolve o gravado, com a
/// revisao nova.
pub async fn salvar_prazo(b: &Banco, p: PrazoTitular, autor: &Autor) -> Resultado<PrazoTitular> {
    if !PRAZO_FAIXA.contains(&p.dias) {
        return Err(Erro::campo("dias", "titular.prazo_invalido"));
    }
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    configuracao::conferir_rev::<PrazoGravado>(b, &mut tx, CHAVE_PRAZO, p.rev, |g| {
        PRAZO_FAIXA.contains(&g.dias)
    })
    .await?;
    let novo = PrazoGravado { dias: p.dias };
    let rev = configuracao::gravar(b, &mut tx, CHAVE_PRAZO, &novo, &em, autor.usuario_id).await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::PRAZO,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "dias": p.dias }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(PrazoTitular { dias: p.dias, rev })
}

// ------------------------------------------------------------------ pedidos

#[derive(sqlx::FromRow)]
struct LinhaPedido {
    id: i64,
    pessoa_id: i64,
    pessoa_nome: String,
    ficha_aberta: bool,
    tipo: String,
    canal: String,
    recebido_em: String,
    prazo: String,
    estado: String,
    motivo_recusa: Option<String>,
    resolvido_em: Option<String>,
    resolvido_por: String,
    criado_em: String,
    criado_por: String,
    rev: i64,
}

const SELECAO_PEDIDO: &str = "SELECT d.id, d.pessoa_id, p.nome AS pessoa_nome,
        p.excluido_em IS NULL AS ficha_aberta, d.tipo, d.canal, d.recebido_em,
        d.prazo, d.estado, d.motivo_recusa, d.resolvido_em, COALESCE(r.nome, '') AS resolvido_por, d.criado_em,
        COALESCE(c.nome, '') AS criado_por, d.rev
    FROM pedido_titular d
    JOIN pessoa p ON p.id = d.pessoa_id
    LEFT JOIN usuario r ON r.id = d.resolvido_por
    LEFT JOIN usuario c ON c.id = d.criado_por";

impl LinhaPedido {
    fn tipo(&self) -> TipoPedido {
        TipoPedido::do_codigo(&self.tipo).unwrap_or_default()
    }

    fn estado(&self) -> EstadoPedido {
        EstadoPedido::do_codigo(&self.estado).unwrap_or_default()
    }

    fn pedido(self, hoje: Date) -> Pedido {
        let estado = self.estado();
        let dias_restantes = if estado == EstadoPedido::Aberto {
            tempo::ler_data(&self.prazo).map(|p| (p - hoje).whole_days())
        } else {
            None
        };
        Pedido {
            tipo: self.tipo(),
            id: self.id,
            pessoa_id: self.pessoa_id,
            pessoa_nome: self.pessoa_nome,
            ficha_aberta: self.ficha_aberta,
            canal: CanalPedido::do_codigo(&self.canal).unwrap_or_default(),
            recebido_em: self.recebido_em,
            prazo: self.prazo,
            dias_restantes,
            estado,
            motivo_recusa: self
                .motivo_recusa
                .as_deref()
                .and_then(MotivoRecusa::do_codigo),
            resolvido_em: self.resolvido_em,
            resolvido_por: self.resolvido_por,
            criado_em: self.criado_em,
            criado_por: self.criado_por,
            rev: self.rev,
        }
    }
}

fn hoje(b: &Banco, agora: OffsetDateTime) -> Date {
    tempo::data_local(agora, b.fuso())
}

async fn linha_pedido(c: &mut SqliteConnection, id: i64) -> Resultado<LinhaPedido> {
    let sql = format!("{SELECAO_PEDIDO} WHERE d.id = ?");
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(Erro::NaoEncontrado)
}

/// Todas as fichas do grupo ja' anonimizadas.
async fn tudo_anonimizado(c: &mut SqliteConnection, g: &Grupo) -> Resultado<bool> {
    let sql = format!(
        "SELECT count(*) FROM pessoa WHERE id IN {} AND anonimizada_em IS NULL",
        lista(&g.pessoas)
    );
    let vivas: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_one(c)
        .await?;
    Ok(vivas == 0)
}

/// Registra um pedido do titular na ficha (excluida tambem: o dado dela ainda esta' aqui). O prazo conta do dia em
/// que o pedido chegou. O mesmo tipo de pedido, ainda aberto, da mesma pessoa = conflito (`titular.pedido_repetido`).
pub async fn abrir_pedido(
    b: &Banco,
    pessoa_id: i64,
    n: &NovoPedido,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<Pedido> {
    let em = tempo::texto(agora);
    let hoje = hoje(b, agora);
    let recebido = if n.recebido_em.trim().is_empty() {
        hoje
    } else {
        let d = tempo::data_digitada(n.recebido_em.trim())
            .ok_or_else(|| Erro::campo("recebido_em", "titular.data_invalida"))?;
        if d > hoje {
            return Err(Erro::campo("recebido_em", "titular.data_futura"));
        }
        d
    };
    let dias = prazo(b).await?.dias;
    let limite = recebido + Duration::days(dias);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let g = grupo(&mut tx, pessoa_id).await?;
    if n.tipo == TipoPedido::Eliminacao && tudo_anonimizado(&mut tx, &g).await? {
        return Err(Erro::Conflito("titular.ja_anonimizada"));
    }
    // um prazo por assunto: o mesmo pedido registrado de novo (clique duplo, dois atendentes) teria outro prazo, mais
    // longo que o da lei. O primeiro, ainda aberto, e' o que vale
    let aberto: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT min(recebido_em) FROM pedido_titular WHERE pessoa_id IN {} AND tipo = ? AND estado = 'aberto'",
        lista(&g.pessoas)
    )))
    .bind(n.tipo.codigo())
    .fetch_one(&mut *tx)
    .await?;
    match aberto {
        // o pedido registrado nao muda de data: quem atende troca o aberto por este, e o prazo conta do mais antigo
        Some(d) if tempo::data_texto(recebido) < d => {
            return Err(Erro::Conflito("titular.pedido_mais_antigo"));
        }
        Some(_) => return Err(Erro::Conflito("titular.pedido_repetido")),
        None => {}
    }
    let id = sqlx::query(
        "INSERT INTO pedido_titular (pessoa_id, tipo, canal, recebido_em, prazo, criado_em, criado_por)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(pessoa_id)
    .bind(n.tipo.codigo())
    .bind(n.canal.codigo())
    .bind(tempo::data_texto(recebido))
    .bind(tempo::data_texto(limite))
    .bind(&em)
    .bind(autor.usuario_id)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::PEDIDO_ABERTO,
            pessoa_id: Some(pessoa_id),
            alvo: "pedido_titular",
            alvo_id: Some(id),
            dados: json!({ "pedido_id": id, "tipo": n.tipo.codigo(), "canal": n.canal.codigo(),
                           "prazo": tempo::data_texto(limite) }),
        },
    )
    .await?;
    let l = linha_pedido(&mut tx, id).await?;
    tx.commit().await?;
    Ok(l.pedido(hoje))
}

/// Marca o pedido aberto como atendido ou recusado, dentro da transacao de quem chama.
async fn resolver(
    c: &mut SqliteConnection,
    l: &LinhaPedido,
    acao: AcaoPedido,
    motivo: Option<MotivoRecusa>,
    autor: &Autor,
    em: &str,
) -> Resultado<()> {
    let estado = match acao {
        AcaoPedido::Atender => EstadoPedido::Atendido,
        AcaoPedido::Recusar => EstadoPedido::Recusado,
    };
    let r = sqlx::query(
        "UPDATE pedido_titular SET estado = ?, motivo_recusa = ?, resolvido_em = ?, resolvido_por = ?, rev = rev + 1
         WHERE id = ? AND rev = ? AND estado = 'aberto'",
    )
    .bind(estado.codigo())
    .bind(motivo.map(MotivoRecusa::codigo))
    .bind(em)
    .bind(autor.usuario_id)
    .bind(l.id)
    .bind(l.rev)
    .execute(&mut *c)
    .await?;
    if r.rows_affected() != 1 {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let mut dados = json!({ "pedido_id": l.id, "tipo": l.tipo().codigo() });
    if let Some(m) = motivo {
        dados["motivo"] = Value::from(m.codigo());
    }
    evento::registrar(
        c,
        autor,
        em,
        Novo {
            tipo: match acao {
                AcaoPedido::Atender => tipo::PEDIDO_ATENDIDO,
                AcaoPedido::Recusar => tipo::PEDIDO_RECUSADO,
            },
            pessoa_id: Some(l.pessoa_id),
            alvo: "pedido_titular",
            alvo_id: Some(l.id),
            dados,
        },
    )
    .await?;
    Ok(())
}

/// Atende ou recusa (com o motivo) o pedido aberto. O de eliminacao so' se atende anonimizando.
pub async fn responder(
    b: &Banco,
    id: i64,
    r: &RespostaPedido,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<Pedido> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let l = linha_pedido(&mut tx, id).await?;
    if l.estado() != EstadoPedido::Aberto {
        return Err(Erro::Conflito("titular.pedido_respondido"));
    }
    if l.rev != r.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let motivo = match r.acao {
        AcaoPedido::Atender => {
            if l.tipo() == TipoPedido::Eliminacao {
                return Err(Erro::Conflito("titular.eliminacao_pela_anonimizacao"));
            }
            None
        }
        AcaoPedido::Recusar => Some(
            r.motivo
                .ok_or_else(|| Erro::campo("motivo", "geral.obrigatorio"))?,
        ),
    };
    resolver(&mut tx, &l, r.acao, motivo, autor, &em).await?;
    let l = linha_pedido(&mut tx, id).await?;
    tx.commit().await?;
    Ok(l.pedido(hoje(b, agora)))
}

/// Um pedido.
pub async fn pedido(b: &Banco, id: i64, agora: OffsetDateTime) -> Resultado<Pedido> {
    let mut c = b.pool().acquire().await?;
    Ok(linha_pedido(&mut c, id).await?.pedido(hoje(b, agora)))
}

/// Os pedidos no estado pedido (os abertos do prazo mais curto ao mais longo; os outros do mais novo ao mais velho,
/// os ultimos 200) e as contas dos abertos.
pub async fn pedidos(b: &Banco, estado: EstadoPedido, agora: OffsetDateTime) -> Resultado<Pedidos> {
    let hoje = hoje(b, agora);
    let ordem = if estado == EstadoPedido::Aberto {
        "d.prazo, d.id"
    } else {
        "d.id DESC"
    };
    let sql = format!("{SELECAO_PEDIDO} WHERE d.estado = ? ORDER BY {ordem} LIMIT 200");
    // antes de pegar a conexao: o prazo pede outra
    let (prazo_dias, prazo_rev) = match prazo(b).await {
        Ok(p) => (Some(p.dias), p.rev),
        // a lista nao depende do prazo novo (cada pedido guarda o seu), e e' nesta tela que ele se conserta
        Err(Erro::Conflito(configuracao::ILEGIVEL)) => (None, 0),
        Err(e) => return Err(e),
    };
    // numa leitura so': a lista e as contas sao do mesmo instante
    let mut c = b.pool().begin().await?;
    let linhas: Vec<LinhaPedido> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(estado.codigo())
        .fetch_all(&mut *c)
        .await?;
    let r = sqlx::query(
        "SELECT COALESCE(sum(estado = 'aberto'), 0), COALESCE(sum(estado = 'aberto' AND prazo < ?1), 0),
                COALESCE(sum(estado = ?2), 0)
         FROM pedido_titular",
    )
    .bind(tempo::data_texto(hoje))
    .bind(estado.codigo())
    .fetch_one(&mut *c)
    .await?;
    Ok(Pedidos {
        itens: linhas.into_iter().map(|l| l.pedido(hoje)).collect(),
        abertos: r.get(0),
        atrasados: r.get(1),
        total: r.get(2),
        prazo_dias,
        prazo_rev,
    })
}

/// Os pedidos da pessoa (de todas as fichas do grupo), do mais novo ao mais velho.
pub async fn da_pessoa(b: &Banco, pessoa_id: i64, agora: OffsetDateTime) -> Resultado<Vec<Pedido>> {
    let mut c = b.pool().acquire().await?;
    let g = grupo(&mut c, pessoa_id).await?;
    let sql = format!(
        "{SELECAO_PEDIDO} WHERE d.pessoa_id IN {} ORDER BY d.id DESC",
        lista(&g.pessoas)
    );
    let linhas: Vec<LinhaPedido> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut *c)
        .await?;
    let hoje = hoje(b, agora);
    Ok(linhas.into_iter().map(|l| l.pedido(hoje)).collect())
}

// ------------------------------------------------------------------ exportar

/// Tudo o que o sistema tem da pessoa (o grupo inteiro), tabela por tabela, e o registro das finalidades (para que,
/// com que base, por quanto tempo, com quem: art. 19 II). Dos envios em duvida, so' os `confirmados`. Grava o evento na
/// trilha.
pub async fn exportar(
    b: &Banco,
    pessoa_id: i64,
    formato: FormatoExportacao,
    confirmados: &[i64],
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<String> {
    let em = tempo::texto(agora);
    // uma transacao de leitura: as tabelas saem todas do mesmo instante, e quem grava enquanto isso nao espera os anexos
    let mut c = b.pool().begin().await?;
    let g = grupo_com(&mut c, pessoa_id, confirmados).await?;
    let mut tabelas = serde_json::Map::new();
    for t in MAPA {
        let linhas = t.linhas(&mut c, &g).await?;
        if !linhas.is_empty() {
            tabelas.insert(t.nome.into(), Value::Array(linhas));
        }
    }
    // desfeita a mescla, a outra ficha e' de outra pessoa: o nome dela nao vai
    let separadas: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM mescla WHERE desfeita_em IS NOT NULL AND id IN {} AND NOT (ficou_id IN {p} AND saiu_id IN {p})",
        lista(&g.mesclas),
        p = lista(&g.pessoas)
    )))
    .fetch_all(&mut *c)
    .await?;
    for e in tabelas
        .get_mut("evento")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let separada = e["alvo_id"]
            .as_i64()
            .is_some_and(|m| separadas.contains(&m));
        if e["alvo"] == "mescla" && separada {
            if let Some(d) = e["dados"].as_object_mut() {
                d.remove("saiu_nome");
                d.remove("ficou_nome");
            }
        }
    }
    let finalidades: Vec<String> = sqlx::query_scalar(
        "SELECT json_object('nome', nome, 'descricao', descricao, 'dados', dados, 'base_legal', base_legal,
                'retencao', retencao, 'acesso', acesso, 'compartilhamento', compartilhamento, 'ativo', ativo)
         FROM finalidade ORDER BY sistema IS NULL, id",
    )
    .fetch_all(&mut *c)
    .await?;
    c.rollback().await?;
    let finalidades: Vec<Value> = finalidades
        .iter()
        .map(|f| serde_json::from_str(f))
        .collect::<Result<_, _>>()?;
    let doc = json!({
        "formato": "gaiacrm360.titular.v1",
        "gerado_em": em,
        "fichas": g.pessoas,
        "tabelas": tabelas,
        "finalidades": finalidades,
    });
    let saida = match formato {
        FormatoExportacao::Json => serde_json::to_string_pretty(&doc)?,
        FormatoExportacao::Csv => csv(&doc),
    };
    // sem o evento gravado a exportacao nao sai
    let mut c = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    evento::registrar(
        &mut c,
        autor,
        &em,
        Novo {
            tipo: tipo::EXPORTADO,
            pessoa_id: Some(pessoa_id),
            alvo: "",
            alvo_id: None,
            dados: json!({ "formato": formato.codigo(), "fichas": g.pessoas.len(),
                           "envios_confirmados": confirmados.len(), "envios_em_duvida": g.em_duvida.len() }),
        },
    )
    .await?;
    c.commit().await?;
    Ok(saida)
}

/// A planilha: uma linha por campo (`tabela;linha;campo;valor`), `;` e UTF-8 com BOM como o Excel no Brasil abre, e
/// celula com cara de formula neutralizada.
fn csv(doc: &Value) -> String {
    let mut s = String::from("\u{FEFF}");
    s.push_str(msg("titular.csv_cabecalho", Idioma::PtBr));
    s.push_str("\r\n");
    let mut linha = |tabela: &str, n: usize, campo: &str, v: &Value| {
        let valor = match v {
            Value::Null => String::new(),
            Value::String(t) => t.clone(),
            outro => outro.to_string(),
        };
        let partes = [
            importacao::celula(tabela),
            n.to_string(),
            importacao::celula(campo),
            importacao::celula(&valor),
        ];
        s.push_str(&partes.join(";"));
        s.push_str("\r\n");
    };
    if let Some(tabelas) = doc["tabelas"].as_object() {
        for (nome, linhas) in tabelas {
            for (n, l) in linhas.as_array().into_iter().flatten().enumerate() {
                for (campo, v) in l.as_object().into_iter().flatten() {
                    // o arquivo nao cabe numa celula: a planilha diz o tamanho e manda ao JSON
                    if mapa::COLUNAS_BYTES.contains(&(nome.as_str(), campo.as_str())) {
                        let bytes = v.as_str().map_or(0, |b| b.len() / 4 * 3);
                        let aviso = msg("titular.csv_arquivo", Idioma::PtBr)
                            .replace("{bytes}", &bytes.to_string());
                        linha(nome, n + 1, campo, &Value::String(aviso));
                        continue;
                    }
                    linha(nome, n + 1, campo, v);
                }
            }
        }
    }
    for (n, f) in doc["finalidades"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        for (campo, v) in f.as_object().into_iter().flatten() {
            linha("finalidade", n + 1, campo, v);
        }
    }
    s
}

// ------------------------------------------------------------------ previa e anonimizacao

/// Os envios que podem ser da pessoa ou de quem divide o contato com ela.
pub async fn envios_em_duvida(b: &Banco, pessoa_id: i64) -> Resultado<Vec<EnvioEmDuvida>> {
    let mut c = b.pool().acquire().await?;
    let g = grupo(&mut c, pessoa_id).await?;
    descrever_envios(&mut c, &g).await
}

async fn descrever_envios(c: &mut SqliteConnection, g: &Grupo) -> Resultado<Vec<EnvioEmDuvida>> {
    let sql = format!(
        "SELECT e.id, e.nome, e.recebida_em, o.nome,
                e.documento <> '' AND EXISTS (SELECT 1 FROM pessoa WHERE id IN {} AND documento <> '')
         FROM entrada e JOIN origem_entrada o ON o.id = e.origem_id
         WHERE e.id IN {} ORDER BY e.id DESC",
        lista(&g.pessoas),
        lista(&g.em_duvida)
    );
    let linhas: Vec<(i64, String, String, String, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(c)
        .await?;
    Ok(linhas
        .into_iter()
        .map(
            |(id, nome, recebida_em, origem_nome, outro_documento)| EnvioEmDuvida {
                id,
                nome,
                recebida_em,
                origem_nome,
                outro_documento,
            },
        )
        .collect())
}

async fn contar(c: &mut SqliteConnection, sql: String) -> Resultado<i64> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_one(c)
        .await?)
}

/// A previa dentro da conexao de quem chama.
async fn previa_em(c: &mut SqliteConnection, g: &Grupo) -> Resultado<PreviaAnonimizacao> {
    let p = lista(&g.pessoas);
    let e = lista(&g.entradas);
    let m = lista(&g.mesclas);
    let linhas = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT id, nome, excluido_em IS NOT NULL, anonimizada_em IS NOT NULL, rev FROM pessoa WHERE id IN {p}
         ORDER BY id"
    )))
    .fetch_all(&mut *c)
    .await?;
    let fichas: Vec<FichaDoTitular> = linhas
        .iter()
        .map(|r| FichaDoTitular {
            id: r.get(0),
            nome: r.get(1),
            excluida: r.get(2),
            anonimizada: r.get(3),
        })
        .collect();
    let revs: Vec<(i64, i64)> = linhas.iter().map(|r| (r.get(0), r.get(4))).collect();
    let eventos = format!(
        "SELECT count(*) FROM evento WHERE anonimizado = 0 AND (pessoa_id IN {p} OR (alvo = 'entrada' AND alvo_id IN \
         {e}) OR (alvo = 'mescla' AND alvo_id IN {m}))"
    );
    let mut v = PreviaAnonimizacao {
        contatos: contar(c, format!("SELECT count(*) FROM pessoa_contato WHERE pessoa_id IN {p}")).await?,
        enderecos: contar(c, format!("SELECT count(*) FROM pessoa_endereco WHERE pessoa_id IN {p}")).await?,
        etiquetas: contar(c, format!("SELECT count(*) FROM pessoa_tag WHERE pessoa_id IN {p}")).await?,
        vinculos: contar(
            c,
            format!("SELECT count(*) FROM vinculo WHERE pessoa_id IN {p} OR empresa_id IN {p}"),
        )
        .await?,
        eventos: contar(c, eventos).await?,
        negocios_fechados: contar(
            c,
            format!("SELECT count(*) FROM negocio WHERE pessoa_id IN {p} AND estado <> 'aberto'"),
        )
        .await?,
        negocios_abertos: contar(
            c,
            format!(
                "SELECT count(*) FROM negocio WHERE pessoa_id IN {p} AND estado = 'aberto' AND excluido_em IS NULL"
            ),
        )
        .await?,
        tarefas_feitas: contar(
            c,
            format!("SELECT count(*) FROM tarefa WHERE pessoa_id IN {p} AND estado = 'feita'"),
        )
        .await?,
        tarefas_abertas: contar(
            c,
            format!(
                "SELECT count(*) FROM tarefa WHERE pessoa_id IN {p} AND estado = 'aberta' AND excluido_em IS NULL"
            ),
        )
        .await?,
        entradas: g.entradas.len() as i64,
        envios_em_duvida: descrever_envios(c, g).await?,
        mesclas: contar(
            c,
            format!("SELECT count(*) FROM mescla WHERE id IN {m} AND registro <> '{{}}'"),
        )
        .await?,
        anexos: contar(c, format!("SELECT count(*) FROM anexo WHERE pessoa_id IN {p}")).await?,
        campos_extras: contar(
            c,
            format!(
                "SELECT count(*) FROM campo_valor WHERE pessoa_id IN {p}
                 OR negocio_id IN (SELECT id FROM negocio WHERE pessoa_id IN {p})"
            ),
        )
        .await?,
        consentimentos: contar(c, format!("SELECT count(*) FROM consentimento WHERE pessoa_id IN {p}")).await?,
        pedidos: contar(c, format!("SELECT count(*) FROM pedido_titular WHERE pessoa_id IN {p}")).await?,
        impressoes: g.chaves.len() as i64,
        bloqueio: None,
        hash: String::new(),
        fichas,
    };
    if v.fichas.iter().all(|f| f.anonimizada) {
        v.bloqueio = Some("titular.ja_anonimizada".into());
    }
    // o hash cobre as fichas (com a revisao), os envios, as mesclas, as chaves e cada conta: mudou no meio, muda o
    // hash
    let base = json!({
        "fichas": revs,
        "entradas": g.entradas,
        "em_duvida": g.em_duvida,
        "mesclas": g.mesclas,
        "chaves": g.chaves,
        "contas": [v.contatos, v.enderecos, v.etiquetas, v.vinculos, v.eventos, v.negocios_fechados,
                   v.negocios_abertos, v.tarefas_feitas, v.tarefas_abertas, v.entradas, v.mesclas,
                   v.consentimentos, v.pedidos, v.anexos, v.campos_extras],
    });
    v.hash = acaso::hex(&Sha256::digest(base.to_string().as_bytes()));
    Ok(v)
}

/// O que a anonimizacao da ficha `pessoa_id` vai fazer. Nada e' gravado.
pub async fn previa(b: &Banco, pessoa_id: i64) -> Resultado<PreviaAnonimizacao> {
    let mut c = b.pool().acquire().await?;
    let g = grupo(&mut c, pessoa_id).await?;
    previa_em(&mut c, &g).await
}

/// O envio perde tudo o que identifica quem mandou: ?1 o marcador, ?2 a data, ?3 o usuario. O novo sai da fila como
/// descartado; os outros guardam a decisao.
fn sql_do_envio(onde: &str) -> String {
    format!(
        "UPDATE entrada SET nome = ?1, documento = '', telefone = '', telefone_chave = '', email = '',
             email_chave = '', empresa = '', mensagem = '', utm_source = '', utm_medium = '',
             utm_campaign = '', utm_term = '', utm_content = '', pagina = '', referencia = '',
             motivo_texto = '',
             motivo = CASE WHEN estado = 'nova' THEN 'outro' ELSE motivo END,
             decidida_em = CASE WHEN estado = 'nova' THEN ?2 ELSE decidida_em END,
             decidida_por = CASE WHEN estado = 'nova' THEN ?3 ELSE decidida_por END,
             estado = CASE WHEN estado = 'nova' THEN 'descartada' ELSE estado END,
             rev = rev + 1, anonimizada_em = ?2
         WHERE {onde}"
    )
}

/// Anonimiza o grupo dentro da transacao de quem chama e poe na lista de supressao do banco. Devolve o registro, que quem
/// chama leva ao arquivo ao lado DEPOIS do commit ([`espelhar`]): antes, um commit que falhasse deixaria no arquivo uma
/// eliminacao que nao houve, e a proxima abertura a faria sozinha.
async fn anonimizar_em(
    c: &mut SqliteConnection,
    b: &Banco,
    g: &Grupo,
    autor: &Autor,
    em: &str,
) -> Resultado<Supressao> {
    let p = lista(&g.pessoas);
    let e = lista(&g.entradas);
    let m = lista(&g.mesclas);
    // o vinculo com outra pessoa ou empresa some: o numero dele, livre, pode ir para outro, e a mescla dela nao o leva
    let vinculos: Vec<(i64, i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, pessoa_id, empresa_id FROM vinculo WHERE pessoa_id IN {p} OR empresa_id IN {p}"
    )))
    .fetch_all(&mut *c)
    .await?;
    for (vinculo, pessoa, empresa) in vinculos {
        mescla::esquecer(&mut *c, pessoa, "vinculos_pessoa", vinculo).await?;
        mescla::esquecer(&mut *c, empresa, "vinculos_empresa", vinculo).await?;
    }
    // cada comando usa os primeiros N parametros: ?1 o marcador, ?2 a data, ?3 o usuario
    let comandos: [(usize, String); 13] = [
        // os eventos primeiro: os desta anonimizacao vem depois e ficam
        (
            0,
            format!(
                "UPDATE evento SET dados = '{{}}', anonimizado = 1 WHERE anonimizado = 0 AND (pessoa_id IN {p} OR \
                 (alvo = 'entrada' AND alvo_id IN {e}) OR (alvo = 'mescla' AND alvo_id IN {m}))"
            ),
        ),
        (0, format!("DELETE FROM pessoa_contato WHERE pessoa_id IN {p}")),
        (0, format!("DELETE FROM pessoa_endereco WHERE pessoa_id IN {p}")),
        (0, format!("DELETE FROM pessoa_tag WHERE pessoa_id IN {p}")),
        (
            0,
            format!("DELETE FROM vinculo WHERE pessoa_id IN {p} OR empresa_id IN {p}"),
        ),
        (
            2,
            format!(
                "UPDATE negocio SET titulo = ?1, titulo_busca = '', motivo_texto = '',
                     excluido_em = CASE WHEN estado = 'aberto' THEN COALESCE(excluido_em, ?2) ELSE excluido_em END,
                     rev = rev + 1, atualizado_em = ?2
                 WHERE pessoa_id IN {p}"
            ),
        ),
        (
            2,
            format!(
                "UPDATE tarefa SET titulo = ?1, titulo_busca = '', resultado = '',
                     excluido_em = CASE WHEN estado = 'aberta' THEN COALESCE(excluido_em, ?2) ELSE excluido_em END,
                     rev = rev + 1, atualizado_em = ?2
                 WHERE pessoa_id IN {p}"
            ),
        ),
        (3, sql_do_envio(&format!("id IN {e}"))),
        (0, format!("UPDATE mescla SET registro = '{{}}' WHERE id IN {m}")),
        // os anexos: os bytes e a linha
        (
            0,
            format!("DELETE FROM anexo_conteudo WHERE anexo_id IN (SELECT id FROM anexo WHERE pessoa_id IN {p})"),
        ),
        (0, format!("DELETE FROM anexo WHERE pessoa_id IN {p}")),
        // os valores de campo customizado da ficha e dos negocios dela
        (
            0,
            format!(
                "DELETE FROM campo_valor WHERE pessoa_id IN {p}
                 OR negocio_id IN (SELECT id FROM negocio WHERE pessoa_id IN {p})"
            ),
        ),
        (
            2,
            format!(
                "UPDATE pessoa SET nome = ?1, nome_busca = '', fantasia = '', documento = '', nascimento = '',
                     origem = '', observacao = '', excluido_em = COALESCE(excluido_em, ?2), anonimizada_em = ?2,
                     rev = rev + 1, atualizado_em = ?2
                 WHERE id IN {p}"
            ),
        ),
    ];
    for (n, sql) in comandos {
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        if n >= 1 {
            q = q.bind(MARCADOR);
        }
        if n >= 2 {
            q = q.bind(em);
        }
        if n >= 3 {
            q = q.bind(autor.usuario_id);
        }
        q.execute(&mut *c).await?;
    }
    // a memoria da consulta do CNPJ: da ficha e dos envios (o empresario individual leva o nome da pessoa)
    sqlx::query(
        "DELETE FROM consulta_cache WHERE assunto = 'cnpj' AND chave IN (SELECT value FROM json_each(?))",
    )
    .bind(serde_json::to_string(&g.documentos)?)
    .execute(&mut *c)
    .await?;
    let mut marca = [0u8; 16];
    acaso::encher(&mut marca)?;
    let marca = acaso::hex(&marca);
    let impressoes: Vec<String> = g.chaves.iter().map(|k| impressao(b, k)).collect();
    let criadas = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT criado_em FROM pessoa WHERE id IN {p} ORDER BY id"
    )))
    .fetch_all(&mut *c)
    .await?;
    let envios = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, recebida_em FROM entrada WHERE id IN {e} ORDER BY id"
    )))
    .fetch_all(&mut *c)
    .await?;
    let r = Supressao {
        marca,
        em: em.to_string(),
        pessoas: g.pessoas.clone(),
        impressoes,
        criadas,
        envios,
    };
    gravar_supressao(c, &r).await?;
    Ok(r)
}

/// Leva o registro ao arquivo ao lado. Falhar aqui nao desfaz a eliminacao, que ja' esta' no banco: a proxima abertura
/// ([`sincronizar`]) acrescenta o que faltar. O registro do servidor diz que falhou: ate' la', um backup de antes
/// restaurado traria a pessoa de volta.
fn espelhar(b: &Banco, r: &Supressao) {
    let Some((banco, _)) = b.arquivo() else {
        return;
    };
    if let Err(e) = acrescentar_no_arquivo(&caminho_da_supressao(banco), &impressao_do_banco(b), r)
    {
        tracing::error!("a lista de supressao ao lado do banco nao recebeu a linha: {e}");
    }
}

/// Anonimiza a pessoa (o grupo inteiro da ficha `pessoa_id`) para atender o pedido de eliminacao aberto, conforme a
/// previa vista (`p.hash`). Nao tem volta.
pub async fn anonimizar(
    b: &Banco,
    pessoa_id: i64,
    p: &PedidoAnonimizacao,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<Anonimizacao> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let g = grupo(&mut tx, pessoa_id).await?;
    let pedido = match linha_pedido(&mut tx, p.pedido_id).await {
        Ok(l) => l,
        Err(Erro::NaoEncontrado) => return Err(Erro::Conflito("titular.pedido_invalido")),
        Err(e) => return Err(e),
    };
    if pedido.tipo() != TipoPedido::Eliminacao
        || pedido.estado() != EstadoPedido::Aberto
        || !g.pessoas.contains(&pedido.pessoa_id)
    {
        return Err(Erro::Conflito("titular.pedido_invalido"));
    }
    let v = previa_em(&mut tx, &g).await?;
    if v.bloqueio.is_some() {
        return Err(Erro::Conflito("titular.ja_anonimizada"));
    }
    if v.hash != p.hash {
        return Err(Erro::Conflito("titular.previa_mudou"));
    }
    // a previa e' a de agora: os envios que quem atende confirmou entram na conta
    let g = if p.envios.is_empty() {
        g
    } else {
        grupo_com(&mut tx, pessoa_id, &p.envios).await?
    };
    let supressao = anonimizar_em(&mut tx, b, &g, autor, &em).await?;
    for ficha in &g.pessoas {
        evento::registrar(
            &mut tx,
            autor,
            &em,
            Novo {
                tipo: tipo::ANONIMIZADA,
                pessoa_id: Some(*ficha),
                alvo: "pedido_titular",
                alvo_id: Some(pedido.id),
                dados: json!({ "pedido_id": pedido.id, "fichas": g.pessoas.len() }),
            },
        )
        .await?;
    }
    resolver(&mut tx, &pedido, AcaoPedido::Atender, None, autor, &em).await?;
    // outro pedido de eliminacao da mesma pessoa, ainda aberto, fica atendido pela mesma anonimizacao
    let outros: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM pedido_titular WHERE pessoa_id IN {} AND tipo = 'eliminacao' AND estado = 'aberto'
         ORDER BY id",
        lista(&g.pessoas)
    )))
    .fetch_all(&mut *tx)
    .await?;
    for id in outros {
        let l = linha_pedido(&mut tx, id).await?;
        resolver(&mut tx, &l, AcaoPedido::Atender, None, autor, &em).await?;
    }
    tx.commit().await?;
    espelhar(b, &supressao);
    Ok(Anonimizacao {
        fichas: g.pessoas,
        em,
    })
}

// ------------------------------------------------------------------ lista de supressao

/// Um registro da lista.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Supressao {
    marca: String,
    em: String,
    pessoas: Vec<i64>,
    impressoes: Vec<String>,
    /// Quando cada uma das `pessoas` (por id) foi cadastrada. Vazio no registro de versao anterior.
    #[serde(default)]
    criadas: Vec<String>,
    /// Os envios: o id e quando chegou.
    #[serde(default)]
    envios: Vec<(i64, String)>,
}

impl Supressao {
    /// A ficha de id `id`, cadastrada em `criado_em`, e' uma das eliminadas? O id sozinho nao basta: num banco que voltou
    /// atras, ele pode ter ido para outra pessoa.
    fn e_a_mesma(&self, id: i64, criado_em: &str) -> bool {
        let Some(k) = self.pessoas.iter().position(|p| *p == id) else {
            return false;
        };
        match self.criadas.get(k) {
            Some(c) => c == criado_em,
            // sem a data guardada: quem nasceu depois da eliminacao nao e'
            None => criado_em <= self.em.as_str(),
        }
    }
}

/// Uma linha do arquivo: o registro e a impressao do banco (o arquivo de outro banco nao vale aqui).
#[derive(serde::Serialize, serde::Deserialize)]
struct LinhaDoArquivo {
    v: u32,
    banco: String,
    #[serde(flatten)]
    registro: Supressao,
}

/// A impressao (HMAC com a chave da lista, em hexadecimal) de um valor que identifica a pessoa (`doc:...`,
/// `contato:...`).
fn impressao(b: &Banco, valor: &str) -> String {
    acaso::hex(&acaso::hmac(b.chave_supressao(), valor.as_bytes()))
}

/// O que diz que o arquivo e' deste banco: a impressao de um texto fixo com a chave da lista.
fn impressao_do_banco(b: &Banco) -> String {
    marca_do_banco(b.chave_supressao())
}

/// A mesma impressao, para quem tem a chave e nao o banco aberto.
pub(crate) fn marca_do_banco(chave_da_lista: &[u8; 32]) -> String {
    acaso::hex(&acaso::hmac(chave_da_lista, b"banco"))[..16].to_string()
}

/// O arquivo da lista, ao lado do banco.
pub fn caminho_da_supressao(banco: &Path) -> PathBuf {
    let mut p = banco.as_os_str().to_owned();
    p.push(".supressao");
    PathBuf::from(p)
}

async fn gravar_supressao(c: &mut SqliteConnection, r: &Supressao) -> Resultado<()> {
    let id = sqlx::query("INSERT INTO supressao (marca, em, pessoas) VALUES (?, ?, ?)")
        .bind(&r.marca)
        .bind(&r.em)
        .bind(serde_json::to_string(&r.pessoas)?)
        .execute(&mut *c)
        .await?
        .last_insert_rowid();
    for i in &r.impressoes {
        sqlx::query(
            "INSERT OR IGNORE INTO supressao_chave (impressao, supressao_id) VALUES (?, ?)",
        )
        .bind(i)
        .bind(id)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

/// O nome do arquivo nas mensagens do registro do servidor.
const NOME_ARQUIVO: &str = "lista de supressao";

fn acrescentar_no_arquivo(arquivo: &Path, banco: &str, r: &Supressao) -> Resultado<()> {
    let linha = serde_json::to_string(&LinhaDoArquivo {
        v: 1,
        banco: banco.to_string(),
        registro: r.clone(),
    })?;
    arquivo_ao_lado::acrescentar(arquivo, NOME_ARQUIVO, &[linha])
}

/// Os registros do arquivo que sao deste banco (o de outro banco fica de fora), e quantas linhas nao se leem.
fn ler_arquivo(arquivo: &Path, banco: &str) -> Resultado<(Vec<Supressao>, usize)> {
    let mut registros = Vec::new();
    let mut ilegiveis = 0;
    for l in arquivo_ao_lado::linhas(arquivo, NOME_ARQUIVO)? {
        match serde_json::from_str::<LinhaDoArquivo>(&l) {
            Ok(l) if l.banco != banco => {}
            Ok(l) if l.v == 1 => registros.push(l.registro),
            _ => ilegiveis += 1,
        }
    }
    Ok((registros, ilegiveis))
}

async fn registros(c: &mut SqliteConnection) -> Resultado<Vec<Supressao>> {
    let linhas = sqlx::query(
        "SELECT s.id, s.marca, s.em, s.pessoas,
                COALESCE((SELECT json_group_array(impressao) FROM supressao_chave WHERE supressao_id = s.id), '[]'),
                (SELECT json_group_array(criado_em) FROM
                    (SELECT criado_em FROM pessoa WHERE id IN (SELECT value FROM json_each(s.pessoas))
                       AND anonimizada_em = s.em ORDER BY id)),
                (SELECT json_group_array(json_array(id, recebida_em)) FROM entrada WHERE anonimizada_em = s.em)
         FROM supressao s ORDER BY s.id",
    )
    .fetch_all(c)
    .await?;
    linhas
        .iter()
        .map(|r| {
            let pessoas: Vec<i64> = serde_json::from_str(r.get::<&str, _>(3))?;
            let mut criadas: Vec<String> = serde_json::from_str(r.get::<&str, _>(5))?;
            // uma data por ficha, na ordem delas; faltando alguma, nenhuma serve
            if criadas.len() != pessoas.len() {
                criadas.clear();
            }
            Ok(Supressao {
                marca: r.get(1),
                em: r.get(2),
                pessoas,
                impressoes: serde_json::from_str(r.get::<&str, _>(4))?,
                criadas,
                envios: serde_json::from_str(r.get::<&str, _>(6))?,
            })
        })
        .collect()
}

/// A pessoa com este documento (normalizado; vazio = nao procura) ou um destes contatos (as chaves de comparacao)
/// pediu a eliminacao.
pub(crate) async fn suprimida(
    c: &mut SqliteConnection,
    b: &Banco,
    documento: &str,
    contatos: &[&str],
) -> Resultado<bool> {
    let mut v = Vec::new();
    if !documento.is_empty() {
        v.push(impressao(b, &format!("doc:{documento}")));
    }
    for k in contatos.iter().filter(|k| !k.is_empty()) {
        v.push(impressao(b, &format!("contato:{k}")));
    }
    if v.is_empty() {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM supressao_chave WHERE impressao IN (SELECT value FROM json_each(?)))",
    )
    .bind(serde_json::to_string(&v)?)
    .fetch_one(c)
    .await?)
}

/// Junta a lista do arquivo ao lado com a do banco, nos dois sentidos. O registro que o banco nao tinha e' de uma
/// eliminacao feita depois deste banco (um backup de antes foi restaurado): as fichas dele que estao aqui com o nome
/// de volta sao anonimizadas de novo, na mesma transacao em que o registro entra. A ficha listada que nao existe
/// aqui fica de fora para sempre: o id dela pode ir, depois, para uma pessoa nova. Roda sozinho ao abrir o banco.
/// Devolve quantas fichas foram anonimizadas de novo.
pub async fn sincronizar(b: &Banco) -> Resultado<usize> {
    let Some((banco, _)) = b.arquivo() else {
        return Ok(0);
    };
    let arquivo = caminho_da_supressao(banco);
    let marca_banco = impressao_do_banco(b);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let no_banco = registros(&mut tx).await?;
    let (do_arquivo, ilegiveis) = ler_arquivo(&arquivo, &marca_banco)?;
    arquivo_ao_lado::avisar_ilegiveis(&mut tx, NOME_ARQUIVO, tipo::SUPRESSAO_ILEGIVEL, ilegiveis)
        .await?;
    let marcas: BTreeSet<String> = do_arquivo.iter().map(|r| r.marca.clone()).collect();
    for r in no_banco.iter().filter(|r| !marcas.contains(&r.marca)) {
        acrescentar_no_arquivo(&arquivo, &marca_banco, r)?;
    }
    // a mesma linha pode estar duas vezes no arquivo (dois backups ao mesmo tempo na mesma pasta): vale uma
    let mut vistas: BTreeSet<String> = no_banco.iter().map(|r| r.marca.clone()).collect();
    let novos: Vec<Supressao> = do_arquivo
        .into_iter()
        .filter(|r| vistas.insert(r.marca.clone()))
        .collect();
    let mut refeitas = 0;
    let mut a_espelhar = Vec::new();
    for r in &novos {
        gravar_supressao(&mut tx, r).await?;
        for id in &r.pessoas {
            let criado_em: Option<String> = sqlx::query_scalar(
                "SELECT criado_em FROM pessoa WHERE id = ? AND anonimizada_em IS NULL",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            if !criado_em.is_some_and(|c| r.e_a_mesma(*id, &c)) {
                continue;
            }
            let em = tempo::agora_texto();
            let g = grupo(&mut tx, *id).await?;
            let autor = Autor::sistema();
            // a lista ja' tem este registro: o novo so' acrescenta o que mudou no grupo
            a_espelhar.push(anonimizar_em(&mut tx, b, &g, &autor, &em).await?);
            for ficha in &g.pessoas {
                evento::registrar(
                    &mut tx,
                    &autor,
                    &em,
                    Novo {
                        tipo: tipo::REAPLICADA,
                        pessoa_id: Some(*ficha),
                        alvo: "",
                        alvo_id: None,
                        dados: json!({ "fichas": g.pessoas.len() }),
                    },
                )
                .await?;
            }
            refeitas += g.pessoas.len();
        }
        // os envios que voltaram e nao sairam com a ficha: ela nao existe neste banco (foi aberta depois do backup), ou quem
        // atendeu e' que disse que eram da pessoa
        let voltaram = envios_do_registro(&mut tx, r).await?;
        if !voltaram.is_empty() {
            let em = tempo::agora_texto();
            apagar_envios(&mut tx, &voltaram, &em).await?;
            evento::registrar(
                &mut tx,
                &Autor::sistema(),
                &em,
                Novo {
                    tipo: tipo::REAPLICADA,
                    pessoa_id: None,
                    alvo: "",
                    alvo_id: None,
                    dados: json!({ "envios": voltaram.len() }),
                },
            )
            .await?;
        }
    }
    tx.commit().await?;
    for r in &a_espelhar {
        espelhar(b, r);
    }
    Ok(refeitas)
}

/// Os envios perdem o que identifica quem mandou, e os eventos e a consulta de CNPJ deles tambem.
async fn apagar_envios(c: &mut SqliteConnection, ids: &[i64], em: &str) -> Resultado<()> {
    let e = lista(ids);
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM consulta_cache WHERE assunto = 'cnpj'
             AND chave IN (SELECT documento FROM entrada WHERE id IN {e} AND documento <> '')"
    )))
    .execute(&mut *c)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(sql_do_envio(&format!("id IN {e}"))))
        .bind(MARCADOR)
        .bind(em)
        .bind(None::<i64>)
        .execute(&mut *c)
        .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE evento SET dados = '{{}}', anonimizado = 1
         WHERE anonimizado = 0 AND alvo = 'entrada' AND alvo_id IN {e}"
    )))
    .execute(c)
    .await?;
    Ok(())
}

/// Os envios do registro que estao neste banco com o conteudo de volta.
async fn envios_do_registro(c: &mut SqliteConnection, r: &Supressao) -> Resultado<Vec<i64>> {
    let mut v = Vec::new();
    for (id, recebida_em) in &r.envios {
        let achou: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM entrada WHERE id = ? AND recebida_em = ? AND anonimizada_em IS NULL",
        )
        .bind(id)
        .bind(recebida_em)
        .fetch_optional(&mut *c)
        .await?;
        v.extend(achou);
    }
    Ok(v)
}

// ------------------------------------------------------------------ quem so' mandou um envio

/// Abre a ficha de quem so' mandou um envio e agora faz um pedido (acesso, eliminacao...): os pedidos, a exportacao e a
/// eliminacao partem da ficha. Nasce inativa, para nao entrar na conta de quem vende. O envio nao muda de estado. Pedida de
/// novo, devolve a mesma ficha; se ja' ha' ficha com o documento ou o contato, devolve [`Erro::Duplicidade`]: o pedido e'
/// por ela, salvo `ignorar_parecidas`.
pub async fn ficha_do_envio(
    b: &Banco,
    entrada_id: i64,
    ignorar_parecidas: bool,
    autor: &Autor,
) -> Resultado<i64> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let ja: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM ({}) WHERE envio = ? ORDER BY id DESC",
        sql_envios_com_ficha()
    )))
    .bind(entrada_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = ja {
        return Ok(id);
    }
    let id =
        entrada::ficha_para_o_titular(&mut tx, b, entrada_id, ignorar_parecidas, autor).await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::FICHA_DO_ENVIO,
            pessoa_id: Some(id),
            alvo: "entrada",
            alvo_id: Some(entrada_id),
            dados: json!({}),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

const CHAVE_GUARDA: &str = "titular.guarda_de_envios";
const GUARDA_FAIXA: std::ops::RangeInclusive<i64> = 0..=3650;

/// Por quanto tempo guardar os envios descartados (0 = sempre, o padrao). O gravado que nao se le e' erro.
pub async fn guarda_de_envios(b: &Banco) -> Resultado<GuardaDeEnvios> {
    guarda_em(b, &mut *b.pool().acquire().await?).await
}

async fn guarda_em(b: &Banco, c: &mut SqliteConnection) -> Resultado<GuardaDeEnvios> {
    let (gravado, rev) = configuracao::ler_com_rev::<PrazoGravado>(b, c, CHAVE_GUARDA).await?;
    match gravado {
        None => Ok(GuardaDeEnvios { dias: 0, rev }),
        Some(g) if GUARDA_FAIXA.contains(&g.dias) => Ok(GuardaDeEnvios { dias: g.dias, rev }),
        Some(_) => Err(configuracao::ilegivel(CHAVE_GUARDA, "fora da faixa")),
    }
}

/// Muda por quanto tempo guardar, com o registro na trilha. `rev` velha = conflito.
pub async fn salvar_guarda_de_envios(
    b: &Banco,
    g: GuardaDeEnvios,
    autor: &Autor,
) -> Resultado<GuardaDeEnvios> {
    if !GUARDA_FAIXA.contains(&g.dias) {
        return Err(Erro::campo("dias", "titular.guarda_invalida"));
    }
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    configuracao::conferir_rev::<PrazoGravado>(b, &mut tx, CHAVE_GUARDA, g.rev, |x| {
        GUARDA_FAIXA.contains(&x.dias)
    })
    .await?;
    let novo = PrazoGravado { dias: g.dias };
    let rev = configuracao::gravar(b, &mut tx, CHAVE_GUARDA, &novo, &em, autor.usuario_id).await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::GUARDA,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "dias": g.dias }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(GuardaDeEnvios { dias: g.dias, rev })
}

/// Apaga o que identifica a pessoa nos envios descartados ha' mais dias que o combinado, e nos eventos deles. O envio com
/// ficha ou com a ficha de um pedido do titular aberta por ele fica: quem cuida e' a ficha. Roda na rotina de 10 em 10
/// minutos; devolve quantos.
pub async fn expurgar_envios(b: &Banco, agora: OffsetDateTime) -> Resultado<usize> {
    if guarda_de_envios(b).await?.dias == 0 {
        return Ok(0);
    }
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    // de novo, com a trava: apagar nao tem volta, e o administrador pode ter mudado o prazo enquanto se esperava a vez
    let dias = guarda_em(b, &mut tx).await?.dias;
    if dias == 0 {
        return Ok(0);
    }
    let ids: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM entrada
         WHERE estado = 'descartada' AND anonimizada_em IS NULL AND pessoa_id IS NULL AND decidida_em < ?
           AND id NOT IN (SELECT envio FROM ({}))
         ORDER BY id LIMIT 1000",
        sql_envios_com_ficha()
    )))
    .bind(tempo::texto(agora - Duration::days(dias)))
    .fetch_all(&mut *tx)
    .await?;
    if ids.is_empty() {
        return Ok(0);
    }
    apagar_envios(&mut tx, &ids, &em).await?;
    evento::registrar(
        &mut tx,
        &Autor::sistema(),
        &em,
        Novo {
            tipo: tipo::EXPURGO,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "quantos": ids.len() }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(ids.len())
}

// ------------------------------------------------------------------ varredura

/// Onde o texto aparece no banco inteiro: `(tabela, coluna, linhas)` de toda coluna de texto de toda tabela (fora a
/// das migracoes). E' a prova da anonimizacao: depois dela, o documento e os contatos da pessoa nao aparecem.
pub async fn varrer(b: &Banco, agulha: &str) -> Resultado<Vec<(String, String, i64)>> {
    if agulha.is_empty() {
        return Ok(Vec::new());
    }
    let mut c = b.pool().acquire().await?;
    let colunas: Vec<(String, String)> = sqlx::query_as(
        "SELECT m.name, p.name FROM sqlite_master m, pragma_table_info(m.name) p
         WHERE m.type = 'table' AND m.name NOT LIKE 'sqlite_%' AND m.name <> '_sqlx_migrations'
           AND upper(p.type) = 'TEXT'
         ORDER BY m.name, p.cid",
    )
    .fetch_all(&mut *c)
    .await?;
    let mut achou = Vec::new();
    for (t, col) in colunas {
        let sql = format!(
            "SELECT count(*) FROM {} WHERE instr({}, ?) > 0",
            aspas(&t),
            aspas(&col)
        );
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(agulha)
            .fetch_one(&mut *c)
            .await?;
        if n > 0 {
            achou.push((t, col, n));
        }
    }
    Ok(achou)
}

#[cfg(test)]
mod testes {
    use super::Destino::{Apaga, Fora};
    use super::*;

    #[test]
    fn lista_vazia_nao_casa_com_nada() {
        assert_eq!(lista(&[]), "(NULL)");
        assert_eq!(lista(&[3, 1]), "(3, 1)");
    }

    #[test]
    fn toda_tabela_do_titular_tem_ordem_e_ancora_com_marcador() {
        for t in MAPA {
            assert!(!t.ordem.is_empty(), "{}", t.nome);
            let fora = t.colunas.iter().all(|(_, d)| *d == Fora);
            assert_eq!(
                fora,
                t.ancora.is_empty(),
                "{}: ancora x destino Fora",
                t.nome
            );
            if !fora {
                assert!(t.ancora.contains('{'), "{}", t.nome);
            }
        }
    }

    #[test]
    fn tabela_que_apaga_apaga_tudo() {
        for t in MAPA {
            let apaga = t.colunas.iter().filter(|(_, d)| *d == Apaga).count();
            assert!(apaga == 0 || apaga == t.colunas.len(), "{}", t.nome);
        }
    }
}
