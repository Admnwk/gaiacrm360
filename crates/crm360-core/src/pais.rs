// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Regra de pais, num ponto so': documento, telefone, e-mail, CEP e UF.
//!
//! O resto do nucleo nao sabe que o documento e' CPF ou que o telefone tem DDD: pergunta a um [`RegrasDoPais`].
//! A versao para outro pais e' outra implementacao desta trait, sem mexer no cadastro.
//!
//! Telefone do Brasil, conforme o plano de numeracao da Anatel: DDD de 2 digitos (a lista em [`DDD_EM_USO`]),
//! celular com 9 digitos comecando por 9 e fixo com 8 digitos comecando de 2 a 5. O celular antigo, de 8 digitos
//! comecando de 6 a 9, e' o mesmo numero de hoje sem o nono digito: a chave poe o 9 de volta, para que as duas
//! grafias sejam o mesmo telefone na busca de duplicidade.

use crate::documento;
use crate::mensagens::Codigo;

pub use crm360_tipos::pessoa::TipoPessoa;

/// O que muda de um pais para outro no cadastro de uma pessoa.
///
/// Toda funcao recebe o texto como a pessoa digitou e devolve a forma gravada (ou a chave de comparacao), ou
/// `None`/`Err` quando o valor nao serve. Nenhuma "conserta" um valor errado.
pub trait RegrasDoPais: Send + Sync {
    /// O documento sem mascara, conferido contra o tipo de pessoa. Vazio continua vazio (o documento nao e'
    /// obrigatorio); invalido devolve o codigo da mensagem.
    fn documento_normalizado(&self, tipo: TipoPessoa, texto: &str) -> Result<String, Codigo>;

    /// A chave de comparacao do telefone (a mesma para todas as grafias do mesmo numero), ou `None` se o texto nao
    /// for um telefone.
    fn telefone_chave(&self, texto: &str) -> Option<String>;

    /// O e-mail em minuscula e sem espaco nas pontas, ou `None` se nao tiver forma de e-mail.
    fn email_chave(&self, texto: &str) -> Option<String>;

    /// O codigo postal sem mascara, ou `None` se nao tiver a forma do pais.
    fn cep_normalizado(&self, texto: &str) -> Option<String>;

    /// A sigla do estado em maiuscula, ou `None` se nao existir.
    fn uf_normalizada(&self, texto: &str) -> Option<String>;

    /// O estado a que o codigo postal (ja' normalizado) pertence pela faixa do pais, ou `None` se esta fora de toda
    /// faixa. Pais sem faixa conhecida devolve `None` sempre, e a consulta de endereco fica sem servico.
    fn uf_do_cep(&self, _cep: &str) -> Option<&'static str> {
        None
    }

    /// `true` se a chave de telefone (a de [`RegrasDoPais::telefone_chave`]) e' de celular: o numero que costuma ter
    /// WhatsApp.
    fn celular(&self, chave: &str) -> bool;

    /// O numero do link `wa.me` (so' digitos, com o codigo do pais) a partir da chave de telefone, ou `None` quando a
    /// chave nao abre conversa: numero sem DDD (0800 e afins) e, com `so_celular`, o fixo.
    fn whatsapp(&self, chave: &str, so_celular: bool) -> Option<String>;
}

/// As regras do Brasil.
#[derive(Debug, Clone, Copy, Default)]
pub struct Brasil;

/// DDDs em uso no Brasil (plano de numeracao da Anatel).
pub const DDD_EM_USO: &[u8] = &[
    11, 12, 13, 14, 15, 16, 17, 18, 19, // SP
    21, 22, 24, // RJ
    27, 28, // ES
    31, 32, 33, 34, 35, 37, 38, // MG
    41, 42, 43, 44, 45, 46, // PR
    47, 48, 49, // SC
    51, 53, 54, 55, // RS
    61, // DF
    62, 64, // GO
    63, // TO
    65, 66, // MT
    67, // MS
    68, // AC
    69, // RO
    71, 73, 74, 75, 77, // BA
    79, // SE
    81, 87, // PE
    82, // AL
    83, // PB
    84, // RN
    85, 88, // CE
    86, 89, // PI
    91, 93, 94, // PA
    92, 97, // AM
    95, // RR
    96, // AP
    98, 99, // MA
];

