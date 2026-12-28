// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Livro de incidentes de seguranca (LGPD art. 48; regulamento de comunicacao de incidente da ANPD, Res. CD/ANPD
//! 15/2024).
//!
//! Regras:
//! * TODO incidente e' registrado, comunicado ou nao (art. 10), e o registro fica no minimo 5 anos contados do dia do
//!   REGISTRO (29/02 cai em 01/03: um dia a mais nao viola nada). O livro e' so' de insercao: cada passo e' uma linha
//!   nova e o retrato de agora sai do mais novo de cada tipo;
//! * o incidente "tem de ser comunicado" quando pode afetar significativamente direitos E, cumulativamente, envolve ao
//!   menos um dos seis criterios do art. 5. O nucleo calcula; quem decide o que marcar e' a organizacao;
//! * os prazos sao em dias uteis (fora sabado, domingo, os feriados nacionais e os locais que a organizacao
//!   cadastra), sem contar o dia de partida: ANPD e titulares em 3 contados do CONHECIMENTO (arts. 6 e 9), o
//!   complemento em 20 contados da COMUNICACAO a ANPD (art. 6 par. 3), a declaracao de que os titulares foram avisados
//!   em 3 contados do fim do prazo dos titulares (art. 9 par. 4). Pequeno porte conta em dobro os prazos de comunicar e
//!   de complementar (art. 6 par. 8, art. 9 par. 6), pelo que a organizacao declarava no dia do registro;
//! * comunicado depois do prazo pede o motivo da demora (art. 6 par. 2 V, art. 9 IV). "Nao comunicar" pede o motivo
//!   (art. 10 par. 1 VIII) e e' recusado quando a avaliacao vigente diz que tem de comunicar;
//! * encerrar so' sem pendencia. Depois de encerrado, so' cabe complemento a ANPD (ela pode pedir a qualquer tempo,
//!   art. 8);
//! * o livro tambem vai, cifrado com uma chave derivada da do banco, para o arquivo `<banco>.incidentes` ao lado: o
//!   banco restaurado de um backup de antes recebe de volta, ao abrir, o que foi registrado depois dele. A
//!   restauracao nao apaga o registro de 5 anos.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_tipos::incidente::{
    Avaliacao, Categoria, Complemento, ComunicadoAnpd, ComunicadoTitulares, ConfigIncidente,
    Declaracao, EstadoIncidente, FormularioAnpd, Incidente, Incidentes, ItemFormulario, Natureza,
    NovoIncidente, NovoPasso, Passo, PassoGravado, Pendencia, Prazos, ResumoIncidente,
    SemComunicacao,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::SqliteConnection;
use time::{Date, Month, OffsetDateTime, Weekday};

use crate::banco::Banco;
use crate::configuracao;
use crate::erro::{Erro, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::mensagens::{texto as msg, Codigo, Idioma};
use crate::{acaso, arquivo_ao_lado, tempo};

/// Tipos de evento.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Incidente registrado (trilha); `dados.incidente_id`.
    pub const REGISTRADO: Codigo = "incidente.registrado";
    /// Passo acrescentado ao incidente (trilha); `dados`: `incidente_id`, `tipo`.
    pub const PASSO: Codigo = "incidente.passo";
    /// Os dados do controlador ou o calendario mudaram (trilha).
    pub const CONFIGURADO: Codigo = "incidente.configurado";
    /// O banco aberto recebeu do arquivo ao lado o que um backup restaurado nao tinha; `dados`: `incidentes`,
    /// `passos`.
    pub const DEVOLVIDO: Codigo = "incidente.devolvido";
    /// O arquivo ao lado tem linhas que nao se leem com a chave deste banco; `dados.linhas`.
    pub const ILEGIVEL: Codigo = "incidente.arquivo_ilegivel";
}

/// Chave da configuracao.
const CHAVE_CONFIG: &str = "controlador";

/// O que esta gravado no livro nao se le.
const ILEGIVEL: Codigo = "incidente.ilegivel";

/// O registro do livro que nao se le e' erro, nunca some calado: ele e' de 5 anos.
fn ilegivel(incidente: i64, o_que: &str) -> Erro {
    tracing::error!(
        incidente,
        o_que,
        "registro do livro de incidentes nao se le"
    );
    Erro::Conflito(ILEGIVEL)
}

/// Dias uteis para comunicar a ANPD e os titulares (arts. 6 e 9).
pub const DIAS_COMUNICAR: i64 = 3;
/// Dias uteis para complementar o comunicado (art. 6 par. 3).
pub const DIAS_COMPLEMENTO: i64 = 20;
/// Dias uteis para declarar que os titulares foram avisados (art. 9 par. 4; nao dobra).
pub const DIAS_DECLARACAO: i64 = 3;
/// Anos de guarda do registro, no minimo (art. 10).
pub const ANOS_GUARDA: i32 = 5;

/// Tamanhos maximos, em caracteres.
mod limite {
    pub(super) const TITULO: usize = 120;
    pub(super) const CURTO: usize = 200;
    pub(super) const TEXTO: usize = 4000;
    pub(super) const FERIADOS: usize = 200;
}

// ------------------------------------------------------------------ calendario

/// Feriados nacionais de data fixa: Lei 662/1949 (redacao da Lei 10.607/2002), Lei 6.802/1980 (12/10) e Lei
/// 14.759/2023 (20/11). A Sexta-Feira da Paixao e os feriados de cada cidade sao por lei local (Lei 9.093/1995): a
/// organizacao os cadastra.
const FERIADOS_NACIONAIS: &[(Month, u8)] = &[
    (Month::January, 1),
    (Month::April, 21),
    (Month::May, 1),
    (Month::September, 7),
    (Month::October, 12),
    (Month::November, 2),
    (Month::November, 15),
    (Month::November, 20),
    (Month::December, 25),
];

/// O dia e' feriado nacional.
pub fn feriado_nacional(d: Date) -> bool {
    FERIADOS_NACIONAIS
        .iter()
        .any(|&(m, dia)| d.month() == m && d.day() == dia)
}

/// O dia e' util: nao e' sabado, domingo, feriado nacional nem um dos `locais`.
pub fn dia_util(d: Date, locais: &BTreeSet<Date>) -> bool {
    !matches!(d.weekday(), Weekday::Saturday | Weekday::Sunday)
        && !feriado_nacional(d)
        && !locais.contains(&d)
}

