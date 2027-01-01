// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O e-mail pela rede contra um servidor SMTP falso neste computador: cifra desde o inicio ou STARTTLS obrigatorio,
//! login, recusa por etapa e a rede segura. O certificado do servidor falso e' gerado na hora por uma autoridade de
//! teste, que so' vale com a opcao local.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use crm360_core::email::{codigo, Destino, Mensagem, ServidorEmail};
use crm360_saida::email::Email;
use crm360_tipos::email::Seguranca;
use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::{self, ServerConfig};
use tokio_rustls::TlsAcceptor;

const USUARIO: &str = "avisos@exemplo.com.br";
const SENHA: &str = "senha do servidor";

/// A autoridade de teste e o certificado do servidor falso (`localhost` e `127.0.0.1`).
struct Certificados {
    raiz: Vec<u8>,
    servidor: Arc<ServerConfig>,
}

fn certificados() -> Certificados {
    // aws-lc-rs: inclui a troca de chaves pos-quantica (X25519MLKEM768)
    let provedor = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let _ = provedor.as_ref().clone().install_default();
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca = CertifiedIssuer::self_signed(ca, KeyPair::generate().unwrap()).unwrap();
    let chave = KeyPair::generate().unwrap();
    let folha = CertificateParams::new(vec!["localhost".to_string(), "127.0.0.1".to_string()])
        .unwrap()
        .signed_by(&chave, &ca)
        .unwrap();
    let config = ServerConfig::builder_with_provider(provedor)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![folha.der().clone(), ca.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(chave.serialize_der())),
        )
        .unwrap();
    Certificados {
        raiz: ca.der().to_vec(),
        servidor: Arc::new(config),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Modo {
    /// TLS desde o inicio.
    Implicito,
    /// Oferece STARTTLS.
    Starttls,
    /// Nao oferece STARTTLS (e anuncia o login em claro: o cliente nao pode cair nessa).
    SemStarttls,
    /// Aceita a conexao e nunca responde.
    Mudo,
}

#[derive(Debug, Default, Clone)]
struct Recebido {
    /// Todo comando recebido, na ordem (o AUTH com o valor trocado por `AUTH ...`).
    comandos: Vec<String>,
    /// Usuario e senha do AUTH PLAIN.
    login: Option<(String, String)>,
    mail_from: String,
    rcpt: Vec<String>,
    dados: String,
}

#[derive(Clone)]
struct Falso {
    modo: Modo,
    recusa_rcpt: bool,
    /// Quanto demora a aceitar o e-mail depois de receber o texto.
    demora: Duration,
    tls: Arc<ServerConfig>,
    recebido: Arc<Mutex<Recebido>>,
}

async fn subir(
    modo: Modo,
    recusa_rcpt: bool,
    c: &Certificados,
) -> (SocketAddr, Arc<Mutex<Recebido>>) {
    subir_lento(modo, recusa_rcpt, c, Duration::ZERO).await
}

async fn subir_lento(
    modo: Modo,
    recusa_rcpt: bool,
    c: &Certificados,
    demora: Duration,
) -> (SocketAddr, Arc<Mutex<Recebido>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let end = l.local_addr().unwrap();
    let recebido = Arc::new(Mutex::new(Recebido::default()));
    let f = Falso {
        modo,
        recusa_rcpt,
        demora,
        tls: Arc::clone(&c.servidor),
        recebido: Arc::clone(&recebido),
    };
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = l.accept().await else {
                return;
            };
            let f = f.clone();
            tokio::spawn(async move {
                match f.modo {
                    Modo::Mudo => {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        drop(tcp);
                    }
                    Modo::Implicito => {
                        let Ok(s) = TlsAcceptor::from(Arc::clone(&f.tls)).accept(tcp).await else {
                            return;
                        };
                        let _ = conversa(s, &f, true, true).await;
                    }
                    _ => {
                        if let Ok(Some(tcp)) = conversa(tcp, &f, false, true).await {
                            if let Ok(s) = TlsAcceptor::from(Arc::clone(&f.tls)).accept(tcp).await {
                                let _ = conversa(s, &f, true, false).await;
                            }
                        }
                    }
                }
            });
        }
    });
    (end, recebido)
}

