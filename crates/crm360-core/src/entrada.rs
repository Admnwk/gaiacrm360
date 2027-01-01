// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A fila de entrada: o que chega de fora antes de virar ficha, e a triagem.
//!
//! Regras:
//! * um envio nao e' uma pessoa: tudo chega na fila e a ficha so' nasce quando alguem aceita;
//! * o canal nasce desligado; desligado, o envio e' recusado como se o canal nao existisse;
//! * o mesmo envio (mesmo id de quem manda) entra uma vez so': a conferencia e a gravacao estao na mesma transacao,
//!   e o envio repetido devolve a entrada que ja' existe;
//! * nome e ao menos um contato valido (telefone ou e-mail) sao obrigatorios; o campo que veio e nao serve fica
//!   guardado como veio, com aviso, e nao derruba o envio;
//! * o envio do outro sistema e' assinado (padrao Standard Webhooks): HMAC-SHA256 de `id.horario.corpo` sobre os bytes
//!   que chegaram, horario a ate' 5 minutos do relogio do servidor, comparacao em tempo constante; depois de girar o
//!   segredo, o anterior ainda vale 24 horas;
//! * cada decisao (aceitar, juntar a uma ficha, descartar, reabrir) confere o estado e a revisao de novo no UPDATE:
//!   duas pessoas decidindo a mesma entrada, so' a primeira grava; aceitar cria a ficha (e o negocio, se pedido) na
//!   MESMA transacao da decisao;
//! * juntar acrescenta a ficha o contato e o documento que faltam; documento diferente do da ficha e' outra pessoa e
//!   e' recusado;
//! * a decisao grava o seu evento: na ficha (aceita, juntada) ou na trilha (descartada, reaberta).

use std::collections::BTreeSet;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_tipos::consentimento::Canal;
use crm360_tipos::entrada::{
    Aceitar, AlteraOrigem, BuscaEntradas, Campanha, ContagemEntradas, Decidida, Descartar,
    DescartarLote, Entrada, Envio, EstadoEntrada, ItemEntrada, Juntar, MotivoDescarte, NovaOrigem,
    Origem, OrigemCriada, Recebida, SegredoGirado, TesteCanal, TipoOrigem,
};
use crm360_tipos::negocio::NovoNegocio;
use crm360_tipos::pessoa::{
    Contato, Estagio, Gravado, Pagina, Parecida, PessoaEntrada, TipoContato, TipoPessoa,
};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use sqlx::sqlite::SqliteQueryResult;
use sqlx::{Row, SqliteConnection};
use time::{Duration, OffsetDateTime};

use crate::banco::Banco;
use crate::campo::Obrigatorio;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, tipo, Autor, Novo};
use crate::mensagens::Codigo;
use crate::{acaso, consentimento, documento, negocio, pessoa, tempo, texto, titular};

/// Quanto o horario do envio assinado pode estar longe do relogio do servidor, para tras ou para frente.
pub const JANELA_ASSINATURA: Duration = Duration::minutes(5);
/// Quanto o segredo anterior ainda vale depois de girar.
pub const SEGREDO_ANTERIOR_VALE: Duration = Duration::hours(24);
/// O maior corpo de envio aceito, em bytes.
pub const CORPO_MAX: usize = 64 * 1024;
/// Quantas entradas um lote descarta de uma vez.
pub const LOTE_MAX: usize = 200;

/// Tamanhos maximos, em caracteres.
mod limite {
    pub(super) const NOME: usize = 200;
    pub(super) const CAMPO: usize = 200;
    pub(super) const MENSAGEM: usize = 2000;
    pub(super) const ENDERECO: usize = 500;
    pub(super) const REF: usize = 255;
    pub(super) const ORIGEM: usize = 60;
    pub(super) const MOTIVO: usize = 300;
}

// ------------------------------------------------------------------ assinatura (Standard Webhooks)

/// Um segredo novo: `whsec_` + 32 bytes aleatorios em base64.
pub(crate) fn segredo_novo() -> Resultado<String> {
    let mut b = [0u8; 32];
    acaso::encher(&mut b)?;
    Ok(format!("whsec_{}", BASE64.encode(b)))
}

/// A chave do segredo: o base64 depois de `whsec_`.
fn chave_do_segredo(segredo: &str) -> Option<Vec<u8>> {
    let b64 = segredo.strip_prefix("whsec_").unwrap_or(segredo);
    BASE64.decode(b64).ok().filter(|k| !k.is_empty())
}

fn mac(chave: &[u8], id: &str, horario: &str, corpo: &[u8]) -> Option<Hmac<Sha256>> {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(chave).ok()?;
    m.update(id.as_bytes());
    m.update(b".");
    m.update(horario.as_bytes());
    m.update(b".");
    m.update(corpo);
    Some(m)
}

/// A assinatura do envio no formato do cabecalho `webhook-signature` (`v1,<base64>`). Serve ao outro sistema (e ao
/// teste) para assinar; `None` = segredo ilegivel.
pub fn assinar(segredo: &str, id: &str, horario: i64, corpo: &[u8]) -> Option<String> {
    let chave = chave_do_segredo(segredo)?;
    let m = mac(&chave, id, &horario.to_string(), corpo)?;
    Some(format!("v1,{}", BASE64.encode(m.finalize().into_bytes())))
}

/// Confere o envio assinado: `id` (`webhook-id`), `horario` (`webhook-timestamp`, segundos), `cabecalho`
/// (`webhook-signature`, uma ou mais `v1,<base64>` separadas por espaco) contra cada segredo valido. O corpo e' o
/// que chegou, byte a byte.
pub fn conferir_assinatura(
    segredos: &[&str],
    id: &str,
    horario: &str,
    corpo: &[u8],
    cabecalho: &str,
    agora: OffsetDateTime,
) -> Result<(), Codigo> {
    let id = id.trim();
    let horario = horario.trim();
    if id.is_empty() || id.len() > limite::REF {
        return Err("entrada.assinatura_invalida");
    }
    let Ok(segundos) = horario.parse::<i64>() else {
        return Err("entrada.assinatura_invalida");
    };
    let Ok(quando) = OffsetDateTime::from_unix_timestamp(segundos) else {
        return Err("entrada.assinatura_invalida");
    };
    if (agora - quando).abs() > JANELA_ASSINATURA {
        return Err("entrada.assinatura_fora_da_janela");
    }
    let enviadas: Vec<Vec<u8>> = cabecalho
        .split_whitespace()
        .filter_map(|p| p.strip_prefix("v1,"))
        .filter_map(|b| BASE64.decode(b).ok())
        .collect();
    for segredo in segredos {
        let Some(chave) = chave_do_segredo(segredo) else {
            continue;
        };
        for assinatura in &enviadas {
            let Some(m) = mac(&chave, id, horario, corpo) else {
                continue;
            };
            // `verify_slice` compara em tempo constante
            if m.verify_slice(assinatura).is_ok() {
                return Ok(());
            }
        }
    }
    Err("entrada.assinatura_invalida")
}

// ------------------------------------------------------------------ o envio

/// O envio conferido.
#[derive(Debug, Default)]
struct Limpo {
    nome: String,
    documento: String,
    telefone: String,
    telefone_chave: String,
    email: String,
    email_chave: String,
    empresa: String,
    mensagem: String,
    utm: [String; 5],
    pagina: String,
    referencia: String,
    avisos: Vec<Codigo>,
}

