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
//! gaiacrm360 backup [--banco ARQUIVO] [--segredo ARQUIVO] [--backup-pasta PASTA]
//! gaiacrm360 restaurar --de ARQUIVO [--banco ARQUIVO] [--segredo ARQUIVO]
//! gaiacrm360 versao
//! ```
//!
//! O `servir` faz backup sozinho (`--backup-horas`, padrao 24; 0 desliga) em `<pasta do banco>/backup`
//! (`--backup-pasta`), com copia opcional para outra pasta (`--backup-espelho`). Ele segura a trava do banco: com ele
//! no ar, `restaurar` (e um segundo `servir` no mesmo banco) e' recusado. Ele tambem anda a fila dos avisos para
//! outro sistema (a cada 5 segundos), responde a consulta de CNPJ e CEP e manda e-mail pelo servidor configurado na tela;
//! `--saida-local`, `--consulta-base` e `--email-raiz` sao so' para teste.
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
use std::sync::Arc;

use atendimento::Limites;
use crm360_api::{roteador, Config, Estado};
use crm360_core::backup::{self, Agenda, ErroBackup, Trava};
use crm360_core::banco::Banco;
use crm360_core::cofre::{self, ErroCofre, Segredo};
use crm360_core::evento::Autor;
use crm360_core::mensagens::{self, Idioma};
use crm360_core::usuario;

include!(concat!(env!("OUT_DIR"), "/face.rs"));

mod atendimento;
// A regra de compressao do build.rs, aqui so' para os testes conferirem a interface embutida.
#[cfg(test)]
mod compactar;
mod rede;
mod registro;

const AJUDA: &str = "uso:
  gaiacrm360            sem nada (o duplo clique no Windows): o mesmo que `servir` e abre o navegador
  gaiacrm360 servir [--banco ARQUIVO] [--segredo ARQUIVO] [--endereco IP:PORTA] [--cookie-seguro | --sem-cookie-seguro]
                    [--cabecalho-do-proxy NOME]
  gaiacrm360 redefinir-senha LOGIN [--banco ARQUIVO] [--segredo ARQUIVO]
  gaiacrm360 cofre frase [--banco ARQUIVO] [--segredo ARQUIVO]
  gaiacrm360 cofre trocar-segredo --novo ARQUIVO [--banco ARQUIVO] [--segredo ARQUIVO]
  gaiacrm360 cofre recuperar --novo ARQUIVO [--banco ARQUIVO]
  gaiacrm360 cifrar-banco --de ARQUIVO [--banco ARQUIVO] [--segredo ARQUIVO]
  gaiacrm360 backup [--banco ARQUIVO] [--segredo ARQUIVO] [--backup-pasta PASTA]
  gaiacrm360 restaurar --de ARQUIVO [--banco ARQUIVO] [--segredo ARQUIVO]
  gaiacrm360 versao

servir, backup automatico: [--backup-pasta PASTA] [--backup-espelho PASTA] [--backup-horas N]
  PASTA padrao: <pasta do banco>/backup. N padrao: 24 (0 desliga o automatico; a tela continua fazendo).
  O espelho recebe cada copia (outro disco, pendrive, pasta de rede). Quantos guardar muda na tela de backup.
  --anexos-gb N         quanto os anexos das fichas podem ocupar somados, em GB. Padrao: 10 (0 = sem limite). Eles moram
                        no banco, e cada backup leva todos.
  --saida-local         SO' PARA TESTE: os avisos para outro sistema aceitam este computador como destino
                        (sem a opcao, o endereco local e' sempre recusado).
  --consulta-base URL   SO' PARA TESTE, junto de --saida-local: a consulta de CNPJ e CEP pergunta a URL (um
                        servidor neste computador) no lugar dos servicos publicos.
  --email-raiz ARQUIVO  SO' PARA TESTE, junto de --saida-local: o e-mail confia so' nesta autoridade (certificado
                        DER) para o servidor de e-mail de teste neste computador.
  restaurar             com o servidor PARADO: confere o backup (--de) e a versao dele, guarda o banco atual em
                        antes_da_restauracao_<data> e troca. O --segredo e' o que abria o banco quando o backup
                        foi feito.

O endereco padrao e' 127.0.0.1:8360. O cookie da sessao sai com Secure, menos quando o endereco e' local
(127.0.0.1 ou ::1) e nenhuma das duas opcoes foi dada.

Atras de um proxy neste computador, o limite de tentativas conta pelo endereco que o proxy informa. Sem opcao serve o
tunel da Cloudflare e o nginx que acrescenta ao X-Forwarded-For. Nos outros casos diga o cabecalho que o SEU proxy
sempre escreve: --cabecalho-do-proxy X-Real-IP, ou CF-Connecting-IP quando a Cloudflare chega a um nginx que so' aceita
conexao dela.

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
    cabecalho_do_proxy: Option<axum::http::HeaderName>,
    backup_pasta: Option<PathBuf>,
    backup_espelho: Option<PathBuf>,
    backup_horas: u32,
    /// Quantos GB os anexos podem ocupar somados (0 = sem limite).
    anexos_gb: u32,
    saida_local: bool,
    consulta_base: Option<String>,
    email_raiz: Option<PathBuf>,
    /// Aberto sem argumento (duplo clique): abre o navegador e, se der erro, espera antes de a janela fechar.
    duplo_clique: bool,
}

/// O endereco para o navegador: o servidor que ouve em todas as interfaces e' aberto pelo proprio computador.
fn endereco_para_abrir(e: SocketAddr) -> String {
    let ip = if e.ip().is_unspecified() {
        std::net::IpAddr::from([127, 0, 0, 1])
    } else {
        e.ip()
    };
    format!("http://{}/", SocketAddr::new(ip, e.port()))
}

