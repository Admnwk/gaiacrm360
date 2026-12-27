// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As rotas de `/api/v1`, por assunto, e os leitores que todas usam.

use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::HeaderMap;
use crm360_core::erro::Erro;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::erro::ErroHttp;

pub(crate) mod anexos;
pub(crate) mod backup;
pub(crate) mod busca;
pub(crate) mod campos;
pub(crate) mod consentimento;
pub(crate) mod consulta;
pub(crate) mod email;
pub(crate) mod entradas;
pub(crate) mod importacao;
pub(crate) mod incidente;
pub(crate) mod lote;
pub(crate) mod mensagens;
pub(crate) mod mescla;
pub(crate) mod negocios;
pub(crate) mod painel;
pub(crate) mod passos;
pub(crate) mod pessoas;
pub(crate) mod rede;
pub(crate) mod saidas;
pub(crate) mod segmentos;
pub(crate) mod sessao;
pub(crate) mod sistema;
pub(crate) mod tarefas;
pub(crate) mod titular;
pub(crate) mod trilha;
pub(crate) mod usuarios;

/// Parametros da URL, com o caminho do parametro errado na resposta e sem repetir o valor.
pub(crate) struct Consulta<T>(pub(crate) T);

impl<T, S> FromRequestParts<S> for Consulta<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ErroHttp;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let q = parts.uri.query().unwrap_or("");
        let de = serde_urlencoded::Deserializer::new(form_urlencoded::parse(q.as_bytes()));
        serde_path_to_error::deserialize(de)
            .map(Consulta)
            .map_err(|e| {
                ErroHttp(Erro::campo(
                    e.path().to_string(),
                    "geral.requisicao_invalida",
                ))
            })
    }
}

/// O endereco de quem pediu, quando o servidor sabe (no teste sem rede, nao sabe).
pub(crate) struct Ip(pub(crate) Option<IpAddr>);

impl<S: Send + Sync> FromRequestParts<S> for Ip {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(Ip(parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip())))
    }
}

/// O endereco do cliente para o limite por endereco e para saber quem esta' no proprio computador. So' quando o par e'
/// o proprio computador (o tunel ou o proxy local) os cabecalhos contam; de qualquer outro par eles sao ignorados: quem
/// fala direto com o servidor nao escolhe o proprio endereco. Ver [`ip_do_cliente`].
pub(crate) struct IpCliente(pub(crate) Option<IpAddr>);

/// Os cabecalhos em que um proxy diz de onde veio o pedido, na ordem em que valem. O `X-Forwarded-For` vem antes porque
/// o proxy ACRESCENTA nele o endereco que viu; o `CF-Connecting-IP` o nginx repassa como o cliente escreveu, entao so'
/// vale sozinho (o tunel da Cloudflare manda o mesmo endereco nos dois).
const DO_PROXY: [&str; 3] = ["x-forwarded-for", "x-real-ip", "cf-connecting-ip"];

/// `par` e' quem abriu a conexao. Do cabecalho vale o ULTIMO endereco que nao e' o proprio computador: o comeco da
/// lista e' o que o cliente quiser. Veio por proxy e o endereco nao se le: `None` (o limite conta todos juntos e
/// ninguem passa por "proprio computador"), nunca o par.
pub(crate) fn ip_do_cliente(par: Option<IpAddr>, h: &HeaderMap) -> Option<IpAddr> {
    let par = par?;
    if !par.to_canonical().is_loopback() {
        return Some(par);
    }
    for nome in DO_PROXY {
        // o cabecalho repetido vale como um so'; o byte estranho fica no texto e reprova a leitura do endereco
        let valores: Vec<_> = h
            .get_all(nome)
            .iter()
            .map(|v| String::from_utf8_lossy(v.as_bytes()))
            .collect();
        let mut veio = false;
        for item in valores.iter().rev().flat_map(|v| v.rsplit(',')) {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            veio = true;
            match endereco(item) {
                Some(ip) if ip.is_loopback() => {}
                lido => return lido,
            }
        }
        if veio {
            return None;
        }
    }
    Some(par)
}

/// `1.2.3.4`, `1.2.3.4:5123`, `2001:db8::1` ou `[2001:db8::1]:443` (ha' proxy que manda a porta junto).
fn endereco(t: &str) -> Option<IpAddr> {
    t.parse::<IpAddr>()
        .or_else(|_| t.parse::<SocketAddr>().map(|s| s.ip()))
        .ok()
        .map(|ip| ip.to_canonical())
}

