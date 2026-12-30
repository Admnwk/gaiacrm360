// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mescla de duas fichas da mesma pessoa, com desfazer.
//!
//! Regras:
//! * fichas de tipos diferentes (fisica x juridica) ou com documentos diferentes NAO se mesclam: sao pessoas
//!   diferentes;
//! * o plano mostra, campo a campo, os valores que diferem e o sugerido (o da ficha que fica; vazio nela, o da que
//!   sai; no estagio, o mais adiantado); a pessoa escolhe; a mescla leva o hash do plano visto e, se as fichas
//!   mudaram no meio, nada e' feito;
//! * passa para a que fica: contato que ela nao tem (o mesmo telefone ou e-mail nao duplica), endereco diferente,
//!   etiqueta que falta, vinculo (o vinculo entre as duas fichas nao vira vinculo da ficha com ela mesma), negocios,
//!   tarefas, entradas, anexos (o mesmo arquivo nas duas fica na que sai) e o valor de campo customizado em que a que
//!   fica nao tem valor (havendo nas duas, fica o da que fica); tudo numa transacao, e o que passou fica registrado;
//! * a que sai e' excluida (logicamente) e aponta para a que fica; os eventos nao mudam de ficha (sao imutaveis): a
//!   linha do tempo da que fica le tambem os da que saiu enquanto a mescla vale;
//! * desfazer devolve so' o que ainda esta na ficha que ficou (o que chegou depois fica), volta os campos que nao
//!   mudaram depois da mescla e lista os que mudaram; em cadeia (A absorveu B, depois C absorveu A), desfaz-se a
//!   mais nova primeiro.

use std::collections::BTreeSet;

use crm360_tipos::mescla::{
    CampoMescla, Lado, Mescla, MesclaDesfeita, PedidoMescla, PlanoMescla, ValorMescla,
};
use crm360_tipos::pessoa::Estagio;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqliteConnection};
use time::OffsetDateTime;

use crate::banco::Banco;
use crate::erro::{Erro, Resultado};
use crate::evento::{self, tipo, Autor, Novo};
use crate::pessoa::{self, IDS_DA_FICHA};
use crate::{acaso, tempo, texto};

#[derive(Debug, Clone, sqlx::FromRow)]
struct Lida {
    id: i64,
    tipo: String,
    nome: String,
    fantasia: String,
    documento: String,
    nascimento: String,
    estagio: String,
    origem: String,
    responsavel_id: Option<i64>,
    responsavel_nome: String,
    observacao: String,
    rev: i64,
    exemplo: i64,
}

async fn viva(c: &mut SqliteConnection, id: i64) -> Resultado<Lida> {
    sqlx::query_as(
        "SELECT p.id, p.tipo, p.nome, p.fantasia, p.documento, p.nascimento, p.estagio, p.origem, p.responsavel_id,
                COALESCE(u.nome, '') AS responsavel_nome, p.observacao, p.rev, p.exemplo
         FROM pessoa p LEFT JOIN usuario u ON u.id = p.responsavel_id
         WHERE p.id = ? AND p.excluido_em IS NULL",
    )
    .bind(id)
    .fetch_optional(c)
    .await?
    .ok_or(Erro::NaoEncontrado)
}

/// O valor gravado do campo (o responsavel, pelo id).
fn valor(l: &Lida, campo: CampoMescla) -> String {
    match campo {
        CampoMescla::Nome => l.nome.clone(),
        CampoMescla::Fantasia => l.fantasia.clone(),
        CampoMescla::Documento => l.documento.clone(),
        CampoMescla::Nascimento => l.nascimento.clone(),
        CampoMescla::Estagio => l.estagio.clone(),
        CampoMescla::Origem => l.origem.clone(),
        CampoMescla::Responsavel => l.responsavel_id.map(|i| i.to_string()).unwrap_or_default(),
        CampoMescla::Observacao => l.observacao.clone(),
    }
}

/// O valor para mostrar (o responsavel, pelo nome).
fn para_ver(l: &Lida, campo: CampoMescla) -> String {
    match campo {
        CampoMescla::Responsavel => l.responsavel_nome.clone(),
        c => valor(l, c),
    }
}

fn ordem_do_estagio(codigo: &str) -> u8 {
    match Estagio::do_codigo(codigo) {
        Some(Estagio::Cliente) => 3,
        Some(Estagio::EmNegociacao) => 2,
        Some(Estagio::Interessado) => 1,
        _ => 0,
    }
}

