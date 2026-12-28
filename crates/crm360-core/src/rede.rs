// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O uso pela equipe a partir de outros computadores da rede: a configuracao, a autoridade desta instalacao e o
//! certificado do servidor. Quem abre a porta e cifra a conexao e' o executavel; aqui ficam so' as regras e os
//! certificados.
//!
//! Regras:
//! * nasce DESLIGADO; quem liga e' o administrador; vale ao abrir o programa de novo;
//! * a autoridade e' gerada uma vez, guardada no banco (cifrado inteiro) e vale 10 anos; vencida, sai uma nova, que a
//!   equipe instala. A gravada que nao se le e' erro, nunca uma nova por cima. Ela so' pode assinar para
//!   IP privado e `localhost` (restricao de nomes): instalada como raiz nos computadores da equipe, nao serve para se
//!   passar por site nenhum da internet, nem se a chave vazar;
//! * o certificado do servidor vale 1 ano para `localhost`, `127.0.0.1` e o IP da maquina na rede (so' se for
//!   privado); e' refeito quando o IP muda ou faltam menos de 30 dias.

use std::net::IpAddr;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use crm360_tipos::rede::ConfigRede;
use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType, GeneralSubtree,
    IsCa, KeyPair, KeyUsagePurpose, NameConstraints,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use time::{Date, Duration, Month, OffsetDateTime};

use crate::banco::Banco;
use crate::configuracao;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::tempo;

/// Tipos de evento.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// A configuracao do uso pela rede mudou (trilha); `dados`: `ligado`, `porta`.
    pub const CONFIGURADA: Codigo = "rede.configurada";
}

/// Os codigos do uso pela rede.
pub mod codigo {
    use crate::mensagens::Codigo;

    /// Porta fora de 1024 a 65535.
    pub const PORTA_INVALIDA: Codigo = "rede.porta_invalida";
    /// A autoridade gravada nao se le.
    pub const AUTORIDADE_ILEGIVEL: Codigo = "rede.autoridade_ilegivel";
}

const CHAVE_CONFIG: &str = "rede";
const CHAVE_TLS: &str = "rede_certificados";

/// Quanto vale a autoridade.
pub const VALIDADE_AUTORIDADE: Duration = Duration::days(3650);
/// Quanto vale o certificado do servidor.
pub const VALIDADE_FOLHA: Duration = Duration::days(365);
/// Com menos que isto pela frente, o certificado do servidor e' refeito.
pub const RENOVAR_ANTES: Duration = Duration::days(30);

/// A configuracao (a padrao, desligada, se ninguem mudou).
pub async fn config(b: &Banco) -> Resultado<ConfigRede> {
    let mut c = b.pool().acquire().await?;
    let (gravada, rev) = configuracao::ler_com_rev::<ConfigRede>(b, &mut c, CHAVE_CONFIG).await?;
    Ok(ConfigRede {
        rev,
        // CALADO-OK: `None` = ninguem gravou ainda, e a tela mostra o padrao; o ilegivel ja' subiu como erro
        ..gravada.unwrap_or_default()
    })
}

/// Grava a configuracao, com o registro na trilha.
pub async fn salvar_config(b: &Banco, c: &ConfigRede, autor: &Autor) -> Resultado<ConfigRede> {
    if c.porta < 1024 {
        return Err(Erro::Campos(vec![Problema::novo(
            "porta",
            codigo::PORTA_INVALIDA,
        )]));
    }
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    configuracao::conferir_rev::<ConfigRede>(b, &mut tx, CHAVE_CONFIG, c.rev, |_| true).await?;
    let rev = configuracao::gravar(b, &mut tx, CHAVE_CONFIG, c, &em, autor.usuario_id).await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::CONFIGURADA,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "ligado": c.ligado, "porta": c.porta }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(ConfigRede { rev, ..*c })
}

// ------------------------------------------------------------------ certificados

/// O que o executavel usa para cifrar: a autoridade, o certificado do servidor e a chave dele (DER, PKCS#8).
#[derive(Clone, PartialEq, Eq)]
pub struct Certificados {
    /// A autoridade (o que a equipe instala).
    pub autoridade: Vec<u8>,
    /// O certificado do servidor.
    pub folha: Vec<u8>,
    /// A chave do certificado do servidor (PKCS#8).
    pub chave: Vec<u8>,
}

impl std::fmt::Debug for Certificados {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Certificados")
            .field("autoridade", &impressao(&self.autoridade))
            .finish_non_exhaustive()
    }
}

/// O que fica no banco (base64). A chave da autoridade nunca sai dele.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Guardados {
    nome: String,
    autoridade: String,
    autoridade_chave: String,
    folha: String,
    folha_chave: String,
    folha_nomes: Vec<String>,
    folha_ate: String,
}

fn interno(e: impl std::fmt::Display) -> Erro {
    Erro::Interno(format!("certificado: {e}"))
}

fn de64(s: &str) -> Resultado<Vec<u8>> {
    STANDARD.decode(s).map_err(interno)
}

