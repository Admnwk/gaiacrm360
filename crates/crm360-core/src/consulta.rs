// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Consulta de CNPJ e CEP num servico publico, para preencher o cadastro.
//!
//! O nucleo decide e a borda (`crm360-saida`) so' busca: [`preparar_cnpj`] e [`preparar_cep`] conferem o pedido e
//! olham a memoria local; quando falta, devolvem a [`Pergunta`] com os servicos na ordem; a borda pergunta a cada um,
//! entrega a [`Resposta`] crua a [`ler`] e para no primeiro que achou; [`concluir_cnpj`] e [`concluir_cep`] decidem e
//! guardam.
//!
//! Regras:
//! * nasce DESLIGADA; quem liga e escolhe os servicos e' o administrador, com Testar;
//! * so' CNPJ com digito verificador valido (numerico ou alfanumerico) e so' CEP dentro da faixa de um estado saem
//!   para a internet; CPF nunca e' consultado;
//! * "nao existe" so' quando TODO servico perguntado disse que nao existe com certeza; um que caiu ou pediu para
//!   esperar faz a resposta ser "indisponivel" ou "limite", nunca "nao existe";
//! * a resposta vira o formato do programa antes de qualquer coisa: o quadro de socios e o resto nao entram; o
//!   empresario individual sai sem o CPF que a Receita poe no fim da razao social;
//! * memoria local: "achou" 30 dias, "nao existe" 1 dia, fora do ar nunca;
//! * a consulta nao grava nada no cadastro: a tela mostra o que veio e a pessoa escolhe usar.

use crm360_tipos::consulta::{
    ConfigConsulta, ConsultaCep, ConsultaCnpj, EmpresaConsultada, EnderecoConsultado,
    EstadoConsulta, ProvedorConsulta, Situacao,
};
use serde_json::{json, Value};
use sqlx::SqliteConnection;
use time::{Duration, OffsetDateTime};

use crate::banco::Banco;
use crate::configuracao;
use crate::documento;
use crate::erro::{Erro, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::tempo;

/// Tipos de evento.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// A configuracao da consulta mudou (trilha); `dados`: `ativa`, `cnpj`, `cep`.
    pub const CONFIGURADA: Codigo = "consulta.configurada";
}

/// Chave da configuracao.
const CHAVE_CONFIG: &str = "consulta_externa";

/// O CNPJ do Testar: de um banco publico, conhecido e estavel (nao e' dado de pessoa).
pub const CNPJ_DE_TESTE: &str = "00000000000191";
/// O CEP do Testar: o de uma praca publica.
pub const CEP_DE_TESTE: &str = "01001000";

/// Dias que "achou" fica na memoria local.
pub const DIAS_ACHOU: i64 = 30;
/// Dias que "nao existe" fica na memoria local.
pub const DIAS_NAO_EXISTE: i64 = 1;
/// Maior resposta lida de um servico; acima disso, a resposta e' descartada como se o servico tivesse caido.
pub const BYTES_MAX: usize = 256 * 1024;
/// Maior texto aceito em cada campo que veio de fora.
pub const CAMPO_MAX: usize = 200;

/// O que se consulta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assunto {
    /// Empresa pelo CNPJ.
    Cnpj,
    /// Endereco pelo CEP.
    Cep,
}

impl Assunto {
    /// O codigo gravado.
    pub fn codigo(self) -> &'static str {
        match self {
            Assunto::Cnpj => "cnpj",
            Assunto::Cep => "cep",
        }
    }
}

/// Um servico publico de consulta. O endereco de cada um esta aqui, no programa: a tela escolhe, nao digita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provedor {
    /// BrasilAPI, CNPJ (dados abertos da Receita).
    BrasilApiCnpj,
    /// OpenCNPJ (dados abertos da Receita).
    OpenCnpj,
    /// ViaCEP.
    ViaCep,
    /// BrasilAPI, CEP.
    BrasilApiCep,
}

/// Todos os servicos, por assunto.
pub const PROVEDORES: &[Provedor] = &[
    Provedor::BrasilApiCnpj,
    Provedor::OpenCnpj,
    Provedor::ViaCep,
    Provedor::BrasilApiCep,
];