/// O dia que fica `dias` dias uteis depois de `inicio` (o dia de partida nao conta; o ultimo e' sempre util).
pub fn dias_uteis_depois(inicio: Date, dias: i64, locais: &BTreeSet<Date>) -> Date {
    let mut d = inicio;
    let mut faltam = dias.max(0);
    while faltam > 0 {
        match d.next_day() {
            Some(p) => d = p,
            None => return d,
        }
        if dia_util(d, locais) {
            faltam -= 1;
        }
    }
    d
}

/// A mesma data `anos` depois; 29/02 sem par cai em 01/03 (o lado seguro de um prazo minimo de guarda).
pub fn anos_depois(d: Date, anos: i32) -> Date {
    let ano = d.year() + anos;
    d.replace_year(ano)
        .unwrap_or_else(|_| Date::from_calendar_date(ano, Month::March, 1).unwrap_or(d))
}

/// Pela avaliacao, o incidente tem de ser comunicado (art. 5: afeta direitos E ao menos um criterio).
pub fn relevante(a: &Avaliacao) -> bool {
    a.afeta_direitos && !a.criterios.is_empty()
}

// ------------------------------------------------------------------ configuracao

fn datas_locais(c: &ConfigIncidente) -> Resultado<BTreeSet<Date>> {
    c.feriados
        .iter()
        .map(|f| tempo::ler_data(f).ok_or_else(|| configuracao::ilegivel(CHAVE_CONFIG, "feriado")))
        .collect()
}

/// Os dados do controlador e o calendario (vazio se ninguem preencheu).
pub async fn config(b: &Banco) -> Resultado<ConfigIncidente> {
    let mut c = b.pool().acquire().await?;
    let (gravada, rev) =
        configuracao::ler_com_rev::<ConfigIncidente>(b, &mut c, CHAVE_CONFIG).await?;
    Ok(ConfigIncidente {
        rev,
        // CALADO-OK: `None` = ninguem gravou ainda, e a tela mostra o padrao; o ilegivel ja' subiu como erro
        ..gravada.unwrap_or_default()
    })
}

async fn config_em(c: &mut SqliteConnection) -> Resultado<ConfigIncidente> {
    Ok(configuracao::ler(c, CHAVE_CONFIG)
        .await?
        .unwrap_or_default())
}

fn curto(campo: &str, v: &str, limite: usize) -> Resultado<String> {
    let v = v.trim();
    if v.chars().count() > limite {
        return Err(Erro::campo(campo, "incidente.texto_longo"));
    }
    Ok(v.to_string())
}

/// Grava os dados do controlador e o calendario, com o registro na trilha. `rev` velha = outra pessoa salvou no meio
/// (conflito): o pequeno porte e os feriados mudam prazo da lei.
pub async fn salvar_config(
    b: &Banco,
    c: &ConfigIncidente,
    autor: &Autor,
) -> Resultado<ConfigIncidente> {
    let mut feriados = BTreeSet::new();
    for f in c
        .feriados
        .iter()
        .map(|f| f.trim())
        .filter(|f| !f.is_empty())
    {
        let d = tempo::data_digitada(f)
            .ok_or_else(|| Erro::campo("feriados", "incidente.data_invalida"))?;
        feriados.insert(tempo::data_texto(d));
    }
    if feriados.len() > limite::FERIADOS {
        return Err(Erro::campo("feriados", "incidente.feriados_demais"));
    }
    let mut limpo = ConfigIncidente {
        controlador: curto("controlador", &c.controlador, limite::CURTO)?,
        documento: curto("documento", &c.documento, limite::CURTO)?,
        pequeno_porte: c.pequeno_porte,
        encarregado: curto("encarregado", &c.encarregado, limite::CURTO)?,
        contato_encarregado: curto("contato_encarregado", &c.contato_encarregado, limite::CURTO)?,
        feriados: feriados.into_iter().collect(),
        rev: 0,
    };
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    configuracao::conferir_rev::<ConfigIncidente>(b, &mut tx, CHAVE_CONFIG, c.rev, |_| true)
        .await?;
    limpo.rev =
        configuracao::gravar(b, &mut tx, CHAVE_CONFIG, &limpo, &em, autor.usuario_id).await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::CONFIGURADO,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "pequeno_porte": limpo.pequeno_porte, "feriados": limpo.feriados.len() }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(limpo)
}

// ------------------------------------------------------------------ leitura

#[derive(sqlx::FromRow)]
struct LinhaIncidente {
    id: i64,
    titulo: String,
    conhecido_em: String,
    ocorrido_em: Option<String>,
    pequeno_porte: bool,
    guardar_ate: String,
    registrado_em: String,
    registrado_por: String,
}

const SELECAO_INCIDENTE: &str =
    "SELECT i.id, i.titulo, i.conhecido_em, i.ocorrido_em, i.pequeno_porte,
        i.guardar_ate, i.registrado_em, COALESCE(u.nome, '') AS registrado_por
    FROM incidente i LEFT JOIN usuario u ON u.id = i.registrado_por";

#[derive(sqlx::FromRow)]
struct LinhaPasso {
    id: i64,
    incidente_id: i64,
    tipo: String,
    dados: String,
    em: String,
    por: String,
}

const SELECAO_PASSO: &str =
    "SELECT p.id, p.incidente_id, p.tipo, p.dados, p.em, COALESCE(u.nome, '') AS por
    FROM incidente_passo p LEFT JOIN usuario u ON u.id = p.por";

/// O passo gravado de volta ao tipo; `None` se nao se le.
fn passo_de(tipo: &str, dados: &str) -> Option<Passo> {
    let v: Value = serde_json::from_str(dados).unwrap_or(Value::Null);
    serde_json::from_value(json!({ "tipo": tipo, "dados": v }))
        .ok()
        .or_else(|| (tipo == "encerrado").then_some(Passo::Encerrado))
}

/// Os dados do passo, como ficam gravados.
fn dados_do_passo(p: &Passo) -> Resultado<Value> {
    let v = serde_json::to_value(p)?;
    Ok(v.get("dados").cloned().unwrap_or_else(|| json!({})))
}

