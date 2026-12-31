// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Usuarios, senha, sessao, bloqueio por tentativas e perfis, cada teste num banco novo em memoria.

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::{negocio, passos, pessoa, senha, sessao, usuario};
use crm360_tipos::acesso::{
    AlteraUsuario, Entrar, NovoUsuario, Perfil, Permissao, PrimeirosPassos, TrocaSenha,
};
use crm360_tipos::negocio::NovoNegocio;
use crm360_tipos::pessoa::PessoaEntrada;
use time::{Duration, OffsetDateTime};

const SENHA: &str = "cafe com leite toda manha";
const OUTRA: &str = "pao de queijo quentinho";

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn agora() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn novo(login: &str, perfil: Perfil) -> NovoUsuario {
    NovoUsuario {
        login: login.into(),
        nome: format!("Usuario {login}"),
        perfil,
        senha: SENHA.into(),
        email: String::new(),
    }
}

fn entrar(login: &str, senha: &str) -> Entrar {
    Entrar {
        login: login.into(),
        senha: senha.into(),
    }
}

/// Cria o usuario e ja' troca a senha provisoria, para o teste partir de um usuario pronto.
async fn pronto(b: &Banco, login: &str, perfil: Perfil) -> i64 {
    let id = usuario::criar(b, novo(login, perfil), &Autor::sistema())
        .await
        .unwrap();
    let e = sessao::entrar(b, &entrar(login, SENHA), agora())
        .await
        .unwrap();
    let s = sessao::validar(b, &e.token, agora()).await.unwrap();
    usuario::trocar_senha(
        b,
        &s,
        &TrocaSenha {
            atual: SENHA.into(),
            nova: OUTRA.into(),
        },
    )
    .await
    .unwrap();
    id
}

fn codigo_campo(r: Result<impl std::fmt::Debug, Erro>) -> &'static str {
    match r {
        Err(Erro::Campos(v)) => v[0].codigo,
        outro => panic!("esperava erro de campo, veio {outro:?}"),
    }
}

async fn tipos_da_trilha(b: &Banco) -> Vec<String> {
    sqlx::query_scalar("SELECT tipo FROM evento WHERE alvo = 'usuario' ORDER BY id")
        .fetch_all(b.pool())
        .await
        .unwrap()
}

// ------------------------------------------------------------------ senha

#[test]
fn politica_de_senha() {
    assert_eq!(
        senha::politica("ana", "curta demais"),
        Err("usuario.senha_curta")
    );
    assert_eq!(
        senha::politica("ana", &"x".repeat(129)),
        Err("usuario.senha_longa")
    );
    assert_eq!(
        senha::politica("helena.prado", "minha senha helena.prado"),
        Err("usuario.senha_com_login")
    );
    assert_eq!(
        senha::politica("ana", &"a".repeat(20)),
        Err("usuario.senha_comum")
    );
    assert_eq!(
        senha::politica("ana", "123456789012345"),
        Err("usuario.senha_comum")
    );
    assert_eq!(senha::politica("ana", SENHA), Ok(()));
    // conta caractere, nao byte: 15 letras acentuadas passam, 14 nao
    assert_eq!(
        senha::politica("ana", &"é".repeat(14)),
        Err("usuario.senha_curta")
    );
}

