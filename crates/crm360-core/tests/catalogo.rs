// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Todo codigo de mensagem escrito no nucleo tem texto no catalogo, e o catalogo nao guarda texto sem uso.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crm360_core::evento::{codigo_do_texto, tipo};
use crm360_core::mensagens::{codigos, texto, Idioma};
use regex::Regex;

fn fontes(pasta: &Path, saida: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(pasta).expect("pasta do fonte") {
        let p = e.expect("entrada").path();
        if p.is_dir() {
            fontes(&p, saida);
        } else if p.extension().is_some_and(|x| x == "rs") {
            saida.push(p);
        }
    }
}

/// Codigos (`"pessoa.cpf_invalido"`) escritos como texto no fonte do nucleo, fora o proprio catalogo.
fn usados() -> BTreeSet<String> {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut arquivos = Vec::new();
    fontes(&raiz, &mut arquivos);
    assert!(arquivos.len() >= 5, "varredura vazia: {arquivos:?}");
    let re = Regex::new(r#""((?:geral|pessoa|duplicidade|sessao|usuario|funil|negocio|tarefa|entrada|importacao|mescla|cofre|backup|finalidade|termo|consentimento|titular|incidente|saida|consulta|anexo|campo|mensagem|segmento|lote|painel|email|rede|configuracao)\.[a-z_]+)""#).unwrap();
    let mut v = BTreeSet::new();
    for a in arquivos.iter().filter(|a| !a.ends_with("mensagens.rs")) {
        let t = std::fs::read_to_string(a).unwrap();
        for c in re.captures_iter(&t) {
            v.insert(c[1].to_string());
        }
    }
    v
}

#[test]
fn todo_codigo_usado_tem_texto() {
    let catalogo: BTreeSet<&str> = codigos().collect();
    let faltam: Vec<String> = usados()
        .into_iter()
        .filter(|c| !tipo::TODOS.contains(&c.as_str()))
        .filter(|c| !catalogo.contains(c.as_str()))
        .collect();
    assert!(
        faltam.is_empty(),
        "codigo sem texto no catalogo: {faltam:?}"
    );
}

#[test]
fn todo_tipo_de_evento_tem_texto() {
    let catalogo: BTreeSet<&str> = codigos().collect();
    for t in tipo::TODOS {
        let c = codigo_do_texto(t);
        assert!(catalogo.contains(c.as_str()), "evento sem texto: {c}");
    }
}

#[test]
fn catalogo_sem_chave_repetida_nem_texto_vazio() {
    let todos: Vec<&str> = codigos().collect();
    let unicos: BTreeSet<&str> = todos.iter().copied().collect();
    assert_eq!(todos.len(), unicos.len(), "chave repetida no catalogo");
    for c in todos {
        assert!(!texto(c, Idioma::PtBr).trim().is_empty(), "{c}");
        assert_ne!(texto(c, Idioma::PtBr), c, "{c}");
    }
}

/// Palavras que, sem acento, denunciam texto escrito para o codigo e nao para a pessoa ler.
const SEM_ACENTO: &[&str] = &[
    "nao",
    "sessao",
    "invalido",
    "invalida",
    "invalidos",
    "codigo",
    "numero",
    "voce",
    "operacao",
    "ja",
    "ha",
    "ate",
    "estagio",
    "juridica",
    "fisica",
    "excluida",
    "responsavel",
    "usuario",
    "minusculas",
    "digitos",
    "endereco",
    "versao",
    "facil",
    "repeticao",
    "sequencia",
    "alteracao",
];

#[test]
fn o_texto_para_ler_tem_acento_e_nao_usa_apostrofo_no_lugar() {
    let mut problemas = Vec::new();
    for c in codigos() {
        let t = texto(c, Idioma::PtBr);
        if t.contains('\'') {
            problemas.push(format!("{c}: apostrofo em \"{t}\""));
        }
        for palavra in t.split(|x: char| !x.is_alphabetic()).map(str::to_lowercase) {
            if SEM_ACENTO.contains(&palavra.as_str()) {
                problemas.push(format!("{c}: \"{palavra}\" sem acento"));
            }
        }
    }
    assert!(problemas.is_empty(), "{problemas:#?}");
}

#[test]
fn o_teste_morde_codigo_inventado() {
    assert_eq!(
        texto("pessoa.nao_existe", Idioma::PtBr),
        "pessoa.nao_existe"
    );
}