/// Conversa SMTP ate' QUIT. Devolve o fluxo quando o cliente pediu STARTTLS (para cifrar e seguir).
async fn conversa<S: AsyncRead + AsyncWrite + Unpin>(
    s: S,
    f: &Falso,
    cifrado: bool,
    saudar: bool,
) -> std::io::Result<Option<S>> {
    let mut s = BufReader::new(s);
    if saudar {
        s.write_all(b"220 falso ESMTP\r\n").await?;
    }
    let mut linha = String::new();
    loop {
        linha.clear();
        if s.read_line(&mut linha).await? == 0 {
            return Ok(None);
        }
        let cmd = linha.trim_end().to_string();
        let maiusc = cmd.to_ascii_uppercase();
        let registro = if maiusc.starts_with("AUTH") {
            "AUTH ...".to_string()
        } else {
            cmd.clone()
        };
        f.recebido.lock().unwrap().comandos.push(registro);
        if maiusc.starts_with("EHLO") {
            let mut r = String::from("250-falso\r\n");
            if !cifrado && f.modo == Modo::Starttls {
                r.push_str("250-STARTTLS\r\n");
            }
            if cifrado || f.modo == Modo::SemStarttls {
                r.push_str("250-AUTH PLAIN LOGIN\r\n");
            }
            r.push_str("250 8BITMIME\r\n");
            s.write_all(r.as_bytes()).await?;
        } else if maiusc == "STARTTLS" {
            s.write_all(b"220 2.0.0 pronto\r\n").await?;
            s.flush().await?;
            return Ok(Some(s.into_inner()));
        } else if let Some(b64) = maiusc.strip_prefix("AUTH PLAIN ") {
            let _ = b64;
            let bruto = cmd["AUTH PLAIN ".len()..].trim();
            let d = base64::engine::general_purpose::STANDARD
                .decode(bruto)
                .unwrap_or_default();
            let partes: Vec<String> = d
                .split(|b| *b == 0)
                .map(|p| String::from_utf8_lossy(p).into_owned())
                .collect();
            let (u, p) = (
                partes.get(1).cloned().unwrap_or_default(),
                partes.get(2).cloned().unwrap_or_default(),
            );
            f.recebido.lock().unwrap().login = Some((u.clone(), p.clone()));
            if u == USUARIO && p == SENHA {
                s.write_all(b"235 2.7.0 ok\r\n").await?;
            } else {
                s.write_all(b"535 5.7.8 credenciais recusadas\r\n").await?;
            }
        } else if maiusc.starts_with("MAIL FROM:") {
            f.recebido.lock().unwrap().mail_from = cmd[10..].trim().to_string();
            s.write_all(b"250 2.1.0 ok\r\n").await?;
        } else if maiusc.starts_with("RCPT TO:") {
            if f.recusa_rcpt {
                s.write_all(b"550 5.1.1 caixa inexistente\r\n").await?;
            } else {
                f.recebido
                    .lock()
                    .unwrap()
                    .rcpt
                    .push(cmd[8..].trim().to_string());
                s.write_all(b"250 2.1.5 ok\r\n").await?;
            }
        } else if maiusc == "DATA" {
            s.write_all(b"354 manda\r\n").await?;
            let mut dados = String::new();
            loop {
                linha.clear();
                if s.read_line(&mut linha).await? == 0 {
                    return Ok(None);
                }
                if linha == ".\r\n" {
                    break;
                }
                dados.push_str(&linha);
            }
            f.recebido.lock().unwrap().dados = dados;
            tokio::time::sleep(f.demora).await;
            s.write_all(b"250 2.0.0 aceito\r\n").await?;
        } else if maiusc == "QUIT" {
            s.write_all(b"221 2.0.0 tchau\r\n").await?;
            return Ok(None);
        } else if maiusc == "NOOP" || maiusc == "RSET" {
            s.write_all(b"250 2.0.0 ok\r\n").await?;
        } else {
            s.write_all(b"502 5.5.2 nao conheco\r\n").await?;
        }
    }
}