/// O retrato de agora, a partir dos passos.
struct Retrato {
    avaliacao: Option<Avaliacao>,
    anpd: Option<ComunicadoAnpd>,
    titulares: Option<ComunicadoTitulares>,
    declaracao: Option<Declaracao>,
    complementos: Vec<Complemento>,
    sem_comunicacao: Option<SemComunicacao>,
    encerrado_em: Option<String>,
}

fn retrato(passos: &[PassoGravado]) -> Retrato {
    let mut r = Retrato {
        avaliacao: None,
        anpd: None,
        titulares: None,
        declaracao: None,
        complementos: Vec::new(),
        sem_comunicacao: None,
        encerrado_em: None,
    };
    for p in passos {
        match &p.passo {
            Passo::Avaliacao(a) => r.avaliacao = Some(a.clone()),
            Passo::ComunicadoAnpd(c) => r.anpd = Some(c.clone()),
            Passo::ComunicadoTitulares(c) => r.titulares = Some(c.clone()),
            Passo::DeclaracaoTitulares(d) => r.declaracao = Some(d.clone()),
            Passo::ComplementoAnpd(c) => r.complementos.push(c.clone()),
            Passo::SemComunicacao(s) => r.sem_comunicacao = Some(s.clone()),
            Passo::Encerrado => r.encerrado_em = Some(p.em.clone()),
        }
    }
    r
}

fn prazos(l: &LinhaIncidente, r: &Retrato, locais: &BTreeSet<Date>) -> Resultado<Prazos> {
    let vezes = if l.pequeno_porte { 2 } else { 1 };
    let conhecido =
        tempo::ler_data(&l.conhecido_em).ok_or_else(|| ilegivel(l.id, "conhecido_em"))?;
    let comunicar = dias_uteis_depois(conhecido, DIAS_COMUNICAR * vezes, locais);
    Ok(Prazos {
        dias_uteis: DIAS_COMUNICAR * vezes,
        anpd: tempo::data_texto(comunicar),
        titulares: tempo::data_texto(comunicar),
        declaracao: tempo::data_texto(dias_uteis_depois(comunicar, DIAS_DECLARACAO, locais)),
        complemento: r
            .anpd
            .as_ref()
            .map(|c| tempo::ler_data(&c.em).ok_or_else(|| ilegivel(l.id, "comunicado_anpd")))
            .transpose()?
            .map(|em| tempo::data_texto(dias_uteis_depois(em, DIAS_COMPLEMENTO * vezes, locais))),
    })
}

fn pendencias(r: &Retrato) -> Vec<Pendencia> {
    if r.encerrado_em.is_some() {
        return Vec::new();
    }
    let mut v = Vec::new();
    match r.avaliacao.as_ref().map(relevante) {
        None => v.push(Pendencia::Avaliar),
        Some(true) => {
            if r.anpd.is_none() {
                v.push(Pendencia::ComunicarAnpd);
            }
            if r.titulares.is_none() {
                v.push(Pendencia::ComunicarTitulares);
            } else if r.declaracao.is_none() {
                v.push(Pendencia::Declarar);
            }
        }
        Some(false) => {
            if r.anpd.is_none() && r.sem_comunicacao.is_none() {
                v.push(Pendencia::Justificar);
            }
        }
    }
    if v.is_empty() {
        v.push(Pendencia::Encerrar);
    }
    v
}

fn montar(
    l: LinhaIncidente,
    passos: Vec<PassoGravado>,
    locais: &BTreeSet<Date>,
) -> Resultado<Incidente> {
    let r = retrato(&passos);
    let prazos = prazos(&l, &r, locais)?;
    let pendencias = pendencias(&r);
    let rev = i64::try_from(passos.len()).unwrap_or(i64::MAX);
    Ok(Incidente {
        id: l.id,
        titulo: l.titulo,
        conhecido_em: l.conhecido_em,
        ocorrido_em: l.ocorrido_em.unwrap_or_default(),
        pequeno_porte: l.pequeno_porte,
        registrado_em: l.registrado_em,
        registrado_por: l.registrado_por,
        guardar_ate: l.guardar_ate,
        estado: if r.encerrado_em.is_some() {
            EstadoIncidente::Encerrado
        } else {
            EstadoIncidente::Aberto
        },
        relevante: r.avaliacao.as_ref().map(relevante),
        avaliacao: r.avaliacao,
        comunicado_anpd: r.anpd,
        comunicado_titulares: r.titulares,
        declaracao: r.declaracao,
        complementos: r.complementos,
        sem_comunicacao: r.sem_comunicacao,
        encerrado_em: r.encerrado_em,
        prazos,
        pendencias,
        passos,
        rev,
    })
}

fn gravado(p: LinhaPasso) -> Resultado<(i64, PassoGravado)> {
    let passo = passo_de(&p.tipo, &p.dados).ok_or_else(|| ilegivel(p.incidente_id, "passo"))?;
    Ok((
        p.incidente_id,
        PassoGravado {
            id: p.id,
            em: p.em,
            por: p.por,
            passo,
        },
    ))
}

async fn ler_em(c: &mut SqliteConnection, id: i64) -> Resultado<Incidente> {
    let sql = format!("{SELECAO_INCIDENTE} WHERE i.id = ?");
    let l: LinhaIncidente = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(Erro::NaoEncontrado)?;
    let sql = format!("{SELECAO_PASSO} WHERE p.incidente_id = ? ORDER BY p.id");
    let passos: Vec<LinhaPasso> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
    let passos = passos
        .into_iter()
        .map(|p| gravado(p).map(|(_, p)| p))
        .collect::<Resultado<_>>()?;
    let locais = datas_locais(&config_em(c).await?)?;
    montar(l, passos, &locais)
}

/// Um incidente, com a historia inteira.
pub async fn ler(b: &Banco, id: i64) -> Resultado<Incidente> {
    ler_em(&mut *b.pool().acquire().await?, id).await
}

/// O prazo da proxima comunicacao que falta.
fn proximo_prazo(i: &Incidente) -> Option<String> {
    i.pendencias.iter().find_map(|p| match p {
        // sem avaliacao o prazo ja' corre: o da ANPD, se ainda nao foi comunicada
        Pendencia::Avaliar if i.comunicado_anpd.is_none() => Some(i.prazos.anpd.clone()),
        Pendencia::ComunicarAnpd => Some(i.prazos.anpd.clone()),
        Pendencia::ComunicarTitulares => Some(i.prazos.titulares.clone()),
        Pendencia::Declarar => Some(i.prazos.declaracao.clone()),
        _ => None,
    })
}

