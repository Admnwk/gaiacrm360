// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O servidor de e-mail: a configuracao (senha que nao volta), a linha de cabecalho saneada, o Message-ID e o
//! destino do e-mail de teste. A rede e' da borda e nao entra aqui.

use crm360_core::banco::Banco;
use crm360_core::email::{self, codigo};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::usuario;
use crm360_tipos::acesso::{NovoUsuario, Perfil};
use crm360_tipos::email::{ConfigEmail, SalvaEmail, Seguranca};
use serde_json::Value;

/// Grava com a revisao de agora (os testes de revisao velha estao em `configuracao.rs`).
async fn salvar_config(b: &Banco, c: &SalvaEmail, autor: &Autor) -> Result<ConfigEmail, Erro> {
    let rev = email::config(b).await.map_or(0, |g| g.rev);
    email::salvar_config(b, &SalvaEmail { rev, ..c.clone() }, autor).await
}

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn eu() -> Autor {
    Autor::sistema()
}

fn bom() -> SalvaEmail {
    SalvaEmail {
        ligado: true,
        servidor: "smtp.exemplo.com.br".into(),
        porta: 465,
        seguranca: Seguranca::Tls,
        usuario: "avisos@exemplo.com.br".into(),
        senha: Some("senha do servidor".into()),
        remetente: "avisos@exemplo.com.br".into(),
        nome_remetente: "Loja Exemplo".into(),
        ..Default::default()
    }
}

fn campo(r: Result<impl std::fmt::Debug, Erro>) -> (String, &'static str) {
    match r {
        Err(Erro::Campos(v)) => (v[0].campo.clone(), v[0].codigo),
        outro => panic!("esperava erro de campo, veio {outro:?}"),
    }
}

async fn trilha(b: &Banco) -> Vec<Value> {
    let v: Vec<String> =
        sqlx::query_scalar("SELECT dados FROM evento WHERE tipo = 'email.configurado' ORDER BY id")
            .fetch_all(b.pool())
            .await
            .unwrap();
    v.iter().map(|d| serde_json::from_str(d).unwrap()).collect()
}

// ------------------------------------------------------------------ configuracao

#[tokio::test]
async fn nasce_desligado_sem_servidor_e_sem_senha() {
    let b = banco().await;
    assert_eq!(email::config(&b).await.unwrap(), ConfigEmail::default());
    let c = email::config(&b).await.unwrap();
    assert!(!c.ligado && !c.senha_definida);
    assert_eq!((c.porta, c.seguranca), (465, Seguranca::Tls));
    assert_eq!(email::servidor(&b).await.unwrap().senha, "");
}

#[tokio::test]
async fn ligado_pede_servidor_e_remetente_e_desligado_grava_vazio() {
    let b = banco().await;
    let s = SalvaEmail {
        servidor: String::new(),
        ..bom()
    };
    assert_eq!(
        campo(salvar_config(&b, &s, &eu()).await),
        ("servidor".into(), "geral.obrigatorio")
    );
    let s = SalvaEmail {
        remetente: String::new(),
        ..bom()
    };
    assert_eq!(
        campo(salvar_config(&b, &s, &eu()).await),
        ("remetente".into(), "geral.obrigatorio")
    );
    // desligado: pode gravar pela metade (o administrador preenche aos poucos)
    let s = SalvaEmail {
        ligado: false,
        servidor: String::new(),
        remetente: String::new(),
        usuario: String::new(),
        senha: None,
        ..bom()
    };
    salvar_config(&b, &s, &eu()).await.unwrap();
}

#[tokio::test]
async fn servidor_porta_e_remetente_invalidos_sao_recusados() {
    let b = banco().await;
    for ruim in [
        "smtp exemplo.com.br",
        "https://smtp.exemplo.com.br",
        "smtp.exemplo.com.br:465",
        "smtp..exemplo.com.br",
        "-smtp.exemplo.com.br",
        "avisos@smtp.exemplo.com.br",
        &format!("{}.com", "a".repeat(250)),
        // rotulos validos (60) que somam mais que os 253 do DNS
        &vec!["a".repeat(60); 5].join("."),
    ] {
        let s = SalvaEmail {
            servidor: ruim.into(),
            ..bom()
        };
        assert_eq!(
            campo(salvar_config(&b, &s, &eu()).await),
            ("servidor".into(), codigo::SERVIDOR_INVALIDO),
            "{ruim:?}"
        );
    }
    let s = SalvaEmail { porta: 0, ..bom() };
    assert_eq!(
        campo(salvar_config(&b, &s, &eu()).await),
        ("porta".into(), codigo::PORTA_INVALIDA)
    );
    for ruim in ["avisos", "avisos@exemplo", "avisos@exemplo..com.br"] {
        let s = SalvaEmail {
            remetente: ruim.into(),
            ..bom()
        };
        assert_eq!(
            campo(salvar_config(&b, &s, &eu()).await),
            ("remetente".into(), codigo::REMETENTE_INVALIDO),
            "{ruim:?}"
        );
    }
    // numero do servidor (IPv4 e IPv6) vale
    for ip in ["192.168.0.10", "[::1]", "2001:db8::25"] {
        let s = SalvaEmail {
            servidor: ip.into(),
            ..bom()
        };
        salvar_config(&b, &s, &eu())
            .await
            .unwrap_or_else(|e| panic!("{ip}: {e:?}"));
    }
}

