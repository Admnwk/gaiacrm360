// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A rede segura, sem rede: a classe de cada endereco, a conferencia do endereco do destino e a resolucao.

use std::net::IpAddr;
use std::str::FromStr;

use crm360_saida::rede::{
    classe, conferir_enderecos, conferir_url, permitido, Classe, Recusa, Resolvedor,
};
use reqwest::dns::{Name, Resolve};

fn c(ip: &str) -> Classe {
    classe(IpAddr::from_str(ip).unwrap())
}

#[test]
fn proprio_computador() {
    for ip in ["127.0.0.1", "127.255.255.254", "::1"] {
        assert_eq!(c(ip), Classe::Local, "{ip}");
    }
}

#[test]
fn rede_interna_inclui_cgnat_e_ipv6_local() {
    for ip in [
        "10.0.0.1",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.10",
        "100.64.0.1",
        "100.127.255.254",
        "fd00::1",
        "fc12::1",
    ] {
        assert_eq!(c(ip), Classe::Interna, "{ip}");
    }
}

#[test]
fn proibidos() {
    for ip in [
        "0.0.0.0",
        "0.1.2.3",
        "169.254.169.254",
        "192.0.0.9",
        "192.0.2.1",
        "198.18.0.1",
        "198.51.100.1",
        "203.0.113.7",
        "224.0.0.1",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "fe80::1",
        "ff02::1",
        "2001:db8::1",
        "2001:0:4136:e378::1",
        "::7f00:1",
        "100::1",
    ] {
        assert_eq!(c(ip), Classe::Proibida, "{ip}");
    }
}

#[test]
fn ipv4_escondido_no_ipv6_vale_pelo_ipv4() {
    assert_eq!(c("::ffff:127.0.0.1"), Classe::Local);
    assert_eq!(c("::ffff:10.0.0.1"), Classe::Interna);
    assert_eq!(c("::ffff:169.254.169.254"), Classe::Proibida);
    assert_eq!(c("64:ff9b::7f00:1"), Classe::Local, "NAT64");
    assert_eq!(
        c("64:ff9b::a9fe:a9fe"),
        Classe::Proibida,
        "NAT64 dos metadados"
    );
    assert_eq!(c("2002:7f00:1::"), Classe::Local, "6to4");
    assert_eq!(
        c("2002:c0a8:0101::1"),
        Classe::Interna,
        "6to4 de 192.168.1.1"
    );
    assert_eq!(c("::ffff:8.8.8.8"), Classe::Publico);
}

#[test]
fn publicos() {
    for ip in [
        "8.8.8.8",
        "1.1.1.1",
        "100.63.255.255",
        "100.128.0.1",
        "172.32.0.1",
        "2606:4700::1111",
    ] {
        assert_eq!(c(ip), Classe::Publico, "{ip}");
    }
}

#[test]
fn permissao_por_classe() {
    let ip = |s: &str| IpAddr::from_str(s).unwrap();
    assert_eq!(
        permitido(ip("10.0.0.1"), false, false),
        Err("saida.rede_interna")
    );
    assert_eq!(permitido(ip("10.0.0.1"), true, false), Ok(()));
    assert_eq!(
        permitido(ip("127.0.0.1"), true, false),
        Err("saida.rede_proibida"),
        "rede interna nao e' o servidor"
    );
    assert_eq!(
        permitido(ip("127.0.0.1"), false, true),
        Ok(()),
        "so' no teste"
    );
    assert_eq!(
        permitido(ip("169.254.169.254"), true, true),
        Err("saida.rede_proibida"),
        "nunca"
    );
    assert_eq!(permitido(ip("8.8.8.8"), false, false), Ok(()));
}

#[test]
fn endereco_do_destino() {
    let ok = |u: &str, i: bool, l: bool| conferir_url(u, i, l).map(|_| ());
    assert_eq!(
        ok("https://erp.exemplo.com.br/avisos", false, false),
        Ok(())
    );
    assert_eq!(
        ok("https://erp.exemplo.com.br:8443/a", false, false),
        Ok(())
    );
    assert_eq!(
        ok("http://erp.exemplo.com.br/a", false, false),
        Err("saida.url_sem_https")
    );
    assert_eq!(ok("http://192.168.0.10:8080/a", true, false), Ok(()));
    assert_eq!(
        ok("https://erp.exemplo.com.br:22/a", false, false),
        Err("saida.url_porta")
    );
    assert_eq!(
        ok("https://u:s@erp.exemplo.com.br/a", false, false),
        Err("saida.url_com_senha")
    );
    assert_eq!(
        ok("ftp://erp.exemplo.com.br/a", false, false),
        Err("saida.url_invalida")
    );
    assert_eq!(
        ok("nao e endereco", false, false),
        Err("saida.url_invalida")
    );
    assert_eq!(
        ok("https://localhost/a", false, false),
        Err("saida.rede_proibida")
    );
    assert_eq!(
        ok("https://x.localhost/a", true, false),
        Err("saida.rede_proibida")
    );
    assert_eq!(
        ok("https://169.254.169.254/latest", true, false),
        Err("saida.rede_proibida")
    );
    assert_eq!(
        ok("https://[::ffff:7f00:1]/a", false, false),
        Err("saida.rede_proibida")
    );
    assert_eq!(
        ok("https://10.1.2.3/a", false, false),
        Err("saida.rede_interna")
    );
}

#[test]
fn numero_escrito_de_outro_jeito_e_o_mesmo_endereco() {
    // o endereco e' lido como o navegador le: 2130706433, 0x7f.1 e 017700000001 sao 127.0.0.1
    for u in [
        "https://2130706433/a",
        "https://0x7f.1/a",
        "https://017700000001/a",
        "https://127.1/a",
    ] {
        assert_eq!(
            conferir_url(u, true, false).map(|_| ()),
            Err("saida.rede_proibida"),
            "{u}"
        );
    }
}

#[tokio::test]
async fn resolucao_recusa_nome_que_aponta_para_dentro() {
    let r = Resolvedor {
        rede_interna: true,
        local: false,
    };
    let e = match r.resolve(Name::from_str("localhost").unwrap()).await {
        Err(e) => e,
        Ok(_) => panic!("localhost resolveu e passou"),
    };
    let recusa = e
        .downcast_ref::<Recusa>()
        .expect("a recusa e' do resolvedor");
    assert_eq!(recusa.0, "saida.rede_proibida");
    let teste = Resolvedor {
        rede_interna: false,
        local: true,
    };
    let v: Vec<_> = teste
        .resolve(Name::from_str("localhost").unwrap())
        .await
        .unwrap()
        .collect();
    assert!(
        !v.is_empty() && v.iter().all(|a| a.ip().is_loopback()),
        "{v:?}"
    );
}

#[test]
fn lista_misturada_recusa_o_nome_inteiro() {
    let a = |s: &str| std::net::SocketAddr::new(IpAddr::from_str(s).unwrap(), 443);
    assert_eq!(conferir_enderecos(&[a("8.8.8.8")], false, false), Ok(()));
    assert_eq!(
        conferir_enderecos(&[a("8.8.8.8"), a("10.0.0.5")], false, false),
        Err("saida.rede_interna"),
        "um endereco de dentro no meio recusa tudo"
    );
    assert_eq!(
        conferir_enderecos(&[a("1.1.1.1"), a("169.254.169.254")], true, true),
        Err("saida.rede_proibida")
    );
    assert_eq!(
        conferir_enderecos(&[], false, false),
        Err("saida.nome_nao_resolve")
    );
}
