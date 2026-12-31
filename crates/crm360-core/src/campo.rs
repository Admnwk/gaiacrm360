// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Campos customizados: a definicao (do administrador) e o valor na ficha.
//!
//! Regras:
//! * a chave nasce do rotulo e nao muda; o rotulo e' unico entre os ativos do alvo (sem diferenciar acento nem
//!   maiuscula); cabem [`MAX_ATIVOS`] campos ativos por alvo;
//! * o valor e' tipado em coluna, conferido pelo tipo: numero com virgula decimal (o ponto so' separa milhar com a
//!   virgula: `1.234` sozinho e' ambiguo e e' recusado), moeda pela mesma regra do valor do negocio (`2.800` sao dois
//!   mil e oitocentos), data `AAAA-MM-DD` ou `DD/MM/AAAA`, sim ou nao, a opcao pela chave ou pelo rotulo;
//! * nada que a ficha gravou se perde por mexer na definicao: desativar esconde, a opcao que sai da lista se arquiva,
//!   o tipo so' muda sem valor e apagar a definicao so' acontece sem valor;
//! * na gravacao da ficha, chave ausente mantem o valor e chave com texto vazio limpa; chave que nao existe (ou de
//!   campo desativado) e' erro;
//! * cada campo e' de um alvo: a ficha ou o negocio (rotulo unico e teto contados por alvo; chave de um alvo mandada
//!   ao outro e' desconhecida);
//! * obrigatorio vale ao CRIAR a ficha (ou o negocio) pela tela ou pela API e ao limpar um valor que existe; a ficha
//!   de antes de o campo ser obrigatorio grava o resto e aparece "pendente". A entrada aceita na triagem nao exige,
//!   nem no negocio que ela abre (quem preencheu o formulario de fora nao ve campo interno);
//! * para quem nao ve dado pessoal, o valor do campo `sensivel` e o de todo campo de texto (texto livre, como a
//!   observacao) nao aparece;
//! * o evento da configuracao guarda a chave e o rotulo, nunca valor de ficha;
//! * a lista de pessoas filtra por um campo (opcao e sim/nao pelo valor; numero, moeda e data por faixa; qualquer
//!   tipo por ter ou nao ter valor) e mostra ate' [`MAX_COLUNAS`] campos como coluna. Sem dado pessoal, o campo
//!   sensivel nao filtra pelo valor (diria o que a mascara esconde).

use std::collections::{BTreeMap, HashSet};

use crm360_tipos::campo::{
    AlteraCampo, AlvoCampo, CampoDef, Campos, NovoCampo, OpcaoCampo, OrdemCampos, TipoCampo,
    ValorCampo,
};
use crm360_tipos::pessoa::BuscaPessoas;
use serde_json::{json, Value};
use sqlx::{Row, SqliteConnection};
use time::Date;

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::mensagens::Codigo;
use crate::{tempo, texto};

/// Tipos de evento dos campos.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Campo criado, alterado, ordenado ou apagado (trilha); `dados`: `acao`, `chave`, `rotulo` (e `mudou` na
    /// alteracao, `campos` na ordem).
    pub const CONFIGURADO: Codigo = "campo.configurado";
}

/// Quantos campos ativos cabem por alvo.
pub const MAX_ATIVOS: i64 = 30;
/// Quantas opcoes ativas cabem num campo.
pub const MAX_OPCOES: usize = 20;
/// O maior rotulo (de campo e de opcao), em caracteres.
pub const ROTULO_MAX: usize = 60;
/// O maior texto de ajuda, em caracteres.
pub const AJUDA_MAX: usize = 200;
/// O maior valor de texto, em caracteres.
pub const TEXTO_MAX: usize = 500;
/// A maior chave, em caracteres.
pub const CHAVE_MAX: usize = 40;

// ------------------------------------------------------------------ regras puras

/// A chave a partir do rotulo: `Data da 1ª compra` -> `data_da_1_compra`. Sem letra no inicio, ganha `c_`.
pub fn chave_do_rotulo(rotulo: &str) -> String {
    let mut s = String::new();
    for c in texto::comparavel(rotulo).chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            s.push(c);
        } else if !s.ends_with('_') && !s.is_empty() {
            s.push('_');
        }
    }
    let s = s.trim_end_matches('_');
    let s = if s.starts_with(|c: char| c.is_ascii_lowercase()) {
        s.to_string()
    } else if s.is_empty() {
        "campo".to_string()
    } else {
        format!("c_{s}")
    };
    s.chars()
        .take(CHAVE_MAX)
        .collect::<String>()
        .trim_end_matches('_')
        .to_string()
}

/// Pontos de milhar validos: primeiro grupo de 1 a 3 digitos, os outros de 3.
fn milhar(inteiro: &str) -> bool {
    let grupos: Vec<&str> = inteiro.split('.').collect();
    grupos.len() > 1
        && (1..=3).contains(&grupos[0].len())
        && grupos[1..].iter().all(|g| g.len() == 3)
        && grupos.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()))
}

fn digitos(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// O numero digitado: `12`, `-3`, `12,5`, `1.234,5`, `1234,5`; `12.5` (o ponto decimal sozinho) tambem. `1.234` e
/// `12.345.678` sem virgula sao ambiguos (milhar ou decimal?) e voltam `campo.numero_ambiguo`. Sem notacao cientifica e
/// ate' 15 digitos.
pub fn ler_numero(t: &str) -> Result<f64, Codigo> {
    let t = t.trim();
    let (sinal, s) = match t.strip_prefix('-') {
        Some(r) => (-1.0, r),
        None => (1.0, t),
    };
    let canonico = match s.split_once(',') {
        Some((inteiro, frac)) => {
            if !digitos(frac) || !(digitos(inteiro) || milhar(inteiro)) {
                return Err("campo.numero_invalido");
            }
            format!("{}.{frac}", inteiro.replace('.', ""))
        }
        None if milhar(s) => return Err("campo.numero_ambiguo"),
        None => match s.split_once('.') {
            Some((inteiro, frac)) if digitos(inteiro) && digitos(frac) => s.to_string(),
            Some(_) => return Err("campo.numero_invalido"),
            None if digitos(s) => s.to_string(),
            None => return Err("campo.numero_invalido"),
        },
    };
    if canonico.bytes().filter(u8::is_ascii_digit).count() > 15 {
        return Err("campo.numero_invalido");
    }
    canonico
        .parse::<f64>()
        .map(|v| sinal * v)
        .map_err(|_| "campo.numero_invalido")
}

/// O numero na forma de editar: `1234,5`; o inteiro sem casa decimal.
pub fn numero_texto(v: f64) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    format!("{v}").replace('.', ",")
}