impl Provedor {
    /// O codigo da configuracao (unico dentro do assunto).
    pub fn codigo(self) -> &'static str {
        match self {
            Provedor::BrasilApiCnpj | Provedor::BrasilApiCep => "brasilapi",
            Provedor::OpenCnpj => "opencnpj",
            Provedor::ViaCep => "viacep",
        }
    }

    /// O assunto.
    pub fn assunto(self) -> Assunto {
        match self {
            Provedor::BrasilApiCnpj | Provedor::OpenCnpj => Assunto::Cnpj,
            Provedor::ViaCep | Provedor::BrasilApiCep => Assunto::Cep,
        }
    }

    /// O nome para a tela.
    pub fn nome(self) -> &'static str {
        match self {
            Provedor::BrasilApiCnpj | Provedor::BrasilApiCep => "BrasilAPI",
            Provedor::OpenCnpj => "OpenCNPJ",
            Provedor::ViaCep => "ViaCEP",
        }
    }

    /// O endereco oficial, sem a chave.
    pub fn base(self) -> &'static str {
        match self {
            Provedor::BrasilApiCnpj => "https://brasilapi.com.br/api/cnpj/v1/",
            Provedor::OpenCnpj => "https://api.opencnpj.org/",
            Provedor::ViaCep => "https://viacep.com.br/ws/",
            Provedor::BrasilApiCep => "https://brasilapi.com.br/api/cep/v2/",
        }
    }

    /// O pedaco do endereco depois da base, para a chave (ja' conferida: so' letras e digitos).
    pub fn caminho(self, chave: &str) -> String {
        match self {
            Provedor::ViaCep => format!("{chave}/json/"),
            _ => chave.to_string(),
        }
    }

    /// O endereco oficial da consulta.
    pub fn endereco(self, chave: &str) -> String {
        format!("{}{}", self.base(), self.caminho(chave))
    }

    /// O servico do assunto pelo codigo.
    pub fn de(assunto: Assunto, codigo: &str) -> Option<Provedor> {
        PROVEDORES
            .iter()
            .copied()
            .find(|p| p.assunto() == assunto && p.codigo() == codigo)
    }
}

/// Os servicos, para a tela de configuracao.
pub fn provedores() -> Vec<ProvedorConsulta> {
    PROVEDORES
        .iter()
        .map(|p| ProvedorConsulta {
            codigo: p.codigo().into(),
            assunto: p.assunto().codigo().into(),
            nome: p.nome().into(),
            endereco: p.base().into(),
        })
        .collect()
}

// ------------------------------------------------------------------ o pedido

/// O que a borda tem de perguntar, a quem e em que ordem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pergunta {
    /// O assunto.
    pub assunto: Assunto,
    /// A chave conferida (CNPJ em maiuscula sem mascara, CEP so' digitos).
    pub chave: String,
    /// No CEP, o estado da faixa: servico que responde outro estado nao vale.
    pub uf: Option<&'static str>,
    /// Os servicos, na ordem.
    pub provedores: Vec<Provedor>,
}

/// Ou ja' tem a resposta (memoria local), ou a borda tem de perguntar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Preparo<T> {
    /// Da memoria local.
    Pronto(T),
    /// Falta perguntar.
    Perguntar(Pergunta),
}

/// A resposta de um servico, como a borda leu: o numero da resposta (200, 404, 429...) e o corpo, se era JSON e coube
/// em [`BYTES_MAX`].
#[derive(Debug, Clone, PartialEq)]
pub struct Resposta {
    /// O numero da resposta.
    pub status: u16,
    /// O corpo, ou `None` (vazio, grande demais ou nao era JSON).
    pub corpo: Option<Value>,
}

/// O que se le de uma resposta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Leitura {
    /// Achou a empresa.
    Empresa(EmpresaConsultada),
    /// Achou o endereco.
    Endereco(EnderecoConsultado),
    /// Disse com certeza que nao existe.
    NaoExiste,
    /// Pediu para esperar.
    Limite,
    /// Nao respondeu direito: fora do ar, erro, resposta que nao se entende ou que nao confere com o pedido.
    Caiu,
}

impl Leitura {
    /// Achou: nao precisa perguntar ao proximo.
    pub fn achou(&self) -> bool {
        matches!(self, Leitura::Empresa(_) | Leitura::Endereco(_))
    }
}