/// Os navegadores que abrem a pagina numa janela de aplicativo (`--app`), na ordem de preferencia: o Edge vem com o
/// Windows; depois Chrome e Brave. Caminho relativo a uma das pastas de programas.
const NAVEGADORES_DE_JANELA: &[&[&str]] = &[
    &["Microsoft", "Edge", "Application", "msedge.exe"],
    &["Google", "Chrome", "Application", "chrome.exe"],
    &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"],
];

/// O primeiro navegador de [`NAVEGADORES_DE_JANELA`] instalado para todos (64 e 32 bits) ou so' para o usuario.
/// `pasta` le a variavel de ambiente e `existe` confere o arquivo (os dois de fora, para o teste).
fn navegador_de_janela(
    pasta: impl Fn(&str) -> Option<std::ffi::OsString>,
    existe: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let raizes: Vec<PathBuf> = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(|v| pasta(v).filter(|p| !p.is_empty()))
        .map(PathBuf::from)
        .collect();
    NAVEGADORES_DE_JANELA.iter().find_map(|partes| {
        raizes
            .iter()
            .map(|r| partes.iter().fold(r.clone(), |c, p| c.join(p)))
            .find(|p| existe(p))
    })
}

/// A janela de aplicativo: so' a pagina, sem barra de endereco nem abas.
fn argumentos_da_janela(url: &str) -> [String; 1] {
    [format!("--app={url}")]
}

/// Abre o endereco numa janela de aplicativo (Windows: Edge, Chrome ou Brave) ou, sem nenhum deles, no navegador
/// padrao, numa aba comum. Falhar aqui nao para o servidor: o endereco ja' saiu na janela.
fn abrir_navegador(url: &str) {
    if cfg!(windows) {
        if let Some(nav) = navegador_de_janela(|v| std::env::var_os(v), Path::is_file) {
            match std::process::Command::new(&nav)
                .args(argumentos_da_janela(url))
                .spawn()
            {
                Ok(_) => return,
                Err(e) => tracing::warn!(erro = %e, "nao consegui abrir a janela de aplicativo"),
            }
        }
    }
    let r = if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = r {
        tracing::warn!(erro = %e, "nao consegui abrir o navegador");
    }
}

/// A resposta HTTP e' a da saude deste programa (`200` com `"ok":true`)?
fn e_a_saude_no_ar(resposta: &str) -> bool {
    let status = resposta.lines().next().unwrap_or("");
    status.starts_with("HTTP/1.")
        && status.split_whitespace().nth(1) == Some("200")
        && resposta.contains("\"ok\":true")
}

