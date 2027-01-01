// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O cartao de anexos da ficha: a lista, anexar, baixar e remover.
//!
//! O tamanho e' conferido antes de ler o arquivo (a tela diz o limite sem mandar 10 MB a toa); o tipo, quem confere
//! e' o servidor, pelos bytes. Baixar e' um link comum: o navegador baixa com a sessao, como a exportacao.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::anexo::{Anexado, Anexo, Anexos, NovoAnexo, TipoAnexo};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::arquivo::{escolhido, Escolhido};
use crate::camera::{Camera, ModoCamera};
use crate::entrar::Falha;
use crate::formato::{data, fuso, tamanho};
use crate::plataforma;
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
    let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
    (teto > 0 && bytes > teto).then(|| {
        t("anexo.grande_demais")
            .replace("{tamanho}", &tamanho(bytes))
            .replace("{teto}", &tamanho(teto))
    })
}

/// O nome da foto tirada pela camera do aplicativo: a hora local da organizacao (`foto-20261212-153045.jpg`).
pub(crate) fn nome_da_foto(agora: time::OffsetDateTime, fuso_minutos: i32) -> String {
    let l = agora.to_offset(fuso(fuso_minutos));
    format!(
        "foto-{:04}{:02}{:02}-{:02}{:02}{:02}.jpg",
        l.year(),
        u8::from(l.month()),
        l.day(),
        l.hour(),
        l.minute(),
        l.second()
    )
}

/// Os bytes que o base64 carrega (sem decodificar: so' para o aviso do teto).
pub(crate) fn bytes_do_base64(b64: &str) -> u64 {
    let sobra = b64.bytes().rev().take_while(|&c| c == b'=').count() as u64;
    (b64.len() as u64 / 4 * 3).saturating_sub(sobra)
}

