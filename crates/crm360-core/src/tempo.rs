// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Datas: o banco guarda UTC em texto ISO-8601 com `Z`, que ordena como texto.

use time::format_description::well_known::Rfc3339;
use time::format_description::BorrowedFormatItem;
use time::macros::format_description;
use time::{Date, Duration, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use crate::erro::{Erro, Problema, Resultado};

/// Agora, em UTC.
pub fn agora() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// Agora, no formato do banco.
pub fn agora_texto() -> String {
    texto(agora())
}

/// O instante no formato do banco: `2026-11-26T14:05:00Z` (segundos, sem fracao).
pub fn texto(t: OffsetDateTime) -> String {
    let t = t.to_offset(UtcOffset::UTC);
    t.replace_nanosecond(0)
        .unwrap_or(t)
        .format(&Rfc3339)
        .unwrap_or_default()
}

/// Quanto o relogio do servidor pode voltar sem que uma espera gravada antes pareca absurda.
const FOLGA_DO_RELOGIO: Duration = Duration::hours(1);

/// A hora mais distante que uma espera de no maximo `espera`, gravada ate' agora, pode ter. Passou dela, foi gravada com o
/// relogio adiantado: quem espera por ela esperaria ate' aquele dia.
pub(crate) fn teto_da_espera(agora: OffsetDateTime, espera: Duration) -> String {
    texto(agora + espera + FOLGA_DO_RELOGIO)
}

/// O instante gravado, ou `None` se o texto nao for uma data do banco.
pub fn ler(texto: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(texto, &Rfc3339).ok()
}

/// A data no fuso dado.
pub fn data_local(t: OffsetDateTime, fuso: UtcOffset) -> Date {
    t.to_offset(fuso).date()
}

/// O comeco do dia local `dia`, como instante do banco (UTC).
pub fn inicio_do_dia(dia: Date, fuso: UtcOffset) -> String {
    texto(PrimitiveDateTime::new(dia, Time::MIDNIGHT).assume_offset(fuso))
}

/// Data `AAAA-MM-DD` gravada.
pub fn ler_data(texto: &str) -> Option<Date> {
    Date::parse(texto, format_description!("[year]-[month]-[day]")).ok()
}

/// Os anos que valem numa data digitada (a empresa mais antiga, a previsao mais distante). Fora deles e' erro de
/// digitacao, e somar um dia ou trocar o fuso no fim do calendario derruba a conta.
const ANOS: std::ops::RangeInclusive<i32> = 1500..=2999;

/// Data `AAAA-MM-DD` que alguem digitou, de 1500 a 2999. A gravada antes desta regra se le com [`ler_data`].
pub(crate) fn data_digitada(texto: &str) -> Option<Date> {
    digitada_em(texto, format_description!("[year]-[month]-[day]"))
}

/// Data `DD/MM/AAAA`, de 1500 a 2999.
pub(crate) fn data_digitada_br(texto: &str) -> Option<Date> {
    digitada_em(texto, format_description!("[day]/[month]/[year]"))
}

fn digitada_em(texto: &str, formato: &[BorrowedFormatItem<'_>]) -> Option<Date> {
    Date::parse(texto, formato)
        .ok()
        .filter(|d| ANOS.contains(&d.year()))
}

/// A data como `AAAA-MM-DD`.
pub fn data_texto(d: Date) -> String {
    d.format(format_description!("[year]-[month]-[day]"))
        .unwrap_or_default()
}

/// Um filtro "de/ate" em dias da organizacao, como os instantes do banco `[inicio, fim)`: do comeco do dia `de` ao
/// comeco do dia seguinte a `ate`. Vazio = sem limite daquele lado. `de` e `ate` sao `(campo, texto)`; data que nao
/// le da' `invalida` no campo, e `ate` antes de `de` da' `invertido` no campo do `ate`.
pub(crate) fn intervalo_de_dias(
    de: (&str, &str),
    ate: (&str, &str),
    codigos: (&'static str, &'static str),
    fuso: UtcOffset,
) -> Resultado<(Option<String>, Option<String>)> {
    let (invalida, invertido) = codigos;
    let mut problemas = Vec::new();
    let mut ler_dia = |(campo, texto): (&str, &str)| {
        let t = texto.trim();
        if t.is_empty() {
            return None;
        }
        let d = data_digitada(t);
        if d.is_none() {
            problemas.push(Problema::novo(campo, invalida));
        }
        d
    };
    let (d1, d2) = (ler_dia(de), ler_dia(ate));
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    if let (Some(a), Some(b)) = (d1, d2) {
        if b < a {
            return Err(Erro::campo(ate.0, invertido));
        }
    }
    Ok((
        d1.map(|d| inicio_do_dia(d, fuso)),
        d2.map(|d| inicio_do_dia(d + Duration::days(1), fuso)),
    ))
}
