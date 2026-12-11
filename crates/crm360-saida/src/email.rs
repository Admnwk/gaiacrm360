// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O e-mail pela rede (SMTP). A regra e' do nucleo (`crm360_core::email`); aqui so' se conversa com o servidor,
//! uma etapa de cada vez, e cada etapa diz o que deu errado com um codigo (nunca o texto cru do servidor):
//!
//! 1. o nome do servidor e' resolvido aqui e cada endereco passa pela rede segura (internet e rede interna sim; o
//!    proprio computador so' com a opcao local de teste; enlace local e metadados de nuvem nunca). A conexao vai para
//!    o endereco conferido, com o nome no certificado;
//! 2. cifra desde o inicio, ou STARTTLS obrigatorio: servidor que nao oferece a cifra e' recusado ANTES do login, e
//!    o login so' sai por conexao cifrada;
//! 3. login (PLAIN ou LOGIN), quando ha' usuario e senha;
//! 4. envio: remetente, destinatario e o texto, com `Message-ID` proprio e `Date`.
//!
//! O certificado do servidor e' conferido pelo verificador do sistema, o mesmo do cliente de avisos. A opcao local
//! aceita, alem dele, uma autoridade de teste (o servidor falso dos testes).

use std::error::Error as _;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use crm360_core::email::{self as regra, codigo, Destino, Mensagem, ServidorEmail};
use crm360_core::mensagens::Codigo;
use crm360_tipos::email::{Seguranca, TesteEmail};
use lettre::message::header::ContentType;
use lettre::message::Mailbox;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{
    AsyncSmtpConnection, Certificate, CertificateStore, TlsParameters,
};
use lettre::transport::smtp::extension::ClientId;
use lettre::transport::smtp::Error as ErroSmtp;
use lettre::{Address, Message};

use crate::rede;

/// Quanto a conversa inteira (conectar, cifrar, entrar, enviar) pode levar.
pub const TEMPO: Duration = Duration::from_secs(15);

/// O envio de e-mail.
#[derive(Debug, Clone)]
pub struct Email {
    local: bool,
    raizes: Vec<Vec<u8>>,
    tempo: Duration,
}

/// O que deu errado: o codigo e, quando o servidor recusou, o numero da resposta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Falha {
    codigo: Codigo,
    resposta: Option<u16>,
}

impl Falha {
    fn de(codigo: Codigo) -> Self {
        Self {
            codigo,
            resposta: None,
        }
    }
}

fn resultado(r: Result<Codigo, Falha>) -> TesteEmail {
    match r {
        Ok(c) => TesteEmail {
            ok: true,
            codigo: c.to_string(),
            ..TesteEmail::default()
        },
        Err(f) => TesteEmail {
            ok: false,
            codigo: f.codigo.to_string(),
            resposta: f.resposta,
            ..TesteEmail::default()
        },
    }
}

impl Email {
    /// O envio. `local` = aceita o proprio computador como servidor (so' a opcao de console para teste).
    pub fn nova(local: bool) -> Self {
        // o provedor de cifra do TLS: ja' instalado por outra parte do programa = segue com aquele
        // ring: o rustls marca obsoleto (sem troca de chaves pos-quantica); mantido de proposito, ver Cargo.toml
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        Self {
            local,
            raizes: Vec::new(),
            tempo: TEMPO,
        }
    }

    /// Teste: confia tambem nesta autoridade (certificado DER). So' vale com `local`; sem ele, e' ignorada.
    pub fn com_raiz_de_teste(mut self, der: &[u8]) -> Self {
        if self.local {
            self.raizes.push(der.to_vec());
        }
        self
    }

    /// Se ha' autoridade de teste.
    pub fn tem_raiz_de_teste(&self) -> bool {
        !self.raizes.is_empty()
    }

    /// Teste: outro limite de tempo para a conversa.
    pub fn com_tempo(mut self, tempo: Duration) -> Self {
        self.tempo = tempo;
        self
    }

    /// Se aceita o proprio computador (teste).
    pub fn local(&self) -> bool {
        self.local
    }

    /// O botao Testar: conecta, cifra e entra (sem enviar nada).
    pub async fn testar(&self, s: &ServidorEmail) -> TesteEmail {
        let r = tokio::time::timeout(self.tempo, async {
            let mut c = self.abrir(s).await?;
            let _ = c.quit().await;
            Ok(codigo::OK)
        })
        .await
        .unwrap_or(Err(Falha::de(codigo::TEMPO_ESGOTADO)));
        resultado(r)
    }

