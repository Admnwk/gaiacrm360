// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Anexos da ficha: o arquivo que a pessoa guarda junto do cadastro (documento, comprovante, foto).

use serde::{Deserialize, Serialize};

/// O tipo do arquivo, conferido pelos bytes (nunca pela extensao nem pelo que o navegador diz).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoAnexo {
    /// PDF.
    #[default]
    Pdf,
    /// Imagem PNG.
    Png,
    /// Imagem JPEG.
    Jpeg,
    /// Imagem WebP.
    Webp,
}

codigos!(TipoAnexo {
    Pdf => "pdf",
    Png => "png",
    Jpeg => "jpeg",
    Webp => "webp",
});

impl TipoAnexo {
    /// O tipo de conteudo de quem baixa.
    pub fn mime(self) -> &'static str {
        match self {
            TipoAnexo::Pdf => "application/pdf",
            TipoAnexo::Png => "image/png",
            TipoAnexo::Jpeg => "image/jpeg",
            TipoAnexo::Webp => "image/webp",
        }
    }
}

/// Um anexo, sem o arquivo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Anexo {
    /// O id.
    pub id: i64,
    /// O nome para mostrar (vazio para quem nao ve dado pessoal: o nome do arquivo costuma ter o da pessoa).
    pub nome: String,
    /// O tipo.
    pub tipo: TipoAnexo,
    /// O tamanho, em bytes.
    pub bytes: i64,
    /// Quando foi anexado (UTC).
    pub criado_em: String,
    /// Quem anexou (vazio = o sistema).
    pub criado_por_nome: String,
}

/// Os anexos de uma ficha e os limites, para a tela dizer antes de enviar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Anexos {
    /// Do mais novo para o mais antigo.
    pub itens: Vec<Anexo>,
    /// `true` = os nomes sairam ocultos (perfil sem dado pessoal; o arquivo nao se baixa).
    pub mascarado: bool,
    /// O maior arquivo aceito, em bytes.
    pub teto_bytes: i64,
    /// Quantos anexos cabem numa ficha.
    pub por_ficha: i64,
}

/// Um arquivo para anexar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovoAnexo {
    /// O nome do arquivo como veio (so' para mostrar; o servidor tira caminho e caractere perigoso).
    pub nome: String,
    /// O conteudo em base64.
    pub conteudo: String,
}

/// O resultado de anexar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Anexado {
    /// O id do anexo.
    pub id: i64,
    /// `true` = o mesmo arquivo ja' estava na ficha: nada foi gravado e o id e' o do que ja' havia.
    pub repetido: bool,
}
