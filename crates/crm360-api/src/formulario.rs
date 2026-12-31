// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O formulario publico de um canal: `GET /f/{chave}` mostra, `POST /f/{chave}` recebe.
//!
//! E' HTML puro (nada de script): funciona em qualquer navegador, por link ou dentro da pagina de um site da lista do
//! canal (`frame-ancestors`). Contra robo: campo isca escondido (preenchido = responde "obrigado" e nao grava),
//! carimbo assinado com o horario em que a pagina foi montada (enviado em menos de 3 s ou depois de 2 h = recusado)
//! e limite de envios por endereco, que conta toda tentativa. O mesmo carimbo enviado duas vezes (duplo clique,
//! voltar e reenviar) entra uma vez so'. A campanha (`utm_*`) e a pagina vem do endereco; de onde a pessoa veio, do
//! cabecalho `Referer` da abertura.

use std::collections::BTreeMap;

use axum::body::Body;
use axum::extract::{Path, RawQuery, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use crm360_core::entrada::{self, OrigemPublica};
use crm360_core::erro::Erro;
use crm360_core::mensagens::{texto, Idioma};
use crm360_core::tempo;
use crm360_tipos::entrada::{Envio, TipoOrigem};

use crate::rotas::IpCliente;
use crate::Estado;

/// O maior corpo de envio do formulario, em bytes.
pub const CORPO_MAX: usize = 16 * 1024;

/// Marca a resposta que pode aparecer dentro de outra pagina: a borda nao poe `X-Frame-Options` nela (quem decide e'
/// o `frame-ancestors` da politica de conteudo, com os sites do canal).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Embutivel;

/// Os campos que a pessoa preenche, como vieram (para mostrar de novo quando ha' erro).
#[derive(Debug, Default, Clone)]
pub(crate) struct Valores(BTreeMap<String, String>);

impl Valores {
    fn de(pares: impl Iterator<Item = (String, String)>) -> Self {
        let mut m = BTreeMap::new();
        for (k, v) in pares {
            // o primeiro valor de cada campo vale; campo repetido nao soma texto
            m.entry(k).or_insert(v);
        }
        Valores(m)
    }

    fn get(&self, k: &str) -> &str {
        self.0.get(k).map(String::as_str).unwrap_or("")
    }

    fn envio(&self) -> Envio {
        Envio {
            nome: self.get("nome").into(),
            telefone: self.get("telefone").into(),
            email: self.get("email").into(),
            empresa: self.get("empresa").into(),
            mensagem: self.get("mensagem").into(),
            utm_source: self.get("utm_source").into(),
            utm_medium: self.get("utm_medium").into(),
            utm_campaign: self.get("utm_campaign").into(),
            utm_term: self.get("utm_term").into(),
            utm_content: self.get("utm_content").into(),
            pagina: self.get("pagina").into(),
            referencia: self.get("referencia").into(),
            marketing: !self.get("marketing").is_empty(),
            // vazio = nao disse qual viu (vale o vigente); o que nao e' um id nao e' de termo nenhum, e nao vale
            termo_id: match self.get("termo") {
                "" => None,
                // CALADO-OK: 0 nao e' termo: a entrada chega sem o aceite e com o aviso para quem decide
                v => Some(v.parse().unwrap_or(0)),
            },
            ..Envio::default()
        }
    }
}

/// O texto pronto para entrar em HTML (conteudo e atributo entre aspas duplas).
pub fn escapar(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            '\'' => s.push_str("&#39;"),
            _ => s.push(c),
        }
    }
    s
}

/// A politica de conteudo da pagina do formulario: sem script, estilo so' o da propria pagina, envio so' para ela
/// mesma, e dentro de outra pagina so' nos sites do canal.
pub fn politica(sites: &[String]) -> String {
    let ancestrais = if sites.is_empty() {
        "'none'".to_string()
    } else {
        sites.join(" ")
    };
    format!(
        "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; \
         frame-ancestors {ancestrais}"
    )
}