/// O IP pode estar no certificado: privado, da rede interna ou o proprio computador (a restricao da autoridade).
fn ip_permitido(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, ..] = v.octets();
            v.is_loopback() || v.is_private() || (a == 100 && (64..=127).contains(&b))
        }
        IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// A restricao de nomes da autoridade.
fn restricao() -> NameConstraints {
    let rede = |ip: &str, prefixo: u8| {
        GeneralSubtree::IpAddress(CidrSubnet::from_addr_prefix(
            ip.parse().unwrap_or(IpAddr::from([0, 0, 0, 0])),
            prefixo,
        ))
    };
    NameConstraints {
        permitted_subtrees: vec![
            rede("10.0.0.0", 8),
            rede("172.16.0.0", 12),
            rede("192.168.0.0", 16),
            rede("100.64.0.0", 10),
            rede("127.0.0.0", 8),
            rede("fc00::", 7),
            rede("::1", 128),
            GeneralSubtree::DnsName("localhost".into()),
        ],
        excluded_subtrees: Vec::new(),
    }
}

fn params_da_autoridade(nome: &str) -> CertificateParams {
    let mut p = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::OrganizationName, "gaiacrm360");
    dn.push(DnType::CommonName, nome);
    p.distinguished_name = dn;
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    p.name_constraints = Some(restricao());
    p
}

fn nova_autoridade(agora: OffsetDateTime) -> Resultado<Guardados> {
    let mut sufixo = [0u8; 4];
    crate::acaso::encher(&mut sufixo)?;
    let nome = format!(
        "gaiacrm360 autoridade desta instalacao {}",
        crate::acaso::hex(&sufixo)
    );
    let chave = KeyPair::generate().map_err(interno)?;
    let mut p = params_da_autoridade(&nome);
    p.not_before = agora - Duration::days(1);
    p.not_after = agora + VALIDADE_AUTORIDADE;
    let cert = p.self_signed(&chave).map_err(interno)?;
    Ok(Guardados {
        nome,
        autoridade: STANDARD.encode(cert.der()),
        autoridade_chave: STANDARD.encode(chave.serialize_der()),
        ..Guardados::default()
    })
}

/// Assina um certificado de servidor para `nomes` com a autoridade guardada. Devolve (certificado, chave).
fn assinar(
    g: &Guardados,
    nomes: &[String],
    agora: OffsetDateTime,
) -> Resultado<(Vec<u8>, Vec<u8>)> {
    let chave_ca = KeyPair::try_from(de64(&g.autoridade_chave)?.as_slice()).map_err(interno)?;
    let emissor = rcgen::Issuer::new(params_da_autoridade(&g.nome), chave_ca);
    let chave = KeyPair::generate().map_err(interno)?;
    let mut p = CertificateParams::new(nomes.to_vec()).map_err(interno)?;
    let mut dn = DistinguishedName::new();
    dn.push(DnType::OrganizationName, "gaiacrm360");
    p.distinguished_name = dn;
    p.is_ca = IsCa::ExplicitNoCa;
    p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    p.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    p.not_before = agora - Duration::days(1);
    p.not_after = agora + VALIDADE_FOLHA;
    let cert = p.signed_by(&chave, &emissor).map_err(interno)?;
    Ok((cert.der().to_vec(), chave.serialize_der()))
}

/// O que esta gravado; `None` = o uso pela rede nunca foi ligado. Gravado sem autoridade tambem nao se le: ela nasce
/// junto com a linha.
async fn guardados(c: &mut SqliteConnection) -> Resultado<Option<Guardados>> {
    // codigo proprio: refazer a configuracao na tela nao conserta isto, e outra autoridade derrubaria quem ja' instalou
    // a desta
    let ilegivel = Err(Erro::Conflito(codigo::AUTORIDADE_ILEGIVEL));
    match configuracao::ler::<Guardados>(c, CHAVE_TLS).await {
        Ok(Some(g)) if g.autoridade.is_empty() || g.autoridade_chave.is_empty() => {
            tracing::error!(chave = CHAVE_TLS, "gravado sem autoridade");
            ilegivel
        }
        Err(Erro::Conflito(configuracao::ILEGIVEL)) => ilegivel,
        outro => outro,
    }
}

async fn guardar(c: &mut SqliteConnection, g: &Guardados) -> Resultado<()> {
    sqlx::query(
        "INSERT INTO configuracao (chave, valor, atualizado_em) VALUES (?, ?, ?)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor, atualizado_em = excluded.atualizado_em",
    )
    .bind(CHAVE_TLS)
    .bind(serde_json::to_string(g)?)
    .bind(tempo::agora_texto())
    .execute(c)
    .await?;
    Ok(())
}