/// O valor em reais digitado, em centavos: `2800`, `2.800`, `2.800,5`, `2800,50`, `R$ 2.800,00`. A virgula separa os
/// centavos (ate' dois digitos); o ponto so' separa milhar. A mesma regra do valor do negocio na tela.
pub fn ler_moeda(t: &str) -> Option<i64> {
    let s: String = t
        .trim()
        .trim_start_matches("R$")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let (inteiro, frac) = s.split_once(',').unwrap_or((s.as_str(), ""));
    if !(digitos(inteiro) || milhar(inteiro))
        || frac.len() > 2
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let reais: i64 = inteiro.replace('.', "").parse().ok()?;
    let centavos: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 10,
        _ => frac.parse().ok()?,
    };
    reais.checked_mul(100)?.checked_add(centavos)
}

/// Os centavos na forma de editar: `280050` -> `2.800,50`; `-5` -> `-0,05`.
pub fn moeda_texto(centavos: i64) -> String {
    let c = centavos.unsigned_abs();
    let inteiro = (c / 100).to_string();
    let mut s = String::new();
    if centavos < 0 {
        s.push('-');
    }
    for (i, ch) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i).is_multiple_of(3) {
            s.push('.');
        }
        s.push(ch);
    }
    format!("{s},{:02}", c % 100)
}

/// A data digitada: `AAAA-MM-DD` ou `DD/MM/AAAA`.
pub fn ler_data(t: &str) -> Option<Date> {
    let t = t.trim();
    tempo::data_digitada(t).or_else(|| tempo::data_digitada_br(t))
}

/// Sim ou nao: `sim`, `s`, `1`, `true`; `nao`, `não`, `n`, `0`, `false`.
pub fn ler_sim_nao(t: &str) -> Option<bool> {
    match texto::comparavel(t).as_str() {
        "sim" | "s" | "1" | "true" | "verdadeiro" => Some(true),
        "nao" | "n" | "0" | "false" | "falso" => Some(false),
        _ => None,
    }
}

/// O valor gravado, na coluna do tipo.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Valor {
    /// Texto, data `AAAA-MM-DD` ou a chave da opcao.
    Texto(String),
    /// Centavos ou sim/nao (1/0).
    Inteiro(i64),
    /// Numero.
    Numero(f64),
}

impl Valor {
    /// A forma de editar.
    fn para_editar(&self, tipo: TipoCampo) -> String {
        match (tipo, self) {
            (TipoCampo::Moeda, Valor::Inteiro(c)) => moeda_texto(*c),
            (TipoCampo::SimNao, Valor::Inteiro(i)) => if *i == 1 { "sim" } else { "nao" }.into(),
            (_, Valor::Numero(n)) => numero_texto(*n),
            (_, Valor::Texto(t)) => t.clone(),
            (_, Valor::Inteiro(i)) => i.to_string(),
        }
    }
}

/// Uma opcao gravada.
#[derive(Debug, Clone)]
pub(crate) struct Opcao {
    chave: String,
    rotulo: String,
    ativa: bool,
}

/// Uma definicao gravada.
#[derive(Debug, Clone)]
pub(crate) struct Def {
    id: i64,
    alvo: String,
    chave: String,
    rotulo: String,
    tipo: TipoCampo,
    ajuda: String,
    obrigatorio: bool,
    sensivel: bool,
    ativo: bool,
    rev: i64,
    opcoes: Vec<Opcao>,
}

/// O texto digitado no valor do tipo do campo, ou o codigo do erro. Texto vazio nao chega aqui (e' "limpar").
fn normalizar(d: &Def, t: &str) -> Result<Valor, Codigo> {
    let t = t.trim();
    match d.tipo {
        TipoCampo::Texto => {
            if t.chars().count() > TEXTO_MAX {
                Err("geral.muito_longo")
            } else {
                Ok(Valor::Texto(t.to_string()))
            }
        }
        TipoCampo::Numero => ler_numero(t).map(Valor::Numero),
        TipoCampo::Moeda => ler_moeda(t)
            .map(Valor::Inteiro)
            .ok_or("campo.moeda_invalida"),
        TipoCampo::Data => ler_data(t)
            .map(|d| Valor::Texto(tempo::data_texto(d)))
            .ok_or("campo.data_invalida"),
        TipoCampo::SimNao => ler_sim_nao(t)
            .map(|b| Valor::Inteiro(i64::from(b)))
            .ok_or("campo.sim_nao_invalido"),
        TipoCampo::Opcao => {
            let alvo = texto::comparavel(t);
            d.opcoes
                .iter()
                .filter(|o| o.ativa)
                .find(|o| o.chave == t || texto::comparavel(&o.rotulo) == alvo)
                .map(|o| Valor::Texto(o.chave.clone()))
                .ok_or("campo.opcao_invalida")
        }
    }
}

// ------------------------------------------------------------------ leitura das definicoes

async fn defs_em(
    c: &mut SqliteConnection,
    alvo: AlvoCampo,
    so_ativos: bool,
) -> Resultado<Vec<Def>> {
    let linhas = sqlx::query(
        "SELECT id, alvo, chave, rotulo, tipo, ajuda, obrigatorio, sensivel, ativo, rev FROM campo_def
         WHERE alvo = ? AND (ativo = 1 OR ? = 0) ORDER BY ativo DESC, posicao, id",
    )
    .bind(alvo.codigo())
    .bind(so_ativos)
    .fetch_all(&mut *c)
    .await?;
    let opcoes: Vec<(i64, String, String, i64)> = sqlx::query_as(
        "SELECT o.campo_id, o.chave, o.rotulo, o.ativa FROM campo_opcao o JOIN campo_def d ON d.id = o.campo_id
         WHERE d.alvo = ? ORDER BY o.ativa DESC, o.posicao, o.id",
    )
    .bind(alvo.codigo())
    .fetch_all(&mut *c)
    .await?;
    Ok(linhas
        .into_iter()
        .map(|r| {
            let id: i64 = r.get(0);
            Def {
                id,
                alvo: r.get(1),
                chave: r.get(2),
                rotulo: r.get(3),
                tipo: TipoCampo::do_codigo(&r.get::<String, _>(4)).unwrap_or_default(),
                ajuda: r.get(5),
                obrigatorio: r.get::<i64, _>(6) == 1,
                sensivel: r.get::<i64, _>(7) == 1,
                ativo: r.get::<i64, _>(8) == 1,
                rev: r.get(9),
                opcoes: opcoes
                    .iter()
                    .filter(|o| o.0 == id)
                    .map(|o| Opcao {
                        chave: o.1.clone(),
                        rotulo: o.2.clone(),
                        ativa: o.3 == 1,
                    })
                    .collect(),
            }
        })
        .collect())
}

async fn def_por_id(c: &mut SqliteConnection, id: i64) -> Resultado<Def> {
    let alvo: Option<String> = sqlx::query_scalar("SELECT alvo FROM campo_def WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *c)
        .await?;
    let alvo = alvo
        .and_then(|a| AlvoCampo::do_codigo(&a))
        .ok_or(Erro::NaoEncontrado)?;
    defs_em(c, alvo, false)
        .await?
        .into_iter()
        .find(|d| d.id == id)
        .ok_or(Erro::NaoEncontrado)
}

async fn valores_do_campo(c: &mut SqliteConnection, id: i64) -> Resultado<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM campo_valor WHERE campo_id = ?")
            .bind(id)
            .fetch_one(c)
            .await?,
    )
}