#[tokio::test]
async fn usuario_e_senha_andam_juntos() {
    let b = banco().await;
    let s = SalvaEmail {
        senha: None,
        ..bom()
    };
    assert_eq!(
        campo(salvar_config(&b, &s, &eu()).await),
        ("senha".into(), "geral.obrigatorio")
    );
    let s = SalvaEmail {
        usuario: String::new(),
        ..bom()
    };
    assert_eq!(
        campo(salvar_config(&b, &s, &eu()).await),
        ("usuario".into(), "geral.obrigatorio")
    );
    // servidor que nao pede login: sem usuario e sem senha
    let s = SalvaEmail {
        usuario: String::new(),
        senha: None,
        ..bom()
    };
    salvar_config(&b, &s, &eu()).await.unwrap();
}

#[tokio::test]
async fn a_senha_nao_volta_ausente_mantem_e_vazia_apaga() {
    let b = banco().await;
    let c = salvar_config(&b, &bom(), &eu()).await.unwrap();
    assert!(c.senha_definida);
    assert_eq!(email::config(&b).await.unwrap(), c);
    let json = serde_json::to_string(&c).unwrap();
    assert!(!json.contains("senha do servidor"), "{json}");
    assert_eq!(
        email::servidor(&b).await.unwrap().senha,
        "senha do servidor"
    );

    // ausente: mantem
    let s = SalvaEmail {
        senha: None,
        nome_remetente: "Outro nome".into(),
        ..bom()
    };
    let c = salvar_config(&b, &s, &eu()).await.unwrap();
    assert!(c.senha_definida);
    assert_eq!(
        email::servidor(&b).await.unwrap().senha,
        "senha do servidor"
    );

    // troca
    let s = SalvaEmail {
        senha: Some("senha nova".into()),
        ..bom()
    };
    salvar_config(&b, &s, &eu()).await.unwrap();
    assert_eq!(email::servidor(&b).await.unwrap().senha, "senha nova");

    // vazia: apaga (junto com o usuario, que sem senha nao serve)
    let s = SalvaEmail {
        usuario: String::new(),
        senha: Some(String::new()),
        ..bom()
    };
    let c = salvar_config(&b, &s, &eu()).await.unwrap();
    assert!(!c.senha_definida);
    assert_eq!(email::servidor(&b).await.unwrap().senha, "");
}

/// A senha gravada e' do servidor que estava la': trocado o servidor, ela nao vai junto (o Testar a mandaria para ele).
#[tokio::test]
async fn servidor_novo_pede_a_senha_de_novo() {
    let b = banco().await;
    salvar_config(&b, &bom(), &eu()).await.unwrap();
    let sem_senha = SalvaEmail {
        senha: None,
        ..bom()
    };
    for outro in ["smtp.outro.com.br", "192.168.0.9", ""] {
        let s = SalvaEmail {
            ligado: false,
            servidor: outro.into(),
            ..sem_senha.clone()
        };
        assert_eq!(
            campo(salvar_config(&b, &s, &eu()).await),
            ("senha".to_string(), "email.senha_de_outro_servidor"),
            "{outro}"
        );
    }
    // o nome que nao vale e' so' isso: pedir a senha junto confundiria
    let invalido = SalvaEmail {
        servidor: "https://smtp.exemplo.com.br".into(),
        ..sem_senha.clone()
    };
    match salvar_config(&b, &invalido, &eu()).await {
        Err(Erro::Campos(v)) => assert_eq!(v.len(), 1, "{v:?}"),
        outro => panic!("{outro:?}"),
    }
    let g = email::servidor(&b).await.unwrap();
    assert_eq!(
        (g.servidor.as_str(), g.senha.as_str()),
        ("smtp.exemplo.com.br", "senha do servidor"),
        "nada mudou"
    );
    // o mesmo servidor escrito de outro jeito, ou so' a porta: a senha fica
    let mesmo = SalvaEmail {
        servidor: " SMTP.Exemplo.com.br. ".into(),
        porta: 587,
        seguranca: Seguranca::Starttls,
        ..sem_senha.clone()
    };
    assert!(
        salvar_config(&b, &mesmo, &eu())
            .await
            .unwrap()
            .senha_definida
    );
    // com a senha do novo, ou apagando a gravada, troca
    let nova = SalvaEmail {
        servidor: "smtp.outro.com.br".into(),
        senha: Some("a do outro".into()),
        ..bom()
    };
    salvar_config(&b, &nova, &eu()).await.unwrap();
    assert_eq!(email::servidor(&b).await.unwrap().senha, "a do outro");
    let sem_login = SalvaEmail {
        servidor: "smtp.terceiro.com.br".into(),
        usuario: String::new(),
        senha: Some(String::new()),
        ..bom()
    };
    salvar_config(&b, &sem_login, &eu()).await.unwrap();
    // sem senha gravada nao ha' o que pedir
    let quarto = SalvaEmail {
        servidor: "smtp.quarto.com.br".into(),
        senha: None,
        ..sem_login
    };
    salvar_config(&b, &quarto, &eu()).await.unwrap();
}

