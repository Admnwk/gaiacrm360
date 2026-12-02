// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Regra de pais do Brasil: telefone, e-mail, CEP e UF. Os numeros de telefone sao ficticios (99999-0000 e
//! parecidos).

use crm360_core::pais::{Brasil, RegrasDoPais};

fn chave(v: &str) -> Option<String> {
    Brasil.telefone_chave(v)
}

#[test]
fn celular_com_e_sem_o_nono_digito_tem_a_mesma_chave() {
    let com = chave("(34) 99999-0000");
    assert_eq!(com.as_deref(), Some("34999990000"));
    assert_eq!(
        chave("34 9999-0000"),
        com,
        "celular antigo de 8 digitos ganha o 9"
    );
    assert_eq!(chave("3499990000"), com);
}

#[test]
fn o_prefixo_do_pais_e_o_zero_de_longa_distancia_saem() {
    let esperado = Some("11988887777".to_string());
    assert_eq!(chave("+55 11 98888-7777"), esperado);
    assert_eq!(chave("5511988887777"), esperado);
    assert_eq!(chave("011 98888-7777"), esperado, "zero antes do DDD");
    assert_eq!(chave("0 15 11 98888-7777"), esperado, "zero + operadora");
    assert_eq!(
        chave("0xx11 98888-7777"),
        None,
        "letra no meio nao e' telefone"
    );
}

#[test]
fn o_prefixo_internacional_00_vale_como_o_mais() {
    assert_eq!(
        chave("0055 11 98888-7777").as_deref(),
        Some("11988887777"),
        "00 + 55 e' o Brasil discado de fora"
    );
    assert_eq!(chave("0055 34 3333-0000").as_deref(), Some("3433330000"));
    assert_eq!(
        chave("0055 11 98888-7777"),
        chave("+55 11 98888-7777"),
        "mesma chave com 00 ou com +"
    );
    assert_eq!(
        chave("0044 20 7946 0958"),
        chave("+44 20 7946 0958"),
        "00 + outro pais = numero internacional"
    );
    assert_eq!(chave("0044 20 7946 0958").as_deref(), Some("+442079460958"));
    assert_eq!(chave("0055"), None, "so' o prefixo nao e' telefone");
    assert_eq!(chave("0055 3333-0000"), None, "depois do 55 falta o DDD");
    assert_eq!(chave("00"), None);
}

#[test]
fn fixo_nao_ganha_o_nono_digito() {
    assert_eq!(chave("(34) 3333-0000").as_deref(), Some("3433330000"));
    assert_eq!(chave("34 2222-0000").as_deref(), Some("3422220000"));
}

#[test]
fn telefone_sem_ddd_ou_com_ddd_inexistente_reprova() {
    assert_eq!(chave("99999-0000"), None, "sem DDD nao da para comparar");
    assert_eq!(chave("(20) 99999-0000"), None, "DDD 20 nao existe");
    assert_eq!(chave("(10) 3333-0000"), None);
    assert_eq!(chave("(01) 3333-0000"), None);
    assert_eq!(chave(""), None);
}

#[test]
fn numero_nao_geografico_fica_como_esta() {
    assert_eq!(chave("0800 000 0000").as_deref(), Some("08000000000"));
    assert_eq!(chave("0300 000 0000").as_deref(), Some("03000000000"));
    assert_eq!(chave("0800 000 000"), None, "0800 tem 7 digitos depois");
}

#[test]
fn ramal_escrito_junto_reprova_em_vez_de_virar_outro_numero() {
    assert_eq!(chave("(34) 3333-0000 ramal 22"), None);
    assert_eq!(chave("(34) 3333-0000 r. 22"), None);
}

#[test]
fn celular_de_11_digitos_tem_de_comecar_por_9() {
    assert_eq!(chave("(34) 89999-0000"), None);
}

#[test]
fn fixo_de_10_digitos_nao_comeca_por_0_ou_1() {
    assert_eq!(chave("(34) 1333-0000"), None);
    assert_eq!(chave("(34) 0333-0000"), None);
}

#[test]
fn telefone_de_fora_do_brasil_fica_com_o_mais() {
    assert_eq!(chave("+1 (415) 555-0100").as_deref(), Some("+14155550100"));
    assert_eq!(chave("+351 910 000 000").as_deref(), Some("+351910000000"));
    assert_eq!(chave("+1 23").as_deref(), None, "curto demais");
}

