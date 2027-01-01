// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A folha que abre por cima da tela (`.veu` com a `.folha` dentro). Enquanto esta' aberta o foco do teclado nao sai dela,
//! Esc fecha como clicar fora, e fechada o foco volta para onde estava. O servidor recusou um campo: o foco vai para ele.

use dioxus::prelude::*;

use crate::api::ErroApi;
use crate::plataforma;

/// O veu. `fechar` e' o clicar fora e o Esc (sem ele, a folha so' fecha pelo botao dela); `enviando` e' o do formulario.
#[component]
pub(crate) fn Veu(
    fechar: Option<Callback<()>>,
    enviando: Option<Signal<bool>>,
    children: Element,
) -> Element {
    let id = use_hook(|| format!("veu-{}", plataforma::sorteio()));
    use_hook(plataforma::guardar_foco);
    use_drop(plataforma::devolver_foco);
    let (alvo, ultimo, primeiro) = (id.clone(), id.clone(), id.clone());
    use_effect(move || {
        // ao abrir, e quando a resposta chega (com o pedido no ar a folha fica parada e perde o foco)
        if !enviando.is_some_and(|e| e()) {
            plataforma::focar_na_folha(&alvo);
        }
    });
    let sair = move || {
        if let Some(f) = fechar {
            f.call(());
        }
    };
    rsx! {
        div {
            class: "veu",
            id: "{id}",
            onclick: move |_| sair(),
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape {
                    e.stop_propagation();
                    sair();
                }
            },
            // Tab alem da ultima caixa volta a' primeira, e o contrario
            span { class: "ponta", tabindex: "0", "aria-hidden": "true", onfocus: move |_| plataforma::focar_ponta(&ultimo, true) }
            {children}
            span { class: "ponta", tabindex: "0", "aria-hidden": "true", onfocus: move |_| plataforma::focar_ponta(&primeiro, false) }
        }
    }
}

/// Numa tela (fora de folha), o erro de campo leva o foco a' primeira caixa apontada dentro de `recipiente`.
pub(crate) fn use_foco_no_erro(recipiente: &'static str, erro: Signal<Option<ErroApi>>) {
    use_effect(move || {
        if erro.read().as_ref().is_some_and(|e| !e.campos.is_empty()) {
            plataforma::focar_no_erro(recipiente);
        }
    });
}

#[cfg(test)]
mod testes {
    /// Toda folha passa pelo [`super::Veu`]: um `.veu` solto teria o foco livre atras dele e nenhum Esc.
    #[test]
    fn todo_veu_e_o_desta_casa() {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut usos = 0;
        for e in std::fs::read_dir(&pasta).unwrap() {
            let p = e.unwrap().path();
            let nome = p.file_name().unwrap().to_string_lossy().into_owned();
            let texto = std::fs::read_to_string(&p).unwrap();
            let tela = texto.split("#[cfg(test)]\nmod testes").next().unwrap();
            usos += tela.matches("Veu {").count();
            assert!(
                nome == "folha.rs" || !tela.contains(r#"class: "veu""#),
                "{nome}"
            );
        }
        assert!(usos >= 10, "{usos}");
    }

    /// O foco do erro procura o formulario pelo `id`: um nome que nao existe na tela nao acha nada, calado.
    #[test]
    fn o_foco_do_erro_aponta_um_formulario_da_tela() {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut usos = 0;
        for e in std::fs::read_dir(&pasta).unwrap() {
            let p = e.unwrap().path();
            let texto = std::fs::read_to_string(&p).unwrap();
            for uso in texto.split("folha::use_foco_no_erro(\"").skip(1) {
                let id = uso.split('"').next().unwrap();
                assert!(
                    texto.contains(&format!("id: \"{id}\"")),
                    "{}: {id}",
                    p.display()
                );
                usos += 1;
            }
        }
        assert!(usos >= 8, "{usos}");
    }
}