/// As 27 unidades da federacao.
pub const UFS: &[&str] = &[
    "AC", "AL", "AM", "AP", "BA", "CE", "DF", "ES", "GO", "MA", "MG", "MS", "MT", "PA", "PB", "PE",
    "PI", "PR", "RJ", "RN", "RO", "RR", "RS", "SC", "SE", "SP", "TO",
];

/// Faixas de CEP por estado (de, ate, UF), na tabela dos Correios. O Distrito Federal e Goias se alternam em quatro
/// faixas; CEP fora de toda faixa (como `00100000`) nao existe.
pub const FAIXAS_CEP: &[(&str, &str, &str)] = &[
    ("01000000", "19999999", "SP"),
    ("20000000", "28999999", "RJ"),
    ("29000000", "29999999", "ES"),
    ("30000000", "39999999", "MG"),
    ("40000000", "48999999", "BA"),
    ("49000000", "49999999", "SE"),
    ("50000000", "56999999", "PE"),
    ("57000000", "57999999", "AL"),
    ("58000000", "58999999", "PB"),
    ("59000000", "59999999", "RN"),
    ("60000000", "63999999", "CE"),
    ("64000000", "64999999", "PI"),
    ("65000000", "65999999", "MA"),
    ("66000000", "68899999", "PA"),
    ("68900000", "68999999", "AP"),
    ("69000000", "69299999", "AM"),
    ("69300000", "69399999", "RR"),
    ("69400000", "69899999", "AM"),
    ("69900000", "69999999", "AC"),
    ("70000000", "72799999", "DF"),
    ("72800000", "72999999", "GO"),
    ("73000000", "73699999", "DF"),
    ("73700000", "76799999", "GO"),
    ("76800000", "76999999", "RO"),
    ("77000000", "77999999", "TO"),
    ("78000000", "78899999", "MT"),
    ("79000000", "79999999", "MS"),
    ("80000000", "87999999", "PR"),
    ("88000000", "89999999", "SC"),
    ("90000000", "99999999", "RS"),
];

impl RegrasDoPais for Brasil {
    fn documento_normalizado(&self, tipo: TipoPessoa, texto: &str) -> Result<String, Codigo> {
        let doc = documento::normalizar(texto);
        if doc.is_empty() {
            return Ok(doc);
        }
        let ok = match tipo {
            TipoPessoa::Fisica => documento::cpf_valido(&doc),
            TipoPessoa::Juridica => documento::cnpj_valido(&doc),
        };
        match (ok, tipo) {
            (true, _) => Ok(doc),
            (false, TipoPessoa::Fisica) => Err("pessoa.cpf_invalido"),
            (false, TipoPessoa::Juridica) => Err("pessoa.cnpj_invalido"),
        }
    }

    fn telefone_chave(&self, texto: &str) -> Option<String> {
        let texto = texto.trim();
        if !texto
            .chars()
            .all(|c| c.is_ascii_digit() || " +-().".contains(c))
        {
            return None;
        }
        let digitos: String = texto.chars().filter(char::is_ascii_digit).collect();
        if texto.starts_with('+') && !digitos.starts_with("55") {
            // fora do Brasil: o numero internacional inteiro (E.164 tem ate 15 digitos)
            return (8..=15)
                .contains(&digitos.len())
                .then(|| format!("+{digitos}"));
        }
        // "00" e' o prefixo de chamada internacional (o codigo de operadora nunca comeca por 0): 00 + 55 e' o
        // Brasil discado de fora, 00 + outro pais vale como o "+"
        if let Some(fora) = digitos.strip_prefix("00") {
            if fora.starts_with("55") {
                return (fora.len() >= 12).then(|| nacional(fora)).flatten();
            }
            return (8..=15).contains(&fora.len()).then(|| format!("+{fora}"));
        }
        nacional(&digitos)
    }