    /// Envia um e-mail de texto simples.
    pub async fn enviar(&self, s: &ServidorEmail, para: &Destino, m: &Mensagem) -> TesteEmail {
        match regra::message_id(&s.remetente) {
            Ok(id) => self.enviar_com_id(s, para, m, id).await,
            Err(_) => resultado(Err(Falha::de(codigo::PROTOCOLO))),
        }
    }

    /// Envia com o Message-ID dado (o aviso guarda o id quando o servidor aceita).
    pub async fn enviar_com_id(
        &self,
        s: &ServidorEmail,
        para: &Destino,
        m: &Mensagem,
        id: String,
    ) -> TesteEmail {
        let msg = match montar(s, para, m, id) {
            Ok(x) => x,
            Err(f) => return resultado(Err(f)),
        };
        let r = tokio::time::timeout(self.tempo, async {
            let mut c = self.abrir(s).await?;
            match c.send(msg.envelope(), &msg.formatted()).await {
                Ok(_) => {
                    let _ = c.quit().await;
                    Ok(codigo::ENVIADO)
                }
                Err(e) => {
                    c.abort().await;
                    Err(falha_no_envio(&e))
                }
            }
        })
        .await
        .unwrap_or(Err(Falha::de(codigo::TEMPO_ESGOTADO)));
        resultado(r)
    }

    /// Os enderecos do servidor, todos conferidos pela rede segura (um proibido recusa o nome inteiro).
    async fn enderecos(&self, s: &ServidorEmail) -> Result<Vec<SocketAddr>, Falha> {
        let nome = nome_tls(s);
        let lista: Vec<SocketAddr> = match nome.parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, s.porta)],
            Err(_) => tokio::net::lookup_host((nome.as_str(), s.porta))
                .await
                .map_err(|_| Falha::de(codigo::NOME_NAO_RESOLVE))?
                .collect(),
        };
        if lista.is_empty() {
            return Err(Falha::de(codigo::NOME_NAO_RESOLVE));
        }
        for a in &lista {
            rede::permitido(a.ip(), true, self.local)
                .map_err(|_| Falha::de(codigo::REDE_PROIBIDA))?;
        }
        Ok(lista)
    }

    fn parametros(&self, s: &ServidorEmail) -> Result<TlsParameters, Falha> {
        let mut b = TlsParameters::builder(nome_tls(s));
        // com a autoridade de teste (so' local), so' ela vale: o verificador do sistema nao entra (no Windows ele
        // recusa a autoridade acrescentada, "assinatura nao pode ser verificada")
        if !self.raizes.is_empty() {
            b = b.certificate_store(CertificateStore::None);
        }
        for r in &self.raizes {
            let c = Certificate::from_der(r.clone()).map_err(|_| Falha::de(codigo::TLS))?;
            b = b.add_root_certificate(c);
        }
        b.build_rustls().map_err(|_| Falha::de(codigo::TLS))
    }

    /// Conecta, cifra e entra. Devolve a conexao pronta para enviar.
    async fn abrir(&self, s: &ServidorEmail) -> Result<AsyncSmtpConnection, Falha> {
        let enderecos = self.enderecos(s).await?;
        let tls = self.parametros(s)?;
        let ola = ClientId::default();
        let implicito = s.seguranca == Seguranca::Tls;
        let mut ultima = Falha::de(codigo::CONEXAO);
        let mut conexao = None;
        for a in enderecos {
            let cifra = implicito.then(|| tls.clone());
            match AsyncSmtpConnection::connect_tokio1(a, Some(self.tempo), &ola, cifra, None).await
            {
                Ok(c) => {
                    conexao = Some(c);
                    break;
                }
                Err(e) => {
                    ultima = falha_ao_conectar(&e);
                    // so' tenta o proximo endereco quando este nem conectou
                    if ultima.codigo != codigo::CONEXAO {
                        return Err(ultima);
                    }
                }
            }
        }
        let mut c = conexao.ok_or(ultima)?;
        if !implicito {
            if !c.can_starttls() {
                c.abort().await;
                return Err(Falha::de(codigo::SEM_STARTTLS));
            }
            if let Err(e) = c.starttls(tls, &ola).await {
                c.abort().await;
                return Err(falha_ao_conectar(&e));
            }
        }
        // o login nunca sai por conexao em claro
        if !c.is_encrypted() {
            c.abort().await;
            return Err(Falha::de(codigo::SEM_STARTTLS));
        }
        if s.com_login() {
            let cred = Credentials::new(s.usuario.clone(), s.senha.clone());
            if let Err(e) = c.auth(&[Mechanism::Plain, Mechanism::Login], &cred).await {
                c.abort().await;
                return Err(falha_no_login(&e));
            }
        }
        Ok(c)
    }
}