fn servidor(end: SocketAddr, seguranca: Seguranca) -> ServidorEmail {
    ServidorEmail {
        ligado: true,
        servidor: "localhost".into(),
        porta: end.port(),
        seguranca,
        usuario: USUARIO.into(),
        senha: SENHA.into(),
        remetente: "avisos@exemplo.com.br".into(),
        nome_remetente: "Loja Exemplo".into(),
    }
}

fn email(c: &Certificados) -> Email {
    Email::nova(true).com_raiz_de_teste(&c.raiz)
}

fn destino() -> Destino {
    Destino {
        email: "ana@exemplo.com.br".into(),
        nome: "Ana Lima".into(),
    }
}

fn mensagem() -> Mensagem {
    Mensagem {
        assunto: "Teste do servidor".into(),
        texto: "Olá, Ana.\nTudo certo por aqui.".into(),
    }
}

// ------------------------------------------------------------------ da certo

#[tokio::test]
async fn starttls_com_login_testa_e_envia_com_message_id_e_data() {
    let c = certificados();
    let (end, rec) = subir(Modo::Starttls, false, &c).await;
    let e = email(&c);
    let s = servidor(end, Seguranca::Starttls);

    let t = e.testar(&s).await;
    assert_eq!((t.ok, t.codigo.as_str()), (true, codigo::OK), "{t:?}");

    let t = e.enviar(&s, &destino(), &mensagem()).await;
    assert_eq!((t.ok, t.codigo.as_str()), (true, codigo::ENVIADO), "{t:?}");
    let r = rec.lock().unwrap().clone();
    assert_eq!(r.login, Some((USUARIO.to_string(), SENHA.to_string())));
    assert_eq!(r.mail_from, "<avisos@exemplo.com.br>");
    assert_eq!(r.rcpt, ["<ana@exemplo.com.br>"]);
    let d = r.dados;
    // o Message-ID e' o nosso: 32 hexadecimais no dominio do remetente (nao o do nome da maquina)
    let id = d
        .lines()
        .find_map(|l| l.strip_prefix("Message-ID: "))
        .unwrap_or_else(|| panic!("sem Message-ID: {d}"));
    let local = id
        .strip_prefix('<')
        .and_then(|x| x.strip_suffix("@exemplo.com.br>"))
        .unwrap_or_else(|| panic!("Message-ID {id}"));
    assert!(
        local.len() == 32 && local.bytes().all(|b| b.is_ascii_hexdigit()),
        "{id}"
    );
    assert!(d.contains("\r\nDate: ") || d.starts_with("Date: "), "{d}");
    assert!(d.contains("Subject: Teste do servidor"), "{d}");
    // o STARTTLS veio antes de qualquer AUTH
    let cmds = &rec.lock().unwrap().comandos;
    let st = cmds.iter().position(|x| x == "STARTTLS").unwrap();
    let au = cmds.iter().position(|x| x == "AUTH ...").unwrap();
    assert!(st < au, "{cmds:?}");
}

#[tokio::test]
async fn cifra_desde_o_inicio_envia() {
    let c = certificados();
    let (end, rec) = subir(Modo::Implicito, false, &c).await;
    let t = email(&c)
        .enviar(&servidor(end, Seguranca::Tls), &destino(), &mensagem())
        .await;
    assert_eq!((t.ok, t.codigo.as_str()), (true, codigo::ENVIADO), "{t:?}");
    assert_eq!(rec.lock().unwrap().rcpt, ["<ana@exemplo.com.br>"]);
}

#[tokio::test]
async fn sem_usuario_nao_manda_login() {
    let c = certificados();
    let (end, rec) = subir(Modo::Starttls, false, &c).await;
    let s = ServidorEmail {
        usuario: String::new(),
        senha: String::new(),
        ..servidor(end, Seguranca::Starttls)
    };
    let t = email(&c).enviar(&s, &destino(), &mensagem()).await;
    assert!(t.ok, "{t:?}");
    assert!(
        !rec.lock()
            .unwrap()
            .comandos
            .iter()
            .any(|x| x.starts_with("AUTH")),
        "sem login nao ha AUTH"
    );
}

