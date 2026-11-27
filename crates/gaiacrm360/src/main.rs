// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O executavel do gaiacrm360.
//!
//! ```text
//! gaiacrm360 servir [--banco ARQUIVO] [--segredo ARQUIVO] [--endereco IP:PORTA] [--cookie-seguro | --sem-cookie-seguro]
//! gaiacrm360 redefinir-senha LOGIN [--banco ARQUIVO] [--segredo ARQUIVO]
//! gaiacrm360 cofre frase [--banco ARQUIVO] [--segredo ARQUIVO]
//! gaiacrm360 cofre trocar-segredo --novo ARQUIVO [--banco ARQUIVO] [--segredo ARQUIVO]
//! gaiacrm360 cofre recuperar --novo ARQUIVO [--banco ARQUIVO]
//! gaiacrm360 cifrar-banco --de ARQUIVO [--banco ARQUIVO] [--segredo ARQUIVO]
//! gaiacrm360 versao
//! ```
//!
//! Sem `--banco`, o banco fica em `dados/gaiacrm360.db`, ao lado do executavel. O banco e' cifrado; a chave fica no
//! cofre `<banco>.cofre`, aberto pelo SEGREDO (`--segredo`, ou a variavel `GAIACRM360_SEGREDO`, ou
//! `<pasta do banco>/<nome>.segredo`). Na primeira partida, com o banco vazio, nascem o segredo (se faltar), o cofre,
//! a frase de recuperacao e o administrador `admin` com uma senha sorteada: a frase e a senha aparecem uma vez nesta
//! console e nunca no registro.

use std::io::BufRead as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crm360_api::{roteador, Config, Estado};
use crm360_core::banco::Banco;
use crm360_core::cofre::{self, ErroCofre, Segredo};
use crm360_core::mensagens::{self, Idioma};
use crm360_core::usuario;

include!(concat!(env!("OUT_DIR"), "/face.rs"));

const AJUDA: &str = "uso:
  gaiacrm360 servir [--banco ARQUIVO] [--segredo ARQUIVO] [--endereco IP:PORTA] [--cookie-seguro | --sem-cookie-seguro]
  gaiacrm360 redefinir-senha LOGIN [--banco ARQUIVO] [--segredo ARQUIVO]
  gaiacrm360 cofre frase [--banco ARQUIVO] [--segredo ARQUIVO]
  gaiacrm360 cofre trocar-segredo --novo ARQUIVO [--banco ARQUIVO] [--segredo ARQUIVO]
  gaiacrm360 cofre recuperar --novo ARQUIVO [--banco ARQUIVO]
  gaiacrm360 cifrar-banco --de ARQUIVO [--banco ARQUIVO] [--segredo ARQUIVO]
  gaiacrm360 versao

O endereco padrao e' 127.0.0.1:8360. O cookie da sessao sai com Secure, menos quando o endereco e' local
(127.0.0.1 ou ::1) e nenhuma das duas opcoes foi dada.

O banco e' cifrado. O SEGREDO abre o cofre da chave (<banco>.cofre). Sem --segredo vale a variavel
GAIACRM360_SEGREDO e, sem ela, <pasta do banco>/<nome>.segredo. Guarde uma copia do segredo e a frase de
recuperacao FORA deste computador: sem um dos dois o banco nao abre. Para o banco valer contra roubo do disco,
o segredo nao pode ficar no mesmo disco (pendrive, pasta de rede) e se usa --segredo.
  cofre frase           gera uma frase de recuperacao nova (a anterior deixa de valer)
  cofre trocar-segredo  cria um segredo novo em --novo e aposenta o atual
  cofre recuperar       perdeu o segredo: le a frase da entrada e cria um segredo novo em --novo
  cifrar-banco          copia um banco em claro (--de) para um banco cifrado novo; a origem nao muda";

struct Opcoes {
    comando: String,
    sub: Option<String>,
    login: Option<String>,
    banco: Option<PathBuf>,
    segredo: Option<PathBuf>,
    novo: Option<PathBuf>,
    de: Option<PathBuf>,
    endereco: SocketAddr,
    cookie_seguro: Option<bool>,
}

