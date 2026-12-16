// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Limite de tentativas por endereco IP (ou por outra chave, como o usuario), em janela deslizante e em memoria.
//! Complementa o bloqueio da conta do nucleo: este segura quem tenta muitos logins diferentes do mesmo lugar.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::{header, HeaderValue};
use axum::response::Response;

/// Quantas chaves a janela guarda, no maximo. Cheia (depois de soltar as que sairam da janela), chave NOVA e' recusada:
/// quem ja' estava continua contado, e a memoria nao cresce com quem troca de endereco a cada pedido.
const TETO_DE_CHAVES: usize = 10_000;

/// A chave do limite para o endereco do cliente:
/// * IPv6 conta pela rede /64 (o que um provedor entrega a um cliente; dentro dela o endereco se troca a vontade);
/// * IPv4 escrito como IPv6 (`::ffff:a.b.c.d`) e' o proprio IPv4;
/// * sem endereco (servidor montado sem `ConnectInfo`), todos dividem a mesma chave: o limite nunca e' pulado.
pub(crate) fn chave(ip: Option<IpAddr>) -> IpAddr {
    match ip {
        None => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        Some(IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & !((1u128 << 64) - 1))),
        },
        Some(v4) => v4,
    }
}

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
        // trava envenenada (um pedido entrou em panico com ela): as marcas continuam certas, segue com elas; recusar
        // aqui fecharia o login para sempre
        let mut m = self.marcas.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() >= TETO_DE_CHAVES && !m.contains_key(&ip) {
            m.retain(|_, v| {
                v.back()
                    .is_some_and(|t| agora.duration_since(*t) < self.janela)
            });
            if m.len() >= TETO_DE_CHAVES {
                return Err(self.janela);
            }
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

    use std::net::IpAddr;

    use super::{chave, com_espera, Janela, TETO_DE_CHAVES};

    fn ip(t: &str) -> Option<IpAddr> {
        Some(t.parse().unwrap())
    }

    #[test]
    fn ipv6_conta_pela_rede_64_e_ipv4_mapeado_e_o_proprio_ipv4() {
        assert_eq!(
            chave(ip("2001:db8:1:2::1")),
            chave(ip("2001:db8:1:2:ffff:ffff:ffff:fffe"))
        );
        assert_ne!(chave(ip("2001:db8:1:2::1")), chave(ip("2001:db8:1:3::1")));
        assert_eq!(chave(ip("::ffff:198.51.100.7")), chave(ip("198.51.100.7")));
        assert_ne!(chave(ip("198.51.100.7")), chave(ip("198.51.100.8")));
        assert_eq!(
            chave(None),
            chave(None),
            "sem endereco, a mesma chave para todos"
        );
    }

    #[test]
    fn cheia_recusa_chave_nova_e_quem_ja_estava_segue_contado() {
        let j: Janela<u32> = Janela::nova(2, Duration::from_secs(60));
        let t0 = Instant::now();
        for k in 0..TETO_DE_CHAVES as u32 {
            assert_eq!(j.tentar(k, t0), Ok(()));
        }
        assert!(
            j.tentar(u32::MAX, t0).is_err(),
            "chave nova com a janela cheia"
        );
        assert_eq!(j.tentar(0, t0), Ok(()), "a que ja' estava continua");
        // passada a janela, as velhas saem e cabe a nova
        assert_eq!(j.tentar(u32::MAX, t0 + Duration::from_secs(60)), Ok(()));
    }

    #[test]
    fn trava_envenenada_nao_fecha_a_porta() {
        let j: Janela<u8> = Janela::nova(2, Duration::from_secs(60));
        let _ = std::thread::scope(|s| {
            s.spawn(|| {
                let _g = j.marcas.lock().unwrap();
                panic!("pedido que caiu com a trava na mao");
            })
            .join()
        });
        assert!(j.marcas.is_poisoned());
        assert_eq!(j.tentar(1, Instant::now()), Ok(()));
    }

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
