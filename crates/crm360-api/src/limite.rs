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

use axum::http::{header, HeaderValue};
use axum::response::Response;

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

    /// `Ok` = pode tentar (e a tentativa fica contada); `Err` = quanto falta para abrir uma vaga (o `Retry-After`).
    pub(crate) fn tentar(&self, ip: K, agora: Instant) -> Result<(), Duration> {
        let Ok(mut m) = self.marcas.lock() else {
            return Err(self.janela); // trava envenenada: na duvida, recusa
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
            // a vaga abre quando a marca mais antiga sai da janela
            let falta = fila.front().map_or(self.janela, |t| {
                self.janela.saturating_sub(agora.duration_since(*t))
            });
            return Err(falta);
        }
        fila.push_back(agora);
        Ok(())
    }
}

/// A resposta 429 com o `Retry-After` em segundos inteiros, arredondado para cima (nunca 0).
pub(crate) fn com_espera(mut r: Response, falta: Duration) -> Response {
    let s = falta.as_secs() + u64::from(falta.subsec_nanos() > 0);
    r.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from(s.max(1)));
    r
}

#[cfg(test)]
mod testes {
    use std::time::{Duration, Instant};

    use axum::http::header;
    use axum::response::IntoResponse;

    use super::{com_espera, Janela};

    #[test]
    fn a_espera_e_o_que_falta_para_a_marca_mais_antiga_sair_da_janela() {
        let j: Janela<u8> = Janela::nova(2, Duration::from_secs(60));
        let t0 = Instant::now();
        assert_eq!(j.tentar(1, t0), Ok(()));
        assert_eq!(j.tentar(1, t0 + Duration::from_secs(10)), Ok(()));
        assert_eq!(
            j.tentar(1, t0 + Duration::from_secs(20)),
            Err(Duration::from_secs(40))
        );
        // a recusada nao conta: a vaga abre aos 60 s da primeira
        assert_eq!(j.tentar(1, t0 + Duration::from_secs(60)), Ok(()));
        assert_eq!(
            j.tentar(2, t0 + Duration::from_secs(20)),
            Ok(()),
            "outra chave, outra fila"
        );
    }

    fn segundos(falta: Duration) -> String {
        let r = com_espera(().into_response(), falta);
        r.headers()[header::RETRY_AFTER]
            .to_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn retry_after_em_segundos_inteiros_para_cima_e_nunca_zero() {
        assert_eq!(segundos(Duration::from_secs(40)), "40");
        assert_eq!(segundos(Duration::from_millis(1500)), "2");
        assert_eq!(segundos(Duration::from_millis(1)), "1");
        assert_eq!(segundos(Duration::ZERO), "1");
    }
}
