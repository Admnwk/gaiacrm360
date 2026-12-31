// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Finalidades, termos e consentimentos (LGPD arts. 7, 8 e 37).
//!
//! Regras:
//! * a finalidade diz para que o dado e' usado, com a base legal (art. 7) e o registro da operacao (art. 37). As duas
//!   da instalacao (`atendimento` e `marketing`) nao se desligam, e o marketing e' sempre por consentimento: e' ele
//!   que os formularios pedem;
//! * o termo e' o texto que a pessoa le. Cada versao fica para sempre (o banco recusa mudar ou apagar): o controlador
//!   prova o que a pessoa viu (art. 8 par. 2). Publicar texto novo cria outra versao; `pede_renovar` = a mudanca
//!   altera a finalidade e quem consentiu antes precisa consentir de novo (art. 8 par. 6);
//! * o consentimento e' so' de insercao: conceder e revogar sao registros e o estado de agora e' o mais novo. O aceite
//!   que veio num envio vale da hora em que o envio chegou, nao da hora em que alguem o aceitou: a recusa registrada
//!   nesse meio tempo prevalece. Revogar sem ter concedido vale (recusa explicita, art. 8 par. 5). Conceder pede o termo VIGENTE que a
//!   pessoa ouviu ou leu: se outro texto foi publicado no meio, e' conflito;
//! * ficha excluida (inclusive a mesclada noutra) nao recebe registro, e a mescla nao leva o consentimento para a
//!   ficha que fica: quem consentiu foi o cadastro, e o conservador e' perguntar de novo. A recusa vai: a pessoa e' a
//!   mesma, e a recusa mais nova em qualquer ficha dela vale ate' ela consentir de novo (arts. 8 par. 5 e 18 IX);
//! * quem chega pela planilha nunca entra como "consentiu" (a planilha nao prova o aceite); quem chega pelo
//!   formulario com a caixa marcada ganha o registro quando a entrada e' aceita ou juntada, com o termo que viu.

use std::collections::BTreeMap;

use crm360_tipos::consentimento::{
    Acao, AlteraFinalidade, BaseLegal, Canal, CartaoConsentimento, ConsentimentosDaPessoa,
    EstadoConsentimento, Finalidade, MotivoRevogacao, NovaFinalidade, NovoConsentimento, NovoTermo,
    Registro, Termo,
};
use crm360_tipos::pessoa::Gravado;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqliteConnection};
use unicode_normalization::UnicodeNormalization;

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::mensagens::{texto as msg, Idioma};
use crate::pessoa::IDS_DA_FICHA;
use crate::{acaso, tempo, texto};

/// Tipos de evento.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// A pessoa consentiu; `dados`: `finalidade_id`, `finalidade`, `versao`, `canal` e, pela entrada, `entrada_id`.
    pub const CONCEDIDO: Codigo = "consentimento.concedido";
    /// A pessoa revogou; `dados`: `finalidade_id`, `finalidade`, `canal`, `motivo`.
    pub const REVOGADO: Codigo = "consentimento.revogado";
    /// Finalidade criada ou alterada, ou texto publicado (trilha); `dados.acao` diz o que foi feito.
    pub const FINALIDADE: Codigo = "finalidade.configurada";
}

/// Tamanhos maximos, em caracteres.
mod limite {
    pub(super) const NOME: usize = 80;
    pub(super) const CAMPO: usize = 1000;
    pub(super) const TERMO: usize = 4000;
}

/// O texto como fica guardado: sem espaco nas pontas, Unicode NFC e fim de linha `\n`. A impressao e' calculada
/// sobre esta forma, entao o mesmo texto da' a mesma impressao em qualquer lugar.
pub fn normalizar_termo(texto: &str) -> String {
    texto
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .nfc()
        .collect()
}

/// O SHA-256 do texto normalizado, em hexadecimal.
pub fn impressao(texto: &str) -> String {
    acaso::hex(&Sha256::digest(normalizar_termo(texto).as_bytes()))
}

// ------------------------------------------------------------------ semente

