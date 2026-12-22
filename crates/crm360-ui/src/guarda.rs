// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que o aplicativo do celular guarda entre uma abertura e outra, no armazenamento privado dele (outro aplicativo
//! nao le): o servidor pareado (endereco + autoridade da instalacao) e o cookie da sessao. "Sair" no servidor apaga o
//! cookie; "Trocar de servidor" apaga os dois.
//!
//! Gravar e' atomico (arquivo temporario + troca de nome): o aplicativo morto no meio deixa o arquivo velho inteiro,
//! nunca metade. Arquivo que nao se le (apagado, estragado) vale como "nada guardado".

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};

const SERVIDOR: &str = "servidor.json";
const SESSAO: &str = "sessao";

/// O servidor com quem o aplicativo conversa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Servidor {
    /// O endereco (`https://192.168.0.10:8361`).
    pub(crate) base: String,
    /// A autoridade da instalacao (DER); `None` so' no proprio aparelho, sem cifra.
    pub(crate) autoridade: Option<Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
struct NoArquivo {
    base: String,
    #[serde(default)]
    autoridade: String,
}

/// A pasta privada do aplicativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Guarda {
    pasta: PathBuf,
}

impl Guarda {
    /// A guarda numa pasta (o teste usa uma temporaria). A pasta e' criada se faltar.
    pub(crate) fn em(pasta: impl Into<PathBuf>) -> Self {
        Self {
            pasta: pasta.into(),
        }
    }

    /// A pasta privada deste aplicativo no Android (`/data/user/<n>/<pacote>/files`). Fora do Android, nada: o
    /// aplicativo abre sem lembrar.
    pub(crate) fn do_aparelho() -> Option<Self> {
        if !cfg!(target_os = "android") {
            return None;
        }
        let cmdline = fs::read("/proc/self/cmdline").ok()?;
        let status = fs::read_to_string("/proc/self/status").ok()?;
        let pasta = pasta_do_app(&cmdline, &status)?;
        fs::create_dir_all(&pasta).ok()?;
        Some(Self::em(pasta))
    }

    /// O servidor pareado, se houver.
    pub(crate) fn servidor(&self) -> Option<Servidor> {
        let texto = fs::read_to_string(self.pasta.join(SERVIDOR)).ok()?;
        let a: NoArquivo = serde_json::from_str(&texto).ok()?;
        let autoridade = if a.autoridade.is_empty() {
            None
        } else {
            Some(STANDARD.decode(a.autoridade).ok()?)
        };
        Some(Servidor {
            base: a.base,
            autoridade,
        })
    }

    /// Lembra o servidor pareado.
    pub(crate) fn gravar_servidor(&self, s: &Servidor) -> io::Result<()> {
        let a = NoArquivo {
            base: s.base.clone(),
            autoridade: s
                .autoridade
                .as_deref()
                .map(|d| STANDARD.encode(d))
                .unwrap_or_default(),
        };
        let texto = serde_json::to_string(&a).map_err(io::Error::other)?;
        self.gravar(SERVIDOR, &texto)
    }

    /// O cookie da sessao guardado (`crm360=...`), se houver.
    pub(crate) fn sessao(&self) -> Option<String> {
        fs::read_to_string(self.pasta.join(SESSAO))
            .ok()
            .filter(|s| !s.trim().is_empty())
    }

    /// Guarda o cookie da sessao; `None` apaga (a sessao terminou ou a pessoa saiu).
    pub(crate) fn gravar_sessao(&self, cookie: Option<&str>) -> io::Result<()> {
        match cookie {
            Some(c) if !c.trim().is_empty() => self.gravar(SESSAO, c),
            _ => apagar(&self.pasta.join(SESSAO)),
        }
    }

    /// Esquece o servidor e a sessao ("Trocar de servidor").
    pub(crate) fn esquecer(&self) -> io::Result<()> {
        apagar(&self.pasta.join(SESSAO))?;
        apagar(&self.pasta.join(SERVIDOR))
    }

    /// Uma preferencia de quem usa (tema, colunas, barra recolhida), se guardada. Chave fora de `[a-z0-9_]` nao
    /// existe (o nome vira arquivo na pasta).
    pub(crate) fn preferencia(&self, chave: &str) -> Option<String> {
        fs::read_to_string(self.pasta.join(nome_da_preferencia(chave)?)).ok()
    }

    /// Guarda uma preferencia; chave fora de `[a-z0-9_]` e' recusada.
    pub(crate) fn gravar_preferencia(&self, chave: &str, valor: &str) -> io::Result<()> {
        let nome = nome_da_preferencia(chave)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "chave"))?;
        self.gravar(&nome, valor)
    }

    fn gravar(&self, nome: &str, texto: &str) -> io::Result<()> {
        fs::create_dir_all(&self.pasta)?;
        let temporario = self.pasta.join(format!("{nome}.novo"));
        // ate' o disco antes da troca: sem isto, a queda de energia deixa o nome certo com o conteudo vazio
        let mut f = fs::File::create(&temporario)?;
        f.write_all(texto.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temporario, self.pasta.join(nome))
    }
}

fn nome_da_preferencia(chave: &str) -> Option<String> {
    let valida = !chave.is_empty()
        && chave.len() <= 64
        && chave
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    valida.then(|| format!("pref_{chave}"))
}