/// Texto curto: espacos simples e cortado no limite (parametro de campanha e endereco chegam longos de proposito).
fn cortado(t: &str, max: usize) -> String {
    texto::espacos_simples(t).chars().take(max).collect()
}

fn limpar(b: &Banco, e: &Envio) -> Resultado<Limpo> {
    let pais = b.pais();
    let mut problemas = Vec::new();
    let mut avisos = Vec::new();
    let nome = texto::espacos_simples(&e.nome);
    if nome.is_empty() {
        problemas.push(Problema::novo("nome", "geral.obrigatorio"));
    } else if nome.chars().count() > limite::NOME {
        problemas.push(Problema::novo("nome", "geral.muito_longo"));
    }
    let mensagem = e.mensagem.trim().to_string();
    if mensagem.chars().count() > limite::MENSAGEM {
        problemas.push(Problema::novo("mensagem", "geral.muito_longo"));
    }
    for (campo, v) in [
        ("documento", &e.documento),
        ("telefone", &e.telefone),
        ("email", &e.email),
        ("empresa", &e.empresa),
    ] {
        if v.trim().chars().count() > limite::CAMPO {
            problemas.push(Problema::novo(campo, "geral.muito_longo"));
        }
    }

    // documento: CPF ou CNPJ valido; o que nao serve sai com aviso (o envio fica pelo contato)
    let mut doc = documento::normalizar(&e.documento);
    let valido = match doc.len() {
        0 => true,
        11 => documento::cpf_valido(&doc),
        14 => documento::cnpj_valido(&doc),
        _ => false,
    };
    if !valido {
        avisos.push("entrada.documento_invalido");
        doc.clear();
    }

    let telefone = texto::espacos_simples(&e.telefone);
    let telefone_chave = if telefone.is_empty() {
        String::new()
    } else {
        pais.telefone_chave(&telefone).unwrap_or_else(|| {
            avisos.push("pessoa.telefone_invalido");
            String::new()
        })
    };
    let email = e.email.trim().to_string();
    let email_chave = if email.is_empty() {
        String::new()
    } else {
        pais.email_chave(&email).unwrap_or_else(|| {
            avisos.push("pessoa.email_invalido");
            String::new()
        })
    };
    if telefone_chave.is_empty() && email_chave.is_empty() {
        let campo = if telefone.is_empty() && !email.is_empty() {
            "email"
        } else {
            "telefone"
        };
        problemas.push(Problema::novo(campo, "entrada.sem_contato"));
    }
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    Ok(Limpo {
        nome,
        documento: doc,
        telefone,
        telefone_chave,
        email,
        email_chave,
        empresa: texto::espacos_simples(&e.empresa),
        mensagem,
        utm: [
            cortado(&e.utm_source, limite::CAMPO),
            cortado(&e.utm_medium, limite::CAMPO),
            cortado(&e.utm_campaign, limite::CAMPO),
            cortado(&e.utm_term, limite::CAMPO),
            cortado(&e.utm_content, limite::CAMPO),
        ],
        pagina: cortado(&e.pagina, limite::ENDERECO),
        referencia: cortado(&e.referencia, limite::ENDERECO),
        avisos,
    })
}

/// O canal que recebe envios de fora, pela chave publica: so' ligado e nao excluido.
#[derive(Debug, Clone)]
pub struct OrigemPublica {
    /// Id.
    pub id: i64,
    /// Tipo.
    pub tipo: TipoOrigem,
    /// Nome (o formulario mostra).
    pub nome: String,
    /// O texto de marketing vigente, quando o canal pede o consentimento e ha' texto publicado (vazio = nao
    /// oferece).
    pub texto_termo: String,
    /// O id desse texto: o formulario manda de volta, e o envio guarda o que a pessoa viu.
    pub termo_id: Option<i64>,
    /// Os sites que podem mostrar o formulario dentro da pagina deles.
    pub sites: Vec<String>,
    segredo: String,
    segredo_anterior: Option<String>,
}

impl OrigemPublica {
    /// Os segredos que valem agora: o atual e, logo depois de girar, o anterior.
    pub fn segredos(&self) -> Vec<&str> {
        let mut v = Vec::with_capacity(2);
        if !self.segredo.is_empty() {
            v.push(self.segredo.as_str());
        }
        if let Some(a) = &self.segredo_anterior {
            v.push(a.as_str());
        }
        v
    }
}

/// O canal ligado com esta chave, ou `None`.
pub async fn origem_publica(
    b: &Banco,
    chave: &str,
    agora: OffsetDateTime,
) -> Resultado<Option<OrigemPublica>> {
    let linha = sqlx::query(
        "SELECT id, tipo, pede_marketing, segredo, segredo_anterior, segredo_anterior_ate, nome, sites
         FROM origem_entrada WHERE chave = ? AND ativo = 1 AND excluido_em IS NULL",
    )
    .bind(chave)
    .fetch_optional(b.pool())
    .await?;
    let Some(r) = linha else {
        return Ok(None);
    };
    let agora_texto = tempo::texto(agora);
    let anterior: String = r.get(4);
    let ate: Option<String> = r.get(5);
    let anterior = (!anterior.is_empty() && ate.is_some_and(|a| a.as_str() > agora_texto.as_str()))
        .then_some(anterior);
    let tipo: String = r.get(1);
    let sites: String = r.get(7);
    let pede: i64 = r.get(2);
    let termo = if pede == 1 {
        let mut c = b.pool().acquire().await?;
        consentimento::termo_de_marketing(&mut c, None).await?
    } else {
        None
    };
    let (termo_id, texto_termo) = termo.map_or((None, String::new()), |(id, t)| (Some(id), t));
    Ok(Some(OrigemPublica {
        id: r.get(0),
        tipo: TipoOrigem::do_codigo(&tipo).unwrap_or_default(),
        nome: r.get(6),
        texto_termo,
        termo_id,
        sites: lista_de_sites(&sites),
        segredo: r.get(3),
        segredo_anterior: anterior,
    }))
}

// ------------------------------------------------------------------ formulario: sites e carimbo

/// Quantos sites podem mostrar o mesmo formulario.
pub const SITES_MAX: usize = 10;
/// O formulario preenchido mais depressa que isto e' robo.
pub const CARIMBO_MINIMO: Duration = Duration::seconds(3);
/// O formulario aberto ha' mais que isto venceu (a pessoa recarrega a pagina).
pub const CARIMBO_MAXIMO: Duration = Duration::hours(2);

/// O endereco de um site como o navegador o compara (`https://www.exemplo.com.br`, sem caminho), ou `None` se nao
/// serve: so' `https`, ou `http` no proprio computador (teste); nome com letras, digitos e traco; porta opcional.
pub fn site_normalizado(texto: &str) -> Option<String> {
    let t = texto.trim().trim_end_matches('/').to_ascii_lowercase();
    let (esquema, resto) = t.split_once("://")?;
    let (host, porta) = match resto.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (resto, None),
    };
    let local = matches!(host, "localhost" | "127.0.0.1");
    if !(esquema == "https" || (esquema == "http" && local)) {
        return None;
    }
    if let Some(p) = porta {
        if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let rotulo_ok = |r: &str| {
        !r.is_empty()
            && r.len() <= 63
            && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !r.starts_with('-')
            && !r.ends_with('-')
    };
    let host_ok = !host.is_empty() && host.len() <= 253 && host.split('.').all(rotulo_ok);
    host_ok.then_some(t)
}

