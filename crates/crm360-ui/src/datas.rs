// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Data ou hora digitada pela metade ("15/03/" e nada mais). O navegador entrega o campo como VAZIO, igual a quem apagou
//! de proposito: gravar assim apaga a data que estava la', e a do pedido do titular vira hoje. So' a pagina sabe a
//! diferenca; quem salva pergunta antes.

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

    /// Toda caixa de data ou hora fica numa tela que confere antes de gravar, ou avisa quando e' filtro.
    #[test]
    fn toda_tela_com_data_confere() {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        // quem desenha a caixa nem sempre e' quem salva; o botao de levar tarefas so' acende com a data inteira
        let fora = ["extras.rs", "hoje.rs", "datas.rs"];
        let mut vistas = 0;
        for e in std::fs::read_dir(&pasta).unwrap() {
            let p = e.unwrap().path();
            let nome = p.file_name().unwrap().to_string_lossy().into_owned();
            let texto = std::fs::read_to_string(&p).unwrap();
            let tela = texto.split("#[cfg(test)]\nmod testes").next().unwrap();
            let caixas = tela
                .lines()
                .filter(|l| l.contains("r#type: "))
                .filter(|l| l.contains("\"date\"") || l.contains("\"time\""))
                .count();
            if caixas == 0 || fora.contains(&nome.as_str()) {
                continue;
            }
            vistas += 1;
            let salva = tela.contains("datas::conferir(&[");
            let filtra = tela.matches("use_meia_data(").count() >= caixas;
            assert!(salva || filtra, "{nome}: data pela metade passa calada");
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
        assert!(vistas >= 9, "{vistas}");
    }
}
