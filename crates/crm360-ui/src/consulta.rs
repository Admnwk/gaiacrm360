// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A consulta de CNPJ e CEP num servico publico: o administrador liga, escolhe os servicos (a ordem e' a ordem em
//! que sao tentados) e testa com um CNPJ e um CEP publicos. Quem cadastra usa na edicao da ficha.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::consulta::{ConfigConsulta, ProvedorConsulta, Situacao, TesteConsulta};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo, ILEGIVEL};
use crate::entrar::Falha;
use crate::textos::t;
use crate::{use_eu, Rota};

/// Marca ou desmarca um servico: o marcado entra no fim da ordem; o desmarcado sai.
pub(crate) fn alternar_servico(lista: &[String], codigo: &str) -> Vec<String> {
    if lista.iter().any(|c| c == codigo) {
        lista.iter().filter(|c| *c != codigo).cloned().collect()
    } else {
        let mut v = lista.to_vec();
        v.push(codigo.to_string());
        v
    }
}

/// Passa o servico uma posicao para a frente na ordem (o primeiro fica onde esta).
pub(crate) fn subir(lista: &[String], codigo: &str) -> Vec<String> {
    let mut v = lista.to_vec();
    if let Some(i) = v.iter().position(|c| c == codigo).filter(|i| *i > 0) {
        v.swap(i, i - 1);
    }
    v
}

/// Os servicos do assunto na ordem da tela: os escolhidos na ordem deles, depois os outros.
pub(crate) fn na_ordem(
    todos: &[ProvedorConsulta],
    assunto: &str,
    escolhidos: &[String],
) -> Vec<ProvedorConsulta> {
    let do_assunto: Vec<&ProvedorConsulta> =
        todos.iter().filter(|p| p.assunto == assunto).collect();
    let mut v: Vec<ProvedorConsulta> = escolhidos
        .iter()
        .filter_map(|c| {
            do_assunto
                .iter()
                .find(|p| &p.codigo == c)
                .map(|p| (*p).clone())
        })
        .collect();
    for p in do_assunto {
        if !escolhidos.contains(&p.codigo) {
            v.push(p.clone());
        }
    }
    v
}

/// O texto de uma situacao de consulta.
pub(crate) fn nome_da_situacao(s: Situacao) -> &'static str {
    match s {
        Situacao::Ok => t("consultar.ok"),
        Situacao::NaoEncontrado => t("consultar.nao_encontrado"),
        Situacao::Limite => t("consultar.limite"),
        Situacao::Indisponivel => t("consultar.indisponivel"),
    }
}

/// A frase de um lado do Testar: com o servico que respondeu, quando algum respondeu.
pub(crate) fn frase_do_teste(chave: &str, s: Situacao, provedor: &str) -> String {
    let base = if provedor.is_empty() {
        t(chave).to_string()
    } else {
        format!(
            "{}{}",
            t(chave),
            t("consulta_cfg.pelo").replace("{p}", provedor)
        )
    };
    format!("{base}: {}", nome_da_situacao(s))
}

#[component]
pub(crate) fn ConsultaExterna() -> Element {
    let api = use_api();
    let eu = use_eu();
    // fora do editor: depois de um conflito ele nasce de novo com o gravado, e a pessoa ainda le o porque
    let (recarga, erro) = (use_signal(|| 0u32), use_signal(|| None::<ErroApi>));
    let config = use_resource(move || async move {
        recarga();
        api.ler::<ConfigConsulta>("/consulta/config").await
    });
    let pode = eu.perfil.pode(Permissao::IntegracaoGerir);
    let provedores = use_resource(move || async move {
        if !pode {
            return Ok(Vec::new());
        }
        api.ler::<Vec<ProvedorConsulta>>("/consulta/provedores")
            .await
            .map_err(|e| api.faltou(e))
    });
    if !pode {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("consulta_cfg.sem_acesso")} }
            }
        };
    }
    let todos = provedores
        .read()
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .cloned()
        .unwrap_or_default();
    let estado = config.read().clone();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("consulta_cfg.titulo")} }
                p { class: "suave", {t("consulta_cfg.explica")} }
            }
            Link { class: "botao contorno pequeno", id: "voltar-canais", to: Rota::Canais {}, {t("avisos.voltar")} }
        }
        match estado {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) if e.codigo == ILEGIVEL => rsx! {
                div { class: "cartao", Falha { erro: e } p { class: "legenda", {t("geral.refazer_config")} } }
                EditorConsulta { c: ConfigConsulta::default(), todos, refazer: true, recarga, erro }
            },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(c)) => rsx! {
                for c in [c] {
                    EditorConsulta { key: "{c.rev}", c, todos: todos.clone(), refazer: false, recarga, erro }
                }
            },
        }
    }
}