/// Os sites conferidos, sem repetir; o que nao serve volta como problema do campo `sites.N`.
fn conferir_sites(sites: &[String], problemas: &mut Vec<Problema>) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for (i, s) in sites.iter().enumerate() {
        if s.trim().is_empty() {
            continue;
        }
        match site_normalizado(s) {
            Some(n) if !v.contains(&n) => v.push(n),
            Some(_) => {}
            None => problemas.push(Problema::novo(
                format!("sites.{i}"),
                "entrada.site_invalido",
            )),
        }
    }
    if v.len() > SITES_MAX {
        problemas.push(Problema::novo("sites", "entrada.sites_demais"));
    }
    v
}

fn lista_de_sites(gravado: &str) -> Vec<String> {
    gravado
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// O segredo da instalacao que assina o carimbo do formulario; criado na primeira vez.
async fn segredo_da_instalacao(b: &Banco) -> Resultado<Vec<u8>> {
    const SQL: &str = "SELECT valor FROM instalacao WHERE chave = 'carimbo'";
    if let Some(v) = sqlx::query_scalar::<_, String>(SQL)
        .fetch_optional(b.pool())
        .await?
    {
        return Ok(v.into_bytes());
    }
    let mut novo = [0u8; 32];
    acaso::encher(&mut novo)?;
    // dois pedidos ao mesmo tempo: o primeiro grava, o segundo ignora e le o do primeiro
    sqlx::query("INSERT OR IGNORE INTO instalacao (chave, valor) VALUES ('carimbo', ?)")
        .bind(acaso::hex(&novo))
        .execute(b.pool())
        .await?;
    let v: String = sqlx::query_scalar(SQL).fetch_one(b.pool()).await?;
    Ok(v.into_bytes())
}

fn mac_do_carimbo(
    segredo: &[u8],
    chave_canal: &str,
    horario: i64,
    sorteio: &str,
) -> Option<Hmac<Sha256>> {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(segredo).ok()?;
    m.update(chave_canal.as_bytes());
    m.update(b".");
    m.update(horario.to_string().as_bytes());
    m.update(b".");
    m.update(sorteio.as_bytes());
    Some(m)
}

fn de_hex(t: &str) -> Option<Vec<u8>> {
    if !t.len().is_multiple_of(2) {
        return None;
    }
    (0..t.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(t.get(i..i + 2)?, 16).ok())
        .collect()
}

/// O carimbo que vai escondido no formulario: o horario em que a pagina foi montada, um sorteio e a assinatura dos dois com
/// a chave do canal. Volta no envio; sem ele (ou mexido) e' robo. O sorteio separa duas paginas abertas no mesmo segundo: o
/// carimbo tambem diz se o envio e' repetido, e iguais fariam o segundo visitante se perder como repeticao do primeiro.
pub async fn carimbo(b: &Banco, chave_canal: &str, agora: OffsetDateTime) -> Resultado<String> {
    let segredo = segredo_da_instalacao(b).await?;
    let horario = agora.unix_timestamp();
    let mut sorte = [0u8; 8];
    acaso::encher(&mut sorte)?;
    let sorteio = acaso::hex(&sorte);
    let m = mac_do_carimbo(&segredo, chave_canal, horario, &sorteio)
        .ok_or_else(|| Erro::Interno("chave do carimbo".into()))?;
    Ok(format!(
        "{horario}.{sorteio}.{}",
        acaso::hex(&m.finalize().into_bytes())
    ))
}

/// `true` = o carimbo e' deste canal, foi assinado aqui, e a pagina ficou aberta entre [`CARIMBO_MINIMO`] e
/// [`CARIMBO_MAXIMO`]. A assinatura e' comparada em tempo constante.
pub async fn conferir_carimbo(
    b: &Banco,
    chave_canal: &str,
    carimbo: &str,
    agora: OffsetDateTime,
) -> Resultado<bool> {
    let Some((horario, resto)) = carimbo.trim().split_once('.') else {
        return Ok(false);
    };
    let Some((sorteio, assinatura)) = resto.split_once('.') else {
        return Ok(false);
    };
    let Ok(horario) = horario.parse::<i64>() else {
        return Ok(false);
    };
    let Ok(quando) = OffsetDateTime::from_unix_timestamp(horario) else {
        return Ok(false);
    };
    let idade = agora - quando;
    if idade < CARIMBO_MINIMO || idade > CARIMBO_MAXIMO {
        return Ok(false);
    }
    let Some(enviada) = de_hex(assinatura) else {
        return Ok(false);
    };
    let segredo = segredo_da_instalacao(b).await?;
    Ok(mac_do_carimbo(&segredo, chave_canal, horario, sorteio)
        .is_some_and(|m| m.verify_slice(&enviada).is_ok()))
}

/// O id do envio como fica gravado. O que passa do limite vira o resumo dele inteiro: cortado, dois envios diferentes
/// com o mesmo comeco virariam um, e o segundo contato se perderia como repetido.
fn referencia_do_envio(ref_externa: &str) -> String {
    let r = ref_externa.trim();
    if r.chars().count() <= limite::REF {
        r.to_string()
    } else {
        format!("sha256:{}", acaso::hash_do_token(r))
    }
}

/// Ate' a versao 0.7 o id comprido ficava gravado cortado. A reentrega de um envio daquele tempo e' o mesmo comeco com o
/// mesmo conteudo; so' o comeco igual pode ser outro envio.
async fn recebida_com_id_cortado(
    c: &mut SqliteConnection,
    origem_id: i64,
    ref_externa: &str,
    l: &Limpo,
) -> Resultado<Option<i64>> {
    let r = ref_externa.trim();
    if r.chars().count() <= limite::REF {
        return Ok(None);
    }
    let cortado: String = r.chars().take(limite::REF).collect();
    Ok(sqlx::query_scalar(
        "SELECT id FROM entrada WHERE origem_id = ? AND ref_externa = ? AND ref_externa <> '' AND nome = ? AND documento = ?
                AND telefone = ? AND email = ? AND mensagem = ?",
    )
    .bind(origem_id)
    .bind(cortado)
    .bind(&l.nome)
    .bind(&l.documento)
    .bind(&l.telefone)
    .bind(&l.email)
    .bind(&l.mensagem)
    .fetch_optional(c)
    .await?)
}

/// Recebe um envio do canal `origem_id`. `ref_externa` = o id do envio dado por quem manda (vazio = sem id): o
/// mesmo id devolve a entrada que ja' existe, sem gravar nada.
pub async fn receber(
    b: &Banco,
    origem_id: i64,
    ref_externa: &str,
    e: &Envio,
    agora: OffsetDateTime,
) -> Resultado<Recebida> {
    let em = tempo::texto(agora);
    let referencia = referencia_do_envio(ref_externa);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let origem = sqlx::query(
        "SELECT pede_marketing FROM origem_entrada WHERE id = ? AND ativo = 1 AND excluido_em IS NULL",
    )
    .bind(origem_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Erro::NaoEncontrado)?;
    if !referencia.is_empty() {
        let ja: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM entrada WHERE origem_id = ? AND ref_externa = ? AND ref_externa <> ''",
        )
        .bind(origem_id)
        .bind(&referencia)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(id) = ja {
            return Ok(Recebida { id, repetida: true });
        }
    }
    let mut l = limpar(b, e)?;
    if let Some(id) = recebida_com_id_cortado(&mut tx, origem_id, ref_externa, &l).await? {
        return Ok(Recebida { id, repetida: true });
    }
    // quem pediu a eliminacao e manda de novo: o envio e' dele e entra, com aviso para quem decide
    if titular::suprimida(
        &mut tx,
        b,
        &l.documento,
        &[l.telefone_chave.as_str(), l.email_chave.as_str()],
    )
    .await?
    {
        l.avisos.push("entrada.titular_suprimido");
    }
    let pede: i64 = origem.get(0);
    // sem texto que a pessoa viu nao ha o que aceitar: a caixa marcada sozinha nao e' consentimento
    let termo_id = if e.marketing && pede == 1 {
        consentimento::termo_de_marketing(&mut tx, e.termo_id)
            .await?
            .map(|(id, _)| id)
    } else {
        None
    };
    let marketing = termo_id.is_some();
    if e.marketing && pede == 1 && !marketing {
        l.avisos.push("entrada.marketing_sem_termo");
    }
    let avisos = Value::from(l.avisos.clone()).to_string();
    let id = sqlx::query(
        "INSERT INTO entrada (origem_id, ref_externa, recebida_em, nome, documento, telefone, telefone_chave, email,
                              email_chave, empresa, mensagem, utm_source, utm_medium, utm_campaign, utm_term,
                              utm_content, pagina, referencia, marketing, termo_id, avisos)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(origem_id)
    .bind(&referencia)
    .bind(&em)
    .bind(&l.nome)
    .bind(&l.documento)
    .bind(&l.telefone)
    .bind(&l.telefone_chave)
    .bind(&l.email)
    .bind(&l.email_chave)
    .bind(&l.empresa)
    .bind(&l.mensagem)
    .bind(&l.utm[0])
    .bind(&l.utm[1])
    .bind(&l.utm[2])
    .bind(&l.utm[3])
    .bind(&l.utm[4])
    .bind(&l.pagina)
    .bind(&l.referencia)
    .bind(i64::from(marketing))
    .bind(termo_id)
    .bind(&avisos)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    tx.commit().await?;
    Ok(Recebida {
        id,
        repetida: false,
    })
}