#[tokio::test]
async fn grava_normalizado_e_o_nome_sem_quebra_de_linha() {
    let b = banco().await;
    let s = SalvaEmail {
        servidor: "  SMTP.Exemplo.COM.br. ".into(),
        remetente: " Avisos@Exemplo.com.BR ".into(),
        nome_remetente: "Loja\r\nBcc: alguem@fora.com\t Exemplo".into(),
        usuario: " avisos@exemplo.com.br ".into(),
        ..bom()
    };
    let c = salvar_config(&b, &s, &eu()).await.unwrap();
    assert_eq!(c.servidor, "smtp.exemplo.com.br");
    assert_eq!(c.remetente, "avisos@exemplo.com.br");
    assert_eq!(c.nome_remetente, "Loja Bcc: alguem@fora.com Exemplo");
    assert_eq!(c.usuario, "avisos@exemplo.com.br");
    let s = SalvaEmail {
        servidor: "[2001:DB8::25]".into(),
        ..bom()
    };
    let c = salvar_config(&b, &s, &eu()).await.unwrap();
    assert_eq!(c.servidor, "2001:db8::25");
}

#[tokio::test]
async fn a_trilha_diz_o_que_mudou_na_senha_sem_a_senha() {
    let b = banco().await;
    salvar_config(&b, &bom(), &eu()).await.unwrap();
    let s = SalvaEmail {
        senha: None,
        ..bom()
    };
    salvar_config(&b, &s, &eu()).await.unwrap();
    let s = SalvaEmail {
        usuario: String::new(),
        senha: Some(String::new()),
        ligado: false,
        ..bom()
    };
    salvar_config(&b, &s, &eu()).await.unwrap();
    let t = trilha(&b).await;
    assert_eq!(t.len(), 3);
    let senhas: Vec<&str> = t.iter().map(|d| d["senha"].as_str().unwrap()).collect();
    assert_eq!(senhas, ["trocada", "mantida", "apagada"]);
    assert_eq!(t[0]["ligado"], true);
    assert_eq!(t[2]["ligado"], false);
    assert_eq!(t[0]["servidor"], "smtp.exemplo.com.br");
    for d in &t {
        assert!(!d.to_string().contains("senha do servidor"), "{d}");
    }
}

#[tokio::test]
async fn hora_do_resumo_e_endereco_do_sistema_sao_conferidos_e_o_gravado_antigo_vale_o_padrao() {
    let b = banco().await;
    // configuracao gravada antes destes campos: valem os padroes (7h, sem endereco)
    sqlx::query(
        "INSERT INTO configuracao (chave, valor, atualizado_em) VALUES ('email_saida', '{\"ligado\": true}', '2026-12-01T00:00:00Z')",
    )
    .execute(b.pool())
    .await
    .unwrap();
    let c = email::config(&b).await.unwrap();
    assert_eq!((c.hora_resumo, c.endereco.as_str(), c.porta), (7, "", 465));
    let s = SalvaEmail {
        hora_resumo: 24,
        ..bom()
    };
    assert_eq!(
        campo(salvar_config(&b, &s, &eu()).await),
        ("hora_resumo".into(), codigo::HORA_INVALIDA)
    );
    for ruim in [
        "192.168.0.10:8530",
        "ftp://servidor",
        "http://",
        "http://ana:senha@servidor",
        "http://ser vidor",
    ] {
        let s = SalvaEmail {
            endereco: ruim.into(),
            ..bom()
        };
        assert_eq!(
            campo(salvar_config(&b, &s, &eu()).await),
            ("endereco".into(), codigo::ENDERECO_INVALIDO),
            "{ruim:?}"
        );
    }
    let s = SalvaEmail {
        hora_resumo: 0,
        endereco: " https://crm.exemplo.com.br/ ".into(),
        ..bom()
    };
    let c = salvar_config(&b, &s, &eu()).await.unwrap();
    assert_eq!(
        (c.hora_resumo, c.endereco.as_str()),
        (0, "https://crm.exemplo.com.br")
    );
}

