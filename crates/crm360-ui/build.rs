// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Gera o CSS das cores a partir de `docs/desenho/tokens.json`: a interface nao escreve cor fora desse arquivo.

use std::error::Error;
use std::fmt::Write as _;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let raiz = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let origem = raiz.join("../../docs/desenho/tokens.json");
    println!("cargo:rerun-if-changed={}", origem.display());

    // `cfg(app)`: o aplicativo do celular (feature `mobile` fora do wasm), onde a tela mora numa WebView e o Rust
    // fala com ela por script (`src/plataforma.rs`).
    println!("cargo::rustc-check-cfg=cfg(app)");
    let mobile = std::env::var_os("CARGO_FEATURE_MOBILE").is_some();
    if mobile && std::env::var("CARGO_CFG_TARGET_ARCH")? != "wasm32" {
        println!("cargo::rustc-cfg=app");
    }

    let tokens: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&origem)?)?;
    let mut css = String::new();
    for modo in ["claro", "escuro"] {
        let cores = tokens["cor"][modo]
            .as_object()
            .ok_or_else(|| format!("tokens.json sem cor.{modo}"))?;
        writeln!(css, ".app[data-tema=\"{modo}\"]{{")?;
        for (nome, valor) in cores {
            let valor = valor
                .as_str()
                .ok_or_else(|| format!("cor.{modo}.{nome} nao e' texto"))?;
            writeln!(css, "  --{}:{valor};", nome.replace('_', "-"))?;
        }
        writeln!(css, "}}")?;
    }

    // papel e' claro: a impressao sai com as cores do tema claro em qualquer tema (vem depois dos dois temas e tem
    // o mesmo peso de seletor, entao vence)
    let claro = tokens["cor"]["claro"]
        .as_object()
        .ok_or("tokens.json sem cor.claro")?;
    writeln!(css, "@media print{{")?;
    writeln!(css, ".app[data-tema]{{")?;
    for (nome, valor) in claro {
        let valor = valor
            .as_str()
            .ok_or_else(|| format!("cor.claro.{nome} nao e' texto"))?;
        writeln!(css, "  --{}:{valor};", nome.replace('_', "-"))?;
    }
    writeln!(css, "}}")?;
    writeln!(css, "}}")?;

    let saida = PathBuf::from(std::env::var("OUT_DIR")?).join("tokens.css");
    std::fs::write(saida, css)?;
    Ok(())
}
