// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mesclar duas fichas da mesma pessoa. A ficha aberta e' a que fica; escolhe-se a outra (pela busca ou pelas
//! parecidas), confere-se campo a campo o que fica de cada uma e o que passa, e so' entao mescla. Na ficha, a lista
//! das mesclas com "Desfazer".

use crm360_tipos::acesso::Permissao;
use crm360_tipos::mescla::{
    CampoMescla, Escolha, Lado, Mescla, MesclaDesfeita, PedidoMescla, PlanoMescla,
};
use crm360_tipos::pessoa::{
    Contato, Ficha as DadosFicha, Pagina, Parecida, PedidoParecidas, PessoaResumo, Revisao,
};
use dioxus::prelude::*;

use crate::api::{esperar, use_api, ErroApi, Metodo};
use crate::confirmar::Confirmar;
use crate::entrar::Falha;
use crate::formato::{codificar, data, hora, nome_do_estagio};
use crate::textos::t;
use crate::{use_eu, Catalogo, Rota};

/// O nome do campo.
pub(crate) fn nome_do_campo(c: CampoMescla) -> &'static str {
    match c {
        CampoMescla::Nome => t("mesclar.campo.nome"),
        CampoMescla::Fantasia => t("mesclar.campo.fantasia"),
        CampoMescla::Documento => t("mesclar.campo.documento"),
        CampoMescla::Nascimento => t("mesclar.campo.nascimento"),
        CampoMescla::Estagio => t("mesclar.campo.estagio"),
        CampoMescla::Origem => t("mesclar.campo.origem"),
        CampoMescla::Responsavel => t("mesclar.campo.responsavel"),
        CampoMescla::Observacao => t("mesclar.campo.observacao"),
    }
}

/// O valor para mostrar: o estagio pelo nome; vazio, um traco.
pub(crate) fn para_ver(campo: CampoMescla, valor: &str) -> String {
    if valor.trim().is_empty() {
        return "—".into();
    }
    match campo {
        CampoMescla::Estagio => crm360_tipos::pessoa::Estagio::do_codigo(valor)
            .map(nome_do_estagio)
            .unwrap_or(valor)
            .to_string(),
        _ => valor.to_string(),
    }
}

/// As escolhas do plano com `campo` indo para `lado`.
pub(crate) fn escolhas_com(plano: &PlanoMescla, campo: CampoMescla, lado: Lado) -> Vec<Escolha> {
    plano
        .campos
        .iter()
        .map(|v| Escolha {
            campo: v.campo,
            lado: if v.campo == campo { lado } else { v.escolha },
        })
        .collect()
}

/// O que passa de uma ficha para a outra, numa frase (so' o que tem).
pub(crate) fn o_que_passa(p: &PlanoMescla) -> String {
    let partes: Vec<String> = [
        (p.contatos, "mesclar.contatos"),
        (p.enderecos, "mesclar.enderecos"),
        (p.etiquetas, "mesclar.etiquetas"),
        (p.vinculos, "mesclar.vinculos"),
        (p.negocios, "mesclar.negocios"),
        (p.tarefas, "mesclar.tarefas"),
        (p.entradas, "mesclar.entradas"),
        (p.anexos, "mesclar.anexos"),
        (p.campos_extras, "mesclar.campos_extras"),
        (p.eventos, "mesclar.eventos"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, chave)| t(chave).replace("{n}", &n.to_string()))
    .collect();
    if partes.is_empty() {
        t("mesclar.nada_passa").into()
    } else {
        partes.join(", ")
    }
}