fn opcao_publica(o: &Opcao) -> OpcaoCampo {
    OpcaoCampo {
        chave: o.chave.clone(),
        rotulo: o.rotulo.clone(),
        ativa: o.ativa,
    }
}

/// A configuracao dos campos do alvo, com quantas fichas tem valor em cada um.
pub async fn listar(b: &Banco, alvo: AlvoCampo) -> Resultado<Campos> {
    let mut c = b.pool().acquire().await?;
    let defs = defs_em(&mut c, alvo, false).await?;
    let contas: BTreeMap<i64, i64> = sqlx::query_as::<_, (i64, i64)>(
        "SELECT campo_id, count(*) FROM campo_valor GROUP BY campo_id",
    )
    .fetch_all(&mut *c)
    .await?
    .into_iter()
    .collect();
    Ok(Campos {
        itens: defs
            .into_iter()
            .map(|d| CampoDef {
                id: d.id,
                alvo,
                valores: contas.get(&d.id).copied().unwrap_or(0),
                opcoes: d.opcoes.iter().map(opcao_publica).collect(),
                chave: d.chave,
                rotulo: d.rotulo,
                tipo: d.tipo,
                ajuda: d.ajuda,
                obrigatorio: d.obrigatorio,
                sensivel: d.sensivel,
                ativo: d.ativo,
                rev: d.rev,
            })
            .collect(),
        max_ativos: MAX_ATIVOS,
        max_opcoes: MAX_OPCOES as i64,
    })
}

// ------------------------------------------------------------------ configuracao

fn rotulo_ok(problemas: &mut Vec<Problema>, campo: &str, bruto: &str) -> String {
    let r = texto::espacos_simples(bruto);
    if r.is_empty() {
        problemas.push(Problema::novo(campo, "geral.obrigatorio"));
    } else if r.chars().count() > ROTULO_MAX {
        problemas.push(Problema::novo(campo, "geral.muito_longo"));
    }
    r
}

fn ajuda_ok(problemas: &mut Vec<Problema>, bruto: &str) -> String {
    let a = texto::espacos_simples(bruto);
    if a.chars().count() > AJUDA_MAX {
        problemas.push(Problema::novo("ajuda", "geral.muito_longo"));
    }
    a
}

fn falhar_se(problemas: Vec<Problema>) -> Resultado<()> {
    if problemas.is_empty() {
        Ok(())
    } else {
        Err(Erro::Campos(problemas))
    }
}

/// `true` se outro campo ATIVO do alvo ja' usa o rotulo (sem diferenciar acento nem maiuscula).
async fn rotulo_em_uso(
    c: &mut SqliteConnection,
    alvo: &str,
    rotulo: &str,
    fora: i64,
) -> Resultado<bool> {
    let rotulos: Vec<String> =
        sqlx::query_scalar("SELECT rotulo FROM campo_def WHERE alvo = ? AND ativo = 1 AND id <> ?")
            .bind(alvo)
            .bind(fora)
            .fetch_all(c)
            .await?;
    let r = texto::comparavel(rotulo);
    Ok(!r.is_empty() && rotulos.iter().any(|x| texto::comparavel(x) == r))
}

async fn ativos(c: &mut SqliteConnection, alvo: &str) -> Resultado<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM campo_def WHERE alvo = ? AND ativo = 1")
            .bind(alvo)
            .fetch_one(c)
            .await?,
    )
}

/// A chave livre a partir de `base`: `base`, `base_2`, `base_3`...
fn chave_livre(base: &str, usadas: &HashSet<String>) -> String {
    if !usadas.contains(base) {
        return base.to_string();
    }
    let mut n = 2_u32;
    loop {
        let sufixo = format!("_{n}");
        let corte: String = base.chars().take(CHAVE_MAX - sufixo.len()).collect();
        let k = format!("{}{sufixo}", corte.trim_end_matches('_'));
        if !usadas.contains(&k) {
            return k;
        }
        n += 1;
    }
}

/// As opcoes digitadas (rotulos), conferidas: sem vazia, sem repetida, ate' [`MAX_OPCOES`].
fn opcoes_ok(problemas: &mut Vec<Problema>, rotulos: &[String]) -> Vec<String> {
    let mut vistas = HashSet::new();
    let mut fica = Vec::new();
    for (i, bruto) in rotulos.iter().enumerate() {
        let campo = format!("opcoes.{i}");
        let r = rotulo_ok(problemas, &campo, bruto);
        if !r.is_empty() && !vistas.insert(texto::comparavel(&r)) {
            problemas.push(Problema::novo(campo, "campo.opcao_repetida"));
        }
        fica.push(r);
    }
    fica
}

async fn configurado(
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
            tipo: tipo::CONFIGURADO,
            pessoa_id: None,
            alvo: "campo",
            alvo_id: Some(id),
            dados,
        },
    )
    .await?;
    Ok(())
}