/// Os textos das finalidades da instalacao, do catalogo, na primeira partida (`rev = 0`). Depois, cada organizacao
/// muda como quiser: rodar de novo nao mexe no que ja' foi escrito.
pub(crate) async fn semear(pool: &sqlx::SqlitePool) -> Resultado<()> {
    let em = tempo::agora_texto();
    let t = |c: &str| msg(c, Idioma::PtBr).to_string();
    for sistema in ["atendimento", "marketing"] {
        let p = format!("semente.finalidade.{sistema}");
        sqlx::query(
            "UPDATE finalidade SET nome = ?, descricao = ?, dados = ?, retencao = ?, acesso = ?,
                    compartilhamento = ?, rev = 1, atualizado_em = ?
             WHERE sistema = ? AND rev = 0",
        )
        .bind(t(&p))
        .bind(t(&format!("{p}.descricao")))
        .bind(t(&format!("{p}.dados")))
        .bind(t(&format!("{p}.retencao")))
        .bind(t(&format!("{p}.acesso")))
        .bind(t(&format!("{p}.compartilhamento")))
        .bind(&em)
        .bind(sistema)
        .execute(pool)
        .await?;
    }
    Ok(())
}

// ------------------------------------------------------------------ leitura

#[derive(sqlx::FromRow)]
struct LinhaTermo {
    id: i64,
    finalidade_id: i64,
    versao: i64,
    texto: String,
    pede_renovar: i64,
    publicado_em: String,
    publicado_por: String,
}

const SELECAO_TERMO: &str =
    "SELECT t.id, t.finalidade_id, t.versao, t.texto, t.pede_renovar, t.publicado_em,
        COALESCE(u.nome, '') AS publicado_por
    FROM termo t LEFT JOIN usuario u ON u.id = t.publicado_por";

impl LinhaTermo {
    fn termo(self) -> Termo {
        Termo {
            impressao: impressao(&self.texto),
            id: self.id,
            finalidade_id: self.finalidade_id,
            versao: self.versao,
            texto: self.texto,
            pede_renovar: self.pede_renovar == 1,
            publicado_em: self.publicado_em,
            publicado_por: self.publicado_por,
        }
    }
}

/// O texto vigente (a versao mais nova) da finalidade.
async fn vigente(c: &mut SqliteConnection, finalidade_id: i64) -> Resultado<Option<Termo>> {
    let sql = format!("{SELECAO_TERMO} WHERE t.finalidade_id = ? ORDER BY t.versao DESC LIMIT 1");
    let l: Option<LinhaTermo> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(finalidade_id)
        .fetch_optional(c)
        .await?;
    Ok(l.map(LinhaTermo::termo))
}

#[derive(sqlx::FromRow)]
struct LinhaFinalidade {
    id: i64,
    sistema: Option<String>,
    nome: String,
    descricao: String,
    dados: String,
    base_legal: String,
    retencao: String,
    acesso: String,
    compartilhamento: String,
    ativo: i64,
    rev: i64,
}

const SELECAO_FINALIDADE: &str =
    "SELECT id, sistema, nome, descricao, dados, base_legal, retencao, acesso,
        compartilhamento, ativo, rev
    FROM finalidade";

impl LinhaFinalidade {
    fn base(&self) -> BaseLegal {
        BaseLegal::do_codigo(&self.base_legal).unwrap_or_default()
    }

    fn finalidade(self, termo: Option<Termo>) -> Finalidade {
        Finalidade {
            base_legal: self.base(),
            base_fixa: self.sistema.as_deref() == Some("marketing"),
            id: self.id,
            sistema: self.sistema,
            nome: self.nome,
            descricao: self.descricao,
            dados: self.dados,
            retencao: self.retencao,
            acesso: self.acesso,
            compartilhamento: self.compartilhamento,
            ativo: self.ativo == 1,
            termo,
            rev: self.rev,
        }
    }
}

async fn linha_finalidade(c: &mut SqliteConnection, id: i64) -> Resultado<LinhaFinalidade> {
    let sql = format!("{SELECAO_FINALIDADE} WHERE id = ?");
    let l: Option<LinhaFinalidade> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?;
    l.ok_or(Erro::NaoEncontrado)
}

async fn completa(c: &mut SqliteConnection, l: LinhaFinalidade) -> Resultado<Finalidade> {
    let termo = vigente(c, l.id).await?;
    Ok(l.finalidade(termo))
}

