// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O contraste das cores de `docs/desenho/tokens.json`, medido pela formula da WCAG 2.2 (luminancia relativa,
//! <https://www.w3.org/TR/WCAG22/#dfn-contrast-ratio>): texto pede 4,5:1 (criterio 1.4.3) e o que nao e' texto
//! (filete, icone sobre ladrilho cheio) pede 3:1 (criterio 1.4.11). Cada par abaixo e' um uso real em `app.css`;
//! cor nova que entra na tela entra aqui tambem.

use std::collections::BTreeSet;

use crate::formato::CATEGORIAS;

const TOKENS: &str = include_str!("../../../docs/desenho/tokens.json");
const CSS: &str = include_str!("../assets/app.css");

/// Texto (4,5:1).
const TEXTO: f64 = 4.5;
/// O que nao e' texto (3:1).
const GRAFICO: f64 = 3.0;

fn cores(tema: &str) -> serde_json::Map<String, serde_json::Value> {
    let v: serde_json::Value = serde_json::from_str(TOKENS).expect("tokens.json valido");
    v["cor"][tema].as_object().cloned().expect("cor do tema")
}

fn canal(c: u8) -> f64 {
    let x = f64::from(c) / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn luminancia(hex: &str) -> f64 {
    let h = hex.trim_start_matches('#');
    assert_eq!(h.len(), 6, "cor {hex} fora de #RRGGBB");
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).expect("hexadecimal");
    0.2126 * canal(c(0)) + 0.7152 * canal(c(2)) + 0.0722 * canal(c(4))
}

pub(crate) fn razao(a: &str, b: &str) -> f64 {
    let (la, lb) = (luminancia(a), luminancia(b));
    let (claro, escuro) = if la > lb { (la, lb) } else { (lb, la) };
    (claro + 0.05) / (escuro + 0.05)
}

/// Os pares `(frente, fundo, minimo)` que a interface usa.
fn pares() -> Vec<(String, String, f64)> {
    let mut v: Vec<(String, String, f64)> = Vec::new();
    let mut p = |a: &str, b: &str, m: f64| v.push((a.to_string(), b.to_string(), m));
    for fundo in [
        "fundo",
        "superficie",
        "superficie_elevada",
        "superficie_variante",
    ] {
        p("texto", fundo, TEXTO);
        p("texto_suave", fundo, TEXTO);
    }
    p("primaria", "superficie", TEXTO);
    p("primaria", "fundo", TEXTO);
    p("sobre_primaria", "primaria", TEXTO);
    p("sobre_primaria_suave", "primaria_suave", TEXTO);
    for papel in ["informacao", "atencao", "sucesso", "perigo"] {
        // pilula, aviso e alvo: o texto sobre o fundo suave
        p(
            &format!("sobre_{papel}_suave"),
            &format!("{papel}_suave"),
            TEXTO,
        );
        // numero do dia e texto solto (t-atencao, t-perigo...)
        p(papel, "superficie", TEXTO);
        // o icone sobre o ladrilho cheio dos numeros do Hoje
        p("superficie", papel, GRAFICO);
    }
    p("superficie", "primaria", GRAFICO);
    // botao cheio de perigo e de ganhar
    p("superficie", "perigo", TEXTO);
    p("superficie", "sucesso", TEXTO);
    // a barra de navegacao
    p("sobre_navegacao", "navegacao", TEXTO);
    p("sobre_navegacao_ativa", "navegacao_ativa", TEXTO);
    p("sobre_navegacao_marca", "navegacao_marca", TEXTO);
    p("navegacao_marca", "navegacao", GRAFICO);
    for n in 1..=CATEGORIAS {
        // iniciais do avatar, contagem da coluna, rotulo do tipo
        p(
            &format!("categoria_{n}"),
            &format!("categoria_{n}_suave"),
            TEXTO,
        );
        p(&format!("categoria_{n}"), "superficie", TEXTO);
        p(&format!("categoria_{n}"), "superficie_elevada", TEXTO);
        // o filete do cartao e o traco do cabecalho da coluna
        p(&format!("categoria_{n}"), "superficie_variante", GRAFICO);
    }
    // o filete do estagio na lista de pessoas
    for papel in ["informacao", "atencao", "sucesso", "texto_suave"] {
        p(papel, "superficie", GRAFICO);
    }
    v
}

