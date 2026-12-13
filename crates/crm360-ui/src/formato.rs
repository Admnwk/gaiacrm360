// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Como a tela escreve data, prazo, iniciais e estagio. Tudo aqui e' regra pura, testada fora do navegador.

use crm360_tipos::pessoa::{Estagio, TipoContato};
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime, UtcOffset};

use crate::textos::t;

/// O fuso de `minutos` a partir do UTC; fora da faixa valida, UTC.
pub(crate) fn fuso(minutos: i32) -> UtcOffset {
    UtcOffset::from_whole_seconds(minutos.saturating_mul(60)).unwrap_or(UtcOffset::UTC)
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

/// O dia do instante gravado, no fuso da organizacao; texto que nao e' data, nenhum.
pub(crate) fn dia_local(iso: &str, fuso_minutos: i32) -> Option<Date> {
    OffsetDateTime::parse(iso, &Rfc3339)
        .ok()
        .map(|t| t.to_offset(fuso(fuso_minutos)).date())
}

/// So' a hora, no fuso da organizacao: `16h12`.
pub(crate) fn hora(iso: &str, fuso_minutos: i32) -> String {
    match OffsetDateTime::parse(iso, &Rfc3339) {
        Ok(t) => {
            let t = t.to_offset(fuso(fuso_minutos));
            format!("{}h{:02}", t.hour(), t.minute())
        }
        Err(_) => iso.to_string(),
    }
}

/// O titulo de um dia na linha do tempo: `Hoje`, `Ontem`, `24 de novembro`, `24 de novembro de 2025`.
pub(crate) fn nome_do_dia(dia: Option<Date>, hoje: Date) -> String {
    let Some(d) = dia else {
        return t("dia.sem_data").into();
    };
    if d == hoje {
        return t("dia.hoje").into();
    }
    if hoje.previous_day() == Some(d) {
        return t("dia.ontem").into();
    }
    let mes = t(MESES[usize::from(u8::from(d.month())) - 1]);
    if d.year() == hoje.year() {
        format!("{} de {mes}", d.day())
    } else {
        format!("{} de {mes} de {}", d.day(), d.year())
    }
}

pub(crate) const MESES: [&str; 12] = [
    "mes.1", "mes.2", "mes.3", "mes.4", "mes.5", "mes.6", "mes.7", "mes.8", "mes.9", "mes.10",
    "mes.11", "mes.12",
];

/// Junta os itens (ja' do mais novo para o mais antigo) em dias seguidos, na ordem em que vieram.
pub(crate) fn por_dia<T>(
    itens: Vec<T>,
    em: impl Fn(&T) -> &str,
    fuso_minutos: i32,
) -> Vec<(Option<Date>, Vec<T>)> {
    let mut grupos: Vec<(Option<Date>, Vec<T>)> = Vec::new();
    for item in itens {
        let dia = dia_local(em(&item), fuso_minutos);
        match grupos.last_mut() {
            Some((d, v)) if *d == dia => v.push(item),
            _ => grupos.push((dia, vec![item])),
        }
    }
    grupos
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

/// Quantas cores de categoria existem (`categoria_1` a `categoria_8` em `docs/desenho/tokens.json`).
pub(crate) const CATEGORIAS: u8 = 8;

/// A cor de categoria (1 a 8) de um numero: o id da pessoa no avatar, a posicao da etapa no funil. Numeros vizinhos
/// caem em cores diferentes, e o mesmo numero cai sempre na mesma.
pub(crate) fn categoria(n: i64) -> u8 {
    n.rem_euclid(i64::from(CATEGORIAS)) as u8 + 1
}

/// A classe CSS da cor de categoria (`c1` a `c8`).
pub(crate) fn classe_da_categoria(n: i64) -> String {
    format!("c{}", categoria(n))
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

/// A classe da cor do estagio (`e-int`...): o filete na lista, o ponto da pilula e a faixa no topo da ficha.
pub(crate) fn cor_do_estagio(e: Estagio) -> &'static str {
    match e {
        Estagio::Interessado => "e-int",
        Estagio::EmNegociacao => "e-neg",
        Estagio::Cliente => "e-cli",
        Estagio::Inativo => "e-ina",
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

/// Centavos em reais: `280000` -> `R$ 2.800,00`.
pub(crate) fn reais(centavos: i64) -> String {
    let sinal = if centavos < 0 { "-" } else { "" };
    let c = centavos.unsigned_abs();
    let inteiro = (c / 100).to_string();
    let mut milhar = String::new();
    for (i, ch) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i).is_multiple_of(3) {
            milhar.push('.');
        }
        milhar.push(ch);
    }
    format!("{sinal}R$ {milhar},{:02}", c % 100)
}

/// O valor digitado em centavos: aceita `2800`, `2.800`, `2.800,5`, `2800,50` e `R$ 2.800,00`. A virgula separa os
/// centavos (ate' dois digitos); o ponto so' separa milhar. Vazio e' zero; o resto, nada.
pub(crate) fn ler_reais(texto: &str) -> Option<i64> {
    let s: String = texto
        .trim()
        .trim_start_matches("R$")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if s.is_empty() {
        return Some(0);
    }
    let (inteiro, frac) = match s.split_once(',') {
        Some((i, f)) => (i, f),
        None => (s.as_str(), ""),
    };
    // o ponto so' vale como separador de milhar: grupos de 3 digitos depois do primeiro
    let grupos: Vec<&str> = inteiro.split('.').collect();
    let milhar_ok = grupos.len() == 1
        || (!grupos[0].is_empty()
            && grupos[0].len() <= 3
            && grupos[1..].iter().all(|g| g.len() == 3));
    let digitos: String = grupos.concat();
    if !milhar_ok
        || digitos.is_empty()
        || !digitos.bytes().all(|b| b.is_ascii_digit())
        || frac.len() > 2
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let reais: i64 = digitos.parse().ok()?;
    let centavos: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 10,
        _ => frac.parse().ok()?,
    };
    reais.checked_mul(100)?.checked_add(centavos)
}

/// O valor gravado como o campo mostra para editar: `280000` -> `2.800,00`; zero, vazio.
pub(crate) fn reais_para_editar(centavos: i64) -> String {
    if centavos == 0 {
        String::new()
    } else {
        reais(centavos).trim_start_matches("R$ ").to_string()
    }
}

/// O tamanho de arquivo para ler: `820 B`, `12 KB`, `1,5 MB` (KB e MB de 1024; arredonda para cima, entao um byte a
/// mais que o limite nunca aparece igual ao limite).
pub(crate) fn tamanho(bytes: i64) -> String {
    let b = bytes.max(0) as u64;
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if b < KB {
        format!("{b} B")
    } else if b < MB {
        format!("{} KB", b.div_ceil(KB))
    } else {
        let decimos = (b * 10).div_ceil(MB);
        if decimos.is_multiple_of(10) {
            format!("{} MB", decimos / 10)
        } else {
            format!("{},{} MB", decimos / 10, decimos % 10)
        }
    }
}

/// `AAAA-MM-DD` como `DD/MM/AAAA`; outro texto, como veio.
pub(crate) fn data_do_dia(dia: &str) -> String {
    match crate::formato::ler_dia(dia) {
        Some(d) => format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year()),
        None => dia.to_string(),
    }
}