/// Todas as finalidades: as da instalacao primeiro, depois as outras pela ordem de criacao.
pub async fn finalidades(b: &Banco) -> Resultado<Vec<Finalidade>> {
    let sql = format!("{SELECAO_FINALIDADE} ORDER BY sistema IS NULL, id");
    let mut c = b.pool().acquire().await?;
    let linhas: Vec<LinhaFinalidade> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut *c)
        .await?;
    let mut v = Vec::with_capacity(linhas.len());
    for l in linhas {
        v.push(completa(&mut c, l).await?);
    }
    Ok(v)
}

/// Uma finalidade, com o texto vigente.
pub async fn finalidade(b: &Banco, id: i64) -> Resultado<Finalidade> {
    let mut c = b.pool().acquire().await?;
    let l = linha_finalidade(&mut c, id).await?;
    completa(&mut c, l).await
}

/// Todas as versoes do texto da finalidade, da mais nova a mais velha.
pub async fn termos(b: &Banco, finalidade_id: i64) -> Resultado<Vec<Termo>> {
    let mut c = b.pool().acquire().await?;
    linha_finalidade(&mut c, finalidade_id).await?;
    let sql = format!("{SELECAO_TERMO} WHERE t.finalidade_id = ? ORDER BY t.versao DESC");
    let linhas: Vec<LinhaTermo> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(finalidade_id)
        .fetch_all(&mut *c)
        .await?;
    Ok(linhas.into_iter().map(LinhaTermo::termo).collect())
}

// ------------------------------------------------------------------ finalidades

struct Campos {
    nome: String,
    descricao: String,
    dados: String,
    retencao: String,
    acesso: String,
    compartilhamento: String,
}

fn conferir_campos(
    nome: &str,
    descricao: &str,
    dados: &str,
    retencao: &str,
    acesso: &str,
    compartilhamento: &str,
) -> Resultado<Campos> {
    let mut problemas = Vec::new();
    let nome = texto::espacos_simples(nome);
    if nome.is_empty() {
        problemas.push(Problema::novo("nome", "geral.obrigatorio"));
    } else if nome.chars().count() > limite::NOME {
        problemas.push(Problema::novo("nome", "geral.muito_longo"));
    }
    let mut campo = |nome: &'static str, v: &str| {
        let v = v.trim().to_string();
        if v.chars().count() > limite::CAMPO {
            problemas.push(Problema::novo(nome, "geral.muito_longo"));
        }
        v
    };
    let c = Campos {
        descricao: campo("descricao", descricao),
        dados: campo("dados", dados),
        retencao: campo("retencao", retencao),
        acesso: campo("acesso", acesso),
        compartilhamento: campo("compartilhamento", compartilhamento),
        nome,
    };
    if problemas.is_empty() {
        Ok(c)
    } else {
        Err(Erro::Campos(problemas))
    }
}

/// O nome e' unico entre as finalidades ativas (sem diferenciar acento nem maiuscula).
async fn nome_livre(c: &mut SqliteConnection, nome: &str, fora: Option<i64>) -> Resultado<()> {
    let nomes: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, nome FROM finalidade WHERE ativo = 1")
            .fetch_all(c)
            .await?;
    let alvo = texto::comparavel(nome);
    if nomes
        .iter()
        .any(|(id, n)| Some(*id) != fora && texto::comparavel(n) == alvo)
    {
        return Err(Erro::campo("nome", "finalidade.nome_repetido"));
    }
    Ok(())
}

async fn registrar_finalidade(
    c: &mut SqliteConnection,
    autor: &Autor,
    em: &str,
    id: i64,
    dados: Value,
) -> Resultado<()> {
    evento::registrar(
        c,
        autor,
        em,
        Novo {
            tipo: tipo::FINALIDADE,
            pessoa_id: None,
            alvo: "finalidade",
            alvo_id: Some(id),
            dados,
        },
    )
    .await?;
    Ok(())
}