/// O sugerido: o da que fica; vazio nela, o da que sai; no estagio, o mais adiantado.
pub fn sugerido(campo: CampoMescla, ficou: &str, saiu: &str) -> Lado {
    match campo {
        CampoMescla::Estagio if ordem_do_estagio(saiu) > ordem_do_estagio(ficou) => Lado::Saiu,
        CampoMescla::Estagio => Lado::Ficou,
        _ if ficou.trim().is_empty() && !saiu.trim().is_empty() => Lado::Saiu,
        _ => Lado::Ficou,
    }
}

/// Por que nao se mesclam, ou `None`.
fn bloqueio(f: &Lida, s: &Lida) -> Option<&'static str> {
    if f.tipo != s.tipo {
        return Some("mescla.tipos_diferentes");
    }
    // exemplo com real: o real sairia junto ao remover os exemplos (ou o exemplo ficaria como real)
    if f.exemplo != s.exemplo {
        return Some("mescla.exemplo");
    }
    if !f.documento.is_empty() && !s.documento.is_empty() && f.documento != s.documento {
        return Some("mescla.documentos_diferentes");
    }
    None
}

/// As linhas da que sai que passam para a que fica.
#[derive(Debug, Default)]
struct Passa {
    contatos: Vec<i64>,
    enderecos: Vec<i64>,
    tags: Vec<String>,
    vinculos_pessoa: Vec<i64>,
    vinculos_empresa: Vec<i64>,
    negocios: Vec<i64>,
    tarefas: Vec<i64>,
    entradas: Vec<i64>,
    anexos: Vec<i64>,
    campos_extras: Vec<i64>,
}

async fn ids(c: &mut SqliteConnection, sql: &'static str, id: i64) -> Resultado<Vec<i64>> {
    Ok(sqlx::query_scalar(sql).bind(id).fetch_all(c).await?)
}

