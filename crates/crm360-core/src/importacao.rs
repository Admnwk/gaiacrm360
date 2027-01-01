// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Importacao de planilha (CSV) e exportacao das pessoas.
//!
//! Regras:
//! * o arquivo e' lido como vem do Excel no Brasil: UTF-8 (com ou sem BOM), Windows-1252 ou UTF-16 com BOM;
//!   separador `;`, `,` ou TAB (achado pela coerencia das linhas, ou pela linha `sep=` do Excel); aspas e quebra de
//!   linha dentro do campo; ate' [`BYTES_MAX`] bytes, [`LINHAS_MAX`] linhas e [`COLUNAS_MAX`] colunas;
//! * cada coluna vira um campo da ficha pelo cabecalho (sem acento, sem maiuscula, por sinonimo); "contato" nao e'
//!   nome (a coluna "Contato" costuma ter o telefone); a pessoa pode trocar o campo de qualquer coluna;
//! * simular e importar sao a MESMA conta: as duas rodam numa transacao com as regras do cadastro; simular desfaz no
//!   fim, importar confirma. A linha boa vira ficha; a que repete documento, telefone (com ou sem o nono digito) ou
//!   e-mail de uma ficha viva, ou de uma linha de cima do proprio arquivo, fica de fora como duplicada; a com campo
//!   invalido fica de fora como erro. Erro de banco desfaz tudo (nada entra pela metade);
//! * cada importacao e' um lote (arquivo, hash, contagens, mapa, quem e quando); as fichas apontam para ele. O mesmo
//!   arquivo de novo e' avisado. Desfazer exclui (logicamente) as fichas do lote sem movimento depois da importacao
//!   (negocio, tarefa, nota, edicao, entrada juntada, vinculo); as com movimento ficam e sao listadas;
//! * a coluna pode ir para um campo customizado da ficha (pelo rotulo, pela chave ou por `campo:<chave>` no
//!   cabecalho, depois dos campos fixos); o valor e' conferido pelo tipo e o obrigatorio vale na coluna mapeada
//!   (celula vazia = erro na linha); o campo que nao veio fica pendente. O lote guarda `campo:<chave>` no mapa;
//! * importado nao tem consentimento presumido (a planilha nao prova consentimento);
//! * a exportacao neutraliza celula que o Excel leria como formula (`= @ + -`, TAB, CR, inclusive as formas de
//!   largura total) com um apostrofo na frente; telefone so' de digitos e sinais (`+55 34 ...`) nao e' formula e fica.
//!   Os campos customizados ativos da ficha vem depois das colunas fixas, com o rotulo no cabecalho (ou
//!   `campo:<chave>`, se o rotulo seria lido como campo fixo).

use std::collections::{HashMap, VecDeque};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_tipos::erro::ErroCampo;
use crm360_tipos::importacao::{
    AcaoLinha, CampoPlanilha, Desfeita, FichaMantida, Importacao, LinhaSimulada, PedidoImportacao,
    Simulacao,
};
use crm360_tipos::pessoa::{Contato, Endereco, Estagio, PessoaEntrada, TipoContato, TipoPessoa};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Row, SqliteConnection};
use time::OffsetDateTime;

use crate::banco::Banco;
use crate::campo::{self, Obrigatorio};
use crate::erro::{Erro, Resultado};
use crate::evento::{self, tipo, Autor, Novo, Origem};
use crate::mensagens::{texto as mensagem, Codigo, Idioma};
use crate::{acaso, documento, pessoa, tempo, texto, titular};
use crm360_tipos::campo::TipoCampo;

/// O maior arquivo, em bytes.
pub const BYTES_MAX: usize = 10 * 1024 * 1024;
/// O maior numero de linhas com dado.
pub const LINHAS_MAX: usize = 20_000;
/// O maior numero de colunas.
pub const COLUNAS_MAX: usize = 60;
/// Quantas linhas "viram ficha" a simulacao mostra (as duplicadas e as com erro vem todas).
pub const AMOSTRA: usize = 20;

// ------------------------------------------------------------------ ler o arquivo

/// O arquivo lido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planilha {
    /// Como o texto foi lido.
    pub codificacao: &'static str,
    /// O separador.
    pub separador: char,
    /// O cabecalho.
    pub cabecalho: Vec<String>,
    /// As linhas com dado e o numero de cada uma no arquivo (o cabecalho e' a 1).
    pub linhas: Vec<(i64, Vec<String>)>,
}

/// Windows-1252 de 0x80 a 0x9F (o resto do byte alto e' igual ao Latin-1).
const CP1252: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

/// O texto do arquivo e a codificacao. UTF-16 so' com BOM; sem BOM, UTF-8 se for valido, senao Windows-1252.
pub fn decodificar(bytes: &[u8]) -> Result<(String, &'static str), Codigo> {
    if bytes.starts_with(b"PK\x03\x04") {
        return Err("importacao.xlsx");
    }
    let utf16 = |b: &[u8], le: bool| -> Option<String> {
        let (pares, sobra) = b.as_chunks::<2>();
        if !sobra.is_empty() {
            return None;
        }
        let unidades: Vec<u16> = pares
            .iter()
            .map(|p| {
                if le {
                    u16::from_le_bytes(*p)
                } else {
                    u16::from_be_bytes(*p)
                }
            })
            .collect();
        String::from_utf16(&unidades).ok()
    };
    let (texto, codificacao) = if let Some(r) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        (
            String::from_utf8(r.to_vec()).map_err(|_| "importacao.nao_e_texto")?,
            "utf-8",
        )
    } else if let Some(r) = bytes.strip_prefix(b"\xFF\xFE") {
        (utf16(r, true).ok_or("importacao.nao_e_texto")?, "utf-16")
    } else if let Some(r) = bytes.strip_prefix(b"\xFE\xFF") {
        (utf16(r, false).ok_or("importacao.nao_e_texto")?, "utf-16")
    } else if let Ok(t) = std::str::from_utf8(bytes) {
        (t.to_string(), "utf-8")
    } else {
        let t: String = bytes
            .iter()
            .map(|b| match *b {
                0x80..=0x9F => CP1252[usize::from(*b - 0x80)],
                b => char::from(b),
            })
            .collect();
        (t, "windows-1252")
    };
    // binario disfarcado (imagem, PDF): caractere de controle que planilha de texto nao tem
    if texto
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err("importacao.nao_e_texto");
    }
    Ok((texto, codificacao))
}

