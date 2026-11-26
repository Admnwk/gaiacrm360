// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bytes aleatorios do sistema operacional, token e hash de token.

use sha2::{Digest, Sha256};

use crate::erro::{Erro, Resultado};

/// Enche o buffer com bytes do gerador do sistema operacional. Sem gerador nao ha como criar sessao nem senha
/// segura: a falha vira erro interno, nunca bytes previsiveis.
pub(crate) fn encher(buf: &mut [u8]) -> Resultado<()> {
    getrandom::fill(buf).map_err(|e| Erro::Interno(format!("gerador aleatorio: {e}")))
}

/// Texto hexadecimal minusculo.
pub(crate) fn hex(bytes: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(char::from(D[usize::from(b >> 4)]));
        s.push(char::from(D[usize::from(b & 0x0f)]));
    }
    s
}

/// Token de 32 bytes (256 bits) em hexadecimal.
pub(crate) fn token() -> Resultado<String> {
    let mut b = [0u8; 32];
    encher(&mut b)?;
    Ok(hex(&b))
}

/// O SHA-256 do token, em hexadecimal: e' o que o banco guarda.
pub(crate) fn hash_do_token(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}
