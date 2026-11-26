// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O nucleo nao conhece transporte: nenhuma dependencia de HTTP no `Cargo.toml` e nenhuma mencao a HTTP no
//! codigo, nem em comentario. Quem fala HTTP e' o crate da API.

use std::path::{Path, PathBuf};

fn fontes(pasta: &Path, saida: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(pasta).expect("pasta do fonte") {
        let p = e.expect("entrada").path();
        if p.is_dir() {
            fontes(&p, saida);
        } else if p.extension().is_some_and(|x| x == "rs" || x == "sql") {
            saida.push(p);
        }
    }
}

/// Crates de transporte; montados em pedacos para este arquivo nao parecer uma dependencia.
fn proibidas() -> Vec<String> {
    [
        "ax|um",
        "hy|per",
        "to|wer",
        "to|wer-http",
        "ht|tp",
        "req|west",
        "uto|ipa",
        "dio|xus",
    ]
    .iter()
    .map(|s| s.replace('|', ""))
    .collect()
}

#[test]
fn cargo_do_nucleo_sem_dependencia_de_transporte() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR"));
    let toml = std::fs::read_to_string(raiz.join("Cargo.toml")).unwrap();
    let mut secao = String::new();
    let mut secoes_de_dependencia = 0;
    let mut achou = Vec::new();
    for linha in toml.lines().map(str::trim) {
        if linha.starts_with('[') {
            secao = linha.to_string();
            if secao.contains("dependencies") {
                secoes_de_dependencia += 1;
            }
            continue;
        }
        if !secao.contains("dependencies") {
            continue;
        }
        let nome = linha.split(['=', '.', ' ']).next().unwrap_or("").trim();
        if proibidas().iter().any(|p| p == nome) {
            achou.push(format!("{secao} {nome}"));
        }
    }
    assert!(
        secoes_de_dependencia >= 1,
        "nenhuma secao de dependencias lida"
    );
    assert!(
        achou.is_empty(),
        "o nucleo depende de transporte: {achou:?}"
    );
}

#[test]
fn codigo_do_nucleo_nao_fala_http() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut arquivos = Vec::new();
    fontes(&raiz.join("src"), &mut arquivos);
    fontes(&raiz.join("migrations"), &mut arquivos);
    assert!(arquivos.len() >= 10, "varredura vazia: {arquivos:?}");
    let agulhas: Vec<String> = [
        "ax|um",
        "Status|Code",
        "Into|Response",
        "HT|TP",
        "ht|tp::",
        "hea|der",
        "coo|kie",
    ]
    .iter()
    .map(|s| s.replace('|', ""))
    .collect();
    let mut achou = Vec::new();
    for a in &arquivos {
        let t = std::fs::read_to_string(a).unwrap();
        for (i, linha) in t.lines().enumerate() {
            for g in &agulhas {
                if linha.contains(g.as_str()) {
                    achou.push(format!("{}:{}: {g}", a.display(), i + 1));
                }
            }
        }
    }
    assert!(
        achou.is_empty(),
        "o nucleo fala de HTTP:\n{}",
        achou.join("\n")
    );
}