/// Os registros do texto CSV com o separador: aspas protegem separador e quebra de linha, `""` dentro das aspas e'
/// uma aspa.
pub fn registros(texto: &str, sep: char) -> Vec<Vec<String>> {
    separar(texto, sep).0
}

/// Os registros, e se ha' aspas que nao fecham: o texto acabou dentro delas, ou a que fechou nao termina a celula (era
/// a que abre outra, linhas abaixo). Nos dois casos as linhas do meio viram parte de uma celula so'.
fn separar(texto: &str, sep: char) -> (Vec<Vec<String>>, bool) {
    let mut regs = Vec::new();
    let mut reg = Vec::new();
    let mut campo = String::new();
    let mut aspas = false;
    let mut ruins = false;
    let mut cs = texto.chars().peekable();
    while let Some(c) = cs.next() {
        if aspas {
            if c == '"' {
                if cs.peek() == Some(&'"') {
                    campo.push('"');
                    cs.next();
                } else {
                    aspas = false;
                    let segue = cs.clone().find(|c| *c == sep || !matches!(c, ' ' | '\t'));
                    ruins |= segue.is_some_and(|c| c != sep && c != '\r' && c != '\n');
                }
            } else {
                campo.push(c);
            }
        } else if c == '"' && campo.is_empty() {
            aspas = true;
        } else if c == sep {
            reg.push(std::mem::take(&mut campo));
        } else if c == '\r' || c == '\n' {
            if c == '\r' && cs.peek() == Some(&'\n') {
                cs.next();
            }
            reg.push(std::mem::take(&mut campo));
            regs.push(std::mem::take(&mut reg));
        } else {
            campo.push(c);
        }
    }
    if !campo.is_empty() || !reg.is_empty() {
        reg.push(campo);
        regs.push(reg);
    }
    (regs, aspas || ruins)
}

/// A primeira linha e o resto, com qualquer quebra (`\n`, `\r\n` ou so' `\r`).
fn primeira_linha(texto: &str) -> (&str, &str) {
    match texto.find(['\r', '\n']) {
        None => (texto, ""),
        Some(i) => {
            let resto = &texto[i..];
            let quebra = if resto.starts_with("\r\n") { 2 } else { 1 };
            (&texto[..i], &resto[quebra..])
        }
    }
}

/// O separador: o da linha `sep=` do Excel, ou, entre `;`, `,` e TAB, o que deixa mais linhas com o mesmo numero
/// de colunas do cabecalho (mais de uma). Empate: `;` (o do Excel no Brasil), depois `,`, depois TAB.
pub fn separador(texto: &str) -> (char, bool) {
    let primeira = primeira_linha(texto).0.trim();
    if primeira.len() == 5 && primeira.to_ascii_lowercase().starts_with("sep=") {
        if let Some(c) = primeira.chars().nth(4) {
            return (c, true);
        }
    }
    // amostra: o comeco do arquivo basta e deixa a deteccao barata em arquivo grande
    let fim = texto
        .char_indices()
        .nth(64 * 1024)
        .map_or(texto.len(), |(i, _)| i);
    let amostra = &texto[..fim];
    let mut melhor = (';', 0usize);
    for sep in [';', ',', '\t'] {
        let regs = registros(amostra, sep);
        let Some(cab) = regs.iter().find(|r| r.iter().any(|c| !c.trim().is_empty())) else {
            continue;
        };
        let n = cab.len();
        if n < 2 {
            continue;
        }
        let iguais = regs.iter().take(50).filter(|r| r.len() == n).count();
        if iguais > melhor.1 {
            melhor = (sep, iguais);
        }
    }
    (melhor.0, false)
}

/// O arquivo inteiro: decodificado, separado, cabecalho e linhas com dado.
pub fn ler(bytes: &[u8]) -> Result<Planilha, Codigo> {
    if bytes.is_empty() {
        return Err("importacao.vazio");
    }
    if bytes.len() > BYTES_MAX {
        return Err("importacao.grande");
    }
    let (texto, codificacao) = decodificar(bytes)?;
    let (separador, com_sep) = separador(&texto);
    let corpo = if com_sep {
        primeira_linha(&texto).1
    } else {
        texto.as_str()
    };
    let (regs, aspas_ruins) = separar(corpo, separador);
    if aspas_ruins {
        return Err("importacao.aspas_abertas");
    }
    let mut regs = regs.into_iter();
    let vazia = |r: &Vec<String>| r.iter().all(|c| c.trim().is_empty());
    // o numero da linha conta os registros (um campo com quebra de linha conta como uma)
    let mut n: i64 = if com_sep { 1 } else { 0 };
    let cabecalho = loop {
        n += 1;
        match regs.next() {
            None => return Err("importacao.vazio"),
            Some(r) if vazia(&r) => continue,
            Some(r) => break r,
        }
    };
    if cabecalho.len() > COLUNAS_MAX {
        return Err("importacao.colunas_demais");
    }
    let cabecalho: Vec<String> = cabecalho
        .into_iter()
        .map(|c| texto::espacos_simples(&c))
        .collect();
    let mut linhas = Vec::new();
    for r in regs {
        n += 1;
        if vazia(&r) {
            continue;
        }
        if linhas.len() == LINHAS_MAX {
            return Err("importacao.linhas_demais");
        }
        linhas.push((n, r));
    }
    if linhas.is_empty() {
        return Err("importacao.sem_linhas");
    }
    Ok(Planilha {
        codificacao,
        separador,
        cabecalho,
        linhas,
    })
}