#[tokio::test]
async fn nome_com_quebra_de_linha_nao_acrescenta_cabecalho_nem_destinatario() {
    let c = certificados();
    let (end, rec) = subir(Modo::Starttls, false, &c).await;
    let s = ServidorEmail {
        nome_remetente: "Loja\r\nBcc: intruso@fora.com".into(),
        ..servidor(end, Seguranca::Starttls)
    };
    let m = Mensagem {
        assunto: "Oi\r\nBcc: outro@fora.com".into(),
        ..mensagem()
    };
    let d = Destino {
        nome: "Ana\nCc: mais@fora.com".into(),
        ..destino()
    };
    let t = email(&c).enviar(&s, &d, &m).await;
    assert!(t.ok, "{t:?}");
    let r = rec.lock().unwrap().clone();
    assert_eq!(r.rcpt, ["<ana@exemplo.com.br>"]);
    for l in r.dados.lines() {
        let l = l.to_ascii_lowercase();
        assert!(
            !l.starts_with("bcc:") && !l.starts_with("cc:"),
            "{}",
            r.dados
        );
    }
}

// ------------------------------------------------------------------ recusas, por etapa

#[tokio::test]
async fn starttls_escolhido_e_servidor_sem_starttls_recusa_antes_do_login() {
    let c = certificados();
    let (end, rec) = subir(Modo::SemStarttls, false, &c).await;
    let t = email(&c).testar(&servidor(end, Seguranca::Starttls)).await;
    assert_eq!(
        (t.ok, t.codigo.as_str()),
        (false, codigo::SEM_STARTTLS),
        "{t:?}"
    );
    assert!(
        !rec.lock()
            .unwrap()
            .comandos
            .iter()
            .any(|x| x.starts_with("AUTH")),
        "a senha nao pode sair em claro"
    );
}

#[tokio::test]
async fn senha_errada_e_auth_com_o_numero_da_resposta() {
    let c = certificados();
    let (end, _) = subir(Modo::Starttls, false, &c).await;
    let s = ServidorEmail {
        senha: "outra".into(),
        ..servidor(end, Seguranca::Starttls)
    };
    let t = email(&c).testar(&s).await;
    assert_eq!(
        (t.ok, t.codigo.as_str(), t.resposta),
        (false, codigo::AUTH, Some(535)),
        "{t:?}"
    );
}

#[tokio::test]
async fn destinatario_recusado_e_recusado_com_550() {
    let c = certificados();
    let (end, _) = subir(Modo::Starttls, true, &c).await;
    let t = email(&c)
        .enviar(&servidor(end, Seguranca::Starttls), &destino(), &mensagem())
        .await;
    assert_eq!(
        (t.ok, t.codigo.as_str(), t.resposta),
        (false, codigo::RECUSADO, Some(550)),
        "{t:?}"
    );
}

#[tokio::test]
async fn certificado_de_autoridade_desconhecida_e_tls() {
    let c = certificados();
    let (end, rec) = subir(Modo::Starttls, false, &c).await;
    // sem a raiz de teste
    let t = Email::nova(true)
        .testar(&servidor(end, Seguranca::Starttls))
        .await;
    assert_eq!((t.ok, t.codigo.as_str()), (false, codigo::TLS), "{t:?}");
    let (end, _) = subir(Modo::Implicito, false, &c).await;
    let t = Email::nova(true)
        .testar(&servidor(end, Seguranca::Tls))
        .await;
    assert_eq!((t.ok, t.codigo.as_str()), (false, codigo::TLS), "{t:?}");
    assert!(rec.lock().unwrap().login.is_none());
}

#[tokio::test]
async fn porta_fechada_e_conexao() {
    let c = certificados();
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let porta = l.local_addr().unwrap().port();
    drop(l);
    let s = ServidorEmail {
        servidor: "127.0.0.1".into(),
        porta,
        ..servidor("127.0.0.1:1".parse().unwrap(), Seguranca::Tls)
    };
    let t = email(&c).testar(&s).await;
    assert_eq!((t.ok, t.codigo.as_str()), (false, codigo::CONEXAO), "{t:?}");
}