/// Ja' ha' um gaiacrm360 respondendo neste endereco? Pergunta a saude pelo proprio computador, com prazo curto.
fn ja_no_ar(endereco: SocketAddr) -> bool {
    use std::io::{Read as _, Write as _};
    let ip = if endereco.ip().is_unspecified() {
        std::net::IpAddr::from([127, 0, 0, 1])
    } else {
        endereco.ip()
    };
    let prazo = std::time::Duration::from_secs(2);
    let Ok(mut c) =
        std::net::TcpStream::connect_timeout(&SocketAddr::new(ip, endereco.port()), prazo)
    else {
        return false;
    };
    let _ = c.set_read_timeout(Some(prazo));
    let _ = c.set_write_timeout(Some(prazo));
    if c.write_all(b"GET /api/v1/saude HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut resposta = Vec::new();
    let _ = c.take(4096).read_to_end(&mut resposta);
    e_a_saude_no_ar(&String::from_utf8_lossy(&resposta))
}

fn ler_opcoes(args: &[String]) -> Result<Opcoes, String> {
    let mut o = Opcoes {
        // sem argumento = o duplo clique: sobe o servidor
        comando: args.first().cloned().unwrap_or_else(|| "servir".into()),
        sub: None,
        login: None,
        banco: None,
        segredo: None,
        novo: None,
        de: None,
        endereco: SocketAddr::from(([127, 0, 0, 1], 8360)),
        cookie_seguro: None,
        cabecalho_do_proxy: None,
        backup_pasta: None,
        backup_espelho: None,
        backup_horas: 24,
        anexos_gb: 10,
        saida_local: false,
        consulta_base: None,
        email_raiz: None,
        duplo_clique: args.is_empty(),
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
            "--backup-pasta" => {
                o.backup_pasta = Some(PathBuf::from(valor(i)?));
                i += 1;
            }
            "--backup-espelho" => {
                o.backup_espelho = Some(PathBuf::from(valor(i)?));
                i += 1;
            }
            "--backup-horas" => {
                o.backup_horas = valor(i)?
                    .parse()
                    .ok()
                    .filter(|h| *h <= 24 * 31)
                    .ok_or_else(|| "--backup-horas: de 0 a 744".to_string())?;
                i += 1;
            }
            "--anexos-gb" => {
                o.anexos_gb = valor(i)?
                    .parse()
                    .ok()
                    .filter(|g| *g <= 100_000)
                    .ok_or_else(|| "--anexos-gb: de 0 a 100000".to_string())?;
                i += 1;
            }
            "--endereco" => {
                o.endereco = valor(i)?
                    .parse()
                    .map_err(|_| "endereco invalido (use IP:PORTA)".to_string())?;
                i += 1;
            }
            "--cabecalho-do-proxy" => {
                o.cabecalho_do_proxy = match valor(i)?.parse::<axum::http::HeaderName>() {
                    Ok(nome) if nome != "forwarded" => Some(nome),
                    _ => return Err("--cabecalho-do-proxy: use o nome de um cabecalho que traga so' o endereco, como X-Real-IP".into()),
                };
                i += 1;
            }
            "--cookie-seguro" => o.cookie_seguro = Some(true),
            "--sem-cookie-seguro" => o.cookie_seguro = Some(false),
            "--saida-local" => o.saida_local = true,
            "--email-raiz" => {
                o.email_raiz = Some(PathBuf::from(valor(i)?));
                i += 1;
            }
            "--consulta-base" => {
                o.consulta_base = Some(valor(i)?);
                i += 1;
            }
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
        | ErroCofre::Danificado(d)
        | ErroCofre::CopiaDiferente(d) => format!("{base} ({d})"),
        ErroCofre::VersaoMaisNova { banco, programa } => {
            format!("{base} (banco {banco}, programa {programa})")
        }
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
    copias: Option<PathBuf>,
    primeira_partida: bool,
) -> Result<Banco, String> {
    let caminho = banco.unwrap_or_else(banco_padrao);
    if let Some(pasta) = caminho.parent() {
        std::fs::create_dir_all(pasta)
            .map_err(|e| format!("nao consegui criar a pasta do banco: {e}"))?;
    }
    backup::conferir_no_lugar(&caminho).map_err(|e| texto_do_backup(&e))?;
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
    let copias = pasta_de_backup(copias, &caminho);
    let agora = crm360_core::tempo::agora();
    if let Some(nome) = backup::antes_de_atualizar(&caminho, &chave, &copias, agora)
        .await
        .map_err(|e| texto_do_backup(&e))?
    {
        eprintln!(
            "O banco vai ser atualizado para esta versao. O backup anterior ficou em {}.",
            copias.join(nome).display()
        );
    }
    Banco::abrir_cifrado(&caminho, &chave).await.map_err(erro)
}

fn texto_do_backup(e: &ErroBackup) -> String {
    match e {
        ErroBackup::Cofre(c) => texto_do_erro(c),
        ErroBackup::Invalido(d)
        | ErroBackup::Disco(d)
        | ErroBackup::Interrompida(d)
        | ErroBackup::AntesDeAtualizar(d)
        | ErroBackup::Interno(d) => {
            format!("{} ({d})", mensagens::texto(e.codigo(), Idioma::PtBr))
        }
        ErroBackup::VersaoMaisNova { backup, programa } => format!(
            "{} (backup {backup}, programa {programa})",
            mensagens::texto(e.codigo(), Idioma::PtBr)
        ),
        _ => mensagens::texto(e.codigo(), Idioma::PtBr).to_string(),
    }
}

fn pasta_de_backup(opcao: Option<PathBuf>, banco: &Path) -> PathBuf {
    opcao.unwrap_or_else(|| {
        banco
            .parent()
            .map_or_else(|| PathBuf::from("backup"), |p| p.join("backup"))
    })
}

/// A rotina automatica: confere a cada 10 minutos se o backup mais novo passou do intervalo. O registro leva so' o
/// nome do arquivo (nunca a pasta); na falha, tambem a causa que o sistema deu.
fn rotina_de_backup(banco: Banco, agenda: Arc<Agenda>, horas: u32) {
    if horas == 0 {
        return;
    }
    let intervalo = time::Duration::hours(i64::from(horas));
    tokio::spawn(async move {
        let mut relogio = tokio::time::interval(std::time::Duration::from_secs(600));
        relogio.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            relogio.tick().await;
            crm360_core::panico::volta(
                "backup automatico",
                backup_se_vencido(&banco, &agenda, intervalo),
            )
            .await;
        }
    });
}

/// Uma volta da rotina de backup.
async fn backup_se_vencido(banco: &Banco, agenda: &Agenda, intervalo: time::Duration) {
    let agora = crm360_core::tempo::agora();
    if !agenda.vencida(banco, agora, intervalo).await {
        return;
    }
    match agenda.rodar(banco, agora, &Autor::sistema()).await {
        Ok(r) => tracing::info!(
            arquivo = r.copia.as_ref().map(|c| c.nome.as_str()),
            removidos = r.removidos,
            aviso = r.aviso,
            "backup automatico feito"
        ),
        Err(e) => {
            tracing::error!(codigo = e.codigo(), causa = %e, "backup automatico falhou");
        }
    }
}

/// A foto do funil: ao subir e a cada 10 minutos, refaz a foto do dia que corre (a ultima do dia fica). O dia em que o
/// programa nao sobe fica sem foto, e o painel diz isso.
fn rotina_do_painel(banco: Banco) {
    tokio::spawn(async move {
        // o primeiro tique e' na hora: a foto de hoje existe assim que o servidor sobe
        let mut relogio = tokio::time::interval(std::time::Duration::from_secs(600));
        relogio.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            relogio.tick().await;
            crm360_core::panico::volta("foto do funil", async {
                if let Err(e) =
                    crm360_core::painel::fotografar(&banco, crm360_core::tempo::agora()).await
                {
                    tracing::error!(codigo = e.codigo(), "foto do funil falhou");
                }
            })
            .await;
        }
    });
}

/// O que venceu sai do banco: ao subir e a cada 10 minutos. Uma limpeza que falha nao impede as outras.
fn rotina_de_limpeza(banco: Banco) {
    tokio::spawn(async move {
        let mut relogio = tokio::time::interval(std::time::Duration::from_secs(600));
        relogio.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            relogio.tick().await;
            crm360_core::panico::volta("limpeza", limpar_vencidos(&banco)).await;
        }
    });
}

async fn limpar_vencidos(banco: &Banco) {
    let agora = crm360_core::tempo::agora();
    let falhou = |o_que: &str, e: crm360_core::erro::Erro| {
        tracing::error!(codigo = e.codigo(), causa = %e, "limpeza: {o_que} falhou");
    };
    if let Err(e) = crm360_core::sessao::limpar_vencidas(banco, agora).await {
        falhou("sessoes vencidas", e);
    }
    if let Err(e) = crm360_core::consulta::limpar_vencidas(banco, agora).await {
        falhou("consultas de CNPJ e CEP vencidas", e);
    }
    match crm360_core::titular::expurgar_envios(banco, agora).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(envios = n, "envios descartados perderam os dados pessoais"),
        Err(e) => falhou("envios descartados", e),
    }
}

