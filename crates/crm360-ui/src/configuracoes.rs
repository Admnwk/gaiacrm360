// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Configuracoes: toda tela de administracao num lugar so', em grupos. Cada item tem UMA permissao-porta; o grupo
//! aparece quando o perfil tem a porta de ao menos um item. As telas continuam no mesmo endereco e cada uma segue
//! recusando quem nao pode (a porta aqui so' decide o que o menu mostra).

use crm360_tipos::acesso::{Perfil, Permissao};
use dioxus::prelude::*;

use crate::icones::{Icone, NomeIcone};
use crate::preferencias::Preferencias;
use crate::textos::t;
use crate::{use_eu, Rota};

/// Um grupo do menu de Configuracoes, na ordem em que aparece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grupo {
    /// Tema e a propria senha: todo perfil.
    Preferencias,
    /// Usuarios, o uso pela rede e o fuso horario.
    Equipe,
    /// Importar, campos customizados e backup.
    Dados,
    /// Etapas e motivos de perda e os modelos de mensagem do WhatsApp.
    Funil,
    /// Canais de entrada, avisos para outro sistema, consulta de CNPJ/CEP e o servidor de e-mail.
    Captura,
    /// Finalidades, pedidos do titular e incidentes.
    Privacidade,
    /// A trilha de acesso.
    Auditoria,
}

const GRUPOS: [Grupo; 7] = [
    Grupo::Preferencias,
    Grupo::Equipe,
    Grupo::Dados,
    Grupo::Funil,
    Grupo::Captura,
    Grupo::Privacidade,
    Grupo::Auditoria,
];

impl Grupo {
    fn texto(self) -> &'static str {
        match self {
            Grupo::Preferencias => t("cfg.grupo.preferencias"),
            Grupo::Equipe => t("cfg.grupo.equipe"),
            Grupo::Dados => t("cfg.grupo.dados"),
            Grupo::Funil => t("cfg.grupo.funil"),
            Grupo::Captura => t("cfg.grupo.captura"),
            Grupo::Privacidade => t("cfg.grupo.privacidade"),
            Grupo::Auditoria => t("cfg.grupo.auditoria"),
        }
    }

    fn icone(self) -> NomeIcone {
        match self {
            Grupo::Preferencias => NomeIcone::Preferencias,
            Grupo::Equipe => NomeIcone::Equipe,
            Grupo::Dados => NomeIcone::Dados,
            Grupo::Funil => NomeIcone::Funil,
            Grupo::Captura => NomeIcone::Captura,
            Grupo::Privacidade => NomeIcone::Privacidade,
            Grupo::Auditoria => NomeIcone::Auditoria,
        }
    }

    fn todos_os_itens(self) -> Vec<Rota> {
        match self {
            Grupo::Preferencias => vec![Rota::Preferencias {}],
            Grupo::Equipe => vec![
                Rota::Usuarios {},
                Rota::UsoPelaRede {},
                Rota::FusoHorario {},
            ],
            Grupo::Dados => vec![
                Rota::Importar {},
                Rota::ConfigurarCampos {},
                Rota::Backup {},
                Rota::Exemplos {},
            ],
            Grupo::Funil => vec![Rota::Configurar {}, Rota::ConfigurarModelos {}],
            Grupo::Captura => vec![
                Rota::Canais {},
                Rota::Avisos {},
                Rota::ConsultaExterna {},
                Rota::ServidorDeEmail {},
            ],
            Grupo::Privacidade => vec![Rota::Finalidades {}, Rota::Titular {}, Rota::Livro {}],
            Grupo::Auditoria => vec![Rota::Trilha {}],
        }
    }
}

