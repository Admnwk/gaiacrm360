// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Limite de tentativas por endereco IP (ou por outra chave, como o usuario), em janela deslizante e em memoria.
//! Complementa o bloqueio da conta do nucleo: este segura quem tenta muitos logins diferentes do mesmo lugar.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(crate) struct Janela<K = IpAddr> {
    maximo: usize,
    janela: Duration,
    marcas: Mutex<HashMap<K, VecDeque<Instant>>>,
}

impl<K: Hash + Eq> Janela<K> {
    pub(crate) fn nova(maximo: usize, janela: Duration) -> Self {
        Self {
            maximo,
            janela,
            marcas: Mutex::new(HashMap::new()),
        }
    }

    /// `true` = pode tentar (e a tentativa fica contada).
    pub(crate) fn tentar(&self, ip: K, agora: Instant) -> bool {
        let Ok(mut m) = self.marcas.lock() else {
            return false; // trava envenenada: na duvida, recusa
        };
        if m.len() > 10_000 {
            m.retain(|_, v| {
                v.back()
                    .is_some_and(|t| agora.duration_since(*t) < self.janela)
            });
        }
        let fila = m.entry(ip).or_default();
        while fila
            .front()
            .is_some_and(|t| agora.duration_since(*t) >= self.janela)
        {
            fila.pop_front();
        }
        if fila.len() >= self.maximo {
            return false;
        }
        fila.push_back(agora);
        true
    }
}