// ------------------------------------------------------------------ mapa

/// Sinonimos do cabecalho (ja' sem acento, minusculos, so' letras e digitos separados por espaco).
const SINONIMOS: &[(CampoPlanilha, &[&str])] = &[
    (
        CampoPlanilha::Nome,
        &[
            "nome",
            "nome completo",
            "cliente",
            "nome do cliente",
            "razao social",
            "name",
            "full name",
        ],
    ),
    (
        CampoPlanilha::Fantasia,
        &["fantasia", "nome fantasia", "apelido"],
    ),
    (
        CampoPlanilha::Documento,
        &[
            "cpf",
            "cnpj",
            "cpf cnpj",
            "cnpj cpf",
            "cpf ou cnpj",
            "documento",
            "doc",
        ],
    ),
    (
        CampoPlanilha::Telefone,
        &[
            "telefone",
            "fone",
            "tel",
            "telefone fixo",
            "celular",
            "telefone 1",
            "phone",
        ],
    ),
    (
        CampoPlanilha::Whatsapp,
        &["whatsapp", "whats", "zap", "wpp"],
    ),
    (CampoPlanilha::Email, &["email", "e mail", "mail"]),
    (
        CampoPlanilha::Nascimento,
        &[
            "nascimento",
            "data de nascimento",
            "data nascimento",
            "aniversario",
            "fundacao",
        ],
    ),
    (CampoPlanilha::Cep, &["cep"]),
    (
        CampoPlanilha::Logradouro,
        &["endereco", "logradouro", "rua"],
    ),
    (CampoPlanilha::Numero, &["numero", "n", "nro"]),
    (CampoPlanilha::Complemento, &["complemento"]),
    (CampoPlanilha::Bairro, &["bairro"]),
    (CampoPlanilha::Cidade, &["cidade", "municipio"]),
    (CampoPlanilha::Uf, &["uf", "estado"]),
    (
        CampoPlanilha::Etiquetas,
        &["etiquetas", "etiqueta", "tags", "tag", "grupo"],
    ),
    (CampoPlanilha::Origem, &["origem", "fonte", "canal"]),
    (
        CampoPlanilha::Observacao,
        &["observacao", "observacoes", "obs", "nota", "notas"],
    ),
];

fn cabecalho_comparavel(c: &str) -> String {
    let t: String = texto::comparavel(c)
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    texto::espacos_simples(&t)
}

/// O campo de cada coluna pelo cabecalho; cada campo vai para a primeira coluna que o pede.
pub fn sugerir_mapa(cabecalho: &[String]) -> Vec<Option<CampoPlanilha>> {
    let mut usados = Vec::new();
    cabecalho
        .iter()
        .map(|c| {
            let c = cabecalho_comparavel(c);
            let campo = SINONIMOS
                .iter()
                .find(|(_, ss)| ss.contains(&c.as_str()))
                .map(|(campo, _)| *campo)
                .filter(|campo| !usados.contains(campo));
            if let Some(x) = campo {
                usados.push(x);
            }
            campo
        })
        .collect()
}

/// O cabecalho de um campo customizado na planilha: o rotulo, ou `campo:<chave>` quando o rotulo seria lido como
/// um campo fixo (sinonimo ou cabecalho da exportacao).
fn cabecalho_do_campo(chave: &str, rotulo: &str) -> String {
    let r = cabecalho_comparavel(rotulo);
    let fixo = SINONIMOS.iter().any(|(_, ss)| ss.contains(&r.as_str()))
        || CABECALHO.iter().any(|c| cabecalho_comparavel(c) == r);
    if fixo {
        format!("campo:{chave}")
    } else {
        rotulo.to_string()
    }
}

/// O campo customizado de cada coluna que o campo fixo nao pegou: pelo rotulo, pela chave ou por `campo:<chave>`
/// (sem diferenciar acento nem maiuscula). Cada campo vai para a primeira coluna que o pede.
fn sugerir_campos(
    cabecalho: &[String],
    mapa: &[Option<CampoPlanilha>],
    campos: &[(i64, String, String, TipoCampo)],
) -> Vec<Option<String>> {
    let mut usados: Vec<&str> = Vec::new();
    cabecalho
        .iter()
        .zip(mapa)
        .map(|(c, fixo)| {
            if fixo.is_some() {
                return None;
            }
            let c = cabecalho_comparavel(c);
            let achado = campos.iter().find(|(_, chave, rotulo, _)| {
                let k = cabecalho_comparavel(chave);
                !usados.contains(&chave.as_str())
                    && (c == cabecalho_comparavel(rotulo) || c == k || c == format!("campo {k}"))
            })?;
            usados.push(&achado.1);
            Some(achado.1.clone())
        })
        .collect()
}

// ------------------------------------------------------------------ a linha vira ficha

/// `dd/mm/aaaa` (ou `d/m/aaaa`) vira `aaaa-mm-dd`; o resto passa como veio (o cadastro confere).
fn data_iso(t: &str) -> String {
    let t = t.trim();
    let partes: Vec<&str> = t.split('/').collect();
    match partes.as_slice() {
        [d, m, a]
            if a.len() == 4
                && [d, m, a]
                    .iter()
                    .all(|p| p.bytes().all(|b| b.is_ascii_digit())) =>
        {
            format!("{a}-{m:0>2}-{d:0>2}")
        }
        _ => t.to_string(),
    }
}

