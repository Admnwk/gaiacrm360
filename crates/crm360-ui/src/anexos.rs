// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cartao de anexos da ficha: a lista, anexar, baixar e remover.
//!
//! O tamanho e' conferido antes de ler o arquivo (a tela diz o limite sem mandar 10 MB a toa); o tipo, quem confere
//! e' o servidor, pelos bytes. Baixar e' um link comum: o navegador baixa com a sessao, como a exportacao.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_tipos::acesso::Permissao;
use crm360_tipos::anexo::{Anexado, Anexo, Anexos, NovoAnexo, TipoAnexo};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::entrar::Falha;
use crate::formato::{data, tamanho};
use crate::textos::t;
use crate::use_eu;

/// O que o seletor de arquivo oferece (o servidor confere de novo, pelos bytes).
const ACEITA: &str = ".pdf,.png,.jpg,.jpeg,.webp,application/pdf,image/png,image/jpeg,image/webp";

/// O nome do tipo para a pessoa.
pub(crate) fn nome_do_tipo(t_: TipoAnexo) -> &'static str {
    match t_ {
        TipoAnexo::Pdf => "PDF",
        TipoAnexo::Png => "PNG",
        TipoAnexo::Jpeg => "JPEG",
        TipoAnexo::Webp => "WebP",
    }
}

/// O que se mostra no lugar do nome: o nome, ou, para quem nao ve dado pessoal, "Arquivo PDF".
pub(crate) fn rotulo(a: &Anexo) -> String {
    if a.nome.is_empty() {
        t("anexo.oculto").replace("{tipo}", nome_do_tipo(a.tipo))
    } else {
        a.nome.clone()
    }
}

/// O aviso antes de ler o arquivo, se ele passa do teto.
pub(crate) fn grande_demais(bytes: u64, teto: i64) -> Option<String> {
    (teto > 0 && bytes > teto as u64).then(|| {
        t("anexo.grande_demais")
            .replace("{tamanho}", &tamanho(bytes as i64))
            .replace("{teto}", &tamanho(teto))
    })
}