#[test]
fn todo_par_de_cor_tem_contraste() {
    let mut falhas = Vec::new();
    for tema in ["claro", "escuro"] {
        let c = cores(tema);
        for (a, b, minimo) in pares() {
            let (Some(x), Some(y)) = (
                c.get(&a).and_then(|v| v.as_str()),
                c.get(&b).and_then(|v| v.as_str()),
            ) else {
                falhas.push(format!("{tema}: falta {a} ou {b} no tokens.json"));
                continue;
            };
            let r = razao(x, y);
            if r < minimo {
                falhas.push(format!(
                    "{tema}: {a} {x} sobre {b} {y} = {r:.2} (minimo {minimo})"
                ));
            }
        }
    }
    assert!(falhas.is_empty(), "{}", falhas.join("\n"));
}

#[test]
fn a_formula_bate_com_a_wcag() {
    // preto no branco e' 21:1; cor igual, 1:1; #767676 no branco, o cinza mais claro que passa, ~4,54
    assert!((razao("#000000", "#FFFFFF") - 21.0).abs() < 1e-9);
    assert!((razao("#0F766E", "#0F766E") - 1.0).abs() < 1e-9);
    let cinza = razao("#767676", "#FFFFFF");
    assert!(cinza > 4.5 && cinza < 4.6, "{cinza}");
}

#[test]
fn toda_cor_do_css_existe_nos_dois_temas() {
    // `var(--x)` do app.css: ou e' cor do tokens.json (nos dois temas), ou e' medida definida no proprio CSS
    let definidas_no_css: BTreeSet<String> = CSS
        .split("--")
        .skip(1)
        .filter_map(|r| {
            let nome: String = r
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            r[nome.len()..].starts_with(':').then_some(nome)
        })
        .collect();
    let (claro, escuro) = (cores("claro"), cores("escuro"));
    let mut faltam = BTreeSet::new();
    for pedaco in CSS.split("var(--").skip(1) {
        let nome: String = pedaco
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        if definidas_no_css.contains(&nome) {
            continue;
        }
        let chave = nome.replace('-', "_");
        if !claro.contains_key(&chave) || !escuro.contains_key(&chave) {
            faltam.insert(nome);
        }
    }
    assert!(
        faltam.is_empty(),
        "cor usada no app.css sem token: {faltam:?}"
    );
}

#[test]
fn nenhuma_cor_tem_o_nome_de_uma_medida_do_css() {
    // `--barra` ja' era a largura da barra lateral (`.casca`): uma cor com esse nome perdia para a medida e o fundo
    // da navegacao sumia, sem erro nenhum
    let definidas_no_css: BTreeSet<String> = CSS
        .split("--")
        .skip(1)
        .filter_map(|r| {
            let nome: String = r
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            r[nome.len()..].starts_with(':').then_some(nome)
        })
        .collect();
    let mut colidem = Vec::new();
    for tema in ["claro", "escuro"] {
        for chave in cores(tema).keys() {
            let nome = chave.replace('_', "-");
            if definidas_no_css.contains(&nome) {
                colidem.push(format!("{tema}: --{nome}"));
            }
        }
    }
    assert!(
        colidem.is_empty(),
        "cor com o nome de uma variavel do app.css: {colidem:?}"
    );
}