#[component]
pub(crate) fn Mesclar(id: i64) -> Element {
    let api = use_api();
    let eu = use_eu();
    let navegador = use_navigator();
    let mut busca = use_signal(String::new);
    let mut saiu = use_signal(|| None::<i64>);
    let mut escolhas = use_signal(Vec::<Escolha>::new);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut enviando = use_signal(|| false);
    let ficha =
        use_resource(move || async move { api.ler::<DadosFicha>(&format!("/pessoas/{id}")).await });
    let pode = eu.perfil.pode(Permissao::PessoaMesclar);
    // as parecidas da ficha (documento, contatos, nome) sao as primeiras sugestoes
    let sugeridas = use_resource(move || async move {
        let Some(Ok(f)) = ficha.read().clone().filter(|_| pode) else {
            return Vec::new();
        };
        let pedido = PedidoParecidas {
            documento: f.pessoa.documento.clone(),
            contatos: f
                .contatos
                .iter()
                .map(|c| Contato {
                    id: None,
                    tipo: c.tipo,
                    valor: c.valor.clone(),
                    rotulo: String::new(),
                    principal: false,
                })
                .collect(),
            nome: f.pessoa.nome.clone(),
            excluir: Some(id),
        };
        api.enviar::<Vec<Parecida>, _>(Metodo::Post, "/pessoas/parecidas", &pedido)
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });
    let achadas = use_resource(move || async move {
        let b = busca();
        if b.trim().chars().count() < 2 {
            return Vec::new();
        }
        esperar(300).await;
        api.ler::<Pagina<PessoaResumo>>(&format!("/pessoas?texto={}&limite=8", codificar(b.trim())))
            .await
            .map_err(|e| api.faltou(e))
            .map(|p| p.itens.into_iter().filter(|x| x.id != id).collect())
            .unwrap_or_default()
    });
    let plano = use_resource(move || async move {
        let s = saiu()?;
        let p = PedidoMescla {
            ficou_id: id,
            saiu_id: s,
            escolhas: escolhas(),
            hash: String::new(),
        };
        Some(
            api.enviar::<PlanoMescla, _>(Metodo::Post, "/mescla/plano", &p)
                .await,
        )
    });
    if !pode {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px", p { class: "suave", {t("mesclar.sem_acesso")} } }
        };
    }
    let mesclar = move |p: PlanoMescla| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        let pedido = PedidoMescla {
            ficou_id: p.ficou_id,
            saiu_id: p.saiu_id,
            escolhas: escolhas(),
            hash: p.hash.clone(),
        };
        match api
            .enviar::<serde_json::Value, _>(Metodo::Post, "/mescla", &pedido)
            .await
        {
            Ok(_) => {
                navegador.push(Rota::Ficha { id });
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let (nome, sem_ficha) = match &*ficha.read() {
        Some(Ok(f)) => (f.pessoa.nome.clone(), None),
        Some(Err(e)) => (String::new(), Some(e.clone())),
        None => (String::new(), None),
    };
    let lista_sugeridas = sugeridas.read().clone().unwrap_or_default();
    let lista_achadas = achadas.read().clone().unwrap_or_default();
    let estado_plano = plano.read().clone().flatten();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("mesclar.titulo")} }
                p { class: "suave", {t("mesclar.explica").replace("{nome}", &nome)} }
            }
            Link { class: "botao contorno pequeno", id: "voltar-ficha", to: Rota::Ficha { id }, {t("mesclar.voltar")} }
        }
        if let Some(e) = sem_ficha { Falha { erro: e } }
        div { class: "cartao", style: "margin-bottom:12px", id: "escolher-outra",
            h2 { {t("mesclar.qual")} }
            if !lista_sugeridas.is_empty() {
                p { class: "legenda", {t("mesclar.sugeridas")} }
                div { class: "chips",
                    for p in lista_sugeridas {
                        button {
                            class: if saiu() == Some(p.id) { "chip ativo" } else { "chip" },
                            "data-sugerida": "{p.id}",
                            onclick: move |_| { escolhas.set(Vec::new()); saiu.set(Some(p.id)); },
                            "{p.nome}"
                        }
                    }
                }
            }
            label { class: "campo",
                span { {t("mesclar.buscar")} }
                input { id: "busca-mesclar", autocomplete: "off", placeholder: t("entradas.busca_dica"), value: "{busca}", oninput: move |ev| busca.set(ev.value()) }
            }
            for p in lista_achadas {
                button {
                    class: "item achada",
                    "data-achada": "{p.id}",
                    onclick: move |_| { escolhas.set(Vec::new()); saiu.set(Some(p.id)); busca.set(String::new()); },
                    span { "{p.nome}" }
                    if !p.fantasia.is_empty() { span { class: "legenda", "{p.fantasia}" } }
                }
            }
        }
        match estado_plano {
            None => rsx! {},
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(p)) => rsx! {
                Plano { p: p.clone(), escolhas, mesclar, enviando }
            },
        }
        if let Some(e) = erro() { div { id: "erro-mesclar", Falha { erro: e } } }
    }
}

