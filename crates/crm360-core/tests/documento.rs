// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! CPF e CNPJ: normalizacao e digito verificador. Os numeros validos sao os ficticios de `higiene_documentos.txt`.

use crm360_core::documento::{classificar, cnpj_valido, cpf_valido, normalizar, Documento};

#[test]
fn cpf_com_digito_certo_passa() {
    assert!(cpf_valido("52998224725"));
    assert!(cpf_valido("12345678909"));
}

#[test]
fn cpf_com_digito_errado_reprova() {
    assert!(!cpf_valido("52998224724"), "segundo digito errado");
    assert!(!cpf_valido("52998224735"), "primeiro digito errado");
}

#[test]
fn cpf_de_tamanho_ou_caractere_errado_reprova() {
    assert!(!cpf_valido(""));
    assert!(!cpf_valido("5299822472"));
    assert!(!cpf_valido("529982247250"));
    assert!(
        !cpf_valido("529.982.247-25"),
        "a mascara sai antes, em `normalizar`"
    );
    assert!(!cpf_valido("5299822472A"));
}

#[test]
fn cpf_de_digitos_repetidos_reprova() {
    // a conta do digito fecha, mas o numero nao e' atribuido a ninguem
    for d in '0'..='9' {
        let repetido: String = std::iter::repeat_n(d, 11).collect();
        assert!(!cpf_valido(&repetido), "{repetido}");
    }
}

#[test]
fn cnpj_numerico_com_digito_certo_passa() {
    assert!(cnpj_valido("11222333000181"));
}

#[test]
fn cnpj_numerico_com_digito_errado_reprova() {
    assert!(!cnpj_valido("11222333000180"));
    assert!(!cnpj_valido("11222333000191"));
}

#[test]
fn cnpj_alfanumerico_com_digito_certo_passa() {
    // letra vale o codigo ASCII menos 48 (A = 17), com os mesmos pesos do CNPJ numerico
    assert!(cnpj_valido("12ABC34501DE35"));
}

#[test]
fn cnpj_alfanumerico_com_digito_errado_reprova() {
    assert!(!cnpj_valido("12ABC34501DE34"));
    assert!(
        !cnpj_valido("12ABC34501DF35"),
        "trocar uma letra muda o digito"
    );
}

#[test]
fn cnpj_so_aceita_letra_maiuscula_nas_doze_primeiras_posicoes() {
    assert!(
        !cnpj_valido("12abc34501de35"),
        "minuscula sai em `normalizar`"
    );
    assert!(
        !cnpj_valido("12ABC34501DE3A"),
        "os dois digitos finais sao numericos"
    );
    assert!(!cnpj_valido("12ABC34501DEA5"));
    assert!(!cnpj_valido("12ABC34501D-35"));
}

#[test]
fn cnpj_de_tamanho_errado_ou_repetido_reprova() {
    assert!(!cnpj_valido(""));
    assert!(!cnpj_valido("1122233300018"));
    assert!(!cnpj_valido("112223330001811"));
    assert!(!cnpj_valido("00000000000000"));
    assert!(!cnpj_valido("11111111111111"));
}

#[test]
fn normalizar_tira_a_mascara_e_poe_em_maiuscula() {
    assert_eq!(normalizar("529.982.247-25"), "52998224725");
    assert_eq!(normalizar(" 11.222.333/0001-81 "), "11222333000181");
    assert_eq!(normalizar("12.abc.345/01de-35"), "12ABC34501DE35");
    assert_eq!(normalizar(""), "");
}

#[test]
fn normalizar_nao_esconde_caractere_estranho() {
    // o que nao e' mascara continua no texto, e a validacao reprova
    let sujo = normalizar("5299822472_5");
    assert_eq!(sujo, "5299822472_5");
    assert_eq!(classificar(&sujo), None);
}

#[test]
fn classificar_diz_o_tipo_pelo_texto_ja_normalizado() {
    assert_eq!(classificar("52998224725"), Some(Documento::Cpf));
    assert_eq!(classificar("11222333000181"), Some(Documento::Cnpj));
    assert_eq!(classificar("12ABC34501DE35"), Some(Documento::Cnpj));
    assert_eq!(classificar("52998224724"), None);
    assert_eq!(classificar("11222333000180"), None);
    assert_eq!(classificar("123"), None);
    assert_eq!(
        classificar(&normalizar("529.982.247-25")),
        Some(Documento::Cpf)
    );
}