fn entrada_da_linha(
    b: &Banco,
    celulas: &[String],
    mapa: &[Option<CampoPlanilha>],
    campos: &[Option<String>],
    origem_padrao: &str,
    responsavel: Option<i64>,
) -> PessoaEntrada {
    // a coluna mapeada vai sempre, vazia ou nao: vazia no obrigatorio e' erro na linha
    let customizados = campos
        .iter()
        .enumerate()
        .filter_map(|(i, k)| {
            let v = celulas
                .get(i)
                .map(|v| v.trim().to_string())
                .unwrap_or_default();
            k.clone().map(|k| (k, v))
        })
        .collect();
    let valor = |campo: CampoPlanilha| -> String {
        mapa.iter()
            .position(|m| *m == Some(campo))
            .and_then(|i| celulas.get(i))
            .map(|v| v.trim().to_string())
            .unwrap_or_default()
    };
    let pais = b.pais();
    let doc = valor(CampoPlanilha::Documento);
    let tipo = if documento::normalizar(&doc).len() == 14 {
        TipoPessoa::Juridica
    } else {
        TipoPessoa::Fisica
    };
    let mut contatos: Vec<Contato> = Vec::new();
    let contato = |tipo, valor: String| Contato {
        id: None,
        tipo,
        valor,
        rotulo: String::new(),
        principal: false,
    };
    let zap = valor(CampoPlanilha::Whatsapp);
    let zap_chave = pais.telefone_chave(&zap);
    let fone = valor(CampoPlanilha::Telefone);
    if !fone.is_empty() {
        let chave = pais.telefone_chave(&fone);
        // o mesmo numero nas duas colunas vira um contato so' (o WhatsApp)
        if chave.is_none() || chave != zap_chave {
            let t = if chave.as_deref().is_some_and(|k| pais.celular(k)) {
                TipoContato::Whatsapp
            } else {
                TipoContato::Telefone
            };
            contatos.push(contato(t, fone));
        }
    }
    if !zap.is_empty() {
        contatos.push(contato(TipoContato::Whatsapp, zap));
    }
    let email = valor(CampoPlanilha::Email);
    if !email.is_empty() {
        contatos.push(contato(TipoContato::Email, email));
    }
    let endereco = Endereco {
        id: None,
        rotulo: String::new(),
        cep: valor(CampoPlanilha::Cep),
        logradouro: valor(CampoPlanilha::Logradouro),
        numero: valor(CampoPlanilha::Numero),
        complemento: valor(CampoPlanilha::Complemento),
        bairro: valor(CampoPlanilha::Bairro),
        cidade: valor(CampoPlanilha::Cidade),
        uf: valor(CampoPlanilha::Uf),
        principal: true,
    };
    let tags = valor(CampoPlanilha::Etiquetas)
        .split([';', ',', '|'])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(String::from)
        .collect();
    let origem = match valor(CampoPlanilha::Origem) {
        o if o.is_empty() => origem_padrao.to_string(),
        o => o,
    };
    PessoaEntrada {
        tipo,
        nome: valor(CampoPlanilha::Nome),
        fantasia: valor(CampoPlanilha::Fantasia),
        documento: doc,
        nascimento: data_iso(&valor(CampoPlanilha::Nascimento)),
        estagio: Estagio::Interessado,
        origem: origem.chars().take(100).collect(),
        responsavel_id: responsavel,
        observacao: valor(CampoPlanilha::Observacao),
        contatos,
        enderecos: vec![endereco],
        tags,
        ignorar_parecidas: true,
        campos: customizados,
        ..PessoaEntrada::default()
    }
}

/// As chaves que dizem "e' a mesma pessoa": documento e contatos (telefone com o nono digito, e-mail minusculo).
fn chaves(b: &Banco, e: &PessoaEntrada) -> (String, Vec<(String, TipoContato)>) {
    let pais = b.pais();
    let doc = documento::normalizar(&e.documento);
    let contatos = e
        .contatos
        .iter()
        .filter_map(|c| {
            let k = match c.tipo {
                TipoContato::Telefone | TipoContato::Whatsapp => pais.telefone_chave(&c.valor),
                TipoContato::Email => pais.email_chave(&c.valor),
                TipoContato::Site | TipoContato::Rede => None,
            };
            k.map(|k| (k, c.tipo))
        })
        .collect();
    (doc, contatos)
}

fn hash_hex(bytes: &[u8]) -> String {
    acaso::hex(&Sha256::digest(bytes))
}

/// O pedido conferido: os bytes, a planilha, o campo fixo e o campo customizado de cada coluna.
struct Lido {
    bytes: Vec<u8>,
    planilha: Planilha,
    mapa: Vec<Option<CampoPlanilha>>,
    campos: Vec<Option<String>>,
}