async fn servir(o: Opcoes) -> Result<(), String> {
    let caminho = o.banco.clone().unwrap_or_else(banco_padrao);
    if let Some(pasta) = caminho.parent() {
        std::fs::create_dir_all(pasta)
            .map_err(|e| format!("nao consegui criar a pasta do banco: {e}"))?;
    }
    // segurada ate' o servidor sair: sem ela, uma restauracao trocaria o banco por baixo do servidor
    let _trava = match Trava::tomar(&caminho) {
        Ok(t) => t,
        // dois cliques com o programa ja' aberto: o leigo quer a tela, nao um erro
        Err(ErroBackup::EmUso) if o.duplo_clique && ja_no_ar(o.endereco) => {
            eprintln!(
                "O gaiacrm360 ja' esta aberto: abri a tela de novo. Esta janela pode ser fechada."
            );
            abrir_navegador(&endereco_para_abrir(o.endereco));
            return Ok(());
        }
        Err(ErroBackup::EmUso) => {
            return Err(mensagens::texto("backup.ja_aberto", Idioma::PtBr).to_string())
        }
        Err(e) => return Err(texto_do_backup(&e)),
    };
    let banco = abrir(
        Some(caminho.clone()),
        o.segredo,
        o.backup_pasta.clone(),
        true,
    )
    .await?
    .com_teto_de_anexos(i64::from(o.anexos_gb) * 1024 * 1024 * 1024);
    let agenda = Arc::new(Agenda::nova(
        pasta_de_backup(o.backup_pasta, &caminho),
        o.backup_espelho,
    ));
    rotina_de_backup(banco.clone(), agenda.clone(), o.backup_horas);
    rotina_do_painel(banco.clone());
    rotina_de_limpeza(banco.clone());
    let envio = Arc::new(crm360_saida::Saida::nova(o.saida_local)?);
    if o.saida_local {
        tracing::warn!(
            "--saida-local: os avisos aceitam este computador como destino (so' para teste)"
        );
    }
    let mut consulta = crm360_saida::consulta::Consulta::nova(o.saida_local)?;
    match (&o.consulta_base, o.saida_local) {
        (Some(base), true) => {
            tracing::warn!(
                base = base.as_str(),
                "--consulta-base: a consulta de CNPJ e CEP vai para o teste"
            );
            consulta = consulta.com_base_de_teste(base);
        }
        (Some(_), false) => return Err("--consulta-base so' vale junto de --saida-local".into()),
        (None, _) => {}
    }
    let mut email = crm360_saida::email::Email::nova(o.saida_local);
    match (&o.email_raiz, o.saida_local) {
        (Some(arquivo), true) => {
            let der = std::fs::read(arquivo).map_err(|e| format!("--email-raiz: {e}"))?;
            tracing::warn!("--email-raiz: o e-mail confia so' na autoridade de teste");
            email = email.com_raiz_de_teste(&der);
        }
        (Some(_), false) => return Err("--email-raiz so' vale junto de --saida-local".into()),
        (None, _) => {}
    }
    let email = Arc::new(email);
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
            cabecalho_do_proxy: o.cabecalho_do_proxy,
            ..Config::default()
        },
    )
    .com_face(FACE)
    .com_backup(agenda, o.backup_horas)
    .com_saida(envio.clone())
    .com_consulta(Arc::new(consulta))
    .com_email(email.clone());
    let (estado, da_rede) = uso_pela_rede(&banco, estado).await?;
    let app = roteador(estado);
    let ouvinte = tokio::net::TcpListener::bind(o.endereco)
        .await
        .map_err(|e| format!("nao consegui abrir {}: {e}", o.endereco))?;
    // as filas por ultimo: a partida que desiste antes daqui (porta ocupada) nao larga um envio no meio
    let fila_de_avisos = crm360_saida::iniciar(banco.clone(), envio);
    let fila_de_emails = crm360_saida::avisos::iniciar(banco.clone(), email);
    if FACE.is_empty() {
        tracing::warn!("este executavel nao traz a interface: so' a API responde");
    }
    tracing::info!(endereco = %o.endereco, arquivos_da_interface = FACE.len(), "gaiacrm360 no ar");
    let url = endereco_para_abrir(o.endereco);
    eprintln!(
        "gaiacrm360 no ar: abra {url} no navegador. Para parar, feche esta janela (ou Ctrl+C)."
    );
    if o.duplo_clique && !FACE.is_empty() {
        abrir_navegador(&url);
    }
    let filas = async {
        pedido_de_parar().await;
        tokio::join!(
            fila_de_avisos.parar(PRAZO_DO_ENVIO),
            fila_de_emails.parar(PRAZO_DO_ENVIO)
        );
    };
    let atender = async {
        atendimento::atender(ouvinte, app, Limites::default(), pedido_de_parar()).await;
        // o ouvinte da rede ouve o mesmo sinal, e espera os pedidos dele em andamento
        if let Some(t) = da_rede {
            if let Err(e) = t.await {
                tracing::error!(erro = %e, "uso pela rede nao parou direito");
            }
        }
    };
    let com_pressa = tokio::select! {
        ((), ()) = async { tokio::join!(atender, filas) } => false,
        () = prazo_da_janela() => true,
    };
    // o SQLCipher pede as conexoes fechadas antes de o processo sair
    if com_pressa {
        tracing::warn!("a janela fechou com pedido ou envio em andamento: ele nao termina");
        fechar_ate(&banco, PRAZO_DA_JANELA).await;
    } else {
        banco.fechar().await;
    }
    tracing::info!("gaiacrm360 parou");
    Ok(())
}