#[test]
fn email_normaliza_e_valida() {
    let b = Brasil;
    assert_eq!(
        b.email_chave("  Helena.Prado@Exemplo.com.BR ").as_deref(),
        Some("helena.prado@exemplo.com.br")
    );
    for ruim in [
        "",
        "helena",
        "helena@",
        "@exemplo.com.br",
        "helena@exemplo",
        "he lena@exemplo.com.br",
        "helena@@exemplo.com.br",
        "helena@exemplo..com.br",
        "helena@.exemplo.com.br",
    ] {
        assert_eq!(b.email_chave(ruim), None, "{ruim:?}");
    }
}

#[test]
fn cep_tem_8_digitos() {
    let b = Brasil;
    assert_eq!(b.cep_normalizado("38400-100").as_deref(), Some("38400100"));
    assert_eq!(b.cep_normalizado("38.400-100").as_deref(), Some("38400100"));
    assert_eq!(b.cep_normalizado("3840010"), None);
    assert_eq!(b.cep_normalizado("00000000"), None);
    assert_eq!(b.cep_normalizado("3840010A"), None);
}

#[test]
fn uf_e_uma_das_27() {
    let b = Brasil;
    assert_eq!(b.uf_normalizada(" mg ").as_deref(), Some("MG"));
    assert_eq!(b.uf_normalizada("DF").as_deref(), Some("DF"));
    assert_eq!(b.uf_normalizada("XX"), None);
    assert_eq!(b.uf_normalizada(""), None);
}

#[test]
fn documento_segue_o_tipo_de_pessoa() {
    use crm360_core::pais::TipoPessoa::{Fisica, Juridica};
    let b = Brasil;
    assert_eq!(
        b.documento_normalizado(Fisica, "529.982.247-25").as_deref(),
        Ok("52998224725")
    );
    assert_eq!(
        b.documento_normalizado(Juridica, "12.ABC.345/01DE-35")
            .as_deref(),
        Ok("12ABC34501DE35")
    );
    assert!(
        b.documento_normalizado(Juridica, "529.982.247-25").is_err(),
        "CPF valido em pessoa juridica reprova"
    );
    assert!(b.documento_normalizado(Fisica, "11222333000181").is_err());
    assert!(b.documento_normalizado(Fisica, "529.982.247-24").is_err());
    assert_eq!(b.documento_normalizado(Fisica, "  ").as_deref(), Ok(""));
}

fn wa(v: &str, so_celular: bool) -> Option<String> {
    Brasil.whatsapp(&chave(v)?, so_celular)
}

#[test]
fn whatsapp_sai_da_chave_com_o_55_e_o_nono_digito() {
    assert_eq!(
        wa("(34) 99999-0000", true).as_deref(),
        Some("5534999990000")
    );
    assert_eq!(
        wa("34 9999-0000", true).as_deref(),
        Some("5534999990000"),
        "celular antigo ganha o 9"
    );
    assert_eq!(
        wa("+55 55 99999-0000", true).as_deref(),
        Some("5555999990000"),
        "DDD 55"
    );
    assert_eq!(
        wa("034 99999 0000", true).as_deref(),
        Some("5534999990000"),
        "zero antes do DDD"
    );
}

#[test]
fn whatsapp_do_fixo_so_quando_o_contato_e_whatsapp() {
    assert_eq!(
        wa("(34) 3333-0000", true),
        None,
        "telefone fixo nao abre conversa"
    );
    assert_eq!(
        wa("(34) 3333-0000", false).as_deref(),
        Some("553433330000"),
        "contato marcado como WhatsApp no fixo (WhatsApp Business)"
    );
}

#[test]
fn whatsapp_de_fora_so_no_contato_whatsapp_e_nunca_com_ramal() {
    assert_eq!(wa("+1 415 555 1234", false).as_deref(), Some("14155551234"));
    assert_eq!(
        wa("+1 415 555 1234", true),
        None,
        "fora do Brasil nao se sabe se e' celular"
    );
    assert_eq!(
        wa("+1 415 555 1234 ext 5", false),
        None,
        "ramal nao tem chave"
    );
    assert_eq!(wa("(34) 3333-0000 ramal 2", false), None);
}

#[test]
fn whatsapp_nunca_sai_vazio_nem_de_numero_sem_ddd() {
    assert_eq!(wa("0800 000 0000", false), None);
    assert_eq!(wa("abc", false), None);
    assert_eq!(Brasil.whatsapp("", false), None);
    assert_eq!(Brasil.whatsapp("+", false), None);
    assert_eq!(Brasil.whatsapp("3499999000a", false), None);
}