/// Um `Time` do X.509 (`UTCTime` ou `GeneralizedTime`, em UTC) no comeco de `b`, e quantos bytes ele ocupa.
fn hora_do_certificado(b: &[u8]) -> Option<(OffsetDateTime, usize)> {
    let (tag, n) = (*b.first()?, usize::from(*b.get(1)?));
    let t = std::str::from_utf8(b.get(2..2 + n)?)
        .ok()?
        .strip_suffix('Z')?;
    let (ano, resto) = match (tag, n) {
        (0x17, 13) => {
            let a: i32 = t.get(..2)?.parse().ok()?;
            (if a < 50 { 2000 + a } else { 1900 + a }, t.get(2..)?)
        }
        (0x18, 15) => (t.get(..4)?.parse().ok()?, t.get(4..)?),
        _ => return None,
    };
    // CALADO-OK: `None` = validade nao lida; `certificados` avisa no registro e segue com a autoridade gravada
    let par = |i: usize| resto.get(i..i + 2)?.parse::<u8>().ok();
    let dia = Date::from_calendar_date(ano, Month::try_from(par(0)?).ok()?, par(2)?).ok()?;
    let em = dia.with_hms(par(4)?, par(6)?, par(8)?).ok()?.assume_utc();
    Some((em, 2 + n))
}

/// Ate' quando vale o certificado (DER): o fim do `Validity`, a sequencia de duas horas. `None` = nao achou.
fn vale_ate(der: &[u8]) -> Option<OffsetDateTime> {
    (0..der.len()).find_map(|i| {
        if der[i] != 0x30 {
            return None;
        }
        let corpo = der.get(i + 2..)?;
        let (_, n) = hora_do_certificado(corpo)?;
        let (ate, m) = hora_do_certificado(corpo.get(n..)?)?;
        (usize::from(der[i + 1]) == n + m).then_some(ate)
    })
}

/// Os certificados para cifrar a conexao: cria a autoridade na 1a vez (e de novo quando ela vence: nenhum computador
/// confia mais na vencida) e refaz o do servidor quando os nomes mudaram (o IP da maquina na rede) ou ele esta perto
/// de vencer. `ip` = o IP da maquina na rede (fica de fora se nao for privado). Le e grava na mesma transacao: dois
/// ao mesmo tempo saem com a mesma autoridade.
pub async fn certificados(
    b: &Banco,
    ip: Option<IpAddr>,
    agora: OffsetDateTime,
) -> Resultado<Certificados> {
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let mut g = match guardados(&mut tx).await? {
        Some(g) => match vale_ate(&de64(&g.autoridade)?) {
            Some(ate) if agora >= ate => {
                tracing::warn!("uso pela rede: a autoridade venceu; a nova precisa ser instalada nos computadores da equipe");
                nova_autoridade(agora)?
            }
            Some(_) => g,
            // a que nao se le nao se troca: a nova teria de ser instalada em todos os computadores
            None => {
                tracing::error!(
                    "uso pela rede: a validade da autoridade nao se le; ela continua em uso"
                );
                g
            }
        },
        None => nova_autoridade(agora)?,
    };
    let mut nomes = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    if let Some(ip) = ip.filter(|i| ip_permitido(*i) && !i.is_loopback()) {
        nomes.push(ip.to_string());
    }
    let vence = tempo::ler(&g.folha_ate);
    let refazer = g.folha.is_empty()
        || g.folha_nomes != nomes
        || vence.is_none_or(|v| v - agora < RENOVAR_ANTES);
    if refazer {
        let (folha, chave) = assinar(&g, &nomes, agora)?;
        g.folha = STANDARD.encode(folha);
        g.folha_chave = STANDARD.encode(chave);
        g.folha_nomes = nomes;
        g.folha_ate = tempo::texto(agora + VALIDADE_FOLHA);
        guardar(&mut tx, &g).await?;
    }
    tx.commit().await?;
    Ok(Certificados {
        autoridade: de64(&g.autoridade)?,
        folha: de64(&g.folha)?,
        chave: de64(&g.folha_chave)?,
    })
}

/// So' para teste: um certificado assinado pela autoridade guardada para um nome qualquer (a restricao de nomes tem
/// de recusar o de fora).
pub async fn emitir_para_teste(b: &Banco, nome: &str, agora: OffsetDateTime) -> Resultado<Vec<u8>> {
    let g = guardados(&mut *b.pool().acquire().await?)
        .await?
        .ok_or(Erro::NaoEncontrado)?;
    Ok(assinar(&g, &[nome.to_string()], agora)?.0)
}

/// A autoridade desta instalacao (DER), se ja' existe.
pub async fn autoridade(b: &Banco) -> Resultado<Option<Vec<u8>>> {
    guardados(&mut *b.pool().acquire().await?)
        .await?
        .map(|g| de64(&g.autoridade))
        .transpose()
}

/// A impressao digital SHA-256 (`AA:BB:...`), para conferir no outro computador.
pub fn impressao(der: &[u8]) -> String {
    Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// O certificado em PEM (o arquivo `.crt` que o Windows e o celular instalam).
pub fn pem(der: &[u8]) -> String {
    let b64 = STANDARD.encode(der);
    let mut s = String::from("-----BEGIN CERTIFICATE-----\n");
    for pedaco in b64.as_bytes().chunks(64) {
        s.push_str(&String::from_utf8_lossy(pedaco));
        s.push('\n');
    }
    s.push_str("-----END CERTIFICATE-----\n");
    s
}