fn t(codigo: &str) -> String {
    texto(codigo, Idioma::PtBr).to_string()
}

const ESTILO: &str = "
:root{color-scheme:light dark;--fundo:#f4f6f5;--cartao:#fff;--texto:#1b2422;--suave:#56625f;--borda:#c9d2cf;
--primaria:#0f6e63;--sobre:#fff;--erro:#b3261e;--erro-fundo:#fde7e5}
@media (prefers-color-scheme:dark){:root{--fundo:#0e1413;--cartao:#182120;--texto:#e3ebe8;--suave:#a3b1ad;
--borda:#3a4744;--primaria:#5fd4c2;--sobre:#00201c;--erro:#ffb4ab;--erro-fundo:#410e0b}}
*{box-sizing:border-box}body{margin:0;font:16px/1.5 system-ui,-apple-system,Segoe UI,Roboto,sans-serif;
background:var(--fundo);color:var(--texto)}
main{max-width:520px;margin:0 auto;padding:16px}
.cartao{background:var(--cartao);border:1px solid var(--borda);border-radius:16px;padding:20px}
h1{font-size:20px;margin:0 0 4px}p{margin:0 0 16px;color:var(--suave)}
label{display:block;margin:0 0 14px;font-weight:600;font-size:14px}
label span{display:block;margin-bottom:6px}
input,textarea{width:100%;font:inherit;padding:10px 12px;border:1px solid var(--borda);border-radius:10px;
background:var(--cartao);color:var(--texto)}
textarea{min-height:96px;resize:vertical}
input:focus,textarea:focus{outline:2px solid var(--primaria);outline-offset:1px}
.marcar{display:flex;gap:10px;align-items:flex-start;font-weight:400}
.marcar input{width:20px;height:20px;margin:2px 0 0;flex:none}
button{width:100%;min-height:48px;border:0;border-radius:999px;background:var(--primaria);color:var(--sobre);
font:inherit;font-weight:700;cursor:pointer}
.erro{display:block;margin-top:6px;color:var(--erro);font-size:13px}
.falha{padding:10px 12px;border-radius:10px;background:var(--erro-fundo);color:var(--erro);font-weight:600;
margin-bottom:14px}
.isca{position:absolute;left:-10000px;width:1px;height:1px;overflow:hidden}
.legenda{font-size:12px;color:var(--suave);margin-top:12px}";

fn documento(titulo: &str, corpo: &str) -> String {
    format!(
        "<!doctype html><html lang=\"pt-BR\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta name=\"robots\" content=\"noindex\"><title>{}</title><style>{ESTILO}</style></head>\
         <body><main>{corpo}</main></body></html>",
        escapar(titulo)
    )
}

/// O formulario. `erros` = (campo, codigo do catalogo); `geral` = aviso acima de tudo.
pub(crate) fn pagina_do_formulario(
    o: &OrigemPublica,
    carimbo: &str,
    v: &Valores,
    erros: &[(String, String)],
    geral: Option<&str>,
) -> String {
    let erro_de = |campo: &str| {
        erros
            .iter()
            .find(|(c, _)| c == campo)
            .map(|(_, codigo)| {
                format!(
                    "<small class=\"erro\" id=\"erro-{campo}\">{}</small>",
                    escapar(&t(codigo))
                )
            })
            .unwrap_or_default()
    };
    let campo = |nome: &str, rotulo: &str, tipo: &str, extra: &str| {
        format!(
            "<label><span>{}</span><input name=\"{nome}\" id=\"{nome}\" type=\"{tipo}\" value=\"{}\" {extra}>{}</label>",
            escapar(rotulo),
            escapar(v.get(nome)),
            erro_de(nome)
        )
    };
    let escondidos: String = [
        "utm_source",
        "utm_medium",
        "utm_campaign",
        "utm_term",
        "utm_content",
        "pagina",
        "referencia",
    ]
    .iter()
    .map(|k| {
        format!(
            "<input type=\"hidden\" name=\"{k}\" value=\"{}\">",
            escapar(v.get(k))
        )
    })
    .collect();
    let marketing = match (o.termo_id, o.texto_termo.is_empty()) {
        (Some(termo), false) => {
            let marcado = if v.get("marketing").is_empty() {
                ""
            } else {
                "checked"
            };
            // o envio diz qual texto a pessoa viu: se outro for publicado antes de ela enviar, vale este
            format!(
                "<label class=\"marcar\"><input type=\"checkbox\" name=\"marketing\" id=\"marketing\" value=\"1\" {marcado}>\
                 <span>{}</span></label><input type=\"hidden\" name=\"termo\" value=\"{termo}\">",
                escapar(&o.texto_termo)
            )
        }
        _ => String::new(),
    };
    let aviso = geral
        .map(|g| {
            format!(
                "<div class=\"falha\" role=\"alert\" id=\"aviso\">{}</div>",
                escapar(&t(g))
            )
        })
        .unwrap_or_default();
    let corpo = format!(
        "<div class=\"cartao\"><h1>{titulo}</h1><p>{explica}</p>{aviso}\
         <form method=\"post\" novalidate>\
         {nome}{telefone}{email}{empresa}\
         <label><span>{rot_mensagem}</span><textarea name=\"mensagem\" id=\"mensagem\" maxlength=\"2000\">{mensagem}</textarea>{erro_mensagem}</label>\
         {marketing}\
         <div class=\"isca\" aria-hidden=\"true\"><label>Site<input name=\"site\" tabindex=\"-1\" autocomplete=\"off\"></label></div>\
         <input type=\"hidden\" name=\"carimbo\" value=\"{carimbo}\">{escondidos}\
         <button type=\"submit\" id=\"enviar\">{enviar}</button>\
         <div class=\"legenda\">{privacidade}</div></form></div>",
        titulo = escapar(&o.nome),
        explica = escapar(&t("formulario.explica")),
        nome = campo("nome", &t("formulario.nome"), "text", "autocomplete=\"name\" maxlength=\"200\" required"),
        telefone = campo("telefone", &t("formulario.telefone"), "tel", "autocomplete=\"tel\" maxlength=\"40\""),
        email = campo("email", &t("formulario.email"), "email", "autocomplete=\"email\" maxlength=\"200\""),
        empresa = campo("empresa", &t("formulario.empresa"), "text", "autocomplete=\"organization\" maxlength=\"200\""),
        rot_mensagem = escapar(&t("formulario.mensagem")),
        mensagem = escapar(v.get("mensagem")),
        erro_mensagem = erro_de("mensagem"),
        carimbo = escapar(carimbo),
        enviar = escapar(&t("formulario.enviar")),
        privacidade = escapar(&t("formulario.privacidade")),
    );
    documento(&o.nome, &corpo)
}

fn pagina_simples(titulo: &str, mensagem: &str, id: &str) -> String {
    documento(
        titulo,
        &format!(
            "<div class=\"cartao\" id=\"{id}\"><h1>{}</h1><p>{}</p></div>",
            escapar(titulo),
            escapar(mensagem)
        ),
    )
}

fn html(st: StatusCode, corpo: String, sites: &[String]) -> Response {
    let mut r = (st, corpo).into_response();
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    if let Ok(v) = HeaderValue::from_str(&politica(sites)) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    if !sites.is_empty() {
        r.extensions_mut().insert(Embutivel);
    }
    r
}

fn indisponivel() -> Response {
    html(
        StatusCode::NOT_FOUND,
        pagina_simples(
            &t("formulario.indisponivel"),
            &t("formulario.indisponivel_explica"),
            "indisponivel",
        ),
        &[],
    )
}

/// `sites` = os que podem embutir a pagina, quando ja' se sabe de que canal e'.
fn falha_interna(e: &Erro, sites: &[String]) -> Response {
    if let Erro::Ocupado(causa) = e {
        tracing::warn!(pedido = %crate::borda::id_do_pedido(), causa, "formulario recusado: banco ocupado");
        let pagina = pagina_simples(&t("formulario.falhou"), &t("geral.ocupado"), "ocupado");
        return crate::limite::com_espera(
            html(StatusCode::SERVICE_UNAVAILABLE, pagina, sites),
            crate::erro::ESPERA_DO_OCUPADO,
        );
    }
    tracing::error!(pedido = %crate::borda::id_do_pedido(), erro = %e, "erro interno no formulario");
    html(
        StatusCode::INTERNAL_SERVER_ERROR,
        pagina_simples(&t("formulario.falhou"), &t("geral.interno"), "falhou"),
        sites,
    )
}

/// O envio que nao entrou. Com o banco so' ocupado nada foi gravado: a pagina volta com o que a pessoa escreveu, e o mesmo
/// carimbo vale na segunda tentativa.
fn falha_no_envio(e: &Erro, o: &OrigemPublica, v: &Valores) -> Response {
    let Erro::Ocupado(causa) = e else {
        return falha_interna(e, &o.sites);
    };
    tracing::warn!(pedido = %crate::borda::id_do_pedido(), causa, "envio recusado: banco ocupado");
    let pagina = pagina_do_formulario(o, v.get("carimbo"), v, &[], Some("geral.ocupado"));
    crate::limite::com_espera(
        html(StatusCode::SERVICE_UNAVAILABLE, pagina, &o.sites),
        crate::erro::ESPERA_DO_OCUPADO,
    )
}

async fn canal(e: &Estado, chave: &str) -> Result<OrigemPublica, Box<Response>> {
    match entrada::origem_publica(&e.banco, chave, tempo::agora()).await {
        Ok(Some(o)) if o.tipo == TipoOrigem::Formulario => Ok(o),
        Ok(_) => Err(Box::new(indisponivel())),
        Err(x) => Err(Box::new(falha_interna(&x, &[]))),
    }
}

/// Os parametros da campanha que vieram no endereco e de onde a pessoa veio.
fn do_endereco(consulta: Option<&str>, h: &HeaderMap) -> Valores {
    let mut v = Valores::de(
        form_urlencoded::parse(consulta.unwrap_or("").as_bytes())
            .filter(|(k, _)| k.starts_with("utm_") || k == "pagina")
            .map(|(k, v)| (k.into_owned(), v.into_owned())),
    );
    if let Some(r) = h.get(header::REFERER).and_then(|v| v.to_str().ok()) {
        v.0.insert("referencia".into(), r.to_string());
    }
    v
}

pub(crate) async fn mostrar(
    State(e): State<Estado>,
    Path(chave): Path<String>,
    RawQuery(consulta): RawQuery,
    h: HeaderMap,
) -> Response {
    let o = match canal(&e, &chave).await {
        Ok(o) => o,
        Err(r) => return *r,
    };
    let carimbo = match entrada::carimbo(&e.banco, &chave, tempo::agora()).await {
        Ok(c) => c,
        Err(x) => return falha_interna(&x, &o.sites),
    };
    let v = do_endereco(consulta.as_deref(), &h);
    html(
        StatusCode::OK,
        pagina_do_formulario(&o, &carimbo, &v, &[], None),
        &o.sites,
    )
}

pub(crate) async fn receber(
    State(e): State<Estado>,
    IpCliente(ip): IpCliente,
    Path(chave): Path<String>,
    corpo: Body,
) -> Response {
    let agora = tempo::agora();
    if let Err(falta) = e
        .limite_de_formulario
        .tentar(crate::limite::chave(ip), std::time::Instant::now())
    {
        return crate::limite::com_espera(
            html(
                StatusCode::TOO_MANY_REQUESTS,
                pagina_simples(
                    &t("formulario.falhou"),
                    &t("entrada.muitos_envios"),
                    "muitos",
                ),
                &[],
            ),
            falta,
        );
    }
    let o = match canal(&e, &chave).await {
        Ok(o) => o,
        Err(r) => return *r,
    };
    let Ok(bytes) = axum::body::to_bytes(corpo, CORPO_MAX).await else {
        return html(
            StatusCode::PAYLOAD_TOO_LARGE,
            pagina_simples(&t("formulario.falhou"), &t("formulario.grande"), "grande"),
            &o.sites,
        );
    };
    let v =
        Valores::de(form_urlencoded::parse(&bytes).map(|(k, v)| (k.into_owned(), v.into_owned())));
    let obrigado = || {
        html(
            StatusCode::OK,
            pagina_simples(
                &t("formulario.obrigado"),
                &t("formulario.obrigado_explica"),
                "obrigado",
            ),
            &o.sites,
        )
    };
    // o robo que preenche tudo recebe a mesma resposta de quem enviou certo, e nada e' gravado
    if !v.get("site").is_empty() {
        return obrigado();
    }
    let carimbo_ok =
        match entrada::conferir_carimbo(&e.banco, &chave, v.get("carimbo"), agora).await {
            Ok(ok) => ok,
            Err(x) => return falha_no_envio(&x, &o, &v),
        };
    if !carimbo_ok {
        return refazer(
            &e,
            &o,
            &chave,
            &v,
            &[],
            Some("entrada.carimbo_invalido"),
            agora,
        )
        .await;
    }
    let referencia = format!("f:{}", v.get("carimbo"));
    match entrada::receber(&e.banco, o.id, &referencia, &v.envio(), agora).await {
        Ok(_) => obrigado(),
        Err(Erro::Campos(ps)) => {
            let erros: Vec<(String, String)> = ps
                .into_iter()
                .map(|p| (p.campo, p.codigo.to_string()))
                .collect();
            refazer(&e, &o, &chave, &v, &erros, None, agora).await
        }
        Err(x) => falha_no_envio(&x, &o, &v),
    }
}

/// O formulario de novo, com o que a pessoa escreveu, os erros e um carimbo novo.
async fn refazer(
    e: &Estado,
    o: &OrigemPublica,
    chave: &str,
    v: &Valores,
    erros: &[(String, String)],
    geral: Option<&str>,
    agora: time::OffsetDateTime,
) -> Response {
    let carimbo = match entrada::carimbo(&e.banco, chave, agora).await {
        Ok(c) => c,
        Err(x) => return falha_no_envio(&x, o, v),
    };
    html(
        StatusCode::UNPROCESSABLE_ENTITY,
        pagina_do_formulario(o, &carimbo, v, erros, geral),
        &o.sites,
    )
}

#[cfg(test)]
mod testes {
    use super::{escapar, politica};

    #[test]
    fn escapa_os_cinco_caracteres_do_html() {
        assert_eq!(
            escapar(r#"<a href="x" title='y'>&</a>"#),
            "&lt;a href=&quot;x&quot; title=&#39;y&#39;&gt;&amp;&lt;/a&gt;"
        );
        assert_eq!(escapar("São Paulo"), "São Paulo");
    }

    #[test]
    fn sem_site_ninguem_embute_e_com_sites_so_eles() {
        assert!(politica(&[]).ends_with("frame-ancestors 'none'"));
        let p = politica(&[
            "https://a.exemplo.com.br".into(),
            "https://b.exemplo.com.br".into(),
        ]);
        assert!(
            p.ends_with("frame-ancestors https://a.exemplo.com.br https://b.exemplo.com.br"),
            "{p}"
        );
        assert!(p.starts_with("default-src 'none'"), "{p}");
    }
}