async fn ler_pedido(c: &mut SqliteConnection, p: &PedidoImportacao) -> Resultado<Lido> {
    // base64 de 10 MB = 13,4 MB de texto
    if p.conteudo.len() > BYTES_MAX / 3 * 4 + 4 {
        return Err(Erro::campo("conteudo", "importacao.grande"));
    }
    let bytes = BASE64
        .decode(p.conteudo.trim())
        .map_err(|_| Erro::campo("conteudo", "importacao.nao_e_texto"))?;
    let planilha = ler(&bytes).map_err(|c| Erro::campo("conteudo", c))?;
    let n = planilha.cabecalho.len();
    let mapa = match &p.mapa {
        None => sugerir_mapa(&planilha.cabecalho),
        Some(m) => {
            if m.len() != n {
                return Err(Erro::campo("mapa", "importacao.mapa_invalido"));
            }
            m.clone()
        }
    };
    let mut vistos = Vec::new();
    for c in mapa.iter().flatten() {
        if vistos.contains(c) {
            return Err(Erro::campo("mapa", "importacao.campo_repetido"));
        }
        vistos.push(*c);
    }
    let definidos = campo::da_planilha(&mut *c).await?;
    let campos = match (&p.campos, &p.mapa) {
        (None, None) => sugerir_campos(&planilha.cabecalho, &mapa, &definidos),
        (None, Some(_)) => vec![None; n],
        (Some(cs), _) => {
            if cs.len() != n {
                return Err(Erro::campo("campos", "importacao.mapa_invalido"));
            }
            let mut vistos: Vec<&str> = Vec::new();
            for (k, fixo) in cs.iter().zip(&mapa) {
                let Some(k) = k else { continue };
                if fixo.is_some() {
                    return Err(Erro::campo("campos", "importacao.coluna_em_dois"));
                }
                if !definidos.iter().any(|d| &d.1 == k) {
                    return Err(Erro::campo("campos", "campo.desconhecido"));
                }
                if vistos.contains(&k.as_str()) {
                    return Err(Erro::campo("campos", "importacao.campo_repetido"));
                }
                vistos.push(k);
            }
            cs.clone()
        }
    };
    if !mapa.contains(&Some(CampoPlanilha::Nome)) {
        return Err(Erro::campo("mapa", "importacao.sem_nome"));
    }
    Ok(Lido {
        bytes,
        planilha,
        mapa,
        campos,
    })
}

/// A conta de cada linha, dentro da transacao de quem chama. `lote` = grava as fichas, que apontam para ele; sem lote, so'
/// confere (a simulacao): a repetida dentro do arquivo quem acha e' a propria conta, nao o banco.
async fn rodar(
    c: &mut SqliteConnection,
    b: &Banco,
    lido: &Lido,
    autor: &Autor,
    origem_padrao: &str,
    lote: Option<i64>,
) -> Resultado<(Vec<LinhaSimulada>, [i64; 3])> {
    let mut linhas = Vec::new();
    let mut contas = [0i64; 3];
    let mut do_arquivo = fichas_do_arquivo(&mut *c, &hash_hex(&lido.bytes), lote).await?;
    // chave -> linha do arquivo que ja' virou ficha
    let mut vistos: HashMap<String, i64> = HashMap::new();
    for (n, celulas) in &lido.planilha.linhas {
        let e = entrada_da_linha(
            b,
            celulas,
            &lido.mapa,
            &lido.campos,
            origem_padrao,
            autor.usuario_id,
        );
        let nome = texto::espacos_simples(&e.nome);
        let (doc, contatos) = chaves(b, &e);
        let mut minhas: Vec<String> = contatos.iter().map(|(k, _)| k.clone()).collect();
        if !doc.is_empty() {
            minhas.push(format!("doc:{doc}"));
        }
        let mut linha = LinhaSimulada {
            linha: *n,
            nome: nome.clone(),
            acao: AcaoLinha::Criar,
            motivo: String::new(),
            ficha_id: None,
            ficha_nome: String::new(),
            repete_a_linha: None,
            erros: Vec::new(),
        };
        if let Some(acima) = minhas.iter().find_map(|k| vistos.get(k)) {
            linha.acao = AcaoLinha::Duplicada;
            linha.motivo = "importacao.repetida_no_arquivo".into();
            linha.repete_a_linha = Some(*acima);
            contas[1] += 1;
            linhas.push(linha);
            continue;
        }
        // quem pediu a eliminacao nao volta pela planilha
        let chaves_contato: Vec<&str> = contatos.iter().map(|(k, _)| k.as_str()).collect();
        if titular::suprimida(&mut *c, b, &doc, &chaves_contato).await? {
            linha.acao = AcaoLinha::Duplicada;
            linha.motivo = "importacao.titular_suprimido".into();
            contas[1] += 1;
            linhas.push(linha);
            continue;
        }
        let parecidas = pessoa::parecidas_em(&mut *c, &doc, &contatos, None).await?;
        if let Some(p) = parecidas.into_iter().next() {
            // esta ficha e' desta linha: nao responde por um homonimo sem contato
            if let Some(fichas) = do_arquivo.get_mut(&nome) {
                fichas.retain(|id| *id != p.id);
            }
            linha.acao = AcaoLinha::Duplicada;
            linha.motivo = p.motivo;
            linha.ficha_id = Some(p.id);
            linha.ficha_nome = p.nome;
            contas[1] += 1;
            linhas.push(linha);
            continue;
        }
        // sem documento nem contato, quem reconhece a linha e' o arquivo: a ficha que ele ja' criou. O contato que veio e
        // nao vale continua sendo erro da linha
        if minhas.is_empty() && e.documento.trim().is_empty() && e.contatos.is_empty() {
            // uma ficha por linha: o homonimo que nao entrou da outra vez entra agora
            if let Some(id) = do_arquivo.get_mut(&nome).and_then(VecDeque::pop_front) {
                linha.acao = AcaoLinha::Duplicada;
                linha.motivo = "importacao.ja_veio_do_arquivo".into();
                linha.ficha_id = Some(id);
                linha.ficha_nome = nome;
                contas[1] += 1;
                linhas.push(linha);
                continue;
            }
        }
        // o obrigatorio vale na coluna mapeada; o campo que nao veio fica pendente na ficha importada
        let feita = match lote {
            Some(l) => criar_do_lote(&mut *c, b, e, autor, l).await,
            None => pessoa::conferir_nova(&mut *c, b, e, Obrigatorio::Enviados).await,
        };
        match feita {
            Ok(()) => {
                for k in minhas {
                    vistos.insert(k, *n);
                }
                contas[0] += 1;
                if contas[0] as usize <= AMOSTRA {
                    linhas.push(linha);
                }
            }
            Err(Erro::Campos(ps)) => {
                linha.acao = AcaoLinha::Erro;
                linha.erros = ps
                    .into_iter()
                    .map(|p| ErroCampo {
                        mensagem: mensagem(p.codigo, Idioma::PtBr).to_string(),
                        campo: p.campo,
                        codigo: p.codigo.to_string(),
                    })
                    .collect();
                contas[2] += 1;
                linhas.push(linha);
            }
            Err(outro) => return Err(outro),
        }
    }
    Ok((linhas, contas))
}