#[tokio::test]
async fn servidor_que_nao_responde_e_tempo_esgotado() {
    let c = certificados();
    let (end, _) = subir(Modo::Mudo, false, &c).await;
    let t = email(&c)
        .com_tempo(Duration::from_millis(400))
        .testar(&servidor(end, Seguranca::Starttls))
        .await;
    assert_eq!(
        (t.ok, t.codigo.as_str()),
        (false, codigo::TEMPO_ESGOTADO),
        "{t:?}"
    );
}

// ------------------------------------------------------------------ rede segura

#[tokio::test]
async fn o_proprio_computador_so_com_a_opcao_local() {
    let c = certificados();
    let (end, rec) = subir(Modo::Starttls, false, &c).await;
    let fora = Email::nova(false).com_raiz_de_teste(&c.raiz);
    for nome in ["localhost", "127.0.0.1", "::1"] {
        let s = ServidorEmail {
            servidor: nome.into(),
            ..servidor(end, Seguranca::Starttls)
        };
        let t = fora.testar(&s).await;
        assert_eq!(
            (t.ok, t.codigo.as_str()),
            (false, codigo::REDE_PROIBIDA),
            "{nome}: {t:?}"
        );
    }
    assert!(rec.lock().unwrap().comandos.is_empty(), "nem conectou");
    // enlace local e metadados de nuvem: nunca, nem com a opcao local
    let s = ServidorEmail {
        servidor: "169.254.169.254".into(),
        ..servidor(end, Seguranca::Starttls)
    };
    assert_eq!(email(&c).testar(&s).await.codigo, codigo::REDE_PROIBIDA);
}

#[tokio::test]
async fn nome_que_nao_existe_e_nome_nao_resolve() {
    let s = ServidorEmail {
        servidor: "smtp.nao-existe.invalid".into(),
        ..servidor("127.0.0.1:465".parse().unwrap(), Seguranca::Tls)
    };
    let t = Email::nova(false).testar(&s).await;
    assert_eq!(
        (t.ok, t.codigo.as_str()),
        (false, codigo::NOME_NAO_RESOLVE),
        "{t:?}"
    );
}

#[test]
fn a_raiz_de_teste_so_vale_com_a_opcao_local() {
    let c = certificados();
    assert!(Email::nova(true)
        .com_raiz_de_teste(&c.raiz)
        .tem_raiz_de_teste());
    assert!(!Email::nova(false)
        .com_raiz_de_teste(&c.raiz)
        .tem_raiz_de_teste());
    let _ = CertificateDer::from(c.raiz);
}

// ------------------------------------------------------------------ a rotina dos avisos

mod rotina {
    use super::*;
    use crm360_core::banco::Banco;
    use crm360_core::evento::Autor;
    use crm360_core::{email as regra, tempo, usuario};
    use crm360_saida::avisos;
    use crm360_tipos::acesso::{NovoUsuario, Perfil};
    use crm360_tipos::email::SalvaEmail;

    async fn banco_com(porta: u16, senha: &str) -> Banco {
        let b = Banco::em_memoria().await.unwrap();
        let s = SalvaEmail {
            ligado: true,
            servidor: "localhost".into(),
            porta,
            seguranca: Seguranca::Starttls,
            usuario: USUARIO.into(),
            senha: Some(senha.into()),
            remetente: "avisos@exemplo.com.br".into(),
            nome_remetente: "Loja".into(),
            endereco: "http://192.168.0.10:8530".into(),
            ..Default::default()
        };
        regra::salvar_config(&b, &s, &Autor::sistema())
            .await
            .unwrap();
        usuario::criar(
            &b,
            NovoUsuario {
                login: "ana".into(),
                nome: "Ana Lima".into(),
                perfil: Perfil::Vendedor,
                senha: "cafe com leite toda manha".into(),
                email: "ana@exemplo.com.br".into(),
            },
            &Autor::sistema(),
        )
        .await
        .unwrap();
        // fora da janela do resumo (3h em Brasilia): so' o aviso de entradas
        let agora = tempo::agora();
        sqlx::query(
            "INSERT INTO origem_entrada (id, tipo, nome, chave, ativo, criado_em, atualizado_em)
             VALUES (1, 'formulario', 'Site', 'k', 1, ?1, ?1)",
        )
        .bind(tempo::texto(agora))
        .execute(b.pool())
        .await
        .unwrap();
        b
    }

