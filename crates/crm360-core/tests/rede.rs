// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O uso pela rede: a configuracao, a autoridade da instalacao (gerada uma vez, guardada no banco, restrita a IP
//! privado e localhost) e o certificado do servidor (refeito quando o IP muda ou perto de vencer). A cadeia e'
//! conferida pelo verificador do rustls, o mesmo dos clientes em Rust.

use std::net::IpAddr;
use std::sync::Arc;

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::rede::{self, codigo};
use crm360_tipos::rede::ConfigRede;
use rustls::client::danger::ServerCertVerifier;
use rustls::client::WebPkiServerVerifier;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::RootCertStore;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};

const AGORA: OffsetDateTime = datetime!(2026-12-02 12:00:00 UTC);

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

/// Confere `folha` contra a `raiz` para o `nome`, no instante `em`.
fn confere(raiz: &[u8], folha: &[u8], nome: &str, em: OffsetDateTime) -> Result<(), rustls::Error> {
    // ring: o rustls marca obsoleto (sem troca de chaves pos-quantica); mantido de proposito, ver Cargo.toml
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut raizes = RootCertStore::empty();
    raizes.add(CertificateDer::from(raiz.to_vec())).unwrap();
    let v = WebPkiServerVerifier::builder(Arc::new(raizes))
        .build()
        .unwrap();
    let quando = UnixTime::since_unix_epoch(std::time::Duration::from_secs(
        u64::try_from(em.unix_timestamp()).unwrap(),
    ));
    v.verify_server_cert(
        &CertificateDer::from(folha.to_vec()),
        &[],
        &ServerName::try_from(nome.to_string()).unwrap(),
        &[],
        quando,
    )
    .map(|_| ())
}

