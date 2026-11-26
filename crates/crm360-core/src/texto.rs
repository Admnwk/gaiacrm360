// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Texto: forma comparavel para busca e mascara de dado pessoal.

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Sem acento, minusculo e com espacos simples: "  José  ANTÔNIO " -> "jose antonio".
pub fn comparavel(texto: &str) -> String {
    let sem_acento: String = texto.nfd().filter(|c| !is_combining_mark(*c)).collect();
    sem_acento
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Espacos nas pontas fora e espacos internos simples.
pub fn espacos_simples(texto: &str) -> String {
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Mascara de dado pessoal: ate' 5 caracteres, tudo `*`; acima, os 3 primeiros e os 2 ultimos ficam
/// (`52998224725` -> `529******25`). No e-mail, ficam as 2 primeiras letras e o dominio.
pub fn mascarar(valor: &str) -> String {
    if let Some((local, dominio)) = valor.split_once('@') {
        let visivel: String = local.chars().take(2).collect();
        return format!("{visivel}***@{dominio}");
    }
    let c: Vec<char> = valor.chars().collect();
    let n = c.len();
    if n <= 5 {
        return "*".repeat(n);
    }
    let mut s: String = c[..3].iter().collect();
    s.push_str(&"*".repeat(n - 5));
    s.extend(&c[n - 2..]);
    s
}

/// Escapa `%`, `_` e a barra invertida para um `LIKE ... ESCAPE`.
pub fn escapar_like(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len());
    for c in texto.chars() {
        if matches!(c, '%' | '_' | '\u{5c}') {
            s.push('\u{5c}');
        }
        s.push(c);
    }
    s
}