#[test]
fn hash_e_argon2id_com_sal_proprio_e_confere_em_qualquer_forma_unicode() {
    let h1 = senha::hash("caf\u{e9} com p\u{e3}o e manteiga").unwrap();
    let h2 = senha::hash("caf\u{e9} com p\u{e3}o e manteiga").unwrap();
    assert!(h1.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{h1}");
    assert_ne!(h1, h2, "cada hash tem o seu sal");
    // a mesma senha digitada com o acento separado (forma NFD)
    assert!(senha::confere("cafe\u{301} com pa\u{303}o e manteiga", &h1));
    assert!(!senha::confere("cafe com pao e manteiga", &h1));
    assert!(!senha::confere("x", "nao e' um hash"));
}

#[test]
fn texto_maior_que_qualquer_senha_cadastravel_nao_vai_ao_argon2() {
    // o hash nao tem teto (quem barra o cadastro e' a politica); a conferencia tem: o login manda o que vier no corpo
    let enorme = "a".repeat(senha::TETO_CONFERIDO + 1);
    let h = senha::hash(&enorme).unwrap();
    assert!(
        !senha::confere(&enorme, &h),
        "texto acima do teto nao confere"
    );
    // nem contra o hash do vazio (o que o Argon2 confere no lugar do texto longo)
    assert!(!senha::confere(&enorme, &senha::hash("").unwrap()));
    // e custa o mesmo que uma senha comum: o texto longo nao passa pela normalizacao nem pelo Argon2
    let comum = std::time::Instant::now();
    senha::confere(SENHA, &h);
    let comum = comum.elapsed();
    let gigante = "a".repeat(32 << 20);
    let longa = std::time::Instant::now();
    senha::confere(&gigante, &h);
    let longa = longa.elapsed();
    assert!(longa < comum * 5, "comum {comum:?}, 32 MiB {longa:?}");
    // no teto ainda confere: cabe a maior senha cadastravel em qualquer forma Unicode
    let no_teto = "a".repeat(senha::TETO_CONFERIDO);
    assert!(senha::confere(&no_teto, &senha::hash(&no_teto).unwrap()));
    let maior = "\u{e9}".repeat(senha::MAXIMO);
    let decomposta = "e\u{301}".repeat(senha::MAXIMO);
    assert!(senha::confere(&decomposta, &senha::hash(&maior).unwrap()));
}

#[test]
fn senha_sorteada_tem_16_simbolos_sem_os_que_se_confundem() {
    let s = senha::sortear().unwrap();
    assert_eq!(s.chars().count(), 16);
    assert!(!s.chars().any(|c| "0O1lI".contains(c)), "{s}");
    assert_ne!(senha::sortear().unwrap(), s);
}

// ------------------------------------------------------------------ usuario

#[tokio::test]
async fn login_invalido_ou_repetido_sem_diferenciar_maiuscula_reprova() {
    let b = banco().await;
    usuario::criar(&b, novo("ana", Perfil::Vendedor), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(
        codigo_campo(usuario::criar(&b, novo("ANA", Perfil::Vendedor), &Autor::sistema()).await),
        "usuario.login_repetido"
    );
    for ruim in ["", "a", "ana lima", "ana/lima", &"a".repeat(41)] {
        assert_eq!(
            codigo_campo(usuario::criar(&b, novo(ruim, Perfil::Vendedor), &Autor::sistema()).await),
            "usuario.login_invalido",
            "{ruim:?}"
        );
    }
    let curta = NovoUsuario {
        senha: "curta".into(),
        ..novo("bia", Perfil::Vendedor)
    };
    assert_eq!(
        codigo_campo(usuario::criar(&b, curta, &Autor::sistema()).await),
        "usuario.senha_curta"
    );
}

#[tokio::test]
async fn criar_sorteando_devolve_senha_que_entra_e_pede_troca() {
    let b = banco().await;
    let (id, provisoria) = usuario::criar_sorteando(
        &b,
        "bia",
        "Bia Lima",
        Perfil::Vendedor,
        "",
        &Autor::sistema(),
    )
    .await
    .unwrap();
    senha::politica("bia", &provisoria).expect("a sorteada passa na politica");
    let e = sessao::entrar(&b, &entrar("bia", &provisoria), agora())
        .await
        .unwrap();
    assert_eq!(e.eu.id, id);
    assert!(e.eu.trocar_senha);
    let trilha = tipos_da_trilha(&b).await;
    assert_eq!(trilha.iter().filter(|t| *t == "usuario.criado").count(), 1);
    assert!(
        !trilha.iter().any(|t| t == "usuario.senha_redefinida"),
        "{trilha:?}"
    );
}

#[tokio::test]
async fn criar_sorteando_valida_login_e_nome_como_criar() {
    let b = banco().await;
    let sortear = |login: &'static str, nome: &'static str| {
        let b = b.clone();
        async move {
            usuario::criar_sorteando(&b, login, nome, Perfil::Vendedor, "", &Autor::sistema()).await
        }
    };
    assert_eq!(
        codigo_campo(sortear("ana lima", "Ana").await),
        "usuario.login_invalido"
    );
    match sortear("ana lima", "Ana").await {
        Err(Erro::Campos(v)) => assert_eq!(v[0].campo, "login"),
        outro => panic!("{outro:?}"),
    }
    assert_eq!(
        codigo_campo(sortear("ana", "  ").await),
        "geral.obrigatorio"
    );
    sortear("ana", "Ana").await.unwrap();
    assert_eq!(
        codigo_campo(sortear("ANA", "Ana").await),
        "usuario.login_repetido"
    );
}

#[tokio::test]
async fn semear_administrador_so_no_banco_sem_usuario_e_a_senha_e_provisoria() {
    let b = banco().await;
    let s = usuario::semear_administrador(&b)
        .await
        .unwrap()
        .expect("primeira vez cria");
    assert!(
        usuario::semear_administrador(&b).await.unwrap().is_none(),
        "segunda vez nao cria"
    );
    let e = sessao::entrar(&b, &entrar("admin", &s), agora())
        .await
        .unwrap();
    assert!(e.eu.trocar_senha);
    assert_eq!(e.eu.perfil, Perfil::Administrador);
}

#[tokio::test]
async fn admin_com_senha_provisoria_so_com_administrador_ativo_que_ainda_nao_trocou() {
    let b = banco().await;
    assert!(
        !usuario::admin_com_senha_provisoria(&b).await.unwrap(),
        "banco vazio"
    );
    let provisoria = usuario::semear_administrador(&b).await.unwrap().unwrap();
    assert!(usuario::admin_com_senha_provisoria(&b).await.unwrap());
    let e = sessao::entrar(&b, &entrar("admin", &provisoria), agora())
        .await
        .unwrap();
    let s = sessao::validar(&b, &e.token, agora()).await.unwrap();
    usuario::trocar_senha(
        &b,
        &s,
        &TrocaSenha {
            atual: provisoria,
            nova: OUTRA.into(),
        },
    )
    .await
    .unwrap();
    assert!(
        !usuario::admin_com_senha_provisoria(&b).await.unwrap(),
        "trocou"
    );
    let vice = usuario::criar(&b, novo("vice", Perfil::Administrador), &Autor::sistema())
        .await
        .unwrap();
    assert!(
        usuario::admin_com_senha_provisoria(&b).await.unwrap(),
        "2o administrador provisorio"
    );
    let u = usuario::por_id(&b, vice).await.unwrap();
    let alt = AlteraUsuario {
        nome: u.nome,
        perfil: Perfil::Administrador,
        ativo: false,
        email: None,
        rev: u.rev,
    };
    usuario::alterar(&b, vice, alt, &Autor::sistema())
        .await
        .unwrap();
    assert!(
        !usuario::admin_com_senha_provisoria(&b).await.unwrap(),
        "inativo nao conta"
    );
    usuario::criar(&b, novo("ana", Perfil::Vendedor), &Autor::sistema())
        .await
        .unwrap();
    assert!(
        !usuario::admin_com_senha_provisoria(&b).await.unwrap(),
        "vendedor nao conta"
    );
}

#[tokio::test]
async fn nao_desativa_nem_rebaixa_o_ultimo_administrador() {
    let b = banco().await;
    let a = usuario::criar(&b, novo("chefe", Perfil::Administrador), &Autor::sistema())
        .await
        .unwrap();
    let u = usuario::por_id(&b, a).await.unwrap();
    for (perfil, ativo) in [(Perfil::Gestor, true), (Perfil::Administrador, false)] {
        let alt = AlteraUsuario {
            nome: u.nome.clone(),
            perfil,
            ativo,
            email: None,
            rev: u.rev,
        };
        assert_eq!(
            codigo_campo(usuario::alterar(&b, a, alt, &Autor::sistema()).await),
            "usuario.ultimo_administrador"
        );
    }
    usuario::criar(&b, novo("vice", Perfil::Administrador), &Autor::sistema())
        .await
        .unwrap();
    let alt = AlteraUsuario {
        nome: u.nome.clone(),
        perfil: Perfil::Gestor,
        ativo: true,
        email: None,
        rev: u.rev,
    };
    usuario::alterar(&b, a, alt, &Autor::sistema())
        .await
        .unwrap();
}

#[tokio::test]
async fn alterar_usuario_com_revisao_velha_e_conflito() {
    let b = banco().await;
    let id = usuario::criar(&b, novo("ana", Perfil::Vendedor), &Autor::sistema())
        .await
        .unwrap();
    let u = usuario::por_id(&b, id).await.unwrap();
    let alt = AlteraUsuario {
        nome: "Ana Lima".into(),
        perfil: Perfil::Vendedor,
        ativo: true,
        email: None,
        rev: u.rev,
    };
    usuario::alterar(&b, id, alt.clone(), &Autor::sistema())
        .await
        .unwrap();
    assert!(matches!(
        usuario::alterar(&b, id, alt, &Autor::sistema()).await,
        Err(Erro::Conflito(_))
    ));
}

// ------------------------------------------------------------------ e-mail do usuario

fn com_email(login: &str, email: &str) -> NovoUsuario {
    NovoUsuario {
        email: email.into(),
        ..novo(login, Perfil::Vendedor)
    }
}

#[tokio::test]
async fn email_do_usuario_normaliza_e_recusa_invalido_e_repetido_sem_caixa() {
    let b = banco().await;
    let ana = usuario::criar(
        &b,
        com_email("ana", " Ana@Exemplo.com.BR "),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!(
        usuario::por_id(&b, ana).await.unwrap().email.as_deref(),
        Some("ana@exemplo.com.br")
    );
    assert_eq!(
        codigo_campo(
            usuario::criar(
                &b,
                com_email("bia", "ANA@exemplo.com.br"),
                &Autor::sistema()
            )
            .await
        ),
        "usuario.email_repetido"
    );
    for ruim in ["ana@", "ana", "ana@exemplo..com.br", "a b@exemplo.com.br"] {
        match usuario::criar(&b, com_email("bia", ruim), &Autor::sistema()).await {
            Err(Erro::Campos(v)) => {
                assert_eq!(
                    (v[0].campo.as_str(), v[0].codigo),
                    ("email", "usuario.email_invalido"),
                    "{ruim:?}"
                )
            }
            outro => panic!("{ruim:?}: {outro:?}"),
        }
    }
    // vazio (ou so' espaco) = sem e-mail; dois sem e-mail convivem
    let bia = usuario::criar(&b, com_email("bia", "  "), &Autor::sistema())
        .await
        .unwrap();
    let cid = usuario::criar(&b, novo("cid", Perfil::Vendedor), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(usuario::por_id(&b, bia).await.unwrap().email, None);
    assert_eq!(usuario::por_id(&b, cid).await.unwrap().email, None);
    // o sorteio de senha segue a mesma regra
    let (dani, _) = usuario::criar_sorteando(
        &b,
        "dani",
        "Dani",
        Perfil::Vendedor,
        "Dani@Exemplo.com.br",
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!(
        usuario::por_id(&b, dani).await.unwrap().email.as_deref(),
        Some("dani@exemplo.com.br")
    );
    assert_eq!(
        codigo_campo(
            usuario::criar_sorteando(
                &b,
                "edu",
                "Edu",
                Perfil::Vendedor,
                "DANI@exemplo.com.br",
                &Autor::sistema()
            )
            .await
        ),
        "usuario.email_repetido"
    );
    let lista = usuario::listar(&b).await.unwrap();
    assert_eq!(lista.iter().filter(|u| u.email.is_some()).count(), 2);
}

#[tokio::test]
async fn alterar_o_email_ausente_mantem_vazio_apaga_e_a_trilha_nao_leva_o_valor() {
    let b = banco().await;
    let ana = usuario::criar(
        &b,
        com_email("ana", "ana@exemplo.com.br"),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    usuario::criar(
        &b,
        com_email("bia", "bia@exemplo.com.br"),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let alt = |u: &crm360_tipos::acesso::Usuario, email: Option<&str>| AlteraUsuario {
        nome: "Ana Lima".into(),
        perfil: u.perfil,
        ativo: u.ativo,
        email: email.map(str::to_string),
        rev: u.rev,
    };
    // ausente: mantem
    let u = usuario::por_id(&b, ana).await.unwrap();
    usuario::alterar(&b, ana, alt(&u, None), &Autor::sistema())
        .await
        .unwrap();
    let u = usuario::por_id(&b, ana).await.unwrap();
    assert_eq!(u.email.as_deref(), Some("ana@exemplo.com.br"));
    // o de outro usuario, com outra caixa: recusado
    assert_eq!(
        codigo_campo(
            usuario::alterar(
                &b,
                ana,
                alt(&u, Some("BIA@exemplo.com.br")),
                &Autor::sistema()
            )
            .await
        ),
        "usuario.email_repetido"
    );
    assert_eq!(
        codigo_campo(usuario::alterar(&b, ana, alt(&u, Some("ana@")), &Autor::sistema()).await),
        "usuario.email_invalido"
    );
    // troca
    usuario::alterar(
        &b,
        ana,
        alt(&u, Some(" Nova@Exemplo.com.br ")),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let u = usuario::por_id(&b, ana).await.unwrap();
    assert_eq!(u.email.as_deref(), Some("nova@exemplo.com.br"));
    // o mesmo de novo (outra caixa) nao e' mudanca
    let rev = u.rev;
    usuario::alterar(
        &b,
        ana,
        alt(&u, Some("NOVA@exemplo.com.br")),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!(usuario::por_id(&b, ana).await.unwrap().rev, rev);
    // vazio: apaga
    usuario::alterar(&b, ana, alt(&u, Some("")), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(usuario::por_id(&b, ana).await.unwrap().email, None);
    let dados: Vec<String> =
        sqlx::query_scalar("SELECT dados FROM evento WHERE tipo = 'usuario.alterado' ORDER BY id")
            .fetch_all(b.pool())
            .await
            .unwrap();
    let com_email: Vec<&String> = dados.iter().filter(|d| d.contains("\"email\"")).collect();
    assert_eq!(com_email.len(), 2, "{dados:?}");
    for d in &dados {
        assert!(
            !d.contains("exemplo.com.br"),
            "a trilha nao leva o e-mail: {d}"
        );
    }
}

// ------------------------------------------------------------------ sessao

#[tokio::test]
async fn entrar_cria_sessao_e_o_banco_guarda_so_o_hash_do_token() {
    let b = banco().await;
    pronto(&b, "ana", Perfil::Vendedor).await;
    let e = sessao::entrar(&b, &entrar("ANA", OUTRA), agora())
        .await
        .unwrap();
    assert_eq!(e.token.len(), 64);
    let guardados: Vec<String> = sqlx::query_scalar("SELECT token_hash FROM sessao")
        .fetch_all(b.pool())
        .await
        .unwrap();
    assert!(!guardados.contains(&e.token));
    assert!(guardados.iter().all(|h| h.len() == 64));
    let s = sessao::validar(&b, &e.token, agora()).await.unwrap();
    assert_eq!(s.eu.login, "ana");
    // a interface mostra data e hora no fuso da organizacao (padrao: Brasilia)
    assert_eq!(e.eu.fuso_minutos, -180);
    assert_eq!(s.eu.fuso_minutos, -180);
    let b2 = Banco::em_memoria()
        .await
        .unwrap()
        .com_fuso(time::UtcOffset::from_hms(-4, 0, 0).unwrap());
    pronto(&b2, "ana", Perfil::Vendedor).await;
    let e2 = sessao::entrar(&b2, &entrar("ana", OUTRA), agora())
        .await
        .unwrap();
    assert_eq!(e2.eu.fuso_minutos, -240);
    sessao::sair(&b, &e.token).await.unwrap();
    assert!(matches!(
        sessao::validar(&b, &e.token, agora()).await,
        Err(Erro::NaoAutenticado(_))
    ));
}

#[tokio::test]
async fn senha_errada_login_inexistente_e_inativo_dao_o_mesmo_erro() {
    let b = banco().await;
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    pronto(&b, "bia", Perfil::Vendedor).await;
    let u = usuario::por_id(&b, id).await.unwrap();
    usuario::alterar(
        &b,
        id,
        AlteraUsuario {
            nome: u.nome,
            perfil: u.perfil,
            ativo: false,
            email: None,
            rev: u.rev,
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let mut codigos = Vec::new();
    for (l, s) in [
        ("bia", "senha errada de verdade"),
        ("ninguem", OUTRA),
        ("ana", OUTRA),
    ] {
        match sessao::entrar(&b, &entrar(l, s), agora()).await {
            Err(Erro::NaoAutenticado(c)) => codigos.push(c),
            outro => panic!("{l}: {outro:?}"),
        }
    }
    assert_eq!(codigos, ["sessao.credenciais"; 3]);
}

#[tokio::test]
async fn cinco_erros_bloqueiam_ate_a_senha_certa_e_o_bloqueio_vence() {
    let b = banco().await;
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    for _ in 0..5 {
        assert!(
            sessao::entrar(&b, &entrar("ana", "senha errada de verdade"), agora())
                .await
                .is_err()
        );
    }
    let u = usuario::por_id(&b, id).await.unwrap();
    assert!(u.bloqueado_ate.is_some(), "5o erro bloqueia");
    assert!(
        matches!(
            sessao::entrar(&b, &entrar("ana", OUTRA), agora()).await,
            Err(Erro::NaoAutenticado("sessao.credenciais"))
        ),
        "bloqueado nem com a senha certa"
    );
    // passado o bloqueio, a senha certa entra e o contador zera
    let depois = agora() + Duration::minutes(31);
    sessao::entrar(&b, &entrar("ana", OUTRA), depois)
        .await
        .unwrap();
    let u = usuario::por_id(&b, id).await.unwrap();
    assert!(u.bloqueado_ate.is_none());
    let falhas: i64 = sqlx::query_scalar("SELECT falhas FROM usuario WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(falhas, 0);
}

#[tokio::test]
async fn o_bloqueio_cresce_a_cada_erro_e_tem_teto() {
    let b = banco().await;
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    let mut t = agora().replace_nanosecond(0).unwrap();
    let mut duracoes = Vec::new();
    for _ in 0..12 {
        let _ = sessao::entrar(&b, &entrar("ana", "senha errada de verdade"), t).await;
        if let Some(ate) = usuario::por_id(&b, id).await.unwrap().bloqueado_ate {
            let ate = crm360_core::tempo::ler(&ate).unwrap();
            if ate > t {
                duracoes.push((ate - t).whole_minutes());
                t = ate; // tenta de novo quando o bloqueio vence
            }
        }
    }
    assert_eq!(&duracoes[..6], [1, 2, 4, 8, 16, 30]);
    assert!(duracoes.iter().all(|m| *m <= 30));
}

/// Tentativas em paralelo nao passam do limite: com o pool de 8 conexoes de um banco de arquivo, a contagem e o
/// bloqueio entram juntos, e so' as 5 primeiras chegam a conferir a senha.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tentativas_em_paralelo_nao_passam_do_limite() {
    let pasta = std::env::temp_dir().join(format!("crm360-acesso-paralelo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let db = pasta.join("crm.db");
    let s = crm360_core::cofre::Segredo::novo_em_arquivo(&pasta.join("crm.segredo")).unwrap();
    let (chave, _) = crm360_core::cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    let t = agora();
    let mut tarefas = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let b = b.clone();
        tarefas.spawn(async move {
            sessao::entrar(&b, &entrar("ana", "senha errada de verdade"), t).await
        });
    }
    while let Some(r) = tarefas.join_next().await {
        assert!(r.unwrap().is_err());
    }
    let falhas: i64 = sqlx::query_scalar("SELECT falhas FROM usuario WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    b.fechar().await;
    let _ = std::fs::remove_dir_all(&pasta);
    assert_eq!(falhas, sessao::TENTATIVAS, "so' as 5 primeiras contam");
}

async fn falhas_da_trilha(b: &Banco) -> Vec<(Option<i64>, String)> {
    sqlx::query_as("SELECT alvo_id, dados FROM evento WHERE tipo = 'sessao.falha' ORDER BY id")
        .fetch_all(b.pool())
        .await
        .unwrap()
}

/// O que foi digitado no login que nao existe (um CPF, a senha no campo errado) nao vai para a trilha, que nao se
/// apaga: so' o motivo.
#[tokio::test]
async fn login_inexistente_nao_grava_o_que_foi_digitado() {
    let b = banco().await;
    for digitado in ["123.456.789-09", "cafe com leite no campo errado"] {
        let _ = sessao::entrar(&b, &entrar(digitado, OUTRA), agora()).await;
        let _ = sessao::entrar(&b, &entrar(digitado, OUTRA), agora() + Duration::hours(1)).await;
    }
    let falhas = falhas_da_trilha(&b).await;
    assert!(!falhas.is_empty());
    for (alvo, dados) in falhas {
        assert_eq!(alvo, None);
        assert_eq!(dados, r#"{"motivo":"login_inexistente"}"#);
    }
}

/// Sem sessao, quem martela o login enche a trilha: a mesma recusa (login inexistente, conta bloqueada) entra 1 vez
/// por [`sessao::FALHA_REPETIDA`] e por conta; senha errada entra sempre (o bloqueio ja' a limita).
#[tokio::test]
async fn a_mesma_recusa_repetida_entra_uma_vez_na_janela() {
    let b = banco().await;
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    let t = agora().replace_nanosecond(0).unwrap();
    for i in 0..30 {
        let _ = sessao::entrar(&b, &entrar(&format!("ninguem{i}"), OUTRA), t).await;
    }
    for _ in 0..30 {
        let _ = sessao::entrar(&b, &entrar("ana", "senha errada de verdade"), t).await;
    }
    let contar = |f: &[(Option<i64>, String)], alvo: Option<i64>, motivo: &str| {
        f.iter()
            .filter(|(a, d)| *a == alvo && d.contains(&format!(r#""motivo":"{motivo}""#)))
            .count()
    };
    let f = falhas_da_trilha(&b).await;
    assert_eq!(contar(&f, None, "login_inexistente"), 1, "{f:?}");
    assert_eq!(contar(&f, Some(id), "senha"), 5, "{f:?}");
    assert_eq!(contar(&f, Some(id), "bloqueado"), 1, "{f:?}");
    // vencida a janela, entra de novo
    let depois = t + sessao::FALHA_REPETIDA;
    let _ = sessao::entrar(&b, &entrar("ninguem", OUTRA), depois).await;
    let _ = sessao::entrar(&b, &entrar("ninguem", OUTRA), depois).await;
    let f = falhas_da_trilha(&b).await;
    assert_eq!(contar(&f, None, "login_inexistente"), 2, "{f:?}");
    // a outra conta nao some na janela da primeira
    let bia = pronto(&b, "bia", Perfil::Vendedor).await;
    let mut tb = t;
    for _ in 0..6 {
        let _ = sessao::entrar(&b, &entrar("bia", "senha errada de verdade"), tb).await;
        tb += Duration::seconds(1);
    }
    let f = falhas_da_trilha(&b).await;
    assert_eq!(contar(&f, Some(bia), "bloqueado"), 1, "{f:?}");
    assert_eq!(contar(&f, Some(id), "bloqueado"), 1, "{f:?}");
}

/// Em paralelo (banco de arquivo, pool de 8) a recusa repetida tambem entra 1 vez: conferir e gravar na mesma
/// transacao de escrita.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn recusas_em_paralelo_entram_uma_vez() {
    let pasta = std::env::temp_dir().join(format!("crm360-falha-paralela-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let db = pasta.join("crm.db");
    let s = crm360_core::cofre::Segredo::novo_em_arquivo(&pasta.join("crm.segredo")).unwrap();
    let (chave, _) = crm360_core::cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let t = agora();
    let mut tarefas = tokio::task::JoinSet::new();
    for i in 0..20 {
        let b = b.clone();
        tarefas.spawn(async move {
            sessao::entrar(&b, &entrar(&format!("ninguem{i}"), OUTRA), t).await
        });
    }
    while let Some(r) = tarefas.join_next().await {
        assert!(
            matches!(r.unwrap(), Err(Erro::NaoAutenticado("sessao.credenciais"))),
            "a recusa em paralelo nao vira erro de banco"
        );
    }
    let f = falhas_da_trilha(&b).await;
    b.fechar().await;
    let _ = std::fs::remove_dir_all(&pasta);
    assert_eq!(f.len(), 1, "{f:?}");
}

/// Banco de ARQUIVO (o `em_memoria` tem 1 conexao e esconde a corrida) com a "ana" pronta e `n` sessoes dela.
async fn banco_de_arquivo_com_sessoes(
    nome: &str,
    n: usize,
) -> (Banco, std::path::PathBuf, i64, Vec<sessao::Sessao>) {
    let pasta = std::env::temp_dir().join(format!("crm360-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let db = pasta.join("crm.db");
    let s = crm360_core::cofre::Segredo::novo_em_arquivo(&pasta.join("crm.segredo")).unwrap();
    let (chave, _) = crm360_core::cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    let mut sessoes = Vec::new();
    for _ in 0..n {
        let e = sessao::entrar(&b, &entrar("ana", OUTRA), agora())
            .await
            .unwrap();
        sessoes.push(sessao::validar(&b, &e.token, agora()).await.unwrap());
    }
    (b, pasta, id, sessoes)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trocas_de_senha_em_paralelo_so_uma_passa() {
    let (b, pasta, _, sessoes) = banco_de_arquivo_com_sessoes("troca-paralela", 6).await;
    let mut tarefas = tokio::task::JoinSet::new();
    for (i, s) in sessoes.into_iter().enumerate() {
        let b = b.clone();
        tarefas.spawn(async move {
            let nova = format!("senha nova numero {i} do teste");
            let troca = TrocaSenha {
                atual: OUTRA.into(),
                nova: nova.clone(),
            };
            usuario::trocar_senha(&b, &s, &troca).await.map(|_| nova)
        });
    }
    let mut passaram = Vec::new();
    while let Some(r) = tarefas.join_next().await {
        if let Ok(nova) = r.unwrap() {
            passaram.push(nova);
        }
    }
    let entra_com_a_que_passou = match passaram.as_slice() {
        [nova] => sessao::entrar(&b, &entrar("ana", nova), agora())
            .await
            .is_ok(),
        _ => false,
    };
    b.fechar().await;
    let _ = std::fs::remove_dir_all(&pasta);
    assert_eq!(passaram.len(), 1, "a senha atual so' vale para uma troca");
    assert!(entra_com_a_que_passou);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn redefinicao_do_admin_no_meio_da_troca_prevalece() {
    let (b, pasta, id, sessoes) = banco_de_arquivo_com_sessoes("troca-redefinida", 3).await;
    let mut trocas = tokio::task::JoinSet::new();
    for (i, s) in sessoes.into_iter().enumerate() {
        let b = b.clone();
        trocas.spawn(async move {
            let troca = TrocaSenha {
                atual: OUTRA.into(),
                nova: format!("senha nova numero {i} do teste"),
            };
            usuario::trocar_senha(&b, &s, &troca).await
        });
    }
    let provisoria = usuario::redefinir_senha(&b, id, &Autor::sistema())
        .await
        .unwrap();
    while trocas.join_next().await.is_some() {}
    // qualquer ordem em serie termina na senha provisoria: troca antes e' sobrescrita, troca depois nao confere
    let entra = sessao::entrar(&b, &entrar("ana", &provisoria), agora()).await;
    b.fechar().await;
    let _ = std::fs::remove_dir_all(&pasta);
    assert!(entra.expect("a provisoria do admin vale").eu.trocar_senha);
}

#[tokio::test]
async fn desbloquear_libera_na_hora() {
    let b = banco().await;
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    for _ in 0..5 {
        let _ = sessao::entrar(&b, &entrar("ana", "senha errada de verdade"), agora()).await;
    }
    usuario::desbloquear(&b, id, &Autor::sistema())
        .await
        .unwrap();
    sessao::entrar(&b, &entrar("ana", OUTRA), agora())
        .await
        .unwrap();
}

#[tokio::test]
async fn sessao_vence_por_ociosidade_e_por_tempo_total() {
    let b = banco().await;
    pronto(&b, "ana", Perfil::Vendedor).await;
    let t0 = agora();
    let e = sessao::entrar(&b, &entrar("ana", OUTRA), t0).await.unwrap();
    // usada a cada 50 minutos, nao vence por ociosidade...
    let mut t = t0;
    for _ in 0..20 {
        t += Duration::minutes(50);
        if t - t0 >= sessao::DURACAO_MAXIMA {
            break;
        }
        sessao::validar(&b, &e.token, t).await.unwrap();
    }
    // ...mas vence no tempo total
    let r = sessao::validar(
        &b,
        &e.token,
        t0 + sessao::DURACAO_MAXIMA + Duration::minutes(1),
    )
    .await;
    assert!(
        matches!(r, Err(Erro::NaoAutenticado("sessao.expirada"))),
        "{r:?}"
    );

    let e = sessao::entrar(&b, &entrar("ana", OUTRA), t0).await.unwrap();
    let r = sessao::validar(
        &b,
        &e.token,
        t0 + sessao::OCIOSIDADE_MAXIMA + Duration::minutes(1),
    )
    .await;
    assert!(
        matches!(r, Err(Erro::NaoAutenticado("sessao.expirada"))),
        "{r:?}"
    );
    assert!(matches!(
        sessao::validar(&b, "lixo", t0).await,
        Err(Erro::NaoAutenticado(_))
    ));
}

/// O pedido que a tela faz sozinha, a cada minuto, nao segura a sessao aberta; o da pessoa, sim.
#[tokio::test]
async fn a_aba_esquecida_vence_mesmo_pedindo_a_cada_minuto() {
    let b = banco().await;
    pronto(&b, "ana", Perfil::Vendedor).await;
    let t0 = agora();
    let e = sessao::entrar(&b, &entrar("ana", OUTRA), t0).await.unwrap();
    let minutos = sessao::OCIOSIDADE_MAXIMA.whole_minutes();
    // o banco guarda segundos inteiros: o minuto exato do prazo ja' pode ter passado
    for m in 1..minutos {
        sessao::validar_sem_uso(&b, &e.token, t0 + Duration::minutes(m))
            .await
            .unwrap();
    }
    let r = sessao::validar_sem_uso(&b, &e.token, t0 + Duration::minutes(minutos + 1)).await;
    assert!(
        matches!(r, Err(Erro::NaoAutenticado("sessao.expirada"))),
        "{r:?}"
    );
}

#[tokio::test]
async fn usuario_desativado_por_qualquer_caminho_perde_a_sessao_no_proximo_pedido() {
    // sem passar por `usuario::alterar` (que ja' apaga as sessoes): a conferencia do `validar` e' a que vale
    let b = banco().await;
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    let e = sessao::entrar(&b, &entrar("ana", OUTRA), agora())
        .await
        .unwrap();
    sqlx::query("UPDATE usuario SET ativo = 0 WHERE id = ?")
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
    assert!(matches!(
        sessao::validar(&b, &e.token, agora()).await,
        Err(Erro::NaoAutenticado(_))
    ));
}

#[tokio::test]
async fn desativar_o_usuario_derruba_a_sessao() {
    let b = banco().await;
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    let e = sessao::entrar(&b, &entrar("ana", OUTRA), agora())
        .await
        .unwrap();
    let u = usuario::por_id(&b, id).await.unwrap();
    usuario::alterar(
        &b,
        id,
        AlteraUsuario {
            nome: u.nome,
            perfil: u.perfil,
            ativo: false,
            email: None,
            rev: u.rev,
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert!(matches!(
        sessao::validar(&b, &e.token, agora()).await,
        Err(Erro::NaoAutenticado(_))
    ));
}

#[tokio::test]
async fn trocar_a_senha_derruba_as_outras_sessoes_e_mantem_a_atual() {
    let b = banco().await;
    pronto(&b, "ana", Perfil::Vendedor).await;
    let aqui = sessao::entrar(&b, &entrar("ana", OUTRA), agora())
        .await
        .unwrap();
    let la = sessao::entrar(&b, &entrar("ana", OUTRA), agora())
        .await
        .unwrap();
    let s = sessao::validar(&b, &aqui.token, agora()).await.unwrap();
    let errada = TrocaSenha {
        atual: "nao e' esta senha".into(),
        nova: SENHA.into(),
    };
    assert_eq!(
        codigo_campo(usuario::trocar_senha(&b, &s, &errada).await),
        "usuario.senha_atual_errada"
    );
    let igual = TrocaSenha {
        atual: OUTRA.into(),
        nova: OUTRA.into(),
    };
    assert_eq!(
        codigo_campo(usuario::trocar_senha(&b, &s, &igual).await),
        "usuario.senha_igual"
    );
    usuario::trocar_senha(
        &b,
        &s,
        &TrocaSenha {
            atual: OUTRA.into(),
            nova: SENHA.into(),
        },
    )
    .await
    .unwrap();
    sessao::validar(&b, &aqui.token, agora()).await.unwrap();
    assert!(sessao::validar(&b, &la.token, agora()).await.is_err());
}

#[tokio::test]
async fn redefinir_a_senha_derruba_as_sessoes_e_a_nova_e_provisoria() {
    let b = banco().await;
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    let e = sessao::entrar(&b, &entrar("ana", OUTRA), agora())
        .await
        .unwrap();
    let nova = usuario::redefinir_senha(&b, id, &Autor::sistema())
        .await
        .unwrap();
    assert!(sessao::validar(&b, &e.token, agora()).await.is_err());
    let e = sessao::entrar(&b, &entrar("ana", &nova), agora())
        .await
        .unwrap();
    assert!(e.eu.trocar_senha);
}

#[tokio::test]
async fn acesso_e_mudanca_de_usuario_vao_para_a_trilha_sem_a_senha() {
    let b = banco().await;
    pronto(&b, "ana", Perfil::Vendedor).await;
    let _ = sessao::entrar(&b, &entrar("ana", "senha errada de verdade"), agora()).await;
    let _ = sessao::entrar(&b, &entrar("ninguem", "senha errada de verdade"), agora()).await;
    let t = tipos_da_trilha(&b).await;
    assert_eq!(
        t,
        [
            "usuario.criado",
            "sessao.entrada",
            "usuario.senha_trocada",
            "sessao.falha",
            "sessao.falha"
        ]
    );
    let dados: Vec<String> = sqlx::query_scalar("SELECT dados FROM evento")
        .fetch_all(b.pool())
        .await
        .unwrap();
    for d in dados {
        assert!(
            !d.contains(SENHA) && !d.contains(OUTRA) && !d.contains("senha errada"),
            "{d}"
        );
    }
}

// ------------------------------------------------------------------ perfil

#[test]
fn matriz_de_permissao() {
    use Permissao::*;
    let todas = [
        PessoaLer,
        PessoaEscrever,
        PessoaExcluir,
        DadoPessoalVer,
        UsuarioGerir,
        TrilhaLer,
        NegocioLer,
        NegocioEscrever,
        NegocioExcluir,
        FunilConfigurar,
        TarefaEscrever,
        TarefaDeTodos,
        EntradaTriar,
        EntradaConfigurar,
        PessoaImportar,
        PessoaExportar,
        PessoaMesclar,
        BackupGerir,
        FinalidadeGerir,
        TitularAtender,
        TitularAnonimizar,
        IncidenteGerir,
    ];
    let pode = |p: Perfil| {
        todas
            .iter()
            .copied()
            .filter(|x| p.pode(*x))
            .collect::<Vec<_>>()
    };
    assert_eq!(pode(Perfil::Administrador), todas);
    assert_eq!(
        pode(Perfil::Gestor),
        [
            PessoaLer,
            PessoaEscrever,
            PessoaExcluir,
            DadoPessoalVer,
            TrilhaLer,
            NegocioLer,
            NegocioEscrever,
            NegocioExcluir,
            FunilConfigurar,
            TarefaEscrever,
            TarefaDeTodos,
            EntradaTriar,
            EntradaConfigurar,
            PessoaImportar,
            PessoaExportar,
            PessoaMesclar,
            FinalidadeGerir,
            TitularAtender,
            IncidenteGerir
        ]
    );
    // o backup leva o banco inteiro e a anonimizacao nao tem volta: so' o administrador (o gestor tambem nao gere
    // usuario)
    // o vendedor toca o negocio do comeco ao fim (inclusive a fila de entrada), mas nao exclui nem muda o funil de
    // todos nem os canais de entrada
    assert_eq!(
        pode(Perfil::Vendedor),
        [
            PessoaLer,
            PessoaEscrever,
            DadoPessoalVer,
            NegocioLer,
            NegocioEscrever,
            TarefaEscrever,
            EntradaTriar
        ]
    );
    assert_eq!(pode(Perfil::Consulta), [PessoaLer, NegocioLer]);
}

#[tokio::test]
async fn a_sessao_exige_a_permissao_e_decide_a_mascara() {
    let b = banco().await;
    pronto(&b, "leitor", Perfil::Consulta).await;
    let e = sessao::entrar(&b, &entrar("leitor", OUTRA), agora())
        .await
        .unwrap();
    let s = sessao::validar(&b, &e.token, agora()).await.unwrap();
    s.exigir(Permissao::PessoaLer).unwrap();
    assert!(matches!(
        s.exigir(Permissao::PessoaEscrever),
        Err(Erro::SemPermissao)
    ));
    assert!(!s.visao().ver_pii);
    assert_eq!(s.autor().usuario_id, Some(s.eu.id));
}

#[tokio::test]
async fn senha_provisoria_so_deixa_trocar_a_senha() {
    let b = banco().await;
    usuario::criar(&b, novo("ana", Perfil::Administrador), &Autor::sistema())
        .await
        .unwrap();
    let e = sessao::entrar(&b, &entrar("ana", SENHA), agora())
        .await
        .unwrap();
    let s = sessao::validar(&b, &e.token, agora()).await.unwrap();
    assert!(matches!(
        s.exigir(Permissao::PessoaLer),
        Err(Erro::NaoAutenticado("sessao.senha_provisoria"))
    ));
    usuario::trocar_senha(
        &b,
        &s,
        &TrocaSenha {
            atual: SENHA.into(),
            nova: OUTRA.into(),
        },
    )
    .await
    .unwrap();
    let s = sessao::validar(&b, &e.token, agora()).await.unwrap();
    s.exigir(Permissao::PessoaLer).unwrap();
}

// ------------------------------------------------------------------ primeiros passos

#[tokio::test]
async fn primeiros_passos_saem_do_banco() {
    let b = banco().await;
    usuario::semear_administrador(&b).await.unwrap();
    let nada = PrimeirosPassos {
        equipe: false,
        pessoas: false,
        negocios: false,
        exemplos: 0,
    };
    assert_eq!(passos::situacao(&b).await.unwrap(), nada);

    let ana = usuario::criar(&b, novo("ana", Perfil::Vendedor), &Autor::sistema())
        .await
        .unwrap();
    assert!(
        passos::situacao(&b).await.unwrap().equipe,
        "2o usuario ativo"
    );
    let u = usuario::por_id(&b, ana).await.unwrap();
    let alt = AlteraUsuario {
        nome: u.nome,
        perfil: u.perfil,
        ativo: false,
        email: None,
        rev: u.rev,
    };
    usuario::alterar(&b, ana, alt, &Autor::sistema())
        .await
        .unwrap();
    assert!(
        !passos::situacao(&b).await.unwrap().equipe,
        "desativado nao conta"
    );

    let ficha = |nome: &str| PessoaEntrada {
        nome: nome.into(),
        ..Default::default()
    };
    let g = pessoa::salvar(&b, None, ficha("Bia"), &Autor::sistema())
        .await
        .unwrap();
    assert!(passos::situacao(&b).await.unwrap().pessoas);
    pessoa::excluir(&b, g.id, g.rev, &Autor::sistema())
        .await
        .unwrap();
    assert!(
        !passos::situacao(&b).await.unwrap().pessoas,
        "excluida nao conta"
    );

    let g = pessoa::salvar(&b, None, ficha("Caio"), &Autor::sistema())
        .await
        .unwrap();
    assert!(!passos::situacao(&b).await.unwrap().negocios);
    let n = NovoNegocio {
        pessoa_id: g.id,
        titulo: "Proposta".into(),
        valor_centavos: 1000,
        ..Default::default()
    };
    negocio::criar(&b, &n, &Autor::sistema()).await.unwrap();
    let p = passos::situacao(&b).await.unwrap();
    assert!(p.pessoas && p.negocios && !p.equipe, "{p:?}");
}

#[tokio::test]
async fn redefinir_pela_console_reativa_e_a_nova_entra() {
    let b = banco().await;
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    sqlx::query("UPDATE usuario SET ativo = 0 WHERE id = ?")
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
    let antes = tipos_da_trilha(&b).await;
    assert!(matches!(
        usuario::redefinir_pela_console(&b, "ninguem").await,
        Err(Erro::NaoEncontrado)
    ));
    assert_eq!(tipos_da_trilha(&b).await, antes);
    let nova = usuario::redefinir_pela_console(&b, " ANA ").await.unwrap();
    // a reativacao entra na trilha como alteracao do campo `ativo`, antes da senha redefinida
    let depois = tipos_da_trilha(&b).await;
    assert_eq!(
        depois[antes.len()..],
        ["usuario.alterado", "usuario.senha_redefinida"],
        "{depois:?}"
    );
    let dados: String = sqlx::query_scalar(
        "SELECT dados FROM evento WHERE alvo = 'usuario' AND tipo = 'usuario.alterado' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(b.pool())
    .await
    .unwrap();
    assert_eq!(dados, r#"{"campos":["ativo"]}"#);
    let e = sessao::entrar(&b, &entrar("ana", &nova), agora())
        .await
        .unwrap();
    assert!(e.eu.trocar_senha);
    // ja' ativo: so' a senha redefinida
    let antes = tipos_da_trilha(&b).await;
    usuario::redefinir_pela_console(&b, "ana").await.unwrap();
    assert_eq!(
        tipos_da_trilha(&b).await[antes.len()..],
        ["usuario.senha_redefinida"]
    );
}

#[tokio::test]
async fn redefinir_pela_console_e_tudo_ou_nada() {
    let b = banco().await;
    let id = pronto(&b, "ana", Perfil::Vendedor).await;
    sqlx::query("UPDATE usuario SET ativo = 0 WHERE id = ?")
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
    // a troca da senha falha depois de o usuario ser reativado: nada pode ficar pela metade
    sqlx::query(
        "CREATE TRIGGER barra_senha BEFORE UPDATE OF senha_hash ON usuario
         BEGIN SELECT RAISE(ABORT, 'barrado'); END",
    )
    .execute(b.pool())
    .await
    .unwrap();
    assert!(usuario::redefinir_pela_console(&b, "ana").await.is_err());
    let ativo: i64 = sqlx::query_scalar("SELECT ativo FROM usuario WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(ativo, 0);
}