/// A configuracao (a padrao, desligada, se ninguem mudou).
pub async fn config(b: &Banco) -> Resultado<ConfigConsulta> {
    let mut c = b.pool().acquire().await?;
    let (gravada, rev) =
        configuracao::ler_com_rev::<ConfigConsulta>(b, &mut c, CHAVE_CONFIG).await?;
    Ok(ConfigConsulta {
        rev,
        // CALADO-OK: `None` = ninguem gravou ainda, e a tela mostra o padrao; o ilegivel ja' subiu como erro
        ..gravada.unwrap_or_default()
    })
}

/// Se a consulta esta ligada (para a tela de cadastro).
pub async fn estado(b: &Banco) -> Resultado<EstadoConsulta> {
    Ok(EstadoConsulta {
        ativa: config(b).await?.ativa,
    })
}

fn servicos(assunto: Assunto, codigos: &[String]) -> Vec<Provedor> {
    let mut v: Vec<Provedor> = Vec::new();
    for p in codigos.iter().filter_map(|c| Provedor::de(assunto, c)) {
        if !v.contains(&p) {
            v.push(p);
        }
    }
    v
}

/// Grava a configuracao, com o registro na trilha. Servico desconhecido recusa; ligada pede ao menos um servico de
/// cada assunto.
pub async fn salvar_config(
    b: &Banco,
    c: &ConfigConsulta,
    autor: &Autor,
) -> Resultado<ConfigConsulta> {
    let mut problemas = Vec::new();
    for (campo, assunto, lista) in [
        ("cnpj", Assunto::Cnpj, &c.cnpj),
        ("cep", Assunto::Cep, &c.cep),
    ] {
        if lista.iter().any(|x| Provedor::de(assunto, x).is_none()) {
            problemas.push(crate::erro::Problema::novo(
                campo,
                "consulta.provedor_desconhecido",
            ));
        } else if c.ativa && lista.is_empty() {
            problemas.push(crate::erro::Problema::novo(campo, "consulta.sem_provedor"));
        }
    }
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let mut limpo = ConfigConsulta {
        ativa: c.ativa,
        cnpj: servicos(Assunto::Cnpj, &c.cnpj)
            .iter()
            .map(|p| p.codigo().to_string())
            .collect(),
        cep: servicos(Assunto::Cep, &c.cep)
            .iter()
            .map(|p| p.codigo().to_string())
            .collect(),
        rev: 0,
    };
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    configuracao::conferir_rev::<ConfigConsulta>(b, &mut tx, CHAVE_CONFIG, c.rev, |_| true).await?;
    limpo.rev =
        configuracao::gravar(b, &mut tx, CHAVE_CONFIG, &limpo, &em, autor.usuario_id).await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::CONFIGURADA,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "ativa": limpo.ativa, "cnpj": limpo.cnpj, "cep": limpo.cep }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(limpo)
}

/// O CNPJ conferido para consulta: so' com digito verificador valido; CPF nunca sai.
pub fn chave_cnpj(texto: &str) -> Resultado<String> {
    let doc = documento::normalizar(texto);
    if documento::cpf_valido(&doc) {
        return Err(Erro::campo("documento", "consulta.so_cnpj"));
    }
    if !documento::cnpj_valido(&doc) {
        return Err(Erro::campo("documento", "pessoa.cnpj_invalido"));
    }
    Ok(doc)
}

/// O CEP conferido para consulta: na forma do pais e dentro da faixa de um estado.
pub fn chave_cep(b: &Banco, texto: &str) -> Resultado<(String, &'static str)> {
    let cep = b
        .pais()
        .cep_normalizado(texto)
        .ok_or_else(|| Erro::campo("cep", "consulta.cep_invalido"))?;
    let uf = b
        .pais()
        .uf_do_cep(&cep)
        .ok_or_else(|| Erro::campo("cep", "consulta.cep_invalido"))?;
    Ok((cep, uf))
}

async fn ligada(b: &Banco) -> Resultado<ConfigConsulta> {
    let c = config(b).await?;
    if !c.ativa {
        return Err(Erro::Conflito("consulta.desligada"));
    }
    Ok(c)
}

#[derive(sqlx::FromRow)]
struct Guardado {
    situacao: String,
    dados: String,
    provedor: String,
}

async fn da_memoria(
    b: &Banco,
    assunto: Assunto,
    chave: &str,
    agora: OffsetDateTime,
) -> Resultado<Option<Guardado>> {
    Ok(sqlx::query_as::<_, Guardado>(
        "SELECT situacao, dados, provedor FROM consulta_cache
         WHERE assunto = ? AND chave = ? AND valido_ate > ?",
    )
    .bind(assunto.codigo())
    .bind(chave)
    .bind(tempo::texto(agora))
    .fetch_optional(b.pool())
    .await?)
}