// ------------------------------------------------------------------ canais

#[derive(sqlx::FromRow)]
struct LinhaOrigem {
    id: i64,
    tipo: String,
    nome: String,
    chave: String,
    ativo: i64,
    pede_marketing: i64,
    segredo_anterior_ate: Option<String>,
    sites: String,
    novas: i64,
    rev: i64,
    criado_em: String,
}

const SELECAO_ORIGEM: &str = "SELECT o.id, o.tipo, o.nome, o.chave, o.ativo, o.pede_marketing,
        o.segredo_anterior_ate, o.sites,
        (SELECT count(*) FROM entrada e WHERE e.origem_id = o.id AND e.estado = 'nova') AS novas,
        o.rev, o.criado_em
    FROM origem_entrada o";

impl LinhaOrigem {
    fn origem(self, agora: &str) -> Origem {
        Origem {
            id: self.id,
            tipo: TipoOrigem::do_codigo(&self.tipo).unwrap_or_default(),
            nome: self.nome,
            chave: self.chave,
            ativo: self.ativo == 1,
            pede_marketing: self.pede_marketing == 1,
            segredo_anterior_ate: self.segredo_anterior_ate.filter(|a| a.as_str() > agora),
            sites: lista_de_sites(&self.sites),
            novas: self.novas,
            rev: self.rev,
            criado_em: self.criado_em,
        }
    }
}

async fn origem_viva(c: &mut SqliteConnection, id: i64, agora: &str) -> Resultado<Origem> {
    let sql = format!("{SELECAO_ORIGEM} WHERE o.id = ? AND o.excluido_em IS NULL");
    let l: Option<LinhaOrigem> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?;
    Ok(l.ok_or(Erro::NaoEncontrado)?.origem(agora))
}

/// Os canais, na ordem de criacao.
pub async fn origens(b: &Banco, agora: OffsetDateTime) -> Resultado<Vec<Origem>> {
    let sql = format!("{SELECAO_ORIGEM} WHERE o.excluido_em IS NULL ORDER BY o.id");
    let linhas: Vec<LinhaOrigem> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(b.pool())
        .await?;
    let agora = tempo::texto(agora);
    Ok(linhas.into_iter().map(|l| l.origem(&agora)).collect())
}

/// Nome e sites conferidos (os sites, um por linha).
fn conferir_origem(nome: &str, sites: &[String]) -> Resultado<(String, String)> {
    let mut problemas = Vec::new();
    let sites = conferir_sites(sites, &mut problemas).join("\n");
    let nome = texto::espacos_simples(nome);
    if nome.is_empty() {
        problemas.push(Problema::novo("nome", "geral.obrigatorio"));
    } else if nome.chars().count() > limite::ORIGEM {
        problemas.push(Problema::novo("nome", "geral.muito_longo"));
    }
    if problemas.is_empty() {
        Ok((nome, sites))
    } else {
        Err(Erro::Campos(problemas))
    }
}

async fn registrar_canal(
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
            tipo: tipo::ENTRADA_CANAL,
            pessoa_id: None,
            alvo: "origem_entrada",
            alvo_id: Some(id),
            dados,
        },
    )
    .await?;
    Ok(())
}

/// Cria um canal, DESLIGADO. No webhook, devolve o segredo esta vez so'.
pub async fn criar_origem(
    b: &Banco,
    n: &NovaOrigem,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<OrigemCriada> {
    let em = tempo::texto(agora);
    let (nome, sites) = conferir_origem(&n.nome, &n.sites)?;
    let mut chave = [0u8; 16];
    acaso::encher(&mut chave)?;
    let segredo = match n.tipo {
        TipoOrigem::Webhook => segredo_novo()?,
        TipoOrigem::Formulario => String::new(),
    };
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let id = sqlx::query(
        "INSERT INTO origem_entrada (tipo, nome, chave, ativo, segredo, pede_marketing, sites, criado_em,
                                     atualizado_em)
         VALUES (?, ?, ?, 0, ?, ?, ?, ?, ?)",
    )
    .bind(n.tipo.codigo())
    .bind(&nome)
    .bind(acaso::hex(&chave))
    .bind(&segredo)
    .bind(i64::from(n.pede_marketing))
    .bind(&sites)
    .bind(&em)
    .bind(&em)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    registrar_canal(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "criado", "nome": nome, "tipo": n.tipo.codigo() }),
    )
    .await?;
    let origem = origem_viva(&mut tx, id, &em).await?;
    tx.commit().await?;
    Ok(OrigemCriada { origem, segredo })
}

/// Muda nome, ligado, sites e se pede o consentimento de marketing (o texto e' o da finalidade Marketing).
pub async fn alterar_origem(
    b: &Banco,
    id: i64,
    a: &AlteraOrigem,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<Gravado> {
    let em = tempo::texto(agora);
    let (nome, sites) = conferir_origem(&a.nome, &a.sites)?;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = origem_viva(&mut tx, id, &em).await?;
    if atual.rev != a.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let mut campos = Vec::new();
    if atual.nome != nome {
        campos.push("nome");
    }
    if atual.ativo != a.ativo {
        campos.push("ativo");
    }
    if atual.pede_marketing != a.pede_marketing {
        campos.push("pede_marketing");
    }
    if atual.sites.join("\n") != sites {
        campos.push("sites");
    }
    if campos.is_empty() {
        return Ok(Gravado { id, rev: atual.rev });
    }
    uma_linha(
        sqlx::query(
            "UPDATE origem_entrada SET nome = ?, ativo = ?, pede_marketing = ?, sites = ?,
                    rev = rev + 1, atualizado_em = ?
             WHERE id = ? AND rev = ?",
        )
        .bind(&nome)
        .bind(i64::from(a.ativo))
        .bind(i64::from(a.pede_marketing))
        .bind(&sites)
        .bind(&em)
        .bind(id)
        .bind(a.rev)
        .execute(&mut *tx)
        .await?,
    )?;
    registrar_canal(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "alterado", "nome": nome, "campos": campos, "ativo": a.ativo }),
    )
    .await?;
    tx.commit().await?;
    Ok(Gravado {
        id,
        rev: atual.rev + 1,
    })
}