#[component]
fn Servicos(
    assunto: String,
    titulo: String,
    lista: Signal<Vec<String>>,
    todos: Vec<ProvedorConsulta>,
) -> Element {
    let ordem = na_ordem(&todos, &assunto, &lista.read());
    rsx! {
        fieldset { class: "campo", id: "servicos-{assunto}",
            legend { "{titulo}" }
            for p in ordem {
                div { class: "linha-servico",
                    label { class: "marcar",
                        input {
                            r#type: "checkbox",
                            "data-servico": "{assunto}-{p.codigo}",
                            checked: lista.read().contains(&p.codigo),
                            onchange: {
                                let codigo = p.codigo.clone();
                                move |_| {
                                    let novo = alternar_servico(&lista.read(), &codigo);
                                    lista.set(novo);
                                }
                            },
                        }
                        b { "{p.nome}" }
                        span { class: "legenda", " {p.endereco}" }
                    }
                    if lista.read().first() != Some(&p.codigo) && lista.read().contains(&p.codigo) {
                        button { r#type: "button", class: "botao contorno pequeno", "data-subir": "{assunto}-{p.codigo}",
                            onclick: {
                                let codigo = p.codigo.clone();
                                move |_| {
                                    let novo = subir(&lista.read(), &codigo);
                                    lista.set(novo);
                                }
                            },
                            {t("consulta_cfg.subir")}
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn EditorConsulta(
    c: ConfigConsulta,
    todos: Vec<ProvedorConsulta>,
    refazer: bool,
    recarga: Signal<u32>,
    erro: Signal<Option<ErroApi>>,
) -> Element {
    let api = use_api();
    let mut refazendo = use_signal(|| refazer);
    let mut ativa = use_signal(|| c.ativa);
    let cnpj = use_signal(|| c.cnpj.clone());
    let cep = use_signal(|| c.cep.clone());
    let mut gravada = use_signal(|| c.clone());
    let (mut recarga, mut erro) = (recarga, erro);
    let mut ok = use_signal(|| false);
    let mut teste = use_signal(|| None::<Result<TesteConsulta, ErroApi>>);
    let mut enviando = use_signal(|| false);
    let atual = ConfigConsulta {
        ativa: ativa(),
        cnpj: cnpj(),
        cep: cep(),
        rev: gravada().rev,
    };
    let mudou = refazendo() || atual != gravada();
    let salvar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        ok.set(false);
        let pedido = ConfigConsulta {
            ativa: ativa(),
            cnpj: cnpj(),
            cep: cep(),
            rev: gravada().rev,
        };
        match api
            .enviar::<ConfigConsulta, _>(Metodo::Put, "/consulta/config", &pedido)
            .await
        {
            Ok(g) => {
                gravada.set(g);
                refazendo.set(false);
                ok.set(true);
            }
            Err(e) => {
                if e.status == 409 {
                    recarga += 1;
                }
                erro.set(Some(e));
            }
        }
        enviando.set(false);
    };
    let testar = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        teste.set(None);
        let r = api
            .enviar::<TesteConsulta, _>(Metodo::Post, "/consulta/testar", &serde_json::json!({}))
            .await;
        teste.set(Some(r));
        enviando.set(false);
    };
    let e = erro();
    let erro_de = |campo: &str| {
        e.as_ref()
            .and_then(|x| x.do_campo(campo).map(str::to_string))
    };
    let geral = e.clone().and_then(|x| x.sem_caixa(&["cep", "cnpj"]));
    rsx! {
        div { class: "cartao", id: "consulta-config",
            label { class: "marcar",
                input { r#type: "checkbox", id: "consulta-ativa", checked: ativa(), onchange: move |ev| ativa.set(ev.checked()) }
                b { {t("consulta_cfg.ligada")} }
            }
            p { class: "legenda", {t("consulta_cfg.o_que_sai")} }
            Servicos { assunto: "cnpj".to_string(), titulo: t("consulta_cfg.servicos_cnpj").to_string(), lista: cnpj, todos: todos.clone() }
            if let Some(m) = erro_de("cnpj") { small { class: "erro-campo", id: "erro-cnpj", "{m}" } }
            Servicos { assunto: "cep".to_string(), titulo: t("consulta_cfg.servicos_cep").to_string(), lista: cep, todos: todos.clone() }
            if let Some(m) = erro_de("cep") { small { class: "erro-campo", id: "erro-cep", "{m}" } }
            p { class: "legenda", {t("consulta_cfg.melhor_esforco")} }
            if let Some(e) = geral { Falha { erro: e } }
            if ok() && !mudou {
                p { class: "legenda", id: "consulta-gravada", {t("consulta_cfg.gravada")} }
            }
            div { class: "acoes",
                button { r#type: "button", class: "botao cheio", id: "consulta-salvar", disabled: enviando() || !mudou,
                    onclick: salvar, {t("avisos.salvar")} }
                button { r#type: "button", class: "botao contorno", id: "consulta-testar", disabled: enviando() || mudou,
                    title: if mudou { t("avisos.salve_antes") } else { "" },
                    onclick: testar, {t("avisos.testar")} }
            }
            match teste() {
                None => rsx! {},
                Some(Err(e)) => rsx! { Falha { erro: e } },
                Some(Ok(r)) => rsx! {
                    div { class: if r.ok { "aviso ok" } else { "falha" }, id: "consulta-teste", role: "status",
                        span { "data-ok": if r.ok { "sim" } else { "nao" },
                            {frase_do_teste("consulta_cfg.teste_cnpj", r.cnpj, &r.provedor_cnpj)}
                        }
                        span { {frase_do_teste("consulta_cfg.teste_cep", r.cep, &r.provedor_cep)} }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn v(x: &[&str]) -> Vec<String> {
        x.iter().map(|s| s.to_string()).collect()
    }

    fn p(codigo: &str, assunto: &str) -> ProvedorConsulta {
        ProvedorConsulta {
            codigo: codigo.into(),
            assunto: assunto.into(),
            nome: codigo.into(),
            endereco: String::new(),
        }
    }

    #[test]
    fn marcar_poe_no_fim_e_desmarcar_tira() {
        assert_eq!(alternar_servico(&v(&["a"]), "b"), v(&["a", "b"]));
        assert_eq!(alternar_servico(&v(&["a", "b"]), "a"), v(&["b"]));
        assert_eq!(alternar_servico(&[], "a"), v(&["a"]));
    }

    #[test]
    fn subir_troca_com_o_da_frente_e_o_primeiro_fica() {
        assert_eq!(subir(&v(&["a", "b", "c"]), "c"), v(&["a", "c", "b"]));
        assert_eq!(subir(&v(&["a", "b"]), "a"), v(&["a", "b"]));
        assert_eq!(subir(&v(&["a", "b"]), "x"), v(&["a", "b"]));
    }

    #[test]
    fn a_tela_mostra_os_escolhidos_na_ordem_e_depois_os_outros_do_assunto() {
        let todos = [
            p("brasilapi", "cnpj"),
            p("opencnpj", "cnpj"),
            p("viacep", "cep"),
        ];
        let o: Vec<String> = na_ordem(&todos, "cnpj", &v(&["opencnpj"]))
            .into_iter()
            .map(|p| p.codigo)
            .collect();
        assert_eq!(o, v(&["opencnpj", "brasilapi"]));
        let o: Vec<String> = na_ordem(&todos, "cep", &[])
            .into_iter()
            .map(|p| p.codigo)
            .collect();
        assert_eq!(o, v(&["viacep"]));
    }

    #[test]
    fn a_frase_do_testar_diz_o_servico_so_quando_algum_respondeu() {
        assert_eq!(
            frase_do_teste("consulta_cfg.teste_cnpj", Situacao::Ok, "brasilapi"),
            "CNPJ de teste, pelo serviço brasilapi: Encontrado."
        );
        assert_eq!(
            frase_do_teste("consulta_cfg.teste_cep", Situacao::Indisponivel, ""),
            format!("CEP de teste: {}", t("consultar.indisponivel"))
        );
    }

    #[test]
    fn toda_situacao_tem_texto() {
        for s in Situacao::TODOS {
            assert!(!nome_da_situacao(*s).starts_with("consultar."), "{s:?}");
        }
    }
}