/// A recusa do arquivo com o motivo: os campos do anexo (o nome e o conteudo) nao tem caixa na tela onde a mensagem
/// apareca, entao as mensagens deles tomam o lugar do "ha campos para corrigir".
pub(crate) fn com_motivo(mut e: ErroApi) -> ErroApi {
    if !e.campos.is_empty() {
        e.mensagem = e
            .campos
            .iter()
            .map(|c| c.mensagem.as_str())
            .collect::<Vec<_>>()
            .join(" ");
    }
    e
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
    // o aviso e se ele e' de coisa feita (verde) ou de atencao (o arquivo grande, ambar)
    let mut aviso = use_signal(|| None::<(String, bool)>);
    let mut enviando = use_signal(|| false);
    let mut removendo = use_signal(|| None::<i64>);
    // separado do envio: o arquivo escolhido nao espera a remocao de outro
    let mut apagando = use_signal(|| false);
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

    let mut camera = use_signal(|| false);
    let subir = move |nome: String, conteudo: String| async move {
        // o arquivo ja' foi escolhido: espera a vez, em vez de se perder
        while enviando() {
            crate::api::esperar(100).await;
        }
        enviando.set(true);
        let p = NovoAnexo { nome, conteudo };
        match api
            .enviar::<Anexado, _>(Metodo::Post, &format!("/pessoas/{pessoa_id}/anexos"), &p)
            .await
        {
            Ok(r) => {
                let m = if r.repetido {
                    t("anexo.ja_estava")
                } else {
                    t("anexo.anexado")
                };
                aviso.set(Some((m.to_string(), true)));
                recarga += 1;
                recarregar.call(());
            }
            Err(e) => erro.set(Some(com_motivo(e))),
        }
        enviando.set(false);
    };

    let escolher = move |ev: FormEvent| async move {
        erro.set(None);
        aviso.set(None);
        // no aplicativo a pagina le o arquivo do campo: o campo so' e' recriado vazio depois
        let e = escolhido(ev, "anexar", teto).await;
        campo_arquivo += 1;
        match e {
            Escolhido::Nenhum => {}
            Escolhido::Grande { bytes } => aviso.set(Some((
                grande_demais(bytes, teto).unwrap_or_default(),
                false,
            ))),
            Escolhido::Lido { nome, conteudo } => subir(nome, conteudo).await,
            Escolhido::NaoLeu => erro.set(Some(ErroApi {
                mensagem: t("anexo.nao_leu").into(),
                ..Default::default()
            })),
        }
    };

    let fotografada = move |jpeg: String| async move {
        camera.set(false);
        erro.set(None);
        aviso.set(None);
        if let Some(m) = grande_demais(bytes_do_base64(&jpeg), teto) {
            aviso.set(Some((m, false)));
            return;
        }
        subir(nome_da_foto(plataforma::agora(), eu.fuso_minutos), jpeg).await;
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
                                crate::arquivo::LinkDeArquivo {
                                    class: "nome-anexo",
                                    caminho: "/api/v1/anexos/{anx.id}",
                                    nome: anx.nome.clone(),
                                    abrir: true,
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
                                        disabled: apagando(),
                                        onclick: move |_| async move {
                                            if apagando() {
                                                return;
                                            }
                                            apagando.set(true);
                                            erro.set(None);
                                            match api.fazer::<()>(Metodo::Delete, &format!("/anexos/{}", anx.id), None).await {
                                                Ok(()) => {
                                                    removendo.set(None);
                                                    aviso.set(Some((t("anexo.removido").into(), true)));
                                                    recarga += 1;
                                                    recarregar.call(());
                                                }
                                                Err(e) => erro.set(Some(e)),
                                            }
                                            apagando.set(false);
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
                        // como na importacao: o campo nao avisa quando o mesmo arquivo e' escolhido de novo, entao a
                        // cada escolha ele e' recriado vazio (a chave so' troca o elemento dentro de uma lista)
                        for k in [campo_arquivo()] {
                            input {
                                key: "{k}",
                                id: "anexar",
                                class: "so-leitor",
                                r#type: "file",
                                accept: ACEITA,
                                disabled: enviando(),
                                onchange: escolher,
                            }
                        }
                    }
                    if plataforma::CAMERA {
                        button {
                            r#type: "button",
                            class: "botao contorno",
                            id: "anexar-foto",
                            disabled: enviando(),
                            onclick: move |_| camera.set(true),
                            {t("anexo.foto")}
                        }
                    }
                    p { class: "legenda", {t("anexo.tipos")} }
                }
            }
            if camera() {
                Camera {
                    modo: ModoCamera::Foto,
                    pronto: fotografada,
                    fechar: move |_| camera.set(false),
                }
            }
            if let Some((m, ok)) = aviso() { div { class: if ok { "aviso ok" } else { "aviso" }, id: "anexo-aviso", role: "status", "{m}" } }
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
    fn a_recusa_do_arquivo_diz_o_motivo_e_nao_ha_campos_para_corrigir() {
        use crm360_tipos::erro::ErroCampo;
        let e = ErroApi {
            status: 422,
            codigo: "geral.validacao".into(),
            mensagem: "Há campos para corrigir.".into(),
            id: "ab".into(),
            campos: vec![
                ErroCampo {
                    campo: "nome".into(),
                    codigo: "anexo.nome".into(),
                    mensagem: "Nome ruim.".into(),
                },
                ErroCampo {
                    campo: "conteudo".into(),
                    codigo: "anexo.tipo".into(),
                    mensagem: "Tipo de arquivo não aceito.".into(),
                },
            ],
            ..Default::default()
        };
        let m = com_motivo(e);
        assert_eq!(m.mensagem, "Nome ruim. Tipo de arquivo não aceito.");
        assert_eq!(m.id, "ab", "o codigo do erro continua");
        let sem = com_motivo(ErroApi {
            mensagem: "Sem permissão.".into(),
            ..Default::default()
        });
        assert_eq!(
            sem.mensagem, "Sem permissão.",
            "sem campos, a mensagem geral fica"
        );
    }

    #[test]
    fn a_foto_leva_a_hora_local_no_nome() {
        let utc = time::macros::datetime!(2026-12-12 18:30:45 UTC);
        assert_eq!(nome_da_foto(utc, -180), "foto-20261212-153045.jpg");
        assert_eq!(nome_da_foto(utc, 0), "foto-20261212-183045.jpg");
        let virada = time::macros::datetime!(2027-01-01 01:02:03 UTC);
        assert_eq!(nome_da_foto(virada, -180), "foto-20261231-220203.jpg");
    }

    #[test]
    fn o_tamanho_da_foto_sai_do_base64() {
        assert_eq!(bytes_do_base64(""), 0);
        assert_eq!(bytes_do_base64("QUJD"), 3);
        assert_eq!(bytes_do_base64("QUI="), 2);
        assert_eq!(bytes_do_base64("QQ=="), 1);
        let teto = 10 * 1024 * 1024;
        let grande = "A".repeat(((teto as usize) / 3 + 1) * 4);
        assert!(grande_demais(bytes_do_base64(&grande), teto).is_some());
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