/// Gira o segredo do webhook: o novo vale ja', o anterior ainda vale por [`SEGREDO_ANTERIOR_VALE`].
pub async fn girar_segredo(
    b: &Banco,
    id: i64,
    rev: i64,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<SegredoGirado> {
    let em = tempo::texto(agora);
    let ate = tempo::texto(agora + SEGREDO_ANTERIOR_VALE);
    let novo = segredo_novo()?;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = origem_viva(&mut tx, id, &em).await?;
    if atual.rev != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    if atual.tipo != TipoOrigem::Webhook {
        return Err(Erro::Conflito("entrada.sem_segredo"));
    }
    uma_linha(
        sqlx::query(
            "UPDATE origem_entrada SET segredo_anterior = segredo, segredo_anterior_ate = ?, segredo = ?,
                    rev = rev + 1, atualizado_em = ?
             WHERE id = ? AND rev = ?",
        )
        .bind(&ate)
        .bind(&novo)
        .bind(&em)
        .bind(id)
        .bind(rev)
        .execute(&mut *tx)
        .await?,
    )?;
    registrar_canal(
        &mut tx,
        autor,
        &em,
        id,
        json!({ "acao": "segredo", "nome": atual.nome }),
    )
    .await?;
    tx.commit().await?;
    Ok(SegredoGirado {
        segredo: novo,
        anterior_ate: ate,
        rev: rev + 1,
    })
}

/// O botao Testar: passa um envio de exemplo pelo mesmo caminho de um de verdade (assinatura do webhook com o segredo
/// gravado; carimbo do formulario), sem gravar nada, e diz se agora entraria.
pub async fn testar(b: &Banco, id: i64, agora: OffsetDateTime) -> Resultado<TesteCanal> {
    let em = tempo::texto(agora);
    let linha = sqlx::query(
        "SELECT tipo, chave, ativo, segredo, segredo_anterior, segredo_anterior_ate FROM origem_entrada
         WHERE id = ? AND excluido_em IS NULL",
    )
    .bind(id)
    .fetch_optional(b.pool())
    .await?
    .ok_or(Erro::NaoEncontrado)?;
    let tipo: String = linha.get(0);
    let chave: String = linha.get(1);
    let ativo: i64 = linha.get(2);
    let resultado = |ok: bool, codigo: &str| TesteCanal {
        ok,
        codigo: codigo.into(),
    };
    match TipoOrigem::do_codigo(&tipo).unwrap_or_default() {
        TipoOrigem::Webhook => {
            let atual: String = linha.get(3);
            let anterior: String = linha.get(4);
            let ate: Option<String> = linha.get(5);
            let mut segredos = vec![atual.as_str()];
            if !anterior.is_empty() && ate.is_some_and(|a| a > em) {
                segredos.push(anterior.as_str());
            }
            let corpo = br#"{"nome":"Teste do canal","email":"teste@exemplo.com.br"}"#;
            let horario = agora.unix_timestamp();
            let Some(assinatura) = assinar(&atual, "teste", horario, corpo) else {
                return Ok(resultado(false, "entrada.assinatura_invalida"));
            };
            if let Err(c) = conferir_assinatura(
                &segredos,
                "teste",
                &horario.to_string(),
                corpo,
                &assinatura,
                agora,
            ) {
                return Ok(resultado(false, c));
            }
        }
        TipoOrigem::Formulario => {
            let c = carimbo(b, &chave, agora - Duration::seconds(10)).await?;
            if !conferir_carimbo(b, &chave, &c, agora).await? {
                return Ok(resultado(false, "entrada.carimbo_invalido"));
            }
        }
    }
    Ok(if ativo == 1 {
        resultado(true, "entrada.teste_ok")
    } else {
        resultado(false, "entrada.canal_desligado")
    })
}

// ------------------------------------------------------------------ a fila

#[derive(sqlx::FromRow)]
struct Linha {
    id: i64,
    origem_id: i64,
    origem_nome: String,
    recebida_em: String,
    nome: String,
    documento: String,
    telefone: String,
    telefone_chave: String,
    email: String,
    email_chave: String,
    empresa: String,
    mensagem: String,
    utm_source: String,
    utm_medium: String,
    utm_campaign: String,
    utm_term: String,
    utm_content: String,
    pagina: String,
    referencia: String,
    marketing: i64,
    termo_id: Option<i64>,
    versao_termo: i64,
    origem_tipo: String,
    avisos: String,
    estado: String,
    pessoa_id: Option<i64>,
    pessoa_nome: String,
    negocio_id: Option<i64>,
    motivo: Option<String>,
    motivo_texto: String,
    decidida_em: Option<String>,
    decidida_por: String,
    rev: i64,
}

const SELECAO: &str = "SELECT e.id, e.origem_id, o.nome AS origem_nome, e.recebida_em, e.nome, e.documento,
        e.telefone, e.telefone_chave, e.email, e.email_chave, e.empresa, e.mensagem, e.utm_source, e.utm_medium,
        e.utm_campaign, e.utm_term, e.utm_content, e.pagina, e.referencia, e.marketing, e.termo_id,
        COALESCE(t.versao, 0) AS versao_termo, o.tipo AS origem_tipo, e.avisos,
        e.estado, e.pessoa_id, COALESCE(p.nome, '') AS pessoa_nome, e.negocio_id, e.motivo, e.motivo_texto,
        e.decidida_em, COALESCE(u.nome, '') AS decidida_por, e.rev
    FROM entrada e
    JOIN origem_entrada o ON o.id = e.origem_id
    LEFT JOIN pessoa p ON p.id = e.pessoa_id
    LEFT JOIN usuario u ON u.id = e.decidida_por
    LEFT JOIN termo t ON t.id = e.termo_id";

impl Linha {
    fn estado(&self) -> EstadoEntrada {
        EstadoEntrada::do_codigo(&self.estado).unwrap_or_default()
    }

    /// As chaves de contato, para procurar parecidas.
    fn chaves(&self) -> Vec<(String, TipoContato)> {
        let mut v = Vec::new();
        if !self.telefone_chave.is_empty() {
            v.push((self.telefone_chave.clone(), TipoContato::Telefone));
        }
        if !self.email_chave.is_empty() {
            v.push((self.email_chave.clone(), TipoContato::Email));
        }
        v
    }

    fn entrada(self, parecidas: Vec<Parecida>, repetidas: i64) -> Entrada {
        let estado = self.estado();
        Entrada {
            id: self.id,
            origem_id: self.origem_id,
            origem_nome: self.origem_nome,
            recebida_em: self.recebida_em,
            nome: self.nome,
            documento: self.documento,
            telefone: self.telefone,
            email: self.email,
            empresa: self.empresa,
            mensagem: self.mensagem,
            campanha: Campanha {
                source: self.utm_source,
                medium: self.utm_medium,
                campaign: self.utm_campaign,
                term: self.utm_term,
                content: self.utm_content,
            },
            pagina: self.pagina,
            referencia: self.referencia,
            marketing: self.marketing == 1,
            versao_termo: self.versao_termo,
            avisos: serde_json::from_str(&self.avisos).unwrap_or_default(),
            estado,
            pessoa_id: self.pessoa_id,
            pessoa_nome: self.pessoa_nome,
            negocio_id: self.negocio_id,
            motivo: self.motivo.as_deref().and_then(MotivoDescarte::do_codigo),
            motivo_texto: self.motivo_texto,
            decidida_em: self.decidida_em,
            decidida_por: self.decidida_por,
            parecidas,
            repetidas,
            rev: self.rev,
        }
    }
}

/// Outras entradas novas com o mesmo telefone ou e-mail. Sao duas buscas, e nao um OU, porque so' assim cada uma usa o seu
/// indice.
async fn repetidas(c: &mut SqliteConnection, l: &Linha) -> Resultado<i64> {
    if l.telefone_chave.is_empty() && l.email_chave.is_empty() {
        return Ok(0);
    }
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM (
             SELECT id FROM entrada WHERE estado = 'nova' AND telefone_chave = ?2 AND telefone_chave <> ''
             UNION
             SELECT id FROM entrada WHERE estado = 'nova' AND email_chave = ?3 AND email_chave <> ''
         ) WHERE id <> ?1",
    )
    .bind(l.id)
    .bind(&l.telefone_chave)
    .bind(&l.email_chave)
    .fetch_one(c)
    .await?)
}

