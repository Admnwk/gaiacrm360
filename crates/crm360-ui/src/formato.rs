// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Como a tela escreve data, prazo, iniciais e estagio. Tudo aqui e' regra pura, testada fora do navegador.

use crm360_tipos::pessoa::{Estagio, TipoContato};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

use crate::textos::t;

/// O fuso de `minutos` a partir do UTC; fora da faixa valida, UTC.
pub(crate) fn fuso(minutos: i32) -> UtcOffset {
    UtcOffset::from_whole_seconds(minutos.saturating_mul(60)).unwrap_or(UtcOffset::UTC)
}

/// O instante gravado (`2026-11-24T19:12:00Z`) no fuso da organizacao: `24/11, 16h12`, com o ano quando nao e' o
/// `ano_atual`. Texto que nao e' data volta como veio.
pub(crate) fn data_hora(iso: &str, fuso_minutos: i32, ano_atual: i32) -> String {
    let Ok(t) = OffsetDateTime::parse(iso, &Rfc3339) else {
        return iso.to_string();
    };
    let t = t.to_offset(fuso(fuso_minutos));
    let dia = if t.year() == ano_atual {
        format!("{:02}/{:02}", t.day(), u8::from(t.month()))
    } else {
        format!("{:02}/{:02}/{}", t.day(), u8::from(t.month()), t.year())
    };
    format!("{dia}, {}h{:02}", t.hour(), t.minute())
}

/// So' a data, no fuso da organizacao: `24/11/2026`.
pub(crate) fn data(iso: &str, fuso_minutos: i32) -> String {
    match OffsetDateTime::parse(iso, &Rfc3339) {
        Ok(t) => {
            let t = t.to_offset(fuso(fuso_minutos));
            format!("{:02}/{:02}/{}", t.day(), u8::from(t.month()), t.year())
        }
        Err(_) => iso.to_string(),
    }
}

/// "Dias sem contato" para ler: `hoje`, `ontem`, `ha 12 dias`, `sem contato`.
pub(crate) fn dias_sem_contato(dias: Option<i64>) -> String {
    match dias {
        None => t("dias.nunca").to_string(),
        Some(d) if d <= 0 => t("dias.hoje").to_string(),
        Some(1) => t("dias.ontem").to_string(),
        Some(d) => t("dias.ha_n").replace("{n}", &d.to_string()),
    }
}

/// A cor do prazo: nada ate' 29 dias, atencao de 30 a 89, perigo de 90 em diante. Sem contato nenhum nao pinta:
/// a ficha recem-chegada nao e' um atraso.
pub(crate) fn tom_dos_dias(dias: Option<i64>) -> &'static str {
    match dias {
        Some(d) if d >= 90 => "t-perigo",
        Some(d) if d >= 30 => "t-atencao",
        _ => "",
    }
}

/// As iniciais do avatar: primeira letra das duas primeiras palavras; uma palavra so', as duas primeiras letras.
pub(crate) fn iniciais(nome: &str) -> String {
    let palavras: Vec<&str> = nome.split_whitespace().collect();
    let letras: String = match palavras.as_slice() {
        [] => "?".into(),
        [uma] => uma.chars().take(2).collect(),
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    letras.to_uppercase()
}

/// A classe da pilula do estagio (a cor de cada estagio e' sempre a mesma).
pub(crate) fn classe_do_estagio(e: Estagio) -> &'static str {
    match e {
        Estagio::Interessado => "p-int",
        Estagio::EmNegociacao => "p-neg",
        Estagio::Cliente => "p-cli",
        Estagio::Inativo => "p-ina",
    }
}

/// O nome do estagio.
pub(crate) fn nome_do_estagio(e: Estagio) -> &'static str {
    match e {
        Estagio::Interessado => t("estagio.interessado"),
        Estagio::EmNegociacao => t("estagio.em_negociacao"),
        Estagio::Cliente => t("estagio.cliente"),
        Estagio::Inativo => t("estagio.inativo"),
    }
}

/// O nome do tipo de contato.
pub(crate) fn nome_do_contato(tipo: TipoContato) -> &'static str {
    match tipo {
        TipoContato::Telefone => t("contato.telefone"),
        TipoContato::Whatsapp => t("contato.whatsapp"),
        TipoContato::Email => t("contato.email"),
        TipoContato::Site => t("contato.site"),
        TipoContato::Rede => t("contato.rede"),
    }
}

/// O que a pessoa digitou no campo unico do cadastro rapido: com arroba e' e-mail, o resto e' telefone (quem
/// confere e' o servidor).
pub(crate) fn tipo_do_contato_digitado(valor: &str) -> TipoContato {
    if valor.contains('@') {
        TipoContato::Email
    } else {
        TipoContato::Telefone
    }
}

/// `true` quando vale perguntar ao servidor se ja' existe ficha com este contato: e-mail com arroba e ponto
/// depois dela, ou telefone com pelo menos 8 digitos.
pub(crate) fn contato_para_conferir(valor: &str) -> bool {
    let v = valor.trim();
    match v.split_once('@') {
        Some((antes, depois)) => !antes.is_empty() && depois.contains('.'),
        None => v.chars().filter(char::is_ascii_digit).count() >= 8,
    }
}