/// Cria uma finalidade da organizacao.
pub async fn criar_finalidade(
    b: &Banco,
    n: &NovaFinalidade,
    autor: &Autor,
) -> Resultado<Finalidade> {
    let em = tempo::agora_texto();
    let c = conferir_campos(
        &n.nome,
        &n.descricao,
        &n.dados,
        &n.retencao,
        &n.acesso,
        &n.compartilhamento,
    )?;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    nome_livre(&mut tx, &c.nome, None).await?;
    let id = sqlx::query(
        "INSERT INTO finalidade (nome, descricao, dados, base_legal, retencao, acesso, compartilhamento, criado_em,
                                 atualizado_em)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&c.nome)
    .bind(&c.descricao)
    .bind(&c.dados)
    .bind(n.base_legal.codigo())
    .bind(&c.retencao)
    .bind(&c.acesso)
    .bind(&c.compartilhamento)
    .bind(&em)
    .bind(&em)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    registrar_finalidade(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "criada", "nome": c.nome, "base_legal": n.base_legal.codigo() }),
    )
    .await?;
    let l = linha_finalidade(&mut tx, id).await?;
    let f = completa(&mut tx, l).await?;
    tx.commit().await?;
    Ok(f)
}

/// Muda a finalidade. As da instalacao nao se desligam e o marketing nao muda de base legal.
pub async fn alterar_finalidade(
    b: &Banco,
    id: i64,
    a: &AlteraFinalidade,
    autor: &Autor,
) -> Resultado<Gravado> {
    let em = tempo::agora_texto();
    let c = conferir_campos(
        &a.nome,
        &a.descricao,
        &a.dados,
        &a.retencao,
        &a.acesso,
        &a.compartilhamento,
    )?;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = linha_finalidade(&mut tx, id).await?;
    if atual.rev != a.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    if atual.sistema.as_deref() == Some("marketing") && a.base_legal != atual.base() {
        return Err(Erro::campo("base_legal", "finalidade.base_fixa"));
    }
    if atual.sistema.is_some() && !a.ativo {
        return Err(Erro::campo("ativo", "finalidade.da_instalacao"));
    }
    if a.ativo {
        nome_livre(&mut tx, &c.nome, Some(id)).await?;
    }
    let mut campos = Vec::new();
    for (nome, antes, depois) in [
        ("nome", &atual.nome, &c.nome),
        ("descricao", &atual.descricao, &c.descricao),
        ("dados", &atual.dados, &c.dados),
        ("retencao", &atual.retencao, &c.retencao),
        ("acesso", &atual.acesso, &c.acesso),
        (
            "compartilhamento",
            &atual.compartilhamento,
            &c.compartilhamento,
        ),
    ] {
        if antes != depois {
            campos.push(nome);
        }
    }
    if a.base_legal != atual.base() {
        campos.push("base_legal");
    }
    if a.ativo != (atual.ativo == 1) {
        campos.push("ativo");
    }
    if campos.is_empty() {
        return Ok(Gravado { id, rev: atual.rev });
    }
    let r = sqlx::query(
        "UPDATE finalidade SET nome = ?, descricao = ?, dados = ?, base_legal = ?, retencao = ?, acesso = ?,
                compartilhamento = ?, ativo = ?, rev = rev + 1, atualizado_em = ?
         WHERE id = ? AND rev = ?",
    )
    .bind(&c.nome)
    .bind(&c.descricao)
    .bind(&c.dados)
    .bind(a.base_legal.codigo())
    .bind(&c.retencao)
    .bind(&c.acesso)
    .bind(&c.compartilhamento)
    .bind(i64::from(a.ativo))
    .bind(&em)
    .bind(id)
    .bind(a.rev)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() != 1 {
        return Err(Erro::Conflito("geral.conflito"));
    }
    registrar_finalidade(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "alterada", "nome": c.nome, "campos": campos }),
    )
    .await?;
    tx.commit().await?;
    Ok(Gravado {
        id,
        rev: atual.rev + 1,
    })
}