/// `AAAA-MM-DD`.
pub(crate) fn ler_dia(dia: &str) -> Option<Date> {
    Date::parse(
        dia,
        time::macros::format_description!("[year]-[month]-[day]"),
    )
    .ok()
}

/// Ha' quanto tempo o negocio esta na etapa: `hoje`, `1 dia`, `12 dias`.
pub(crate) fn dias_na_etapa(dias: i64) -> String {
    match dias {
        ..=0 => t("negocio.hoje").into(),
        1 => t("negocio.um_dia").into(),
        n => t("negocio.n_dias").replace("{n}", &n.to_string()),
    }
}

/// Um tempo em segundos para ler: `menos de 1 h`, `5 h`, `1 dia`, `2,5 dias` (dias com uma casa, arredondada).
pub(crate) fn duracao(segundos: i64) -> String {
    const HORA: i64 = 3600;
    const DIA: i64 = 24 * HORA;
    let s = segundos.max(0);
    if s < HORA {
        return t("formato.menos_de_hora").into();
    }
    if s < DIA {
        return t("formato.horas").replace("{n}", &(s / HORA).to_string());
    }
    let decimos = (s * 10 + DIA / 2) / DIA;
    if decimos == 10 {
        return t("formato.um_dia").into();
    }
    let n = if decimos % 10 == 0 {
        (decimos / 10).to_string()
    } else {
        format!("{},{}", decimos / 10, decimos % 10)
    };
    t("formato.dias").replace("{n}", &n)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn duracao_em_horas_e_dias() {
        assert_eq!(duracao(-5), "menos de 1 h");
        assert_eq!(duracao(3599), "menos de 1 h");
        assert_eq!(duracao(3600), "1 h");
        assert_eq!(duracao(86_399), "23 h");
        assert_eq!(duracao(86_400), "1 dia");
        assert_eq!(duracao(86_400 + 4319), "1 dia"); // 1,04: arredonda para 1,0
        assert_eq!(duracao(86_400 + 4320), "1,1 dias"); // 1,05: o meio sobe
        assert_eq!(duracao(2 * 86_400), "2 dias");
        assert_eq!(duracao(5 * 86_400 / 2), "2,5 dias");
    }

    #[test]
    fn tamanho_de_arquivo_arredonda_para_cima() {
        assert_eq!(tamanho(0), "0 B");
        assert_eq!(tamanho(1023), "1023 B");
        assert_eq!(tamanho(1024), "1 KB");
        assert_eq!(tamanho(1025), "2 KB");
        assert_eq!(tamanho(1536 * 1024), "1,5 MB");
        assert_eq!(tamanho(10 * 1024 * 1024), "10 MB");
        assert_eq!(tamanho(10 * 1024 * 1024 + 1), "10,1 MB");
    }

    #[test]
    fn reais_com_milhar_e_centavos() {
        assert_eq!(reais(0), "R$ 0,00");
        assert_eq!(reais(5), "R$ 0,05");
        assert_eq!(reais(280_000), "R$ 2.800,00");
        assert_eq!(reais(123_456_789), "R$ 1.234.567,89");
        assert_eq!(reais(100_000), "R$ 1.000,00");
        assert_eq!(reais(99_999), "R$ 999,99");
    }

    #[test]
    fn o_valor_digitado_vira_centavos_e_o_ambiguo_e_recusado() {
        for (texto, esperado) in [
            ("", Some(0)),
            ("2800", Some(280_000)),
            ("2.800", Some(280_000)),
            ("2.800,5", Some(280_050)),
            ("2800,50", Some(280_050)),
            ("R$ 1.234.567,89", Some(123_456_789)),
            (" 15 ", Some(1_500)),
            // o ponto que nao separa milhar e' engano de digitacao: recusar e' melhor que gravar 100 vezes mais
            ("2.80", None),
            ("28.00,00", None),
            (".800", None),
            ("2800,505", None),
            ("-10", None),
            ("dez", None),
            ("1,2,3", None),
            ("99999999999999999999", None),
        ] {
            assert_eq!(ler_reais(texto), esperado, "{texto:?}");
        }
        assert_eq!(reais_para_editar(280_050), "2.800,50");
        assert_eq!(reais_para_editar(0), "");
        assert_eq!(
            ler_reais(&reais_para_editar(123_456_789)),
            Some(123_456_789)
        );
    }

    #[test]
    fn dia_e_dias_na_etapa() {
        assert_eq!(data_do_dia("2026-12-10"), "10/12/2026");
        assert_eq!(data_do_dia(""), "");
        assert_eq!(dias_na_etapa(0), "hoje");
        assert_eq!(dias_na_etapa(1), "1 dia");
        assert_eq!(dias_na_etapa(12), "12 dias");
    }

    #[test]
    fn a_data_sai_no_fuso_da_organizacao() {
        // 02:00 UTC do dia 1o ainda e' 31/12 em Brasilia: em UTC a tela diria o dia (e o ano) errado
        assert_eq!(data("2026-01-01T02:00:00Z", -180), "31/12/2025");
        assert_eq!(data("2026-01-01T02:00:00Z", 0), "01/01/2026");
        assert_eq!(hora("2026-11-26T01:30:00Z", 0), "1h30");
        assert_eq!(data("nao e' data", -180), "nao e' data");
        assert_eq!(hora("nao e' data", -180), "nao e' data");
    }

    #[test]
    fn o_dia_e_a_hora_saem_no_fuso_da_organizacao() {
        use time::macros::date;
        // 01:30 UTC do dia 26 ainda e' dia 25 em Brasilia
        assert_eq!(
            dia_local("2026-11-26T01:30:00Z", -180),
            Some(date!(2026 - 11 - 25))
        );
        assert_eq!(dia_local("nao e' data", -180), None);
        assert_eq!(hora("2026-11-26T01:30:00Z", -180), "22h30");
        assert_eq!(hora("2026-11-26T13:05:00Z", -180), "10h05");
    }

    #[test]
    fn o_dia_se_chama_hoje_ontem_ou_pela_data() {
        use time::macros::date;
        let hoje = date!(2026 - 11 - 26);
        assert_eq!(nome_do_dia(Some(hoje), hoje), "Hoje");
        assert_eq!(nome_do_dia(Some(date!(2026 - 11 - 25)), hoje), "Ontem");
        assert_eq!(
            nome_do_dia(Some(date!(2026 - 11 - 24)), hoje),
            "24 de novembro"
        );
        assert_eq!(
            nome_do_dia(Some(date!(2026 - 01 - 03)), hoje),
            "3 de janeiro"
        );
        assert_eq!(
            nome_do_dia(Some(date!(2025 - 12 - 31)), hoje),
            "31 de dezembro de 2025"
        );
        assert_eq!(
            nome_do_dia(Some(date!(2025 - 12 - 31)), date!(2026 - 01 - 01)),
            "Ontem",
            "virada do ano"
        );
        assert_eq!(nome_do_dia(None, hoje), "Sem data");
    }

    #[test]
    fn por_dia_junta_os_seguidos_do_mesmo_dia_no_fuso() {
        let itens = vec![
            "2026-11-26T15:00:00Z",
            "2026-11-26T04:00:00Z",
            // 02:00 UTC = 23h do dia 25 em Brasilia: vai para o 25
            "2026-11-26T02:00:00Z",
            "2026-11-25T12:00:00Z",
            "2026-11-20T12:00:00Z",
        ];
        let g = por_dia(itens, |s| s, -180);
        let tamanhos: Vec<usize> = g.iter().map(|(_, v)| v.len()).collect();
        assert_eq!(tamanhos, [2, 2, 1]);
        assert_eq!(g[1].1, ["2026-11-26T02:00:00Z", "2026-11-25T12:00:00Z"]);
        assert!(por_dia(Vec::<&str>::new(), |s| s, -180).is_empty());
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
    fn cada_estagio_tem_a_sua_cor_e_o_css_a_define() {
        let css = include_str!("../assets/app.css");
        let todos = [
            Estagio::Interessado,
            Estagio::EmNegociacao,
            Estagio::Cliente,
            Estagio::Inativo,
        ];
        let cores: std::collections::BTreeSet<&str> =
            todos.iter().map(|e| cor_do_estagio(*e)).collect();
        assert_eq!(cores.len(), todos.len());
        for c in cores {
            let regra = css
                .split(&format!(
                    "
.{c}{{"
                ))
                .nth(1)
                .and_then(|r| r.split('}').next())
                .unwrap_or_else(|| panic!("app.css sem a regra .{c}"));
            for papel in ["--est:", "--faixa:", "--faixa-fim:"] {
                assert!(regra.contains(papel), ".{c} sem {papel}");
            }
        }
        for n in 1..=CATEGORIAS {
            assert!(
                css.contains(&format!(
                    ".c{n}{{--cat:var(--categoria-{n});--cat-suave:var(--categoria-{n}-suave)}}"
                )),
                "c{n}"
            );
        }
    }

    #[test]
    fn categoria_fica_entre_1_e_8_e_vizinhos_tem_cores_diferentes() {
        for n in [-9_i64, -1, 0, 1, 7, 8, 9, 1_000_003, i64::MAX, i64::MIN] {
            let c = categoria(n);
            assert!((1..=CATEGORIAS).contains(&c), "{n} -> {c}");
            assert_eq!(categoria(n), c, "a mesma pessoa, a mesma cor");
        }
        for n in 0..64_i64 {
            assert_ne!(categoria(n), categoria(n + 1), "{n} e {}", n + 1);
        }
        let todas: std::collections::BTreeSet<u8> = (0..8).map(categoria).collect();
        assert_eq!(todas.len(), usize::from(CATEGORIAS), "as 8 cores aparecem");
        assert_eq!(classe_da_categoria(1), "c2");
        assert_eq!(classe_da_categoria(8), "c1");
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
