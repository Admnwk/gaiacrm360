// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A faixa "Atencao agora" no topo do negocio e da ficha: o que pede cuidado, o mais urgente primeiro, e para onde
//! ir resolver. A regra e' do servidor (`/negocios/{id}/atencao`, `/pessoas/{id}/atencao`); aqui so' o texto e o
//! destino de cada aviso.

use crm360_tipos::atencao::{Atencao, AvisoAtencao, MotivoAtencao};
use dioxus::prelude::*;

use crate::formato::{dias_na_etapa, dias_sem_contato};
use crate::icones::{Icone, NomeIcone};
use crate::textos::t;
use crate::Rota;

/// Em que tela a faixa esta'.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Onde {
    /// No negocio, da pessoa `pessoa_id`.
    Negocio {
        /// A pessoa do negocio (o aviso de contato abre a ficha dela).
        pessoa_id: i64,
    },
    /// Na ficha.
    Ficha,
}

/// Para onde o aviso leva.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Destino {
    /// Outra tela.
    Tela(Rota),
    /// Um bloco desta tela (o id dele).
    Bloco(&'static str),
    /// Nenhum: o aviso e' so' o recado.
    Nenhum,
}

/// O texto do aviso.
pub(crate) fn texto(a: &AvisoAtencao) -> String {
    let n = a.quantidade.to_string();
    let quando = dias_sem_contato(Some(a.dias.unwrap_or(0)));
    match (a.motivo, a.quantidade) {
        (MotivoAtencao::TarefaAtrasada, 1) => t("atencao.tarefa_uma").replace("{quando}", &quando),
        (MotivoAtencao::TarefaAtrasada, _) => t("atencao.tarefa_n")
            .replace("{n}", &n)
            .replace("{quando}", &quando),
        (MotivoAtencao::PrevisaoVencida, 1) => {
            t("atencao.previsao_uma").replace("{quando}", &quando)
        }
        (MotivoAtencao::PrevisaoVencida, _) => t("atencao.previsao_n").replace("{n}", &n),
        (MotivoAtencao::Parado, 1) => {
            t("atencao.parado_um").replace("{dias}", &dias_na_etapa(a.dias.unwrap_or(0)))
        }
        (MotivoAtencao::Parado, _) => t("atencao.parado_n").replace("{n}", &n),
        (MotivoAtencao::SemContato, _) => match a.dias {
            Some(_) => t("atencao.sem_contato").replace("{quando}", &quando),
            None => t("atencao.nunca_contato").into(),
        },
    }
}

/// Para onde o aviso leva, na tela `onde`.
pub(crate) fn destino(a: &AvisoAtencao, onde: Onde) -> Destino {
    match (a.motivo, onde) {
        (MotivoAtencao::TarefaAtrasada, Onde::Negocio { .. }) => {
            Destino::Bloco("tarefas-do-negocio")
        }
        (MotivoAtencao::TarefaAtrasada, Onde::Ficha) => Destino::Bloco("tarefas-da-pessoa"),
        (MotivoAtencao::Parado, Onde::Negocio { .. }) => Destino::Bloco("andamento"),
        (MotivoAtencao::PrevisaoVencida, Onde::Negocio { .. }) => Destino::Nenhum,
        (MotivoAtencao::PrevisaoVencida | MotivoAtencao::Parado, Onde::Ficha) => match a.negocio_id
        {
            Some(id) => Destino::Tela(Rota::Negocio { id }),
            None => Destino::Bloco("negocios-da-pessoa"),
        },
        (MotivoAtencao::SemContato, Onde::Negocio { pessoa_id }) => {
            Destino::Tela(Rota::Ficha { id: pessoa_id })
        }
        (MotivoAtencao::SemContato, Onde::Ficha) => Destino::Nenhum,
    }
}

/// O tom do aviso: o que ja' venceu e' perigo; o que esfria, atencao.
fn tom(m: MotivoAtencao) -> &'static str {
    match m {
        MotivoAtencao::TarefaAtrasada | MotivoAtencao::PrevisaoVencida => "perigo",
        MotivoAtencao::Parado | MotivoAtencao::SemContato => "atencao",
    }
}