/// Quanto as filas tem para terminar o envio que esta' no ar: o de e-mail, o mais longo, leva ate' 15 s, e sobra para gravar.
const PRAZO_DO_ENVIO: std::time::Duration = std::time::Duration::from_secs(20);

/// Fechada a janela, o Windows da' uns 5 segundos ao processo: este tanto para os pedidos em andamento, e outro tanto para o
/// banco.
const PRAZO_DA_JANELA: std::time::Duration = std::time::Duration::from_secs(2);

/// Termina quando os pedidos em andamento ja' nao podem mais esperar. So' o Windows tem essa pressa.
async fn prazo_da_janela() {
    if cfg!(windows) {
        janela_fechada().await;
        tokio::time::sleep(PRAZO_DA_JANELA).await;
    } else {
        std::future::pending::<()>().await;
    }
}

/// Fecha o banco, ou desiste em `prazo`: um pedido que ainda segura uma conexao nao pode levar o processo a morrer no meio.
/// O que ele nao confirmou o SQLite desfaz na proxima abertura. Devolve se fechou.
async fn fechar_ate(banco: &Banco, prazo: std::time::Duration) -> bool {
    let fechou = tokio::time::timeout(prazo, banco.fechar()).await.is_ok();
    if !fechou {
        tracing::warn!("o banco nao fechou a tempo: a proxima abertura desfaz o que ficou no meio");
    }
    fechou
}

/// Termina no Ctrl+C e, no Windows, quando a janela fecha ou o computador desliga (o sistema da' uns 5 segundos, e o processo
/// so' cai antes se eles acabarem). Serve a varios ouvintes: cada um ouve o seu.
async fn pedido_de_parar() {
    tokio::select! {
        () = ouvir("Ctrl+C", tokio::signal::ctrl_c()) => {}
        () = janela_fechada() => {}
    }
}

/// Espera o sinal. Sem conseguir ouvi-lo, espera para sempre: o servidor nao pode cair por isso.
async fn ouvir(nome: &str, sinal: impl std::future::Future<Output = std::io::Result<()>>) {
    if let Err(e) = sinal.await {
        tracing::warn!(erro = %e, "{nome} nao sera' ouvido");
        std::future::pending::<()>().await;
    }
}

#[cfg(windows)]
async fn janela_fechada() {
    use tokio::signal::windows::{ctrl_close, ctrl_shutdown};
    tokio::select! {
        () = ouvir("o fechar da janela", async {
            ctrl_close()?.recv().await;
            Ok(())
        }) => {}
        () = ouvir("o desligar do computador", async {
            ctrl_shutdown()?.recv().await;
            Ok(())
        }) => {}
    }
}

#[cfg(unix)]
async fn janela_fechada() {
    use tokio::signal::unix::{signal, SignalKind};
    ouvir("o pedido de terminar", async {
        signal(SignalKind::terminate())?.recv().await;
        Ok(())
    })
    .await;
}

/// O uso pela rede, quando o administrador ligou: o certificado para o IP de agora, o ouvinte HTTPS e o roteador dele
/// (com o cookie `Secure`) numa tarefa a parte. Porta ocupada ou certificado que nao sai nao derrubam o programa: ele
/// segue no proprio computador e a tela de rede diz que nao esta em uso.
async fn uso_pela_rede(
    banco: &Banco,
    estado: Estado,
) -> Result<(Estado, Option<tokio::task::JoinHandle<()>>), String> {
    let cfg = match crm360_core::rede::config(banco).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(codigo = e.codigo(), "uso pela rede: configuracao nao saiu");
            eprintln!(
                "Uso pela rede: {} O programa segue so' neste computador.",
                mensagens::texto(e.codigo(), Idioma::PtBr)
            );
            return Ok((estado, None));
        }
    };
    if !cfg.ligado {
        return Ok((estado, None));
    }
    let ip = rede::ip_da_rede();
    let certificados = match crm360_core::rede::certificados(banco, ip, crm360_core::tempo::agora())
        .await
    {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(codigo = e.codigo(), causa = %e, "uso pela rede: certificado nao saiu");
            eprintln!(
                "Uso pela rede: {} O programa segue so' neste computador.",
                mensagens::texto(e.codigo(), Idioma::PtBr)
            );
            return Ok((estado, None));
        }
    };
    let endereco = SocketAddr::from(([0, 0, 0, 0], cfg.porta));
    let ouvinte = match rede::ouvinte(endereco, &certificados).await {
        Ok(o) => o,
        Err(e) => {
            tracing::error!(erro = e.as_str(), "uso pela rede: a porta nao abriu");
            eprintln!("Uso pela rede: {e}. O programa segue so' neste computador.");
            return Ok((estado, None));
        }
    };
    let enderecos = rede::enderecos(ip, cfg.porta);
    let estado = estado.com_rede(crm360_api::RedeEmUso {
        porta: cfg.porta,
        enderecos: enderecos.clone(),
    });
    let app = roteador(estado.clone().com_cookie_seguro(true));
    let tarefa = tokio::spawn(async move {
        atendimento::atender(ouvinte, app, Limites::default(), pedido_de_parar()).await;
    });
    if enderecos.is_empty() {
        eprintln!(
            "Uso pela rede ligado na porta {}, mas este computador esta sem rede.",
            cfg.porta
        );
    } else {
        eprintln!(
            "Uso pela rede: a equipe abre {} (instale antes a autoridade desta instalacao em cada computador).",
            enderecos.join(" ou ")
        );
    }
    Ok((estado, Some(tarefa)))
}