/// Cria um campo ativo no fim da lista do alvo. Devolve o id.
pub async fn criar(b: &Banco, n: &NovoCampo, autor: &Autor) -> Resultado<i64> {
    let em = tempo::agora_texto();
    let alvo = n.alvo.codigo();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let mut problemas = Vec::new();
    let rotulo = rotulo_ok(&mut problemas, "rotulo", &n.rotulo);
    if rotulo_em_uso(&mut tx, alvo, &rotulo, 0).await? {
        problemas.push(Problema::novo("rotulo", "campo.rotulo_repetido"));
    }
    let ajuda = ajuda_ok(&mut problemas, &n.ajuda);
    let opcoes = if n.tipo == TipoCampo::Opcao {
        if n.opcoes.iter().all(|o| o.trim().is_empty()) {
            problemas.push(Problema::novo("opcoes", "campo.sem_opcoes"));
        } else if n.opcoes.len() > MAX_OPCOES {
            problemas.push(Problema::novo("opcoes", "campo.opcoes_limite"));
        }
        opcoes_ok(&mut problemas, &n.opcoes)
    } else {
        Vec::new()
    };
    if ativos(&mut tx, alvo).await? >= MAX_ATIVOS {
        problemas.push(Problema::novo("rotulo", "campo.limite"));
    }
    falhar_se(problemas)?;
    let usadas: HashSet<String> = sqlx::query_scalar("SELECT chave FROM campo_def WHERE alvo = ?")
        .bind(alvo)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();
    let chave = chave_livre(&chave_do_rotulo(&rotulo), &usadas);
    let posicao: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(posicao) + 1, 0) FROM campo_def WHERE alvo = ?")
            .bind(alvo)
            .fetch_one(&mut *tx)
            .await?;
    let id = sqlx::query(
        "INSERT INTO campo_def (alvo, chave, rotulo, tipo, ajuda, obrigatorio, sensivel, posicao, criado_em,
                                atualizado_em)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(alvo)
    .bind(&chave)
    .bind(&rotulo)
    .bind(n.tipo.codigo())
    .bind(&ajuda)
    .bind(n.obrigatorio)
    .bind(n.sensivel)
    .bind(posicao)
    .bind(&em)
    .bind(&em)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    let mut chaves = HashSet::new();
    for (i, r) in opcoes.iter().enumerate() {
        let k = chave_livre(&chave_do_rotulo(r), &chaves);
        chaves.insert(k.clone());
        sqlx::query(
            "INSERT INTO campo_opcao (campo_id, chave, rotulo, posicao) VALUES (?, ?, ?, ?)",
        )
        .bind(id)
        .bind(&k)
        .bind(r)
        .bind(i as i64)
        .execute(&mut *tx)
        .await?;
    }
    configurado(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "criado", "chave": chave, "rotulo": rotulo, "tipo": n.tipo.codigo() }),
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Altera o campo. A lista de opcoes que chega e' a que fica, na ordem; a opcao que ja' existia e nao veio se arquiva.
/// Sem mudanca, nao grava nada.
pub async fn alterar(b: &Banco, id: i64, a: &AlteraCampo, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = def_por_id(&mut tx, id).await?;
    if atual.rev != a.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let valores = valores_do_campo(&mut tx, id).await?;
    let mut problemas = Vec::new();
    let rotulo = rotulo_ok(&mut problemas, "rotulo", &a.rotulo);
    if a.ativo && rotulo_em_uso(&mut tx, &atual.alvo, &rotulo, id).await? {
        problemas.push(Problema::novo("rotulo", "campo.rotulo_repetido"));
    }
    let ajuda = ajuda_ok(&mut problemas, &a.ajuda);
    if a.tipo != atual.tipo && valores > 0 {
        problemas.push(Problema::novo("tipo", "campo.tipo_com_valor"));
    }
    if a.ativo && !atual.ativo && ativos(&mut tx, &atual.alvo).await? >= MAX_ATIVOS {
        problemas.push(Problema::novo("ativo", "campo.limite"));
    }
    // as opcoes: as que vieram, na ordem, e as que nao vieram, arquivadas no fim
    let mut opcoes: Vec<Opcao> = Vec::new();
    if a.tipo == TipoCampo::Opcao {
        let rotulos: Vec<String> = a.opcoes.iter().map(|o| o.rotulo.clone()).collect();
        let limpos = opcoes_ok(&mut problemas, &rotulos);
        let mut chaves: HashSet<String> = atual.opcoes.iter().map(|o| o.chave.clone()).collect();
        for (i, (o, r)) in a.opcoes.iter().zip(limpos).enumerate() {
            let chave = if o.chave.is_empty() {
                let k = chave_livre(&chave_do_rotulo(&r), &chaves);
                chaves.insert(k.clone());
                k
            } else if atual.opcoes.iter().any(|x| x.chave == o.chave) {
                o.chave.clone()
            } else {
                problemas.push(Problema::novo(
                    format!("opcoes.{i}"),
                    "campo.opcao_invalida",
                ));
                continue;
            };
            if opcoes.iter().any(|x| x.chave == chave) {
                problemas.push(Problema::novo(
                    format!("opcoes.{i}"),
                    "campo.opcao_repetida",
                ));
                continue;
            }
            opcoes.push(Opcao {
                chave,
                rotulo: r,
                ativa: o.ativa,
            });
        }
        for velha in &atual.opcoes {
            if !opcoes.iter().any(|x| x.chave == velha.chave) {
                opcoes.push(Opcao {
                    ativa: false,
                    ..velha.clone()
                });
            }
        }
        let ativas = opcoes.iter().filter(|o| o.ativa).count();
        if ativas == 0 {
            problemas.push(Problema::novo("opcoes", "campo.sem_opcoes"));
        } else if ativas > MAX_OPCOES {
            problemas.push(Problema::novo("opcoes", "campo.opcoes_limite"));
        }
    }
    falhar_se(problemas)?;
    let mut mudou: Vec<&str> = Vec::new();
    if rotulo != atual.rotulo {
        mudou.push("rotulo");
    }
    if a.tipo != atual.tipo {
        mudou.push("tipo");
    }
    if ajuda != atual.ajuda {
        mudou.push("ajuda");
    }
    if a.obrigatorio != atual.obrigatorio {
        mudou.push("obrigatorio");
    }
    if a.sensivel != atual.sensivel {
        mudou.push("sensivel");
    }
    if a.ativo != atual.ativo {
        mudou.push("ativo");
    }
    let mesmas = opcoes.len() == atual.opcoes.len()
        && opcoes
            .iter()
            .zip(&atual.opcoes)
            .all(|(x, y)| x.chave == y.chave && x.rotulo == y.rotulo && x.ativa == y.ativa);
    if !mesmas {
        mudou.push("opcoes");
    }
    if mudou.is_empty() {
        return Ok(());
    }
    // reativado vai para o fim da lista dos ativos
    let posicao_nova = if a.ativo && !atual.ativo {
        Some(
            sqlx::query_scalar::<_, i64>(
                "SELECT COALESCE(MAX(posicao) + 1, 0) FROM campo_def WHERE alvo = ? AND ativo = 1",
            )
            .bind(&atual.alvo)
            .fetch_one(&mut *tx)
            .await?,
        )
    } else {
        None
    };
    sqlx::query(
        "UPDATE campo_def SET rotulo = ?, tipo = ?, ajuda = ?, obrigatorio = ?, sensivel = ?, ativo = ?,
                posicao = COALESCE(?, posicao), rev = rev + 1, atualizado_em = ?
         WHERE id = ?",
    )
    .bind(&rotulo)
    .bind(a.tipo.codigo())
    .bind(&ajuda)
    .bind(a.obrigatorio)
    .bind(a.sensivel)
    .bind(a.ativo)
    .bind(posicao_nova)
    .bind(&em)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if !mesmas {
        sqlx::query("DELETE FROM campo_opcao WHERE campo_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        for (i, o) in opcoes.iter().enumerate() {
            sqlx::query(
                "INSERT INTO campo_opcao (campo_id, chave, rotulo, posicao, ativa) VALUES (?, ?, ?, ?, ?)",
            )
            .bind(id)
            .bind(&o.chave)
            .bind(&o.rotulo)
            .bind(i as i64)
            .bind(o.ativa)
            .execute(&mut *tx)
            .await?;
        }
    }
    configurado(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "alterado", "chave": atual.chave, "rotulo": rotulo, "mudou": mudou }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Apaga o campo: so' sem valor em ficha nenhuma (com valor, desative).
pub async fn apagar(b: &Banco, id: i64, rev: i64, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = def_por_id(&mut tx, id).await?;
    if atual.rev != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    if valores_do_campo(&mut tx, id).await? > 0 {
        return Err(Erro::Conflito("campo.com_valor"));
    }
    sqlx::query("DELETE FROM campo_def WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    configurado(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "apagado", "chave": atual.chave, "rotulo": atual.rotulo }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A ordem nova dos campos ativos do alvo: cada um uma vez, e so' eles. A ordem que a tela carregou tem de ser ainda a
/// gravada ([`Erro::Conflito`]), salvo se a gravada ja' for a pedida (o mesmo pedido de novo).
pub async fn ordenar(b: &Banco, o: &OrdemCampos, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let mut ativos: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM campo_def WHERE alvo = ? AND ativo = 1 ORDER BY id")
            .bind(o.alvo.codigo())
            .fetch_all(&mut *tx)
            .await?;
    let mut pedidos = o.campos.clone();
    pedidos.sort_unstable();
    ativos.sort_unstable();
    if pedidos != ativos {
        return Err(Erro::Conflito("campo.ordem_invalida"));
    }
    let atual: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM campo_def WHERE alvo = ? AND ativo = 1 ORDER BY posicao, id",
    )
    .bind(o.alvo.codigo())
    .fetch_all(&mut *tx)
    .await?;
    if atual == o.campos {
        return Ok(());
    }
    if atual != o.antes {
        return Err(Erro::Conflito("geral.conflito"));
    }
    for (i, id) in o.campos.iter().enumerate() {
        sqlx::query("UPDATE campo_def SET posicao = ?, atualizado_em = ? WHERE id = ?")
            .bind(i as i64)
            .bind(&em)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let primeiro = o.campos.first().copied().unwrap_or_default();
    configurado(
        &mut tx,
        autor,
        &em,
        primeiro,
        json!({ "acao": "ordenado", "campos": o.campos }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// ------------------------------------------------------------------ valor na ficha

/// Quando o obrigatorio vale na gravacao da ficha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Obrigatorio {
    /// A pessoa preenche (tela, API): a ficha nova nao grava sem ele.
    Exigir,
    /// Vem de fora (triagem): a ficha nasce pendente.
    Pendente,
    /// Vem da planilha: o que veio (a coluna mapeada) vale como na tela, vazio no obrigatorio e' erro; o que nao veio
    /// fica pendente.
    Enviados,
}

/// Uma mudanca de valor a gravar: `None` = limpar.
#[derive(Debug, Clone)]
pub(crate) struct Mudanca {
    campo_id: i64,
    /// A chave, para o evento.
    pub(crate) chave: String,
    novo: Option<Valor>,
}

fn valor_da_linha(r: &sqlx::sqlite::SqliteRow, de: usize) -> Valor {
    if let Some(t) = r.get::<Option<String>, _>(de) {
        Valor::Texto(t)
    } else if let Some(i) = r.get::<Option<i64>, _>(de + 1) {
        Valor::Inteiro(i)
    } else {
        Valor::Numero(r.get::<Option<f64>, _>(de + 2).unwrap_or_default())
    }
}

/// A coluna de `campo_valor` que aponta de quem e' o valor.
fn coluna_do_alvo(alvo: AlvoCampo) -> &'static str {
    match alvo {
        AlvoCampo::Pessoa => "pessoa_id",
        AlvoCampo::Negocio => "negocio_id",
    }
}

/// Os valores gravados da ficha (ou do negocio), pelo id do campo.
async fn valores_de(
    c: &mut SqliteConnection,
    alvo: AlvoCampo,
    id_alvo: i64,
) -> Resultado<BTreeMap<i64, Valor>> {
    let sql = format!(
        "SELECT campo_id, texto, inteiro, numero FROM campo_valor WHERE {} = ?",
        coluna_do_alvo(alvo)
    );
    Ok(sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id_alvo)
        .fetch_all(c)
        .await?
        .iter()
        .map(|r| (r.get::<i64, _>(0), valor_da_linha(r, 1)))
        .collect())
}

/// Confere o que a gravacao da ficha (ou do negocio) mandou nos campos do `alvo` e devolve as mudancas (os erros vao
/// para `problemas`, com o caminho `campos.<chave>`). `id_alvo` vazio = ficha (ou negocio) nova.
pub(crate) async fn conferir(
    c: &mut SqliteConnection,
    alvo: AlvoCampo,
    id_alvo: Option<i64>,
    enviados: &BTreeMap<String, String>,
    regra: Obrigatorio,
    problemas: &mut Vec<Problema>,
) -> Resultado<Vec<Mudanca>> {
    let defs = defs_em(&mut *c, alvo, true).await?;
    let gravados = match id_alvo {
        Some(id) => valores_de(&mut *c, alvo, id).await?,
        None => BTreeMap::new(),
    };
    for k in enviados.keys() {
        if !defs.iter().any(|d| &d.chave == k) {
            problemas.push(Problema::novo(format!("campos.{k}"), "campo.desconhecido"));
        }
    }
    let mut mudancas = Vec::new();
    for d in &defs {
        let caminho = format!("campos.{}", d.chave);
        let gravado = gravados.get(&d.id);
        let enviado = enviados.get(&d.chave).map(|t| t.trim());
        match enviado {
            None => {
                if id_alvo.is_none() && d.obrigatorio && regra == Obrigatorio::Exigir {
                    problemas.push(Problema::novo(caminho, "geral.obrigatorio"));
                }
            }
            Some("") => {
                if d.obrigatorio
                    && regra != Obrigatorio::Pendente
                    && (id_alvo.is_none() || gravado.is_some())
                {
                    problemas.push(Problema::novo(caminho, "geral.obrigatorio"));
                } else if gravado.is_some() {
                    mudancas.push(Mudanca {
                        campo_id: d.id,
                        chave: d.chave.clone(),
                        novo: None,
                    });
                }
            }
            Some(t) => {
                // a mesma opcao de antes (mesmo arquivada) fica como esta
                if gravado.is_some_and(|g| g.para_editar(d.tipo) == t) {
                    continue;
                }
                match normalizar(d, t) {
                    Ok(v) if gravado == Some(&v) => {}
                    Ok(v) => mudancas.push(Mudanca {
                        campo_id: d.id,
                        chave: d.chave.clone(),
                        novo: Some(v),
                    }),
                    Err(codigo) => problemas.push(Problema::novo(caminho, codigo)),
                }
            }
        }
    }
    Ok(mudancas)
}

/// Grava as mudancas na ficha (ou no negocio) `id_alvo`, na transacao de quem chama. O valor que muda mantem o id.
pub(crate) async fn gravar(
    c: &mut SqliteConnection,
    alvo: AlvoCampo,
    id_alvo: i64,
    mudancas: &[Mudanca],
) -> Resultado<()> {
    let coluna = coluna_do_alvo(alvo);
    for m in mudancas {
        let Some(novo) = &m.novo else {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "DELETE FROM campo_valor WHERE campo_id = ? AND {coluna} = ?"
            )))
            .bind(m.campo_id)
            .bind(id_alvo)
            .execute(&mut *c)
            .await?;
            continue;
        };
        gravar_valor(&mut *c, coluna, m.campo_id, id_alvo, novo).await?;
    }
    Ok(())
}