/// Grava a ficha da linha, apontando para o lote.
async fn criar_do_lote(
    c: &mut SqliteConnection,
    b: &Banco,
    e: PessoaEntrada,
    autor: &Autor,
    lote: i64,
) -> Resultado<()> {
    let g = pessoa::salvar_em(&mut *c, b, None, e, Obrigatorio::Enviados, autor).await?;
    sqlx::query("UPDATE pessoa SET importacao_id = ? WHERE id = ?")
        .bind(lote)
        .bind(g.id)
        .execute(c)
        .await?;
    Ok(())
}

fn origem_padrao(arquivo: &str) -> String {
    let nome = texto::espacos_simples(arquivo);
    if nome.is_empty() {
        "Planilha".into()
    } else {
        format!("Planilha {nome}")
    }
}

/// Nome -> fichas que podem ter vindo de uma linha so' com o nome, nas importacoes anteriores do mesmo arquivo. A desfeita
/// conta: a ficha com movimento fica quando se desfaz. A que nasceu com contato ou documento e ninguem mexeu veio de outra linha; a que ganhou o contato depois
/// (revisao acima de 1) ainda pode ser, e fica por ultimo. Uma leitura so': linha a linha, um arquivo
/// de 20 mil nomes leria as 20 mil fichas a cada uma.
async fn fichas_do_arquivo(
    c: &mut SqliteConnection,
    hash: &str,
    lote: Option<i64>,
) -> Resultado<HashMap<String, VecDeque<i64>>> {
    let v: Vec<(String, i64)> = sqlx::query_as(
        "SELECT nome, id FROM (
             SELECT p.nome, p.id, p.rev,
                    p.documento <> '' OR EXISTS (SELECT 1 FROM pessoa_contato c WHERE c.pessoa_id = p.id) AS com_chave
             FROM importacao i JOIN pessoa p ON p.importacao_id = i.id
             WHERE i.arquivo_hash = ? AND i.id IS NOT ? AND p.excluido_em IS NULL)
         WHERE NOT com_chave OR rev > 1
         ORDER BY com_chave, id",
    )
    .bind(hash)
    .bind(lote)
    .fetch_all(c)
    .await?;
    let mut fichas: HashMap<String, VecDeque<i64>> = HashMap::new();
    for (nome, id) in v {
        fichas.entry(nome).or_default().push_back(id);
    }
    Ok(fichas)
}

async fn ja_importado(c: &mut SqliteConnection, hash: &str) -> Resultado<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT feita_em FROM importacao WHERE arquivo_hash = ? AND desfeita_em IS NULL ORDER BY id DESC LIMIT 1",
    )
    .bind(hash)
    .fetch_optional(c)
    .await?)
}

fn simulacao(
    p: &PedidoImportacao,
    lido: Lido,
    linhas: Vec<LinhaSimulada>,
    contas: [i64; 3],
    ja: Option<String>,
) -> Simulacao {
    let planilha = lido.planilha;
    let junta = |c: &String| c.contains(['\r', '\n']) && c.contains(planilha.separador);
    let juntadas = planilha.linhas.iter().filter(|(_, l)| l.iter().any(junta));
    Simulacao {
        juntadas: juntadas.count() as i64,
        arquivo: p.arquivo.clone(),
        codificacao: planilha.codificacao.into(),
        separador: match planilha.separador {
            '\t' => "TAB".into(),
            c => c.to_string(),
        },
        total: planilha.linhas.len() as i64,
        cabecalho: planilha.cabecalho,
        mapa: lido.mapa,
        campos: lido.campos,
        criar: contas[0],
        duplicadas: contas[1],
        erros: contas[2],
        linhas,
        ja_importado_em: ja,
    }
}

/// Simula: a mesma conta da importacao, so' lendo. Quem grava enquanto isso nao espera.
pub async fn simular(b: &Banco, p: &PedidoImportacao, autor: &Autor) -> Resultado<Simulacao> {
    let mut tx = b.pool().begin().await?;
    let lido = ler_pedido(&mut tx, p).await?;
    let ja = ja_importado(&mut tx, &hash_hex(&lido.bytes)).await?;
    let (linhas, contas) =
        rodar(&mut tx, b, &lido, autor, &origem_padrao(&p.arquivo), None).await?;
    Ok(simulacao(p, lido, linhas, contas, ja))
}