async fn redefinir(o: Opcoes) -> Result<(), String> {
    let login = o.login.ok_or("falta o login")?;
    let banco = abrir(o.banco, o.segredo, o.backup_pasta, false).await?;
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

/// Um backup pela console (funciona com o servidor no ar: a copia e' uma leitura consistente).
async fn comando_backup(o: Opcoes) -> Result<(), String> {
    let caminho = o.banco.clone().unwrap_or_else(banco_padrao);
    let pasta = pasta_de_backup(o.backup_pasta, &caminho);
    let banco = abrir(Some(caminho), o.segredo, Some(pasta.clone()), false).await?;
    let r = backup::fazer(
        &banco,
        &pasta,
        crm360_core::tempo::agora(),
        &Autor::sistema(),
    )
    .await;
    banco.fechar().await;
    let c = r.map_err(|e| texto_do_backup(&e))?;
    eprintln!(
        "Backup {} conferido: {} tabelas, {} linhas, {} bytes, com o cofre ao lado.",
        c.nome, c.tabelas, c.linhas, c.bytes
    );
    if !c.registrada {
        eprintln!("{}", mensagens::texto("backup.sem_registro", Idioma::PtBr));
    }
    if !c.com_listas {
        eprintln!("{}", mensagens::texto("backup.sem_ao_lado", Idioma::PtBr));
    }
    Ok(())
}

/// Restaura com o servidor parado.
async fn comando_restaurar(o: Opcoes) -> Result<(), String> {
    let de = o.de.ok_or("falta --de ARQUIVO (o backup)")?;
    let caminho = o.banco.unwrap_or_else(banco_padrao);
    let seg = caminho_do_segredo(o.segredo, &caminho);
    let s = Segredo::de_arquivo(&seg).map_err(|e| texto_do_erro(&e))?;
    let r = backup::restaurar(&de, &caminho, &s, crm360_core::tempo::agora())
        .await
        .map_err(|e| texto_do_backup(&e))?;
    eprintln!(
        "Banco restaurado de {}. O banco de antes (com o cofre) ficou em {}.",
        de.file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().to_string()),
        r.guardado_em.display()
    );
    eprintln!("Confira o sistema; quando estiver tudo certo, a pasta guardada pode ser apagada.");
    Ok(())
}