/// O livro: os abertos primeiro, o conhecido mais recentemente antes. O que nao se le aparece marcado, entre os abertos:
/// os prazos dos outros nao podem sumir por causa dele.
pub async fn listar(b: &Banco, agora: OffsetDateTime) -> Resultado<Incidentes> {
    let mut c = b.pool().acquire().await?;
    let linhas: Vec<LinhaIncidente> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECAO_INCIDENTE} ORDER BY i.conhecido_em DESC, i.id DESC"
    )))
    .fetch_all(&mut *c)
    .await?;
    let passos: Vec<LinhaPasso> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECAO_PASSO} ORDER BY p.id"
    )))
    .fetch_all(&mut *c)
    .await?;
    let locais = datas_locais(&config_em(&mut c).await?)?;
    let mut por_incidente: std::collections::BTreeMap<i64, Vec<PassoGravado>> = Default::default();
    let mut ilegiveis = BTreeSet::new();
    for p in passos {
        let id = p.incidente_id;
        match gravado(p) {
            Ok((id, p)) => por_incidente.entry(id).or_default().push(p),
            // o motivo ja' foi para o registro
            Err(_) => {
                ilegiveis.insert(id);
            }
        }
    }
    let hoje = tempo::data_local(agora, b.fuso());
    let mut itens: Vec<ResumoIncidente> = linhas
        .into_iter()
        .map(|l| {
            let passos = por_incidente.remove(&l.id).unwrap_or_default();
            let so_o_nome = ResumoIncidente {
                id: l.id,
                titulo: l.titulo.clone(),
                conhecido_em: l.conhecido_em.clone(),
                estado: EstadoIncidente::Aberto,
                relevante: None,
                pendencias: Vec::new(),
                proximo_prazo: None,
                dias_restantes: None,
                ilegivel: true,
            };
            if ilegiveis.contains(&l.id) {
                return Ok(so_o_nome);
            }
            let i = match montar(l, passos, &locais) {
                Ok(i) => i,
                Err(Erro::Conflito(ILEGIVEL)) => return Ok(so_o_nome),
                Err(e) => return Err(e),
            };
            let proximo = proximo_prazo(&i);
            let dias_restantes = proximo
                .as_deref()
                .and_then(tempo::ler_data)
                .map(|p| (p - hoje).whole_days());
            Ok(ResumoIncidente {
                id: i.id,
                titulo: i.titulo,
                conhecido_em: i.conhecido_em,
                estado: i.estado,
                relevante: i.relevante,
                pendencias: i.pendencias,
                proximo_prazo: proximo,
                dias_restantes,
                ilegivel: false,
            })
        })
        .collect::<Resultado<_>>()?;
    // estavel: dentro de cada estado fica a ordem do SELECT
    itens.sort_by_key(|i| i.estado == EstadoIncidente::Encerrado);
    Ok(Incidentes { itens })
}

// ------------------------------------------------------------------ escrita

fn data_do_campo(campo: &str, v: &str) -> Resultado<Date> {
    tempo::data_digitada(v.trim()).ok_or_else(|| Erro::campo(campo, "incidente.data_invalida"))
}

/// Uma data de envio: valida, nao antes do conhecimento nem depois de hoje.
fn data_de_envio(campo: &str, v: &str, conhecido: Date, hoje: Date) -> Resultado<Date> {
    let d = data_do_campo(campo, v)?;
    if d < conhecido {
        return Err(Erro::campo(campo, "incidente.antes_do_conhecimento"));
    }
    if d > hoje {
        return Err(Erro::campo(campo, "incidente.data_futura"));
    }
    Ok(d)
}

fn texto_obrigatorio(campo: &str, v: &str) -> Resultado<String> {
    let v = texto_opcional(campo, v)?;
    if v.is_empty() {
        return Err(Erro::campo(campo, "incidente.obrigatorio"));
    }
    Ok(v)
}

fn texto_opcional(campo: &str, v: &str) -> Resultado<String> {
    curto(campo, v, limite::TEXTO)
}

fn sem_repetir<T: Copy + Eq + std::hash::Hash>(v: &[T]) -> Vec<T> {
    let mut vistos = std::collections::HashSet::new();
    v.iter().copied().filter(|x| vistos.insert(*x)).collect()
}

/// O motivo da demora: obrigatorio quando o envio passou do prazo.
fn demora(motivo: &str, em: Date, prazo: &str) -> Resultado<String> {
    let motivo = texto_opcional("motivo_demora", motivo)?;
    let atrasado = tempo::ler_data(prazo).is_some_and(|p| em > p);
    if atrasado && motivo.is_empty() {
        return Err(Erro::campo("motivo_demora", "incidente.motivo_demora"));
    }
    Ok(motivo)
}

fn conferir_avaliacao(a: &Avaliacao) -> Resultado<Avaliacao> {
    let categorias = sem_repetir(&a.categorias);
    if categorias.is_empty() {
        return Err(Erro::campo("categorias", "incidente.sem_categoria"));
    }
    for (campo, n) in [
        ("titulares", a.titulares),
        ("criancas", a.criancas),
        ("adolescentes", a.adolescentes),
        ("idosos", a.idosos),
        ("total_tratados", a.total_tratados),
    ] {
        if n < 0 {
            return Err(Erro::campo(campo, "incidente.numero_invalido"));
        }
    }
    if a.criancas
        .saturating_add(a.adolescentes)
        .saturating_add(a.idosos)
        > a.titulares
    {
        return Err(Erro::campo("titulares", "incidente.vulneraveis_demais"));
    }
    if a.total_tratados != 0 && a.total_tratados < a.titulares {
        return Err(Erro::campo("total_tratados", "incidente.total_menor"));
    }
    Ok(Avaliacao {
        circunstancias: texto_obrigatorio("circunstancias", &a.circunstancias)?,
        causa: texto_opcional("causa", &a.causa)?,
        natureza: a.natureza,
        categorias,
        titulares: a.titulares,
        criancas: a.criancas,
        adolescentes: a.adolescentes,
        idosos: a.idosos,
        total_tratados: a.total_tratados,
        medidas_antes: texto_opcional("medidas_antes", &a.medidas_antes)?,
        medidas_depois: texto_opcional("medidas_depois", &a.medidas_depois)?,
        riscos: texto_obrigatorio("riscos", &a.riscos)?,
        operador: curto("operador", &a.operador, limite::CURTO)?,
        afeta_direitos: a.afeta_direitos,
        criterios: sem_repetir(&a.criterios),
    })
}