    async fn entrada_em(b: &Banco, em: time::OffsetDateTime) {
        sqlx::query(
            "INSERT INTO entrada (origem_id, recebida_em, nome) VALUES (1, ?, 'Cliente Secreto')",
        )
        .bind(tempo::texto(em))
        .execute(b.pool())
        .await
        .unwrap();
    }

    /// 03h em Brasilia de um dia qualquer: fora da janela do resumo.
    const MADRUGADA: time::OffsetDateTime = time::macros::datetime!(2026-12-02 06:00:00 UTC);

    #[tokio::test]
    async fn a_rodada_manda_o_aviso_de_entradas_e_guarda_o_message_id() {
        let c = certificados();
        let (end, rec) = subir(Modo::Starttls, false, &c).await;
        let b = banco_com(end.port(), SENHA).await;
        entrada_em(&b, MADRUGADA - time::Duration::minutes(1)).await;
        let n = avisos::rodada(&b, &email(&c), MADRUGADA).await.unwrap();
        assert_eq!(n, 1);
        let r = rec.lock().unwrap().clone();
        assert_eq!(r.rcpt, ["<ana@exemplo.com.br>"]);
        assert!(!r.dados.contains("Cliente Secreto"), "{}", r.dados);
        assert!(
            r.dados.contains("192.168.0.10:8530/entradas"),
            "{}",
            r.dados
        );
        let (estado, id): (String, Option<String>) =
            sqlx::query_as("SELECT estado, message_id FROM aviso_email")
                .fetch_one(b.pool())
                .await
                .unwrap();
        assert_eq!(estado, "enviado");
        let id = id.unwrap();
        assert!(
            r.dados.contains(&format!("Message-ID: {id}")),
            "{id} {}",
            r.dados
        );
        // a proxima rodada nao manda de novo
        assert_eq!(avisos::rodada(&b, &email(&c), MADRUGADA).await.unwrap(), 0);
        assert_eq!(rec.lock().unwrap().rcpt.len(), 1);
    }

    /// Um aviso que nao monta (aqui, um resumo com o dia ilegivel na frente da fila) nao segura os outros da rodada.
    #[tokio::test]
    async fn aviso_que_nao_monta_nao_segura_os_outros() {
        let c = certificados();
        let (end, rec) = subir(Modo::Starttls, false, &c).await;
        let b = banco_com(end.port(), SENHA).await;
        let antes = tempo::texto(MADRUGADA - time::Duration::hours(1));
        sqlx::query(
            "INSERT INTO aviso_email (tipo, usuario_id, chave, proxima_em, criado_em, atualizado_em)
             VALUES ('resumo', (SELECT id FROM usuario WHERE login = 'ana'), 'ilegivel', ?1, ?1, ?1)",
        )
        .bind(&antes)
        .execute(b.pool())
        .await
        .unwrap();
        entrada_em(&b, MADRUGADA - time::Duration::minutes(1)).await;
        let n = avisos::rodada(&b, &email(&c), MADRUGADA).await.unwrap();
        assert_eq!(n, 1);
        assert_eq!(rec.lock().unwrap().rcpt, ["<ana@exemplo.com.br>"]);
        let estados: Vec<(String, String)> =
            sqlx::query_as("SELECT tipo, estado FROM aviso_email ORDER BY id")
                .fetch_all(b.pool())
                .await
                .unwrap();
        assert_eq!(
            estados,
            [
                ("resumo".to_string(), "enviando".to_string()),
                ("lead".to_string(), "enviado".to_string())
            ]
        );
    }

