// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O segundo passo do que nao tem volta: o botao pergunta e so' o botao da pergunta faz. Dois cliques seguidos no mesmo
//! lugar nao confirmam: o primeiro botao da pergunta e' o de desistir.

use dioxus::prelude::*;

use crate::textos::t;

/// A pergunta, com "Cancelar" e o botao que faz. `marca` vira `data-confirmar` no botao que faz.
#[component]
pub(crate) fn Confirmar(
    pergunta: String,
    sim: String,
    marca: String,
    #[props(default)] ocupado: bool,
    desistiu: EventHandler<()>,
    confirmou: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "aviso confirmar", role: "alertdialog", "aria-label": "{pergunta}", "data-pergunta": "{marca}",
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape && !ocupado {
                    e.stop_propagation();
                    desistiu.call(());
                }
            },
            span { class: "meio", "{pergunta}" }
            div { class: "acoes",
                button {
                    r#type: "button",
                    class: "botao pequeno",
                    "data-desistir": "{marca}",
                    disabled: ocupado,
                    // quem chegou pelo teclado continua na pergunta
                    onmounted: move |e: MountedEvent| async move {
                        // CALADO-OK: sem o foco a pergunta continua na tela, e o botao tambem
                        let _ = e.data().set_focus(true).await;
                    },
                    onclick: move |_| desistiu.call(()),
                    {t("geral.cancelar")}
                }
                button {
                    r#type: "button",
                    class: "botao perigo pequeno",
                    "data-confirmar": "{marca}",
                    disabled: ocupado,
                    onclick: move |_| confirmou.call(()),
                    "{sim}"
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    /// O que nao tem volta na tela passa pela pergunta: o botao so' abre, e quem chama o servidor e' o da pergunta.
    #[test]
    fn o_que_nao_tem_volta_pergunta_antes() {
        for (nome, fonte, marca) in [
            ("arquivar etapa", include_str!("configurar.rs"), "etapa-"),
            ("excluir tarefa", include_str!("tarefa.rs"), "tarefa-"),
            ("desfazer mescla", include_str!("mesclar.rs"), "mescla-"),
            (
                "girar o segredo do canal",
                include_str!("canais.rs"),
                "segredo-",
            ),
            (
                "girar o segredo do destino",
                include_str!("saidas.rs"),
                "segredo-",
            ),
            ("excluir destino", include_str!("saidas.rs"), "destino-"),
            (
                "trocar de servidor",
                include_str!("parear.rs"),
                "trocar-servidor",
            ),
            ("sair com rascunho", include_str!("casca.rs"), "sair"),
        ] {
            let pede = format!("marca: \"{marca}");
            assert!(
                fonte.contains("Confirmar {") && fonte.contains(&pede),
                "{nome}: faz sem perguntar"
            );
        }
    }
}