fn ler_opcoes(args: &[String]) -> Result<Opcoes, String> {
    let mut o = Opcoes {
        comando: args.first().cloned().unwrap_or_default(),
        sub: None,
        login: None,
        banco: None,
        segredo: None,
        novo: None,
        de: None,
        endereco: SocketAddr::from(([127, 0, 0, 1], 8360)),
        cookie_seguro: None,
    };
    let mut i = 1;
    while i < args.len() {
        let valor = |i: usize| {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("falta o valor de {}", args[i]))
        };
        match args[i].as_str() {
            "--banco" => {
                o.banco = Some(PathBuf::from(valor(i)?));
                i += 1;
            }
            "--segredo" => {
                o.segredo = Some(PathBuf::from(valor(i)?));
                i += 1;
            }
            "--novo" => {
                o.novo = Some(PathBuf::from(valor(i)?));
                i += 1;
            }
            "--de" => {
                o.de = Some(PathBuf::from(valor(i)?));
                i += 1;
            }
            "--endereco" => {
                o.endereco = valor(i)?
                    .parse()
                    .map_err(|_| "endereco invalido (use IP:PORTA)".to_string())?;
                i += 1;
            }
            "--cookie-seguro" => o.cookie_seguro = Some(true),
            "--sem-cookie-seguro" => o.cookie_seguro = Some(false),
            outro if !outro.starts_with("--") && o.comando == "cofre" && o.sub.is_none() => {
                o.sub = Some(outro.to_string())
            }
            outro if !outro.starts_with("--") && o.login.is_none() => {
                o.login = Some(outro.to_string())
            }
            outro => return Err(format!("opcao desconhecida: {outro}")),
        }
        i += 1;
    }
    Ok(o)
}

fn banco_padrao() -> PathBuf {
    let pasta = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    pasta.join("dados").join("gaiacrm360.db")
}

/// O arquivo do segredo: a opcao, a variavel ou `<pasta do banco>/<nome>.segredo`.
fn caminho_do_segredo(opcao: Option<PathBuf>, banco: &Path) -> PathBuf {
    if let Some(s) = opcao {
        return s;
    }
    if let Some(s) = std::env::var_os("GAIACRM360_SEGREDO").filter(|s| !s.is_empty()) {
        return PathBuf::from(s);
    }
    banco.with_extension("segredo")
}

/// O texto do erro do cofre para a console: a mensagem do catalogo e, quando ajuda, o detalhe.
fn texto_do_erro(e: &ErroCofre) -> String {
    let base = mensagens::texto(e.codigo(), Idioma::PtBr).to_string();
    match e {
        ErroCofre::SemSegredo(d)
        | ErroCofre::Disco(d)
        | ErroCofre::Banco(d)
        | ErroCofre::CopiaDiferente(d) => format!("{base} ({d})"),
        _ => base,
    }
}

fn mostrar_frase(frase: &str) {
    eprintln!();
    eprintln!("FRASE DE RECUPERACAO (aparece so' agora; anote e guarde longe deste computador):");
    eprintln!();
    eprintln!("    {frase}");
    eprintln!();
    eprintln!("Ela abre o banco se o segredo se perder. Quem tiver a frase e o banco le os dados.");
    eprintln!();
}

