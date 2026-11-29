// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A mascara de dado pessoal para quem nao pode ver (o perfil consulta). Vale no servidor: a resposta ja' sai
//! mascarada e a tela nunca recebe o valor.
//!
//! Cada tipo tem a sua forma, e cada uma mostra so' o bastante para conferir com a pessoa ao telefone: o comeco e os
//! digitos verificadores do documento, o DDD e os quatro ultimos do telefone, a primeira letra do nome e do dominio
//! do e-mail, a cidade do endereco. Texto livre (observacao, nota, mensagem, resultado de tarefa, motivo escrito da
//! perda) nao tem mascara que preste: fica de fora da resposta. Valor vazio continua vazio.

use crm360_tipos::negocio::Negocio;
use crm360_tipos::pessoa::{Endereco, Evento, TipoContato};
use crm360_tipos::tarefa::{Hoje, Tarefa};
use serde_json::Value;

/// O que sai no lugar de um valor de forma desconhecida.
const NADA: &str = "***";

/// CPF `529.***.***-25`; CNPJ (inclusive o alfanumerico) `11.***.***/****-81`; outra forma, `***`.
pub fn documento(v: &str) -> String {
    if v.trim().is_empty() {
        return String::new();
    }
    let c: String = v
        .to_uppercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    if c.len() == 11 && c.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}.***.***-{}", &c[..3], &c[9..])
    } else if c.len() == 14 {
        format!("{}.***.***/****-{}", &c[..2], &c[12..])
    } else {
        NADA.into()
    }
}

/// Telefone do Brasil `(34) *****-2233` (com ou sem o 55); sem DDD `*****-2233`; de fora, `+` e os quatro ultimos.
pub fn telefone(v: &str) -> String {
    let v = v.trim();
    if v.is_empty() {
        return String::new();
    }
    let d: String = v.chars().filter(char::is_ascii_digit).collect();
    let fora = v.starts_with('+') && !d.starts_with("55");
    let d = if !fora && (d.len() == 12 || d.len() == 13) && d.starts_with("55") {
        &d[2..]
    } else {
        d.as_str()
    };
    let n = d.len();
    match n {
        _ if fora && n >= 8 => format!("+{}{}", "*".repeat(n - 4), &d[n - 4..]),
        10 | 11 => format!("({}) {}-{}", &d[..2], "*".repeat(n - 6), &d[n - 4..]),
        8 | 9 => format!("{}-{}", "*".repeat(n - 4), &d[n - 4..]),
        _ => NADA.into(),
    }
}

/// `he***@e***.com.br`: uma letra do nome se ele tem ate' 3, senao duas, e a primeira do dominio.
pub fn email(v: &str) -> String {
    let v = v.trim();
    if v.is_empty() {
        return String::new();
    }
    let Some((local, dominio)) = v.split_once('@') else {
        return NADA.into();
    };
    let (cabeca, cauda) = dominio.split_once('.').unwrap_or((dominio, ""));
    let k = if local.chars().count() <= 3 { 1 } else { 2 };
    let inicio: String = local.chars().take(k).collect();
    let dom: String = cabeca.chars().take(1).collect();
    let fim = if cauda.is_empty() {
        String::new()
    } else {
        format!(".{cauda}")
    };
    format!("{inicio}***@{dom}***{fim}")
}

/// O CEP com os cinco primeiros (`38400-***`): a regiao, nao a rua.
pub fn cep(v: &str) -> String {
    if v.trim().is_empty() {
        return String::new();
    }
    let d: String = v.chars().filter(char::is_ascii_digit).collect();
    if d.len() == 8 {
        format!("{}-***", &d[..5])
    } else {
        NADA.into()
    }
}

/// A data de nascimento inteira escondida (o ano ja' diz a idade).
pub fn nascimento(v: &str) -> String {
    if v.trim().is_empty() {
        String::new()
    } else {
        "**/**/****".into()
    }
}

/// O valor de um contato: telefone, WhatsApp e e-mail mascarados; site e rede social ficam (sao publicos).
pub fn contato(tipo: TipoContato, v: &str) -> String {
    match tipo {
        TipoContato::Telefone | TipoContato::Whatsapp => telefone(v),
        TipoContato::Email => email(v),
        TipoContato::Site | TipoContato::Rede => v.to_string(),
    }
}

/// Endereco: ficam o rotulo, a cidade, a UF e o comeco do CEP; rua, numero, complemento e bairro saem.
pub fn endereco(e: &mut Endereco) {
    e.cep = cep(&e.cep);
    e.logradouro.clear();
    e.numero.clear();
    e.complemento.clear();
    e.bairro.clear();
}

/// As chaves de `evento.dados` que o perfil consulta ve: ids, codigos, nomes de campo, titulos, valores e etapas.
/// Toda outra chave sai, inclusive a que um evento novo trouxer amanha: o texto livre (nota, mensagem, resultado,
/// motivo escrito), a empresa e a pagina que a pessoa digitou ou de onde veio.
pub const DADOS_VISIVEIS: &[&str] = &[
    "bytes",
    "campos",
    "canal",
    "de",
    "de_id",
    "dia",
    "entrada_id",
    "etapa",
    "etapa_id",
    "fichas",
    "finalidade",
    "finalidade_id",
    "ficou_id",
    "ficou_nome",
    "funil",
    "funil_de",
    "funil_para",
    "hora",
    "marketing",
    "mescla_id",
    "motivo",
    "motivo_id",
    "origem",
    "para",
    "para_id",
    "pedido_id",
    "prazo",
    "responsavel_id",
    "saiu_id",
    "saiu_nome",
    "tipo",
    "titulo",
    "utm_campaign",
    "utm_content",
    "utm_medium",
    "utm_source",
    "utm_term",
    "valor_centavos",
    "versao",
    "versao_termo",
];

/// Tira de `dados` toda chave fora de [`DADOS_VISIVEIS`] e marca `oculto` se tirou alguma.
pub fn evento(e: &mut Evento) {
    if let Value::Object(m) = &mut e.dados {
        let antes = m.len();
        m.retain(|k, _| DADOS_VISIVEIS.contains(&k.as_str()));
        if m.len() != antes {
            e.oculto = true;
        }
    }
}

/// O negocio sem o motivo escrito da perda (o motivo da lista fica) e sem o valor dos campos customizados sensiveis e
/// de texto ([`crate::campo::esconder`]).
pub fn negocio(n: &mut Negocio) {
    n.motivo_texto.clear();
    n.campos.iter_mut().for_each(crate::campo::esconder);
}

/// A tarefa sem o resultado escrito ao concluir.
pub fn tarefa(t: &mut Tarefa) {
    t.resultado.clear();
}

/// A tela "Hoje": as tarefas de todos os blocos sem o resultado.
pub fn hoje(h: &mut Hoje) {
    for b in [
        &mut h.atrasadas,
        &mut h.para_hoje,
        &mut h.proximas,
        &mut h.feitas_hoje,
    ] {
        b.itens.iter_mut().for_each(tarefa);
    }
}