/// Confere o CNPJ e olha a memoria local. Desligada = `consulta.desligada`.
pub async fn preparar_cnpj(
    b: &Banco,
    texto: &str,
    agora: OffsetDateTime,
) -> Resultado<Preparo<ConsultaCnpj>> {
    let chave = chave_cnpj(texto)?;
    let c = ligada(b).await?;
    if let Some(g) = da_memoria(b, Assunto::Cnpj, &chave, agora).await? {
        let empresa = serde_json::from_str::<EmpresaConsultada>(&g.dados).ok();
        if g.situacao == "nao_encontrado" || empresa.is_some() {
            return Ok(Preparo::Pronto(ConsultaCnpj {
                situacao: Situacao::do_codigo(&g.situacao).unwrap_or_default(),
                empresa,
                provedor: g.provedor,
                do_cache: true,
            }));
        }
    }
    let provedores = servicos(Assunto::Cnpj, &c.cnpj);
    if provedores.is_empty() {
        return Err(Erro::Conflito("consulta.sem_provedor"));
    }
    Ok(Preparo::Perguntar(Pergunta {
        assunto: Assunto::Cnpj,
        chave,
        uf: None,
        provedores,
    }))
}

/// Confere o CEP e olha a memoria local. Desligada = `consulta.desligada`.
pub async fn preparar_cep(
    b: &Banco,
    texto: &str,
    agora: OffsetDateTime,
) -> Resultado<Preparo<ConsultaCep>> {
    let (chave, uf) = chave_cep(b, texto)?;
    let c = ligada(b).await?;
    if let Some(g) = da_memoria(b, Assunto::Cep, &chave, agora).await? {
        let endereco = serde_json::from_str::<EnderecoConsultado>(&g.dados).ok();
        if g.situacao == "nao_encontrado" || endereco.is_some() {
            return Ok(Preparo::Pronto(ConsultaCep {
                situacao: Situacao::do_codigo(&g.situacao).unwrap_or_default(),
                endereco,
                provedor: g.provedor,
                do_cache: true,
            }));
        }
    }
    let provedores = servicos(Assunto::Cep, &c.cep);
    if provedores.is_empty() {
        return Err(Erro::Conflito("consulta.sem_provedor"));
    }
    Ok(Preparo::Perguntar(Pergunta {
        assunto: Assunto::Cep,
        chave,
        uf: Some(uf),
        provedores,
    }))
}

/// As perguntas do Testar (o CNPJ e o CEP publicos), pelos servicos configurados, ligada ou nao e sem a memoria
/// local.
pub async fn perguntas_do_teste(b: &Banco) -> Resultado<(Pergunta, Pergunta)> {
    let c = config(b).await?;
    let cnpj = servicos(Assunto::Cnpj, &c.cnpj);
    let cep = servicos(Assunto::Cep, &c.cep);
    if cnpj.is_empty() || cep.is_empty() {
        return Err(Erro::Conflito("consulta.sem_provedor"));
    }
    let (chave_do_cep, uf) = chave_cep(b, CEP_DE_TESTE)?;
    Ok((
        Pergunta {
            assunto: Assunto::Cnpj,
            chave: CNPJ_DE_TESTE.into(),
            uf: None,
            provedores: cnpj,
        },
        Pergunta {
            assunto: Assunto::Cep,
            chave: chave_do_cep,
            uf: Some(uf),
            provedores: cep,
        },
    ))
}

// ------------------------------------------------------------------ a resposta

/// Texto de fora: sem controle, espacos simples, no maximo [`CAMPO_MAX`] caracteres.
fn limpar(s: &str) -> String {
    let mut saida = String::new();
    for palavra in s.split(|c: char| c.is_whitespace() || c.is_control()) {
        if palavra.is_empty() {
            continue;
        }
        if !saida.is_empty() {
            saida.push(' ');
        }
        saida.push_str(palavra);
    }
    saida.chars().take(CAMPO_MAX).collect()
}