#[component]
fn Plano(
    p: PlanoMescla,
    escolhas: Signal<Vec<Escolha>>,
    mesclar: Callback<PlanoMescla>,
    enviando: Signal<bool>,
) -> Element {
    let catalogo = use_context::<Signal<Catalogo>>();
    let cat = catalogo.read().clone();
    let p2 = p.clone();
    rsx! {
        div { class: "cartao", id: "plano",
            div { class: "secao",
                h2 { {t("mesclar.plano")} }
            }
            div { class: "lado-a-lado plano-cabeca",
                div { class: "legenda", {t("mesclar.fica")} b { " {p.ficou_nome}" } }
                div { class: "legenda", {t("mesclar.sai")} b { " {p.saiu_nome}" } }
            }
            if let Some(b) = p.bloqueio.clone() {
                div { class: "falha", id: "bloqueio", role: "alert", {cat.texto(&b)} }
            }
            if p.campos.is_empty() {
                p { class: "suave", {t("mesclar.campos_iguais")} }
            }
            for v in p.campos.clone() {
                div { class: "campo-mescla", "data-campo": "{v.campo.codigo()}",
                    div { class: "rotulo", {nome_do_campo(v.campo)} }
                    div { class: "lado-a-lado",
                        for (lado, valor) in [(Lado::Ficou, v.ficou.clone()), (Lado::Saiu, v.saiu.clone())] {
                            label { class: if v.escolha == lado { "opcao escolhida" } else { "opcao" },
                                input {
                                    r#type: "radio",
                                    name: "campo-{v.campo.codigo()}",
                                    "data-lado": if lado == Lado::Ficou { "ficou" } else { "saiu" },
                                    checked: v.escolha == lado,
                                    onchange: {
                                        let p = p2.clone();
                                        move |_| escolhas.set(escolhas_com(&p, v.campo, lado))
                                    },
                                }
                                span {
                                    span { class: "legenda lado-da-opcao", if lado == Lado::Ficou { {t("mesclar.desta")} } else { {t("mesclar.da_outra")} } }
                                    {para_ver(v.campo, &valor)}
                                }
                            }
                        }
                    }
                }
            }
            p { class: "legenda", id: "o-que-passa", {t("mesclar.passa").replace("{lista}", &o_que_passa(&p))} }
            p { class: "legenda", {t("mesclar.desfazer_depois")} }
            div { class: "acoes fim",
                button {
                    class: "botao cheio",
                    id: "confirmar-mescla",
                    disabled: enviando() || p.bloqueio.is_some(),
                    onclick: move |_| mesclar.call(p.clone()),
                    {t("mesclar.confirmar")}
                }
            }
        }
    }
}

/// O que dizer depois de desfazer: os campos que ficaram como estao e o que nao voltou para a outra ficha.
fn aviso_de_desfeita(d: &MesclaDesfeita) -> String {
    let mantidos: Vec<&str> = d
        .campos_mantidos
        .iter()
        .map(|c| nome_do_campo(*c))
        .collect();
    let mut a = if mantidos.is_empty() {
        t("mesclar.desfeita_ok").to_string()
    } else {
        t("mesclar.desfeita_mantidos").replace("{campos}", &mantidos.join(", "))
    };
    if d.faltaram > 0 {
        a.push(' ');
        a.push_str(&if d.faltaram == 1 {
            t("mesclar.faltou_um").to_string()
        } else {
            t("mesclar.faltaram").replace("{n}", &d.faltaram.to_string())
        });
    }
    a
}