async fn gravar_valor(
    c: &mut SqliteConnection,
    coluna: &'static str,
    campo_id: i64,
    id_alvo: i64,
    valor: &Valor,
) -> Resultado<()> {
    let (texto_v, inteiro, numero) = match valor {
        Valor::Texto(t) => (Some(t.clone()), None, None),
        Valor::Inteiro(i) => (None, Some(*i), None),
        Valor::Numero(n) => (None, None, Some(*n)),
    };
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO campo_valor (campo_id, {coluna}, texto, inteiro, numero) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (campo_id, {coluna}) DO UPDATE SET texto = excluded.texto, inteiro = excluded.inteiro,
             numero = excluded.numero"
    )))
    .bind(campo_id)
    .bind(id_alvo)
    .bind(texto_v)
    .bind(inteiro)
    .bind(numero)
    .execute(c)
    .await?;
    Ok(())
}

// ------------------------------------------------------------------ a mescla de fichas

/// O valor que passou de uma ficha a outra numa mescla, como o registro dela o guarda: desfazer devolve este, mesmo que
/// a ficha que ficou o tenha trocado.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Passado {
    campo_id: i64,
    chave: String,
    tipo: String,
    valor: String,
}

impl Valor {
    /// O valor em texto, sem perda.
    fn bruto(&self) -> String {
        match self {
            Valor::Texto(t) => t.clone(),
            Valor::Inteiro(i) => i.to_string(),
            Valor::Numero(n) => n.to_string(),
        }
    }