async fn o_que_passa(c: &mut SqliteConnection, f: i64, s: i64) -> Resultado<Passa> {
    let mut p = Passa::default();
    // contato: o mesmo telefone ou e-mail (pela chave) ou o mesmo valor (site, rede) nao passa
    let da_ficou: Vec<(String, String, String)> =
        sqlx::query_as("SELECT tipo, valor, chave FROM pessoa_contato WHERE pessoa_id = ?")
            .bind(f)
            .fetch_all(&mut *c)
            .await?;
    let da_saiu: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT id, tipo, valor, chave FROM pessoa_contato WHERE pessoa_id = ? ORDER BY id",
    )
    .bind(s)
    .fetch_all(&mut *c)
    .await?;
    for (id, t, v, k) in da_saiu {
        let repetido = da_ficou.iter().any(|(tf, vf, kf)| {
            if k.is_empty() {
                *tf == t && texto::comparavel(vf) == texto::comparavel(&v)
            } else {
                *kf == k
            }
        });
        if !repetido {
            p.contatos.push(id);
        }
    }
    const ENDERECO: &str = "SELECT id, cep || '|' || logradouro || '|' || numero || '|' || complemento || '|' || bairro
                            || '|' || cidade || '|' || uf FROM pessoa_endereco WHERE pessoa_id = ? ORDER BY id";
    let ef: BTreeSet<String> = sqlx::query_as::<_, (i64, String)>(ENDERECO)
        .bind(f)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(|(_, e)| texto::comparavel(&e))
        .collect();
    for (id, e) in sqlx::query_as::<_, (i64, String)>(ENDERECO)
        .bind(s)
        .fetch_all(&mut *c)
        .await?
    {
        if !ef.contains(&texto::comparavel(&e)) {
            p.enderecos.push(id);
        }
    }
    let tf: BTreeSet<String> = sqlx::query_scalar("SELECT tag FROM pessoa_tag WHERE pessoa_id = ?")
        .bind(f)
        .fetch_all(&mut *c)
        .await?
        .iter()
        .map(|t: &String| pessoa::etiqueta_limpa(t))
        .collect();
    let ts: BTreeSet<String> = sqlx::query_scalar("SELECT tag FROM pessoa_tag WHERE pessoa_id = ?")
        .bind(s)
        .fetch_all(&mut *c)
        .await?
        .iter()
        .map(|t: &String| pessoa::etiqueta_limpa(t))
        .collect();
    p.tags = ts.difference(&tf).cloned().collect();
    // vinculo da que sai com uma empresa: passa, menos com a propria ficha que fica (seria ela com ela mesma) ou com
    // empresa que a que fica ja' tem
    p.vinculos_pessoa = sqlx::query_scalar(
        "SELECT v.id FROM vinculo v WHERE v.pessoa_id = ?2 AND v.empresa_id <> ?1
           AND NOT EXISTS (SELECT 1 FROM vinculo w WHERE w.pessoa_id = ?1 AND w.empresa_id = v.empresa_id)
         ORDER BY v.id",
    )
    .bind(f)
    .bind(s)
    .fetch_all(&mut *c)
    .await?;
    p.vinculos_empresa = sqlx::query_scalar(
        "SELECT v.id FROM vinculo v WHERE v.empresa_id = ?2 AND v.pessoa_id <> ?1
           AND NOT EXISTS (SELECT 1 FROM vinculo w WHERE w.empresa_id = ?1 AND w.pessoa_id = v.pessoa_id)
         ORDER BY v.id",
    )
    .bind(f)
    .bind(s)
    .fetch_all(&mut *c)
    .await?;
    p.negocios = ids(
        c,
        "SELECT id FROM negocio WHERE pessoa_id = ? ORDER BY id",
        s,
    )
    .await?;
    p.tarefas = ids(
        c,
        "SELECT id FROM tarefa WHERE pessoa_id = ? ORDER BY id",
        s,
    )
    .await?;
    p.entradas = ids(
        c,
        "SELECT id FROM entrada WHERE pessoa_id = ? ORDER BY id",
        s,
    )
    .await?;
    // o mesmo arquivo nas duas fichas fica na que sai: a que fica ja' o tem
    p.anexos = sqlx::query_scalar(
        "SELECT a.id FROM anexo a WHERE a.pessoa_id = ?2
           AND NOT EXISTS (SELECT 1 FROM anexo b WHERE b.pessoa_id = ?1 AND b.sha256 = a.sha256)
         ORDER BY a.id",
    )
    .bind(f)
    .bind(s)
    .fetch_all(&mut *c)
    .await?;
    // o valor de campo customizado so' onde a que fica nao tem: havendo nas duas, fica o da que fica
    p.campos_extras = sqlx::query_scalar(
        "SELECT v.id FROM campo_valor v WHERE v.pessoa_id = ?2
           AND NOT EXISTS (SELECT 1 FROM campo_valor w WHERE w.pessoa_id = ?1 AND w.campo_id = v.campo_id)
         ORDER BY v.id",
    )
    .bind(f)
    .bind(s)
    .fetch_all(&mut *c)
    .await?;
    Ok(p)
}

/// O plano (e o que passa), dentro da conexao de quem chama.
async fn plano_em(
    c: &mut SqliteConnection,
    pedido: &PedidoMescla,
) -> Resultado<(PlanoMescla, Lida, Lida, Passa)> {
    if pedido.ficou_id == pedido.saiu_id {
        return Err(Erro::campo("saiu_id", "mescla.mesma_ficha"));
    }
    let f = viva(&mut *c, pedido.ficou_id).await?;
    let s = viva(&mut *c, pedido.saiu_id).await?;
    let campos: Vec<ValorMescla> = CampoMescla::TODOS
        .into_iter()
        .filter(|campo| valor(&f, *campo) != valor(&s, *campo))
        .map(|campo| {
            let escolha = pedido
                .escolhas
                .iter()
                .find(|e| e.campo == campo)
                .map(|e| e.lado)
                .unwrap_or_else(|| sugerido(campo, &valor(&f, campo), &valor(&s, campo)));
            ValorMescla {
                campo,
                ficou: para_ver(&f, campo),
                saiu: para_ver(&s, campo),
                escolha,
            }
        })
        .collect();
    let passa = o_que_passa(&mut *c, f.id, s.id).await?;
    let sql = format!("SELECT count(*) FROM evento WHERE pessoa_id IN {IDS_DA_FICHA}");
    let eventos: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(s.id)
        .fetch_one(&mut *c)
        .await?;
    let mut plano = PlanoMescla {
        ficou_id: f.id,
        ficou_nome: f.nome.clone(),
        saiu_id: s.id,
        saiu_nome: s.nome.clone(),
        campos,
        contatos: passa.contatos.len() as i64,
        enderecos: passa.enderecos.len() as i64,
        etiquetas: passa.tags.len() as i64,
        vinculos: (passa.vinculos_pessoa.len() + passa.vinculos_empresa.len()) as i64,
        negocios: passa.negocios.len() as i64,
        tarefas: passa.tarefas.len() as i64,
        entradas: passa.entradas.len() as i64,
        anexos: passa.anexos.len() as i64,
        campos_extras: passa.campos_extras.len() as i64,
        eventos,
        bloqueio: bloqueio(&f, &s).map(String::from),
        hash: String::new(),
    };
    // o hash cobre as revisoes das duas fichas, as escolhas e o que passa: qualquer mudanca no meio muda o hash
    let base = json!({
        "f": f.rev, "s": s.rev,
        "campos": plano.campos.iter().map(|v| (v.campo.codigo(), &v.ficou, &v.saiu, v.escolha == Lado::Saiu)).collect::<Vec<_>>(),
        "passa": [&passa.contatos, &passa.enderecos, &passa.vinculos_pessoa, &passa.vinculos_empresa,
                  &passa.negocios, &passa.tarefas, &passa.entradas, &passa.anexos, &passa.campos_extras],
        "tags": &passa.tags,
    });
    plano.hash = acaso::hex(&Sha256::digest(base.to_string().as_bytes()));
    Ok((plano, f, s, passa))
}

