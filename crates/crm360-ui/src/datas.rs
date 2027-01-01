// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Data ou hora digitada pela metade ("15/03/" e nada mais). O navegador entrega o campo como VAZIO, igual a quem apagou
//! de proposito: gravar assim apaga a data que estava la', e a do pedido do titular vira hoje. So' a pagina sabe a
//! diferenca; quem salva pergunta antes.

// Mesmo motivo do `api.rs`: o erro carrega campos e fichas parecidas para a tela.
#![allow(clippy::result_large_err)]

use crm360_tipos::erro::ErroCampo;
use dioxus::prelude::*;

use crate::api::ErroApi;
use crate::textos::t;

/// Recusa salvar com data ou hora pela metade dentro dos `recipientes` (os `id` da folha de quem salva). O erro aponta o
/// campo pelo `data-campo` da caixa, o nome que o servidor usa.
pub(crate) async fn conferir(recipientes: &[&str]) -> Result<(), ErroApi> {
    match erro_das(crate::plataforma::datas_pela_metade(recipientes).await) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// O erro das caixas pela metade (`""` = a caixa nao diz o campo: so' a mensagem geral).
fn erro_das(caixas: Vec<String>) -> Option<ErroApi> {
    if caixas.is_empty() {
        return None;
    }
    Some(ErroApi {
        status: 422,
        codigo: "data.pela_metade".into(),
        mensagem: t("data.pela_metade").into(),
        campos: caixas
            .into_iter()
            .filter(|c| !c.is_empty())
            .map(|campo| ErroCampo {
                campo,
                codigo: "data.pela_metade".into(),
                mensagem: t("data.pela_metade").into(),
            })
            .collect(),
        ..Default::default()
    })
}

/// A caixa de data ou de hora de um formulario. Enquanto esta' pela metade ela avisa e `ao_mudar` nao recebe o vazio: o
/// rascunho fica com o que estava, e quem sai da tela no meio nao apaga a data gravada. Vazio so' quando se apaga tudo.
#[component]
pub(crate) fn CaixaData(
    id: String,
    /// O nome que o servidor usa para o campo.
    campo: String,
    valor: String,
    #[props(default)] hora: bool,
    min: Option<String>,
    max: Option<String>,
    /// Muda a cada toque num atalho: o mesmo dia de novo, com a caixa pela metade, devolve a data inteira.
    #[props(default)]
    atalho: u32,
    erro: Option<String>,
    ao_mudar: Callback<String>,
) -> Element {
    // em qual das vezes que a caixa nasceu ela ficou pela metade
    let mut meia = use_signal(|| None::<u32>);
    // `value` se regrava a cada redesenho, e isso devolveria a data inteira no meio da digitacao. A caixa nasce com o
    // valor e so' nasce de novo quando ele muda por fora dela (um atalho, a ficha relida)
    let (mut dela, mut nascida) = use_hook(|| {
        (
            CopyValue::new(valor.clone()),
            CopyValue::new((0_u32, valor.clone(), atalho)),
        )
    });
    if *dela.peek() != valor || nascida.peek().2 != atalho {
        dela.set(valor.clone());
        let vez = nascida.peek().0 + 1;
        nascida.set((vez, valor.clone(), atalho));
    }
    let (vez, inicial, _) = nascida.peek().clone();
    let esta_meia = meia() == Some(vez);
    let caixa = id.clone();
    let preenchida = !valor.is_empty();
    let ver = use_callback(move |()| {
        let caixa = caixa.clone();
        let vez = nascida.peek().0;
        spawn(async move {
            let metade = !crate::plataforma::datas_pela_metade(&[&caixa])
                .await
                .is_empty();
            // a caixa nasceu de novo enquanto a pagina respondia: a resposta era da outra
            if nascida.peek().0 != vez {
                return;
            }
            let agora = metade.then_some(vez);
            if *meia.peek() != agora {
                meia.set(agora);
            }
            if !metade && preenchida && crate::plataforma::caixa_vazia(&caixa).await {
                dela.set(String::new());
                ao_mudar.call(String::new());
            }
        });
    });
    rsx! {
        for vez in [vez] {
        input {
            key: "{vez}",
            id: "{id}",
            r#type: if hora { "time" } else { "date" },
            "data-campo": "{campo}",
            min: min.clone(),
            max: max.clone(),
            initial_value: "{inicial}",
            oninput: move |ev| {
                if ev.value().is_empty() {
                    ver.call(());
                } else {
                    meia.set(None);
                    dela.set(ev.value());
                    ao_mudar.call(ev.value());
                }
            },
            // apagar o que restou de uma data ja' pela metade nao avisa a pagina
            onkeyup: move |_| {
                if esta_meia {
                    ver.call(());
                }
            },
            onblur: move |_| ver.call(()),
        }
        }
        if let Some(m) = erro {
            small { class: "erro-campo", "{m}" }
        } else if esta_meia {
            small { class: "erro-campo", {t("data.pela_metade")} }
        }
    }
}

/// Num filtro a data pela metade nao grava nada, mas o filtro some calado. Devolve se a caixa `id` esta' assim e o que
/// chamar quando a pessoa sai dela.
pub(crate) fn use_meia_data(id: &'static str) -> (Signal<bool>, Callback<()>) {
    let mut meia = use_signal(|| false);
    let ver = use_callback(move |()| {
        spawn(async move {
            meia.set(!crate::plataforma::datas_pela_metade(&[id]).await.is_empty());
        });
    });
    (meia, ver)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_erro_aponta_a_caixa_ou_diz_em_geral() {
        assert!(erro_das(vec![]).is_none());
        let e = erro_das(vec!["previsao".into(), String::new()]).unwrap();
        assert_eq!(e.do_campo("previsao"), Some(t("data.pela_metade")));
        assert_eq!(e.campos.len(), 1);
        // sem campo nenhum, a tela mostra a mensagem geral
        let e = erro_das(vec![String::new()]).unwrap();
        assert!(e.campos.is_empty() && e.mensagem == t("data.pela_metade"));
        // nao passou pelo servidor: nada ficou na duvida
        assert!(!e.incerto());
    }

    /// Toda caixa de data ou hora de formulario e' a [`CaixaData`], e quem salva confere antes; a de filtro avisa.
    #[test]
    fn toda_tela_com_data_confere() {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        // o botao de levar tarefas so' acende com a data inteira; quem salva o segmento confere a folha toda
        let sem_aviso = ["hoje.rs", "segmentos.rs"];
        let mut vistas = 0;
        for e in std::fs::read_dir(&pasta).unwrap() {
            let p = e.unwrap().path();
            let nome = p.file_name().unwrap().to_string_lossy().into_owned();
            if nome == "datas.rs" {
                continue;
            }
            let texto = std::fs::read_to_string(&p).unwrap();
            let tela = texto.split("#[cfg(test)]\nmod testes").next().unwrap();
            let soltas = tela
                .lines()
                .filter(|l| l.contains("r#type: "))
                .filter(|l| l.contains("\"date\"") || l.contains("\"time\""))
                .count();
            if soltas > 0 && !sem_aviso.contains(&nome.as_str()) {
                assert!(
                    tela.matches("use_meia_data(").count() >= soltas,
                    "{nome}: data pela metade passa calada"
                );
            }
            // a caixa dos campos customizados mora na tela de quem salva
            if (tela.contains("CaixaData {") || tela.contains("EntradaExtra {"))
                && nome != "extras.rs"
            {
                vistas += 1;
                assert!(
                    tela.contains("datas::conferir(&["),
                    "{nome}: salva sem conferir"
                );
            }
            for lista in tela.split("datas::conferir(&[").skip(1) {
                for id in lista.split(']').next().unwrap().split(',') {
                    let id = id.trim().trim_matches('"');
                    assert!(
                        tela.contains(&format!("id: \"{id}\"")),
                        "{nome}: nao ha' {id} na tela"
                    );
                }
            }
        }
        assert_eq!(vistas, 7);
    }
}