/// Publica uma versao nova do texto. So' em finalidade ativa por consentimento; texto igual ao vigente nao vira
/// versao. A primeira versao nunca "pede renovar" (nao ha' consentimento anterior).
pub async fn publicar_termo(
    b: &Banco,
    finalidade_id: i64,
    n: &NovoTermo,
    autor: &Autor,
) -> Resultado<Termo> {
    let em = tempo::agora_texto();
    let texto = normalizar_termo(&n.texto);
    if texto.is_empty() {
        return Err(Erro::campo("texto", "geral.obrigatorio"));
    }
    if texto.chars().count() > limite::TERMO {
        return Err(Erro::campo("texto", "geral.muito_longo"));
    }
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let f = linha_finalidade(&mut tx, finalidade_id).await?;
    if f.ativo != 1 || f.base() != BaseLegal::Consentimento {
        return Err(Erro::Conflito("finalidade.sem_consentimento"));
    }
    let atual = vigente(&mut tx, finalidade_id).await?;
    let versao_atual = atual.as_ref().map_or(0, |t| t.versao);
    if versao_atual != n.versao_atual {
        return Err(Erro::Conflito("geral.conflito"));
    }
    if atual.as_ref().is_some_and(|t| t.texto == texto) {
        return Err(Erro::campo("texto", "termo.igual"));
    }
    let versao = versao_atual + 1;
    let pede_renovar = n.pede_renovar && versao > 1;
    let id = sqlx::query(
        "INSERT INTO termo (finalidade_id, versao, texto, pede_renovar, publicado_em, publicado_por)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(finalidade_id)
    .bind(versao)
    .bind(&texto)
    .bind(i64::from(pede_renovar))
    .bind(&em)
    .bind(autor.usuario_id)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    registrar_finalidade(
        &mut tx,
        autor,
        &em,
        finalidade_id,
        json!({ "acao": "termo", "nome": f.nome, "versao": versao, "pede_renovar": pede_renovar,
                "impressao": impressao(&texto) }),
    )
    .await?;
    let sql = format!("{SELECAO_TERMO} WHERE t.id = ?");
    let l: LinhaTermo = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(l.termo())
}

// ------------------------------------------------------------------ consentimento da pessoa

#[derive(sqlx::FromRow)]
struct LinhaRegistro {
    id: i64,
    pessoa_id: i64,
    finalidade_id: i64,
    finalidade_nome: String,
    acao: String,
    canal: String,
    motivo: Option<String>,
    termo_id: Option<i64>,
    termo_versao: Option<i64>,
    entrada_id: Option<i64>,
    /// Quando o envio chegou (o aceite que veio num envio).
    recebida_em: Option<String>,
    em: String,
    usuario_nome: String,
}

const SELECAO_REGISTRO: &str =
    "SELECT c.id, c.pessoa_id, c.finalidade_id, f.nome AS finalidade_nome, c.acao, c.canal,
        c.motivo, c.termo_id, t.versao AS termo_versao, c.entrada_id, e.recebida_em, c.em,
        COALESCE(u.nome, '') AS usuario_nome
    FROM consentimento c
    JOIN finalidade f ON f.id = c.finalidade_id
    LEFT JOIN termo t ON t.id = c.termo_id
    LEFT JOIN entrada e ON e.id = c.entrada_id
    LEFT JOIN usuario u ON u.id = c.usuario_id";

impl LinhaRegistro {
    fn acao(&self) -> Acao {
        Acao::do_codigo(&self.acao).unwrap_or(Acao::Revoga)
    }

    /// Este registro e' mais novo que o aceite de um envio que chegou em `recebida`? No mesmo segundo, a recusa ganha.
    fn depois_do_envio(&self, recebida: &str) -> bool {
        match self.acao() {
            Acao::Revoga => self.em.as_str() >= recebida,
            Acao::Concede => self.recebida_em.as_ref().unwrap_or(&self.em).as_str() > recebida,
        }
    }

    /// Dos dois registros, `novo` gravado depois: este continua valendo?
    fn vale_sobre(&self, novo: &LinhaRegistro) -> bool {
        novo.acao() == Acao::Concede
            && novo
                .recebida_em
                .as_deref()
                .is_some_and(|r| self.depois_do_envio(r))
    }

    fn registro(self) -> Registro {
        Registro {
            acao: self.acao(),
            id: self.id,
            finalidade_id: self.finalidade_id,
            finalidade_nome: self.finalidade_nome,
            canal: Canal::do_codigo(&self.canal).unwrap_or_default(),
            motivo: self.motivo.as_deref().and_then(MotivoRevogacao::do_codigo),
            termo_versao: self.termo_versao,
            entrada_id: self.entrada_id,
            em: self.em,
            usuario_nome: self.usuario_nome,
        }
    }
}

/// O registro que vale para a ficha na finalidade: o mais novo dela ou, se for mais nova, a recusa de uma ficha que ela
/// absorveu (em cadeia). O aceite da absorvida nao vem.
async fn ultimo(
    c: &mut SqliteConnection,
    pessoa_id: i64,
    finalidade_id: i64,
) -> Resultado<Option<LinhaRegistro>> {
    let sql = format!(
        "{SELECAO_REGISTRO} WHERE c.pessoa_id IN {IDS_DA_FICHA} AND c.finalidade_id = ?2 ORDER BY c.id"
    );
    let todos: Vec<LinhaRegistro> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(pessoa_id)
        .bind(finalidade_id)
        .fetch_all(c)
        .await?;
    // o que vale em cada ficha, por ela so'
    let mut por_ficha: BTreeMap<i64, LinhaRegistro> = BTreeMap::new();
    for l in todos {
        if !por_ficha
            .get(&l.pessoa_id)
            .is_some_and(|atual| atual.vale_sobre(&l))
        {
            por_ficha.insert(l.pessoa_id, l);
        }
    }
    let dela = por_ficha.remove(&pessoa_id);
    let recusa = por_ficha
        .into_values()
        .filter(|l| l.acao() == Acao::Revoga)
        .max_by_key(|l| l.id);
    Ok(match (dela, recusa) {
        (Some(d), Some(r)) if r.id < d.id && !r.vale_sobre(&d) => Some(d),
        (d, r) => r.or(d),
    })
}

/// O estado pelo registro mais novo: revogado, nunca, ou concedido, que vira "renovar" se depois da versao aceita
/// saiu uma versao que muda a finalidade.
async fn estado_de(
    c: &mut SqliteConnection,
    finalidade_id: i64,
    u: Option<&LinhaRegistro>,
) -> Resultado<EstadoConsentimento> {
    let Some(u) = u else {
        return Ok(EstadoConsentimento::Nunca);
    };
    if u.acao() == Acao::Revoga {
        return Ok(EstadoConsentimento::Revogado);
    }
    let versao = u.termo_versao.unwrap_or(0);
    let mudou: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM termo WHERE finalidade_id = ? AND versao > ? AND pede_renovar = 1)",
    )
    .bind(finalidade_id)
    .bind(versao)
    .fetch_one(c)
    .await?;
    Ok(if mudou {
        EstadoConsentimento::Renovar
    } else {
        EstadoConsentimento::Concedido
    })
}