// ------------------------------------------------------------------ cabecalho

#[test]
fn linha_troca_controle_por_espaco_junta_espacos_e_corta() {
    assert_eq!(email::linha("a\r\nb\tc\u{0}d", 100), "a b c d");
    assert_eq!(email::linha("  um   dois  ", 100), "um dois");
    assert_eq!(email::linha("abcdef", 3), "ab…");
    assert_eq!(email::linha("ação", 4), "ação");
    assert_eq!(email::linha("x\u{85}y\u{2028}z", 100), "x y z");
}

#[test]
fn message_id_usa_o_dominio_do_remetente_e_nao_repete() {
    let a = email::message_id("avisos@exemplo.com.br").unwrap();
    let b = email::message_id("avisos@exemplo.com.br").unwrap();
    assert_ne!(a, b);
    assert!(a.starts_with('<') && a.ends_with("@exemplo.com.br>"), "{a}");
    let local = &a[1..a.find('@').unwrap()];
    assert_eq!(local.len(), 32, "{a}");
    assert!(local.bytes().all(|c| c.is_ascii_hexdigit()), "{a}");
    // remetente sem dominio (nao deveria chegar aqui): o id continua valido
    let c = email::message_id("avisos").unwrap();
    assert!(c.ends_with("@gaiacrm360.invalid>"), "{c}");
}

#[test]
fn a_mensagem_de_teste_vem_do_catalogo_e_nao_leva_dado_de_cliente() {
    let m = email::mensagem_de_teste("Ana Lima");
    assert!(!m.assunto.contains('\n') && !m.assunto.is_empty());
    assert!(m.texto.contains("Ana Lima"), "{}", m.texto);
    assert!(!m.assunto.starts_with("email."), "{}", m.assunto);
}

// ------------------------------------------------------------------ e-mail de teste

#[tokio::test]
async fn o_e_mail_de_teste_vai_para_quem_pediu_e_sem_e_mail_e_recusado() {
    let b = banco().await;
    let sem = usuario::criar(
        &b,
        NovoUsuario {
            login: "ana".into(),
            nome: "Ana Lima".into(),
            perfil: Perfil::Administrador,
            senha: "cafe com leite toda manha".into(),
            email: String::new(),
        },
        &eu(),
    )
    .await
    .unwrap();
    match email::destino_do_teste(&b, sem).await {
        Err(Erro::Conflito(c)) => assert_eq!(c, codigo::USUARIO_SEM_EMAIL),
        outro => panic!("{outro:?}"),
    }
    let com = usuario::criar(
        &b,
        NovoUsuario {
            login: "bia".into(),
            nome: "Bia Souza".into(),
            perfil: Perfil::Administrador,
            senha: "cafe com leite toda manha".into(),
            email: "Bia@Exemplo.com.br".into(),
        },
        &eu(),
    )
    .await
    .unwrap();
    let d = email::destino_do_teste(&b, com).await.unwrap();
    assert_eq!(
        (d.email.as_str(), d.nome.as_str()),
        ("bia@exemplo.com.br", "Bia Souza")
    );
}

#[test]
fn toda_classe_de_resultado_tem_codigo_do_catalogo() {
    use crm360_core::mensagens::{texto, Idioma};
    for c in codigo::RESULTADOS {
        assert!(c.starts_with("email."), "{c}");
        assert_ne!(texto(c, Idioma::PtBr), *c, "sem texto: {c}");
    }
}

/// Configuracao gravada que nao se le nao vira "desligado" nem perde a senha calada: da erro com nome. So' conserta
/// quem manda a senha de novo (a gravada nao se sabe qual e').
#[tokio::test]
async fn configuracao_ilegivel_da_erro_e_so_a_senha_nova_conserta() {
    let b = banco().await;
    salvar_config(&b, &bom(), &eu()).await.unwrap();
    sqlx::query(
        "UPDATE configuracao SET valor = '{\"seguranca\":\"outra\"}' WHERE chave = 'email_saida'",
    )
    .execute(b.pool())
    .await
    .unwrap();
    let ilegivel = "configuracao.ilegivel";
    assert_eq!(email::config(&b).await.unwrap_err().codigo(), ilegivel);
    assert_eq!(email::servidor(&b).await.unwrap_err().codigo(), ilegivel);
    let sem_senha = SalvaEmail {
        senha: None,
        ..bom()
    };
    let e = salvar_config(&b, &sem_senha, &eu()).await;
    assert_eq!(e.unwrap_err().codigo(), ilegivel);
    salvar_config(&b, &bom(), &eu()).await.unwrap();
    assert!(email::config(&b).await.unwrap().ligado);
}