/// A permissao-porta do item; `None` = todo perfil.
fn porta(item: &Rota) -> Option<Permissao> {
    Some(match item {
        Rota::Usuarios {} | Rota::UsoPelaRede {} | Rota::FusoHorario {} => Permissao::UsuarioGerir,
        Rota::Importar {} => Permissao::PessoaImportar,
        Rota::ConfigurarCampos {} => Permissao::CampoConfigurar,
        Rota::Backup {} => Permissao::BackupGerir,
        Rota::Exemplos {} => Permissao::ExemploGerir,
        Rota::Configurar {} => Permissao::FunilConfigurar,
        Rota::ConfigurarModelos {} => Permissao::ModeloGerir,
        Rota::Canais {} => Permissao::EntradaConfigurar,
        Rota::Avisos {} | Rota::ConsultaExterna {} | Rota::ServidorDeEmail {} => {
            Permissao::IntegracaoGerir
        }
        Rota::Finalidades {} => Permissao::FinalidadeGerir,
        Rota::Titular {} => Permissao::TitularAtender,
        Rota::Livro {} => Permissao::IncidenteGerir,
        Rota::Trilha {} => Permissao::TrilhaLer,
        _ => return None,
    })
}

/// Os itens do grupo que o perfil pode abrir.
pub(crate) fn itens_do_grupo(g: Grupo, perfil: Perfil) -> Vec<Rota> {
    g.todos_os_itens()
        .into_iter()
        .filter(|r| porta(r).is_none_or(|p| perfil.pode(p)))
        .collect()
}

/// Os grupos que aparecem para o perfil: os que tem ao menos um item que ele pode abrir.
/// As telas de Configuracoes que o perfil abre, na ordem do menu, com o texto do item (a paleta da busca as oferece).
pub(crate) fn telas_do_perfil(perfil: Perfil) -> Vec<(Rota, &'static str)> {
    grupos_do_perfil(perfil)
        .into_iter()
        .flat_map(|g| itens_do_grupo(g, perfil))
        .map(|r| {
            let texto = texto_do_item(&r);
            (r, texto)
        })
        .collect()
}

pub(crate) fn grupos_do_perfil(perfil: Perfil) -> Vec<Grupo> {
    GRUPOS
        .into_iter()
        .filter(|g| !itens_do_grupo(*g, perfil).is_empty())
        .collect()
}

/// A rota abre dentro de Configuracoes (a engrenagem fica marcada e o "+ Novo" some).
pub(crate) fn em_configuracoes(rota: &Rota) -> bool {
    matches!(
        rota,
        Rota::ConfiguracoesInicio {}
            | Rota::Preferencias {}
            | Rota::Usuarios {}
            | Rota::UsoPelaRede {}
            | Rota::FusoHorario {}
            | Rota::Importar {}
            | Rota::ConfigurarCampos {}
            | Rota::Configurar {}
            | Rota::ConfigurarModelos {}
            | Rota::Canais {}
            | Rota::Avisos {}
            | Rota::ConsultaExterna {}
            | Rota::ServidorDeEmail {}
            | Rota::Backup {}
            | Rota::Exemplos {}
            | Rota::Finalidades {}
            | Rota::Titular {}
            | Rota::Livro {}
            | Rota::IncidenteDetalhe { .. }
            | Rota::Trilha {}
    )
}

/// O id do item no menu. Backup e Finalidades guardam o id que tinham no topo.
fn id_do_item(item: &Rota) -> &'static str {
    match item {
        Rota::Preferencias {} => "cfg-preferencias",
        Rota::Usuarios {} => "cfg-usuarios",
        Rota::UsoPelaRede {} => "cfg-rede",
        Rota::FusoHorario {} => "cfg-fuso",
        Rota::Importar {} => "cfg-importar",
        Rota::ConfigurarCampos {} => "cfg-configurarcampos",
        Rota::Backup {} => "ir-backup",
        Rota::Exemplos {} => "cfg-exemplos",
        Rota::Configurar {} => "cfg-configurar",
        Rota::ConfigurarModelos {} => "cfg-modelos",
        Rota::Canais {} => "cfg-canais",
        Rota::Avisos {} => "cfg-avisos",
        Rota::ConsultaExterna {} => "cfg-consultaexterna",
        Rota::ServidorDeEmail {} => "cfg-email",
        Rota::Finalidades {} => "ir-finalidades",
        Rota::Titular {} => "cfg-titular",
        Rota::Livro {} => "cfg-livro",
        Rota::Trilha {} => "cfg-trilha",
        _ => "",
    }
}

