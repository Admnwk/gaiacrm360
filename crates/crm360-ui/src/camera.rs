// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A camera dentro da tela do aplicativo: fotografar para anexar, ou ler o QR de parear da tela "Uso pela rede". A
//! imagem nao sai do aparelho por aqui: a foto vai para quem abriu a camera (o anexo a envia como qualquer arquivo) e
//! o quadro do QR e' lido no proprio aparelho.

use crm360_tipos::rede::ler_texto_do_qr;
use dioxus::prelude::*;

use crate::plataforma;
use crate::textos::t;

/// O `video` da camera (um por vez na tela).
pub(crate) const VIDEO: &str = "camera-video";

/// O lado maior do quadro lido para o QR: o bastante para o QR da tela a um palmo, leve para ler 4 vezes por segundo.
const LADO_DO_QUADRO: u32 = 800;

/// Quantas voltas seguidas sem quadro (cada uma espera 250 ms na pagina) antes de dizer que a camera parou.
const QUADROS_PERDIDOS: u32 = 40;

/// Para que a camera abriu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModoCamera {
    /// Fotografar: `pronto` recebe o JPEG em base64.
    Foto,
    /// Ler o QR de parear: `pronto` recebe o texto do QR (ja' conferido como de parear).
    Pareamento,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Estado {
    Ligando,
    Pronta,
    Erro(&'static str),
}

/// O texto do QR lido, se ele e' o de parear; senao o aviso para a pessoa.
pub(crate) fn conferir_qr(texto: &str) -> Result<(), &'static str> {
    ler_texto_do_qr(texto).map(|_| ()).ok_or("camera.outro_qr")
}

#[component]
pub(crate) fn Camera(
    modo: ModoCamera,
    pronto: EventHandler<String>,
    fechar: EventHandler<()>,
) -> Element {
    let mut estado = use_signal(|| Estado::Ligando);
    let mut aviso = use_signal(|| None::<&'static str>);
    let mut fotografando = use_signal(|| false);
    // a camera apaga quando a folha some, por qualquer caminho (cancelar, foto feita, QR lido, troca de tela)
    use_drop(plataforma::camera_desligar);

    let ligar = move |_| async move {
        match plataforma::camera_ligar(VIDEO).await {
            Ok(()) => estado.set(Estado::Pronta),
            Err(nome) if nome == "fechada" => return,
            Err(nome) => {
                estado.set(Estado::Erro(plataforma::erro_da_camera(&nome)));
                return;
            }
        }
        if modo != ModoCamera::Pareamento {
            return;
        }
        // o laco morre com a folha (a tarefa e' do componente); sem quadro por uns 10 s, a camera parou
        let mut sem_quadro = 0;
        loop {
            let Some(q) = plataforma::camera_quadro(VIDEO, LADO_DO_QUADRO).await else {
                sem_quadro += 1;
                if sem_quadro > QUADROS_PERDIDOS {
                    estado.set(Estado::Erro("camera.erro"));
                    return;
                }
                continue;
            };
            sem_quadro = 0;
            let Some(texto) = crate::qr::ler(q.largura, q.altura, &q.cinza) else {
                continue;
            };
            match conferir_qr(&texto) {
                Ok(()) => {
                    pronto.call(texto);
                    return;
                }
                Err(chave) => aviso.set(Some(chave)),
            }
        }
    };

    let fotografar = move |_| async move {
        if fotografando() {
            return;
        }
        fotografando.set(true);
        match plataforma::camera_foto(VIDEO).await {
            Some(jpeg) if !jpeg.is_empty() => pronto.call(jpeg),
            _ => aviso.set(Some("camera.nao_fotografou")),
        }
        fotografando.set(false);
    };

    let titulo = match modo {
        ModoCamera::Foto => t("camera.titulo_foto"),
        ModoCamera::Pareamento => t("camera.titulo_qr"),
    };
    let texto = match (estado(), aviso()) {
        (Estado::Erro(chave), _) => t(chave),
        (Estado::Ligando, _) => t("camera.ligando"),
        (Estado::Pronta, Some(chave)) => t(chave),
        (Estado::Pronta, None) if modo == ModoCamera::Pareamento => t("camera.aponte"),
        (Estado::Pronta, None) => "",
    };
    let erro = matches!(estado(), Estado::Erro(_));
    rsx! {
        div {
            class: "camera",
            id: "camera",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": titulo,
            "data-estado": match estado() { Estado::Ligando => "ligando", Estado::Pronta => "pronta", Estado::Erro(_) => "erro" },
            div { class: "camera-quadro",
                // sem imagem ainda (ou sem permissao) o video fica escondido: a WebView desenharia o "play" dela
                video {
                    id: VIDEO,
                    class: if estado() == Estado::Pronta { "" } else { "apagado" },
                    autoplay: true,
                    muted: true,
                    "playsinline": "true",
                    onmounted: ligar,
                }
                if modo == ModoCamera::Pareamento && !erro {
                    div { class: "camera-mira", "aria-hidden": "true" }
                }
            }
            p {
                class: if erro { "camera-aviso erro" } else { "camera-aviso" },
                id: "camera-aviso",
                role: "status",
                "{texto}"
            }
            div { class: "camera-barra",
                button {
                    r#type: "button",
                    class: "botao contorno",
                    id: "camera-cancelar",
                    onclick: move |_| fechar.call(()),
                    {t("geral.cancelar")}
                }
                if modo == ModoCamera::Foto {
                    button {
                        r#type: "button",
                        class: "botao cheio",
                        id: "camera-fotografar",
                        disabled: estado() != Estado::Pronta || fotografando(),
                        onclick: fotografar,
                        {t("camera.fotografar")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_o_qr_de_parear_fecha_a_camera() {
        assert_eq!(
            conferir_qr("gaiacrm360:parear?endereco=192.168.0.10:8361&codigo=0A1B2C3D4E5F6071"),
            Ok(())
        );
        assert_eq!(
            conferir_qr("WIFI:S:loja;T:WPA;P:segredo;;"),
            Err("camera.outro_qr")
        );
        assert_eq!(conferir_qr(""), Err("camera.outro_qr"));
    }
}