/// O plano da mescla: o que fica de cada ficha e o que passa. Nada e' gravado.
pub async fn planejar(b: &Banco, pedido: &PedidoMescla) -> Resultado<PlanoMescla> {
    let mut c = b.pool().acquire().await?;
    Ok(plano_em(&mut c, pedido).await?.0)
}

async fn mover(
    c: &mut SqliteConnection,
    sql: &'static str,
    para: i64,
    ids: &[i64],
) -> Resultado<()> {
    for id in ids {
        sqlx::query(sql)
            .bind(para)
            .bind(id)
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}

/// Mescla: a que sai passa para a que fica, conforme o plano visto (`pedido.hash`). Devolve o id da mescla.
pub async fn mesclar(
    b: &Banco,
    pedido: &PedidoMescla,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<i64> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let (plano, f, s, passa) = plano_em(&mut tx, pedido).await?;
    if let Some(motivo) = bloqueio(&f, &s) {
        return Err(Erro::Conflito(motivo));
    }
    if plano.hash != pedido.hash {
        return Err(Erro::Conflito("mescla.plano_mudou"));
    }
    // a que sai primeiro: excluida, o documento dela fica livre para a que fica, se for o escolhido
    sqlx::query(
        "UPDATE pessoa SET excluido_em = ?, mesclada_em = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?",
    )
    .bind(&em)
    .bind(f.id)
    .bind(&em)
    .bind(s.id)
    .execute(&mut *tx)
    .await?;
    // os campos escolhidos da que sai
    let mut depois = f.clone();
    let mut mudaram = Vec::new();
    for v in plano.campos.iter().filter(|v| v.escolha == Lado::Saiu) {
        mudaram.push(v.campo.codigo());
        match v.campo {
            CampoMescla::Nome => depois.nome = s.nome.clone(),
            CampoMescla::Fantasia => depois.fantasia = s.fantasia.clone(),
            CampoMescla::Documento => depois.documento = s.documento.clone(),
            CampoMescla::Nascimento => depois.nascimento = s.nascimento.clone(),
            CampoMescla::Estagio => depois.estagio = s.estagio.clone(),
            CampoMescla::Origem => depois.origem = s.origem.clone(),
            CampoMescla::Responsavel => depois.responsavel_id = s.responsavel_id,
            CampoMescla::Observacao => depois.observacao = s.observacao.clone(),
        }
    }
    gravar_campos(&mut tx, &depois, &em).await?;
    mover(
        &mut tx,
        "UPDATE pessoa_contato SET pessoa_id = ?, principal = 0 WHERE id = ?",
        f.id,
        &passa.contatos,
    )
    .await?;
    mover(
        &mut tx,
        "UPDATE pessoa_endereco SET pessoa_id = ?, principal = 0 WHERE id = ?",
        f.id,
        &passa.enderecos,
    )
    .await?;
    for t in &passa.tags {
        sqlx::query("INSERT OR IGNORE INTO pessoa_tag (pessoa_id, tag) VALUES (?, ?)")
            .bind(f.id)
            .bind(t)
            .execute(&mut *tx)
            .await?;
    }
    mover(
        &mut tx,
        "UPDATE vinculo SET pessoa_id = ? WHERE id = ?",
        f.id,
        &passa.vinculos_pessoa,
    )
    .await?;
    mover(
        &mut tx,
        "UPDATE vinculo SET empresa_id = ? WHERE id = ?",
        f.id,
        &passa.vinculos_empresa,
    )
    .await?;
    mover(
        &mut tx,
        "UPDATE negocio SET pessoa_id = ? WHERE id = ?",
        f.id,
        &passa.negocios,
    )
    .await?;
    mover(
        &mut tx,
        "UPDATE tarefa SET pessoa_id = ? WHERE id = ?",
        f.id,
        &passa.tarefas,
    )
    .await?;
    mover(
        &mut tx,
        "UPDATE entrada SET pessoa_id = ? WHERE id = ?",
        f.id,
        &passa.entradas,
    )
    .await?;
    mover(
        &mut tx,
        "UPDATE anexo SET pessoa_id = ? WHERE id = ?",
        f.id,
        &passa.anexos,
    )
    .await?;
    mover(
        &mut tx,
        "UPDATE campo_valor SET pessoa_id = ? WHERE id = ?",
        f.id,
        &passa.campos_extras,
    )
    .await?;
    let registro = json!({
        "antes": campos_json(&f),
        "depois": campos_json(&depois),
        "contatos": passa.contatos, "enderecos": passa.enderecos, "tags": passa.tags,
        "vinculos_pessoa": passa.vinculos_pessoa, "vinculos_empresa": passa.vinculos_empresa,
        "negocios": passa.negocios, "tarefas": passa.tarefas, "entradas": passa.entradas,
        "anexos": passa.anexos, "campos_extras": passa.campos_extras,
    });
    let id = sqlx::query(
        "INSERT INTO mescla (ficou_id, saiu_id, registro, feita_em, feita_por) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(f.id)
    .bind(s.id)
    .bind(registro.to_string())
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
            tipo: tipo::PESSOA_MESCLADA,
            pessoa_id: Some(f.id),
            alvo: "mescla",
            alvo_id: Some(id),
            dados: json!({ "saiu_id": s.id, "saiu_nome": s.nome, "campos": mudaram }),
        },
    )
    .await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::PESSOA_ABSORVIDA,
            pessoa_id: Some(s.id),
            alvo: "mescla",
            alvo_id: Some(id),
            dados: json!({ "ficou_id": f.id, "ficou_nome": f.nome }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

fn campos_json(l: &Lida) -> Value {
    let mut m = serde_json::Map::new();
    for c in CampoMescla::TODOS {
        m.insert(c.codigo().into(), Value::from(valor(l, c)));
    }
    Value::Object(m)
}

async fn gravar_campos(c: &mut SqliteConnection, l: &Lida, em: &str) -> Resultado<()> {
    sqlx::query(
        "UPDATE pessoa SET nome = ?, nome_busca = ?, fantasia = ?, documento = ?, nascimento = ?, estagio = ?,
                origem = ?, responsavel_id = ?, observacao = ?, rev = rev + 1, atualizado_em = ?
         WHERE id = ?",
    )
    .bind(&l.nome)
    .bind(texto::comparavel(&format!("{} {}", l.nome, l.fantasia)))
    .bind(&l.fantasia)
    .bind(&l.documento)
    .bind(&l.nascimento)
    .bind(&l.estagio)
    .bind(&l.origem)
    .bind(l.responsavel_id)
    .bind(&l.observacao)
    .bind(em)
    .bind(l.id)
    .execute(c)
    .await?;
    Ok(())
}

/// As mesclas em que a ficha ficou (as valendo e as desfeitas), da mais recente.
pub async fn da_ficha(b: &Banco, pessoa_id: i64) -> Resultado<Vec<Mescla>> {
    let linhas = sqlx::query(
        "SELECT m.id, m.ficou_id, m.saiu_id, p.nome, m.feita_em, COALESCE(u.nome, ''), m.desfeita_em, m.rev
         FROM mescla m JOIN pessoa p ON p.id = m.saiu_id LEFT JOIN usuario u ON u.id = m.feita_por
         WHERE m.ficou_id = ? ORDER BY m.id DESC",
    )
    .bind(pessoa_id)
    .fetch_all(b.pool())
    .await?;
    Ok(linhas
        .iter()
        .map(|r| Mescla {
            id: r.get(0),
            ficou_id: r.get(1),
            saiu_id: r.get(2),
            saiu_nome: r.get(3),
            feita_em: r.get(4),
            feita_por: r.get(5),
            desfeita_em: r.get(6),
            rev: r.get(7),
        })
        .collect())
}

/// O registro do que a mescla fez nao se le: desfazer pela metade perderia o responsavel e linhas dizendo que deu certo.
fn registro_ilegivel(chave: &str) -> Erro {
    Erro::Interno(format!("registro da mescla: `{chave}` nao se le"))
}

/// Os ids da lista `chave`. Sem a chave (mescla de antes de a tabela existir) nao ha' o que devolver.
fn ids_do(registro: &Value, chave: &str) -> Resultado<Vec<i64>> {
    let Some(v) = registro.get(chave) else {
        return Ok(Vec::new());
    };
    v.as_array()
        .and_then(|v| v.iter().map(Value::as_i64).collect())
        .ok_or_else(|| registro_ilegivel(chave))
}

/// O valor de um campo da ficha antes e depois da mescla. O campo que a mescla nao conhecia falta nos dois lados: vazio.
fn antes_e_depois(registro: &Value, campo: &str) -> Resultado<(String, String)> {
    let lado = |quando: &str| {
        let campos = registro.get(quando).and_then(Value::as_object);
        campos
            .map(|o| o.get(campo))
            .ok_or_else(|| registro_ilegivel(quando))
    };
    match (lado("antes")?, lado("depois")?) {
        (None, None) => Ok(Default::default()),
        (Some(Value::String(a)), Some(Value::String(d))) => Ok((a.clone(), d.clone())),
        _ => Err(registro_ilegivel(campo)),
    }
}

/// Desfaz a mescla: a ficha que saiu volta, com o que ainda esta na que ficou; os campos da que ficou que nao
/// mudaram depois voltam ao que eram.
pub async fn desfazer(
    b: &Banco,
    id: i64,
    rev: i64,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<MesclaDesfeita> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let m = sqlx::query(
        "SELECT ficou_id, saiu_id, registro, desfeita_em, rev FROM mescla WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Erro::NaoEncontrado)?;
    let (ficou, saiu): (i64, i64) = (m.get(0), m.get(1));
    let registro: Value = serde_json::from_str(m.get::<&str, _>(2))?;
    let desfeita: Option<String> = m.get(3);
    let rev_atual: i64 = m.get(4);
    if desfeita.is_some() {
        return Err(Erro::Conflito("mescla.ja_desfeita"));
    }
    if rev_atual != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    // a pessoa foi anonimizada: o registro do que passou foi apagado e nao ha' o que devolver
    if registro.get("antes").is_none() {
        return Err(Erro::Conflito("mescla.anonimizada"));
    }
    // a que ficou saiu depois numa outra mescla (ou foi excluida): desfaz-se a mais nova primeiro
    let f = match viva(&mut tx, ficou).await {
        Ok(f) => f,
        Err(Erro::NaoEncontrado) => return Err(Erro::Conflito("mescla.desfazer_a_mais_nova")),
        Err(e) => return Err(e),
    };
    // os campos: volta o que ainda esta como a mescla deixou; o que mudou depois fica
    let mut volta = f.clone();
    let mut mantidos = Vec::new();
    for c in CampoMescla::TODOS {
        let (antes, depois) = antes_e_depois(&registro, c.codigo())?;
        if antes == depois {
            continue;
        }
        if valor(&f, c) != depois {
            mantidos.push(c);
            continue;
        }
        match c {
            CampoMescla::Nome => volta.nome = antes,
            CampoMescla::Fantasia => volta.fantasia = antes,
            CampoMescla::Documento => volta.documento = antes,
            CampoMescla::Nascimento => volta.nascimento = antes,
            CampoMescla::Estagio => volta.estagio = antes,
            CampoMescla::Origem => volta.origem = antes,
            CampoMescla::Responsavel => {
                volta.responsavel_id = match antes.as_str() {
                    "" => None,
                    id => Some(id.parse().map_err(|_| registro_ilegivel(c.codigo()))?),
                }
            }
            CampoMescla::Observacao => volta.observacao = antes,
        }
    }
    gravar_campos(&mut tx, &volta, &em).await?;
    // a que saiu volta, se o documento dela estiver livre
    let doc_saiu: String = sqlx::query_scalar("SELECT documento FROM pessoa WHERE id = ?")
        .bind(saiu)
        .fetch_one(&mut *tx)
        .await?;
    if !doc_saiu.is_empty() {
        let outra: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM pessoa WHERE documento = ? AND excluido_em IS NULL AND id <> ?",
        )
        .bind(&doc_saiu)
        .bind(saiu)
        .fetch_optional(&mut *tx)
        .await?;
        if outra.is_some() {
            return Err(Erro::Conflito("mescla.documento_em_uso"));
        }
    }
    sqlx::query(
        "UPDATE pessoa SET excluido_em = NULL, mesclada_em = NULL, rev = rev + 1, atualizado_em = ? WHERE id = ?",
    )
    .bind(&em)
    .bind(saiu)
    .execute(&mut *tx)
    .await?;
    // devolve so' o que ainda esta na que ficou
    let devolver =
        |tabela_sql: &'static str, chave: &'static str| (tabela_sql, ids_do(&registro, chave));
    for (sql, lista) in [
        devolver(
            "UPDATE pessoa_contato SET pessoa_id = ?1 WHERE id = ?2 AND pessoa_id = ?3",
            "contatos",
        ),
        devolver(
            "UPDATE pessoa_endereco SET pessoa_id = ?1 WHERE id = ?2 AND pessoa_id = ?3",
            "enderecos",
        ),
        devolver(
            "UPDATE vinculo SET pessoa_id = ?1 WHERE id = ?2 AND pessoa_id = ?3",
            "vinculos_pessoa",
        ),
        devolver(
            "UPDATE vinculo SET empresa_id = ?1 WHERE id = ?2 AND empresa_id = ?3",
            "vinculos_empresa",
        ),
        devolver(
            "UPDATE negocio SET pessoa_id = ?1 WHERE id = ?2 AND pessoa_id = ?3",
            "negocios",
        ),
        devolver(
            "UPDATE tarefa SET pessoa_id = ?1 WHERE id = ?2 AND pessoa_id = ?3",
            "tarefas",
        ),
        devolver(
            "UPDATE entrada SET pessoa_id = ?1 WHERE id = ?2 AND pessoa_id = ?3",
            "entradas",
        ),
        devolver(
            "UPDATE anexo SET pessoa_id = ?1 WHERE id = ?2 AND pessoa_id = ?3",
            "anexos",
        ),
        devolver(
            "UPDATE campo_valor SET pessoa_id = ?1 WHERE id = ?2 AND pessoa_id = ?3",
            "campos_extras",
        ),
    ] {
        for i in lista? {
            sqlx::query(sql)
                .bind(saiu)
                .bind(i)
                .bind(ficou)
                .execute(&mut *tx)
                .await?;
        }
    }
    // tarefa criada depois na que ficou para um negocio que volta acompanha o negocio
    let negocios = ids_do(&registro, "negocios")?;
    for n in &negocios {
        sqlx::query("UPDATE tarefa SET pessoa_id = ?1 WHERE negocio_id = ?2 AND pessoa_id = ?3")
            .bind(saiu)
            .bind(n)
            .bind(ficou)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(tags) = registro.get("tags") {
        let tags = tags.as_array().ok_or_else(|| registro_ilegivel("tags"))?;
        for t in tags {
            let t = t.as_str().ok_or_else(|| registro_ilegivel("tags"))?;
            let [limpa, separada] = pessoa::etiqueta_gravada(t);
            sqlx::query("DELETE FROM pessoa_tag WHERE pessoa_id = ? AND tag IN (?, ?)")
                .bind(ficou)
                .bind(limpa)
                .bind(separada)
                .execute(&mut *tx)
                .await?;
        }
    }
    let r = sqlx::query(
        "UPDATE mescla SET desfeita_em = ?, desfeita_por = ?, rev = rev + 1 WHERE id = ? AND rev = ? AND desfeita_em IS NULL",
    )
    .bind(&em)
    .bind(autor.usuario_id)
    .bind(id)
    .bind(rev)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() != 1 {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let dados = json!({ "mescla_id": id, "ficou_id": ficou, "saiu_id": saiu });
    for p in [ficou, saiu] {
        evento::registrar(
            &mut tx,
            autor,
            &em,
            Novo {
                tipo: tipo::MESCLA_DESFEITA,
                pessoa_id: Some(p),
                alvo: "mescla",
                alvo_id: Some(id),
                dados: dados.clone(),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(MesclaDesfeita {
        saiu_id: saiu,
        campos_mantidos: mantidos,
    })
}