#[tokio::test]
async fn nasce_desligada_na_8361_e_a_porta_e_conferida() {
    let b = banco().await;
    assert_eq!(rede::config(&b).await.unwrap(), ConfigRede::default());
    assert_eq!(ConfigRede::default().porta, 8361);
    for ruim in [0u16, 80, 1023] {
        match rede::salvar_config(
            &b,
            &ConfigRede {
                ligado: true,
                porta: ruim,
            },
            &Autor::sistema(),
        )
        .await
        {
            Err(Erro::Campos(v)) => assert_eq!(
                (v[0].campo.as_str(), v[0].codigo),
                ("porta", codigo::PORTA_INVALIDA)
            ),
            outro => panic!("{ruim}: {outro:?}"),
        }
    }
    let c = ConfigRede {
        ligado: true,
        porta: 8443,
    };
    assert_eq!(
        rede::salvar_config(&b, &c, &Autor::sistema())
            .await
            .unwrap(),
        c
    );
    assert_eq!(rede::config(&b).await.unwrap(), c);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM evento WHERE tipo = 'rede.configurada'")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn a_autoridade_nasce_uma_vez_e_o_certificado_vale_para_o_ip_da_rede_e_o_proprio_computador()
{
    let b = banco().await;
    assert_eq!(rede::autoridade(&b).await.unwrap(), None);
    let c = rede::certificados(&b, Some(ip("192.168.0.10")), AGORA)
        .await
        .unwrap();
    assert_eq!(
        rede::autoridade(&b).await.unwrap().as_deref(),
        Some(c.autoridade.as_slice())
    );
    for nome in ["192.168.0.10", "127.0.0.1", "localhost"] {
        confere(&c.autoridade, &c.folha, nome, AGORA).unwrap_or_else(|e| panic!("{nome}: {e:?}"));
    }
    // outro IP da rede nao esta no certificado
    assert!(confere(&c.autoridade, &c.folha, "192.168.0.11", AGORA).is_err());
    // de novo, mesmo IP: o mesmo certificado
    let d = rede::certificados(&b, Some(ip("192.168.0.10")), AGORA + Duration::days(1))
        .await
        .unwrap();
    assert_eq!(
        (d.autoridade.clone(), d.folha.clone()),
        (c.autoridade.clone(), c.folha.clone())
    );
    // o IP mudou: certificado novo, mesma autoridade
    let e = rede::certificados(&b, Some(ip("10.0.0.7")), AGORA + Duration::days(2))
        .await
        .unwrap();
    assert_eq!(e.autoridade, c.autoridade);
    assert_ne!(e.folha, c.folha);
    confere(
        &e.autoridade,
        &e.folha,
        "10.0.0.7",
        AGORA + Duration::days(2),
    )
    .unwrap();
    // perto de vencer (menos de 30 dias): refeito
    let tarde = AGORA + Duration::days(340);
    let f = rede::certificados(&b, Some(ip("10.0.0.7")), tarde)
        .await
        .unwrap();
    assert_ne!(f.folha, e.folha);
    confere(
        &f.autoridade,
        &f.folha,
        "10.0.0.7",
        tarde + Duration::days(300),
    )
    .unwrap();
    // o certificado vale um ano, nao mais
    assert!(confere(
        &f.autoridade,
        &f.folha,
        "10.0.0.7",
        tarde + Duration::days(370)
    )
    .is_err());
}

#[tokio::test]
async fn sem_rede_ou_com_ip_publico_o_certificado_e_so_do_proprio_computador() {
    let b = banco().await;
    let c = rede::certificados(&b, None, AGORA).await.unwrap();
    confere(&c.autoridade, &c.folha, "127.0.0.1", AGORA).unwrap();
    // IP publico fica fora: a autoridade nao vale para ele
    let d = rede::certificados(&b, Some(ip("200.10.20.30")), AGORA)
        .await
        .unwrap();
    confere(&d.autoridade, &d.folha, "localhost", AGORA).unwrap();
    assert!(confere(&d.autoridade, &d.folha, "200.10.20.30", AGORA).is_err());
    // rede de VPN (100.64/10) e IPv6 local (fc00::/7) sao rede interna: entram
    for interno in ["100.100.1.2", "fd00::5"] {
        let e = rede::certificados(&b, Some(ip(interno)), AGORA)
            .await
            .unwrap();
        confere(&e.autoridade, &e.folha, interno, AGORA)
            .unwrap_or_else(|x| panic!("{interno}: {x:?}"));
    }
}

#[tokio::test]
async fn a_autoridade_nao_serve_para_se_passar_por_site_da_internet() {
    let b = banco().await;
    let c = rede::certificados(&b, Some(ip("192.168.0.10")), AGORA)
        .await
        .unwrap();
    // quem roubasse a chave da autoridade e emitisse um certificado para um banco ou um IP publico
    for nome in ["www.banco.com.br", "8.8.8.8"] {
        let falsa = rede::emitir_para_teste(&b, nome, AGORA).await.unwrap();
        let r = confere(&c.autoridade, &falsa, nome, AGORA);
        assert!(r.is_err(), "{nome}: a restricao de nomes deixou passar");
    }
    // a mesma emissao para um IP privado passa (o teste morde pelo motivo certo)
    let boa = rede::emitir_para_teste(&b, "192.168.0.99", AGORA)
        .await
        .unwrap();
    confere(&c.autoridade, &boa, "192.168.0.99", AGORA).unwrap();
}

#[test]
fn impressao_digital_e_pem() {
    let i = rede::impressao(b"abc");
    // SHA-256 de "abc"
    assert!(i.starts_with("BA:78:16:BF:8F:01:CF:EA"), "{i}");
    assert_eq!(i.len(), 32 * 3 - 1);
    let p = rede::pem(&[0u8; 100]);
    assert!(p.starts_with("-----BEGIN CERTIFICATE-----\n"), "{p}");
    assert!(p.ends_with("-----END CERTIFICATE-----\n"), "{p}");
    assert!(p.lines().all(|l| l.len() <= 64), "{p}");
}