    fn do_bruto(tipo: TipoCampo, t: &str) -> Option<Self> {
        match tipo {
            TipoCampo::Texto | TipoCampo::Data | TipoCampo::Opcao => {
                Some(Valor::Texto(t.to_string()))
            }
            TipoCampo::Moeda | TipoCampo::SimNao => t.parse().ok().map(Valor::Inteiro),
            TipoCampo::Numero => t.parse().ok().map(Valor::Numero),
        }
    }
}

/// Os valores das linhas `ids` de `campo_valor`.
pub(crate) async fn passados(c: &mut SqliteConnection, ids: &[i64]) -> Resultado<Vec<Passado>> {
    Ok(sqlx::query(
        "SELECT v.campo_id, d.chave, d.tipo, v.texto, v.inteiro, v.numero
         FROM campo_valor v JOIN campo_def d ON d.id = v.campo_id
         WHERE v.id IN (SELECT value FROM json_each(?)) ORDER BY v.id",
    )
    .bind(serde_json::to_string(ids)?)
    .fetch_all(c)
    .await?
    .iter()
    .map(|r| Passado {
        campo_id: r.get(0),
        chave: r.get(1),
        tipo: r.get(2),
        valor: valor_da_linha(r, 3).bruto(),
    })
    .collect())
}

/// Devolve a ficha `para` o valor que passou dela para a ficha `de`. O que a `de` trocou depois fica com ela. `false` =
/// nao da' para devolver: o campo foi apagado, mudou de tipo ou perdeu a opcao.
pub(crate) async fn devolver(
    c: &mut SqliteConnection,
    p: &Passado,
    de: i64,
    para: i64,
) -> Resultado<bool> {
    let def = defs_em(&mut *c, AlvoCampo::Pessoa, false)
        .await?
        .into_iter()
        .find(|d| d.id == p.campo_id && d.chave == p.chave && d.tipo.codigo() == p.tipo);
    let Some(def) = def else {
        return Ok(false);
    };
    if def.tipo == TipoCampo::Opcao && !def.opcoes.iter().any(|o| o.chave == p.valor) {
        return Ok(false);
    }
    let Some(valor) = Valor::do_bruto(def.tipo, &p.valor) else {
        return Ok(false);
    };
    let atual = valores_de(&mut *c, AlvoCampo::Pessoa, de).await?;
    if atual.get(&def.id) == Some(&valor) {
        sqlx::query("DELETE FROM campo_valor WHERE campo_id = ? AND pessoa_id = ?")
            .bind(def.id)
            .bind(de)
            .execute(&mut *c)
            .await?;
    }
    gravar_valor(c, "pessoa_id", def.id, para, &valor).await?;
    Ok(true)
}

/// Os campos ativos do `alvo` para a ficha (ou o negocio) `id_alvo`, na ordem, com o valor inteiro (a opcao arquivada que o valor usa vem na
/// lista, para mostrar o rotulo). Quem nao ve dado pessoal passa por [`esconder`].
async fn do_alvo(
    c: &mut SqliteConnection,
    alvo: AlvoCampo,
    id_alvo: i64,
) -> Resultado<Vec<ValorCampo>> {
    let defs = defs_em(&mut *c, alvo, true).await?;
    let gravados = valores_de(&mut *c, alvo, id_alvo).await?;
    Ok(montar(&defs, &gravados))
}

/// As definicoes com os valores de uma ficha (ou de um negocio).
fn montar(defs: &[Def], gravados: &BTreeMap<i64, Valor>) -> Vec<ValorCampo> {
    defs.iter()
        .map(|d| {
            let valor = gravados
                .get(&d.id)
                .map(|v| v.para_editar(d.tipo))
                .unwrap_or_default();
            let opcoes = d
                .opcoes
                .iter()
                .filter(|o| o.ativa || o.chave == valor)
                .map(opcao_publica)
                .collect();
            ValorCampo {
                id: d.id,
                pendente: d.obrigatorio && valor.is_empty(),
                oculto: false,
                valor,
                opcoes,
                chave: d.chave.clone(),
                rotulo: d.rotulo.clone(),
                tipo: d.tipo,
                ajuda: d.ajuda.clone(),
                obrigatorio: d.obrigatorio,
                sensivel: d.sensivel,
            }
        })
        .collect()
}

/// O campo para quem nao ve dado pessoal: o valor do campo sensivel e o de todo campo de texto (texto livre, como a
/// observacao) sai vazio com `oculto`, e a lista de opcoes fica so' com as ativas (a arquivada diria qual era).
pub fn esconder(v: &mut ValorCampo) {
    if v.sensivel || v.tipo == TipoCampo::Texto {
        v.oculto = !v.valor.is_empty();
        v.valor.clear();
        v.opcoes.retain(|o| o.ativa);
    }
}

/// Os campos ativos da ficha, na ordem, com o valor. Sem dado pessoal, passam por [`esconder`].
pub(crate) async fn da_ficha(
    c: &mut SqliteConnection,
    pessoa_id: i64,
    ver_pii: bool,
) -> Resultado<Vec<ValorCampo>> {
    let mut v = do_alvo(c, AlvoCampo::Pessoa, pessoa_id).await?;
    if !ver_pii {
        v.iter_mut().for_each(esconder);
    }
    Ok(v)
}

/// Os campos ativos do negocio, na ordem, com o valor inteiro (a rota passa [`crate::mascara::negocio`] para quem nao
/// ve dado pessoal).
pub(crate) async fn do_negocio(
    c: &mut SqliteConnection,
    negocio_id: i64,
) -> Resultado<Vec<ValorCampo>> {
    do_alvo(c, AlvoCampo::Negocio, negocio_id).await
}

