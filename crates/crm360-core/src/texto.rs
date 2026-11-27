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

/// Palavras que nao contam na comparacao de nome.
const PARTICULAS: &[&str] = &["da", "de", "do", "das", "dos", "e"];

/// A forma fonetica de uma palavra do portugues: o que soa igual fica igual ("Souza" e "Sousa", "Phelipe" e
/// "Felipe", "Thiago" e "Tiago"). Serve so' para comparar; nao e' um codigo de busca.
fn fonetica_da_palavra(p: &str) -> String {
    let mut s = p.to_string();
    for (de, para) in [
        ("ph", "f"),
        ("th", "t"),
        ("lh", "l"),
        ("nh", "n"),
        ("ch", "x"),
        ("sh", "x"),
        ("ce", "se"),
        ("ci", "si"),
        ("ge", "je"),
        ("gi", "ji"),
        ("qu", "k"),
        ("ck", "k"),
        ("sc", "s"),
        ("c", "k"),
        ("q", "k"),
        ("y", "i"),
        ("w", "v"),
        ("z", "s"),
    ] {
        s = s.replace(de, para);
    }
    // h mudo no comeco; letra repetida conta uma vez
    let s = s.strip_prefix('h').unwrap_or(&s).to_string();
    let mut fim = String::with_capacity(s.len());
    for c in s.chars() {
        if !fim.ends_with(c) {
            fim.push(c);
        }
    }
    fim
}

/// O nome na forma fonetica, sem particulas, palavras na ordem em que vieram.
pub fn fonetica(nome: &str) -> Vec<String> {
    comparavel(nome)
        .split(' ')
        .map(|p| {
            p.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        })
        .filter(|p| !p.is_empty() && !PARTICULAS.contains(&p.as_str()))
        .map(|p| fonetica_da_palavra(&p))
        .collect()
}

/// Jaro-Winkler de 0 (nada em comum) a 1 (igual).
pub fn jaro_winkler(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let janela = (a.len().max(b.len()) / 2).saturating_sub(1);
    let mut casou_a = vec![false; a.len()];
    let mut casou_b = vec![false; b.len()];
    let mut iguais = 0usize;
    for (i, ca) in a.iter().enumerate() {
        let ini = i.saturating_sub(janela);
        let fim = (i + janela + 1).min(b.len());
        for j in ini..fim {
            if !casou_b[j] && b[j] == *ca {
                casou_a[i] = true;
                casou_b[j] = true;
                iguais += 1;
                break;
            }
        }
    }
    if iguais == 0 {
        return 0.0;
    }
    let ma: Vec<char> = a
        .iter()
        .zip(&casou_a)
        .filter(|(_, m)| **m)
        .map(|(c, _)| *c)
        .collect();
    let mb: Vec<char> = b
        .iter()
        .zip(&casou_b)
        .filter(|(_, m)| **m)
        .map(|(c, _)| *c)
        .collect();
    let trocas = ma.iter().zip(&mb).filter(|(x, y)| x != y).count() / 2;
    let m = iguais as f64;
    let jaro = (m / a.len() as f64 + m / b.len() as f64 + (m - trocas as f64) / m) / 3.0;
    let prefixo = a.iter().zip(&b).take(4).take_while(|(x, y)| x == y).count() as f64;
    jaro + prefixo * 0.1 * (1.0 - jaro)
}

/// Quanto dois nomes de pessoa se parecem (0 a 1): o som das palavras, comparado como texto. Nome de uma palavra so'
/// nao se compara (homonimo demais): da' 0.
pub fn semelhanca_de_nomes(a: &str, b: &str) -> f64 {
    let fa = fonetica(a);
    let fb = fonetica(b);
    if fa.len() < 2 || fb.len() < 2 {
        return 0.0;
    }
    jaro_winkler(&fa.join(" "), &fb.join(" "))
}