#[test]
fn o_css_nao_escreve_cor() {
    // cor so' pelo tokens.json. Fora: a sombra (rgba, sem `#`) e a impressao, que e' preto no papel branco em
    // qualquer tema (o bloco `@media print` ate' o `}` sozinho na linha)
    let mut achadas = Vec::new();
    let mut na_impressao = false;
    for (i, linha) in CSS.lines().enumerate() {
        if linha.starts_with("@media print") {
            na_impressao = true;
        }
        if na_impressao {
            na_impressao = linha.trim() != "}";
            continue;
        }
        let mut resto = linha;
        while let Some(p) = resto.find('#') {
            let depois = &resto[p + 1..];
            let hex: String = depois
                .chars()
                .take_while(|c| c.is_ascii_hexdigit())
                .collect();
            let fim = depois[hex.len()..].chars().next();
            let colado = fim.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if matches!(hex.len(), 3 | 4 | 6 | 8) && !colado {
                achadas.push(format!("app.css:{}: #{hex}", i + 1));
            }
            resto = depois;
        }
    }
    assert!(achadas.is_empty(), "{}", achadas.join("\n"));
}

#[test]
fn a_impressao_sai_com_as_cores_claras_em_qualquer_tema() {
    // papel e' claro: no tema escuro os cartoes sairiam escuros com o texto escuro do `@media print` do app.css
    let gerado = crate::TOKENS;
    let p = gerado
        .find("@media print{")
        .expect("o CSS das cores sem o bloco de impressao");
    let bloco = &gerado[p..];
    assert!(bloco.contains(".app[data-tema]{"), "{bloco}");
    for (nome, valor) in cores("claro") {
        let linha = format!(
            "--{}:{};",
            nome.replace('_', "-"),
            valor.as_str().expect("cor em texto")
        );
        assert!(bloco.contains(&linha), "falta {linha} na impressao");
    }
}

/// As classes com mais de uma regra so' delas (`.x{...}`) fora de `@media` e parecidos. A lista (`.x,.y{...}`) fica de
/// fora: e' o jeito de duas classes partilharem um pedaco do estilo.
fn classes_repetidas(css: &str) -> (usize, Vec<String>) {
    let mut limpo = String::new();
    let mut resto = css;
    while let Some((antes, depois)) = resto.split_once("/*") {
        limpo.push_str(antes);
        resto = depois.split_once("*/").map_or("", |(_, r)| r);
    }
    limpo.push_str(resto);
    let (mut vistas, mut repetidas) = (std::collections::HashSet::new(), Vec::new());
    let (mut fundo, mut inicio) = (0usize, 0);
    for (i, c) in limpo.char_indices().filter(|(_, c)| matches!(c, '{' | '}')) {
        if c == '{' {
            let nome = limpo[inicio..i].trim();
            let so_a_classe = nome.strip_prefix('.').is_some_and(|n| {
                n.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            });
            if fundo == 0 && so_a_classe && !vistas.insert(nome.to_owned()) {
                repetidas.push(nome.to_owned());
            }
            fundo += 1;
        } else {
            fundo = fundo.checked_sub(1).expect("`}` sobrando no app.css");
        }
        inicio = i + 1;
    }
    (vistas.len(), repetidas)
}

#[test]
fn uma_classe_tem_uma_regra_so() {
    // a lista dos primeiros passos e o cartao do negocio usavam `.passo`, e a de baixo mudava a de cima
    for (css, espera) in [
        (".x{gap:1px}.y{gap:2px}", 0),
        (".x{gap:1px}.x{gap:2px}", 1),
        (".x{display:flex}.x{width:100%}", 1),
        (".x{margin:0}/* outra { tela */\n.x{margin-bottom:4px}", 1),
        (".x,.y{gap:1px}.x{color:red}", 0),
        (".x{gap:1px}@media print{.x{gap:2px}}.z .x{gap:3px}", 0),
    ] {
        assert_eq!(classes_repetidas(css).1.len(), espera, "{css}");
    }
    let (lidas, repetidas) = classes_repetidas(CSS);
    assert!(lidas > 100, "so' {lidas} classes lidas");
    assert!(repetidas.is_empty(), "duas regras: {repetidas:?}");
}