/// A entrada pronta para a tela: nas novas, com as fichas parecidas e as repetidas de agora.
async fn completa(c: &mut SqliteConnection, l: Linha) -> Resultado<Entrada> {
    if l.estado() != EstadoEntrada::Nova {
        return Ok(l.entrada(Vec::new(), 0));
    }
    let mut parecidas = pessoa::parecidas_em(&mut *c, &l.documento, &l.chaves(), None).await?;
    // nome parecido entra so' como sugestao, depois das de documento e contato (nao barra o aceite)
    for n in pessoa::nomes_parecidos_em(&mut *c, &l.nome, None).await? {
        if !parecidas.iter().any(|p| p.id == n.id) {
            parecidas.push(n);
        }
    }
    let n = repetidas(&mut *c, &l).await?;
    Ok(l.entrada(parecidas, n))
}

async fn linha(c: &mut SqliteConnection, id: i64) -> Resultado<Linha> {
    let sql = format!("{SELECAO} WHERE e.id = ?");
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(Erro::NaoEncontrado)
}

/// A entrada.
pub async fn por_id(b: &Banco, id: i64) -> Resultado<Entrada> {
    let mut c = b.pool().acquire().await?;
    let l = linha(&mut c, id).await?;
    completa(&mut c, l).await
}

/// A fila: as do estado pedido (as novas, sem filtro), da mais recente para a mais antiga.
pub async fn listar(b: &Banco, busca: &BuscaEntradas) -> Resultado<Pagina<Entrada>> {
    let limite = match busca.limite {
        l if l <= 0 => 30,
        l => l.min(100),
    };
    let estado = busca.estado.unwrap_or_default();
    let sql = format!("{SELECAO} WHERE e.estado = ? AND e.id < ? ORDER BY e.id DESC LIMIT ?");
    let mut c = b.pool().acquire().await?;
    let mut linhas: Vec<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(estado.codigo())
        .bind(busca.antes_de.unwrap_or(i64::MAX))
        .bind(limite + 1)
        .fetch_all(&mut *c)
        .await?;
    let proxima = if linhas.len() as i64 > limite {
        linhas.truncate(limite as usize);
        linhas.last().map(|l| l.id)
    } else {
        None
    };
    let mut itens = Vec::with_capacity(linhas.len());
    for l in linhas {
        itens.push(completa(&mut c, l).await?);
    }
    Ok(Pagina { itens, proxima })
}

/// Quantas esperam decisao.
pub async fn contagem(b: &Banco) -> Resultado<ContagemEntradas> {
    let novas = sqlx::query_scalar("SELECT count(*) FROM entrada WHERE estado = 'nova'")
        .fetch_one(b.pool())
        .await?;
    Ok(ContagemEntradas { novas })
}

// ------------------------------------------------------------------ decidir

/// O UPDATE confere estado e revisao de novo: se outra decisao passou no meio, nada mudou e e' conflito.
fn uma_linha(r: SqliteQueryResult) -> Resultado<()> {
    if r.rows_affected() == 1 {
        Ok(())
    } else {
        Err(Erro::Conflito("geral.conflito"))
    }
}

/// A entrada no estado `esperado` e na revisao que a tela carregou.
async fn para_decidir(
    c: &mut SqliteConnection,
    id: i64,
    rev: i64,
    esperado: EstadoEntrada,
) -> Resultado<Linha> {
    let l = linha(c, id).await?;
    if l.estado() != esperado {
        let codigo = match esperado {
            EstadoEntrada::Descartada => "entrada.nao_descartada",
            _ => "entrada.ja_decidida",
        };
        return Err(Erro::Conflito(codigo));
    }
    if l.rev != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    Ok(l)
}

/// O que vai para o evento da ficha: de onde veio, a mensagem e a campanha; nada do contato (ja' esta na ficha).
fn dados_do_evento(l: &Linha) -> Value {
    let mut d = json!({ "entrada_id": l.id, "origem": l.origem_nome });
    let mut por = |chave: &str, v: &str| {
        if !v.is_empty() {
            d[chave] = Value::from(v);
        }
    };
    por("mensagem", &l.mensagem);
    por("empresa", &l.empresa);
    por("utm_source", &l.utm_source);
    por("utm_medium", &l.utm_medium);
    por("utm_campaign", &l.utm_campaign);
    por("utm_term", &l.utm_term);
    por("utm_content", &l.utm_content);
    por("pagina", &l.pagina);
    por("referencia", &l.referencia);
    if l.marketing == 1 {
        d["marketing"] = Value::from(true);
        d["versao_termo"] = Value::from(l.versao_termo);
    }
    d
}

/// O consentimento de marketing que veio no envio vai para a ficha que recebeu a entrada, com o texto que a pessoa
/// viu e o envio de onde veio.
async fn consentimento_do_envio(
    c: &mut SqliteConnection,
    l: &Linha,
    pessoa_id: i64,
    autor: &Autor,
    em: &str,
) -> Resultado<()> {
    let (1, Some(termo)) = (l.marketing, l.termo_id) else {
        return Ok(());
    };
    let canal = match TipoOrigem::do_codigo(&l.origem_tipo) {
        Some(TipoOrigem::Webhook) => Canal::Integracao,
        _ => Canal::Formulario,
    };
    consentimento::conceder_pela_entrada(c, pessoa_id, termo, canal, l.id, autor, em).await
}

async fn abrir_negocio(
    c: &mut SqliteConnection,
    l: &Linha,
    pessoa_id: i64,
    autor: &Autor,
) -> Resultado<i64> {
    let n = NovoNegocio {
        pessoa_id,
        etapa_id: None,
        titulo: format!("{} - {}", l.nome, l.origem_nome)
            .chars()
            .take(200)
            .collect(),
        valor_centavos: 0,
        previsao: String::new(),
        responsavel_id: autor.usuario_id,
        campos: Default::default(),
        chave_pedido: String::new(),
    };
    // quem preencheu o formulario de fora nao ve campo interno: o negocio nasce pendente
    Ok(negocio::criar_em(c, &n, Obrigatorio::Pendente, autor)
        .await?
        .id)
}