/// Texto para a URL (`application/x-www-form-urlencoded`): letra, digito e `-._~` passam, o resto vira `%XX`.
pub(crate) fn codificar(s: &str) -> String {
    let mut saida = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            saida.push(char::from(b));
        } else {
            saida.push_str(&format!("%{b:02X}"));
        }
    }
    saida
}

/// O nome da origem de cadastro, quando e' uma das conhecidas; outra origem aparece como foi gravada.
pub(crate) fn nome_da_origem(origem: &str) -> String {
    match origem {
        "indicacao" => t("origem.indicacao").into(),
        "redes_sociais" => t("origem.redes_sociais").into(),
        "loja" => t("origem.loja").into(),
        "site" => t("origem.site").into(),
        "outro" => t("origem.outro").into(),
        outra => outra.into(),
    }
}

/// As origens que o cadastro rapido oferece, na ordem da lista.
pub(crate) const ORIGENS: [&str; 5] = ["indicacao", "redes_sociais", "loja", "site", "outro"];

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_data_sai_no_fuso_da_organizacao_e_o_ano_so_quando_e_outro() {
        // 19:12 UTC = 16:12 em Brasilia
        assert_eq!(
            data_hora("2026-11-24T19:12:00Z", -180, 2026),
            "24/11, 16h12"
        );
        assert_eq!(
            data_hora("2025-11-24T19:12:00Z", -180, 2026),
            "24/11/2025, 16h12"
        );
        // 01:30 UTC do dia 26 ainda e' dia 25 em Brasilia: em UTC a tela diria o dia errado
        assert_eq!(
            data_hora("2026-11-26T01:30:00Z", -180, 2026),
            "25/11, 22h30"
        );
        assert_eq!(data_hora("2026-11-26T01:30:00Z", 0, 2026), "26/11, 1h30");
        assert_eq!(data("2026-01-01T02:00:00Z", -180), "31/12/2025");
        assert_eq!(data_hora("nao e' data", -180, 2026), "nao e' data");
    }

    #[test]
    fn fuso_fora_da_faixa_vira_utc() {
        assert_eq!(fuso(-180), UtcOffset::from_hms(-3, 0, 0).unwrap());
        assert_eq!(fuso(i32::MAX), UtcOffset::UTC);
    }

    #[test]
    fn dias_sem_contato_para_ler() {
        assert_eq!(dias_sem_contato(None), "sem contato");
        assert_eq!(dias_sem_contato(Some(0)), "hoje");
        assert_eq!(dias_sem_contato(Some(1)), "ontem");
        assert_eq!(dias_sem_contato(Some(12)), "há 12 dias");
    }

    #[test]
    fn o_tom_muda_em_30_e_em_90_dias() {
        assert_eq!(tom_dos_dias(None), "");
        assert_eq!(tom_dos_dias(Some(29)), "");
        assert_eq!(tom_dos_dias(Some(30)), "t-atencao");
        assert_eq!(tom_dos_dias(Some(89)), "t-atencao");
        assert_eq!(tom_dos_dias(Some(90)), "t-perigo");
    }

    #[test]
    fn iniciais_do_avatar() {
        assert_eq!(iniciais("Helena Prado"), "HP");
        assert_eq!(iniciais("  ana  maria de souza "), "AM");
        assert_eq!(iniciais("Ótica"), "ÓT");
        assert_eq!(iniciais(""), "?");
    }

    #[test]
    fn arroba_e_email_e_o_resto_e_telefone() {
        assert_eq!(
            tipo_do_contato_digitado("ana@exemplo.com.br"),
            TipoContato::Email
        );
        assert_eq!(
            tipo_do_contato_digitado("(34) 99999-0000"),
            TipoContato::Telefone
        );
    }

    #[test]
    fn so_confere_contato_com_cara_de_completo() {
        assert!(!contato_para_conferir("ana@"));
        assert!(!contato_para_conferir("ana@exemplo"));
        assert!(!contato_para_conferir("@exemplo.com"));
        assert!(contato_para_conferir("ana@exemplo.com"));
        assert!(!contato_para_conferir("3499-000"));
        assert!(contato_para_conferir("3499-0000"));
        assert!(contato_para_conferir(" (34) 99999-0000 "));
    }

    #[test]
    fn a_url_leva_o_texto_codificado() {
        assert_eq!(codificar("ana"), "ana");
        assert_eq!(codificar("são paulo & cia"), "s%C3%A3o%20paulo%20%26%20cia");
        assert_eq!(codificar("a+b=c?#/"), "a%2Bb%3Dc%3F%23%2F");
    }

    #[test]
    fn origem_conhecida_tem_nome_e_outra_aparece_como_veio() {
        assert_eq!(nome_da_origem("indicacao"), "Indicação");
        assert_eq!(nome_da_origem("feira de maio"), "feira de maio");
        for o in ORIGENS {
            assert_ne!(nome_da_origem(o), o, "{o} sem nome");
        }
    }
}