/// O estado de agora da pessoa na finalidade.
pub async fn estado(
    b: &Banco,
    pessoa_id: i64,
    finalidade_id: i64,
) -> Resultado<EstadoConsentimento> {
    estado_em(&mut *b.pool().acquire().await?, pessoa_id, finalidade_id).await
}

/// O mesmo que [`estado`], na conexao (ou transacao) de quem chama.
pub(crate) async fn estado_em(
    c: &mut SqliteConnection,
    pessoa_id: i64,
    finalidade_id: i64,
) -> Resultado<EstadoConsentimento> {
    let u = ultimo(c, pessoa_id, finalidade_id).await?;
    estado_de(c, finalidade_id, u.as_ref()).await
}

/// O id da finalidade da instalacao (`atendimento` ou `marketing`).
pub async fn da_instalacao(b: &Banco, sistema: &str) -> Resultado<i64> {
    sqlx::query_scalar("SELECT id FROM finalidade WHERE sistema = ?")
        .bind(sistema)
        .fetch_optional(b.pool())
        .await?
        .ok_or(Erro::NaoEncontrado)
}

/// Os cartoes (um por finalidade ativa por consentimento, mais as que a pessoa ja' tem registro) e o historico.
pub async fn da_pessoa(b: &Banco, pessoa_id: i64) -> Resultado<ConsentimentosDaPessoa> {
    let mut c = b.pool().acquire().await?;
    let existe: Option<i64> = sqlx::query_scalar("SELECT id FROM pessoa WHERE id = ?")
        .bind(pessoa_id)
        .fetch_optional(&mut *c)
        .await?;
    if existe.is_none() {
        return Err(Erro::NaoEncontrado);
    }
    let sql = format!(
        "{SELECAO_FINALIDADE}
         WHERE (ativo = 1 AND base_legal = 'consentimento')
            OR id IN (SELECT finalidade_id FROM consentimento WHERE pessoa_id IN {IDS_DA_FICHA})
         ORDER BY sistema IS NULL, id"
    );
    let linhas: Vec<LinhaFinalidade> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(pessoa_id)
        .fetch_all(&mut *c)
        .await?;
    let mut cartoes = Vec::with_capacity(linhas.len());
    for f in linhas {
        let u = ultimo(&mut c, pessoa_id, f.id).await?;
        let estado = estado_de(&mut c, f.id, u.as_ref()).await?;
        let termo = vigente(&mut c, f.id).await?;
        cartoes.push(CartaoConsentimento {
            finalidade_id: f.id,
            nome: f.nome,
            descricao: f.descricao,
            estado,
            ultimo: u.map(LinhaRegistro::registro),
            termo,
        });
    }
    let sql = format!("{SELECAO_REGISTRO} WHERE c.pessoa_id IN {IDS_DA_FICHA} ORDER BY c.id DESC");
    let historico: Vec<LinhaRegistro> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(pessoa_id)
        .fetch_all(&mut *c)
        .await?;
    Ok(ConsentimentosDaPessoa {
        cartoes,
        historico: historico.into_iter().map(LinhaRegistro::registro).collect(),
    })
}

