// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os icones da interface. Os desenhos sao do Lucide (<https://lucide.dev>, licenca ISC; os que vem do Feather, MIT:
//! os dois textos estao no `NOTICE`), versao 1.84.0, copiados sem mudar. Cada nome diz em que tela ou grupo o icone
//! aparece; o arquivo de origem vai na documentacao da variante.

use dioxus::prelude::*;

/// Um icone pelo papel dele na interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NomeIcone {
    /// Hoje (tarefas do dia): `calendar-check`.
    Hoje,
    /// Pessoas: `users`.
    Pessoas,
    /// Entradas (fila de leads): `inbox`.
    Entradas,
    /// Funil: `funnel`.
    Funil,
    /// Painel (os numeros do periodo): `chart-column`.
    Painel,
    /// Configuracoes (engrenagem): `settings`.
    Configuracoes,
    /// Buscar: `search`.
    Buscar,
    /// Criar novo: `plus`.
    Mais,
    /// O usuario logado: `circle-user`.
    Usuario,
    /// Recolher a barra lateral: `panel-left-close`.
    Recolher,
    /// Equipe e usuarios: `user-cog`.
    Equipe,
    /// Dados: importar, campos, backup: `database`.
    Dados,
    /// Captura: canais, avisos e consulta externa: `plug`.
    Captura,
    /// Privacidade (LGPD): `shield-check`.
    Privacidade,
    /// Auditoria (trilha): `scroll-text`.
    Auditoria,
    /// Minhas preferencias: `sliders-horizontal`.
    Preferencias,
    /// Atrasada (numero do Hoje): `circle-alert`.
    Atrasada,
    /// Negocio parado (numero do Hoje): `clock`.
    Parado,
    /// Interessado novo (numero do Hoje): `flame`.
    Novo,
    /// Ligar: `phone`.
    Ligacao,
    /// Conversa pelo WhatsApp: `message-circle`.
    Whatsapp,
    /// E-mail: `mail`.
    Email,
    /// Visita: `map-pin`.
    Visita,
    /// Reuniao: `calendar-days`.
    Reuniao,
    /// Anotar: `sticky-note`.
    Nota,
}

impl NomeIcone {
    /// Todos, para o teste conferir cada desenho.
    #[cfg(test)]
    pub(crate) const TODOS: [NomeIcone; 25] = [
        NomeIcone::Hoje,
        NomeIcone::Pessoas,
        NomeIcone::Entradas,
        NomeIcone::Funil,
        NomeIcone::Painel,
        NomeIcone::Configuracoes,
        NomeIcone::Buscar,
        NomeIcone::Mais,
        NomeIcone::Usuario,
        NomeIcone::Recolher,
        NomeIcone::Equipe,
        NomeIcone::Dados,
        NomeIcone::Captura,
        NomeIcone::Privacidade,
        NomeIcone::Auditoria,
        NomeIcone::Preferencias,
        NomeIcone::Atrasada,
        NomeIcone::Parado,
        NomeIcone::Novo,
        NomeIcone::Ligacao,
        NomeIcone::Whatsapp,
        NomeIcone::Email,
        NomeIcone::Visita,
        NomeIcone::Reuniao,
        NomeIcone::Nota,
    ];

