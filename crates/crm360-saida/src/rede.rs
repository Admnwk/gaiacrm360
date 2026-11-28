// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A rede segura: para onde um aviso pode ir. O endereco do destino e' escolhido por quem cadastra; sem esta
//! conferencia, o servidor viraria uma porta para a propria maquina e para a rede interna (SSRF).
//!
//! Tres lugares conferem: o cadastro ([`conferir_url`]), cada envio (de novo, antes de sair) e a resolucao do nome
//! ([`Resolvedor`]), que e' a mesma que o conector usa para abrir a conexao: o endereco conferido e' o endereco
//! conectado, e um nome que passa a apontar para dentro (DNS rebinding) e' recusado na hora.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use crm360_core::mensagens::Codigo;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::{Host, Url};

/// A classe de um endereco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classe {
    /// Internet.
    Publico,
    /// Rede interna: RFC 1918, CGNAT (100.64.0.0/10, a rede de VPN como Tailscale) e IPv6 local (fc00::/7).
    Interna,
    /// O proprio computador (127.0.0.0/8, ::1).
    Local,
    /// Nunca: sem endereco, enlace local (inclui 169.254.169.254, os metadados de nuvem), multicast, reservado,
    /// documentacao, teste de desempenho e os formatos que escondem um IPv4 de outra classe.
    Proibida,
}

fn classe_v4(ip: Ipv4Addr) -> Classe {
    let [a, b, c, _] = ip.octets();
    match (a, b, c) {
        (127, _, _) => Classe::Local,
        (10, _, _) | (192, 168, _) => Classe::Interna,
        (172, 16..=31, _) | (100, 64..=127, _) => Classe::Interna,
        (0, _, _) | (169, 254, _) => Classe::Proibida,
        (192, 0, 0) | (192, 0, 2) | (192, 88, 99) | (198, 51, 100) | (203, 0, 113) => {
            Classe::Proibida
        }
        (198, 18..=19, _) => Classe::Proibida,
        (224..=255, _, _) => Classe::Proibida,
        _ => Classe::Publico,
    }
}

fn v4_de(seg: &[u16]) -> Ipv4Addr {
    let [a, b] = seg[0].to_be_bytes();
    let [c, d] = seg[1].to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

fn classe_v6(ip: Ipv6Addr) -> Classe {
    let s = ip.segments();
    if ip == Ipv6Addr::LOCALHOST {
        return Classe::Local;
    }
    if ip.is_unspecified() {
        return Classe::Proibida;
    }
    // IPv4 dentro do IPv6: vale a classe do IPv4 escondido
    if let Some(v4) = ip.to_ipv4_mapped() {
        return classe_v4(v4);
    }
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return classe_v4(v4_de(&s[6..]));
    }
    if s[0] == 0x2002 {
        return classe_v4(v4_de(&s[1..3]));
    }
    // compativel com IPv4 (::a.b.c.d, abandonado), NAT64 de uso local, Teredo, documentacao, descarte
    if s[..6] == [0; 6]
        || (s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1)
        || (s[0] == 0x2001 && s[1] == 0)
        || (s[0] == 0x2001 && s[1] == 0x0db8)
        || s[..4] == [0x100, 0, 0, 0]
    {
        return Classe::Proibida;
    }
    match s[0] {
        0xfc00..=0xfdff => Classe::Interna,
        // enlace local, local de site (abandonado), multicast
        0xfe80..=0xffff => Classe::Proibida,
        // so' 2000::/3 e' unicast global
        0x2000..=0x3fff => Classe::Publico,
        _ => Classe::Proibida,
    }
}

/// A classe do endereco.
pub fn classe(ip: IpAddr) -> Classe {
    match ip {
        IpAddr::V4(v4) => classe_v4(v4),
        IpAddr::V6(v6) => classe_v6(v6),
    }
}

/// Se um aviso pode ir para `ip`. `rede_interna` = o destino foi marcado assim pelo administrador; `local` = o
/// servidor foi aberto com a opcao de console para teste (aceita tambem o proprio computador).
pub fn permitido(ip: IpAddr, rede_interna: bool, local: bool) -> Result<(), Codigo> {
    match classe(ip) {
        Classe::Publico => Ok(()),
        Classe::Interna if rede_interna || local => Ok(()),
        Classe::Interna => Err("saida.rede_interna"),
        Classe::Local if local => Ok(()),
        Classe::Local | Classe::Proibida => Err("saida.rede_proibida"),
    }
}

/// Portas aceitas para destino na internet (alem da padrao do `https`).
const PORTAS_PUBLICAS: &[u16] = &[443, 8443];

/// Confere o endereco do destino: `https` (ou `http` so' na rede interna e no teste), sem usuario nem senha, porta
/// padrao fora da rede interna, e o numero, quando o endereco e' um numero. Um nome se confere na resolucao.
pub fn conferir_url(texto: &str, rede_interna: bool, local: bool) -> Result<Url, Codigo> {
    let url = Url::parse(texto.trim()).map_err(|_| "saida.url_invalida")?;
    let livre = rede_interna || local;
    match url.scheme() {
        "https" => {}
        "http" if livre => {}
        "http" => return Err("saida.url_sem_https"),
        _ => return Err("saida.url_invalida"),
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("saida.url_com_senha");
    }
    if let Some(p) = url.port() {
        if !livre && !PORTAS_PUBLICAS.contains(&p) {
            return Err("saida.url_porta");
        }
    }
    match url.host() {
        None => return Err("saida.url_invalida"),
        Some(Host::Ipv4(ip)) => permitido(IpAddr::V4(ip), rede_interna, local)?,
        Some(Host::Ipv6(ip)) => permitido(IpAddr::V6(ip), rede_interna, local)?,
        Some(Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            if (d == "localhost" || d.ends_with(".localhost")) && !local {
                return Err("saida.rede_proibida");
            }
        }
    }
    Ok(url)
}

/// O motivo da recusa na resolucao, para quem le o erro do envio.
#[derive(Debug)]
pub struct Recusa(pub Codigo);

impl std::fmt::Display for Recusa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Recusa {}

/// A resolucao de nome que so' devolve endereco permitido: um endereco proibido entre os devolvidos recusa o nome
/// inteiro (nada de escolher o "bom" de uma lista misturada).
#[derive(Debug, Clone, Copy)]
pub struct Resolvedor {
    /// O destino pode estar na rede interna.
    pub rede_interna: bool,
    /// Teste: aceita o proprio computador.
    pub local: bool,
}

/// Confere a lista resolvida.
pub fn conferir_enderecos(
    enderecos: &[SocketAddr],
    rede_interna: bool,
    local: bool,
) -> Result<(), Codigo> {
    if enderecos.is_empty() {
        return Err("saida.nome_nao_resolve");
    }
    for a in enderecos {
        permitido(a.ip(), rede_interna, local)?;
    }
    Ok(())
}

fn erro(r: Recusa) -> Box<dyn std::error::Error + Send + Sync> {
    Box::new(r)
}

impl Resolve for Resolvedor {
    fn resolve(&self, name: Name) -> Resolving {
        let nome = name.as_str().to_string();
        let (rede_interna, local) = (self.rede_interna, self.local);
        Box::pin(async move {
            let enderecos: Vec<SocketAddr> = tokio::net::lookup_host((nome.as_str(), 0))
                .await
                .map_err(|_| erro(Recusa("saida.nome_nao_resolve")))?
                .collect();
            conferir_enderecos(&enderecos, rede_interna, local).map_err(|c| erro(Recusa(c)))?;
            let lista: Addrs = Box::new(enderecos.into_iter());
            Ok(lista)
        })
    }
}