/// O nome que o certificado tem de ter: o servidor como foi gravado (o numero sem colchete).
fn nome_tls(s: &ServidorEmail) -> String {
    let t = s.servidor.trim();
    t.strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .unwrap_or(t)
        .to_string()
}

/// Monta o e-mail: cabecalhos pela [`regra::linha`] (nada de quebra de linha), remetente e destinatario pelo
/// endereco conferido, `Message-ID` proprio; o `Date` o construtor poe.
fn montar(s: &ServidorEmail, para: &Destino, m: &Mensagem, id: String) -> Result<Message, Falha> {
    let endereco = |e: &str| {
        e.parse::<Address>()
            .map_err(|_| Falha::de(codigo::RECUSADO))
    };
    let nome = |n: &str| {
        let l = regra::linha(n, regra::NOME_MAX);
        (!l.is_empty()).then_some(l)
    };
    Message::builder()
        .from(Mailbox::new(
            nome(&s.nome_remetente),
            endereco(&s.remetente)?,
        ))
        .to(Mailbox::new(nome(&para.nome), endereco(&para.email)?))
        .subject(regra::linha(&m.assunto, regra::ASSUNTO_MAX))
        .message_id(Some(id))
        .header(ContentType::TEXT_PLAIN)
        .body(m.texto.clone())
        .map_err(|_| Falha::de(codigo::RECUSADO))
}

/// O numero da resposta de recusa (535, 550...).
fn numero(e: &ErroSmtp) -> Option<u16> {
    e.status().and_then(|c| c.to_string().parse().ok())
}

/// A cifra falhou: o erro do rustls aparece na cadeia (direto ou dentro do erro de entrada e saida).
fn falhou_a_cifra(e: &ErroSmtp) -> bool {
    if e.is_tls() {
        return true;
    }
    let mut fonte = e.source();
    while let Some(f) = fonte {
        if f.downcast_ref::<rustls::Error>().is_some() {
            return true;
        }
        if let Some(io) = f.downcast_ref::<std::io::Error>() {
            if io
                .get_ref()
                .is_some_and(|i| i.downcast_ref::<rustls::Error>().is_some())
            {
                return true;
            }
        }
        fonte = f.source();
    }
    false
}

/// Respostas que dizem "login": exige login (530), recusou (535), mecanismo fraco demais (534), exige cifra para o
/// mecanismo (538).
fn e_de_login(n: Option<u16>) -> bool {
    matches!(n, Some(530 | 534 | 535 | 538))
}

/// Erro ao conectar ou ao cifrar.
fn falha_ao_conectar(e: &ErroSmtp) -> Falha {
    let resposta = numero(e);
    let codigo = if e.is_timeout() {
        codigo::TEMPO_ESGOTADO
    } else if falhou_a_cifra(e) {
        codigo::TLS
    } else if e.is_transient() {
        codigo::TEMPORARIO
    } else if e.is_permanent() {
        codigo::RECUSADO
    } else if e.is_response() || e.is_client() {
        codigo::PROTOCOLO
    } else {
        codigo::CONEXAO
    };
    Falha { codigo, resposta }
}

/// Erro no login.
fn falha_no_login(e: &ErroSmtp) -> Falha {
    let resposta = numero(e);
    let codigo = if e.is_timeout() {
        codigo::TEMPO_ESGOTADO
    } else if e.is_client() {
        // nenhum mecanismo em comum (o servidor nao oferece PLAIN nem LOGIN)
        codigo::AUTH_SEM_METODO
    } else if e.is_transient() && !e_de_login(resposta) {
        codigo::TEMPORARIO
    } else if e.is_permanent() || e.is_transient() {
        codigo::AUTH
    } else if e.is_response() {
        codigo::PROTOCOLO
    } else {
        codigo::CONEXAO
    };
    Falha { codigo, resposta }
}

/// Erro no envio (remetente, destinatario, texto).
fn falha_no_envio(e: &ErroSmtp) -> Falha {
    let resposta = numero(e);
    let codigo = if e.is_timeout() {
        codigo::TEMPO_ESGOTADO
    } else if e_de_login(resposta) {
        codigo::AUTH
    } else if e.is_transient() {
        codigo::TEMPORARIO
    } else if e.is_permanent() || e.is_client() {
        codigo::RECUSADO
    } else if e.is_response() {
        codigo::PROTOCOLO
    } else {
        codigo::CONEXAO
    };
    Falha { codigo, resposta }
}