    /// O miolo do svg (24x24, traco de 2, sem preenchimento).
    fn desenho(self) -> &'static str {
        match self {
            NomeIcone::Hoje => {
                r#"<path d="M8 2v3"/><path d="M16 2v3"/><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h18"/><path d="m9 15 2 2 4-4"/>"#
            }
            NomeIcone::Pessoas => {
                r#"<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><path d="M16 3.128a4 4 0 0 1 0 7.744"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><circle cx="9" cy="7" r="4"/>"#
            }
            NomeIcone::Entradas => {
                r#"<polyline points="22 12 16 12 14 15 10 15 8 12 2 12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/>"#
            }
            NomeIcone::Funil => {
                r#"<path d="M10 20a1 1 0 0 0 .553.895l2 1A1 1 0 0 0 14 21v-7a2 2 0 0 1 .517-1.341L21.74 4.67A1 1 0 0 0 21 3H3a1 1 0 0 0-.742 1.67l7.225 7.989A2 2 0 0 1 10 14z"/>"#
            }
            NomeIcone::Painel => {
                r#"<path d="M3 3v16a2 2 0 0 0 2 2h16"/><path d="M18 17V9"/><path d="M13 17V5"/><path d="M8 17v-3"/>"#
            }
            NomeIcone::Configuracoes => {
                r#"<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/>"#
            }
            NomeIcone::Buscar => r#"<path d="m21 21-4.34-4.34"/><circle cx="11" cy="11" r="8"/>"#,
            NomeIcone::Mais => r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#,
            NomeIcone::Usuario => {
                r#"<circle cx="12" cy="12" r="10"/><circle cx="12" cy="10" r="3"/><path d="M7 20.662V19a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v1.662"/>"#
            }
            NomeIcone::Recolher => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/><path d="m16 15-3-3 3-3"/>"#
            }
            NomeIcone::Equipe => {
                r#"<path d="M10 15H6a4 4 0 0 0-4 4v2"/><path d="m14.305 16.53.923-.382"/><path d="m15.228 13.852-.923-.383"/><path d="m16.852 12.228-.383-.923"/><path d="m16.852 17.772-.383.924"/><path d="m19.148 12.228.383-.923"/><path d="m19.53 18.696-.382-.924"/><path d="m20.772 13.852.924-.383"/><path d="m20.772 16.148.924.383"/><circle cx="18" cy="15" r="3"/><circle cx="9" cy="7" r="4"/>"#
            }
            NomeIcone::Dados => {
                r#"<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5V19A9 3 0 0 0 21 19V5"/><path d="M3 12A9 3 0 0 0 21 12"/>"#
            }
            NomeIcone::Captura => {
                r#"<path d="M12 22v-5"/><path d="M15 8V2"/><path d="M17 8a1 1 0 0 1 1 1v4a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V9a1 1 0 0 1 1-1z"/><path d="M9 8V2"/>"#
            }
            NomeIcone::Privacidade => {
                r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/>"#
            }
            NomeIcone::Auditoria => {
                r#"<path d="M15 12h-5"/><path d="M15 8h-5"/><path d="M19 17V5a2 2 0 0 0-2-2H4"/><path d="M8 21h12a2 2 0 0 0 2-2v-1a1 1 0 0 0-1-1H11a1 1 0 0 0-1 1v1a2 2 0 1 1-4 0V5a2 2 0 1 0-4 0v2a1 1 0 0 0 1 1h3"/>"#
            }
            NomeIcone::Preferencias => {
                r#"<path d="M10 5H3"/><path d="M12 19H3"/><path d="M14 3v4"/><path d="M16 17v4"/><path d="M21 12h-9"/><path d="M21 19h-5"/><path d="M21 5h-7"/><path d="M8 10v4"/><path d="M8 12H3"/>"#
            }
            NomeIcone::Atrasada => {
                r#"<circle cx="12" cy="12" r="10"/><line x1="12" x2="12" y1="8" y2="12"/><line x1="12" x2="12.01" y1="16" y2="16"/>"#
            }
            NomeIcone::Parado => r#"<circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/>"#,
            NomeIcone::Novo => {
                r#"<path d="M12 3q1 4 4 6.5t3 5.5a1 1 0 0 1-14 0 5 5 0 0 1 1-3 1 1 0 0 0 5 0c0-2-1.5-3-1.5-5q0-2 2.5-4"/>"#
            }
            NomeIcone::Ligacao => {
                r#"<path d="M13.832 16.568a1 1 0 0 0 1.213-.303l.355-.465A2 2 0 0 1 17 15h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2A18 18 0 0 1 2 4a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v3a2 2 0 0 1-.8 1.6l-.468.351a1 1 0 0 0-.292 1.233 14 14 0 0 0 6.392 6.384"/>"#
            }
            NomeIcone::Whatsapp => {
                r#"<path d="M2.992 16.342a2 2 0 0 1 .094 1.167l-1.065 3.29a1 1 0 0 0 1.236 1.168l3.413-.998a2 2 0 0 1 1.099.092 10 10 0 1 0-4.777-4.719"/>"#
            }
            NomeIcone::Email => {
                r#"<path d="m22 7-8.991 5.727a2 2 0 0 1-2.009 0L2 7"/><rect x="2" y="4" width="20" height="16" rx="2"/>"#
            }
            NomeIcone::Visita => {
                r#"<path d="M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0"/><circle cx="12" cy="10" r="3"/>"#
            }
            NomeIcone::Reuniao => {
                r#"<path d="M8 2v3"/><path d="M16 2v3"/><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h18"/><path d="M8 13h.01"/><path d="M12 13h.01"/><path d="M16 13h.01"/><path d="M8 17h.01"/><path d="M12 17h.01"/><path d="M16 17h.01"/>"#
            }
            NomeIcone::Nota => {
                r#"<path d="M21 9a2.4 2.4 0 0 0-.706-1.706l-3.588-3.588A2.4 2.4 0 0 0 15 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2z"/><path d="M15 3v5a1 1 0 0 0 1 1h5"/>"#
            }
        }
    }
}

/// O icone em linha com o texto: herda a cor do texto e nao e' lido pelo leitor de tela (quem da' o nome e' o texto
/// ou o `title` do botao).
#[component]
pub(crate) fn Icone(nome: NomeIcone) -> Element {
    rsx! {
        svg {
            class: "icone",
            width: "24",
            height: "24",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "2",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            "focusable": "false",
            // o desenho e' constante deste arquivo, conferido pelo teste abaixo: so' elementos de forma, sem script,
            // sem evento e sem link
            dangerous_inner_html: nome.desenho(),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const FORMAS: [&str; 6] = ["path", "circle", "ellipse", "rect", "line", "polyline"];

    #[test]
    fn todo_icone_tem_desenho() {
        for nome in NomeIcone::TODOS {
            let d = nome.desenho();
            assert!(!d.trim().is_empty(), "{nome:?} sem desenho");
            let minusculo = d.to_ascii_lowercase();
            assert!(!minusculo.contains("<script"), "{nome:?}");
            assert!(!minusculo.contains("href"), "{nome:?}");
            for elemento in d.split('<').skip(1) {
                let tag: String = elemento
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                assert!(FORMAS.contains(&tag.as_str()), "{nome:?}: <{tag}>");
                for atributo in elemento.split_whitespace().skip(1) {
                    let nome_atr = atributo.split('=').next().unwrap_or("");
                    assert!(
                        !nome_atr.to_ascii_lowercase().starts_with("on"),
                        "{nome:?}: atributo de evento {nome_atr}"
                    );
                }
            }
        }
    }
}
