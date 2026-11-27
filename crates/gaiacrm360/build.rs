// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Embute a interface no executavel.
//!
//! A pasta vem de `GAIACRM360_FACE` ou, sem ela, da saida do `dx bundle --web --profile web` do `crm360-ui`. Entram
//! so' o `index.html` e o que ele aponta (e o que o script apontado aponta): o `dx` nao limpa a pasta entre um
//! build e outro, e o wasm antigo ficaria ao lado do novo. Sem a pasta, o executavel sai sem interface e avisa.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Os nomes depois de `assets/` que aparecem no texto, ate' o fim da string.
fn referencias(texto: &str) -> Vec<String> {
    let mut saida = Vec::new();
    let mut resto = texto;
    while let Some(i) = resto.find("assets/") {
        let depois = &resto[i + "assets/".len()..];
        let fim = depois
            .find(|c: char| matches!(c, '"' | '\'' | '`' | ')' | '?' | '#') || c.is_whitespace())
            .unwrap_or(depois.len());
        let nome = &depois[..fim];
        if !nome.is_empty() && !nome.contains("..") && !nome.contains('\\') && nome.contains('.') {
            saida.push(nome.to_string());
        }
        resto = &depois[fim..];
    }
    saida
}

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-env-changed=GAIACRM360_FACE");
    let raiz = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let pasta = match std::env::var_os("GAIACRM360_FACE") {
        Some(p) => PathBuf::from(p),
        None => raiz.join("../../target/dx/crm360-ui/release/web/public"),
    };
    let indice = pasta.join("index.html");
    println!("cargo:rerun-if-changed={}", indice.display());

    let mut arquivos: Vec<(String, PathBuf)> = Vec::new();
    if indice.is_file() {
        arquivos.push(("/index.html".into(), indice.clone()));
        let mut vistos = BTreeSet::new();
        let mut fila = referencias(&std::fs::read_to_string(&indice)?);
        while let Some(nome) = fila.pop() {
            if !vistos.insert(nome.clone()) {
                continue;
            }
            let caminho = pasta.join("assets").join(&nome);
            if !caminho.is_file() {
                return Err(format!(
                    "a interface aponta para assets/{nome}, que nao existe em {}",
                    pasta.display()
                )
                .into());
            }
            println!("cargo:rerun-if-changed={}", caminho.display());
            if nome.ends_with(".js") || nome.ends_with(".mjs") || nome.ends_with(".css") {
                fila.extend(referencias(&std::fs::read_to_string(&caminho)?));
            }
            arquivos.push((format!("/assets/{nome}"), caminho));
        }
    } else {
        println!(
            "cargo:warning=interface nao encontrada em {} (rode `dx bundle --web --profile web` no crm360-ui ou \
             defina GAIACRM360_FACE): o executavel sai so' com a API",
            pasta.display()
        );
    }

    let mut rs = String::from("/// A interface embutida (gerado pelo build.rs).\npub(crate) static FACE: &[crm360_api::Arquivo] = &[\n");
    for (caminho, origem) in &arquivos {
        let origem = absoluto(origem)?;
        writeln!(
            rs,
            "    crm360_api::Arquivo {{ caminho: {caminho:?}, bytes: include_bytes!({:?}) }},",
            origem.display().to_string()
        )?;
    }
    rs.push_str("];\n");
    std::fs::write(PathBuf::from(std::env::var("OUT_DIR")?).join("face.rs"), rs)?;
    Ok(())
}

fn absoluto(p: &Path) -> Result<PathBuf, Box<dyn Error>> {
    Ok(std::fs::canonicalize(p)?)
}