/// Abre o banco cifrado. `primeira_partida` = sem banco e sem cofre, cria o segredo (se faltar), o cofre e a frase.
async fn abrir(
    banco: Option<PathBuf>,
    segredo: Option<PathBuf>,
    primeira_partida: bool,
) -> Result<Banco, String> {
    let caminho = banco.unwrap_or_else(banco_padrao);
    if let Some(pasta) = caminho.parent() {
        std::fs::create_dir_all(pasta)
            .map_err(|e| format!("nao consegui criar a pasta do banco: {e}"))?;
    }
    let seg = caminho_do_segredo(segredo, &caminho);
    let erro = |e: ErroCofre| texto_do_erro(&e);
    if cofre::esta_em_claro(&caminho).map_err(erro)? {
        return Err(erro(ErroCofre::BancoEmClaro));
    }
    let novo = primeira_partida && !caminho.exists() && !cofre::caminho_do_cofre(&caminho).exists();
    let chave = if novo {
        let s = if seg.exists() {
            Segredo::de_arquivo(&seg).map_err(erro)?
        } else {
            let s = Segredo::novo_em_arquivo(&seg).map_err(erro)?;
            eprintln!("Segredo do banco criado em {}.", seg.display());
            s
        };
        let (chave, frase) = cofre::criar(&caminho, &s).map_err(erro)?;
        mostrar_frase(&frase);
        chave
    } else {
        let s = Segredo::de_arquivo(&seg).map_err(erro)?;
        cofre::abrir(&caminho, &s).map_err(erro)?
    };
    Banco::abrir_cifrado(&caminho, &chave).await.map_err(erro)
}

async fn servir(o: Opcoes) -> Result<(), String> {
    let banco = abrir(o.banco, o.segredo, true).await?;
    if let Some(senha) = usuario::semear_administrador(&banco)
        .await
        .map_err(|e| e.to_string())?
    {
        eprintln!("Primeira partida: usuario `admin`, senha provisoria `{senha}`.");
        eprintln!("Ela aparece so' agora; a primeira entrada pede a troca.");
    }
    let cookie_seguro = o.cookie_seguro.unwrap_or(!o.endereco.ip().is_loopback());
    let estado = Estado::novo(
        banco.clone(),
        Config {
            cookie_seguro,
            ..Config::default()
        },
    )
    .com_face(FACE);
    let app = roteador(estado);
    let ouvinte = tokio::net::TcpListener::bind(o.endereco)
        .await
        .map_err(|e| format!("nao consegui abrir {}: {e}", o.endereco))?;
    if FACE.is_empty() {
        tracing::warn!("este executavel nao traz a interface: so' a API responde");
    }
    tracing::info!(endereco = %o.endereco, arquivos_da_interface = FACE.len(), "gaiacrm360 no ar");
    axum::serve(
        ouvinte,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
    .map_err(|e| e.to_string())?;
    // o SQLCipher pede as conexoes fechadas antes de o processo sair
    banco.fechar().await;
    Ok(())
}

async fn redefinir(o: Opcoes) -> Result<(), String> {
    let login = o.login.ok_or("falta o login")?;
    let banco = abrir(o.banco, o.segredo, false).await?;
    let senha = usuario::redefinir_pela_console(&banco, &login)
        .await
        .map_err(|e| match e {
            crm360_core::erro::Erro::NaoEncontrado => format!("login `{login}` nao existe"),
            outro => outro.to_string(),
        });
    banco.fechar().await;
    let senha = senha?;
    println!("Senha provisoria de `{login}`: {senha}");
    println!("As sessoes dele foram encerradas; a primeira entrada pede a troca.");
    Ok(())
}

fn ler_frase() -> Result<String, String> {
    eprintln!("Digite a frase de recuperacao e tecle Enter:");
    let mut linha = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut linha)
        .map_err(|e| format!("nao consegui ler a frase: {e}"))?;
    Ok(linha)
}