async fn marcar(
    c: &mut SqliteConnection,
    l: &Linha,
    estado: EstadoEntrada,
    pessoa_id: Option<i64>,
    negocio_id: Option<i64>,
    autor: &Autor,
    em: &str,
) -> Resultado<()> {
    uma_linha(
        sqlx::query(
            "UPDATE entrada SET estado = ?, pessoa_id = ?, negocio_id = ?, decidida_em = ?, decidida_por = ?,
                    rev = rev + 1
             WHERE id = ? AND rev = ? AND estado = 'nova'",
        )
        .bind(estado.codigo())
        .bind(pessoa_id)
        .bind(negocio_id)
        .bind(em)
        .bind(autor.usuario_id)
        .bind(l.id)
        .bind(l.rev)
        .execute(c)
        .await?,
    )
}

/// A ficha com o que o envio trouxe.
fn ficha_nova(b: &Banco, l: &Linha, estagio: Estagio, autor: &Autor) -> PessoaEntrada {
    let pais = b.pais();
    let mut contatos = Vec::new();
    if !l.telefone_chave.is_empty() {
        let tipo = if pais.celular(&l.telefone_chave) {
            TipoContato::Whatsapp
        } else {
            TipoContato::Telefone
        };
        contatos.push(Contato {
            id: None,
            tipo,
            valor: l.telefone.clone(),
            rotulo: String::new(),
            principal: true,
        });
    }
    if !l.email_chave.is_empty() {
        contatos.push(Contato {
            id: None,
            tipo: TipoContato::Email,
            valor: l.email.clone(),
            rotulo: String::new(),
            principal: true,
        });
    }
    let tipo_pessoa = if l.documento.len() == 14 {
        TipoPessoa::Juridica
    } else {
        TipoPessoa::Fisica
    };
    let observacao = if l.empresa.is_empty() {
        String::new()
    } else {
        format!("Empresa informada: {}", l.empresa)
    };
    PessoaEntrada {
        tipo: tipo_pessoa,
        nome: l.nome.clone(),
        documento: l.documento.clone(),
        estagio,
        origem: l.origem_nome.chars().take(100).collect(),
        responsavel_id: autor.usuario_id,
        observacao,
        contatos,
        ignorar_parecidas: true,
        ..PessoaEntrada::default()
    }
}

/// A ficha de quem so' mandou o envio, para atender um pedido dele (ver [`crate::titular::ficha_do_envio`]). O envio que ja'
/// tem ficha se atende por ela.
pub(crate) async fn ficha_para_o_titular(
    c: &mut SqliteConnection,
    b: &Banco,
    id: i64,
    ignorar_parecidas: bool,
    autor: &Autor,
) -> Resultado<i64> {
    let sql = format!("{SELECAO} WHERE e.id = ?");
    let l: Linha = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(Erro::NaoEncontrado)?;
    let anonimizada: bool =
        sqlx::query_scalar("SELECT anonimizada_em IS NOT NULL FROM entrada WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    if anonimizada {
        return Err(Erro::Conflito("entrada.anonimizada"));
    }
    if let Some(ficha) = l.pessoa_id {
        return Ok(ficha);
    }
    if !ignorar_parecidas {
        let p = pessoa::parecidas_em(&mut *c, &l.documento, &l.chaves(), None).await?;
        if !p.is_empty() {
            return Err(Erro::Duplicidade(p));
        }
    }
    let nova = ficha_nova(b, &l, Estagio::Inativo, autor);
    Ok(
        pessoa::salvar_em(c, b, None, nova, Obrigatorio::Pendente, autor)
            .await?
            .id,
    )
}

/// Aceita a entrada como ficha nova (e abre o negocio, se pedido), tudo numa transacao. Ficha parecida (mesmo
/// documento, telefone ou e-mail) devolve [`Erro::Duplicidade`], salvo `ignorar_parecidas`; documento ja' cadastrado
/// nunca cria outra ficha.
pub async fn aceitar(b: &Banco, id: i64, a: &Aceitar, autor: &Autor) -> Resultado<Decidida> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let l = para_decidir(&mut tx, id, a.rev, EstadoEntrada::Nova).await?;
    if !a.ignorar_parecidas {
        let p = pessoa::parecidas_em(&mut tx, &l.documento, &l.chaves(), None).await?;
        if !p.is_empty() {
            return Err(Erro::Duplicidade(p));
        }
    }
    let nova = ficha_nova(b, &l, Estagio::Interessado, autor);
    // quem preencheu o formulario de fora nao ve campo interno: a ficha nasce com o obrigatorio pendente
    let pessoa_id = pessoa::salvar_em(&mut tx, b, None, nova, Obrigatorio::Pendente, autor)
        .await?
        .id;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::ENTRADA_ACEITA,
            pessoa_id: Some(pessoa_id),
            alvo: "entrada",
            alvo_id: Some(l.id),
            dados: dados_do_evento(&l),
        },
    )
    .await?;
    consentimento_do_envio(&mut tx, &l, pessoa_id, autor, &em).await?;
    let negocio_id = if a.abrir_negocio {
        Some(abrir_negocio(&mut tx, &l, pessoa_id, autor).await?)
    } else {
        None
    };
    marcar(
        &mut tx,
        &l,
        EstadoEntrada::Aceita,
        Some(pessoa_id),
        negocio_id,
        autor,
        &em,
    )
    .await?;
    tx.commit().await?;
    Ok(Decidida {
        id,
        rev: l.rev + 1,
        pessoa_id: Some(pessoa_id),
        negocio_id,
    })
}