/// O passo conferido contra o incidente como esta agora (e limpo: sem espaco nas pontas, sem repeticao).
fn conferir_passo(i: &Incidente, p: &Passo, hoje: Date) -> Resultado<Passo> {
    let conhecido =
        tempo::ler_data(&i.conhecido_em).ok_or_else(|| ilegivel(i.id, "conhecido_em"))?;
    if i.estado == EstadoIncidente::Encerrado && !matches!(p, Passo::ComplementoAnpd(_)) {
        return Err(Erro::Conflito("incidente.encerrado"));
    }
    Ok(match p {
        Passo::Avaliacao(a) => Passo::Avaliacao(conferir_avaliacao(a)?),
        Passo::ComunicadoAnpd(c) => {
            if i.comunicado_anpd.is_some() {
                return Err(Erro::Conflito("incidente.ja_comunicado"));
            }
            let em = data_de_envio("em", &c.em, conhecido, hoje)?;
            Passo::ComunicadoAnpd(ComunicadoAnpd {
                em: tempo::data_texto(em),
                protocolo: curto("protocolo", &c.protocolo, limite::CURTO)?,
                conteudo: texto_obrigatorio("conteudo", &c.conteudo)?,
                motivo_demora: demora(&c.motivo_demora, em, &i.prazos.anpd)?,
            })
        }
        Passo::ComunicadoTitulares(c) => {
            if i.comunicado_titulares.is_some() {
                return Err(Erro::Conflito("incidente.ja_comunicado"));
            }
            let em = data_de_envio("em", &c.em, conhecido, hoje)?;
            let meios = sem_repetir(&c.meios);
            if meios.is_empty() {
                return Err(Erro::campo("meios", "incidente.sem_meio"));
            }
            Passo::ComunicadoTitulares(ComunicadoTitulares {
                em: tempo::data_texto(em),
                meios,
                individual: c.individual,
                conteudo: texto_obrigatorio("conteudo", &c.conteudo)?,
                motivo_demora: demora(&c.motivo_demora, em, &i.prazos.titulares)?,
            })
        }
        Passo::DeclaracaoTitulares(d) => {
            let Some(t) = &i.comunicado_titulares else {
                return Err(Erro::Conflito("incidente.declarar_sem_comunicado"));
            };
            if i.declaracao.is_some() {
                return Err(Erro::Conflito("incidente.ja_declarado"));
            }
            let desde =
                tempo::ler_data(&t.em).ok_or_else(|| ilegivel(i.id, "comunicado_titulares"))?;
            let em = data_de_envio("em", &d.em, desde, hoje)?;
            Passo::DeclaracaoTitulares(Declaracao {
                em: tempo::data_texto(em),
            })
        }
        Passo::ComplementoAnpd(c) => {
            let Some(a) = &i.comunicado_anpd else {
                return Err(Erro::Conflito("incidente.complemento_sem_comunicado"));
            };
            let desde = tempo::ler_data(&a.em).ok_or_else(|| ilegivel(i.id, "comunicado_anpd"))?;
            let em = data_de_envio("em", &c.em, desde, hoje)?;
            Passo::ComplementoAnpd(Complemento {
                em: tempo::data_texto(em),
                conteudo: texto_obrigatorio("conteudo", &c.conteudo)?,
            })
        }
        Passo::SemComunicacao(s) => {
            match i.relevante {
                None => return Err(Erro::Conflito("incidente.avaliar_antes")),
                Some(true) => return Err(Erro::Conflito("incidente.relevante_comunica")),
                Some(false) => {}
            }
            if i.comunicado_anpd.is_some() {
                return Err(Erro::Conflito("incidente.ja_comunicado"));
            }
            if i.sem_comunicacao.is_some() {
                return Err(Erro::Conflito("incidente.ja_justificado"));
            }
            Passo::SemComunicacao(SemComunicacao {
                motivo: texto_obrigatorio("motivo", &s.motivo)?,
            })
        }
        Passo::Encerrado => {
            if i.pendencias != [Pendencia::Encerrar] {
                return Err(Erro::Conflito("incidente.pendente"));
            }
            Passo::Encerrado
        }
    })
}

/// Registra um incidente. O dia do conhecimento nao pode ser depois de hoje; o pequeno porte e' o que a
/// organizacao declara agora.
pub async fn registrar(
    b: &Banco,
    n: &NovoIncidente,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<Incidente> {
    let hoje = tempo::data_local(agora, b.fuso());
    let titulo = curto("titulo", &n.titulo, limite::TITULO)?;
    if titulo.is_empty() {
        return Err(Erro::campo("titulo", "incidente.obrigatorio"));
    }
    let conhecido = data_do_campo("conhecido_em", &n.conhecido_em)?;
    if conhecido > hoje {
        return Err(Erro::campo("conhecido_em", "incidente.data_futura"));
    }
    let ocorrido = match n.ocorrido_em.trim() {
        "" => None,
        v => {
            let d = data_do_campo("ocorrido_em", v)?;
            if d > conhecido {
                return Err(Erro::campo("ocorrido_em", "incidente.ocorrido_depois"));
            }
            Some(tempo::data_texto(d))
        }
    };
    let em = tempo::texto(agora);
    let guardar_ate = tempo::data_texto(anos_depois(hoje, ANOS_GUARDA));
    let marca = acaso::token()?;
    let pedido = evento::pedido(&n.chave_pedido, n)?;
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    if let Some(id) = evento::ja_criado(&mut tx, tipo::REGISTRADO, autor, &pedido).await? {
        return ler_em(&mut tx, id).await;
    }
    let pequeno_porte = config_em(&mut tx).await?.pequeno_porte;
    let id = sqlx::query(
        "INSERT INTO incidente (marca, titulo, conhecido_em, ocorrido_em, pequeno_porte, guardar_ate, registrado_em,
             registrado_por)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&marca)
    .bind(&titulo)
    .bind(tempo::data_texto(conhecido))
    .bind(&ocorrido)
    .bind(pequeno_porte)
    .bind(&guardar_ate)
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
            tipo: tipo::REGISTRADO,
            pessoa_id: None,
            alvo: "incidente",
            alvo_id: Some(id),
            dados: evento::com_chave(json!({ "incidente_id": id }), &pedido),
        },
    )
    .await?;
    let i = ler_em(&mut tx, id).await?;
    tx.commit().await?;
    espelhar(
        b,
        &Linha::Incidente {
            marca,
            titulo,
            conhecido_em: i.conhecido_em.clone(),
            ocorrido_em: ocorrido,
            pequeno_porte,
            guardar_ate,
            registrado_em: em,
            registrado_por: autor.usuario_id,
        },
    );
    Ok(i)
}

