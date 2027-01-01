// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As rotas de `/api/v1`, por assunto, e os leitores que todas usam.

use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName};
use crm360_core::erro::Erro;
use crm360_core::pessoa;
use crm360_core::sessao::Sessao;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::erro::{ErroHttp, Recusa, ResLimitada};
use crate::Estado;

pub(crate) mod anexos;
pub(crate) mod backup;
pub(crate) mod busca;
pub(crate) mod campos;
pub(crate) mod consentimento;
pub(crate) mod consulta;
pub(crate) mod email;
pub(crate) mod entradas;
pub(crate) mod fuso;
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

/// Segura quem ve os contatos mascarados e testa documentos, telefones ou e-mails inteiros em serie: a busca diz de quem e'
/// cada numero que acerta. Quem ja' ve o dado nao tem limite.
pub(crate) fn limitar_busca_inteira(e: &Estado, s: &Sessao, texto: &str) -> ResLimitada<()> {
    if s.visao().ver_pii {
        return Ok(());
    }
    let Some(valor) = pessoa::dado_inteiro(&e.banco, texto) else {
        return Ok(());
    };
    e.buscas_inteiras
        .tentar(s.eu.id, &valor, std::time::Instant::now())
        .map_err(|falta| {
            tracing::warn!(
                usuario = s.eu.id,
                "muitas buscas por documento ou contato inteiro"
            );
            Recusa::Limite(Erro::Conflito("pessoa.muitas_buscas"), falta)
        })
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
/// vale sozinho (o tunel da Cloudflare manda o mesmo endereco nos dois). E' a regra de quem nao configurou nada: o
/// servidor nao sabe quais deles o proxy escreve. Quem sabe diz em [`crate::Config::cabecalho_do_proxy`].
static DO_PROXY: [HeaderName; 3] = [
    HeaderName::from_static("x-forwarded-for"),
    HeaderName::from_static("x-real-ip"),
    HeaderName::from_static("cf-connecting-ip"),
];

/// `par` e' quem abriu a conexao. Do cabecalho vale o ULTIMO endereco que nao e' o proprio computador: o comeco da
/// lista e' o que o cliente quiser. Veio por proxy e o endereco nao se le: `None` (o limite conta todos juntos e
/// ninguem passa por "proprio computador"), nunca o par. Com `so`, os outros cabecalhos
/// nao dizem o endereco, e o pedido sem ele tambem nao se sabe de onde veio (nome digitado errado, por exemplo).
pub(crate) fn ip_do_cliente(
    par: Option<IpAddr>,
    h: &HeaderMap,
    so: Option<&HeaderName>,
) -> Option<IpAddr> {
    // o ouvinte nas duas familias entrega o IPv4 escrito como IPv6
    let par = par?.to_canonical();
    if !par.is_loopback() {
        return Some(par);
    }
    let nomes = so.map_or(DO_PROXY.as_slice(), std::slice::from_ref);
    for nome in nomes {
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
    // o proxy se mostrou por um cabecalho que nao diz o endereco: nao e' o proprio computador
    let por_proxy = so.is_some() || h.contains_key("forwarded");
    (!por_proxy).then_some(par)
}

/// `1.2.3.4`, `1.2.3.4:5123`, `2001:db8::1` ou `[2001:db8::1]:443` (ha' proxy que manda a porta junto).
fn endereco(t: &str) -> Option<IpAddr> {
    t.parse::<IpAddr>()
        .or_else(|_| t.parse::<SocketAddr>().map(|s| s.ip()))
        .ok()
        .map(|ip| ip.to_canonical())
}

impl FromRequestParts<Estado> for IpCliente {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, e: &Estado) -> Result<Self, Self::Rejection> {
        let Ok(Ip(par)) = Ip::from_request_parts(parts, e).await;
        let so = e.config.cabecalho_do_proxy.as_ref();
        let ip = ip_do_cliente(par, &parts.headers, so);
        if let (Some(nome), Some(_), None) = (so, par, ip) {
            // uma vez por partida: o registro nao cresce com quem repete o pedido
            static AVISO: std::sync::Once = std::sync::Once::new();
            AVISO.call_once(|| {
                tracing::warn!(
                    cabecalho = nome.as_str(),
                    "chegou pedido deste computador sem endereco no cabecalho do proxy: confira o nome em --cabecalho-do-proxy"
                );
            });
        }
        Ok(IpCliente(ip))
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

    fn cliente(
        par: &str,
        cabecalhos: &[(&'static str, &str)],
        so: Option<&'static str>,
    ) -> Option<String> {
        let mut h = HeaderMap::new();
        for (n, v) in cabecalhos {
            let v = HeaderValue::from_bytes(v.as_bytes()).unwrap();
            h.append(HeaderName::from_static(n), v);
        }
        let so = so.map(HeaderName::from_static);
        ip_do_cliente(Some(par.parse::<IpAddr>().unwrap()), &h, so.as_ref()).map(|i| i.to_string())
    }

    #[test]
    fn o_endereco_do_cliente_e_o_que_o_proxy_viu() {
        const CF: &str = "cf-connecting-ip";
        const XFF: &str = "x-forwarded-for";
        let de = |ip: &str| Some(ip.to_string());
        // quem abriu a conexao, os cabecalhos e o endereco esperado
        type Caso<'a> = (&'a str, &'a [(&'static str, &'a str)], Option<String>);
        let casos: &[Caso] = &[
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
            // o proxy que so' manda o `Forwarded` tambem se mostra
            ("127.0.0.1", &[("forwarded", "for=200.1.2.3")], None),
            // o ouvinte nas duas familias: o proprio computador chega como IPv6
            ("::ffff:127.0.0.1", &[], de("127.0.0.1")),
            // cabecalho vazio e' como nao vir
            (
                "127.0.0.1",
                &[(XFF, " , "), (CF, "200.1.2.3")],
                de("200.1.2.3"),
            ),
        ];
        for (par, cabecalhos, esperado) in casos {
            assert_eq!(
                cliente(par, cabecalhos, None),
                *esperado,
                "{par} {cabecalhos:?}"
            );
        }
    }

    #[test]
    fn sem_o_par_nao_se_sabe_o_endereco() {
        let mut h = HeaderMap::new();
        h.insert("cf-connecting-ip", HeaderValue::from_static("200.1.2.3"));
        assert_eq!(ip_do_cliente(None, &h, None), None);
    }

    #[test]
    fn com_o_cabecalho_do_proxy_configurado_so_ele_diz_o_endereco() {
        const CF: &str = "cf-connecting-ip";
        const XFF: &str = "x-forwarded-for";
        const REAL: &str = "x-real-ip";
        let de = |ip: &str| Some(ip.to_string());
        // Cloudflare e depois nginx: o fim da lista e' a borda da Cloudflare, a mesma para muitos clientes
        let dois = [(CF, "200.1.2.3"), (XFF, "200.1.2.3, 172.68.0.9")];
        assert_eq!(cliente("127.0.0.1", &dois, Some(CF)), de("200.1.2.3"));
        // nginx que so' escreve o X-Real-IP: a lista e' do cliente
        let so_real = [(REAL, "200.1.2.3"), (XFF, "8.8.8.8")];
        assert_eq!(cliente("127.0.0.1", &so_real, Some(REAL)), de("200.1.2.3"));
        // o proxy nao mandou o cabecalho combinado: nao se sabe quem e'
        assert_eq!(cliente("127.0.0.1", &so_real, Some(CF)), None);
        // sem cabecalho nenhum pode ser o nome errado na opcao: ninguem passa por proprio computador
        assert_eq!(cliente("127.0.0.1", &[], Some(CF)), None);
        assert_eq!(
            cliente("127.0.0.1", &[("true-client-ip", "200.1.2.3")], Some(CF)),
            None
        );
        // da rede, direto: o cabecalho segue ignorado
        assert_eq!(cliente("192.168.0.9", &dois, Some(CF)), de("192.168.0.9"));
    }
}
