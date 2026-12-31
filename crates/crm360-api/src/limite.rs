// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Limite de tentativas por endereco IP (ou por outra chave, como o usuario), em janela deslizante e em memoria.
//! Complementa o bloqueio da conta do nucleo: este segura quem tenta muitos logins diferentes do mesmo lugar.

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher as _, Hash, RandomState};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::{header, HeaderValue};
use axum::response::Response;

/// Quantas chaves a janela guarda, no maximo. Cheia (depois de soltar as que sairam da janela), a chave nova entra no
/// lugar da que esta' parada ha' mais tempo: a memoria nao cresce com quem troca de endereco a cada pedido, e quem
/// enche a tabela (um /48 tem 65.536 redes /64) nao deixa o cliente novo de fora. A senha segue protegida pelo
/// bloqueio da conta, que nao depende do endereco.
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

impl<K: Hash + Eq + Clone> Janela<K> {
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
                let parada = m
                    .iter()
                    .min_by_key(|(_, v)| v.back().copied())
                    .map(|(k, _)| k.clone());
                if let Some(k) = parada {
                    m.remove(&k);
                }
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

/// Quantos valores DIFERENTES cada usuario pode procurar na janela. O mesmo valor de novo (a lista, a contagem e a busca do
/// topo perguntam juntas) conta uma vez. Guarda so' o resumo do valor, nunca ele.
pub(crate) struct Distintos {
    maximo: usize,
    janela: Duration,
    sal: RandomState,
    por: Mutex<HashMap<i64, VecDeque<(Instant, u64)>>>,
}

impl Distintos {
    pub(crate) fn novo(maximo: usize, janela: Duration) -> Self {
        Self {
            maximo,
            janela,
            sal: RandomState::new(),
            por: Mutex::new(HashMap::new()),
        }
    }

    /// `Ok` = pode procurar (e o valor fica contado); `Err` = quanto falta para abrir uma vaga.
    pub(crate) fn tentar(&self, usuario: i64, valor: &str, agora: Instant) -> Result<(), Duration> {
        let resumo = self.sal.hash_one(valor);
        let mut m = self.por.lock().unwrap_or_else(|e| e.into_inner());
        let fila = m.entry(usuario).or_default();
        while fila
            .front()
            .is_some_and(|(t, _)| agora.duration_since(*t) >= self.janela)
        {
            fila.pop_front();
        }
        if fila.iter().any(|(_, r)| *r == resumo) {
            return Ok(());
        }
        if fila.len() >= self.maximo {
            return Err(fila.front().map_or(self.janela, |(t, _)| {
                self.janela.saturating_sub(agora.duration_since(*t))
            }));
        }
        fila.push_back((agora, resumo));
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

    use super::{chave, com_espera, Distintos, Janela, TETO_DE_CHAVES};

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
    fn cheia_a_chave_nova_entra_no_lugar_da_mais_parada() {
        let j: Janela<u32> = Janela::nova(2, Duration::from_secs(60));
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(j.tentar(0, t0), Ok(()));
        for k in 1..TETO_DE_CHAVES as u32 {
            assert_eq!(j.tentar(k, t1), Ok(()));
        }
        // cheia: o cliente novo entra, nunca espera por causa dos outros
        let t2 = t0 + Duration::from_secs(2);
        assert_eq!(
            j.tentar(u32::MAX, t2),
            Ok(()),
            "chave nova com a tabela cheia"
        );
        {
            let m = j.marcas.lock().unwrap();
            assert_eq!(m.len(), TETO_DE_CHAVES, "a tabela nao cresce");
            assert!(!m.contains_key(&0), "saiu a mais parada");
            assert!(m.contains_key(&u32::MAX));
        }
        // quem ja' estava segue contado
        assert_eq!(j.tentar(1, t2), Ok(()));
        assert!(j.tentar(1, t2).is_err());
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

    #[test]
    fn valores_diferentes_contam_uma_vez_cada_por_usuario() {
        let d = Distintos::novo(2, Duration::from_secs(60));
        let t0 = Instant::now();
        let em = |s| t0 + Duration::from_secs(s);
        assert!(d.tentar(1, "a", em(0)).is_ok());
        assert!(d.tentar(1, "a", em(1)).is_ok());
        assert!(d.tentar(1, "b", em(10)).is_ok());
        assert_eq!(d.tentar(1, "c", em(20)), Err(Duration::from_secs(40)));
        // o recusado nao fica contado: pedir de novo nao o libera
        assert!(d.tentar(1, "c", em(21)).is_err());
        assert!(d.tentar(1, "a", em(22)).is_ok());
        assert!(d.tentar(2, "c", em(22)).is_ok());
        assert!(d.tentar(1, "c", em(60)).is_ok());
    }
}