fn texto_do_item(item: &Rota) -> &'static str {
    match item {
        Rota::Preferencias {} => t("cfg.item.preferencias"),
        Rota::Usuarios {} => t("cfg.item.usuarios"),
        Rota::UsoPelaRede {} => t("cfg.item.rede"),
        Rota::FusoHorario {} => t("cfg.item.fuso"),
        Rota::Importar {} => t("cfg.item.importar"),
        Rota::ConfigurarCampos {} => t("cfg.item.campos"),
        Rota::Backup {} => t("cfg.item.backup"),
        Rota::Exemplos {} => t("cfg.item.exemplos"),
        Rota::Configurar {} => t("cfg.item.funil"),
        Rota::ConfigurarModelos {} => t("cfg.item.modelos"),
        Rota::Canais {} => t("cfg.item.canais"),
        Rota::Avisos {} => t("cfg.item.avisos"),
        Rota::ConsultaExterna {} => t("cfg.item.consulta"),
        Rota::ServidorDeEmail {} => t("cfg.item.email"),
        Rota::Finalidades {} => t("cfg.item.finalidades"),
        Rota::Titular {} => t("cfg.item.titular"),
        Rota::Livro {} => t("cfg.item.incidentes"),
        Rota::Trilha {} => t("cfg.item.trilha"),
        _ => "",
    }
}

/// O item do menu que fica marcado na rota: o detalhe do incidente marca o livro.
fn item_da_rota(rota: &Rota) -> Rota {
    match rota {
        Rota::IncidenteDetalhe { .. } => Rota::Livro {},
        Rota::ConfiguracoesInicio {} => Rota::Preferencias {},
        outra => outra.clone(),
    }
}