/// O registro vai para a janela e, no servidor, tambem para `registro/gaiacrm360.log`, ao lado do banco.
fn iniciar_registro(o: &Opcoes) {
    use tracing_subscriber::fmt::writer::MakeWriterExt as _;
    let nivel = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    // sem cor: os codigos dela sujariam o arquivo
    let base = tracing_subscriber::fmt()
        .with_env_filter(nivel)
        .with_ansi(false);
    if o.comando != "servir" {
        base.with_writer(std::io::stderr).init();
        return;
    }
    let arquivo = registro::caminho(&o.banco.clone().unwrap_or_else(banco_padrao));
    match registro::Registro::abrir(arquivo) {
        Ok(r) => base
            .with_writer(std::io::stderr.and(std::sync::Mutex::new(r)))
            .init(),
        Err(e) => {
            base.with_writer(std::io::stderr).init();
            tracing::warn!(erro = %e, "o registro em arquivo nao abriu: ele fica so' nesta janela");
        }
    }
    // o panico tambem fica no arquivo; a janela mostra a mesma linha
    std::panic::set_hook(Box::new(|p| tracing::error!("{p}")));
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let o = match ler_opcoes(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}\n\n{AJUDA}");
            return ExitCode::from(2);
        }
    };
    iniciar_registro(&o);
    let servindo = o.comando == "servir";
    let r = match o.comando.as_str() {
        "servir" => servir(o).await,
        "redefinir-senha" => redefinir(o).await,
        "cofre" => comando_cofre(o),
        "cifrar-banco" => cifrar(o).await,
        "backup" => comando_backup(o).await,
        "restaurar" => comando_restaurar(o).await,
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
            if servindo {
                // fechada a janela, o arquivo ainda diz por que o servidor nao subiu
                tracing::error!("{e}");
            }
            eprintln!("erro: {e}");
            if args.is_empty() {
                // a janela do duplo clique fecha ao sair: o erro fica na tela ate' a pessoa ler
                eprintln!(
                    "
Tecle Enter para fechar."
                );
                let _ = std::io::stdin().read_line(&mut String::new());
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn de_gzip(b: &[u8]) -> Vec<u8> {
        use std::io::Read as _;
        let mut s = Vec::new();
        flate2::read::GzDecoder::new(b).read_to_end(&mut s).unwrap();
        s
    }

    fn de_brotli(b: &[u8]) -> Vec<u8> {
        use std::io::Read as _;
        let mut s = Vec::new();
        brotli::Decompressor::new(b, 4096)
            .read_to_end(&mut s)
            .unwrap();
        s
    }

    /// A energia caiu no meio da restauracao: o banco esta na pasta guardada e nao no lugar. Abrir nao pode criar um
    /// banco vazio por cima disso, com ou sem o cofre no lugar.
    #[tokio::test]
    async fn restauracao_interrompida_nao_vira_banco_vazio() {
        for (resto, com_cofre) in [
            ("antes_da_restauracao_20261127-150000Z", true),
            ("antes_da_restauracao_20261127-150000Z", false),
            ("crm.db.restaurando", true),
        ] {
            let pasta = std::env::temp_dir().join(format!("crm360-meio-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&pasta);
            std::fs::create_dir_all(pasta.join(resto)).unwrap();
            let (db, seg) = (pasta.join("crm.db"), pasta.join("crm.segredo"));
            let s = Segredo::novo_em_arquivo(&seg).unwrap();
            if com_cofre {
                cofre::criar(&db, &s).unwrap();
            }
            let Err(e) = abrir(Some(db.clone()), Some(seg.clone()), None, true).await else {
                panic!("abriu um banco vazio");
            };
            assert!(e.contains(resto), "{e}");
            assert!(!db.exists());
            std::fs::remove_dir_all(pasta.join(resto)).unwrap();
            // tirado o resto, o cofre sozinho ainda diz que houve um banco ali; sem ele, a primeira partida segue
            if com_cofre {
                let Err(e) = abrir(Some(db.clone()), Some(seg.clone()), None, true).await else {
                    panic!("abriu um banco vazio ao lado do cofre");
                };
                assert!(e.contains("sumiu"), "{e}");
                assert!(!db.exists());
                std::fs::remove_file(cofre::caminho_do_cofre(&db)).unwrap();
            }
            let b = abrir(Some(db), Some(seg), None, true).await.unwrap();
            b.fechar().await;
            std::fs::remove_dir_all(&pasta).unwrap();
        }
    }

    /// A janela fechou com um pedido segurando o banco: fechar desiste no prazo, e o gravado antes esta' la'.
    #[tokio::test]
    async fn fechar_o_banco_desiste_no_prazo() {
        let pasta = std::env::temp_dir().join(format!("crm360-pressa-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let (db, seg) = (pasta.join("crm.db"), pasta.join("crm.segredo"));
        let b = abrir(Some(db.clone()), Some(seg.clone()), None, true)
            .await
            .unwrap();
        b.criar_usuario_para_teste("ana", true).await.unwrap();
        let preso = b.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
        let t0 = std::time::Instant::now();
        let prazo = std::time::Duration::from_millis(300);
        assert!(!fechar_ate(&b, prazo).await);
        assert!(t0.elapsed() < std::time::Duration::from_secs(2));
        drop(preso);
        assert!(fechar_ate(&b, std::time::Duration::from_secs(10)).await);
        let b = abrir(Some(db), Some(seg), None, true).await.unwrap();
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM usuario WHERE login = 'ana'")
            .fetch_one(b.pool())
            .await
            .unwrap();
        assert_eq!(n, 1);
        b.fechar().await;
        std::fs::remove_dir_all(&pasta).unwrap();
    }

    /// A energia caiu entre o banco restaurado entrar e o cofre dele entrar.
    #[tokio::test]
    async fn restauracao_sem_o_cofre_no_lugar_e_reconhecida() {
        let pasta = std::env::temp_dir().join(format!("crm360-sem-cofre-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        let (db, seg) = (pasta.join("crm.db"), pasta.join("crm.segredo"));
        std::fs::write(&db, b"restaurado").unwrap();
        std::fs::write(pasta.join("crm.db.restaurando.cofre"), b"{}").unwrap();
        let Err(e) = abrir(Some(db), Some(seg), None, true).await else {
            panic!("abriu sem o cofre");
        };
        assert!(e.contains("crm.db.restaurando.cofre"), "{e}");
        std::fs::remove_dir_all(&pasta).unwrap();
    }

    #[test]
    fn a_compressao_volta_ao_original_e_repete_os_mesmos_bytes() {
        let texto: Vec<u8> = (0..20_000u32)
            .flat_map(|i| format!("linha {} da interface;", i % 97).into_bytes())
            .collect();
        let gz = compactar::gzip(&texto).unwrap();
        let br = compactar::brotli(&texto).unwrap();
        assert_eq!(de_gzip(&gz), texto);
        assert_eq!(de_brotli(&br), texto);
        assert!(compactar::vale(texto.len(), gz.len()), "gzip {}", gz.len());
        assert!(compactar::vale(texto.len(), br.len()), "br {}", br.len());
        // build reproduzivel: o cabecalho do gzip nao leva data
        assert_eq!(compactar::gzip(&texto).unwrap(), gz);
        assert_eq!(compactar::brotli(&texto).unwrap(), br);
        assert_eq!(&gz[4..8], &[0, 0, 0, 0], "mtime do gzip");
        // vazio tambem volta
        assert_eq!(de_gzip(&compactar::gzip(b"").unwrap()), b"");
        assert_eq!(de_brotli(&compactar::brotli(b"").unwrap()), b"");
    }

    #[test]
    fn so_vale_a_variante_menor_que_o_original() {
        assert!(!compactar::vale(10, 10));
        assert!(!compactar::vale(10, 11));
        assert!(compactar::vale(10, 9));
        // um byte comprimido fica maior: nao vale
        let um = compactar::gzip(b"a").unwrap();
        assert!(!compactar::vale(1, um.len()));
    }

    #[test]
    fn a_marca_muda_com_um_byte_e_cabe_num_etag() {
        let a = compactar::marca(b"conteudo");
        assert_eq!(a, compactar::marca(b"conteudo"));
        assert_ne!(a, compactar::marca(b"conteudO"));
        assert_eq!(a.len(), 32);
        assert!(a
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        // SHA-256 de "abc", 16 primeiros bytes
        assert_eq!(compactar::marca(b"abc"), "ba7816bf8f01cfea414140de5dae2223");
    }

    /// A interface que este executavel embutiu (quando o build achou uma): cada variante volta ao original e a marca
    /// e' a do conteudo.
    #[test]
    fn a_interface_embutida_tem_variantes_que_voltam_ao_original() {
        for a in FACE {
            assert_eq!(a.etag, compactar::marca(a.bytes), "{}", a.caminho);
            if let Some(gz) = a.gzip {
                assert!(gz.len() < a.bytes.len(), "{}", a.caminho);
                assert_eq!(de_gzip(gz), a.bytes, "{}", a.caminho);
            }
            if let Some(br) = a.br {
                assert!(br.len() < a.bytes.len(), "{}", a.caminho);
                assert_eq!(de_brotli(br), a.bytes, "{}", a.caminho);
            }
            if a.caminho.ends_with(".wasm") {
                assert!(a.gzip.is_some() && a.br.is_some(), "{}", a.caminho);
            }
        }
    }

    #[test]
    fn sem_argumento_e_o_duplo_clique_que_sobe_o_servidor() {
        let o = ler_opcoes(&[]).unwrap();
        assert_eq!(o.comando, "servir");
        assert!(o.duplo_clique);
        let com =
            |nome: &str| ler_opcoes(&["servir", "--cabecalho-do-proxy", nome].map(String::from));
        assert_eq!(
            com("X-Real-IP").unwrap().cabecalho_do_proxy.unwrap(),
            "x-real-ip"
        );
        assert!(com("com espaco").is_err());
        // o `Forwarded` tem outro formato (`for=...`): aceito aqui, ele deixaria todos sem endereco
        assert!(com("Forwarded").is_err());
        let o = ler_opcoes(&["servir".to_string()]).unwrap();
        assert!(
            !o.duplo_clique,
            "servir pela linha de comando nao abre o navegador"
        );
    }

    #[test]
    fn a_janela_abre_pelo_primeiro_navegador_que_tem_o_modo_aplicativo() {
        use std::path::Path;
        let pastas = |nome: &str| match nome {
            "ProgramFiles(x86)" => Some("X86".into()),
            "ProgramFiles" => Some("PF".into()),
            "LOCALAPPDATA" => Some("LOCAL".into()),
            _ => None,
        };
        let caminho = |r: &str, partes: &[&str]| {
            partes
                .iter()
                .fold(Path::new(r).to_path_buf(), |c, p| c.join(p))
        };
        let edge = |r: &str| caminho(r, &["Microsoft", "Edge", "Application", "msedge.exe"]);
        let chrome = |r: &str| caminho(r, &["Google", "Chrome", "Application", "chrome.exe"]);
        let brave = |r: &str| {
            caminho(
                r,
                &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"],
            )
        };
        let com = |lista: Vec<PathBuf>| move |p: &Path| lista.iter().any(|x| x == p);
        // o Edge primeiro, em qualquer pasta; entre as pastas, 32 bits, 64 bits e a do usuario
        assert_eq!(
            navegador_de_janela(pastas, com(vec![chrome("PF"), edge("LOCAL")])),
            Some(edge("LOCAL"))
        );
        assert_eq!(
            navegador_de_janela(pastas, com(vec![edge("PF"), edge("X86")])),
            Some(edge("X86"))
        );
        // sem Edge: Chrome, depois Brave
        assert_eq!(
            navegador_de_janela(pastas, com(vec![brave("PF"), chrome("LOCAL")])),
            Some(chrome("LOCAL"))
        );
        assert_eq!(
            navegador_de_janela(pastas, com(vec![brave("PF")])),
            Some(brave("PF"))
        );
        // nenhum deles (o Firefox nao tem janela de aplicativo): o navegador padrao
        assert_eq!(navegador_de_janela(pastas, |_| false), None);
        // variavel ausente ou vazia nao vira caminho relativo
        assert_eq!(navegador_de_janela(|_: &str| None, |_| true), None);
        assert_eq!(
            navegador_de_janela(|_: &str| Some("".into()), |_| true),
            None
        );
    }

    #[test]
    fn o_segundo_clique_so_reconhece_a_saude_deste_programa() {
        let corpo = "{\"ok\":true,\"versao\":\"0.1.0\"}";
        let ok = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\r\n{corpo}");
        assert!(e_a_saude_no_ar(&ok));
        assert!(!e_a_saude_no_ar(
            &ok.replace(" 200 OK", " 503 Service Unavailable")
        ));
        assert!(!e_a_saude_no_ar(&ok.replace("\"ok\":true", "\"ok\":false")));
        // outro programa na porta, que devolve 200 sem a saude
        assert!(!e_a_saude_no_ar("HTTP/1.1 200 OK\r\n\r\n<html>ok</html>"));
        assert!(!e_a_saude_no_ar(""));
        assert!(!e_a_saude_no_ar(corpo));
    }

    #[test]
    fn com_a_saude_respondendo_esta_no_ar() {
        use std::io::{Read as _, Write as _};
        let ouvinte = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endereco = ouvinte.local_addr().unwrap();
        let servidor = std::thread::spawn(move || {
            let (mut c, _) = ouvinte.accept().unwrap();
            let mut pedido = [0u8; 512];
            let n = c.read(&mut pedido).unwrap();
            let pedido = String::from_utf8_lossy(&pedido[..n]).to_string();
            c.write_all(
                b"HTTP/1.1 200 OK\r\ncontent-length: 29\r\n\r\n{\"ok\":true,\"versao\":\"0.1.0\"}",
            )
            .unwrap();
            pedido
        });
        assert!(ja_no_ar(endereco));
        assert!(servidor
            .join()
            .unwrap()
            .starts_with("GET /api/v1/saude HTTP/1.1"));
    }

    #[test]
    fn sem_ninguem_na_porta_nao_esta_no_ar() {
        let livre = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endereco = livre.local_addr().unwrap();
        drop(livre);
        assert!(!ja_no_ar(endereco));
    }

    #[test]
    fn a_janela_de_aplicativo_leva_so_o_endereco() {
        assert_eq!(
            argumentos_da_janela("http://127.0.0.1:8360/"),
            ["--app=http://127.0.0.1:8360/".to_string()]
        );
    }

    #[test]
    fn o_navegador_abre_pelo_proprio_computador() {
        let todas: SocketAddr = "0.0.0.0:8360".parse().unwrap();
        assert_eq!(endereco_para_abrir(todas), "http://127.0.0.1:8360/");
        let local: SocketAddr = "127.0.0.1:9000".parse().unwrap();
        assert_eq!(endereco_para_abrir(local), "http://127.0.0.1:9000/");
        let lan: SocketAddr = "192.168.0.10:8360".parse().unwrap();
        assert_eq!(endereco_para_abrir(lan), "http://192.168.0.10:8360/");
    }
}
