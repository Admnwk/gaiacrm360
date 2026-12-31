// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Anexos da ficha: listar, anexar, baixar e remover.
//!
//! O arquivo chega em base64 dentro do JSON, como na importacao; so' a rota de anexar aceita corpo maior (o arquivo
//! de 10 MB em base64 passa de 13 MB). Baixar entrega sempre como download, nunca para abrir no navegador.

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use crm360_core::{anexo, tempo, visto};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::anexo::{Anexado, Anexos, NovoAnexo};
use crm360_tipos::erro::Envelope;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::caminho::Caminho;
use crate::erro::{Corpo, Res};
use crate::logado::Logado;
use crate::Estado;

/// O maior corpo da rota de anexar: o arquivo de 10 MB em base64 e o nome.
pub(crate) const CORPO_MAX: usize = 15 * 1024 * 1024;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    let grande = OpenApiRouter::new()
        .routes(routes!(anexos_da_ficha, anexar))
        .layer(DefaultBodyLimit::max(CORPO_MAX));
    OpenApiRouter::new()
        .merge(grande)
        .routes(routes!(baixar_anexo, remover_anexo))
}

/// `Content-Disposition` de download com o nome saneado: `filename` so' com ASCII seguro (aspas e quebra de linha
/// nao fecham nem partem o cabecalho) e o nome inteiro, com acento, em `filename*` (RFC 6266 e RFC 5987).
pub(crate) fn disposicao(nome: &str) -> HeaderValue {
    let nome: String = nome
        .chars()
        .filter(|c| !c.is_control())
        .take(anexo::NOME_MAX)
        .collect();
    let ascii: String = nome
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " ._-()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let ascii = match ascii.trim() {
        "" => "arquivo",
        a => a,
    };
    let mut codificado = String::with_capacity(nome.len() * 3);
    for b in nome.bytes() {
        if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b) {
            codificado.push(char::from(b));
        } else {
            codificado.push_str(&format!("%{b:02X}"));
        }
    }
    HeaderValue::from_str(&format!(
        "attachment; filename=\"{ascii}\"; filename*=UTF-8''{codificado}"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

/// Os anexos da ficha, do mais novo, e os limites. Para quem nao ve dado pessoal, sem os nomes.
#[utoipa::path(get, path = "/pessoas/{id}/anexos", tag = "pessoas", params(("id" = i64, Path, description = "Id da pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Anexos), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn anexos_da_ficha(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Anexos>> {
    s.exigir(Permissao::PessoaLer)?;
    Ok(Json(anexo::listar(&e.banco, id, s.visao()).await?))
}

/// Anexa um arquivo (PDF, PNG, JPEG ou WebP, ate' 10 MB, conferido pelos bytes) a ficha. O mesmo arquivo de novo
/// devolve o que ja' existe (`repetido`, 200) e nao grava nada.
#[utoipa::path(post, path = "/pessoas/{id}/anexos", tag = "pessoas", request_body = NovoAnexo,
    params(("id" = i64, Path, description = "Id da pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Anexado), (status = 200, body = Anexado, description = "o mesmo arquivo ja' estava na ficha"),
        (status = 409, body = Envelope, description = "anexo.limite"),
        (status = 413, body = Envelope, description = "geral.corpo_grande"),
        (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn anexar(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(n): Corpo<NovoAnexo>,
) -> Res<(StatusCode, Json<Anexado>)> {
    s.exigir(Permissao::PessoaEscrever)?;
    let r = anexo::anexar(&e.banco, id, &n, &s.autor()).await?;
    let st = if r.repetido {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((st, Json(r)))
}

/// Baixa o arquivo. So' para quem ve dado pessoal (o anexo e' documento da pessoa); fica na trilha de quem viu.
#[utoipa::path(get, path = "/anexos/{id}", tag = "pessoas", params(("id" = i64, Path, description = "Id do anexo")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, description = "O arquivo, como download", content_type = "application/octet-stream"),
        (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn baixar_anexo(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Response> {
    s.exigir(Permissao::PessoaLer)?;
    s.exigir(Permissao::DadoPessoalVer)?;
    let a = anexo::baixar(&e.banco, id, s.visao()).await?;
    visto::ficha(&e.banco, s.eu.id, a.pessoa_id, tempo::agora()).await?;
    let mut r = a.dados.into_response();
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(a.tipo.mime()),
    );
    h.insert(header::CONTENT_DISPOSITION, disposicao(&a.nome));
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    Ok(r)
}

/// Remove o anexo: o arquivo some; a linha do tempo guarda o tipo e o tamanho.
#[utoipa::path(delete, path = "/anexos/{id}", tag = "pessoas", params(("id" = i64, Path, description = "Id do anexo")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn remover_anexo(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<StatusCode> {
    s.exigir(Permissao::PessoaEscrever)?;
    anexo::remover(&e.banco, id, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod testes {
    use super::disposicao;

    #[test]
    fn o_nome_nao_fecha_as_aspas_nem_parte_o_cabecalho() {
        let v = disposicao("a\"b\r\nX-Injetado: 1.pdf");
        let t = v.to_str().unwrap();
        assert_eq!(
            t,
            "attachment; filename=\"a_bX-Injetado_ 1.pdf\"; filename*=UTF-8''a%22bX-Injetado%3A%201.pdf"
        );
    }

    #[test]
    fn o_acento_vai_inteiro_no_filename_estrela() {
        let t = disposicao("Contrato São.pdf").to_str().unwrap().to_string();
        assert!(t.contains("filename=\"Contrato S_o.pdf\""), "{t}");
        assert!(
            t.contains("filename*=UTF-8''Contrato%20S%C3%A3o.pdf"),
            "{t}"
        );
        assert_eq!(
            disposicao("çã").to_str().unwrap(),
            "attachment; filename=\"__\"; filename*=UTF-8''%C3%A7%C3%A3"
        );
        assert!(disposicao("")
            .to_str()
            .unwrap()
            .contains("filename=\"arquivo\""));
    }
}
