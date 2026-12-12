// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O QR de parear: desenhado na tela "Uso pela rede" (um `svg` com um caminho so', sem HTML montado) e lido pela
//! camera do aplicativo (o quadro chega em tons de cinza).

use dioxus::prelude::*;

/// A margem clara em volta do QR, em modulos (a norma pede 4).
const MARGEM: usize = 4;

/// O lado do desenho em modulos (com a margem) e o caminho `svg` dos modulos escuros, um quadrado por modulo.
/// `None` = o texto nao cabe num QR.
pub(crate) fn desenho(texto: &str) -> Option<(usize, String)> {
    use qrcode::{Color, EcLevel, QrCode};
    let qr = QrCode::with_error_correction_level(texto.as_bytes(), EcLevel::M).ok()?;
    let largura = qr.width();
    let mut caminho = String::new();
    for (i, cor) in qr.to_colors().into_iter().enumerate() {
        if cor == Color::Dark {
            let (x, y) = (i % largura + MARGEM, i / largura + MARGEM);
            caminho.push_str(&format!("M{x} {y}h1v1h-1z"));
        }
    }
    Some((largura + 2 * MARGEM, caminho))
}

/// O texto do primeiro QR que se le no quadro (cinza, um byte por ponto). `None` = nenhum QR legivel.
#[cfg(any(test, app))]
pub(crate) fn ler(largura: usize, altura: usize, cinza: &[u8]) -> Option<String> {
    if largura == 0 || altura == 0 || cinza.len() != largura * altura {
        return None;
    }
    let mut imagem =
        rqrr::PreparedImage::prepare_from_greyscale(largura, altura, |x, y| cinza[y * largura + x]);
    imagem
        .detect_grids()
        .into_iter()
        .find_map(|g| g.decode().ok().map(|(_, texto)| texto))
}

/// Fora do aplicativo nao ha camera: nada a ler (o leitor nem entra no programa).
#[cfg(not(any(test, app)))]
pub(crate) fn ler(_largura: usize, _altura: usize, _cinza: &[u8]) -> Option<String> {
    None
}

/// O QR desenhado: escuro sobre fundo claro sempre (no tema escuro tambem; a camera le o contraste de papel).
#[component]
pub(crate) fn Qr(texto: String, rotulo: String) -> Element {
    let Some((lado, caminho)) = desenho(&texto) else {
        return rsx! {};
    };
    rsx! {
        svg {
            class: "qr",
            view_box: "0 0 {lado} {lado}",
            role: "img",
            "aria-label": "{rotulo}",
            "data-qr": "{texto}",
            "shape-rendering": "crispEdges",
            rect { width: "{lado}", height: "{lado}", fill: "#ffffff" }
            path { d: "{caminho}", fill: "#000000" }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O desenho em pontos de cinza, `escala` pontos por modulo (como a camera veria o papel de frente).
    fn em_pontos(texto: &str, escala: usize) -> (usize, Vec<u8>) {
        use qrcode::{Color, EcLevel, QrCode};
        let qr = QrCode::with_error_correction_level(texto.as_bytes(), EcLevel::M).unwrap();
        let w = qr.width();
        let cores = qr.to_colors();
        let lado = (w + 2 * MARGEM) * escala;
        let mut cinza = vec![255u8; lado * lado];
        for y in 0..lado {
            for x in 0..lado {
                let (mx, my) = (x / escala, y / escala);
                if (MARGEM..MARGEM + w).contains(&mx)
                    && (MARGEM..MARGEM + w).contains(&my)
                    && cores[(my - MARGEM) * w + (mx - MARGEM)] == Color::Dark
                {
                    cinza[y * lado + x] = 0;
                }
            }
        }
        (lado, cinza)
    }

    #[test]
    fn o_qr_desenhado_se_le_de_volta() {
        let texto = "gaiacrm360:parear?endereco=192.168.0.10:8361&codigo=0A1B2C3D4E5F6071";
        let (lado, cinza) = em_pontos(texto, 6);
        assert_eq!(ler(lado, lado, &cinza).as_deref(), Some(texto));
    }

    #[test]
    fn o_desenho_tem_a_margem_e_um_quadrado_por_modulo_escuro() {
        let (lado, caminho) =
            desenho("gaiacrm360:parear?endereco=1.2.3.4:8361&codigo=0A1B2C3D4E5F6071").unwrap();
        // o lado e' o do QR mais a margem de 4 modulos de cada lado
        let qr = qrcode::QrCode::with_error_correction_level(
            "gaiacrm360:parear?endereco=1.2.3.4:8361&codigo=0A1B2C3D4E5F6071".as_bytes(),
            qrcode::EcLevel::M,
        )
        .unwrap();
        assert_eq!(lado, qr.width() + 2 * MARGEM);
        // o canto de cima a esquerda do localizador e' escuro e fica depois da margem
        assert!(
            caminho.starts_with(&format!("M{MARGEM} {MARGEM}h1v1h-1z")),
            "{caminho}"
        );
        assert!(!caminho.contains('<') && !caminho.contains('"'));
    }

    #[test]
    fn sem_qr_no_quadro_ou_quadro_torto_nao_le_nada() {
        assert_eq!(ler(10, 10, &[255; 100]), None);
        assert_eq!(ler(10, 10, &[0; 99]), None, "tamanho que nao bate");
        assert_eq!(ler(0, 0, &[]), None);
    }
}