/// Junta a entrada a uma ficha viva: acrescenta o telefone e o e-mail que a ficha nao tem e o documento, se a ficha
/// nao tiver um. Documento diferente do da ficha e' outra pessoa: recusa.
pub async fn juntar(b: &Banco, id: i64, j: &Juntar, autor: &Autor) -> Resultado<Decidida> {
    let em = tempo::agora_texto();
    let pais = b.pais();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let l = para_decidir(&mut tx, id, j.rev, EstadoEntrada::Nova).await?;
    let ficha = sqlx::query(
        "SELECT tipo, documento, exemplo FROM pessoa WHERE id = ? AND excluido_em IS NULL",
    )
    .bind(j.pessoa_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Erro::campo("pessoa_id", "entrada.pessoa_invalida"))?;
    let tipo_ficha: String = ficha.get(0);
    let doc_ficha: String = ficha.get(1);
    // o contato de quem mandou e' real: numa ficha de exemplo, sairia junto ao remover os exemplos
    if ficha.get::<i64, _>(2) == 1 {
        return Err(Erro::Conflito("entrada.ficha_exemplo"));
    }
    let mut campos: Vec<&str> = Vec::new();

    if !l.documento.is_empty() && l.documento != doc_ficha {
        let tipo = TipoPessoa::do_codigo(&tipo_ficha).unwrap_or_default();
        let serve = pais.documento_normalizado(tipo, &l.documento).is_ok();
        if !doc_ficha.is_empty() || !serve {
            return Err(Erro::Conflito("entrada.documento_divergente"));
        }
        let outra: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM pessoa WHERE documento = ? AND documento <> '' AND id <> ? AND excluido_em IS NULL",
        )
        .bind(&l.documento)
        .bind(j.pessoa_id)
        .fetch_optional(&mut *tx)
        .await?;
        if outra.is_some() {
            return Err(Erro::Conflito("pessoa.documento_duplicado"));
        }
        sqlx::query("UPDATE pessoa SET documento = ? WHERE id = ?")
            .bind(&l.documento)
            .bind(j.pessoa_id)
            .execute(&mut *tx)
            .await?;
        campos.push("documento");
    }

    let tem: BTreeSet<String> =
        sqlx::query_scalar("SELECT chave FROM pessoa_contato WHERE pessoa_id = ? AND chave <> ''")
            .bind(j.pessoa_id)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();
    let mut novos: Vec<(TipoContato, &str, &str)> = Vec::new();
    if !l.telefone_chave.is_empty() && !tem.contains(&l.telefone_chave) {
        let t = if pais.celular(&l.telefone_chave) {
            TipoContato::Whatsapp
        } else {
            TipoContato::Telefone
        };
        novos.push((t, &l.telefone, &l.telefone_chave));
    }
    if !l.email_chave.is_empty() && !tem.contains(&l.email_chave) {
        novos.push((TipoContato::Email, &l.email, &l.email_chave));
    }
    for (t, valor, chave) in &novos {
        // o primeiro do tipo vira o principal; os outros ficam como estao
        let sql = format!(
            "INSERT INTO pessoa_contato (id, pessoa_id, tipo, valor, chave, rotulo, principal)
             VALUES ({}, ?1, ?2, ?3, ?4, '',
                     NOT EXISTS (SELECT 1 FROM pessoa_contato WHERE pessoa_id = ?1 AND tipo = ?2))",
            pessoa::ID_DO_CONTATO
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(j.pessoa_id)
            .bind(t.codigo())
            .bind(*valor)
            .bind(*chave)
            .execute(&mut *tx)
            .await?;
    }
    if !novos.is_empty() {
        campos.push("contatos");
    }
    if !campos.is_empty() {
        sqlx::query("UPDATE pessoa SET rev = rev + 1, atualizado_em = ? WHERE id = ?")
            .bind(&em)
            .bind(j.pessoa_id)
            .execute(&mut *tx)
            .await?;
        evento::registrar(
            &mut tx,
            autor,
            &em,
            Novo::de_pessoa(
                tipo::PESSOA_ALTERADA,
                j.pessoa_id,
                json!({ "campos": campos }),
            ),
        )
        .await?;
    }
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::ENTRADA_JUNTADA,
            pessoa_id: Some(j.pessoa_id),
            alvo: "entrada",
            alvo_id: Some(l.id),
            dados: dados_do_evento(&l),
        },
    )
    .await?;
    consentimento_do_envio(&mut tx, &l, j.pessoa_id, autor, &em).await?;
    let negocio_id = if j.abrir_negocio {
        Some(abrir_negocio(&mut tx, &l, j.pessoa_id, autor).await?)
    } else {
        None
    };
    marcar(
        &mut tx,
        &l,
        EstadoEntrada::Juntada,
        Some(j.pessoa_id),
        negocio_id,
        autor,
        &em,
    )
    .await?;
    tx.commit().await?;
    Ok(Decidida {
        id,
        rev: l.rev + 1,
        pessoa_id: Some(j.pessoa_id),
        negocio_id,
    })
}

fn conferir_motivo(motivo: MotivoDescarte, texto_motivo: &str) -> Resultado<String> {
    let t = texto::espacos_simples(texto_motivo);
    if motivo == MotivoDescarte::Outro && t.is_empty() {
        return Err(Erro::campo("texto", "entrada.motivo_texto"));
    }
    if t.chars().count() > limite::MOTIVO {
        return Err(Erro::campo("texto", "geral.muito_longo"));
    }
    Ok(t)
}

async fn descartar_uma(
    c: &mut SqliteConnection,
    l: &Linha,
    motivo: MotivoDescarte,
    texto_motivo: &str,
    autor: &Autor,
    em: &str,
) -> Resultado<()> {
    uma_linha(
        sqlx::query(
            "UPDATE entrada SET estado = 'descartada', motivo = ?, motivo_texto = ?, decidida_em = ?,
                    decidida_por = ?, rev = rev + 1
             WHERE id = ? AND rev = ? AND estado = 'nova'",
        )
        .bind(motivo.codigo())
        .bind(texto_motivo)
        .bind(em)
        .bind(autor.usuario_id)
        .bind(l.id)
        .bind(l.rev)
        .execute(&mut *c)
        .await?,
    )?;
    evento::registrar(
        c,
        autor,
        em,
        Novo {
            tipo: tipo::ENTRADA_DESCARTADA,
            pessoa_id: None,
            alvo: "entrada",
            alvo_id: Some(l.id),
            dados: json!({ "origem": l.origem_nome, "motivo": motivo.codigo(), "texto": texto_motivo }),
        },
    )
    .await?;
    Ok(())
}

/// Descarta com motivo ("outro" pede texto). A entrada fica, e pode ser reaberta.
pub async fn descartar(b: &Banco, id: i64, d: &Descartar, autor: &Autor) -> Resultado<Decidida> {
    let t = conferir_motivo(d.motivo, &d.texto)?;
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let l = para_decidir(&mut tx, id, d.rev, EstadoEntrada::Nova).await?;
    descartar_uma(&mut tx, &l, d.motivo, &t, autor, &em).await?;
    tx.commit().await?;
    Ok(Decidida {
        id,
        rev: l.rev + 1,
        pessoa_id: None,
        negocio_id: None,
    })
}

/// Descarta varias com o mesmo motivo: todas ou nenhuma (uma ja' decidida ou mudada no meio = nada muda).
pub async fn descartar_lote(
    b: &Banco,
    d: &DescartarLote,
    autor: &Autor,
) -> Resultado<Vec<ItemEntrada>> {
    let mut vistos = BTreeSet::new();
    let repetido = d.itens.iter().any(|i| !vistos.insert(i.id));
    if d.itens.is_empty() || d.itens.len() > LOTE_MAX || repetido {
        return Err(Erro::campo("itens", "entrada.lote_invalido"));
    }
    let t = conferir_motivo(d.motivo, &d.texto)?;
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let mut feitos = Vec::with_capacity(d.itens.len());
    for i in &d.itens {
        let l = para_decidir(&mut tx, i.id, i.rev, EstadoEntrada::Nova).await?;
        descartar_uma(&mut tx, &l, d.motivo, &t, autor, &em).await?;
        feitos.push(ItemEntrada {
            id: l.id,
            rev: l.rev + 1,
        });
    }
    tx.commit().await?;
    Ok(feitos)
}

/// Reabre uma descartada: volta para a fila, sem motivo.
pub async fn reabrir(b: &Banco, id: i64, rev: i64, autor: &Autor) -> Resultado<Decidida> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let l = para_decidir(&mut tx, id, rev, EstadoEntrada::Descartada).await?;
    let anonimizada: Option<String> =
        sqlx::query_scalar("SELECT anonimizada_em FROM entrada WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if anonimizada.is_some() {
        return Err(Erro::Conflito("entrada.anonimizada"));
    }
    uma_linha(
        sqlx::query(
            "UPDATE entrada SET estado = 'nova', motivo = NULL, motivo_texto = '', decidida_em = NULL,
                    decidida_por = NULL, rev = rev + 1
             WHERE id = ? AND rev = ? AND estado = 'descartada'",
        )
        .bind(id)
        .bind(rev)
        .execute(&mut *tx)
        .await?,
    )?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::ENTRADA_REABERTA,
            pessoa_id: None,
            alvo: "entrada",
            alvo_id: Some(id),
            dados: json!({ "origem": l.origem_nome, "motivo": l.motivo }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Decidida {
        id,
        rev: rev + 1,
        pessoa_id: None,
        negocio_id: None,
    })
}