/// A faixa; sem aviso, nada aparece.
#[component]
pub(crate) fn FaixaAtencao(atencao: Atencao, onde: Onde) -> Element {
    if atencao.avisos.is_empty() {
        return rsx! {};
    }
    rsx! {
        section { class: "cartao atencao-agora", id: "atencao-agora", "aria-labelledby": "atencao-titulo",
            h2 { class: "titulo-atencao", id: "atencao-titulo",
                Icone { nome: NomeIcone::Atrasada }
                {t("atencao.titulo")}
            }
            ul { class: "avisos-atencao",
                for a in atencao.avisos {
                    li { key: "{a.motivo.codigo()}", class: "aviso-atencao tom-{tom(a.motivo)}", "data-motivo": a.motivo.codigo(),
                        match destino(&a, onde) {
                            Destino::Tela(rota) => rsx! { Link { class: "link", to: rota, {texto(&a)} } },
                            Destino::Bloco(alvo) => rsx! {
                                button { class: "link", r#type: "button", onclick: move |_| crate::focar(alvo), {texto(&a)} }
                            },
                            Destino::Nenhum => rsx! { span { {texto(&a)} } },
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn aviso(
        motivo: MotivoAtencao,
        quantidade: i64,
        dias: Option<i64>,
        negocio_id: Option<i64>,
    ) -> AvisoAtencao {
        AvisoAtencao {
            motivo,
            quantidade,
            dias,
            negocio_id,
        }
    }

    #[test]
    fn o_texto_de_cada_aviso() {
        use MotivoAtencao::*;
        assert_eq!(
            texto(&aviso(TarefaAtrasada, 1, Some(0), None)),
            "Tarefa atrasada: venceu hoje"
        );
        assert_eq!(
            texto(&aviso(TarefaAtrasada, 3, Some(12), None)),
            "3 tarefas atrasadas: a mais antiga venceu há 12 dias"
        );
        assert_eq!(
            texto(&aviso(PrevisaoVencida, 1, Some(1), Some(5))),
            "Previsão de fechamento venceu ontem"
        );
        assert_eq!(
            texto(&aviso(PrevisaoVencida, 2, Some(30), None)),
            "2 negócios com a previsão de fechamento vencida"
        );
        assert_eq!(
            texto(&aviso(Parado, 1, Some(15), Some(5))),
            "Parado na etapa há 15 dias"
        );
        assert_eq!(
            texto(&aviso(Parado, 2, Some(40), None)),
            "2 negócios parados na etapa"
        );
        assert_eq!(
            texto(&aviso(SemContato, 1, Some(41), None)),
            "Último contato há 41 dias"
        );
        assert_eq!(
            texto(&aviso(SemContato, 1, None, None)),
            "Nenhum contato desde o cadastro"
        );
    }

    #[test]
    fn no_negocio_cada_aviso_leva_ao_bloco_ou_a_ficha() {
        use MotivoAtencao::*;
        let onde = Onde::Negocio { pessoa_id: 7 };
        assert_eq!(
            destino(&aviso(TarefaAtrasada, 1, Some(1), None), onde),
            Destino::Bloco("tarefas-do-negocio")
        );
        assert_eq!(
            destino(&aviso(Parado, 1, Some(9), Some(3)), onde),
            Destino::Bloco("andamento")
        );
        assert_eq!(
            destino(&aviso(PrevisaoVencida, 1, Some(9), Some(3)), onde),
            Destino::Nenhum
        );
        assert_eq!(
            destino(&aviso(SemContato, 1, None, None), onde),
            Destino::Tela(Rota::Ficha { id: 7 })
        );
    }

    #[test]
    fn na_ficha_o_negocio_unico_abre_e_varios_levam_a_lista() {
        use MotivoAtencao::*;
        let f = Onde::Ficha;
        assert_eq!(
            destino(&aviso(TarefaAtrasada, 2, Some(1), None), f),
            Destino::Bloco("tarefas-da-pessoa")
        );
        assert_eq!(
            destino(&aviso(Parado, 1, Some(9), Some(3)), f),
            Destino::Tela(Rota::Negocio { id: 3 })
        );
        assert_eq!(
            destino(&aviso(PrevisaoVencida, 1, Some(9), Some(4)), f),
            Destino::Tela(Rota::Negocio { id: 4 })
        );
        assert_eq!(
            destino(&aviso(Parado, 2, Some(9), None), f),
            Destino::Bloco("negocios-da-pessoa")
        );
        assert_eq!(
            destino(&aviso(PrevisaoVencida, 2, Some(9), None), f),
            Destino::Bloco("negocios-da-pessoa")
        );
        assert_eq!(
            destino(&aviso(SemContato, 1, Some(40), None), f),
            Destino::Nenhum
        );
    }
}