fn comando_cofre(o: Opcoes) -> Result<(), String> {
    let caminho = o.banco.unwrap_or_else(banco_padrao);
    let erro = |e: ErroCofre| texto_do_erro(&e);
    match o.sub.as_deref() {
        Some("frase") => {
            let s = Segredo::de_arquivo(&caminho_do_segredo(o.segredo, &caminho)).map_err(erro)?;
            let frase = cofre::nova_frase(&caminho, &s).map_err(erro)?;
            mostrar_frase(&frase);
            eprintln!("A frase anterior deixou de valer.");
            Ok(())
        }
        Some("trocar-segredo") => {
            let novo = o
                .novo
                .ok_or("falta --novo ARQUIVO (onde gravar o segredo novo)")?;
            let atual =
                Segredo::de_arquivo(&caminho_do_segredo(o.segredo, &caminho)).map_err(erro)?;
            // o segredo novo nasce no arquivo antes; se o cofre recusar, o arquivo novo sai
            let s = Segredo::novo_em_arquivo(&novo).map_err(erro)?;
            if let Err(e) = cofre::trocar_segredo(&caminho, &atual, &s) {
                let _ = std::fs::remove_file(&novo);
                return Err(erro(e));
            }
            eprintln!(
                "Segredo novo em {}. O anterior deixou de abrir o banco.",
                novo.display()
            );
            Ok(())
        }
        Some("recuperar") => {
            let novo = o
                .novo
                .ok_or("falta --novo ARQUIVO (onde gravar o segredo novo)")?;
            if novo.exists() {
                return Err(erro(ErroCofre::JaExiste));
            }
            let frase = ler_frase()?;
            let s = Segredo::novo_em_arquivo(&novo).map_err(erro)?;
            if let Err(e) = cofre::recuperar(&caminho, &frase, &s) {
                let _ = std::fs::remove_file(&novo);
                return Err(erro(e));
            }
            eprintln!(
                "Banco recuperado: o segredo novo esta em {}. A frase continua valendo.",
                novo.display()
            );
            Ok(())
        }
        _ => Err("use: cofre frase | cofre trocar-segredo | cofre recuperar".to_string()),
    }
}

async fn cifrar(o: Opcoes) -> Result<(), String> {
    let origem = o.de.ok_or("falta --de ARQUIVO (o banco em claro)")?;
    let destino = o.banco.unwrap_or_else(banco_padrao);
    let erro = |e: ErroCofre| texto_do_erro(&e);
    if destino.exists() {
        return Err(erro(ErroCofre::DestinoExiste));
    }
    if !cofre::esta_em_claro(&origem).map_err(erro)? {
        return Err(erro(ErroCofre::OrigemNaoEmClaro));
    }
    if let Some(pasta) = destino.parent() {
        std::fs::create_dir_all(pasta)
            .map_err(|e| format!("nao consegui criar a pasta do banco: {e}"))?;
    }
    let seg = caminho_do_segredo(o.segredo, &destino);
    let segredo_novo = !seg.exists();
    let s = if segredo_novo {
        Segredo::novo_em_arquivo(&seg).map_err(erro)?
    } else {
        Segredo::de_arquivo(&seg).map_err(erro)?
    };
    let desfazer = |segredo_novo: bool| {
        let _ = std::fs::remove_file(cofre::caminho_do_cofre(&destino));
        if segredo_novo {
            let _ = std::fs::remove_file(&seg);
        }
    };
    let (chave, frase) = match cofre::criar(&destino, &s) {
        Ok(c) => c,
        Err(e) => {
            if segredo_novo {
                let _ = std::fs::remove_file(&seg);
            }
            return Err(erro(e));
        }
    };
    let contagem = match Banco::cifrar_copia(&origem, &destino, &chave).await {
        Ok(c) => c,
        Err(e) => {
            desfazer(segredo_novo);
            return Err(erro(e));
        }
    };
    let linhas: i64 = contagem.iter().map(|(_, n)| n).sum();
    eprintln!(
        "Copia cifrada em {}: {} tabelas, {linhas} linhas, conferidas com a origem.",
        destino.display(),
        contagem.len()
    );
    if segredo_novo {
        eprintln!("Segredo do banco criado em {}.", seg.display());
    }
    mostrar_frase(&frase);
    eprintln!(
        "A origem {} nao mudou. Depois de conferir o sistema com o banco novo, apague-a: ela esta legivel.",
        origem.display()
    );
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let o = match ler_opcoes(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}\n\n{AJUDA}");
            return ExitCode::from(2);
        }
    };
    let r = match o.comando.as_str() {
        "servir" => servir(o).await,
        "redefinir-senha" => redefinir(o).await,
        "cofre" => comando_cofre(o),
        "cifrar-banco" => cifrar(o).await,
        "versao" => {
            println!("gaiacrm360 {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => {
            eprintln!("{AJUDA}");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erro: {e}");
            ExitCode::FAILURE
        }
    }
}
