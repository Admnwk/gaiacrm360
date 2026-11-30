// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Datas: o banco guarda UTC em texto ISO-8601 com `Z`, que ordena como texto.

use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::{Date, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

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

/// Data `AAAA-MM-DD`.
pub fn ler_data(texto: &str) -> Option<Date> {
    Date::parse(texto, format_description!("[year]-[month]-[day]")).ok()
}

/// A data como `AAAA-MM-DD`.
pub fn data_texto(d: Date) -> String {
    d.format(format_description!("[year]-[month]-[day]"))
        .unwrap_or_default()
}