/// Acrescenta um passo. `rev` diferente da do incidente = alguem acrescentou outro no meio (conflito).
pub async fn acrescentar(
    b: &Banco,
    id: i64,
    n: &NovoPasso,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<Incidente> {
    let hoje = tempo::data_local(agora, b.fuso());
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = ler_em(&mut tx, id).await?;
    if atual.rev != n.rev {
        return Err(Erro::Conflito("incidente.mudou"));
    }
    let passo = conferir_passo(&atual, &n.passo, hoje)?;
    let tipo_passo = passo.tipo();
    let dados = dados_do_passo(&passo)?;
    let marca = acaso::token()?;
    sqlx::query("INSERT INTO incidente_passo (marca, incidente_id, tipo, dados, em, por) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&marca)
        .bind(id)
        .bind(tipo_passo.codigo())
        .bind(dados.to_string())
        .bind(&em)
        .bind(autor.usuario_id)
        .execute(&mut *tx)
        .await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::PASSO,
            pessoa_id: None,
            alvo: "incidente",
            alvo_id: Some(id),
            dados: json!({ "incidente_id": id, "tipo": tipo_passo.codigo() }),
        },
    )
    .await?;
    let i = ler_em(&mut tx, id).await?;
    let incidente_marca: String = sqlx::query_scalar("SELECT marca FROM incidente WHERE id = ?")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    espelhar(
        b,
        &Linha::Passo {
            marca,
            incidente: incidente_marca,
            tipo: tipo_passo.codigo().to_string(),
            dados,
            em,
            por: autor.usuario_id,
        },
    );
    Ok(i)
}

// ------------------------------------------------------------------ formulario da ANPD

/// `AAAA-MM-DD` como `DD/MM/AAAA` (o formulario e' lido por gente); texto que nao e' data volta como veio.
fn dia_br(iso: &str) -> String {
    tempo::ler_data(iso).map_or_else(
        || iso.to_string(),
        |d| format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year()),
    )
}

