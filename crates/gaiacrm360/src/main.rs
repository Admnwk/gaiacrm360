// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O executavel do gaiacrm360.
//!
//! ```text
//! gaiacrm360 servir [--banco ARQUIVO] [--endereco IP:PORTA] [--cookie-seguro | --sem-cookie-seguro]
//! gaiacrm360 redefinir-senha LOGIN [--banco ARQUIVO]
//! gaiacrm360 versao
//! ```
//!
//! Sem `--banco`, o banco fica em `dados/gaiacrm360.db`, ao lado do executavel. Na primeira partida, com o banco
//! vazio, o administrador `admin` nasce com uma senha sorteada, mostrada uma vez nesta console e nunca no
//! registro; ela e' provisoria e a primeira entrada pede a troca.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use crm360_api::{roteador, Config, Estado};
use crm360_core::banco::Banco;
use crm360_core::usuario;

include!(concat!(env!("OUT_DIR"), "/face.rs"));

const AJUDA: &str = "uso:
  gaiacrm360 servir [--banco ARQUIVO] [--endereco IP:PORTA] [--cookie-seguro | --sem-cookie-seguro]
  gaiacrm360 redefinir-senha LOGIN [--banco ARQUIVO]
  gaiacrm360 versao

O endereco padrao e' 127.0.0.1:8360. O cookie da sessao sai com Secure, menos quando o endereco e' local
(127.0.0.1 ou ::1) e nenhuma das duas opcoes foi dada.";

struct Opcoes {
    comando: String,
    login: Option<String>,
    banco: Option<PathBuf>,
    endereco: SocketAddr,
    cookie_seguro: Option<bool>,
}

fn ler_opcoes(args: &[String]) -> Result<Opcoes, String> {
    let mut o = Opcoes {
        comando: args.first().cloned().unwrap_or_default(),
        login: None,
        banco: None,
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
            "--endereco" => {
                o.endereco = valor(i)?
                    .parse()
                    .map_err(|_| "endereco invalido (use IP:PORTA)".to_string())?;
                i += 1;
            }
            "--cookie-seguro" => o.cookie_seguro = Some(true),
            "--sem-cookie-seguro" => o.cookie_seguro = Some(false),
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

async fn abrir(caminho: Option<PathBuf>) -> Result<Banco, String> {
    let caminho = caminho.unwrap_or_else(banco_padrao);
    if let Some(pasta) = caminho.parent() {
        std::fs::create_dir_all(pasta)
            .map_err(|e| format!("nao consegui criar a pasta do banco: {e}"))?;
    }
    Banco::abrir(&caminho)
        .await
        .map_err(|e| format!("nao consegui abrir o banco: {e}"))
}

async fn servir(o: Opcoes) -> Result<(), String> {
    let banco = abrir(o.banco).await?;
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
    banco.fechar().await;
    Ok(())
}

async fn redefinir(o: Opcoes) -> Result<(), String> {
    let login = o.login.ok_or("falta o login")?;
    let banco = abrir(o.banco).await?;
    let senha = usuario::redefinir_pela_console(&banco, &login)
        .await
        .map_err(|e| match e {
            crm360_core::erro::Erro::NaoEncontrado => format!("login `{login}` nao existe"),
            outro => outro.to_string(),
        })?;
    banco.fechar().await;
    println!("Senha provisoria de `{login}`: {senha}");
    println!("As sessoes dele foram encerradas; a primeira entrada pede a troca.");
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