struct Gravar<'a> {
    pessoa_id: i64,
    finalidade_id: i64,
    finalidade_nome: &'a str,
    acao: Acao,
    termo: Option<(i64, i64)>,
    canal: Canal,
    motivo: Option<MotivoRevogacao>,
    entrada_id: Option<i64>,
}

async fn gravar(
    c: &mut SqliteConnection,
    g: &Gravar<'_>,
    autor: &Autor,
    em: &str,
) -> Resultado<i64> {
    let id = sqlx::query(
        "INSERT INTO consentimento (pessoa_id, finalidade_id, acao, termo_id, canal, motivo, entrada_id, em,
                                    usuario_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(g.pessoa_id)
    .bind(g.finalidade_id)
    .bind(g.acao.codigo())
    .bind(g.termo.map(|t| t.0))
    .bind(g.canal.codigo())
    .bind(g.motivo.map(MotivoRevogacao::codigo))
    .bind(g.entrada_id)
    .bind(em)
    .bind(autor.usuario_id)
    .execute(&mut *c)
    .await?
    .last_insert_rowid();
    let mut dados = json!({
        "finalidade_id": g.finalidade_id,
        "finalidade": g.finalidade_nome,
        "canal": g.canal.codigo(),
    });
    if let Some((_, versao)) = g.termo {
        dados["versao"] = Value::from(versao);
    }
    if let Some(m) = g.motivo {
        dados["motivo"] = Value::from(m.codigo());
    }
    if let Some(e) = g.entrada_id {
        dados["entrada_id"] = Value::from(e);
    }
    let tipo = match g.acao {
        Acao::Concede => tipo::CONCEDIDO,
        Acao::Revoga => tipo::REVOGADO,
    };
    evento::registrar(
        c,
        autor,
        em,
        Novo {
            tipo,
            pessoa_id: Some(g.pessoa_id),
            alvo: "consentimento",
            alvo_id: Some(id),
            dados,
        },
    )
    .await?;
    Ok(id)
}

/// Registra pela ficha: conceder (com o termo vigente que a pessoa ouviu ou leu) ou revogar (com o motivo).
pub async fn registrar(
    b: &Banco,
    pessoa_id: i64,
    n: &NovoConsentimento,
    autor: &Autor,
) -> Resultado<Registro> {
    if !Canal::DA_EQUIPE.contains(&n.canal) {
        return Err(Erro::campo("canal", "consentimento.canal_invalido"));
    }
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let viva: Option<Option<String>> =
        sqlx::query_scalar("SELECT excluido_em FROM pessoa WHERE id = ?")
            .bind(pessoa_id)
            .fetch_optional(&mut *tx)
            .await?;
    match viva {
        None => return Err(Erro::NaoEncontrado),
        Some(Some(_)) => return Err(Erro::Conflito("consentimento.ficha_excluida")),
        Some(None) => {}
    }
    let f = match linha_finalidade(&mut tx, n.finalidade_id).await {
        Ok(f) if f.ativo == 1 && f.base() == BaseLegal::Consentimento => f,
        Ok(_) | Err(Erro::NaoEncontrado) => {
            return Err(Erro::campo(
                "finalidade_id",
                "consentimento.finalidade_invalida",
            ))
        }
        Err(e) => return Err(e),
    };
    let u = ultimo(&mut tx, pessoa_id, f.id).await?;
    let (termo, motivo) = match n.acao {
        Acao::Concede => {
            let pedido = n
                .termo_id
                .ok_or_else(|| Erro::campo("termo_id", "geral.obrigatorio"))?;
            let atual = vigente(&mut tx, f.id)
                .await?
                .ok_or(Erro::Conflito("consentimento.sem_termo"))?;
            if atual.id != pedido {
                return Err(Erro::Conflito("consentimento.termo_mudou"));
            }
            if u.as_ref()
                .is_some_and(|u| u.acao() == Acao::Concede && u.termo_id == Some(atual.id))
            {
                return Err(Erro::Conflito("consentimento.ja_concedido"));
            }
            (Some((atual.id, atual.versao)), None)
        }
        Acao::Revoga => {
            let motivo = n
                .motivo
                .ok_or_else(|| Erro::campo("motivo", "geral.obrigatorio"))?;
            if u.as_ref().is_some_and(|u| u.acao() == Acao::Revoga) {
                return Err(Erro::Conflito("consentimento.ja_revogado"));
            }
            (None, Some(motivo))
        }
    };
    let id = gravar(
        &mut tx,
        &Gravar {
            pessoa_id,
            finalidade_id: f.id,
            finalidade_nome: &f.nome,
            acao: n.acao,
            termo,
            canal: n.canal,
            motivo,
            entrada_id: None,
        },
        autor,
        &em,
    )
    .await?;
    let sql = format!("{SELECAO_REGISTRO} WHERE c.id = ?");
    let l: LinhaRegistro = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(l.registro())
}

// ------------------------------------------------------------------ pela entrada

/// O texto de marketing que o envio diz ter mostrado (`pedido`) ou, sem pedido, o vigente. Pedido que nao e' um
/// texto do marketing nao vale: sem saber o que a pessoa viu, nao ha' consentimento.
pub(crate) async fn termo_de_marketing(
    c: &mut SqliteConnection,
    pedido: Option<i64>,
) -> Resultado<Option<(i64, String)>> {
    let base = "SELECT t.id, t.texto FROM termo t JOIN finalidade f ON f.id = t.finalidade_id
                WHERE f.sistema = 'marketing' AND f.ativo = 1 AND f.base_legal = 'consentimento'";
    let linha = match pedido {
        Some(id) => {
            let sql = format!("{base} AND t.id = ?");
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(id)
                .fetch_optional(c)
                .await?
        }
        None => {
            let sql = format!("{base} ORDER BY t.versao DESC LIMIT 1");
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .fetch_optional(c)
                .await?
        }
    };
    Ok(linha.map(|r| (r.get(0), r.get(1))))
}

/// O consentimento que veio com a entrada aceita ou juntada, com o termo que a pessoa viu. Se o registro que vale ja' e'
/// este mesmo aceite, ou e' mais novo que o envio (a pessoa recusou, ou aceitou outro texto, depois de mandar), nada novo.
pub(crate) async fn conceder_pela_entrada(
    c: &mut SqliteConnection,
    pessoa_id: i64,
    termo_id: i64,
    canal: Canal,
    entrada_id: i64,
    autor: &Autor,
    em: &str,
) -> Resultado<()> {
    let r = sqlx::query(
        "SELECT t.finalidade_id, t.versao, f.nome FROM termo t JOIN finalidade f ON f.id = t.finalidade_id
         WHERE t.id = ?",
    )
    .bind(termo_id)
    .fetch_one(&mut *c)
    .await?;
    let finalidade_id: i64 = r.get(0);
    let versao: i64 = r.get(1);
    let nome: String = r.get(2);
    let recebida: String = sqlx::query_scalar("SELECT recebida_em FROM entrada WHERE id = ?")
        .bind(entrada_id)
        .fetch_one(&mut *c)
        .await?;
    let u = ultimo(c, pessoa_id, finalidade_id).await?;
    if u.is_some_and(|u| {
        (u.acao() == Acao::Concede && u.termo_id == Some(termo_id)) || u.depois_do_envio(&recebida)
    }) {
        return Ok(());
    }
    gravar(
        c,
        &Gravar {
            pessoa_id,
            finalidade_id,
            finalidade_nome: &nome,
            acao: Acao::Concede,
            termo: Some((termo_id, versao)),
            canal,
            motivo: None,
            entrada_id: Some(entrada_id),
        },
        autor,
        em,
    )
    .await?;
    Ok(())
}