fn nomes<T: Copy>(v: &[T], grupo: &str, codigo: impl Fn(T) -> &'static str) -> String {
    v.iter()
        .map(|x| msg(&format!("incidente.{grupo}.{}", codigo(*x)), Idioma::PtBr).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Os 12 itens do comunicado a ANPD (art. 6 par. 2), montados do livro e dos dados do controlador, com o que falta.
/// So' monta o texto: o envio e' pelo formulario da ANPD (par. 4).
pub async fn formulario(b: &Banco, id: i64, agora: OffsetDateTime) -> Resultado<FormularioAnpd> {
    let mut c = b.pool().acquire().await?;
    let i = ler_em(&mut c, id).await?;
    let cfg = config_em(&mut c).await?;
    let hoje = tempo::data_local(agora, b.fuso());
    let t = |c: &str| msg(c, Idioma::PtBr).to_string();
    let a = i.avaliacao.clone().unwrap_or_default();
    let avaliado = i.avaliacao.is_some();
    let juntar = |partes: &[String]| {
        partes
            .iter()
            .filter(|p| !p.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut itens = Vec::new();
    let mut item = |inciso: &str, valor: String, falta: bool| {
        itens.push(ItemFormulario {
            inciso: inciso.to_string(),
            rotulo: t(&format!("incidente.inciso.{inciso}")),
            valor,
            falta,
        });
    };
    let natureza = match a.natureza {
        Natureza::Gerais => t("incidente.natureza.gerais"),
        Natureza::Sensiveis => t("incidente.natureza.sensiveis"),
    };
    item(
        "I",
        if avaliado {
            format!(
                "{natureza}: {}",
                nomes(&a.categorias, "categoria", Categoria::codigo)
            )
        } else {
            String::new()
        },
        !avaliado,
    );
    item(
        "II",
        if avaliado {
            format!(
                "{} ({} {}, {} {}, {} {})",
                a.titulares,
                a.criancas,
                t("incidente.criancas"),
                a.adolescentes,
                t("incidente.adolescentes"),
                a.idosos,
                t("incidente.idosos")
            )
        } else {
            String::new()
        },
        !avaliado,
    );
    item(
        "III",
        juntar(&[a.medidas_antes.clone(), a.medidas_depois.clone()]),
        a.medidas_antes.is_empty() && a.medidas_depois.is_empty(),
    );
    item("IV", a.riscos.clone(), a.riscos.is_empty());
    // V: so' falta quando o envio passou (ou vai passar) do prazo sem o motivo
    let (demora, falta_demora) = match &i.comunicado_anpd {
        Some(c) => {
            let atrasado = c.em > i.prazos.anpd;
            (
                if atrasado {
                    c.motivo_demora.clone()
                } else {
                    t("incidente.no_prazo")
                },
                atrasado && c.motivo_demora.is_empty(),
            )
        }
        None => {
            let atrasado = tempo::ler_data(&i.prazos.anpd).is_some_and(|p| hoje > p);
            (
                if atrasado {
                    String::new()
                } else {
                    t("incidente.no_prazo")
                },
                atrasado,
            )
        }
    };
    item("V", demora, falta_demora);
    item("VI", a.medidas_depois.clone(), a.medidas_depois.is_empty());
    item(
        "VII",
        format!(
            "{}: {}; {}: {}",
            t("incidente.ocorrencia"),
            if i.ocorrido_em.is_empty() {
                t("incidente.nao_se_sabe")
            } else {
                dia_br(&i.ocorrido_em)
            },
            t("incidente.conhecimento"),
            dia_br(&i.conhecido_em)
        ),
        false,
    );
    item(
        "VIII",
        juntar(&[cfg.encarregado.clone(), cfg.contato_encarregado.clone()]),
        cfg.encarregado.is_empty() || cfg.contato_encarregado.is_empty(),
    );
    item(
        "IX",
        juntar(&[
            cfg.controlador.clone(),
            cfg.documento.clone(),
            if i.pequeno_porte {
                t("incidente.declara_pequeno_porte")
            } else {
                String::new()
            },
        ]),
        cfg.controlador.is_empty() || cfg.documento.is_empty(),
    );
    item(
        "X",
        if a.operador.is_empty() {
            t("incidente.nao_se_aplica")
        } else {
            a.operador.clone()
        },
        false,
    );
    item(
        "XI",
        juntar(&[a.circunstancias.clone(), a.causa.clone()]),
        a.circunstancias.is_empty(),
    );
    item(
        "XII",
        if a.total_tratados > 0 {
            a.total_tratados.to_string()
        } else {
            String::new()
        },
        a.total_tratados <= 0,
    );
    let completo = itens.iter().all(|i| !i.falta);
    Ok(FormularioAnpd { itens, completo })
}

// ------------------------------------------------------------------ arquivo ao lado

/// O uso da chave derivada para o arquivo do livro.
const ROTULO_ARQUIVO: &str = "gaiacrm360 incidentes v1";
/// O texto associado de cada linha cifrada.
const AAD: &[u8] = b"gaiacrm360 incidentes v1";
/// O nome do arquivo nas mensagens do registro do servidor.
const NOME_ARQUIVO: &str = "livro de incidentes";

/// Uma linha do livro, como vai (cifrada) para o arquivo ao lado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum Linha {
    Incidente {
        marca: String,
        titulo: String,
        conhecido_em: String,
        ocorrido_em: Option<String>,
        pequeno_porte: bool,
        guardar_ate: String,
        registrado_em: String,
        registrado_por: Option<i64>,
    },
    Passo {
        marca: String,
        incidente: String,
        tipo: String,
        dados: Value,
        em: String,
        por: Option<i64>,
    },
}

impl Linha {
    fn marca(&self) -> &str {
        match self {
            Linha::Incidente { marca, .. } | Linha::Passo { marca, .. } => marca,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct LinhaCifrada {
    v: u32,
    n: String,
    c: String,
}

/// O arquivo do livro, ao lado do banco.
pub fn caminho_dos_incidentes(banco: &Path) -> PathBuf {
    let mut p = banco.as_os_str().to_owned();
    p.push(".incidentes");
    PathBuf::from(p)
}

fn cifra(b: &Banco) -> Option<(PathBuf, Aes256Gcm)> {
    let (banco, chave) = b.arquivo()?;
    let k = chave.derivar(ROTULO_ARQUIVO);
    Some((
        caminho_dos_incidentes(banco),
        Aes256Gcm::new(&Key::<Aes256Gcm>::from(k)),
    ))
}

fn cifrar(cifra: &Aes256Gcm, l: &Linha) -> Resultado<String> {
    let mut n = [0u8; 12];
    acaso::encher(&mut n)?;
    let claro = serde_json::to_vec(l)?;
    let c = cifra
        .encrypt(
            &Nonce::from(n),
            Payload {
                msg: &claro,
                aad: AAD,
            },
        )
        .map_err(|_| Erro::Interno("livro de incidentes: cifra".into()))?;
    Ok(serde_json::to_string(&LinhaCifrada {
        v: 1,
        n: BASE64.encode(n),
        c: BASE64.encode(c),
    })?)
}

fn decifrar(cifra: &Aes256Gcm, texto: &str) -> Option<Linha> {
    let l: LinhaCifrada = serde_json::from_str(texto).ok()?;
    if l.v != 1 {
        return None;
    }
    let n: [u8; 12] = BASE64.decode(&l.n).ok()?.try_into().ok()?;
    let c = BASE64.decode(&l.c).ok()?;
    let claro = cifra
        .decrypt(&Nonce::from(n), Payload { msg: &c, aad: AAD })
        .ok()?;
    serde_json::from_slice(&claro).ok()
}

/// Leva a linha ao arquivo ao lado. Falhar aqui nao desfaz o registro, que ja' esta' no banco: a proxima abertura
/// do banco ([`sincronizar`]) acrescenta ao arquivo o que faltar. O registro do servidor diz que falhou: ate' la', um
/// backup de antes restaurado nao teria esta linha de volta.
fn espelhar(b: &Banco, l: &Linha) {
    let Some((arquivo, c)) = cifra(b) else {
        return;
    };
    if let Err(e) =
        cifrar(&c, l).and_then(|t| arquivo_ao_lado::acrescentar(&arquivo, NOME_ARQUIVO, &[t]))
    {
        tracing::error!("o livro de incidentes ao lado do banco nao recebeu a linha: {e}");
    }
}

/// As linhas do arquivo que esta chave abre, e quantas ela nao abre (cortada, estragada ou de outro banco).
fn ler_arquivo(arquivo: &Path, cifra: &Aes256Gcm) -> Resultado<(Vec<Linha>, usize)> {
    let brutas = arquivo_ao_lado::linhas(arquivo, NOME_ARQUIVO)?;
    let lidas: Vec<Linha> = brutas.iter().filter_map(|l| decifrar(cifra, l)).collect();
    let ilegiveis = brutas.len() - lidas.len();
    Ok((lidas, ilegiveis))
}

async fn usuario_que_existe(c: &mut SqliteConnection, id: Option<i64>) -> Resultado<Option<i64>> {
    let Some(id) = id else { return Ok(None) };
    Ok(sqlx::query_scalar("SELECT id FROM usuario WHERE id = ?")
        .bind(id)
        .fetch_optional(c)
        .await?)
}

async fn linhas_do_banco(c: &mut SqliteConnection) -> Resultado<Vec<Linha>> {
    let mut v = Vec::new();
    #[derive(sqlx::FromRow)]
    struct L {
        marca: String,
        titulo: String,
        conhecido_em: String,
        ocorrido_em: Option<String>,
        pequeno_porte: bool,
        guardar_ate: String,
        registrado_em: String,
        registrado_por: Option<i64>,
    }
    let incidentes: Vec<L> = sqlx::query_as(
        "SELECT marca, titulo, conhecido_em, ocorrido_em, pequeno_porte, guardar_ate, registrado_em, registrado_por
         FROM incidente ORDER BY id",
    )
    .fetch_all(&mut *c)
    .await?;
    for l in incidentes {
        v.push(Linha::Incidente {
            marca: l.marca,
            titulo: l.titulo,
            conhecido_em: l.conhecido_em,
            ocorrido_em: l.ocorrido_em,
            pequeno_porte: l.pequeno_porte,
            guardar_ate: l.guardar_ate,
            registrado_em: l.registrado_em,
            registrado_por: l.registrado_por,
        });
    }
    let passos: Vec<(String, String, String, String, String, Option<i64>)> = sqlx::query_as(
        "SELECT p.marca, i.marca, p.tipo, p.dados, p.em, p.por
         FROM incidente_passo p JOIN incidente i ON i.id = p.incidente_id ORDER BY p.id",
    )
    .fetch_all(&mut *c)
    .await?;
    for (marca, incidente, tipo, dados, em, por) in passos {
        v.push(Linha::Passo {
            marca,
            incidente,
            tipo,
            dados: serde_json::from_str(&dados)?,
            em,
            por,
        });
    }
    Ok(v)
}

/// Junta o livro do arquivo ao lado com o do banco, nos dois sentidos: o que o banco tem e o arquivo nao vai para o
/// arquivo; o que o arquivo tem e o banco nao (registrado depois do backup que foi restaurado) entra no banco, numa
/// transacao, com um evento na trilha. Quem registrou e nao existe neste banco fica sem nome. Roda sozinho ao abrir
/// o banco. Devolve `(incidentes, passos)` que voltaram.
pub async fn sincronizar(b: &Banco) -> Resultado<(usize, usize)> {
    let Some((arquivo, c)) = cifra(b) else {
        return Ok((0, 0));
    };
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let no_banco = linhas_do_banco(&mut tx).await?;
    let (do_arquivo, ilegiveis) = ler_arquivo(&arquivo, &c)?;
    arquivo_ao_lado::avisar_ilegiveis(&mut tx, NOME_ARQUIVO, tipo::ILEGIVEL, ilegiveis).await?;
    let no_arquivo: BTreeSet<&str> = do_arquivo.iter().map(Linha::marca).collect();
    let faltam_no_arquivo = no_banco
        .iter()
        .filter(|l| !no_arquivo.contains(l.marca()))
        .map(|l| cifrar(&c, l))
        .collect::<Resultado<Vec<_>>>()?;
    let ja: BTreeSet<String> = no_banco.iter().map(|l| l.marca().to_string()).collect();
    let mut voltaram = (0, 0);
    let mut vistos = BTreeSet::new();
    for l in do_arquivo.iter().filter(|l| !ja.contains(l.marca())) {
        if !vistos.insert(l.marca().to_string()) {
            continue;
        }
        match l {
            Linha::Incidente {
                marca,
                titulo,
                conhecido_em,
                ocorrido_em,
                pequeno_porte,
                guardar_ate,
                registrado_em,
                registrado_por,
            } => {
                let por = usuario_que_existe(&mut tx, *registrado_por).await?;
                sqlx::query(
                    "INSERT INTO incidente (marca, titulo, conhecido_em, ocorrido_em, pequeno_porte, guardar_ate,
                         registrado_em, registrado_por)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(marca)
                .bind(titulo)
                .bind(conhecido_em)
                .bind(ocorrido_em)
                .bind(pequeno_porte)
                .bind(guardar_ate)
                .bind(registrado_em)
                .bind(por)
                .execute(&mut *tx)
                .await?;
                voltaram.0 += 1;
            }
            Linha::Passo {
                marca,
                incidente,
                tipo,
                dados,
                em,
                por,
            } => {
                let Some(incidente_id): Option<i64> =
                    sqlx::query_scalar("SELECT id FROM incidente WHERE marca = ?")
                        .bind(incidente)
                        .fetch_optional(&mut *tx)
                        .await?
                else {
                    continue;
                };
                let por = usuario_que_existe(&mut tx, *por).await?;
                sqlx::query(
                    "INSERT INTO incidente_passo (marca, incidente_id, tipo, dados, em, por) VALUES (?, ?, ?, ?, ?, ?)",
                )
                .bind(marca)
                .bind(incidente_id)
                .bind(tipo)
                .bind(dados.to_string())
                .bind(em)
                .bind(por)
                .execute(&mut *tx)
                .await?;
                voltaram.1 += 1;
            }
        }
    }
    if voltaram != (0, 0) {
        evento::registrar(
            &mut tx,
            &Autor::sistema(),
            &tempo::agora_texto(),
            Novo {
                tipo: tipo::DEVOLVIDO,
                pessoa_id: None,
                alvo: "",
                alvo_id: None,
                dados: json!({ "incidentes": voltaram.0, "passos": voltaram.1 }),
            },
        )
        .await?;
    }
    tx.commit().await?;
    arquivo_ao_lado::acrescentar(&arquivo, NOME_ARQUIVO, &faltam_no_arquivo)?;
    Ok(voltaram)
}

#[cfg(test)]
mod testes {
    use super::*;
    use time::macros::date;

    #[test]
    fn linha_ida_e_volta_e_outra_chave_nao_abre() {
        let c = Aes256Gcm::new(&Key::<Aes256Gcm>::from([7u8; 32]));
        let outra = Aes256Gcm::new(&Key::<Aes256Gcm>::from([8u8; 32]));
        let l = Linha::Passo {
            marca: "m".into(),
            incidente: "i".into(),
            tipo: "encerrado".into(),
            dados: json!({}),
            em: "2026-11-28T10:00:00Z".into(),
            por: Some(3),
        };
        let t = cifrar(&c, &l).unwrap();
        assert!(!t.contains("encerrado"), "a linha vai cifrada: {t}");
        assert_eq!(decifrar(&c, &t), Some(l));
        assert_eq!(decifrar(&outra, &t), None);
    }

    #[test]
    fn pascoa_nao_e_feriado_nacional() {
        // Sexta-Feira da Paixao de 2026 (03/04): lei local
        assert!(!feriado_nacional(date!(2026 - 04 - 03)));
        assert!(feriado_nacional(date!(2026 - 11 - 20)));
    }
}