/// Importa as linhas boas numa transacao so' e registra o lote. Devolve o lote e a conta (a mesma da simulacao).
pub async fn importar(
    b: &Banco,
    p: &PedidoImportacao,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<(i64, Simulacao)> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let lido = ler_pedido(&mut tx, p).await?;
    let hash = hash_hex(&lido.bytes);
    let ja = ja_importado(&mut tx, &hash).await?;
    let arquivo: String = texto::espacos_simples(&p.arquivo)
        .chars()
        .take(200)
        .collect();
    let mapa_json: Vec<Option<String>> = lido
        .mapa
        .iter()
        .zip(&lido.campos)
        .map(|(m, k)| match (m, k) {
            (Some(m), _) => Some(m.codigo().to_string()),
            (None, Some(k)) => Some(format!("campo:{k}")),
            (None, None) => None,
        })
        .collect();
    let lote = sqlx::query(
        "INSERT INTO importacao (arquivo, arquivo_hash, linhas, criadas, duplicadas, erros, mapa, feita_em, feita_por)
         VALUES (?, ?, ?, 0, 0, 0, ?, ?, ?)",
    )
    .bind(&arquivo)
    .bind(&hash)
    .bind(lido.planilha.linhas.len() as i64)
    .bind(serde_json::to_string(&mapa_json)?)
    .bind(&em)
    .bind(autor.usuario_id)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    let autor_lote = Autor {
        origem: Origem::Importacao,
        ..*autor
    };
    let (linhas, contas) = rodar(
        &mut tx,
        b,
        &lido,
        &autor_lote,
        &origem_padrao(&arquivo),
        Some(lote),
    )
    .await?;
    sqlx::query("UPDATE importacao SET criadas = ?, duplicadas = ?, erros = ? WHERE id = ?")
        .bind(contas[0])
        .bind(contas[1])
        .bind(contas[2])
        .bind(lote)
        .execute(&mut *tx)
        .await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::IMPORTACAO_FEITA,
            pessoa_id: None,
            alvo: "importacao",
            alvo_id: Some(lote),
            dados: json!({ "arquivo": arquivo, "criadas": contas[0], "duplicadas": contas[1], "erros": contas[2] }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok((lote, simulacao(p, lido, linhas, contas, ja)))
}

// ------------------------------------------------------------------ lotes

const SELECAO_LOTE: &str =
    "SELECT i.id, i.arquivo, i.linhas, i.criadas, i.duplicadas, i.erros, i.feita_em,
        COALESCE(u.nome, '') AS feita_por, i.desfeita_em, i.rev
    FROM importacao i LEFT JOIN usuario u ON u.id = i.feita_por";

fn lote_da_linha(r: &sqlx::sqlite::SqliteRow) -> Importacao {
    Importacao {
        id: r.get(0),
        arquivo: r.get(1),
        linhas: r.get(2),
        criadas: r.get(3),
        duplicadas: r.get(4),
        erros: r.get(5),
        feita_em: r.get(6),
        feita_por: r.get(7),
        desfeita_em: r.get(8),
        rev: r.get(9),
    }
}

/// Os lotes, do mais recente. Todos: o que ficasse de fora da lista nao teria como ser desfeito.
pub async fn lotes(b: &Banco) -> Resultado<Vec<Importacao>> {
    let sql = format!("{SELECAO_LOTE} ORDER BY i.id DESC");
    let linhas = sqlx::query(sqlx::AssertSqlSafe(sql))
        .fetch_all(b.pool())
        .await?;
    Ok(linhas.iter().map(lote_da_linha).collect())
}

/// O lote.
pub async fn lote(b: &Banco, id: i64) -> Resultado<Importacao> {
    let sql = format!("{SELECAO_LOTE} WHERE i.id = ?");
    let r = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(b.pool())
        .await?
        .ok_or(Erro::NaoEncontrado)?;
    Ok(lote_da_linha(&r))
}

/// Desfaz o lote: exclui (logicamente) as fichas dele sem movimento depois da importacao; as outras ficam e voltam
/// na lista. Um lote se desfaz uma vez.
pub async fn desfazer(
    b: &Banco,
    id: i64,
    rev: i64,
    autor: &Autor,
    agora: OffsetDateTime,
) -> Resultado<Desfeita> {
    let em = tempo::texto(agora);
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = sqlx::query("SELECT rev, desfeita_em, arquivo FROM importacao WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erro::NaoEncontrado)?;
    let rev_atual: i64 = atual.get(0);
    let desfeita: Option<String> = atual.get(1);
    let arquivo: String = atual.get(2);
    if desfeita.is_some() {
        return Err(Erro::Conflito("importacao.ja_desfeita"));
    }
    if rev_atual != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    // as listas inteiras, uma vez: perguntar ficha por ficha lia as tabelas todas para cada uma, com a trava na mao. O
    // excluido conta como movimento, e por isso os indices (so' dos ativos) nao servem
    let fichas: Vec<(i64, String, bool)> = sqlx::query_as(
        "SELECT p.id, p.nome,
                p.id IN (SELECT pessoa_id FROM negocio)
                OR p.id IN (SELECT pessoa_id FROM tarefa WHERE pessoa_id IS NOT NULL)
                OR p.id IN (SELECT pessoa_id FROM entrada WHERE pessoa_id IS NOT NULL)
                OR p.id IN (SELECT empresa_id FROM vinculo)
                OR EXISTS (SELECT 1 FROM evento ev WHERE ev.pessoa_id = p.id AND ev.tipo <> 'pessoa.cadastrada')
         FROM pessoa p WHERE p.importacao_id = ? AND p.excluido_em IS NULL ORDER BY p.id",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let mut excluidas = 0;
    let mut mantidas = Vec::new();
    for (p, nome, movimento) in fichas {
        if movimento {
            mantidas.push(FichaMantida { id: p, nome });
            continue;
        }
        sqlx::query(
            "UPDATE pessoa SET excluido_em = ?, rev = rev + 1, atualizado_em = ? WHERE id = ? AND excluido_em IS NULL",
        )
        .bind(&em)
        .bind(&em)
        .bind(p)
        .execute(&mut *tx)
        .await?;
        evento::registrar(
            &mut tx,
            autor,
            &em,
            Novo::de_pessoa(tipo::PESSOA_EXCLUIDA, p, json!({ "importacao_id": id })),
        )
        .await?;
        excluidas += 1;
    }
    let r = sqlx::query(
        "UPDATE importacao SET desfeita_em = ?, desfeita_por = ?, rev = rev + 1
         WHERE id = ? AND rev = ? AND desfeita_em IS NULL",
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
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::IMPORTACAO_DESFEITA,
            pessoa_id: None,
            alvo: "importacao",
            alvo_id: Some(id),
            dados: json!({ "arquivo": arquivo, "excluidas": excluidas, "mantidas": mantidas.len() }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Desfeita {
        excluidas,
        mantidas,
    })
}

// ------------------------------------------------------------------ exportar

/// A celula pronta para o CSV: o que o Excel leria como formula ganha um apostrofo na frente; separador, aspas e
/// quebra de linha vao entre aspas.
pub fn celula(valor: &str) -> String {
    let v = valor.replace(['\r', '\n'], " ");
    let so_numero = |t: &str| {
        t.chars()
            .all(|c| c.is_ascii_digit() || " +-().".contains(c))
    };
    let perigoso = match v.chars().next() {
        Some('\t' | '\r') => true,
        _ => match v.trim_start().chars().next() {
            Some('=' | '@' | '\u{FF1D}' | '\u{FF20}') => true,
            Some('+' | '-' | '\u{FF0B}' | '\u{FF0D}') => !so_numero(v.trim()),
            _ => false,
        },
    };
    let v = if perigoso { format!("'{v}") } else { v };
    if v.contains([';', '"']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

/// O cabecalho fixo da exportacao.
const CABECALHO: [&str; 18] = [
    "Nome",
    "Tipo",
    "CPF/CNPJ",
    "Telefone",
    "WhatsApp",
    "E-mail",
    "CEP",
    "Endereço",
    "Número",
    "Complemento",
    "Bairro",
    "Cidade",
    "UF",
    "Estágio",
    "Etiquetas",
    "Origem",
    "Responsável",
    "Criado em",
];

/// As pessoas vivas em CSV (`;`, UTF-8 com BOM, como o Excel no Brasil abre), com o contato principal de cada tipo,
/// o endereco principal e, depois, os campos customizados ativos da ficha. Os nomes das colunas voltam pela
/// importacao. Grava o evento na trilha.
pub async fn exportar(b: &Banco, autor: &Autor, agora: OffsetDateTime) -> Resultado<String> {
    let em = tempo::texto(agora);
    let mut c = b.pool().acquire().await?;
    let campos = campo::da_planilha(&mut c).await?;
    let valores = campo::valores_da_planilha(&mut c, &campos).await?;
    let linhas = sqlx::query(
        "SELECT p.nome, p.tipo, p.documento,
            COALESCE((SELECT valor FROM pessoa_contato c WHERE c.pessoa_id = p.id AND c.tipo = 'telefone'
                      ORDER BY c.principal DESC, c.id LIMIT 1), ''),
            COALESCE((SELECT valor FROM pessoa_contato c WHERE c.pessoa_id = p.id AND c.tipo = 'whatsapp'
                      ORDER BY c.principal DESC, c.id LIMIT 1), ''),
            COALESCE((SELECT valor FROM pessoa_contato c WHERE c.pessoa_id = p.id AND c.tipo = 'email'
                      ORDER BY c.principal DESC, c.id LIMIT 1), ''),
            COALESCE(e.cep, ''), COALESCE(e.logradouro, ''), COALESCE(e.numero, ''), COALESCE(e.complemento, ''),
            COALESCE(e.bairro, ''), COALESCE(e.cidade, ''), COALESCE(e.uf, ''),
            p.estagio,
            COALESCE((SELECT group_concat(tag, ', ') FROM (SELECT tag FROM pessoa_tag t WHERE t.pessoa_id = p.id
                      ORDER BY tag)), ''),
            p.origem, COALESCE(u.nome, ''), p.criado_em, p.id
         FROM pessoa p
         LEFT JOIN pessoa_endereco e ON e.id = (SELECT x.id FROM pessoa_endereco x WHERE x.pessoa_id = p.id
                                                ORDER BY x.principal DESC, x.id LIMIT 1)
         LEFT JOIN usuario u ON u.id = p.responsavel_id
         WHERE p.excluido_em IS NULL AND p.exemplo = 0
         ORDER BY p.nome_busca, p.id",
    )
    .fetch_all(&mut *c)
    .await?;
    let mut cabecalho: Vec<String> = CABECALHO.iter().map(|c| c.to_string()).collect();
    cabecalho.extend(
        campos
            .iter()
            .map(|(_, chave, rotulo, _)| celula(&cabecalho_do_campo(chave, rotulo))),
    );
    let mut s = String::from("\u{FEFF}");
    s.push_str(&cabecalho.join(";"));
    s.push_str("\r\n");
    let nada = std::collections::BTreeMap::new();
    for r in &linhas {
        let mut celulas: Vec<String> = (0..18)
            .map(|i| {
                let v: String = r.get(i);
                let v = match i {
                    1 if v == "pj" => "Jurídica".to_string(),
                    1 => "Física".to_string(),
                    _ => v,
                };
                celula(&v)
            })
            .collect();
        let da_pessoa = valores.get(&r.get::<i64, _>(18)).unwrap_or(&nada);
        celulas.extend(
            campos
                .iter()
                .map(|(id, ..)| celula(da_pessoa.get(id).map_or("", String::as_str))),
        );
        s.push_str(&celulas.join(";"));
        s.push_str("\r\n");
    }
    evento::registrar(
        &mut c,
        autor,
        &em,
        Novo {
            tipo: tipo::PESSOAS_EXPORTADAS,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "linhas": linhas.len(), "campos": campos.len() }),
        },
    )
    .await?;
    Ok(s)
}