/// Os campos de cada um dos `negocios` da pessoa (as definicoes lidas uma vez), pelo id do negocio. Sem campo
/// ativo, o mapa vem vazio.
pub(crate) async fn dos_negocios_da_pessoa(
    c: &mut SqliteConnection,
    pessoa_id: i64,
    negocios: &[i64],
) -> Resultado<BTreeMap<i64, Vec<ValorCampo>>> {
    let defs = defs_em(&mut *c, AlvoCampo::Negocio, true).await?;
    if defs.is_empty() {
        return Ok(BTreeMap::new());
    }
    let linhas = sqlx::query(
        "SELECT v.negocio_id, v.campo_id, v.texto, v.inteiro, v.numero FROM campo_valor v
         JOIN negocio n ON n.id = v.negocio_id WHERE n.pessoa_id = ?",
    )
    .bind(pessoa_id)
    .fetch_all(&mut *c)
    .await?;
    let mut por_negocio: BTreeMap<i64, BTreeMap<i64, Valor>> = BTreeMap::new();
    for r in &linhas {
        por_negocio
            .entry(r.get::<i64, _>(0))
            .or_default()
            .insert(r.get::<i64, _>(1), valor_da_linha(r, 2));
    }
    let nada = BTreeMap::new();
    Ok(negocios
        .iter()
        .map(|id| (*id, montar(&defs, por_negocio.get(id).unwrap_or(&nada))))
        .collect())
}

// ------------------------------------------------------------------ lista e planilha

/// Quantos campos cabem como coluna na lista de pessoas.
pub const MAX_COLUNAS: usize = 3;

/// Um valor do filtro, na coluna do tipo.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Filtro {
    /// Texto (chave da opcao, data `AAAA-MM-DD`).
    Texto(String),
    /// Centavos ou sim/nao.
    Inteiro(i64),
    /// Numero.
    Numero(f64),
}

/// A coluna de `campo_valor` que guarda o valor do tipo.
fn coluna_do_tipo(tipo: TipoCampo) -> &'static str {
    match tipo {
        TipoCampo::Moeda | TipoCampo::SimNao => "inteiro",
        TipoCampo::Numero => "numero",
        TipoCampo::Texto | TipoCampo::Data | TipoCampo::Opcao => "texto",
    }
}

/// Um lado da faixa, conferido pelo tipo.
fn lado_da_faixa(d: &Def, t: &str) -> Result<Filtro, Codigo> {
    match d.tipo {
        TipoCampo::Numero => ler_numero(t).map(Filtro::Numero),
        TipoCampo::Moeda => ler_moeda(t)
            .map(Filtro::Inteiro)
            .ok_or("campo.moeda_invalida"),
        _ => ler_data(t)
            .map(|x| Filtro::Texto(tempo::data_texto(x)))
            .ok_or("campo.data_invalida"),
    }
}

/// O valor procurado (opcao ou sim/nao). A opcao arquivada tambem se procura: a ficha antiga ainda a usa.
fn valor_procurado(d: &Def, t: &str) -> Result<Filtro, Codigo> {
    if d.tipo == TipoCampo::SimNao {
        return ler_sim_nao(t)
            .map(|b| Filtro::Inteiro(i64::from(b)))
            .ok_or("campo.sim_nao_invalido");
    }
    let alvo = texto::comparavel(t);
    d.opcoes
        .iter()
        .find(|o| o.chave == t || texto::comparavel(&o.rotulo) == alvo)
        .map(|o| Filtro::Texto(o.chave.clone()))
        .ok_or("campo.opcao_invalida")
}

/// Um pedido de filtro por campo customizado, de onde vier (a lista ou a condicao de um segmento).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PedidoFiltro<'a> {
    /// A chave do campo (vazio = sem filtro).
    pub(crate) chave: &'a str,
    /// O valor (opcao, sim/nao).
    pub(crate) valor: &'a str,
    /// A partir de.
    pub(crate) de: &'a str,
    /// Ate'.
    pub(crate) ate: &'a str,
    /// Sem valor (`true`) ou com valor (`false`).
    pub(crate) vazio: Option<bool>,
}

/// Os nomes dos parametros do pedido, para o erro apontar o lugar certo.
#[derive(Debug, Clone)]
pub(crate) struct NomesFiltro {
    chave: String,
    valor: String,
    de: String,
    ate: String,
    vazio: String,
}

impl NomesFiltro {
    /// Os parametros da lista de pessoas.
    fn da_lista() -> Self {
        Self {
            chave: "campo".into(),
            valor: "campo_valor".into(),
            de: "campo_de".into(),
            ate: "campo_ate".into(),
            vazio: "campo_vazio".into(),
        }
    }

    /// Os campos da condicao `prefixo` (`condicoes.2`).
    pub(crate) fn da_condicao(prefixo: &str) -> Self {
        Self {
            chave: format!("{prefixo}.chave"),
            valor: format!("{prefixo}.valor"),
            de: format!("{prefixo}.de"),
            ate: format!("{prefixo}.ate"),
            vazio: format!("{prefixo}.vazio"),
        }
    }
}

/// O filtro da lista de pessoas por um campo customizado: o pedaco do `WHERE` (sobre `pessoa p`) e os valores, na
/// ordem dos `?`. Sem `campo`, nada. Para quem nao ve dado pessoal, o campo sensivel so' filtra por ter ou nao ter
/// valor (o filtro pelo valor diria o que a mascara esconde).
pub(crate) async fn filtro_da_lista(
    c: &mut SqliteConnection,
    busca: &BuscaPessoas,
    ver_pii: bool,
) -> Resultado<Option<(String, Vec<Filtro>)>> {
    let pedido = PedidoFiltro {
        chave: &busca.campo,
        valor: &busca.campo_valor,
        de: &busca.campo_de,
        ate: &busca.campo_ate,
        vazio: busca.campo_vazio,
    };
    filtro_por_campo(c, pedido, &NomesFiltro::da_lista(), ver_pii).await
}