#[component]
pub(crate) fn AnexosDaFicha(pessoa_id: i64, recarregar: Callback<()>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut recarga = use_signal(|| 0_u32);
    let lista = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Anexos>(&format!("/pessoas/{pessoa_id}/anexos"))
            .await
    });
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut aviso = use_signal(|| None::<String>);
    let mut enviando = use_signal(|| false);
    let mut removendo = use_signal(|| None::<i64>);
    let mut campo_arquivo = use_signal(|| 0_u32);
    let pode_escrever = eu.perfil.pode(Permissao::PessoaEscrever);

    let Some(Ok(v)) = lista.read().clone() else {
        return match lista.read().clone() {
            Some(Err(e)) => rsx! {
                div { class: "cartao", id: "anexos", h2 { {t("anexo.titulo")} } Falha { erro: e } }
            },
            _ => rsx! {},
        };
    };
    let teto = v.teto_bytes;
    let cheia = v.itens.len() as i64 >= v.por_ficha;

    let escolher = move |ev: FormEvent| async move {
        let Some(f) = ev.files().into_iter().next() else {
            return;
        };
        erro.set(None);
        aviso.set(None);
        campo_arquivo += 1;
        if let Some(m) = grande_demais(f.size(), teto) {
            aviso.set(Some(m));
            return;
        }
        enviando.set(true);
        match f.read_bytes().await {
            Ok(b) => {
                let p = NovoAnexo {
                    nome: f.name(),
                    conteudo: BASE64.encode(&b),
                };
                match api
                    .enviar::<Anexado, _>(Metodo::Post, &format!("/pessoas/{pessoa_id}/anexos"), &p)
                    .await
                {
                    Ok(r) => {
                        aviso.set(Some(
                            if r.repetido {
                                t("anexo.ja_estava")
                            } else {
                                t("anexo.anexado")
                            }
                            .to_string(),
                        ));
                        recarga += 1;
                        recarregar.call(());
                    }
                    Err(e) => erro.set(Some(e)),
                }
            }
            Err(_) => erro.set(Some(ErroApi {
                mensagem: t("anexo.nao_leu").into(),
                ..Default::default()
            })),
        }
        enviando.set(false);
    };

    let quantos = t("anexo.quantos")
        .replace("{n}", &v.itens.len().to_string())
        .replace("{max}", &v.por_ficha.to_string())
        .replace("{teto}", &tamanho(teto));
    rsx! {
        div { class: "cartao", id: "anexos",
            div { class: "secao",
                h2 { {t("anexo.titulo")} }
                span { class: "legenda", id: "anexos-conta", "{quantos}" }
            }
            if v.itens.is_empty() {
                p { class: "suave", id: "sem-anexos", {t("anexo.nenhum")} }
            }
            for anx in v.itens.clone() {
                div { class: "item", key: "{anx.id}", "data-anexo": "{anx.id}",
                    div { class: "secao",
                        div { class: "meio",
                            if v.mascarado {
                                b { class: "nome-anexo", {rotulo(&anx)} }
                            } else {
                                a {
                                    class: "nome-anexo",
                                    href: "/api/v1/anexos/{anx.id}",
                                    download: "{anx.nome}",
                                    title: t("anexo.baixar"),
                                    "{anx.nome}"
                                }
                            }
                            div { class: "legenda",
                                {format!(
                                    "{} · {} · {}{}",
                                    nome_do_tipo(anx.tipo),
                                    tamanho(anx.bytes),
                                    data(&anx.criado_em, eu.fuso_minutos),
                                    if anx.criado_por_nome.is_empty() { String::new() } else { format!(" · {}", anx.criado_por_nome) },
                                )}
                            }
                        }
                        if pode_escrever {
                            if removendo() == Some(anx.id) {
                                div { class: "acoes",
                                    button { class: "botao pequeno", onclick: move |_| removendo.set(None), {t("geral.cancelar")} }
                                    button {
                                        class: "botao pequeno perigo",
                                        "data-confirmar-remover": "{anx.id}",
                                        onclick: move |_| async move {
                                            erro.set(None);
                                            match api.fazer::<()>(Metodo::Delete, &format!("/anexos/{}", anx.id), None).await {
                                                Ok(()) => {
                                                    removendo.set(None);
                                                    aviso.set(Some(t("anexo.removido").into()));
                                                    recarga += 1;
                                                    recarregar.call(());
                                                }
                                                Err(e) => erro.set(Some(e)),
                                            }
                                        },
                                        {t("anexo.confirmar_remover")}
                                    }
                                }
                            } else {
                                button {
                                    class: "botao pequeno contorno",
                                    "data-remover-anexo": "{anx.id}",
                                    onclick: move |_| removendo.set(Some(anx.id)),
                                    {t("anexo.remover")}
                                }
                            }
                        }
                    }
                }
            }
            if pode_escrever {
                if cheia {
                    p { class: "legenda", id: "anexos-cheia", {t("anexo.cheia")} }
                } else {
                    label { class: "botao", id: "anexar-rotulo",
                        if enviando() { {t("anexo.enviando")} } else { {t("anexo.anexar")} }
                        input {
                            key: "{campo_arquivo}",
                            id: "anexar",
                            class: "so-leitor",
                            r#type: "file",
                            accept: ACEITA,
                            disabled: enviando(),
                            onchange: escolher,
                        }
                    }
                    p { class: "legenda", {t("anexo.tipos")} }
                }
            }
            if let Some(m) = aviso() { div { class: "aviso", id: "anexo-aviso", role: "status", "{m}" } }
            if let Some(e) = erro() { Falha { erro: e } }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_anexo_oculto_diz_o_tipo_e_nao_o_nome() {
        let a = Anexo {
            tipo: TipoAnexo::Jpeg,
            ..Default::default()
        };
        assert_eq!(rotulo(&a), "Arquivo JPEG");
        let b = Anexo {
            nome: "RG.pdf".into(),
            ..Default::default()
        };
        assert_eq!(rotulo(&b), "RG.pdf");
    }

    #[test]
    fn o_arquivo_acima_do_teto_e_avisado_antes_de_ler() {
        let teto = 10 * 1024 * 1024;
        assert_eq!(grande_demais(teto as u64, teto), None, "no teto passa");
        let m = grande_demais(teto as u64 + 1, teto).unwrap();
        assert!(m.contains("10 MB"), "{m}");
        assert_eq!(
            grande_demais(5, 0),
            None,
            "sem teto conhecido, o servidor decide"
        );
    }
}