    fn email_chave(&self, texto: &str) -> Option<String> {
        let e = texto.trim().to_lowercase();
        let (local, dominio) = e.split_once('@')?;
        let partes: Vec<&str> = dominio.split('.').collect();
        let ok = !local.is_empty()
            && e.len() <= 254
            && !e.chars().any(char::is_whitespace)
            && !dominio.contains('@')
            && partes.len() >= 2
            && partes.iter().all(|p| !p.is_empty());
        ok.then_some(e)
    }

    fn cep_normalizado(&self, texto: &str) -> Option<String> {
        let t: String = texto
            .chars()
            .filter(|c| !matches!(c, '.' | '-') && !c.is_whitespace())
            .collect();
        (t.len() == 8 && t.bytes().all(|b| b.is_ascii_digit()) && t != "00000000").then_some(t)
    }

    fn uf_normalizada(&self, texto: &str) -> Option<String> {
        let uf = texto.trim().to_ascii_uppercase();
        UFS.contains(&uf.as_str()).then_some(uf)
    }

    fn uf_do_cep(&self, cep: &str) -> Option<&'static str> {
        if cep.len() != 8 || !cep.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        FAIXAS_CEP
            .iter()
            .find(|(de, ate, _)| *de <= cep && cep <= *ate)
            .map(|f| f.2)
    }

    fn celular(&self, chave: &str) -> bool {
        // a chave nacional do celular e' DDD + 9 + 8 digitos; a do fixo tem 10 digitos e a internacional comeca por +
        chave.len() == 11
            && chave.bytes().all(|b| b.is_ascii_digit())
            && chave.as_bytes()[2] == b'9'
    }

    fn whatsapp(&self, chave: &str, so_celular: bool) -> Option<String> {
        if let Some(fora) = chave.strip_prefix('+') {
            // a chave de fora ja' e' o numero internacional inteiro
            return (!so_celular
                && (8..=15).contains(&fora.len())
                && fora.bytes().all(|b| b.is_ascii_digit()))
            .then(|| fora.to_string());
        }
        let nacional = matches!(chave.len(), 10 | 11)
            && chave.bytes().all(|b| b.is_ascii_digit())
            && !chave.starts_with('0');
        (nacional && (!so_celular || self.celular(chave))).then(|| format!("55{chave}"))
    }
}

/// Telefone nacional so' de digitos -> chave com DDD e, no celular, o nono digito.
fn nacional(digitos: &str) -> Option<String> {
    let mut d = digitos;
    // 0800, 0300, 0500 e 0900: sem DDD, 4 + 7 digitos
    if d.len() == 11
        && ["0800", "0300", "0500", "0900"]
            .iter()
            .any(|p| d.starts_with(p))
    {
        return Some(d.to_string());
    }
    if d.len() >= 12 && d.starts_with("55") {
        d = &d[2..];
    } else if let Some(resto) = d.strip_prefix('0') {
        // "0 DDD numero" ou "0 operadora DDD numero"
        d = match resto.len() {
            10 | 11 => resto,
            12 | 13 => &resto[2..],
            _ => return None,
        };
    }
    let ddd: u8 = d.get(..2)?.parse().ok()?;
    if !DDD_EM_USO.contains(&ddd) {
        return None;
    }
    let numero = &d[2..];
    let primeiro = numero.bytes().next()?;
    match numero.len() {
        9 if primeiro == b'9' => Some(d.to_string()),
        8 if (b'6'..=b'9').contains(&primeiro) => Some(format!("{ddd}9{numero}")),
        8 if (b'2'..=b'5').contains(&primeiro) => Some(d.to_string()),
        _ => None,
    }
}