/// O filtro por campo customizado de [`filtro_da_lista`], com os nomes dos parametros de quem pede.
pub(crate) async fn filtro_por_campo(
    c: &mut SqliteConnection,
    pedido: PedidoFiltro<'_>,
    n: &NomesFiltro,
    ver_pii: bool,
) -> Resultado<Option<(String, Vec<Filtro>)>> {
    let valor = pedido.valor.trim();
    let de = pedido.de.trim();
    let ate = pedido.ate.trim();
    let chave = pedido.chave.trim();
    let com_valor = !valor.is_empty();
    let com_faixa = !de.is_empty() || !ate.is_empty();
    let lado = if de.is_empty() { &n.ate } else { &n.de };
    if chave.is_empty() {
        if com_valor || com_faixa || pedido.vazio.is_some() {
            return Err(Erro::campo(&n.chave, "campo.filtro_invalido"));
        }
        return Ok(None);
    }
    let d = defs_em(&mut *c, AlvoCampo::Pessoa, true)
        .await?
        .into_iter()
        .find(|d| d.chave == chave)
        .ok_or_else(|| Erro::campo(&n.chave, "campo.desconhecido"))?;
    let existe = "EXISTS (SELECT 1 FROM campo_valor v WHERE v.pessoa_id = p.id AND v.campo_id = ?";
    if let Some(vazio) = pedido.vazio {
        if com_valor || com_faixa {
            return Err(Erro::campo(&n.vazio, "campo.filtro_invalido"));
        }
        let nao = if vazio { "NOT " } else { "" };
        return Ok(Some((
            format!("{nao}{existe})"),
            vec![Filtro::Inteiro(d.id)],
        )));
    }
    if !com_valor && !com_faixa {
        return Err(Erro::campo(&n.chave, "campo.filtro_invalido"));
    }
    let por_faixa = matches!(
        d.tipo,
        TipoCampo::Numero | TipoCampo::Moeda | TipoCampo::Data
    );
    let por_valor = matches!(d.tipo, TipoCampo::Opcao | TipoCampo::SimNao);
    if com_valor && !por_valor {
        return Err(Erro::campo(&n.valor, "campo.filtro_invalido"));
    }
    if com_faixa && !por_faixa {
        return Err(Erro::campo(lado, "campo.filtro_invalido"));
    }
    if d.sensivel && !ver_pii {
        let onde = if com_valor { &n.valor } else { lado };
        return Err(Erro::campo(onde, "campo.filtro_oculto"));
    }
    let col = coluna_do_tipo(d.tipo);
    let mut sql = existe.to_string();
    let mut binds = vec![Filtro::Inteiro(d.id)];
    if com_valor {
        let v = valor_procurado(&d, valor).map_err(|c| Erro::campo(&n.valor, c))?;
        sql.push_str(&format!(" AND v.{col} = ?"));
        binds.push(v);
    } else {
        let mut problemas = Vec::new();
        for (nome, t, op) in [(&n.de, de, ">="), (&n.ate, ate, "<=")] {
            if t.is_empty() {
                continue;
            }
            match lado_da_faixa(&d, t) {
                Ok(v) => {
                    sql.push_str(&format!(" AND v.{col} {op} ?"));
                    binds.push(v);
                }
                Err(codigo) => problemas.push(Problema::novo(nome, codigo)),
            }
        }
        falhar_se(problemas)?;
    }
    sql.push(')');
    Ok(Some((sql, binds)))
}

/// As definicoes pedidas como coluna da lista (`a,b`): ativas da ficha, na ordem pedida, sem repetir, ate'
/// [`MAX_COLUNAS`].
pub(crate) async fn colunas_da_lista(
    c: &mut SqliteConnection,
    colunas: &str,
) -> Resultado<Vec<Def>> {
    let mut chaves: Vec<&str> = Vec::new();
    for k in colunas.split(',').map(str::trim).filter(|k| !k.is_empty()) {
        if !chaves.contains(&k) {
            chaves.push(k);
        }
    }
    if chaves.is_empty() {
        return Ok(Vec::new());
    }
    if chaves.len() > MAX_COLUNAS {
        return Err(Erro::campo("colunas", "campo.colunas_demais"));
    }
    let defs = defs_em(&mut *c, AlvoCampo::Pessoa, true).await?;
    chaves
        .iter()
        .map(|k| {
            defs.iter()
                .find(|d| d.chave == *k)
                .cloned()
                .ok_or_else(|| Erro::campo("colunas", "campo.desconhecido"))
        })
        .collect()
}

/// Os valores das `defs` para cada uma das `pessoas`, pelo id da pessoa (uma consulta so'). Sem dado pessoal, passam
/// por [`esconder`].
pub(crate) async fn das_pessoas(
    c: &mut SqliteConnection,
    defs: &[Def],
    pessoas: &[i64],
    ver_pii: bool,
) -> Resultado<BTreeMap<i64, Vec<ValorCampo>>> {
    if defs.is_empty() || pessoas.is_empty() {
        return Ok(BTreeMap::new());
    }
    let marcas = |n: usize| vec!["?"; n].join(", ");
    let sql = format!(
        "SELECT pessoa_id, campo_id, texto, inteiro, numero FROM campo_valor
         WHERE campo_id IN ({}) AND pessoa_id IN ({})",
        marcas(defs.len()),
        marcas(pessoas.len())
    );
    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
    for d in defs {
        q = q.bind(d.id);
    }
    for p in pessoas {
        q = q.bind(*p);
    }
    let mut por_pessoa: BTreeMap<i64, BTreeMap<i64, Valor>> = BTreeMap::new();
    for r in &q.fetch_all(&mut *c).await? {
        por_pessoa
            .entry(r.get::<i64, _>(0))
            .or_default()
            .insert(r.get::<i64, _>(1), valor_da_linha(r, 2));
    }
    let nada = BTreeMap::new();
    Ok(pessoas
        .iter()
        .map(|id| {
            let mut v = montar(defs, por_pessoa.get(id).unwrap_or(&nada));
            if !ver_pii {
                v.iter_mut().for_each(esconder);
            }
            (*id, v)
        })
        .collect())
}

/// Os campos ativos da ficha para a planilha: `(id, chave, rotulo, tipo)` na ordem.
pub(crate) async fn da_planilha(
    c: &mut SqliteConnection,
) -> Resultado<Vec<(i64, String, String, TipoCampo)>> {
    Ok(defs_em(c, AlvoCampo::Pessoa, true)
        .await?
        .into_iter()
        .map(|d| (d.id, d.chave, d.rotulo, d.tipo))
        .collect())
}

/// Os valores de todas as fichas nos campos `ids`, na forma de editar: pessoa -> campo -> texto.
pub(crate) async fn valores_da_planilha(
    c: &mut SqliteConnection,
    campos: &[(i64, String, String, TipoCampo)],
) -> Resultado<BTreeMap<i64, BTreeMap<i64, String>>> {
    let mut v: BTreeMap<i64, BTreeMap<i64, String>> = BTreeMap::new();
    if campos.is_empty() {
        return Ok(v);
    }
    let linhas = sqlx::query(
        "SELECT pessoa_id, campo_id, texto, inteiro, numero FROM campo_valor WHERE pessoa_id IS NOT NULL",
    )
    .fetch_all(&mut *c)
    .await?;
    for r in &linhas {
        let campo_id: i64 = r.get(1);
        if let Some((_, _, _, tipo)) = campos.iter().find(|x| x.0 == campo_id) {
            v.entry(r.get::<i64, _>(0))
                .or_default()
                .insert(campo_id, valor_da_linha(r, 2).para_editar(*tipo));
        }
    }
    Ok(v)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_chave_nasce_do_rotulo() {
        assert_eq!(chave_do_rotulo("Data da 1ª compra"), "data_da_1_compra");
        assert_eq!(chave_do_rotulo("  Religião / Crença "), "religiao_crenca");
        assert_eq!(chave_do_rotulo("2º contato"), "c_2_contato");
        assert_eq!(chave_do_rotulo("!!!"), "campo");
        assert_eq!(chave_do_rotulo(&"a".repeat(50)).len(), CHAVE_MAX);
        let usadas: HashSet<String> = ["cor".to_string(), "cor_2".to_string()].into();
        assert_eq!(chave_livre("cor", &usadas), "cor_3");
        assert_eq!(chave_livre("tamanho", &usadas), "tamanho");
    }
}