fn apagar(p: &Path) -> io::Result<()> {
    match fs::remove_file(p) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// A pasta privada a partir do processo: o pacote e' o comeco de `/proc/self/cmdline` (ate' o NUL ou o `:` de um
/// processo secundario) e o usuario do Android e' o `Uid` real dividido por 100000 (o perfil de trabalho e outros
/// usuarios do aparelho moram em `/data/user/<n>`).
pub(crate) fn pasta_do_app(cmdline: &[u8], status: &str) -> Option<PathBuf> {
    let nome = cmdline.split(|b| *b == 0).next()?;
    let nome = std::str::from_utf8(nome).ok()?;
    let pacote = nome.split(':').next()?;
    let valido = !pacote.is_empty()
        && pacote.contains('.')
        && pacote
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
    if !valido {
        return None;
    }
    let uid: u32 = status
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let usuario = uid / 100_000;
    Some(PathBuf::from(format!(
        "/data/user/{usuario}/{pacote}/files"
    )))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("crm360_guarda_{nome}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn lembra_o_servidor_com_a_autoridade_e_esquece() {
        let p = pasta("servidor");
        let g = Guarda::em(&p);
        assert_eq!(g.servidor(), None);
        let s = Servidor {
            base: "https://192.168.0.10:8361".into(),
            autoridade: Some(vec![0x30, 0x82, 0, 1, 255]),
        };
        g.gravar_servidor(&s).unwrap();
        assert_eq!(Guarda::em(&p).servidor(), Some(s));
        g.gravar_sessao(Some("crm360=abc")).unwrap();
        g.esquecer().unwrap();
        assert_eq!(g.servidor(), None);
        assert_eq!(g.sessao(), None);
        // esquecer de novo nao e' erro
        g.esquecer().unwrap();
        let _ = fs::remove_dir_all(&p);
    }

    #[test]
    fn lembra_a_preferencia_e_recusa_chave_que_sairia_da_pasta() {
        let p = pasta("preferencia");
        let g = Guarda::em(&p);
        assert_eq!(g.preferencia("crm360_tema"), None);
        g.gravar_preferencia("crm360_tema", "escuro").unwrap();
        g.gravar_preferencia("crm360_tema", "claro").unwrap();
        assert_eq!(
            Guarda::em(&p).preferencia("crm360_tema").as_deref(),
            Some("claro")
        );
        // trocar de servidor nao esquece a preferencia do aparelho
        g.esquecer().unwrap();
        assert_eq!(g.preferencia("crm360_tema").as_deref(), Some("claro"));
        for ruim in [
            "",
            "../servidor.json",
            "servidor.json",
            "Tema",
            "a/b",
            &"x".repeat(65),
        ] {
            assert!(g.gravar_preferencia(ruim, "1").is_err(), "{ruim}");
            assert_eq!(g.preferencia(ruim), None, "{ruim}");
        }
        // a preferencia nao pisa no servidor nem na sessao
        g.gravar_sessao(Some("crm360=abc")).unwrap();
        assert_eq!(g.preferencia("sessao"), None);
        g.gravar_preferencia("sessao", "x").unwrap();
        assert_eq!(g.sessao().as_deref(), Some("crm360=abc"));
        let _ = fs::remove_dir_all(&p);
    }

    #[test]
    fn sem_cifra_no_proprio_aparelho_lembra_sem_autoridade() {
        let p = pasta("local");
        let g = Guarda::em(&p);
        let s = Servidor {
            base: "http://127.0.0.1:8360".into(),
            autoridade: None,
        };
        g.gravar_servidor(&s).unwrap();
        assert_eq!(g.servidor(), Some(s));
        let _ = fs::remove_dir_all(&p);
    }

    #[test]
    fn arquivo_estragado_vale_como_nada_guardado() {
        let p = pasta("estragado");
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join(SERVIDOR), "{nao e json").unwrap();
        assert_eq!(Guarda::em(&p).servidor(), None);
        fs::write(
            p.join(SERVIDOR),
            r#"{"base":"https://x","autoridade":"%%%"}"#,
        )
        .unwrap();
        assert_eq!(Guarda::em(&p).servidor(), None);
        assert!(!p.join(format!("{SERVIDOR}.novo")).exists());
        let _ = fs::remove_dir_all(&p);
    }

    #[test]
    fn a_sessao_grava_e_none_apaga() {
        let p = pasta("sessao");
        let g = Guarda::em(&p);
        g.gravar_sessao(Some("crm360=abc123")).unwrap();
        assert_eq!(g.sessao().as_deref(), Some("crm360=abc123"));
        g.gravar_sessao(None).unwrap();
        assert_eq!(g.sessao(), None);
        g.gravar_sessao(Some("crm360=x")).unwrap();
        g.gravar_sessao(Some("  ")).unwrap();
        assert_eq!(g.sessao(), None);
        let _ = fs::remove_dir_all(&p);
    }

    #[test]
    fn a_pasta_sai_do_pacote_e_do_usuario_do_android() {
        let status = "Name:\tadmnwk.gaiacrm360\nUid:\t10123\t10123\t10123\t10123\nGid:\t10123\n";
        assert_eq!(
            pasta_do_app(b"io.github.admnwk.gaiacrm360\0", status),
            Some(PathBuf::from(
                "/data/user/0/io.github.admnwk.gaiacrm360/files"
            ))
        );
        let perfil = "Uid:\t1010123\t1010123\t1010123\t1010123\n";
        assert_eq!(
            pasta_do_app(b"io.github.admnwk.gaiacrm360:outro\0x\0", perfil),
            Some(PathBuf::from(
                "/data/user/10/io.github.admnwk.gaiacrm360/files"
            ))
        );
        for ruim in [
            &b""[..],
            b"\0",
            b"../../etc\0",
            b"semponto\0",
            b"io.x/../y\0",
        ] {
            assert_eq!(pasta_do_app(ruim, status), None, "{ruim:?}");
        }
        assert_eq!(pasta_do_app(b"io.github.a\0", "Gid:\t1\n"), None);
    }
}
