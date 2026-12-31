// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O registro do servidor em arquivo, alem da janela: fechada a janela, o codigo do erro que a tela mostrou ainda se acha.
//! Um arquivo de cada vez, com teto; os anteriores levam numero (`.1` = o mais novo deles) e os mais velhos saem.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Bytes de cada arquivo.
const TETO: u64 = 5 * 1024 * 1024;
/// Quantos anteriores ficam.
const ANTERIORES: u32 = 4;

/// A pasta do registro de um banco: `registro`, ao lado dele.
pub(crate) fn pasta(banco: &Path) -> PathBuf {
    banco.parent().unwrap_or(Path::new("")).join("registro")
}

/// O arquivo do registro, que troca sozinho ao encher.
pub(crate) struct Registro {
    arquivo: File,
    caminho: PathBuf,
    bytes: u64,
    teto: u64,
}

impl Registro {
    /// Abre (ou continua) o registro na pasta.
    pub(crate) fn abrir(pasta: &Path) -> io::Result<Self> {
        Self::com_teto(pasta, TETO)
    }

    fn com_teto(pasta: &Path, teto: u64) -> io::Result<Self> {
        std::fs::create_dir_all(pasta)?;
        let caminho = pasta.join("gaiacrm360.log");
        let arquivo = continuar(&caminho)?;
        let bytes = arquivo.metadata()?.len();
        Ok(Self {
            arquivo,
            caminho,
            bytes,
            teto,
        })
    }

    fn anterior(&self, n: u32) -> PathBuf {
        self.caminho.with_extension(format!("log.{n}"))
    }

    fn trocar(&mut self) -> io::Result<()> {
        for n in (1..ANTERIORES).rev() {
            let de = self.anterior(n);
            if de.exists() {
                std::fs::rename(de, self.anterior(n + 1))?;
            }
        }
        std::fs::rename(&self.caminho, self.anterior(1))?;
        self.arquivo = continuar(&self.caminho)?;
        self.bytes = 0;
        Ok(())
    }
}

fn continuar(caminho: &Path) -> io::Result<File> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(caminho)
}

impl Write for Registro {
    fn write(&mut self, linha: &[u8]) -> io::Result<usize> {
        // sem conseguir trocar (outro programa com o arquivo aberto), segue no mesmo: passar do teto e' melhor que perder
        if self.bytes >= self.teto && self.trocar().is_err() {
            self.bytes = 0;
        }
        let n = self.arquivo.write(linha)?;
        self.bytes += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.arquivo.flush()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_registro_continua_o_anterior_troca_ao_encher_e_guarda_so_os_ultimos() {
        let p = std::env::temp_dir().join(format!("crm360-registro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        Registro::com_teto(&p, 10)
            .unwrap()
            .write_all(b"antes\n")
            .unwrap();
        let mut r = Registro::com_teto(&p, 10).unwrap();
        for n in 0..8 {
            r.write_all(format!("linha {n:04}\n").as_bytes()).unwrap();
        }
        drop(r);
        let ler = |nome: &str| std::fs::read_to_string(p.join(nome)).unwrap();
        assert_eq!(ler("gaiacrm360.log"), "linha 0007\n");
        assert_eq!(ler("gaiacrm360.log.1"), "linha 0006\n");
        assert_eq!(std::fs::read_dir(&p).unwrap().count(), 5);
        std::fs::remove_dir_all(&p).unwrap();
    }
}
