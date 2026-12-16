// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Senha: politica, hash e sorteio.
//!
//! * Hash Argon2id, 19 MiB de memoria, 2 passadas, 1 via (o minimo recomendado pela OWASP para Argon2id), com sal
//!   proprio por senha, gravado no formato PHC (`$argon2id$v=19$m=19456,t=2,p=1$...`): os parametros vao junto,
//!   entao subir o custo depois nao invalida as senhas ja' gravadas.
//! * A senha e' normalizada em NFC antes do hash: "café" digitado com o acento junto ou separado e' a mesma senha.
//! * Politica sem regra de composicao nem troca periodica (NIST SP 800-63B): de 15 a 128 caracteres, porque e'
//!   o unico fator; sem o login dentro; sem caractere unico repetido nem sequencia. Uma frase curta serve.

use std::sync::OnceLock;

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Algorithm, Argon2, Params, Version};
use unicode_normalization::UnicodeNormalization;

use crate::erro::{Erro, Resultado};
use crate::mensagens::Codigo;

/// Minimo de caracteres.
pub const MINIMO: usize = 15;
/// Maximo de caracteres (o hash de texto enorme vira negacao de servico).
pub const MAXIMO: usize = 128;
/// Teto, em bytes, do texto que a conferencia passa ao Argon2: folga para a maior senha cadastravel em qualquer
/// forma Unicode (ate' 4 bytes por ponto de codigo, decomposta em ate' 4). Acima disso nao ha' senha que confira.
pub const TETO_CONFERIDO: usize = MAXIMO * 16;

fn argon() -> Resultado<Argon2<'static>> {
    let params = Params::new(19_456, 2, 1, None)
        .map_err(|e| Erro::Interno(format!("parametros do Argon2: {e}")))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

fn nfc(senha: &str) -> String {
    senha.nfc().collect()
}

/// Confere a politica. `login` entra para recusar senha que o contem.
pub fn politica(login: &str, senha: &str) -> Result<(), Codigo> {
    let s = nfc(senha);
    let n = s.chars().count();
    if n < MINIMO {
        return Err("usuario.senha_curta");
    }
    if n > MAXIMO {
        return Err("usuario.senha_longa");
    }
    let login = login.trim().to_lowercase();
    if login.chars().count() >= 3 && s.to_lowercase().contains(&login) {
        return Err("usuario.senha_com_login");
    }
    if previsivel(&s) {
        return Err("usuario.senha_comum");
    }
    Ok(())
}

/// Poucos caracteres diferentes, ou uma sequencia (`123456789012345`, `abcdefghijklmno`, de tras para frente
/// tambem).
fn previsivel(s: &str) -> bool {
    let c: Vec<char> = s
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let mut distintos = c.clone();
    distintos.sort_unstable();
    distintos.dedup();
    if distintos.len() < 4 {
        return true;
    }
    let passo = |a: char, b: char, d: i32| -> bool {
        let (a, b) = (a as i32, b as i32);
        b - a == d
            || (a == '9' as i32 && b == '0' as i32 && d == 1)
            || (a == '0' as i32 && b == '9' as i32 && d == -1)
    };
    [1, -1]
        .iter()
        .any(|d| c.windows(2).all(|w| passo(w[0], w[1], *d)))
}

/// O hash da senha, no formato PHC.
pub fn hash(senha: &str) -> Resultado<String> {
    Ok(argon()?
        .hash_password(nfc(senha).as_bytes())
        .map_err(|e| Erro::Interno(format!("hash de senha: {e}")))?
        .to_string())
}

/// `true` se a senha confere com o hash. Hash ilegivel = nao confere. Texto acima de [`TETO_CONFERIDO`] nao confere
/// e nao vai ao Argon2 (nem a normalizacao): o Argon2 roda sobre o vazio, no mesmo tempo de uma conferencia comum.
pub fn confere(senha: &str, hash_gravado: &str) -> bool {
    let longa = senha.len() > TETO_CONFERIDO;
    let senha = if longa { "" } else { senha };
    let certa = match (PasswordHash::new(hash_gravado), argon()) {
        (Ok(h), Ok(a)) => a.verify_password(nfc(senha).as_bytes(), &h).is_ok(),
        _ => false,
    };
    certa && !longa
}

/// Gasta o mesmo tempo de uma conferencia de verdade, para login inexistente nao responder mais rapido.
pub fn conferir_em_vao(senha: &str) {
    static FANTASMA: OnceLock<Option<String>> = OnceLock::new();
    let h = FANTASMA.get_or_init(|| hash("hash fantasma para igualar o tempo de resposta").ok());
    if let Some(h) = h {
        let _ = confere(senha, h);
    }
}

/// Alfabeto da senha sorteada: sem `0 O 1 l I`, que se confundem ao ler.
const ALFABETO: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Senha provisoria de 16 simbolos (cerca de 93 bits), sorteada sem vies.
pub fn sortear() -> Resultado<String> {
    let n = ALFABETO.len();
    // maior multiplo de n que cabe num byte: acima dele o sorteio repete, para todo simbolo ter a mesma chance
    let teto = 256 - (256 % n);
    let mut saida = String::with_capacity(16);
    while saida.len() < 16 {
        let mut b = [0u8; 32];
        crate::acaso::encher(&mut b)?;
        for x in b {
            if (x as usize) < teto && saida.len() < 16 {
                saida.push(char::from(ALFABETO[x as usize % n]));
            }
        }
    }
    Ok(saida)
}