/// As mesclas em que a ficha ficou, com "Desfazer" (para quem mescla).
#[component]
pub(crate) fn MesclasDaFicha(id: i64, recarregar: Callback<()>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut recarga = use_signal(|| 0_u32);
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Vec<Mescla>>(&format!("/pessoas/{id}/mesclas"))
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut aviso = use_signal(|| None::<String>);
    let mut enviando = use_signal(|| false);
    // a mescla que a pessoa pediu para desfazer, esperando a confirmacao
    let mut desfazendo = use_signal(|| None::<i64>);
    let desfazer = move |mescla: i64, rev: i64| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .enviar::<MesclaDesfeita, _>(
                Metodo::Post,
                &format!("/mescla/{mescla}/desfazer"),
                &Revisao { rev },
            )
            .await
        {
            Ok(d) => {
                aviso.set(Some(aviso_de_desfeita(&d)));
                recarga += 1;
                recarregar.call(());
            }
            Err(e) => erro.set(Some(e)),
        }
        desfazendo.set(None);
        enviando.set(false);
    };
    let v = lista.read().clone().unwrap_or_default();
    if v.is_empty() {
        return rsx! {};
    }
    let pode = eu.perfil.pode(Permissao::PessoaMesclar);
    rsx! {
        div { class: "cartao", id: "mesclas",
            h2 { {t("mesclar.da_ficha")} }
            for m in v {
                div { class: "item", "data-mescla": "{m.id}",
                    div { class: "secao",
                        div { class: "meio",
                            b { "{m.saiu_nome}" }
                            div { class: "legenda", "{data(&m.feita_em, eu.fuso_minutos)} {hora(&m.feita_em, eu.fuso_minutos)} · {m.feita_por}" }
                        }
                        if m.desfeita_em.is_some() {
                            span { class: "pilula p-ina", {t("mesclar.desfeita")} }
                        } else if pode {
                            button {
                                class: "botao pequeno",
                                "data-desfazer-mescla": "{m.id}",
                                disabled: enviando() || desfazendo() == Some(m.id),
                                onclick: move |_| desfazendo.set(Some(m.id)),
                                {t("mesclar.desfazer")}
                            }
                        }
                    }
                    if desfazendo() == Some(m.id) {
                        Confirmar {
                            marca: "mescla-{m.id}",
                            pergunta: t("mesclar.desfazer_pergunta").replace("{nome}", &m.saiu_nome),
                            sim: t("mesclar.desfazer"),
                            ocupado: enviando(),
                            desistiu: move |_| desfazendo.set(None),
                            confirmou: move |_| desfazer(m.id, m.rev),
                        }
                    }
                }
            }
            if let Some(a) = aviso() { div { class: "aviso ok", id: "mescla-desfeita", role: "status", "{a}" } }
            if let Some(e) = erro() { Falha { erro: e } }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn plano() -> PlanoMescla {
        PlanoMescla {
            ficou_id: 1,
            ficou_nome: "Ana".into(),
            saiu_id: 2,
            saiu_nome: "Ana S.".into(),
            campos: vec![
                crm360_tipos::mescla::ValorMescla {
                    campo: CampoMescla::Nome,
                    ficou: "Ana".into(),
                    saiu: "Ana S.".into(),
                    escolha: Lado::Ficou,
                },
                crm360_tipos::mescla::ValorMescla {
                    campo: CampoMescla::Documento,
                    ficou: String::new(),
                    saiu: "52998224725".into(),
                    escolha: Lado::Saiu,
                },
            ],
            contatos: 1,
            enderecos: 0,
            etiquetas: 2,
            vinculos: 0,
            negocios: 1,
            tarefas: 0,
            entradas: 0,
            anexos: 0,
            campos_extras: 0,
            eventos: 3,
            bloqueio: None,
            hash: "h".into(),
        }
    }

    #[test]
    fn desfazer_diz_o_que_ficou_e_o_que_nao_voltou() {
        let d = |campos_mantidos: Vec<CampoMescla>, faltaram| {
            aviso_de_desfeita(&MesclaDesfeita {
                saiu_id: 2,
                campos_mantidos,
                faltaram,
            })
        };
        assert_eq!(d(vec![], 0), "Mescla desfeita: a outra ficha voltou.");
        assert_eq!(
            d(vec![], 1),
            "Mescla desfeita: a outra ficha voltou. Um item que veio dela não voltou: confira as duas fichas."
        );
        let com_os_dois = d(vec![CampoMescla::Nome], 3);
        assert!(
            com_os_dois.contains("ficaram como estão: "),
            "{com_os_dois}"
        );
        assert!(
            com_os_dois.ends_with("3 itens que vieram dela não voltaram: confira as duas fichas.")
        );
    }

    #[test]
    fn trocar_um_campo_nao_mexe_no_outro_que_esta_do_outro_lado() {
        let mut p = plano();
        p.campos[1].escolha = Lado::Ficou;
        assert_eq!(
            escolhas_com(&p, CampoMescla::Nome, Lado::Saiu),
            vec![
                Escolha {
                    campo: CampoMescla::Nome,
                    lado: Lado::Saiu
                },
                Escolha {
                    campo: CampoMescla::Documento,
                    lado: Lado::Ficou
                },
            ]
        );
    }

    #[test]
    fn trocar_um_campo_mantem_as_outras_escolhas() {
        let e = escolhas_com(&plano(), CampoMescla::Nome, Lado::Saiu);
        assert_eq!(
            e,
            vec![
                Escolha {
                    campo: CampoMescla::Nome,
                    lado: Lado::Saiu
                },
                Escolha {
                    campo: CampoMescla::Documento,
                    lado: Lado::Saiu
                },
            ]
        );
    }

    #[test]
    fn o_que_passa_lista_so_o_que_tem() {
        assert_eq!(
            o_que_passa(&plano()),
            "1 contato(s), 2 etiqueta(s), 1 negócio(s), 3 evento(s) da linha do tempo"
        );
        let mut vazio = plano();
        (
            vazio.contatos,
            vazio.etiquetas,
            vazio.negocios,
            vazio.eventos,
        ) = (0, 0, 0, 0);
        assert_eq!(o_que_passa(&vazio), "nada além dos campos");
    }

    #[test]
    fn valor_vazio_vira_traco_e_estagio_pelo_nome() {
        assert_eq!(para_ver(CampoMescla::Documento, " "), "—");
        assert_eq!(para_ver(CampoMescla::Estagio, "cliente"), "Cliente");
        for c in CampoMescla::TODOS {
            assert!(!nome_do_campo(c).starts_with("mesclar."), "{c:?}");
        }
    }
}
