// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O arquivo escolhido num campo `type=file`, do mesmo jeito em todo lugar: no navegador e no computador pelo evento,
//! no aplicativo pela pagina (la' o evento chega sem o arquivo: `plataforma::ARQUIVO_PELA_PAGINA`).

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use dioxus::prelude::*;

use crate::plataforma;

/// O que veio do campo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Escolhido {
    /// Nada escolhido (a pessoa desistiu do seletor).
    Nenhum,
    /// Passou do teto: nao foi lido.
    Grande { bytes: u64 },
    /// O nome e o conteudo em base64.
    Lido { nome: String, conteudo: String },
    /// O arquivo nao pode ser lido.
    NaoLeu,
}

/// O que a pagina do aplicativo devolveu, no mesmo formato do evento.
pub(crate) fn da_pagina(a: Option<plataforma::ArquivoDaPagina>, teto: i64) -> Escolhido {
    let Some(a) = a else {
        return Escolhido::Nenhum;
    };
    if teto > 0 && a.bytes > teto as u64 {
        return Escolhido::Grande { bytes: a.bytes };
    }
    match a.conteudo {
        Some(conteudo) => Escolhido::Lido {
            nome: a.nome,
            conteudo,
        },
        None => Escolhido::NaoLeu,
    }
}

/// O arquivo do campo `id` (o do evento `ev`). `teto` em bytes; 0 = sem teto conhecido (o servidor decide).
pub(crate) async fn escolhido(ev: FormEvent, id: &str, teto: i64) -> Escolhido {
    if plataforma::ARQUIVO_PELA_PAGINA {
        return da_pagina(plataforma::arquivo_do_campo(id, teto).await, teto);
    }
    let Some(f) = ev.files().into_iter().next() else {
        return Escolhido::Nenhum;
    };
    if teto > 0 && f.size() > teto as u64 {
        return Escolhido::Grande { bytes: f.size() };
    }
    match f.read_bytes().await {
        Ok(b) => Escolhido::Lido {
            nome: f.name(),
            conteudo: BASE64.encode(&b),
        },
        Err(_) => Escolhido::NaoLeu,
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::plataforma::ArquivoDaPagina;

    fn a(bytes: u64, conteudo: Option<&str>) -> Option<ArquivoDaPagina> {
        Some(ArquivoDaPagina {
            nome: "rg.pdf".into(),
            bytes,
            conteudo: conteudo.map(str::to_string),
        })
    }

    #[test]
    fn o_arquivo_da_pagina_vira_o_mesmo_que_o_do_evento() {
        assert_eq!(da_pagina(None, 10), Escolhido::Nenhum);
        assert_eq!(da_pagina(a(11, None), 10), Escolhido::Grande { bytes: 11 });
        assert_eq!(
            da_pagina(a(11, Some("QUJD")), 10),
            Escolhido::Grande { bytes: 11 },
            "o teto vale mesmo se a pagina leu"
        );
        assert_eq!(
            da_pagina(a(10, Some("QUJD")), 10),
            Escolhido::Lido {
                nome: "rg.pdf".into(),
                conteudo: "QUJD".into()
            }
        );
        assert_eq!(
            da_pagina(a(99, Some("QUJD")), 0),
            Escolhido::Lido {
                nome: "rg.pdf".into(),
                conteudo: "QUJD".into()
            },
            "sem teto, o servidor decide"
        );
        assert_eq!(da_pagina(a(5, None), 10), Escolhido::NaoLeu);
    }
}
