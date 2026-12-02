// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A compressao e a marca dos arquivos da interface, feitas uma vez no build.
//!
//! O `build.rs` inclui este arquivo (`#[path]`) e os testes do executavel tambem: a regra que gera e' a mesma que se
//! confere. O servidor nao comprime nada por pedido: escolhe entre as variantes prontas.

use std::io::Write as _;

use sha2::{Digest as _, Sha256};

/// O arquivo em gzip, no nivel mais alto. O cabecalho sai sem data nem nome: o mesmo arquivo da' os mesmos bytes.
pub(crate) fn gzip(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut e = flate2::GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), flate2::Compression::best());
    e.write_all(bytes)?;
    e.finish()
}

/// O arquivo em brotli, qualidade 11 e janela de 4 MiB (2^22).
pub(crate) fn brotli(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let params = brotli::enc::BrotliEncoderParams {
        quality: 11,
        lgwin: 22,
        size_hint: bytes.len(),
        ..Default::default()
    };
    let mut saida = Vec::new();
    // a funcao fecha o fluxo e devolve o erro (o `drop` de um escritor o engoliria)
    brotli::BrotliCompress(&mut &bytes[..], &mut saida, &params)?;
    Ok(saida)
}

/// A marca do conteudo: os 16 primeiros bytes do SHA-256, em hexadecimal (32 caracteres, cabe num `ETag`).
pub(crate) fn marca(bytes: &[u8]) -> String {
    Sha256::digest(bytes)[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A variante comprimida so' vale a pena se ficou menor que o original.
pub(crate) fn vale(original: usize, comprimido: usize) -> bool {
    comprimido < original
}
