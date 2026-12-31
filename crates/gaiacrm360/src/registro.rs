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

/// O arquivo do registro de um banco: `registro/<nome do banco>.log`, ao lado dele. O nome do banco vai junto porque dois
/// bancos podem morar na mesma pasta, cada um com o seu servidor.
pub(crate) fn caminho(banco: &Path) -> PathBuf {
    let nome = banco.file_name().unwrap_or_default().to_string_lossy();
    banco
        .parent()
        .unwrap_or(Path::new(""))
        .join("registro")
        .join(format!("{nome}.log"))
}

/// O arquivo do registro, que troca sozinho ao encher.
pub(crate) struct Registro {
    arquivo: File,
    caminho: PathBuf,
    bytes: u64,
    teto: u64,
}

impl Registro {
    /// Abre (ou continua) o registro.
    pub(crate) fn abrir(caminho: PathBuf) -> io::Result<Self> {
        Self::com_teto(caminho, TETO)
    }

    fn com_teto(caminho: PathBuf, teto: u64) -> io::Result<Self> {
        if let Some(pasta) = caminho.parent() {
            std::fs::create_dir_all(pasta)?;
        }
        let arquivo = continuar(&caminho)?;
        let bytes = arquivo.metadata()?.len();
        Ok(Self {
            arquivo,
            caminho,
            bytes,
            teto,
        })
    }

    fn com_sufixo(&self, sufixo: &str) -> PathBuf {
        let mut nome = self.caminho.clone().into_os_string();
        nome.push(sufixo);
        nome.into()
    }

    fn anterior(&self, n: u32) -> PathBuf {
        self.com_sufixo(&format!(".{n}"))
    }

    /// Guarda o atual como anterior e comeca outro. Pode parar em qualquer passo e ser chamada de novo: nenhum anterior sai
    /// do lugar antes de o atual ter saido.
    fn trocar(&mut self) -> io::Result<()> {
        let saindo = self.com_sufixo(".saindo");
        if self.caminho.exists() && !saindo.exists() {
            std::fs::rename(&self.caminho, &saindo)?;
        }
        if saindo.exists() {
            if self.anterior(1).exists() {
                for n in (1..ANTERIORES).rev() {
                    let de = self.anterior(n);
                    if de.exists() {
                        std::fs::rename(de, self.anterior(n + 1))?;
                    }
                }
            }
            std::fs::rename(&saindo, self.anterior(1))?;
        }
        self.arquivo = continuar(&self.caminho)?;
        self.bytes = self.arquivo.metadata()?.len();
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
        if self.bytes >= self.teto {
            // sem conseguir trocar (outro programa com o arquivo aberto), segue no mesmo e tenta na linha seguinte: passar do
            // teto e' melhor que perder. CALADO-OK: nao ha' onde registrar a falha do proprio registro
            drop(self.trocar());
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

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("crm360-registro-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn o_registro_continua_o_anterior_troca_ao_encher_e_guarda_so_os_ultimos() {
        let p = pasta("troca");
        let c = caminho(&p.join("crm.db"));
        assert_eq!(c, p.join("registro").join("crm.db.log"));
        Registro::com_teto(c.clone(), 10)
            .unwrap()
            .write_all(b"antes\n")
            .unwrap();
        let mut r = Registro::com_teto(c.clone(), 10).unwrap();
        for n in 0..8 {
            r.write_all(format!("linha {n:04}\n").as_bytes()).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&c).unwrap(), "linha 0007\n");
        let anterior = std::fs::read_to_string(r.anterior(1)).unwrap();
        assert_eq!(anterior, "linha 0006\n");
        assert_eq!(std::fs::read_dir(p.join("registro")).unwrap().count(), 5);
        // o de outro banco na mesma pasta e' outro arquivo
        assert_ne!(caminho(&p.join("outro.db")), c);
        drop(r);
        std::fs::remove_dir_all(&p).unwrap();
    }

    /// Uma pasta no lugar do anterior faz a troca falhar: nada se perde, e a troca sai quando der.
    #[test]
    fn a_troca_que_falha_nao_perde_linha_nem_anterior() {
        let p = pasta("falha");
        let mut r = Registro::com_teto(p.join("a.log"), 10).unwrap();
        for n in 0..3 {
            r.write_all(format!("linha {n:04}\n").as_bytes()).unwrap();
        }
        let ler = |r: &Registro, n: u32| std::fs::read_to_string(r.anterior(n)).unwrap();
        assert_eq!(ler(&r, 1), "linha 0001\n");
        // o atual nao sai do lugar
        let estorvo = r.com_sufixo(".saindo");
        std::fs::create_dir(&estorvo).unwrap();
        std::fs::write(estorvo.join("x"), "x").unwrap();
        std::fs::create_dir(r.anterior(4)).unwrap();
        std::fs::write(r.anterior(4).join("x"), "x").unwrap();
        std::fs::write(r.anterior(3), "velho\n").unwrap();
        for n in 3..7 {
            r.write_all(format!("linha {n:04}\n").as_bytes()).unwrap();
        }
        assert_eq!(ler(&r, 1), "linha 0001\n");
        assert_eq!(ler(&r, 2), "linha 0000\n");
        assert_eq!(
            std::fs::read_to_string(p.join("a.log")).unwrap(),
            "linha 0002\nlinha 0003\nlinha 0004\nlinha 0005\nlinha 0006\n"
        );
        std::fs::remove_dir_all(&estorvo).unwrap();
        std::fs::remove_dir_all(r.anterior(4)).unwrap();
        r.write_all(b"depois\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(p.join("a.log")).unwrap(),
            "depois\n"
        );
        assert!(ler(&r, 1).ends_with("linha 0006\n"));
        drop(r);
        std::fs::remove_dir_all(&p).unwrap();
    }
}
