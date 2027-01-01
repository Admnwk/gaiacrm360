// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O segredo que o servidor mostra uma vez so' (canal de entrada e destino de aviso). Mora acima das telas: a resposta
//! que chega depois de a pessoa sair dali nao se perde, e o segredo fica ate' ela dizer que anotou.

use std::collections::BTreeMap;

use dioxus::prelude::*;

use crate::formato::{data, hora};
use crate::textos::t;
use crate::use_eu;

/// De quem e' o segredo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Dono {
    /// O canal de entrada.
    Canal(i64),
    /// O destino de aviso.
    Destino(i64),
}

/// Um segredo esperando a pessoa anotar.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SegredoNovo {
    pub(crate) nome: String,
    pub(crate) segredo: String,
    /// Ate' quando vale o anterior; `None` = o canal ou o destino acabou de nascer.
    pub(crate) anterior_ate: Option<String>,
}

/// Os segredos que ninguem anotou ainda.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Segredos(pub(crate) BTreeMap<Dono, SegredoNovo>);

impl Segredos {
    /// Os de quem acabou de nascer (`canais` ou os destinos): aparecem no cartao de criar.
    pub(crate) fn recentes(&self, canais: bool) -> Vec<(Dono, SegredoNovo)> {
        self.0
            .iter()
            .filter(|(d, s)| matches!(d, Dono::Canal(_)) == canais && s.anterior_ate.is_none())
            .map(|(d, s)| (*d, s.clone()))
            .collect()
    }

    /// O segredo que se girou em `dono`.
    pub(crate) fn girado(&self, dono: Dono) -> Option<SegredoNovo> {
        self.0
            .get(&dono)
            .filter(|s| s.anterior_ate.is_some())
            .cloned()
    }
}

/// O segredo na tela, ate' o "Ja' anotei".
#[component]
pub(crate) fn Segredo(dono: Dono, s: SegredoNovo) -> Element {
    let eu = use_eu();
    let mut segredos = use_context::<Signal<Segredos>>();
    let (titulo, uma_vez, anterior) = match dono {
        Dono::Canal(_) => (
            t("canais.segredo_de"),
            t("canais.segredo_uma_vez"),
            t("canais.anterior_ate"),
        ),
        Dono::Destino(_) => (
            t("avisos.segredo_de"),
            t("avisos.segredo_uma_vez"),
            t("avisos.anterior_ate"),
        ),
    };
    rsx! {
        div { class: "aviso segredo", id: "segredo-mostrado", role: "status",
            div {
                b { {titulo.replace("{nome}", &s.nome)} }
                code { class: "copiar", "data-segredo": "1", "{s.segredo}" }
                div { {uma_vez} }
                if let Some(a) = s.anterior_ate.clone() {
                    div { {anterior.replace("{quando}", &format!("{} {}", data(&a, eu.fuso_minutos), hora(&a, eu.fuso_minutos)))} }
                }
                div { class: "acoes", style: "margin-top:8px",
                    button {
                        class: "botao pequeno",
                        "data-segredo-anotado": "1",
                        onclick: move |_| {
                            segredos.write().0.remove(&dono);
                        },
                        {t("segredo.ja_anotei")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_recem_criado_e_o_girado_aparecem_cada_um_no_seu_lugar() {
        let s = |ate: Option<&str>| SegredoNovo {
            nome: "Loja".into(),
            segredo: "abc".into(),
            anterior_ate: ate.map(Into::into),
        };
        let v = Segredos(BTreeMap::from([
            (Dono::Canal(1), s(None)),
            (Dono::Canal(2), s(Some("2027-01-01T00:00:00Z"))),
            (Dono::Destino(1), s(None)),
        ]));
        let donos = |canais| -> Vec<Dono> { v.recentes(canais).iter().map(|x| x.0).collect() };
        assert_eq!(donos(true), [Dono::Canal(1)]);
        assert_eq!(donos(false), [Dono::Destino(1)]);
        assert!(v.girado(Dono::Canal(2)).is_some());
        assert!(v.girado(Dono::Canal(1)).is_none());
        assert!(v.girado(Dono::Destino(2)).is_none());
    }
}