impl<S: Send + Sync> FromRequestParts<S> for IpCliente {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, s: &S) -> Result<Self, Self::Rejection> {
        let Ok(Ip(par)) = Ip::from_request_parts(parts, s).await;
        Ok(IpCliente(ip_do_cliente(par, &parts.headers)))
    }
}

/// O id de um registro criado.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub(crate) struct Criado {
    /// O id.
    pub(crate) id: i64,
}

#[cfg(test)]
mod testes {
    use std::net::IpAddr;

    use axum::http::{HeaderMap, HeaderName, HeaderValue};

    use super::ip_do_cliente;

    fn cliente(par: &str, cabecalhos: &[(&'static str, &str)]) -> Option<String> {
        let mut h = HeaderMap::new();
        for (n, v) in cabecalhos {
            let v = HeaderValue::from_bytes(v.as_bytes()).unwrap();
            h.append(HeaderName::from_static(n), v);
        }
        ip_do_cliente(Some(par.parse::<IpAddr>().unwrap()), &h).map(|i| i.to_string())
    }

    #[test]
    fn o_endereco_do_cliente_e_o_que_o_proxy_viu() {
        const CF: &str = "cf-connecting-ip";
        const XFF: &str = "x-forwarded-for";
        let de = |ip: &str| Some(ip.to_string());
        let casos: &[(&str, &[(&'static str, &str)], Option<String>)] = &[
            // direto: o proprio computador, ou o par da rede, que nao escolhe o endereco
            ("127.0.0.1", &[], de("127.0.0.1")),
            (
                "192.168.0.9",
                &[(CF, "9.9.9.9"), (XFF, "8.8.8.8")],
                de("192.168.0.9"),
            ),
            // o tunel manda o mesmo endereco nos dois
            (
                "127.0.0.1",
                &[(CF, "200.1.2.3"), (XFF, "200.1.2.3")],
                de("200.1.2.3"),
            ),
            ("::1", &[(CF, "2001:db8::7")], de("2001:db8::7")),
            ("::ffff:127.0.0.1", &[(CF, "200.1.2.3")], de("200.1.2.3")),
            // o nginx acrescenta ao fim; o comeco e o CF sao do cliente
            (
                "127.0.0.1",
                &[(CF, "9.9.9.9"), (XFF, "8.8.8.8, 200.1.2.3")],
                de("200.1.2.3"),
            ),
            (
                "127.0.0.1",
                &[(XFF, "8.8.8.8"), (XFF, "200.1.2.3")],
                de("200.1.2.3"),
            ),
            (
                "127.0.0.1",
                &[(CF, "9.9.9.9"), ("x-real-ip", "200.1.2.3")],
                de("200.1.2.3"),
            ),
            // tunel e nginx na mesma maquina: o ultimo salto e' o proprio computador
            (
                "127.0.0.1",
                &[(CF, "200.1.2.3"), (XFF, "200.1.2.3, 127.0.0.1")],
                de("200.1.2.3"),
            ),
            (
                "127.0.0.1",
                &[(XFF, "200.1.2.3, ::ffff:127.0.0.1")],
                de("200.1.2.3"),
            ),
            // com a porta junto
            ("127.0.0.1", &[(XFF, "200.1.2.3:5123")], de("200.1.2.3")),
            (
                "127.0.0.1",
                &[(XFF, "[2001:db8::7]:443")],
                de("2001:db8::7"),
            ),
            // veio por proxy e nao se le: nao e' o proprio computador, nem vale o CF que o cliente escreveu
            (
                "127.0.0.1",
                &[(XFF, "8.8.8.8, unknown"), (CF, "9.9.9.9")],
                None,
            ),
            ("127.0.0.1", &[(XFF, "127.0.0.1"), (CF, "9.9.9.9")], None),
            ("127.0.0.1", &[(XFF, "200.1.2.3\u{e9}")], None),
            ("127.0.0.1", &[(CF, "127.0.0.1")], None),
            // cabecalho vazio e' como nao vir
            (
                "127.0.0.1",
                &[(XFF, " , "), (CF, "200.1.2.3")],
                de("200.1.2.3"),
            ),
        ];
        for (par, cabecalhos, esperado) in casos {
            assert_eq!(cliente(par, cabecalhos), *esperado, "{par} {cabecalhos:?}");
        }
    }

    #[test]
    fn sem_o_par_nao_se_sabe_o_endereco() {
        let mut h = HeaderMap::new();
        h.insert("cf-connecting-ip", HeaderValue::from_static("200.1.2.3"));
        assert_eq!(ip_do_cliente(None, &h), None);
    }
}