/// O campo como texto limpo (numero vira texto; o resto, vazio).
fn campo(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => limpar(s),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn digitos(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

/// `AAAA-MM-DD` (aceita tambem `DD/MM/AAAA`); qualquer outra forma vira vazio.
fn data(s: &str) -> String {
    let iso = |t: &str| {
        tempo::ler_data(t)
            .map(tempo::data_texto)
            .unwrap_or_default()
    };
    match (
        s.get(0..2),
        s.get(2..3),
        s.get(3..5),
        s.get(5..6),
        s.get(6..10),
    ) {
        (Some(d), Some("/"), Some(m), Some("/"), Some(a)) => iso(&format!("{a}-{m}-{d}")),
        _ => s.get(..10).map(iso).unwrap_or_default(),
    }
}

/// Natureza juridica do empresario individual (inclui o MEI) na tabela da Receita.
pub const NATUREZA_EMPRESARIO_INDIVIDUAL: &str = "2135";

/// O empresario individual tem o CPF inteiro no fim da razao social: sai sem ele.
pub fn razao_sem_cpf(razao: &str, natureza: &str) -> String {
    if digitos(natureza) != NATUREZA_EMPRESARIO_INDIVIDUAL {
        return razao.to_string();
    }
    match razao.rsplit_once(' ') {
        Some((nome, fim)) if fim.len() == 11 && fim.bytes().all(|c| c.is_ascii_digit()) => {
            nome.trim_end().to_string()
        }
        _ => razao.to_string(),
    }
}

/// Logradouro com o tipo na frente (`AVENIDA` + `PAULISTA`), sem repetir quando o nome ja' traz o tipo.
fn com_tipo(tipo: &str, logradouro: &str) -> String {
    if tipo.is_empty() || logradouro.split(' ').any(|p| p.eq_ignore_ascii_case(tipo)) {
        logradouro.to_string()
    } else if logradouro.is_empty() {
        String::new()
    } else {
        limpar(&format!("{tipo} {logradouro}"))
    }
}

fn empresa_brasilapi(v: &Value) -> EmpresaConsultada {
    let natureza_codigo = digitos(&campo(v, "codigo_natureza_juridica"));
    EmpresaConsultada {
        cnpj: campo(v, "cnpj").to_ascii_uppercase(),
        razao_social: razao_sem_cpf(&campo(v, "razao_social"), &natureza_codigo),
        fantasia: campo(v, "nome_fantasia"),
        situacao_cadastral: campo(v, "descricao_situacao_cadastral").to_uppercase(),
        abertura: data(&campo(v, "data_inicio_atividade")),
        natureza: campo(v, "natureza_juridica"),
        endereco: EnderecoConsultado {
            cep: digitos(&campo(v, "cep")),
            logradouro: com_tipo(
                &campo(v, "descricao_tipo_de_logradouro"),
                &campo(v, "logradouro"),
            ),
            numero: campo(v, "numero"),
            complemento: campo(v, "complemento"),
            bairro: campo(v, "bairro"),
            cidade: campo(v, "municipio"),
            uf: campo(v, "uf").to_ascii_uppercase(),
        },
    }
}

fn empresa_opencnpj(v: &Value) -> EmpresaConsultada {
    let natureza_codigo = digitos(&campo(v, "codigo_natureza_juridica"));
    EmpresaConsultada {
        cnpj: campo(v, "cnpj").to_ascii_uppercase(),
        razao_social: razao_sem_cpf(&campo(v, "razao_social"), &natureza_codigo),
        fantasia: campo(v, "nome_fantasia"),
        situacao_cadastral: campo(v, "situacao_cadastral").to_uppercase(),
        abertura: data(&campo(v, "data_inicio_atividade")),
        natureza: campo(v, "natureza_juridica"),
        endereco: EnderecoConsultado {
            cep: digitos(&campo(v, "cep")),
            logradouro: com_tipo(&campo(v, "tipo_logradouro"), &campo(v, "logradouro")),
            numero: campo(v, "numero"),
            complemento: campo(v, "complemento"),
            bairro: campo(v, "bairro"),
            cidade: campo(v, "municipio"),
            uf: campo(v, "uf").to_ascii_uppercase(),
        },
    }
}

fn endereco_viacep(v: &Value) -> EnderecoConsultado {
    EnderecoConsultado {
        cep: digitos(&campo(v, "cep")),
        logradouro: campo(v, "logradouro"),
        numero: String::new(),
        complemento: campo(v, "complemento"),
        bairro: campo(v, "bairro"),
        cidade: campo(v, "localidade"),
        uf: campo(v, "uf").to_ascii_uppercase(),
    }
}

fn endereco_brasilapi(v: &Value) -> EnderecoConsultado {
    EnderecoConsultado {
        cep: digitos(&campo(v, "cep")),
        logradouro: campo(v, "street"),
        numero: String::new(),
        complemento: String::new(),
        bairro: campo(v, "neighborhood"),
        cidade: campo(v, "city"),
        uf: campo(v, "state").to_ascii_uppercase(),
    }
}

/// O `erro` do ViaCEP para CEP que nao existe: `true`, ou o texto `"true"` (as duas formas ja' foram vistas).
fn viacep_disse_que_nao(v: &Value) -> bool {
    match v.get("erro") {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s.trim().eq_ignore_ascii_case("true"),
        _ => false,
    }
}

/// A BrasilAPI marca o "nao achei" de verdade com `type: not_found`; o 404 com outro tipo e' falha dos servicos
/// que ela consulta (o de CEP devolve `service_error` ate' para CEP que nao existe).
fn brasilapi_disse_que_nao(v: Option<&Value>) -> bool {
    v.and_then(|v| v.get("type"))
        .and_then(Value::as_str)
        .is_some_and(|t| t == "not_found")
}

fn empresa_confere(e: &EmpresaConsultada, chave: &str) -> bool {
    !e.razao_social.is_empty() && documento::normalizar(&e.cnpj) == chave
}

fn endereco_confere(e: &EnderecoConsultado, chave: &str, uf: Option<&str>) -> bool {
    !e.cidade.is_empty()
        && !e.uf.is_empty()
        && (e.cep.is_empty() || e.cep == chave)
        && uf.is_none_or(|u| u == e.uf)
}

/// Le a resposta de um servico. `None` = o servico nao respondeu (rede, tempo, recusa da rede segura).
pub fn ler(provedor: Provedor, resposta: Option<&Resposta>, p: &Pergunta) -> Leitura {
    let Some(r) = resposta else {
        return Leitura::Caiu;
    };
    if r.status == 429 {
        return Leitura::Limite;
    }
    let corpo = r.corpo.as_ref();
    match (provedor, r.status) {
        (Provedor::BrasilApiCnpj | Provedor::OpenCnpj, 200) => {
            let Some(v) = corpo.filter(|v| v.is_object()) else {
                return Leitura::Caiu;
            };
            let mut e = if provedor == Provedor::OpenCnpj {
                empresa_opencnpj(v)
            } else {
                empresa_brasilapi(v)
            };
            if !empresa_confere(&e, &p.chave) {
                return Leitura::Caiu;
            }
            e.cnpj = p.chave.clone();
            Leitura::Empresa(e)
        }
        (Provedor::BrasilApiCnpj | Provedor::BrasilApiCep, 404)
            if brasilapi_disse_que_nao(corpo) =>
        {
            Leitura::NaoExiste
        }
        (Provedor::OpenCnpj, 404) => Leitura::NaoExiste,
        (Provedor::ViaCep | Provedor::BrasilApiCep, 200) => {
            let Some(v) = corpo.filter(|v| v.is_object()) else {
                return Leitura::Caiu;
            };
            if provedor == Provedor::ViaCep && viacep_disse_que_nao(v) {
                return Leitura::NaoExiste;
            }
            let mut e = if provedor == Provedor::ViaCep {
                endereco_viacep(v)
            } else {
                endereco_brasilapi(v)
            };
            if !endereco_confere(&e, &p.chave, p.uf) {
                return Leitura::Caiu;
            }
            e.cep = p.chave.clone();
            Leitura::Endereco(e)
        }
        _ => Leitura::Caiu,
    }
}

/// A decisao: achou se algum achou; senao "limite" se algum pediu para esperar; "nao existe" so' se TODOS os
/// perguntados disseram que nao existe; o resto e' "indisponivel".
pub fn decidir(leituras: &[Leitura]) -> Situacao {
    if leituras.iter().any(Leitura::achou) {
        Situacao::Ok
    } else if leituras.contains(&Leitura::Limite) {
        Situacao::Limite
    } else if !leituras.is_empty() && leituras.iter().all(|l| *l == Leitura::NaoExiste) {
        Situacao::NaoEncontrado
    } else {
        Situacao::Indisponivel
    }
}

/// Apaga da memoria as consultas vencidas: o CNPJ do empresario individual leva o nome da pessoa. Devolve quantas.
pub async fn limpar_vencidas(b: &Banco, agora: OffsetDateTime) -> Resultado<u64> {
    limpar_vencidas_em(&mut *b.pool().acquire().await?, agora).await
}

async fn limpar_vencidas_em(c: &mut SqliteConnection, agora: OffsetDateTime) -> Resultado<u64> {
    Ok(
        sqlx::query("DELETE FROM consulta_cache WHERE valido_ate <= ?")
            .bind(tempo::texto(agora))
            .execute(c)
            .await?
            .rows_affected(),
    )
}

async fn guardar(
    b: &Banco,
    assunto: Assunto,
    chave: &str,
    situacao: Situacao,
    dados: &str,
    provedor: &str,
    agora: OffsetDateTime,
) -> Resultado<()> {
    let dias = match situacao {
        Situacao::Ok => DIAS_ACHOU,
        Situacao::NaoEncontrado => DIAS_NAO_EXISTE,
        Situacao::Limite | Situacao::Indisponivel => return Ok(()),
    };
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    limpar_vencidas_em(&mut tx, agora).await?;
    sqlx::query(
        "INSERT INTO consulta_cache (assunto, chave, situacao, dados, provedor, consultado_em, valido_ate)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (assunto, chave) DO UPDATE SET situacao = excluded.situacao, dados = excluded.dados,
             provedor = excluded.provedor, consultado_em = excluded.consultado_em, valido_ate = excluded.valido_ate",
    )
    .bind(assunto.codigo())
    .bind(chave)
    .bind(situacao.codigo())
    .bind(dados)
    .bind(provedor)
    .bind(tempo::texto(agora))
    .bind(tempo::texto(agora + Duration::days(dias)))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// O resultado do CNPJ pelas leituras (na ordem em que a borda perguntou), sem guardar (o Testar).
pub fn resultado_cnpj(leituras: &[(Provedor, Leitura)]) -> ConsultaCnpj {
    let so: Vec<Leitura> = leituras.iter().map(|(_, l)| l.clone()).collect();
    let achado = leituras.iter().find_map(|(p, l)| match l {
        Leitura::Empresa(e) => Some((*p, e.clone())),
        _ => None,
    });
    ConsultaCnpj {
        situacao: decidir(&so),
        provedor: achado
            .as_ref()
            .map(|(p, _)| p.codigo().to_string())
            .unwrap_or_default(),
        empresa: achado.map(|(_, e)| e),
        do_cache: false,
    }
}

/// O resultado do CEP pelas leituras, sem guardar (o Testar).
pub fn resultado_cep(leituras: &[(Provedor, Leitura)]) -> ConsultaCep {
    let so: Vec<Leitura> = leituras.iter().map(|(_, l)| l.clone()).collect();
    let achado = leituras.iter().find_map(|(p, l)| match l {
        Leitura::Endereco(e) => Some((*p, e.clone())),
        _ => None,
    });
    ConsultaCep {
        situacao: decidir(&so),
        provedor: achado
            .as_ref()
            .map(|(p, _)| p.codigo().to_string())
            .unwrap_or_default(),
        endereco: achado.map(|(_, e)| e),
        do_cache: false,
    }
}

/// Decide o CNPJ pelas leituras e guarda o que vale guardar.
pub async fn concluir_cnpj(
    b: &Banco,
    p: &Pergunta,
    leituras: &[(Provedor, Leitura)],
    agora: OffsetDateTime,
) -> Resultado<ConsultaCnpj> {
    let r = resultado_cnpj(leituras);
    let dados = match &r.empresa {
        Some(e) => serde_json::to_string(e)?,
        None => "{}".into(),
    };
    guardar(
        b,
        Assunto::Cnpj,
        &p.chave,
        r.situacao,
        &dados,
        &r.provedor,
        agora,
    )
    .await?;
    Ok(r)
}

/// Decide o CEP pelas leituras e guarda o que vale guardar.
pub async fn concluir_cep(
    b: &Banco,
    p: &Pergunta,
    leituras: &[(Provedor, Leitura)],
    agora: OffsetDateTime,
) -> Resultado<ConsultaCep> {
    let r = resultado_cep(leituras);
    let dados = match &r.endereco {
        Some(e) => serde_json::to_string(e)?,
        None => "{}".into(),
    };
    guardar(
        b,
        Assunto::Cep,
        &p.chave,
        r.situacao,
        &dados,
        &r.provedor,
        agora,
    )
    .await?;
    Ok(r)
}
