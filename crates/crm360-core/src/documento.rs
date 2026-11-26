// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! CPF e CNPJ: normalizacao e digito verificador.
//!
//! O CNPJ e' tratado como texto de 14 posicoes: as 12 primeiras aceitam digito ou letra maiuscula e as 2 ultimas
//! sao os digitos verificadores, sempre numericos. No calculo cada caractere vale o seu codigo ASCII menos 48
//! (digito vale ele mesmo, `A` vale 17), com os mesmos pesos e o mesmo modulo 11 do CNPJ so' de digitos.
//! Fonte: perguntas e respostas da Receita Federal sobre o CNPJ alfanumerico, perguntas 2, 14 e 21 (formato,
//! conversao pela tabela ASCII, pesos e o exemplo `12.ABC.345/01DE-35`), em
//! <https://www.gov.br/receitafederal/pt-br/centrais-de-conteudo/publicacoes/perguntas-e-respostas/cnpj/cnpj-alfanumerico.pdf>.
//!
//! As funcoes de validacao recebem o texto ja' normalizado (sem mascara, em maiuscula): veja [`normalizar`].

/// O tipo de um documento valido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Documento {
    /// Cadastro de Pessoas Fisicas, 11 digitos.
    Cpf,
    /// Cadastro Nacional da Pessoa Juridica, 14 posicoes.
    Cnpj,
}

const PESOS_CNPJ_1: [u32; 12] = [5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
const PESOS_CNPJ_2: [u32; 13] = [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];

/// Tira a mascara (ponto, traco, barra e espaco) e poe as letras em maiuscula. Qualquer outro caractere fica no
/// texto, para a validacao reprovar em vez de aceitar um documento "consertado".
pub fn normalizar(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| !matches!(c, '.' | '-' | '/') && !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// `true` se o texto (ja' normalizado) e' um CPF com os dois digitos verificadores certos.
pub fn cpf_valido(cpf: &str) -> bool {
    let b = cpf.as_bytes();
    if b.len() != 11 || !b.iter().all(u8::is_ascii_digit) || todos_iguais(b) {
        return false;
    }
    let v = valores(b);
    digito(&v[..9], (2..=10).rev()) == v[9] && digito(&v[..10], (2..=11).rev()) == v[10]
}

/// `true` se o texto (ja' normalizado) e' um CNPJ, numerico ou alfanumerico, com os dois digitos verificadores
/// certos.
pub fn cnpj_valido(cnpj: &str) -> bool {
    let b = cnpj.as_bytes();
    if b.len() != 14 || todos_iguais(b) {
        return false;
    }
    let base_ok = b[..12]
        .iter()
        .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase());
    if !base_ok || !b[12..].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let v = valores(b);
    digito(&v[..12], PESOS_CNPJ_1) == v[12] && digito(&v[..13], PESOS_CNPJ_2) == v[13]
}

/// O tipo do documento, se o texto (ja' normalizado) for um CPF ou um CNPJ valido.
pub fn classificar(documento: &str) -> Option<Documento> {
    if cpf_valido(documento) {
        Some(Documento::Cpf)
    } else if cnpj_valido(documento) {
        Some(Documento::Cnpj)
    } else {
        None
    }
}

fn todos_iguais(b: &[u8]) -> bool {
    b.iter().all(|c| *c == b[0])
}

/// O valor de cada caractere no calculo: o codigo ASCII menos 48.
fn valores(b: &[u8]) -> Vec<u32> {
    b.iter().map(|c| u32::from(c - b'0')).collect()
}

/// Digito verificador de modulo 11: resto menor que 2 vira 0; senao, 11 menos o resto.
fn digito(valores: &[u32], pesos: impl IntoIterator<Item = u32>) -> u32 {
    let soma: u32 = valores.iter().zip(pesos).map(|(v, p)| v * p).sum();
    match soma % 11 {
        resto if resto < 2 => 0,
        resto => 11 - resto,
    }
}