/// O layout de Configuracoes: o menu dos grupos e, ao lado, a tela escolhida. Em tela estreita, o menu aparece so'
/// no inicio de Configuracoes e as telas mostram um "voltar" para ele.
#[component]
pub(crate) fn Configuracoes() -> Element {
    let eu = use_eu();
    let rota = use_route::<Rota>();
    let marcado = item_da_rota(&rota);
    let no_inicio = matches!(rota, Rota::ConfiguracoesInicio {});
    rsx! {
        div { class: if no_inicio { "configuracoes no-inicio" } else { "configuracoes" },
            // `aside`, nao `nav`: o estilo de `nav` e' o da barra da casca
            aside { class: "menu-config", "aria-label": t("cfg.titulo"),
                div { class: "titulo-config", role: "heading", "aria-level": "2", {t("cfg.titulo")} }
                for g in grupos_do_perfil(eu.perfil) {
                    {
                        let itens = itens_do_grupo(g, eu.perfil);
                        // "Minhas preferencias" dentro de "Minhas preferencias" nao diz nada: o item vira o titulo
                        let sozinho = itens.len() == 1 && texto_do_item(&itens[0]) == g.texto();
                        rsx! {
                            div { class: "grupo-config", key: "{g:?}",
                                if !sozinho {
                                    div { class: "rotulo grupo-titulo",
                                        Icone { nome: g.icone() }
                                        span { {g.texto()} }
                                    }
                                }
                                for item in itens {
                                    Link {
                                        class: match (item == marcado, sozinho) {
                                            (true, true) => "item-config com-icone ativa",
                                            (false, true) => "item-config com-icone",
                                            (true, false) => "item-config ativa",
                                            (false, false) => "item-config",
                                        },
                                        id: id_do_item(&item),
                                        to: item.clone(),
                                        if sozinho {
                                            Icone { nome: g.icone() }
                                        }
                                        span { {texto_do_item(&item)} }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            section { class: "conteudo-config",
                if !no_inicio {
                    Link { class: "voltar-config", id: "voltar-configuracoes", to: Rota::ConfiguracoesInicio {},
                        {t("cfg.voltar")}
                    }
                }
                Outlet::<Rota> {}
            }
        }
    }
}

/// O inicio de Configuracoes: em tela larga, as preferencias ao lado do menu; em estreita, so' o menu.
#[component]
pub(crate) fn ConfiguracoesInicio() -> Element {
    rsx! {
        div { class: "so-largo", Preferencias {} }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use Grupo::{Auditoria, Captura, Dados, Funil, Privacidade};

    #[test]
    fn grupos_pela_permissao() {
        assert_eq!(grupos_do_perfil(Perfil::Administrador), GRUPOS);
        assert_eq!(
            grupos_do_perfil(Perfil::Gestor),
            [
                Grupo::Preferencias,
                Dados,
                Funil,
                Captura,
                Privacidade,
                Auditoria
            ]
        );
        assert_eq!(grupos_do_perfil(Perfil::Vendedor), [Grupo::Preferencias]);
        assert_eq!(grupos_do_perfil(Perfil::Consulta), [Grupo::Preferencias]);
    }

    #[test]
    fn itens_pela_permissao_porta() {
        assert_eq!(itens_do_grupo(Dados, Perfil::Gestor), [Rota::Importar {}]);
        assert_eq!(
            itens_do_grupo(Dados, Perfil::Administrador),
            [
                Rota::Importar {},
                Rota::ConfigurarCampos {},
                Rota::Backup {},
                Rota::Exemplos {}
            ]
        );
        assert_eq!(itens_do_grupo(Captura, Perfil::Gestor), [Rota::Canais {}]);
        assert_eq!(
            itens_do_grupo(Privacidade, Perfil::Administrador),
            [Rota::Finalidades {}, Rota::Titular {}, Rota::Livro {}]
        );
        assert_eq!(
            itens_do_grupo(Captura, Perfil::Administrador),
            [
                Rota::Canais {},
                Rota::Avisos {},
                Rota::ConsultaExterna {},
                Rota::ServidorDeEmail {}
            ]
        );
    }

    #[test]
    fn cada_item_tem_a_porta_da_tabela() {
        let tabela = [
            (Rota::Usuarios {}, Permissao::UsuarioGerir),
            (Rota::UsoPelaRede {}, Permissao::UsuarioGerir),
            (Rota::Importar {}, Permissao::PessoaImportar),
            (Rota::ConfigurarCampos {}, Permissao::CampoConfigurar),
            (Rota::Backup {}, Permissao::BackupGerir),
            (Rota::Exemplos {}, Permissao::ExemploGerir),
            (Rota::Configurar {}, Permissao::FunilConfigurar),
            (Rota::ConfigurarModelos {}, Permissao::ModeloGerir),
            (Rota::Canais {}, Permissao::EntradaConfigurar),
            (Rota::Avisos {}, Permissao::IntegracaoGerir),
            (Rota::ConsultaExterna {}, Permissao::IntegracaoGerir),
            (Rota::ServidorDeEmail {}, Permissao::IntegracaoGerir),
            (Rota::Finalidades {}, Permissao::FinalidadeGerir),
            (Rota::Titular {}, Permissao::TitularAtender),
            (Rota::Livro {}, Permissao::IncidenteGerir),
            (Rota::Trilha {}, Permissao::TrilhaLer),
        ];
        for (rota, p) in tabela {
            assert_eq!(porta(&rota), Some(p), "{rota:?}");
            assert!(!id_do_item(&rota).is_empty(), "{rota:?}");
            assert!(
                GRUPOS.iter().any(|g| g.todos_os_itens().contains(&rota)),
                "{rota:?}"
            );
        }
        assert_eq!(porta(&Rota::Preferencias {}), None);
    }
}