    /// A reserva cobre a rodada inteira: cada envio pode levar ate' o tempo maximo, um depois do outro, e sobra folga
    /// para o banco. Reserva menor que isso vence no meio e outra rodada manda o mesmo aviso de novo.
    #[test]
    fn a_reserva_cobre_a_rodada_inteira() {
        let por_rodada = u32::try_from(avisos::POR_RODADA).unwrap();
        let rodada = crm360_saida::email::TEMPO * por_rodada + std::time::Duration::from_secs(60);
        let reserva = std::time::Duration::from_secs(
            u64::try_from(crm360_core::aviso_email::RESERVA.whole_seconds()).unwrap(),
        );
        assert!(rodada < reserva, "{rodada:?} >= {reserva:?}");
    }

    /// Dois avisos na fila, o servidor de e-mail demora a aceitar o primeiro, e o programa para nesse meio.
    async fn parar_no_meio(demora: Duration, prazo: Duration) -> (bool, Vec<(String, i64)>, usize) {
        let c = certificados();
        let (end, rec) = subir_lento(Modo::Starttls, false, &c, demora).await;
        let b = banco_com(end.port(), SENHA).await;
        let agora = tempo::agora();
        usuario::criar(
            &b,
            NovoUsuario {
                login: "bia".into(),
                nome: "Bia Reis".into(),
                perfil: Perfil::Vendedor,
                senha: "cafe com leite toda manha".into(),
                email: "bia@exemplo.com.br".into(),
            },
            &Autor::sistema(),
        )
        .await
        .unwrap();
        // so' o aviso de entradas: o resumo sairia se o teste rodasse de manha
        sqlx::query("UPDATE usuario SET aviso_resumo = 0")
            .execute(b.pool())
            .await
            .unwrap();
        entrada_em(&b, agora - time::Duration::minutes(1)).await;
        let rotina = avisos::iniciar(b.clone(), Arc::new(email(&c)));
        for _ in 0..1000 {
            if !rec.lock().unwrap().dados.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let terminou = rotina.parar(prazo).await;
        let fila = sqlx::query_as("SELECT estado, tentativas FROM aviso_email ORDER BY id")
            .fetch_all(b.pool())
            .await
            .unwrap();
        let sairam = rec.lock().unwrap().rcpt.len();
        (terminou, fila, sairam)
    }

    /// O e-mail que esta' no ar termina e fica gravado: na proxima partida ele nao sai de novo. O outro nem comeca, e
    /// fica na fila sem gastar tentativa.
    #[tokio::test]
    async fn parar_termina_o_e_mail_no_ar_e_deixa_o_outro_na_fila() {
        let (terminou, fila, sairam) =
            parar_no_meio(Duration::from_millis(500), Duration::from_secs(20)).await;
        assert!(terminou);
        assert_eq!(sairam, 1);
        assert_eq!(
            fila,
            [("enviado".to_string(), 1), ("pendente".to_string(), 0)]
        );
    }

    #[tokio::test]
    async fn parar_nao_espera_alem_do_prazo() {
        let inicio = std::time::Instant::now();
        let (terminou, _, _) =
            parar_no_meio(Duration::from_secs(12), Duration::from_millis(200)).await;
        assert!(!terminou);
        assert!(inicio.elapsed() < Duration::from_secs(11));
    }

    #[tokio::test]
    async fn login_recusado_fica_pendente_sem_gastar_tentativa() {
        let c = certificados();
        let (end, _) = subir(Modo::Starttls, false, &c).await;
        let b = banco_com(end.port(), "senha errada").await;
        entrada_em(&b, MADRUGADA - time::Duration::minutes(1)).await;
        avisos::rodada(&b, &email(&c), MADRUGADA).await.unwrap();
        let (estado, tentativas, codigo, resposta): (String, i64, String, Option<i64>) =
            sqlx::query_as("SELECT estado, tentativas, codigo, resposta FROM aviso_email")
                .fetch_one(b.pool())
                .await
                .unwrap();
        assert_eq!(
            (estado.as_str(), tentativas, codigo.as_str(), resposta),
            ("pendente", 0, codigo::AUTH, Some(535))
        );
    }
}
