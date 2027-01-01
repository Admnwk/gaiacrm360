// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A API de ponta a ponta, sem abrir porta: cada teste monta o roteador sobre um banco novo em memoria e manda
//! pedidos com `oneshot`.

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use crm360_api::{roteador, Config, Estado, CABECALHO_ID};
use crm360_core::banco::Banco;
use crm360_core::evento::Autor;
use crm360_core::usuario;
use crm360_tipos::acesso::{NovoUsuario, Perfil};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

const NOVA: &str = "cafe com leite toda manha";
const CPF: &str = "52998224725";

struct Resp {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    corpo: Value,
}

struct Api {
    app: Router,
    banco: Banco,
}

impl Api {
    async fn nova() -> Self {
        Self::com_cookie(true).await
    }

    async fn com_cookie(cookie_seguro: bool) -> Self {
        let banco = Banco::em_memoria().await.unwrap();
        let app = roteador(Estado::novo(
            banco.clone(),
            Config {
                cookie_seguro,
                entradas_por_minuto: 10,
                ..Config::default()
            },
        ));
        Self { app, banco }
    }

    async fn pedir(&self, req: Request<Body>) -> Resp {
        let r = self.app.clone().oneshot(req).await.unwrap();
        let status = r.status();
        let headers = r.headers().clone();
        let bytes = r.into_body().collect().await.unwrap().to_bytes();
        let corpo = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        Resp {
            status,
            headers,
            corpo,
        }
    }

    async fn get(&self, uri: &str, token: Option<&str>) -> Resp {
        let mut b = Request::get(uri);
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        self.pedir(b.body(Body::empty()).unwrap()).await
    }

    async fn enviar(&self, metodo: &str, uri: &str, token: Option<&str>, corpo: Value) -> Resp {
        let mut b = Request::builder()
            .method(metodo)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        self.pedir(b.body(Body::from(corpo.to_string())).unwrap())
            .await
    }

    /// Cria o usuario, entra, troca a senha provisoria e devolve o token.
    async fn logado(&self, login: &str, perfil: Perfil) -> String {
        usuario::criar(
            &self.banco,
            NovoUsuario {
                login: login.into(),
                nome: login.into(),
                perfil,
                senha: "senha provisoria longa".into(),
                email: String::new(),
            },
            &Autor::sistema(),
        )
        .await
        .unwrap();
        let r = self
            .enviar(
                "POST",
                "/api/v1/sessao",
                None,
                json!({"login": login, "senha": "senha provisoria longa"}),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
        let t = r.corpo["token"].as_str().unwrap().to_string();
        let r = self
            .enviar(
                "PUT",
                "/api/v1/eu/senha",
                Some(&t),
                json!({"atual": "senha provisoria longa", "nova": NOVA}),
            )
            .await;
        assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
        t
    }
}

/// Os segundos do `Retry-After` do 429.
fn espera(h: &axum::http::HeaderMap) -> u64 {
    h.get(header::RETRY_AFTER)
        .expect("429 sem Retry-After")
        .to_str()
        .unwrap()
        .parse()
        .unwrap()
}

fn id_do_cabecalho(r: &Resp) -> String {
    r.headers
        .get(CABECALHO_ID)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string()
}

// ------------------------------------------------------------------ borda

#[tokio::test]
async fn todo_pedido_tem_id_gerado_no_servidor_e_cabecalhos_de_seguranca() {
    let api = Api::nova().await;
    let req = Request::get("/api/v1/saude")
        .header(CABECALHO_ID, "id-escolhido-pelo-cliente")
        .body(Body::empty())
        .unwrap();
    let r = api.pedir(req).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo["ok"], true);
    let id = id_do_cabecalho(&r);
    assert_eq!(id.len(), 32);
    assert!(id.chars().all(|c| c.is_ascii_hexdigit()), "{id}");
    assert_eq!(r.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(r.headers[header::X_FRAME_OPTIONS], "DENY");
    assert_eq!(r.headers[header::CACHE_CONTROL], "no-store");
}

#[tokio::test]
async fn erro_vem_no_envelope_com_o_mesmo_id_do_cabecalho() {
    let api = Api::nova().await;
    let r = api.get("/api/v1/pessoas", None).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.corpo["erro"]["codigo"], "sessao.expirada");
    assert!(!r.corpo["erro"]["mensagem"].as_str().unwrap().is_empty());
    assert_eq!(r.corpo["erro"]["id"], id_do_cabecalho(&r));
    let r = api.get("/api/v1/nao-existe", None).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.nao_encontrado");
    let r = api.get("/outra-coisa", None).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn corpo_invalido_diz_o_campo_e_nao_repete_o_valor() {
    let api = Api::nova().await;
    let t = api.logado("ana", Perfil::Vendedor).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&t),
            json!({"nome": "Helena", "tipo": "valor-secreto-xyz"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "tipo");
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "geral.requisicao_invalida"
    );
    assert!(
        !r.corpo.to_string().contains("valor-secreto-xyz"),
        "{}",
        r.corpo
    );
    let req = Request::post("/api/v1/pessoas")
        .header(header::AUTHORIZATION, format!("Bearer {t}"))
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(
        api.pedir(req).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let r = api
        .get("/api/v1/pessoas?estagio=valor-secreto-xyz", Some(&t))
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "estagio");
    assert!(!r.corpo.to_string().contains("valor-secreto-xyz"));
}

#[tokio::test]
async fn erro_interno_nao_mostra_o_detalhe() {
    let api = Api::nova().await;
    let t = api.logado("ana", Perfil::Vendedor).await;
    api.banco.fechar().await;
    let r = api.get("/api/v1/pessoas", Some(&t)).await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.interno");
    let texto = r.corpo.to_string().to_lowercase();
    assert!(
        !texto.contains("pool") && !texto.contains("sql") && !texto.contains("closed"),
        "{texto}"
    );
    assert_eq!(r.corpo["erro"]["id"], id_do_cabecalho(&r));
}

// ------------------------------------------------------------------ sessao

#[tokio::test]
async fn primeira_entrada_com_senha_provisoria_so_deixa_trocar_a_senha() {
    let api = Api::nova().await;
    let senha = usuario::semear_administrador(&api.banco)
        .await
        .unwrap()
        .unwrap();
    let r = api
        .enviar(
            "POST",
            "/api/v1/sessao",
            None,
            json!({"login": "admin", "senha": senha}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let cookie = r.headers[header::SET_COOKIE].to_str().unwrap().to_string();
    for parte in [
        "__Host-crm360_sessao=",
        "HttpOnly",
        "SameSite=Strict",
        "Secure",
        "Path=/",
    ] {
        assert!(cookie.contains(parte), "{cookie}");
    }
    assert_eq!(r.corpo["eu"]["trocar_senha"], true);
    let t = r.corpo["token"].as_str().unwrap().to_string();
    let r = api.get("/api/v1/pessoas", Some(&t)).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.corpo["erro"]["codigo"], "sessao.senha_provisoria");
    assert_eq!(api.get("/api/v1/eu", Some(&t)).await.status, StatusCode::OK);
    // nem as rotas sem permissao propria
    for uri in ["/api/v1/busca?q=ana", "/api/v1/eu/avisos"] {
        let r = api.get(uri, Some(&t)).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{uri}");
        assert_eq!(r.corpo["erro"]["codigo"], "sessao.senha_provisoria");
    }
    let ligar = json!({"lead": true, "resumo": true});
    let r = api
        .enviar("PUT", "/api/v1/eu/avisos", Some(&t), ligar)
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{:?}", r.corpo);
    let r = api
        .enviar(
            "PUT",
            "/api/v1/eu/senha",
            Some(&t),
            json!({"atual": senha, "nova": NOVA}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(
        api.get("/api/v1/pessoas", Some(&t)).await.status,
        StatusCode::OK
    );
    // sair encerra e apaga o cookie
    let req = Request::delete("/api/v1/sessao")
        .header(header::AUTHORIZATION, format!("Bearer {t}"))
        .body(Body::empty())
        .unwrap();
    let r = api.pedir(req).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert!(r.headers[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .contains("Max-Age=0"));
    assert_eq!(
        api.get("/api/v1/eu", Some(&t)).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn credencial_errada_da_sempre_a_mesma_resposta() {
    let api = Api::nova().await;
    api.logado("ana", Perfil::Vendedor).await;
    let a = api
        .enviar(
            "POST",
            "/api/v1/sessao",
            None,
            json!({"login": "ana", "senha": "errada errada errada"}),
        )
        .await;
    let b = api
        .enviar(
            "POST",
            "/api/v1/sessao",
            None,
            json!({"login": "ninguem", "senha": "errada errada errada"}),
        )
        .await;
    assert_eq!(a.status, StatusCode::UNAUTHORIZED);
    assert_eq!(a.status, b.status);
    assert_eq!(a.corpo["erro"]["codigo"], b.corpo["erro"]["codigo"]);
    assert_eq!(a.corpo["erro"]["mensagem"], b.corpo["erro"]["mensagem"]);
}

#[tokio::test]
async fn muitas_entradas_do_mesmo_ip_esperam() {
    let api = Api::nova().await;
    let ip: SocketAddr = "192.0.2.7:5000".parse().unwrap();
    let mut ultimo = StatusCode::OK;
    let mut cabecalhos = axum::http::HeaderMap::new();
    for i in 0..11 {
        let mut req = Request::post("/api/v1/sessao")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"login": format!("u{i}"), "senha": "errada errada errada"}).to_string(),
            ))
            .unwrap();
        req.extensions_mut().insert(ConnectInfo(ip));
        let r = api.pedir(req).await;
        ultimo = r.status;
        cabecalhos = r.headers;
        if i < 10 {
            assert_eq!(ultimo, StatusCode::UNAUTHORIZED, "tentativa {i}");
        }
    }
    assert_eq!(ultimo, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        (1..=60).contains(&espera(&cabecalhos)),
        "a janela e' de 1 minuto"
    );
}

#[tokio::test]
async fn sem_endereco_do_cliente_o_limite_de_entrada_vale_igual() {
    // servidor montado sem ConnectInfo: todos dividem a mesma conta, o limite nao some calado
    let api = Api::nova().await;
    let mut ultimo = StatusCode::OK;
    for i in 0..11 {
        let req = Request::post("/api/v1/sessao")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"login": format!("u{i}"), "senha": "errada errada errada"}).to_string(),
            ))
            .unwrap();
        ultimo = api.pedir(req).await.status;
        if i < 10 {
            assert_eq!(ultimo, StatusCode::UNAUTHORIZED, "tentativa {i}");
        }
    }
    assert_eq!(ultimo, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn atras_do_tunel_o_limite_de_entrada_e_por_cliente() {
    // Pelo tunel local o par e' sempre o proprio computador: o limite conta pelo endereco que o tunel informa,
    // senao um cliente que erra a senha faz todos os outros esperarem.
    let api = Api::nova().await;
    let par: SocketAddr = "127.0.0.1:5000".parse().unwrap();
    let pedido = |i: usize, cf: &str| {
        let mut req = Request::post("/api/v1/sessao")
            .header(header::CONTENT_TYPE, "application/json")
            .header("cf-connecting-ip", cf)
            .body(Body::from(
                json!({"login": format!("u{i}"), "senha": "errada errada errada"}).to_string(),
            ))
            .unwrap();
        req.extensions_mut().insert(ConnectInfo(par));
        req
    };
    for i in 0..10 {
        let r = api.pedir(pedido(i, "198.51.100.1")).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "tentativa {i}");
    }
    let r = api.pedir(pedido(10, "198.51.100.1")).await;
    assert_eq!(
        r.status,
        StatusCode::TOO_MANY_REQUESTS,
        "o que errou espera"
    );
    let r = api.pedir(pedido(11, "198.51.100.2")).await;
    assert_eq!(
        r.status,
        StatusCode::UNAUTHORIZED,
        "o outro cliente nao espera"
    );
}

#[tokio::test]
async fn atras_de_outro_proxy_o_cliente_nao_escolhe_o_endereco_do_limite() {
    // O nginx acrescenta o endereco de quem pediu ao fim do `X-Forwarded-For` e repassa o `CF-Connecting-IP` como o
    // cliente escreveu: trocar esse valor a cada pedido nao pode fugir do limite.
    let api = Api::nova().await;
    let par: SocketAddr = "127.0.0.1:5000".parse().unwrap();
    let pedido = |i: usize, cf: String, xff: &str| {
        let mut req = Request::post("/api/v1/sessao")
            .header(header::CONTENT_TYPE, "application/json")
            .header("cf-connecting-ip", cf)
            .header("x-forwarded-for", xff)
            .body(Body::from(
                json!({"login": format!("u{i}"), "senha": "errada errada errada"}).to_string(),
            ))
            .unwrap();
        req.extensions_mut().insert(ConnectInfo(par));
        req
    };
    for i in 0..10 {
        let r = api
            .pedir(pedido(
                i,
                format!("203.0.113.{i}"),
                "10.9.9.9, 198.51.100.1",
            ))
            .await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "tentativa {i}");
    }
    let r = api
        .pedir(pedido(10, "203.0.113.10".into(), "10.8.8.8, 198.51.100.1"))
        .await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    let r = api
        .pedir(pedido(11, "198.51.100.1".into(), "198.51.100.2"))
        .await;
    assert_eq!(
        r.status,
        StatusCode::UNAUTHORIZED,
        "o outro cliente nao espera"
    );
}

#[tokio::test]
async fn aviso_do_login_nao_sai_para_quem_chega_por_proxy() {
    let api = Api::nova().await;
    usuario::semear_administrador(&api.banco).await.unwrap();
    for (nome, valor) in [
        ("x-forwarded-for", "200.1.2.3"),
        ("x-real-ip", "200.1.2.3"),
        // o que o cliente escreve para parecer o proprio computador
        ("x-forwarded-for", "127.0.0.1"),
        ("cf-connecting-ip", "127.0.0.1"),
        ("cf-connecting-ip", "nada"),
    ] {
        let mut req = Request::get("/api/v1/sessao/aviso")
            .header(nome, valor)
            .body(Body::empty())
            .unwrap();
        let par: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        req.extensions_mut().insert(ConnectInfo(par));
        let r = api.pedir(req).await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
        assert_eq!(r.corpo["senha_na_janela"], false, "{nome}: {valor}");
    }
}

#[tokio::test]
async fn aviso_do_login_so_na_propria_maquina_com_senha_provisoria() {
    let api = Api::nova().await;
    let provisoria = usuario::semear_administrador(&api.banco)
        .await
        .unwrap()
        .unwrap();
    let aviso = |par: Option<&str>, cf: Option<&str>| {
        let mut b = Request::get("/api/v1/sessao/aviso");
        if let Some(c) = cf {
            b = b.header("cf-connecting-ip", c);
        }
        let mut req = b.body(Body::empty()).unwrap();
        if let Some(p) = par {
            let p: SocketAddr = p.parse().unwrap();
            req.extensions_mut().insert(ConnectInfo(p));
        }
        req
    };
    let ve = |r: Resp| {
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
        r.corpo["senha_na_janela"].as_bool().unwrap()
    };
    assert!(ve(api.pedir(aviso(Some("127.0.0.1:5000"), None)).await));
    assert!(
        !ve(api
            .pedir(aviso(Some("127.0.0.1:5000"), Some("200.1.2.3")))
            .await),
        "pelo tunel"
    );
    assert!(
        !ve(api.pedir(aviso(Some("192.168.0.10:5000"), None)).await),
        "da rede"
    );
    assert!(!ve(api.pedir(aviso(None, None)).await), "sem endereco");
    let r = api
        .enviar(
            "POST",
            "/api/v1/sessao",
            None,
            json!({"login": "admin", "senha": provisoria}),
        )
        .await;
    let t = r.corpo["token"].as_str().unwrap().to_string();
    let r = api
        .enviar(
            "PUT",
            "/api/v1/eu/senha",
            Some(&t),
            json!({"atual": provisoria, "nova": NOVA}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    assert!(
        !ve(api.pedir(aviso(Some("127.0.0.1:5000"), None)).await),
        "depois da troca"
    );
}

#[tokio::test]
async fn com_https_so_o_cookie_host_vale_e_o_bearer_ignora_maiusculas() {
    async fn lista(api: &Api, cookie: Option<String>, auth: Option<String>) -> StatusCode {
        let mut b = Request::get("/api/v1/pessoas");
        if let Some(c) = cookie {
            b = b.header(header::COOKIE, c);
        }
        if let Some(a) = auth {
            b = b.header(header::AUTHORIZATION, a);
        }
        api.pedir(b.body(Body::empty()).unwrap()).await.status
    }
    let api = Api::nova().await;
    let t = api.logado("ana", Perfil::Vendedor).await;
    assert_eq!(
        lista(&api, Some(format!("__Host-crm360_sessao={t}")), None).await,
        StatusCode::OK
    );
    assert_eq!(
        lista(&api, Some(format!("crm360_sessao={t}")), None).await,
        StatusCode::UNAUTHORIZED,
        "sem o prefixo, o cookie pode ter sido plantado por outro site do dominio"
    );
    for esquema in ["Bearer", "bearer", "BEARER"] {
        assert_eq!(
            lista(&api, None, Some(format!("{esquema} {t}"))).await,
            StatusCode::OK,
            "{esquema}"
        );
    }
    // rede local em http: sem Secure o navegador recusaria o prefixo, o nome e' o simples
    let local = Api::com_cookie(false).await;
    let t = local.logado("ana", Perfil::Vendedor).await;
    assert_eq!(
        lista(&local, Some(format!("crm360_sessao={t}")), None).await,
        StatusCode::OK
    );
}

#[tokio::test]
async fn cookie_vale_so_na_propria_origem_para_mudar_algo() {
    let api = Api::nova().await;
    let t = api.logado("ana", Perfil::Vendedor).await;
    let pedido = |origem: Option<&str>, site: Option<&str>| {
        let mut b = Request::post("/api/v1/pessoas")
            .header(header::HOST, "crm.exemplo.com.br")
            .header(header::COOKIE, format!("outro=1; __Host-crm360_sessao={t}"))
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(o) = origem {
            b = b.header(header::ORIGIN, o);
        }
        if let Some(s) = site {
            b = b.header("sec-fetch-site", s);
        }
        b.body(Body::from(
            json!({"nome": "Helena Prado", "ignorar_parecidas": true}).to_string(),
        ))
        .unwrap()
    };
    assert_eq!(
        api.pedir(pedido(
            Some("https://crm.exemplo.com.br"),
            Some("same-origin")
        ))
        .await
        .status,
        StatusCode::CREATED
    );
    assert_eq!(
        api.pedir(pedido(None, None)).await.status,
        StatusCode::CREATED
    );
    assert_eq!(
        api.pedir(pedido(Some("https://outro.exemplo.com.br"), None))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        api.pedir(pedido(None, Some("cross-site"))).await.status,
        StatusCode::FORBIDDEN
    );
    // leitura pelo cookie vale de qualquer jeito; o token no cabecalho nao depende de origem
    let req = Request::get("/api/v1/pessoas")
        .header(header::COOKIE, format!("__Host-crm360_sessao={t}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(api.pedir(req).await.status, StatusCode::OK);
}

// ------------------------------------------------------------------ pessoas

#[tokio::test]
async fn cadastro_duplicidade_ficha_nota_e_exclusao_pela_api() {
    let api = Api::nova().await;
    let t = api.logado("ana", Perfil::Gestor).await;
    let helena = json!({"nome": "Helena Prado", "documento": CPF, "contatos": [{"tipo": "whatsapp", "valor": "(34) 99999-0000"}]});
    let r = api
        .enviar("POST", "/api/v1/pessoas", Some(&t), helena)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();

    let r = api.enviar("POST", "/api/v1/pessoas", Some(&t), json!({"nome": "H. Prado", "contatos": [{"tipo": "telefone", "valor": "34 9999-0000"}]})).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.duplicidade");
    assert_eq!(r.corpo["erro"]["parecidas"][0]["id"], id);

    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&t),
            json!({"nome": " ", "documento": "52998224724"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    let campos: Vec<&str> = r.corpo["erro"]["campos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["campo"].as_str().unwrap())
        .collect();
    assert_eq!(campos, ["nome", "documento"]);

    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/pessoas/{id}/notas"),
            Some(&t),
            json!({"texto": "Pediu proposta"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED);
    let r = api.get(&format!("/api/v1/pessoas/{id}"), Some(&t)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo["pessoa"]["documento"], CPF);
    assert_eq!(r.corpo["resumo"]["dias_sem_contato"], 0);
    let rev = r.corpo["pessoa"]["rev"].as_i64().unwrap();

    let r = api
        .get(&format!("/api/v1/pessoas/{id}/eventos?limite=1"), Some(&t))
        .await;
    assert_eq!(r.corpo["itens"][0]["tipo"], "pessoa.nota");
    assert!(r.corpo["proxima"].is_i64());

    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/pessoas/{id}"),
            Some(&t),
            json!({"tipo": "pf", "nome": "Helena Souza", "fantasia": "", "documento": "", "nascimento": "",
                   "estagio": "interessado", "origem": "", "responsavel_id": null, "observacao": "", "contatos": [],
                   "enderecos": [], "tags": [], "vinculos": [], "rev": rev + 5}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.conflito");

    let req = Request::delete(format!("/api/v1/pessoas/{id}?rev={rev}"))
        .header(header::AUTHORIZATION, format!("Bearer {t}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(api.pedir(req).await.status, StatusCode::NO_CONTENT);
    assert_eq!(
        api.get(&format!("/api/v1/pessoas/{id}"), Some(&t))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn cada_perfil_ve_e_faz_so_o_que_pode() {
    let api = Api::nova().await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let r = api.enviar("POST", "/api/v1/pessoas", Some(&gestor), json!({"nome": "Helena Prado", "documento": CPF, "contatos": [{"tipo": "email", "valor": "helena@exemplo.com.br"}]})).await;
    let id = r.corpo["id"].as_i64().unwrap();

    let r = api
        .get(&format!("/api/v1/pessoas/{id}"), Some(&leitor))
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo["mascarado"], true);
    assert_ne!(r.corpo["pessoa"]["documento"], CPF);
    assert!(!r.corpo["contatos"][0]["valor"]
        .as_str()
        .unwrap()
        .contains("helena@"));
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&leitor),
            json!({"nome": "Outra"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.sem_permissao");

    let req = Request::delete(format!("/api/v1/pessoas/{id}?rev=1"))
        .header(header::AUTHORIZATION, format!("Bearer {vendedor}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        api.pedir(req).await.status,
        StatusCode::FORBIDDEN,
        "vendedor nao exclui"
    );
    assert_eq!(
        api.get("/api/v1/usuarios", Some(&gestor)).await.status,
        StatusCode::FORBIDDEN,
        "gestor nao mexe em usuario"
    );
    let r = api.get("/api/v1/trilha?alvo=usuario", Some(&gestor)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .all(|e| e["tipo"].as_str().unwrap().starts_with("sessao.")
            || e["tipo"].as_str().unwrap().starts_with("usuario.")));
    assert_eq!(
        api.get("/api/v1/trilha", Some(&vendedor)).await.status,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn parametro_de_caminho_so_existe_se_esta_no_caminho() {
    // filtro de consulta (`?grupo=`, `?rev=`) publicado como parametro de caminho obrigatorio faz o cliente gerado
    // pelo contrato montar a URL errada
    let api = Api::nova().await;
    let r = api.get("/api/v1/openapi.json", None).await;
    let mut errados = Vec::new();
    for (caminho, metodos) in r.corpo["paths"].as_object().unwrap() {
        for (metodo, op) in metodos.as_object().unwrap() {
            for p in op["parameters"].as_array().into_iter().flatten() {
                let nome = p["name"].as_str().unwrap();
                if p["in"] == "path" && !caminho.contains(&format!("{{{nome}}}")) {
                    errados.push(format!("{metodo} {caminho}: {nome}"));
                }
            }
        }
    }
    assert!(errados.is_empty(), "{}", errados.join("\n"));
}

#[tokio::test]
async fn registro_por_meio_grava_filtra_conta_e_o_leitor_ve_o_meio_sem_o_texto() {
    let api = Api::nova().await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&vendedor),
            json!({"nome": "Helena Prado"}),
        )
        .await;
    let helena = r.corpo["id"].as_i64().unwrap();
    let notas = format!("/api/v1/pessoas/{helena}/notas");
    for corpo in [
        json!({"texto": "confirmou a entrega", "tipo": "ligacao"}),
        json!({"texto": "mandou a foto", "tipo": "whatsapp"}),
        json!({"texto": "prefere de manha"}),
        json!({"texto": "ligou de volta", "tipo": "ligacao"}),
    ] {
        let r = api.enviar("POST", &notas, Some(&vendedor), corpo).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.corpo);
    }
    // meio que nao existe: recusado, nada gravado
    let r = api
        .enviar(
            "POST",
            &notas,
            Some(&vendedor),
            json!({"texto": "x", "tipo": "telegrama"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);

    let r = api
        .get(
            &format!("/api/v1/pessoas/{helena}/eventos?registro=ligacao"),
            Some(&vendedor),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let textos: Vec<&str> = r.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["dados"]["texto"].as_str().unwrap())
        .collect();
    assert_eq!(textos, ["ligou de volta", "confirmou a entrega"]);
    let r = api
        .get(
            &format!("/api/v1/pessoas/{helena}/eventos?registro=nota"),
            Some(&vendedor),
        )
        .await;
    assert_eq!(r.corpo["itens"].as_array().unwrap().len(), 1);
    assert!(r.corpo["itens"][0]["dados"].get("tipo").is_none());
    let r = api
        .get(
            &format!("/api/v1/pessoas/{helena}/eventos?registro=telegrama"),
            Some(&vendedor),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);

    let r = api
        .get(&format!("/api/v1/pessoas/{helena}"), Some(&vendedor))
        .await;
    assert_eq!(r.corpo["resumo"]["notas"], 4);
    assert_eq!(
        r.corpo["resumo"]["registros"],
        json!([
            {"tipo": "nota", "quantos": 1},
            {"tipo": "ligacao", "quantos": 2},
            {"tipo": "whatsapp", "quantos": 1}
        ])
    );

    // o perfil consulta ve o meio e nao o texto
    let r = api
        .get(
            &format!("/api/v1/pessoas/{helena}/eventos?registro=whatsapp"),
            Some(&leitor),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let e = &r.corpo["itens"][0];
    assert_eq!(e["dados"]["tipo"], "whatsapp");
    assert!(e["dados"].get("texto").is_none(), "{e}");
    assert_eq!(e["oculto"], true);
}

#[tokio::test]
async fn edicao_pede_etiquetas_responsaveis_empresas_e_o_recorte_da_linha_do_tempo() {
    let api = Api::nova().await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&vendedor),
            json!({"tipo": "pj", "nome": "Padaria Prado", "tags": ["atacado"]}),
        )
        .await;
    let empresa = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&vendedor),
            json!({"nome": "Helena Prado", "tags": ["vip", "atacado"]}),
        )
        .await;
    let helena = r.corpo["id"].as_i64().unwrap();
    api.enviar(
        "POST",
        &format!("/api/v1/pessoas/{helena}/notas"),
        Some(&vendedor),
        json!({"texto": "Pediu proposta"}),
    )
    .await;

    // o leitor tambem le: o filtro da lista usa as etiquetas
    let r = api.get("/api/v1/etiquetas", Some(&leitor)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo[0], json!({"nome": "atacado", "pessoas": 2}));
    assert_eq!(r.corpo[1], json!({"nome": "vip", "pessoas": 1}));

    let r = api.get("/api/v1/responsaveis", Some(&vendedor)).await;
    assert_eq!(r.status, StatusCode::OK);
    let nomes: Vec<&str> = r
        .corpo
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["nome"].as_str().unwrap())
        .collect();
    assert_eq!(nomes, ["leitor", "vendedor"]);
    assert!(r.corpo[0].get("login").is_none(), "so' id e nome");

    let r = api
        .get("/api/v1/pessoas?tipo=pj&texto=prado", Some(&vendedor))
        .await;
    let ids: Vec<i64> = r.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, [empresa]);

    let r = api
        .get(
            &format!("/api/v1/pessoas/{helena}/eventos?grupo=notas"),
            Some(&vendedor),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo["itens"].as_array().unwrap().len(), 1);
    assert_eq!(r.corpo["itens"][0]["tipo"], "pessoa.nota");
    let r = api
        .get(
            &format!("/api/v1/pessoas/{helena}/eventos?grupo=mudancas"),
            Some(&vendedor),
        )
        .await;
    assert_eq!(r.corpo["itens"][0]["tipo"], "pessoa.cadastrada");
    let r = api
        .get(
            &format!("/api/v1/pessoas/{helena}/eventos?grupo=outro"),
            Some(&vendedor),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "grupo");

    let r = api
        .get(&format!("/api/v1/pessoas/{helena}"), Some(&leitor))
        .await;
    assert_eq!(r.corpo["resumo"]["notas"], 1);
    assert_eq!(r.corpo["resumo"]["mudancas"], 1);

    for caminho in ["/api/v1/etiquetas", "/api/v1/responsaveis"] {
        assert_eq!(
            api.get(caminho, None).await.status,
            StatusCode::UNAUTHORIZED,
            "{caminho}"
        );
    }
}

#[tokio::test]
async fn primeiros_passos_so_para_quem_gere_usuarios() {
    let api = Api::nova().await;
    let adm = api.logado("chefe", Perfil::Administrador).await;
    let r = api.get("/api/v1/primeiros-passos", Some(&adm)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(
        r.corpo,
        json!({"equipe": false, "pessoas": false, "negocios": false, "exemplos": 0})
    );
    for (login, perfil) in [("gil", Perfil::Gestor), ("vera", Perfil::Vendedor)] {
        let t = api.logado(login, perfil).await;
        let r = api.get("/api/v1/primeiros-passos", Some(&t)).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{login}");
        assert_eq!(r.corpo["erro"]["codigo"], "geral.sem_permissao");
    }
    let r = api.get("/api/v1/primeiros-passos", Some(&adm)).await;
    assert_eq!(r.corpo["equipe"], true, "os dois usuarios novos contam");
}

#[tokio::test]
async fn exemplos_carregam_aparecem_marcados_e_saem_com_a_contagem_vista() {
    let api = Api::nova().await;
    let adm = api.logado("chefe", Perfil::Administrador).await;
    let gil = api.logado("gil", Perfil::Gestor).await;
    for (metodo, caminho) in [("GET", "/api/v1/exemplos"), ("POST", "/api/v1/exemplos")] {
        let r = api.enviar(metodo, caminho, Some(&gil), json!({})).await;
        assert_eq!(
            r.status,
            StatusCode::FORBIDDEN,
            "{metodo} {caminho}: so' o administrador"
        );
    }
    let r = api
        .enviar("POST", "/api/v1/exemplos", Some(&adm), json!({}))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(
        (
            r.corpo["pessoas"].as_i64(),
            r.corpo["negocios"].as_i64(),
            r.corpo["tarefas"].as_i64()
        ),
        (Some(5), Some(4), Some(3))
    );
    let r = api
        .enviar("POST", "/api/v1/exemplos", Some(&adm), json!({}))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "exemplo.ja_carregado");
    // a lista mostra a marca; os primeiros passos nao contam exemplo
    let r = api.get("/api/v1/pessoas", Some(&adm)).await;
    let itens = r.corpo["itens"].as_array().unwrap();
    assert_eq!(itens.len(), 5);
    assert!(itens.iter().all(|p| p["exemplo"] == true), "{itens:?}");
    let r = api.get("/api/v1/primeiros-passos", Some(&adm)).await;
    assert_eq!(
        (r.corpo["pessoas"].clone(), r.corpo["exemplos"].clone()),
        (json!(false), json!(5))
    );
    // contagem velha: nada sai
    let r = api
        .enviar(
            "POST",
            "/api/v1/exemplos/remover",
            Some(&adm),
            json!({"pessoas": 5, "negocios": 4, "tarefas": 2}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "exemplo.mudou");
    let r = api
        .enviar(
            "POST",
            "/api/v1/exemplos/remover",
            Some(&gil),
            json!({"pessoas": 5, "negocios": 4, "tarefas": 3}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api
        .enviar(
            "POST",
            "/api/v1/exemplos/remover",
            Some(&adm),
            json!({"pessoas": 5, "negocios": 4, "tarefas": 3}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    let r = api.get("/api/v1/exemplos", Some(&adm)).await;
    assert_eq!(
        r.corpo,
        json!({"pessoas": 0, "negocios": 0, "tarefas": 0, "mexidos": []})
    );
    let r = api.get("/api/v1/pessoas", Some(&adm)).await;
    assert_eq!(r.corpo["itens"], json!([]));
}

#[tokio::test]
async fn administrador_cria_usuario_sem_senha_e_recebe_a_provisoria() {
    let api = Api::nova().await;
    let adm = api.logado("chefe", Perfil::Administrador).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/usuarios",
            Some(&adm),
            json!({"login": "caio", "nome": "Caio", "perfil": "consulta"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    assert!(r.corpo["id"].as_i64().is_some());
    let provisoria = r.corpo["senha"].as_str().unwrap().to_string();
    assert!(!provisoria.is_empty());
    let r = api
        .enviar(
            "POST",
            "/api/v1/sessao",
            None,
            json!({"login": "caio", "senha": provisoria}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["eu"]["trocar_senha"], true);
}

#[tokio::test]
async fn administrador_cria_redefine_e_desbloqueia_usuario() {
    let api = Api::nova().await;
    let adm = api.logado("chefe", Perfil::Administrador).await;
    let r = api.enviar("POST", "/api/v1/usuarios", Some(&adm), json!({"login": "bia", "nome": "Bia", "perfil": "vendedor", "senha": "senha provisoria longa"})).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    assert!(
        r.corpo.get("senha").is_none(),
        "quem escolheu a senha nao a recebe de volta"
    );
    let id = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/usuarios/{id}/senha"),
            Some(&adm),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let provisoria = r.corpo["senha"].as_str().unwrap().to_string();
    let r = api
        .enviar(
            "POST",
            "/api/v1/sessao",
            None,
            json!({"login": "bia", "senha": provisoria}),
        )
        .await;
    assert_eq!(r.corpo["eu"]["trocar_senha"], true);
    let r = api.get(&format!("/api/v1/usuarios/{id}"), Some(&adm)).await;
    let rev = r.corpo["rev"].as_i64().unwrap();
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/usuarios/{id}"),
            Some(&adm),
            json!({"nome": "Bia Lima", "perfil": "consulta", "ativo": true, "rev": rev}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/usuarios/{id}/desbloqueio"),
            Some(&adm),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
}

// ------------------------------------------------------------------ funil

#[tokio::test]
async fn negocio_do_quadro_ao_fechamento_pela_api() {
    let api = Api::nova().await;
    let v = api.logado("vera", Perfil::Vendedor).await;
    let funis = api.get("/api/v1/funis", Some(&v)).await;
    assert_eq!(funis.status, StatusCode::OK);
    let funil = funis.corpo[0]["id"].as_i64().unwrap();
    let etapas: Vec<i64> = funis.corpo[0]["etapas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_i64().unwrap())
        .collect();
    assert_eq!(etapas.len(), 4);
    let p = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&v),
            json!({"nome": "Helena Prado"}),
        )
        .await
        .corpo["id"]
        .as_i64()
        .unwrap();
    let r = api
        .enviar(
            "POST",
            "/api/v1/negocios",
            Some(&v),
            json!({"pessoa_id": p, "titulo": "Kit", "valor_centavos": 280000}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    let q = api
        .get(&format!("/api/v1/funis/{funil}/quadro"), Some(&v))
        .await;
    assert_eq!(q.status, StatusCode::OK);
    assert_eq!(q.corpo["colunas"][0]["cartoes"][0]["titulo"], "Kit");
    assert_eq!(q.corpo["total_centavos"], 280000);

    let mover = |etapa: i64, rev: i64| json!({"etapa_id": etapa, "rev": rev});
    let uri = |acao: &str| format!("/api/v1/negocios/{id}/{acao}");
    let r = api
        .enviar("POST", &uri("mover"), Some(&v), mover(etapas[1], 1))
        .await;
    assert_eq!(
        (r.status, r.corpo["rev"].as_i64()),
        (StatusCode::OK, Some(2))
    );
    let r = api
        .enviar("POST", &uri("mover"), Some(&v), mover(etapas[2], 1))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.conflito");
    let r = api
        .enviar("POST", &uri("ganhar"), Some(&v), json!({"rev": 2}))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let r = api
        .enviar("POST", &uri("mover"), Some(&v), mover(etapas[2], 3))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "negocio.fechado");
    let r = api
        .enviar("POST", &uri("reabrir"), Some(&v), json!({"rev": 3}))
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let r = api
        .enviar(
            "POST",
            &uri("perder"),
            Some(&v),
            json!({"motivo_id": 0, "rev": 4}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "motivo_id");
    let motivos = api.get("/api/v1/motivos-perda", Some(&v)).await.corpo;
    let preco = motivos[0]["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &uri("perder"),
            Some(&v),
            json!({"motivo_id": preco, "rev": 4}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let n = api.get(&format!("/api/v1/negocios/{id}"), Some(&v)).await;
    assert_eq!(n.corpo["estado"], "perdido");
    assert_eq!(n.corpo["motivo_perda"], "Preço");
    let da_pessoa = api
        .get(&format!("/api/v1/pessoas/{p}/negocios"), Some(&v))
        .await;
    assert_eq!(da_pessoa.corpo.as_array().unwrap().len(), 1);
    let ev = api.get(&uri("eventos"), Some(&v)).await.corpo;
    let tipos: Vec<&str> = ev["itens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["tipo"].as_str().unwrap())
        .collect();
    assert_eq!(
        tipos,
        [
            "negocio.perdido",
            "negocio.reaberto",
            "negocio.ganho",
            "negocio.etapa",
            "negocio.aberto"
        ]
    );
    // o andamento: uma passagem pela 1a etapa; duas pela 2a (ganhou nela, reabriu nela, perdeu nela); nenhuma atual
    let a = api.get(&uri("andamento"), Some(&v)).await;
    assert_eq!(a.status, StatusCode::OK, "{:?}", a.corpo);
    let passagens = |i: usize| a.corpo["etapas"][i]["passagens"].as_array().unwrap().len();
    assert_eq!((passagens(0), passagens(1), passagens(2)), (1, 2, 0));
    assert!(a.corpo["etapas"]
        .as_array()
        .unwrap()
        .iter()
        .all(|e| e["atual"] == false));
    assert_eq!(a.corpo["outras"], json!([]));
    let r = api.get("/api/v1/negocios/999999/andamento", Some(&v)).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    // o tempo medio do painel e a lista que ele abre
    let p = api.get("/api/v1/painel?periodo=hoje", Some(&v)).await;
    assert_eq!(p.status, StatusCode::OK);
    let t1 = &p.corpo["funil"]["etapas"][1]["tempo"];
    assert_eq!(
        (t1["passagens"].as_i64(), t1["negocios"].as_i64()),
        (Some(2), Some(1))
    );
    assert!(t1["media_segundos"].as_i64().is_some());
    let dia = p.corpo["janela"]["de"].as_str().unwrap().to_string();
    let l = api
        .get(
            &format!(
                "/api/v1/negocios?saiu_etapa_id={}&saiu_de={dia}&saiu_ate={dia}",
                etapas[1]
            ),
            Some(&v),
        )
        .await;
    assert_eq!(l.status, StatusCode::OK, "{:?}", l.corpo);
    assert_eq!(l.corpo["quantidade"], 1);
    let l = api
        .get("/api/v1/negocios?saiu_de=2026-02-30", Some(&v))
        .await;
    assert_eq!(l.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(l.corpo["erro"]["campos"][0]["campo"], "saiu_de");
    // o vendedor nao exclui
    let r = api
        .pedir(
            Request::delete(format!("/api/v1/negocios/{id}?rev=5"))
                .header(header::AUTHORIZATION, format!("Bearer {v}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn atencao_agora_do_negocio_e_da_ficha_pela_api() {
    let api = Api::nova().await;
    let v = api.logado("vera", Perfil::Vendedor).await;
    let c = api.logado("cida", Perfil::Consulta).await;
    let p = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&v),
            json!({"nome": "Helena Prado"}),
        )
        .await
        .corpo["id"]
        .as_i64()
        .unwrap();
    let r = api
        .enviar(
            "POST",
            "/api/v1/negocios",
            Some(&v),
            json!({"pessoa_id": p, "titulo": "Kit", "valor_centavos": 100, "previsao": "2020-01-01"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    let vencida =
        json!([{"motivo": "previsao_vencida", "quantidade": 1, "dias": null, "negocio_id": id}]);
    let sem_dias = |mut corpo: Value| {
        for a in corpo["avisos"].as_array_mut().unwrap() {
            assert!(a["dias"].as_i64().unwrap() > 0, "{a:?}");
            a["dias"] = Value::Null;
        }
        corpo["avisos"].clone()
    };
    // a ficha recem-cadastrada ainda nao pede contato: so' a previsao vencida, no negocio e na ficha, para quem le
    for quem in [v.as_str(), c.as_str()] {
        let a = api
            .get(&format!("/api/v1/negocios/{id}/atencao"), Some(quem))
            .await;
        assert_eq!(a.status, StatusCode::OK, "{:?}", a.corpo);
        assert_eq!(sem_dias(a.corpo), vencida);
        let a = api
            .get(&format!("/api/v1/pessoas/{p}/atencao"), Some(quem))
            .await;
        assert_eq!(a.status, StatusCode::OK, "{:?}", a.corpo);
        assert_eq!(sem_dias(a.corpo), vencida);
    }
    // ganhou: o negocio fechado nao pede atencao
    let rev = api
        .get(&format!("/api/v1/negocios/{id}"), Some(&v))
        .await
        .corpo["rev"]
        .clone();
    let g = api
        .enviar(
            "POST",
            &format!("/api/v1/negocios/{id}/ganhar"),
            Some(&v),
            json!({"rev": rev}),
        )
        .await;
    assert_eq!(g.status, StatusCode::OK, "{:?}", g.corpo);
    for caminho in [
        format!("/api/v1/negocios/{id}/atencao"),
        format!("/api/v1/pessoas/{p}/atencao"),
    ] {
        let a = api.get(&caminho, Some(&v)).await;
        assert_eq!(a.corpo, json!({"avisos": []}), "{caminho}");
    }
    for caminho in [
        "/api/v1/negocios/999999/atencao",
        "/api/v1/pessoas/999999/atencao",
    ] {
        assert_eq!(
            api.get(caminho, Some(&v)).await.status,
            StatusCode::NOT_FOUND,
            "{caminho}"
        );
    }
    assert_eq!(
        api.get(&format!("/api/v1/pessoas/{p}/atencao"), None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn so_quem_configura_mexe_no_funil_e_consulta_so_le() {
    let api = Api::nova().await;
    let c = api.logado("cora", Perfil::Consulta).await;
    let v = api.logado("vera", Perfil::Vendedor).await;
    let g = api.logado("gil", Perfil::Gestor).await;
    let funil = api.get("/api/v1/funis", Some(&c)).await;
    assert_eq!(funil.status, StatusCode::OK);
    let fid = funil.corpo[0]["id"].as_i64().unwrap();
    let primeira = funil.corpo[0]["etapas"][0]["id"].as_i64().unwrap();
    assert_eq!(
        api.get(&format!("/api/v1/funis/{fid}/quadro"), Some(&c))
            .await
            .status,
        StatusCode::OK
    );
    let p = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&v),
            json!({"nome": "Helena"}),
        )
        .await
        .corpo["id"]
        .as_i64()
        .unwrap();
    let novo = json!({"pessoa_id": p, "titulo": "Kit"});
    assert_eq!(
        api.enviar("POST", "/api/v1/negocios", Some(&c), novo.clone())
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        api.enviar("POST", "/api/v1/negocios", Some(&v), novo)
            .await
            .status,
        StatusCode::CREATED
    );
    let funil_novo = json!({"nome": "Locação", "etapas": ["Visita"]});
    assert_eq!(
        api.enviar("POST", "/api/v1/funis", Some(&v), funil_novo.clone())
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        api.enviar("POST", "/api/v1/funis", Some(&g), funil_novo)
            .await
            .status,
        StatusCode::CREATED
    );
    // arquivar a etapa com negocio aberto pede o destino
    let r = api
        .pedir(
            Request::delete(format!("/api/v1/etapas/{primeira}?rev=1"))
                .header(header::AUTHORIZATION, format!("Bearer {g}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "funil.etapa_com_negocios"
    );
}

// ------------------------------------------------------------------ tarefas

#[tokio::test]
async fn tarefa_do_agendar_ao_concluir_e_o_hoje_pela_api() {
    let api = Api::nova().await;
    let v = api.logado("vera", Perfil::Vendedor).await;
    let c = api.logado("cora", Perfil::Consulta).await;
    let g = api.logado("gil", Perfil::Gestor).await;
    let hoje = crm360_core::tempo::data_local(crm360_core::tempo::agora(), api.banco.fuso());
    let dia = |n: i64| (hoje + time::Duration::days(n)).to_string();
    let p = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&v),
            json!({"nome": "Helena"}),
        )
        .await
        .corpo["id"]
        .as_i64()
        .unwrap();
    let nova = json!({"titulo": "Ligar", "dia": dia(0), "hora": "23:59", "pessoa_id": p});
    assert_eq!(
        api.enviar("POST", "/api/v1/tarefas", Some(&c), nova.clone())
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let r = api.enviar("POST", "/api/v1/tarefas", Some(&v), nova).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    // dia no passado: 422 com o campo
    let r = api
        .enviar(
            "POST",
            "/api/v1/tarefas",
            Some(&v),
            json!({"titulo": "Ligar", "dia": dia(-1)}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["codigo"], "tarefa.dia_passado");
    // a vendedora nao da' tarefa a outro; o gestor da'
    let gil_id = api.get("/api/v1/eu", Some(&g)).await.corpo["id"].clone();
    let para_gil = json!({"titulo": "Visitar", "dia": dia(1), "responsavel_id": gil_id});
    assert_eq!(
        api.enviar("POST", "/api/v1/tarefas", Some(&v), para_gil.clone())
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    // a consulta le o Hoje; o menu conta as de hoje da vendedora
    let h = api.get("/api/v1/hoje", Some(&c)).await;
    assert_eq!(h.status, StatusCode::OK);
    assert_eq!(h.corpo["para_hoje"]["total"], 1);
    assert_eq!(h.corpo["para_hoje"]["itens"][0]["hora"], "23:59");
    assert_eq!(h.corpo["interessados_novos"]["total"], 0);
    let n = api.get("/api/v1/tarefas/contagem", Some(&v)).await;
    assert_eq!(
        n.corpo,
        json!({"atrasadas": 0, "hoje": 1, "fuso_minutos": -180})
    );
    // concluir, concluir de novo (409), desfazer
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/tarefas/{id}/concluir"),
            Some(&v),
            json!({"rev": 1, "resultado": "Atendeu"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo["rev"], 2);
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/tarefas/{id}/concluir"),
            Some(&v),
            json!({"rev": 2}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "tarefa.feita");
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/tarefas/{id}/reabrir"),
            Some(&v),
            json!({"rev": 2}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    // reprogramar em lote para amanha
    let r = api
        .enviar(
            "POST",
            "/api/v1/tarefas/reprogramar",
            Some(&v),
            json!({"itens": [{"id": id, "rev": 3}], "dia": dia(1)}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["itens"][0]["rev"], 4);
    let t = api.get(&format!("/api/v1/tarefas/{id}"), Some(&c)).await;
    assert_eq!(t.corpo["dia"], dia(1));
    let lista = api
        .get(&format!("/api/v1/pessoas/{p}/tarefas"), Some(&c))
        .await;
    assert_eq!(lista.corpo.as_array().unwrap().len(), 1);
    // a linha do tempo da pessoa tem o grupo das tarefas
    let ev = api
        .get(
            &format!("/api/v1/pessoas/{p}/eventos?grupo=tarefas"),
            Some(&c),
        )
        .await;
    assert_eq!(ev.status, StatusCode::OK);
    assert_eq!(ev.corpo["itens"][0]["tipo"], "tarefa.reprogramada");
    // excluir com revisao velha = 409; com a certa = 204
    let r = api
        .pedir(
            Request::delete(format!("/api/v1/tarefas/{id}?rev=3"))
                .header(header::AUTHORIZATION, format!("Bearer {v}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    let r = api
        .pedir(
            Request::delete(format!("/api/v1/tarefas/{id}?rev=4"))
                .header(header::AUTHORIZATION, format!("Bearer {v}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(
        api.enviar("POST", "/api/v1/tarefas", Some(&g), para_gil)
            .await
            .status,
        StatusCode::CREATED
    );
}

// ------------------------------------------------------------------ contrato

#[tokio::test]
async fn o_contrato_publicado_e_o_do_codigo_e_esta_no_repositorio() {
    let api = Api::nova().await;
    let r = api.get("/api/v1/openapi.json", None).await;
    assert_eq!(r.status, StatusCode::OK);
    let gerado = serde_json::to_value(crm360_api::descricao()).unwrap();
    assert_eq!(r.corpo, gerado);
    assert_eq!(gerado["openapi"].as_str().unwrap().get(..3), Some("3.1"));

    // o arquivo versionado e' o contrato que a interface e quem integra leem; mudou a API, muda o arquivo
    let caminho = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("openapi.json");
    let texto = serde_json::to_string_pretty(&gerado).unwrap() + "\n";
    if std::env::var_os("ATUALIZAR_OPENAPI").is_some() {
        std::fs::write(&caminho, &texto).unwrap();
    }
    let gravado = std::fs::read_to_string(&caminho)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        gravado == texto,
        "openapi.json desatualizado: rode o teste com ATUALIZAR_OPENAPI=1 e confira o diff"
    );
}

#[test]
fn toda_operacao_com_sessao_declara_a_seguranca_e_o_erro() {
    let doc = serde_json::to_value(crm360_api::descricao()).unwrap();
    let abertas = [
        "get /saude",
        "get /mensagens",
        "post /sessao",
        "delete /sessao",
        // o aviso da tela de entrar e' lido antes do login (so' diz algo a quem esta no proprio computador)
        "get /sessao/aviso",
        // o envio de outro sistema se prova pela assinatura, nao por sessao
        "post /entrada/webhook/{chave}",
        // o certificado da autoridade do uso pela rede nao e' segredo: o computador da equipe baixa antes de entrar
        "get /rede/autoridade.crt",
    ];
    let mut operacoes = 0;
    let mut ids = std::collections::BTreeSet::new();
    for (caminho, item) in doc["paths"].as_object().unwrap() {
        for (metodo, op) in item.as_object().unwrap() {
            operacoes += 1;
            let nome = format!("{metodo} {caminho}");
            let seguranca = op
                .get("security")
                .and_then(Value::as_array)
                .is_some_and(|s| !s.is_empty());
            assert_eq!(
                seguranca,
                !abertas.contains(&nome.as_str()),
                "{nome}: security"
            );
            let id = op["operationId"].as_str().unwrap_or_default().to_string();
            assert!(
                !id.is_empty() && ids.insert(id.clone()),
                "{nome}: operationId vazio ou repetido ({id})"
            );
            if seguranca {
                assert!(
                    op["responses"].get("401").is_some(),
                    "{nome}: falta a resposta 401"
                );
            }
        }
    }
    assert!(
        operacoes >= 20,
        "so' {operacoes} operacoes: o teste nao esta olhando o contrato"
    );
}

// ------------------------------------------------------------------ entrada

/// Cria um canal webhook pelo administrador, liga e devolve (chave, segredo, token do administrador).
async fn canal_ligado(api: &Api) -> (String, String, String) {
    let t = api.logado("admin", Perfil::Administrador).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/canais",
            Some(&t),
            json!({"tipo": "webhook", "nome": "Loja"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    assert_eq!(r.corpo["origem"]["ativo"], false);
    let id = r.corpo["origem"]["id"].as_i64().unwrap();
    let chave = r.corpo["origem"]["chave"].as_str().unwrap().to_string();
    let segredo = r.corpo["segredo"].as_str().unwrap().to_string();
    let rev = r.corpo["origem"]["rev"].as_i64().unwrap();
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/canais/{id}"),
            Some(&t),
            json!({"nome": "Loja", "ativo": true, "pede_marketing": false, "sites": [], "rev": rev}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    (chave, segredo, t)
}

/// O envio assinado como o outro sistema assina.
fn envio_assinado(chave: &str, segredo: &str, id: &str, corpo: &str, par: &str) -> Request<Body> {
    let ts = crm360_core::tempo::agora().unix_timestamp();
    let ass = crm360_core::entrada::assinar(segredo, id, ts, corpo.as_bytes()).unwrap();
    let mut req = Request::post(format!("/api/v1/entrada/webhook/{chave}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("webhook-id", id)
        .header("webhook-timestamp", ts.to_string())
        .header("webhook-signature", ass)
        .body(Body::from(corpo.to_string()))
        .unwrap();
    let par: SocketAddr = par.parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(par));
    req
}

const ENVIO: &str = r#"{"nome":"Ana Souza","telefone":"(34) 99999-0000","utm_source":"google"}"#;

#[tokio::test]
async fn envio_assinado_entra_na_fila_e_o_repetido_devolve_a_mesma_entrada() {
    let api = Api::nova().await;
    let (chave, segredo, t) = canal_ligado(&api).await;
    let r = api
        .pedir(envio_assinado(
            &chave,
            &segredo,
            "msg_1",
            ENVIO,
            "192.0.2.1:1",
        ))
        .await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.corpo);
    assert_eq!(r.corpo["repetida"], false);
    let id = r.corpo["id"].clone();
    let r = api
        .pedir(envio_assinado(
            &chave,
            &segredo,
            "msg_1",
            ENVIO,
            "192.0.2.1:1",
        ))
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo["repetida"], true);
    assert_eq!(r.corpo["id"], id);
    let f = api.get("/api/v1/entradas", Some(&t)).await;
    assert_eq!(f.status, StatusCode::OK);
    assert_eq!(f.corpo["itens"].as_array().unwrap().len(), 1);
    assert_eq!(f.corpo["itens"][0]["campanha"]["source"], "google");
    let c = api.get("/api/v1/entradas/contagem", Some(&t)).await;
    assert_eq!(c.corpo["novas"], 1);
}

#[tokio::test]
async fn envio_sem_assinatura_certa_e_401_e_canal_desligado_ou_inexistente_e_404() {
    let api = Api::nova().await;
    let (chave, segredo, t) = canal_ligado(&api).await;
    let r = api
        .pedir(envio_assinado(
            &chave,
            "whsec_b3V0cm8tc2VncmVkby1xdWFscXVlcg==",
            "m",
            ENVIO,
            "192.0.2.1:1",
        ))
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.corpo["erro"]["codigo"], "entrada.assinatura_invalida");
    let r = api
        .pedir(envio_assinado(
            "nao-existe",
            &segredo,
            "m",
            ENVIO,
            "192.0.2.1:1",
        ))
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    // desligado: a mesma resposta de canal inexistente, mesmo com a assinatura certa
    let id = api.get("/api/v1/canais", Some(&t)).await.corpo[0]["id"]
        .as_i64()
        .unwrap();
    let rev = api.get("/api/v1/canais", Some(&t)).await.corpo[0]["rev"]
        .as_i64()
        .unwrap();
    api.enviar(
        "PUT",
        &format!("/api/v1/canais/{id}"),
        Some(&t),
        json!({"nome": "Loja", "ativo": false, "pede_marketing": false, "sites": [], "rev": rev}),
    )
    .await;
    let r = api
        .pedir(envio_assinado(&chave, &segredo, "m", ENVIO, "192.0.2.1:1"))
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    // canal de formulario ligado nao recebe pela rota de outro sistema
    let r = api
        .enviar(
            "POST",
            "/api/v1/canais",
            Some(&t),
            json!({"tipo": "formulario", "nome": "Site"}),
        )
        .await;
    let (fid, fchave, frev) = (
        r.corpo["origem"]["id"].as_i64().unwrap(),
        r.corpo["origem"]["chave"].as_str().unwrap().to_string(),
        r.corpo["origem"]["rev"].as_i64().unwrap(),
    );
    api.enviar(
        "PUT",
        &format!("/api/v1/canais/{fid}"),
        Some(&t),
        json!({"nome": "Site", "ativo": true, "pede_marketing": false, "sites": [], "rev": frev}),
    )
    .await;
    let r = api
        .pedir(envio_assinado(&fchave, &segredo, "m", ENVIO, "192.0.2.1:1"))
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let c = api.get("/api/v1/entradas/contagem", Some(&t)).await;
    assert_eq!(c.corpo["novas"], 0);
}

#[tokio::test]
async fn envio_grande_demais_e_413_sem_gravar_e_json_ruim_assinado_e_422() {
    let api = Api::nova().await;
    let (chave, segredo, t) = canal_ligado(&api).await;
    let grande = format!(
        r#"{{"nome":"Ana","telefone":"34999990000","mensagem":"{}"}}"#,
        "x".repeat(70_000)
    );
    let r = api
        .pedir(envio_assinado(
            &chave,
            &segredo,
            "g",
            &grande,
            "192.0.2.1:1",
        ))
        .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.campos");
    let r = api
        .pedir(envio_assinado(
            &chave,
            &segredo,
            "j",
            r#"{"nome": 5}"#,
            "192.0.2.1:1",
        ))
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "nome");
    let r = api
        .pedir(envio_assinado(
            &chave,
            &segredo,
            "s",
            r#"{"nome":"Ana"}"#,
            "192.0.2.1:1",
        ))
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "entrada.sem_contato"
    );
    let c = api.get("/api/v1/entradas/contagem", Some(&t)).await;
    assert_eq!(c.corpo["novas"], 0);
}

#[tokio::test]
async fn muitos_envios_do_mesmo_endereco_esperam_e_atras_do_tunel_vale_o_endereco_do_tunel() {
    let api = Api::nova().await;
    let (chave, segredo, _) = canal_ligado(&api).await;
    let pedido = |par: &str, cf: Option<&str>, n: usize| {
        let mut req = envio_assinado(&chave, &segredo, &format!("m{n}"), ENVIO, par);
        if let Some(cf) = cf {
            req.headers_mut()
                .insert("cf-connecting-ip", cf.parse().unwrap());
        }
        req
    };
    // atras do tunel (par local), cada cliente tem o seu limite
    for n in 0..crm360_api::ENVIOS_POR_MINUTO {
        let r = api
            .pedir(pedido("127.0.0.1:9", Some("198.51.100.1"), n))
            .await;
        assert_ne!(r.status, StatusCode::TOO_MANY_REQUESTS, "envio {n}");
    }
    let r = api
        .pedir(pedido("127.0.0.1:9", Some("198.51.100.1"), 999))
        .await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(r.corpo["erro"]["codigo"], "entrada.muitos_envios");
    assert!((1..=60).contains(&espera(&r.headers)));
    let r = api
        .pedir(pedido("127.0.0.1:9", Some("198.51.100.2"), 1000))
        .await;
    assert_ne!(r.status, StatusCode::TOO_MANY_REQUESTS);
    // de outro par, o cabecalho e' ignorado: trocar o valor nao foge do limite
    for n in 0..crm360_api::ENVIOS_POR_MINUTO {
        api.pedir(pedido(
            "192.0.2.9:1",
            Some(&format!("203.0.113.{}", n % 250)),
            2000 + n,
        ))
        .await;
    }
    let r = api
        .pedir(pedido("192.0.2.9:1", Some("203.0.113.251"), 5000))
        .await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn fila_e_canais_exigem_a_permissao_certa() {
    let api = Api::nova().await;
    let (chave, segredo, _) = canal_ligado(&api).await;
    api.pedir(envio_assinado(&chave, &segredo, "m", ENVIO, "192.0.2.1:1"))
        .await;
    let consulta = api.logado("leitor", Perfil::Consulta).await;
    let vendedor = api.logado("vera", Perfil::Vendedor).await;
    assert_eq!(
        api.get("/api/v1/entradas", Some(&consulta)).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        api.get("/api/v1/canais", Some(&vendedor)).await.status,
        StatusCode::FORBIDDEN
    );
    let f = api.get("/api/v1/entradas", Some(&vendedor)).await;
    assert_eq!(f.status, StatusCode::OK);
    let id = f.corpo["itens"][0]["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/entradas/{id}/aceitar"),
            Some(&vendedor),
            json!({"rev": 1, "abrir_negocio": true}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert!(r.corpo["pessoa_id"].as_i64().is_some());
    assert!(r.corpo["negocio_id"].as_i64().is_some());
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/entradas/{id}/aceitar"),
            Some(&vendedor),
            json!({"rev": 1}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "entrada.ja_decidida");
}

#[tokio::test]
async fn aceitar_com_ficha_parecida_e_409_com_as_parecidas() {
    let api = Api::nova().await;
    let (chave, segredo, t) = canal_ligado(&api).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&t),
            json!({"nome": "Ana", "contatos": [{"tipo": "whatsapp", "valor": "34 9999-0000"}]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    api.pedir(envio_assinado(&chave, &segredo, "m", ENVIO, "192.0.2.1:1"))
        .await;
    let id = api.get("/api/v1/entradas", Some(&t)).await.corpo["itens"][0]["id"]
        .as_i64()
        .unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/entradas/{id}/aceitar"),
            Some(&t),
            json!({"rev": 1}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["parecidas"][0]["nome"], "Ana");
}

// ------------------------------------------------------------------ formulario publico

impl Api {
    /// Pedido cuja resposta e' HTML: status, cabecalhos e o texto.
    async fn pedir_texto(&self, req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, String) {
        let r = self.app.clone().oneshot(req).await.unwrap();
        let status = r.status();
        let headers = r.headers().clone();
        let bytes = r.into_body().collect().await.unwrap().to_bytes();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    /// O id da finalidade Marketing.
    async fn marketing(&self, t: &str) -> i64 {
        let r = self.get("/api/v1/finalidades", Some(t)).await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
        r.corpo
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["sistema"] == "marketing")
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    }

    /// Publica uma versao nova do texto de marketing; devolve o termo.
    async fn publicar_marketing(&self, t: &str, texto: &str, pede_renovar: bool) -> Value {
        let m = self.marketing(t).await;
        let atual = self.get("/api/v1/finalidades", Some(t)).await.corpo;
        let versao = atual
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == m)
            .unwrap()["termo"]["versao"]
            .as_i64()
            .unwrap_or(0);
        let r = self
            .enviar(
                "POST",
                &format!("/api/v1/finalidades/{m}/termos"),
                Some(t),
                json!({"texto": texto, "pede_renovar": pede_renovar, "versao_atual": versao}),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
        r.corpo
    }

    /// Cria um canal de formulario ligado; com `termo`, publica o texto de marketing e o canal pede o
    /// consentimento. Devolve a chave.
    async fn formulario(&self, t: &str, nome: &str, termo: &str, sites: &[&str]) -> String {
        if !termo.is_empty() {
            self.publicar_marketing(t, termo, false).await;
        }
        let pede = !termo.is_empty();
        let r = self
            .enviar(
                "POST",
                "/api/v1/canais",
                Some(t),
                json!({"tipo": "formulario", "nome": nome, "pede_marketing": pede, "sites": sites}),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
        let o = &r.corpo["origem"];
        let r2 = self
            .enviar(
                "PUT",
                &format!("/api/v1/canais/{}", o["id"]),
                Some(t),
                json!({"nome": nome, "ativo": true, "pede_marketing": pede, "sites": sites, "rev": o["rev"]}),
            )
            .await;
        assert_eq!(r2.status, StatusCode::OK, "{:?}", r2.corpo);
        o["chave"].as_str().unwrap().to_string()
    }

    async fn contagem(&self, t: &str) -> i64 {
        self.get("/api/v1/entradas/contagem", Some(t)).await.corpo["novas"]
            .as_i64()
            .unwrap()
    }
}

fn pagina_do_canal(chave: &str) -> String {
    format!("/f/{chave}")
}

fn envio_do_formulario(chave: &str, campos: &[(&str, &str)], par: &str) -> Request<Body> {
    let corpo = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(campos)
        .finish();
    let mut req = Request::post(pagina_do_canal(chave))
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(corpo))
        .unwrap();
    let par: SocketAddr = par.parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(par));
    req
}

/// Um carimbo de pagina aberta ha' 10 segundos.
async fn carimbo_de(api: &Api, chave: &str) -> String {
    let antes = crm360_core::tempo::agora() - time::Duration::seconds(10);
    crm360_core::entrada::carimbo(&api.banco, chave, antes)
        .await
        .unwrap()
}

#[tokio::test]
async fn formulario_mostra_a_pagina_com_carimbo_campanha_e_a_politica_dos_sites() {
    let api = Api::nova().await;
    let t = api.logado("admin", Perfil::Administrador).await;
    let chave = api
        .formulario(
            &t,
            "Loja <b>&",
            "Aceito receber ofertas.",
            &["https://www.exemplo.com.br"],
        )
        .await;
    let req = Request::get(format!(
        "{}?utm_source=insta&utm_campaign=natal&nome=Injetado&mensagem=Oi",
        pagina_do_canal(&chave)
    ))
    .header(header::REFERER, "https://www.exemplo.com.br/contato")
    .body(Body::empty())
    .unwrap();
    let (st, h, html) = api.pedir_texto(req).await;
    assert_eq!(st, StatusCode::OK);
    assert!(h[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/html"));
    let csp = h[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(csp.contains("default-src 'none'"), "{csp}");
    assert!(csp.contains("form-action 'self'"), "{csp}");
    assert!(
        csp.ends_with("frame-ancestors https://www.exemplo.com.br"),
        "{csp}"
    );
    assert!(h.get(header::X_FRAME_OPTIONS).is_none());
    assert!(!html.contains("<script"));
    assert!(html.contains("Loja &lt;b&gt;&amp;"));
    assert!(!html.contains("Loja <b>&"));
    assert!(html.contains("name=\"carimbo\" value=\""));
    assert!(html.contains("name=\"utm_source\" value=\"insta\""));
    assert!(html.contains("name=\"utm_campaign\" value=\"natal\""));
    // so' a campanha e a pagina vem do endereco: o link nao preenche o que a pessoa escreve
    assert!(!html.contains("Injetado"));
    assert!(!html.contains(">Oi<"));
    assert!(html.contains("value=\"https://www.exemplo.com.br/contato\""));
    // sem `Referer`, a referencia tambem nao vem do endereco
    let req = Request::get(format!("{}?referencia=forjada", pagina_do_canal(&chave)))
        .body(Body::empty())
        .unwrap();
    let (_, _, html) = api.pedir_texto(req).await;
    assert!(html.contains("name=\"referencia\" value=\"\""));
    assert!(html.contains("Aceito receber ofertas."));

    // sem sites: so' o link direto
    let outro = api.formulario(&t, "Site", "", &[]).await;
    let (st, h, html) = api
        .pedir_texto(
            Request::get(pagina_do_canal(&outro))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(h[header::X_FRAME_OPTIONS], "DENY");
    assert!(h[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .ends_with("frame-ancestors 'none'"));
    assert!(!html.contains("name=\"marketing\""));
}

#[tokio::test]
async fn formulario_desligado_inexistente_ou_de_webhook_e_indisponivel() {
    let api = Api::nova().await;
    let (webhook, _, t) = canal_ligado(&api).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/canais",
            Some(&t),
            json!({"tipo": "formulario", "nome": "Desligado"}),
        )
        .await;
    let desligado = r.corpo["origem"]["chave"].as_str().unwrap().to_string();
    for chave in [webhook.as_str(), desligado.as_str(), "nao-existe"] {
        let (st, h, html) = api
            .pedir_texto(
                Request::get(pagina_do_canal(chave))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{chave}");
        assert!(html.contains("Formulário indisponível"), "{chave}");
        assert_eq!(h[header::X_FRAME_OPTIONS], "DENY");
    }
}

#[tokio::test]
async fn formulario_entra_uma_vez_pelo_carimbo_e_a_isca_nao_grava() {
    let api = Api::nova().await;
    let t = api.logado("admin", Perfil::Administrador).await;
    let chave = api
        .formulario(&t, "Site", "Aceito receber ofertas.", &[])
        .await;
    let c = carimbo_de(&api, &chave).await;
    let campos = [
        ("nome", "Ana Souza"),
        ("telefone", "(34) 99999-0000"),
        ("mensagem", "Quero orçamento"),
        ("utm_source", "insta"),
        ("referencia", "https://www.exemplo.com.br/"),
        ("marketing", "1"),
        ("site", ""),
        ("carimbo", c.as_str()),
    ];
    let (st, _, html) = api
        .pedir_texto(envio_do_formulario(&chave, &campos, "192.0.2.1:1"))
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("Recebemos seu contato"));
    // o mesmo envio de novo (duplo clique, voltar e reenviar): a mesma resposta, nada novo
    let (st, _, _) = api
        .pedir_texto(envio_do_formulario(&chave, &campos, "192.0.2.1:1"))
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(api.contagem(&t).await, 1);
    let e = &api.get("/api/v1/entradas", Some(&t)).await.corpo["itens"][0];
    assert_eq!(e["nome"], "Ana Souza");
    assert_eq!(e["campanha"]["source"], "insta");
    assert_eq!(e["marketing"], true);
    assert_eq!(e["versao_termo"], 1);
    assert_eq!(e["referencia"], "https://www.exemplo.com.br/");

    // o robo que preenche a isca recebe "obrigado" e nada e' gravado
    // outro carimbo (outra pagina aberta): o mesmo do envio acima seria barrado pela idempotencia, nao pela isca
    let c2 = crm360_core::entrada::carimbo(
        &api.banco,
        &chave,
        crm360_core::tempo::agora() - time::Duration::seconds(30),
    )
    .await
    .unwrap();
    let robo = [
        ("nome", "Robo"),
        ("email", "robo@spam.exemplo"),
        ("site", "https://spam.exemplo.com.br"),
        ("carimbo", c2.as_str()),
    ];
    let (st, _, html) = api
        .pedir_texto(envio_do_formulario(&chave, &robo, "192.0.2.1:1"))
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("Recebemos seu contato"));
    assert_eq!(api.contagem(&t).await, 1);
}

#[tokio::test]
async fn formulario_rapido_demais_ou_sem_contato_volta_com_o_que_foi_escrito() {
    let api = Api::nova().await;
    let t = api.logado("admin", Perfil::Administrador).await;
    let chave = api.formulario(&t, "Site", "", &[]).await;
    let agora = crm360_core::entrada::carimbo(&api.banco, &chave, crm360_core::tempo::agora())
        .await
        .unwrap();
    let campos = [
        ("nome", "Ana \"A\" <Souza>"),
        ("email", "ana@exemplo.com.br"),
        ("carimbo", agora.as_str()),
    ];
    let (st, _, html) = api
        .pedir_texto(envio_do_formulario(&chave, &campos, "192.0.2.1:1"))
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(html.contains("id=\"aviso\""));
    assert!(html.contains("value=\"Ana &quot;A&quot; &lt;Souza&gt;\""));
    let c = carimbo_de(&api, &chave).await;
    let sem_contato = [
        ("nome", "Ana"),
        ("telefone", "123"),
        ("carimbo", c.as_str()),
    ];
    let (st, _, html) = api
        .pedir_texto(envio_do_formulario(&chave, &sem_contato, "192.0.2.1:1"))
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(html.contains("id=\"erro-telefone\""));
    assert!(html.contains("value=\"123\""));
    assert_eq!(api.contagem(&t).await, 0);
}

#[tokio::test]
async fn formulario_limita_por_endereco_e_recusa_corpo_grande() {
    let api = Api::nova().await;
    let t = api.logado("admin", Perfil::Administrador).await;
    let chave = api.formulario(&t, "Site", "", &[]).await;
    let grande = "x".repeat(20_000);
    let req = envio_do_formulario(
        &chave,
        &[("nome", "Ana"), ("mensagem", grande.as_str())],
        "192.0.2.50:1",
    );
    let (st, _, _) = api.pedir_texto(req).await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
    for n in 0..crm360_api::FORMULARIOS_POR_HORA {
        let (st, _, _) = api
            .pedir_texto(envio_do_formulario(
                &chave,
                &[("nome", "Ana")],
                "192.0.2.9:1",
            ))
            .await;
        assert_ne!(st, StatusCode::TOO_MANY_REQUESTS, "envio {n}");
    }
    let (st, h, html) = api
        .pedir_texto(envio_do_formulario(
            &chave,
            &[("nome", "Ana")],
            "192.0.2.9:1",
        ))
        .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        (3500..=3600).contains(&espera(&h)),
        "a janela do formulario e' de 1 hora"
    );
    assert!(html.contains("Muitos envios"));
    assert_eq!(api.contagem(&t).await, 0);
}

#[tokio::test]
async fn testar_canal_diz_se_um_envio_entraria_e_so_quem_configura_testa() {
    let api = Api::nova().await;
    let (_, _, t) = canal_ligado(&api).await;
    let id = api.get("/api/v1/canais", Some(&t)).await.corpo[0]["id"]
        .as_i64()
        .unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/canais/{id}/testar"),
            Some(&t),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["ok"], true);
    assert_eq!(r.corpo["codigo"], "entrada.teste_ok");
    let vendedor = api.logado("vera", Perfil::Vendedor).await;
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/canais/{id}/testar"),
            Some(&vendedor),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

// ------------------------------------------------------------------ importacao

fn em_base64(b: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(b)
}

const CSV: &str = "Nome;Telefone;E-mail\nAna;34 99999-0000;ana@exemplo.com.br\nBia;;bia@\nCai;;cai@exemplo.com.br\n";

#[tokio::test]
async fn importacao_pela_api_simula_importa_lista_e_desfaz() {
    let api = Api::nova().await;
    let t = api.logado("gestora", Perfil::Gestor).await;
    let pedido = json!({"arquivo": "clientes.csv", "conteudo": em_base64(CSV.as_bytes())});
    let r = api
        .enviar(
            "POST",
            "/api/v1/importacoes/simular",
            Some(&t),
            pedido.clone(),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["criar"], 2);
    assert_eq!(r.corpo["erros"], 1);
    assert_eq!(r.corpo["separador"], ";");
    assert_eq!(r.corpo["mapa"], json!(["nome", "telefone", "email"]));
    let bia = r.corpo["linhas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["nome"] == "Bia")
        .unwrap()
        .clone();
    assert_eq!(bia["acao"], "erro");
    assert_eq!(bia["erros"][0]["codigo"], "pessoa.email_invalido");
    let r = api
        .enviar("POST", "/api/v1/importacoes", Some(&t), pedido)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    assert_eq!(r.corpo["lote"]["criadas"], 2);
    assert_eq!(r.corpo["lote"]["feita_por"], "gestora");
    let id = r.corpo["lote"]["id"].as_i64().unwrap();
    let rev = r.corpo["lote"]["rev"].as_i64().unwrap();
    let l = api.get("/api/v1/importacoes", Some(&t)).await;
    assert_eq!(l.corpo.as_array().unwrap().len(), 1);
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/importacoes/{id}/desfazer"),
            Some(&t),
            json!({"rev": rev}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["excluidas"], 2);
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/importacoes/{id}/desfazer"),
            Some(&t),
            json!({"rev": rev + 1}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "importacao.ja_desfeita");
}

#[tokio::test]
async fn importacao_aceita_arquivo_maior_que_o_corpo_comum_e_recusa_o_de_mais_de_10_mb() {
    let api = Api::nova().await;
    let t = api.logado("gestora", Perfil::Gestor).await;
    // 3 MB: passa do limite comum de corpo (2 MB) e chega ao nucleo, que confere a linha
    let grande = format!("Nome;Obs\nAna;{}\n", "x".repeat(3 * 1024 * 1024));
    let r = api
        .enviar(
            "POST",
            "/api/v1/importacoes/simular",
            Some(&t),
            json!({"arquivo": "g.csv", "conteudo": em_base64(grande.as_bytes())}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo["erro"]);
    assert_eq!(r.corpo["erros"], 1);
    let enorme = format!("Nome\n{}\n", "x".repeat(10 * 1024 * 1024 + 10));
    let r = api
        .enviar(
            "POST",
            "/api/v1/importacoes/simular",
            Some(&t),
            json!({"arquivo": "e.csv", "conteudo": em_base64(enorme.as_bytes())}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["codigo"], "importacao.grande");
}

#[tokio::test]
async fn importar_e_exportar_so_para_quem_pode() {
    let api = Api::nova().await;
    let vendedor = api.logado("vera", Perfil::Vendedor).await;
    let pedido = json!({"arquivo": "x.csv", "conteudo": em_base64(CSV.as_bytes())});
    for (metodo, uri) in [
        ("POST", "/api/v1/importacoes/simular"),
        ("POST", "/api/v1/importacoes"),
    ] {
        let r = api
            .enviar(metodo, uri, Some(&vendedor), pedido.clone())
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{uri}");
    }
    assert_eq!(
        api.get("/api/v1/importacoes", Some(&vendedor)).await.status,
        StatusCode::FORBIDDEN
    );
    let req = Request::get("/api/v1/pessoas/exportar")
        .header(header::AUTHORIZATION, format!("Bearer {vendedor}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(api.pedir_texto(req).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn exportar_entrega_o_csv_para_baixar_e_fica_na_trilha() {
    let api = Api::nova().await;
    let t = api.logado("gestora", Perfil::Gestor).await;
    api.enviar(
        "POST",
        "/api/v1/importacoes",
        Some(&t),
        json!({"arquivo": "x.csv", "conteudo": em_base64("Nome;Observacao\nAna;=1+1\n".as_bytes())}),
    )
    .await;
    let req = Request::get("/api/v1/pessoas/exportar")
        .header(header::AUTHORIZATION, format!("Bearer {t}"))
        .body(Body::empty())
        .unwrap();
    let (st, h, csv) = api.pedir_texto(req).await;
    assert_eq!(st, StatusCode::OK);
    assert!(h[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/csv"));
    assert!(h[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .contains("pessoas.csv"));
    assert!(csv.starts_with("\u{FEFF}Nome;"));
    assert!(csv.contains("\r\nAna;"));
    let trilha = api.get("/api/v1/trilha", Some(&t)).await;
    assert!(trilha.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["tipo"] == "pessoas.exportadas"));
}

// ------------------------------------------------------------------ mescla e nome parecido

#[tokio::test]
async fn mescla_pela_api_planeja_mescla_lista_e_desfaz() {
    let api = Api::nova().await;
    let t = api.logado("gestora", Perfil::Gestor).await;
    let f = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&t),
            json!({"nome": "Ana Souza", "ignorar_parecidas": true}),
        )
        .await
        .corpo["id"]
        .as_i64()
        .unwrap();
    let s = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&t),
            json!({"nome": "Ana S.", "documento": CPF, "ignorar_parecidas": true}),
        )
        .await
        .corpo["id"]
        .as_i64()
        .unwrap();
    let p = api
        .enviar(
            "POST",
            "/api/v1/mescla/plano",
            Some(&t),
            json!({"ficou_id": f, "saiu_id": s}),
        )
        .await;
    assert_eq!(p.status, StatusCode::OK, "{:?}", p.corpo);
    assert_eq!(p.corpo["bloqueio"], Value::Null);
    let hash = p.corpo["hash"].clone();
    let r = api
        .enviar(
            "POST",
            "/api/v1/mescla",
            Some(&t),
            json!({"ficou_id": f, "saiu_id": s, "hash": "velho"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "mescla.plano_mudou");
    let r = api
        .enviar(
            "POST",
            "/api/v1/mescla",
            Some(&t),
            json!({"ficou_id": f, "saiu_id": s, "hash": hash}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    assert_eq!(
        api.get(&format!("/api/v1/pessoas/{s}"), Some(&t))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let l = api
        .get(&format!("/api/v1/pessoas/{f}/mesclas"), Some(&t))
        .await;
    assert_eq!(l.corpo[0]["saiu_nome"], "Ana S.");
    let rev = l.corpo[0]["rev"].as_i64().unwrap();
    let d = api
        .enviar(
            "POST",
            &format!("/api/v1/mescla/{id}/desfazer"),
            Some(&t),
            json!({"rev": rev}),
        )
        .await;
    assert_eq!(d.status, StatusCode::OK, "{:?}", d.corpo);
    assert_eq!(d.corpo["saiu_id"], s);
    assert_eq!(
        api.get(&format!("/api/v1/pessoas/{s}"), Some(&t))
            .await
            .status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn mesclar_so_quem_pode_e_nome_parecido_volta_como_aviso() {
    let api = Api::nova().await;
    let vendedor = api.logado("vera", Perfil::Vendedor).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/mescla/plano",
            Some(&vendedor),
            json!({"ficou_id": 1, "saiu_id": 2}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&vendedor),
            json!({"nome": "Ana Souza"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED);
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas/parecidas",
            Some(&vendedor),
            json!({"nome": "Ana Sousa"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo[0]["motivo"], "duplicidade.nome");
    // nome parecido nao barra o cadastro
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&vendedor),
            json!({"nome": "Ana Sousa"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED);
}

// ------------------------------------------------------------------ backup

#[tokio::test]
async fn backup_pela_api_so_o_administrador_e_sem_mostrar_a_pasta() {
    use crm360_core::backup::Agenda;
    use crm360_core::cofre::{self, Segredo};
    let pasta = std::env::temp_dir().join(format!("crm360-api-backup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let db = pasta.join("crm.db");
    let s = Segredo::novo_em_arquivo(&pasta.join("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&db, &s).unwrap();
    let banco = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let agenda = std::sync::Arc::new(Agenda::nova(pasta.join("backup"), None));
    let app = roteador(
        Estado::novo(
            banco.clone(),
            Config {
                cookie_seguro: true,
                entradas_por_minuto: 10,
                ..Config::default()
            },
        )
        .com_backup(agenda, 24),
    );
    let api = Api {
        app,
        banco: banco.clone(),
    };
    let admin = api.logado("ana", Perfil::Administrador).await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;

    assert_eq!(
        api.get("/api/v1/backups", Some(&gestor)).await.status,
        StatusCode::FORBIDDEN
    );
    let r = api
        .enviar("POST", "/api/v1/backups", Some(&gestor), json!({}))
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "gestor nao faz backup");

    let r = api.get("/api/v1/backups", Some(&admin)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["itens"], json!([]));
    assert_eq!(r.corpo["ultima"], Value::Null);
    assert_eq!(r.corpo["intervalo_horas"], 24);
    assert_eq!(
        r.corpo["politica"],
        json!({"diarios": 7, "semanais": 4, "mensais": 12, "rev": 0})
    );

    let r = api
        .enviar("POST", "/api/v1/backups", Some(&admin), json!({}))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let nome = r.corpo["copia"]["nome"].as_str().unwrap().to_string();
    assert!(nome.starts_with("gaiacrm360_") && r.corpo["copia"]["tabelas"].as_u64().unwrap() > 10);

    let r = api.get("/api/v1/backups", Some(&admin)).await;
    assert_eq!(r.corpo["itens"][0]["nome"], nome.as_str());
    assert_eq!(r.corpo["itens"][0]["com_cofre"], true);
    assert_eq!(r.corpo["ultima"]["copia"]["nome"], nome.as_str());
    // a pasta do servidor nao sai na resposta
    assert!(
        !r.corpo.to_string().contains("crm360-api-backup"),
        "{}",
        r.corpo
    );

    let r = api
        .enviar(
            "PUT",
            "/api/v1/backups/politica",
            Some(&admin),
            json!({"diarios": 0, "semanais": 0, "mensais": 0, "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"], "backup.politica_invalida",
        "{:?}",
        r.corpo
    );
    let r = api
        .enviar(
            "PUT",
            "/api/v1/backups/politica",
            Some(&admin),
            json!({"diarios": 3, "semanais": 2, "mensais": 1, "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    // volta a revisao nova, que o proximo salvar leva
    let rev = r.corpo["rev"].clone();
    assert_ne!(rev, json!(0));
    let r = api.get("/api/v1/backups", Some(&admin)).await;
    assert_eq!(
        r.corpo["politica"],
        json!({"diarios": 3, "semanais": 2, "mensais": 1, "rev": rev})
    );
    let r = api
        .enviar(
            "PUT",
            "/api/v1/backups/politica",
            Some(&gestor),
            json!({"diarios": 3, "semanais": 2, "mensais": 1, "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    // regra gravada que nao se le: a tela continua mostrando as copias, avisa, e gravar de novo conserta
    let r = api.get("/api/v1/backups", Some(&admin)).await;
    assert_eq!(r.corpo["politica_ilegivel"], false);
    sqlx::query(
        "UPDATE configuracao SET valor = '{\"diarios\":\"x\"}' WHERE chave = 'backup.politica'",
    )
    .execute(banco.pool())
    .await
    .unwrap();
    let r = api.get("/api/v1/backups", Some(&admin)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["politica_ilegivel"], true);
    assert_eq!(r.corpo["itens"][0]["nome"], nome.as_str());
    let r = api
        .enviar(
            "PUT",
            "/api/v1/backups/politica",
            Some(&admin),
            json!({"diarios": 3, "semanais": 2, "mensais": 1, "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let r = api.get("/api/v1/backups", Some(&admin)).await;
    assert_eq!(r.corpo["politica_ilegivel"], false);

    banco.fechar().await;
    let _ = std::fs::remove_dir_all(&pasta);
}

#[tokio::test]
async fn sem_pasta_de_backup_a_rota_avisa() {
    let api = Api::nova().await;
    let admin = api.logado("ana", Perfil::Administrador).await;
    let r = api.get("/api/v1/backups", Some(&admin)).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "backup.sem_pasta");
}

// ------------------------------------------------------------------ consentimento

#[tokio::test]
async fn finalidades_so_o_gestor_muda_e_todos_que_leem_veem() {
    let api = Api::nova().await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let consulta = api.logado("consulta", Perfil::Consulta).await;
    let r = api.get("/api/v1/finalidades", Some(&consulta)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo.as_array().unwrap().len(), 2);
    assert_eq!(r.corpo[1]["base_legal"], "consentimento");
    assert_eq!(r.corpo[1]["termo"], Value::Null);
    let nova = json!({"nome": "Pesquisa", "base_legal": "consentimento"});
    let r = api
        .enviar("POST", "/api/v1/finalidades", Some(&vendedor), nova.clone())
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api
        .enviar("POST", "/api/v1/finalidades", Some(&gestor), nova)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/finalidades/{id}/termos"),
            Some(&vendedor),
            json!({"texto": "Aceito", "versao_atual": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let t1 = api
        .publicar_marketing(&gestor, "Aceito ofertas.", false)
        .await;
    assert_eq!(t1["versao"], 1);
    assert_eq!(t1["impressao"].as_str().unwrap().len(), 64);
    let m = api.marketing(&gestor).await;
    // a tela que mostrava "sem texto" nao publica por cima da versao 1
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/finalidades/{m}/termos"),
            Some(&gestor),
            json!({"texto": "Outro", "versao_atual": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.conflito");
    let r = api
        .get(&format!("/api/v1/finalidades/{m}/termos"), Some(&consulta))
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo[0]["texto"], "Aceito ofertas.");
    // marketing nao muda de base
    let f = &api.get("/api/v1/finalidades", Some(&gestor)).await.corpo[1];
    let mut a = f.clone();
    a["base_legal"] = json!("interesse_legitimo");
    let r = api
        .enviar("PUT", &format!("/api/v1/finalidades/{m}"), Some(&gestor), a)
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "finalidade.base_fixa"
    );
}

#[tokio::test]
async fn consentimento_na_ficha_pelo_vendedor_e_a_consulta_so_le() {
    let api = Api::nova().await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let consulta = api.logado("consulta", Perfil::Consulta).await;
    let p = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&vendedor),
            json!({"nome": "Helena", "tipo": "pf"}),
        )
        .await;
    assert_eq!(p.status, StatusCode::CREATED, "{:?}", p.corpo);
    let p = p.corpo["id"].as_i64().unwrap();
    let t = api
        .publicar_marketing(&gestor, "Aceito ofertas.", false)
        .await;
    let m = api.marketing(&gestor).await;
    let uri = format!("/api/v1/pessoas/{p}/consentimentos");
    let r = api.get(&uri, Some(&consulta)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo["cartoes"][0]["estado"], "nunca");
    assert_eq!(r.corpo["cartoes"][0]["termo"]["id"], t["id"]);
    let conceder =
        json!({"finalidade_id": m, "acao": "concede", "canal": "presencial", "termo_id": t["id"]});
    let r = api
        .enviar("POST", &uri, Some(&consulta), conceder.clone())
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api
        .enviar("POST", &uri, Some(&vendedor), conceder.clone())
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    assert_eq!(r.corpo["termo_versao"], 1);
    assert_eq!(r.corpo["usuario_nome"], "vendedor");
    let r = api.enviar("POST", &uri, Some(&vendedor), conceder).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "consentimento.ja_concedido");
    let r = api
        .enviar(
            "POST",
            &uri,
            Some(&vendedor),
            json!({"finalidade_id": m, "acao": "revoga", "canal": "telefone"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "motivo");
    let r = api
        .enviar(
            "POST",
            &uri,
            Some(&vendedor),
            json!({"finalidade_id": m, "acao": "revoga", "canal": "formulario", "motivo": "descadastro"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "consentimento.canal_invalido"
    );
    let r = api
        .enviar(
            "POST",
            &uri,
            Some(&vendedor),
            json!({"finalidade_id": m, "acao": "revoga", "canal": "telefone", "motivo": "descadastro"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let r = api.get(&uri, Some(&consulta)).await;
    assert_eq!(r.corpo["cartoes"][0]["estado"], "revogado");
    assert_eq!(r.corpo["historico"].as_array().unwrap().len(), 2);
    let r = api
        .get("/api/v1/pessoas/99999/consentimentos", Some(&consulta))
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    // a linha do tempo da ficha mostra os dois
    let ev = api
        .get(&format!("/api/v1/pessoas/{p}/eventos"), Some(&vendedor))
        .await;
    let tipos: Vec<&str> = ev.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["tipo"].as_str().unwrap())
        .collect();
    assert!(
        tipos.contains(&"consentimento.concedido") && tipos.contains(&"consentimento.revogado"),
        "{tipos:?}"
    );
}

#[tokio::test]
async fn o_formulario_manda_o_texto_que_mostrou_e_a_entrada_guarda_esse() {
    let api = Api::nova().await;
    let t = api.logado("admin", Perfil::Administrador).await;
    let chave = api.formulario(&t, "Site", "Texto 1", &[]).await;
    let (st, _, html) = api
        .pedir_texto(
            Request::get(pagina_do_canal(&chave))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("Texto 1"));
    let v1 = api.get("/api/v1/finalidades", Some(&t)).await.corpo[1]["termo"]["id"]
        .as_i64()
        .unwrap();
    assert!(
        html.contains(&format!(
            "<input type=\"hidden\" name=\"termo\" value=\"{v1}\">"
        )),
        "{html}"
    );
    // outro texto sai enquanto a pagina estava aberta: o envio guarda o que a pessoa viu
    api.publicar_marketing(&t, "Texto 2", true).await;
    let c = carimbo_de(&api, &chave).await;
    let v1s = v1.to_string();
    let campos = [
        ("nome", "Ana Souza"),
        ("telefone", "(34) 99999-0000"),
        ("marketing", "1"),
        ("termo", v1s.as_str()),
        ("carimbo", c.as_str()),
    ];
    let (st, _, _) = api
        .pedir_texto(envio_do_formulario(&chave, &campos, "192.0.2.1:1"))
        .await;
    assert_eq!(st, StatusCode::OK);
    let e = &api.get("/api/v1/entradas", Some(&t)).await.corpo["itens"][0];
    assert_eq!(e["marketing"], true);
    assert_eq!(e["versao_termo"], 1);
    // aceitar leva o consentimento para a ficha, com a versao vista (e pede renovar: a 2 mudou a finalidade)
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/entradas/{}/aceitar", e["id"]),
            Some(&t),
            json!({"rev": e["rev"], "ignorar_parecidas": true}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let p = r.corpo["pessoa_id"].as_i64().unwrap();
    let c = api
        .get(&format!("/api/v1/pessoas/{p}/consentimentos"), Some(&t))
        .await;
    assert_eq!(c.corpo["cartoes"][0]["estado"], "renovar");
    assert_eq!(c.corpo["historico"][0]["canal"], "formulario");
    assert_eq!(c.corpo["historico"][0]["termo_versao"], 1);
    // o campo escondido adulterado: nao se sabe o que a pessoa viu, e o texto vigente nao entra no lugar
    // (outra pagina, montada noutro segundo: o mesmo carimbo duas vezes e' o mesmo envio)
    let antes = crm360_core::tempo::agora() - time::Duration::seconds(20);
    let c = crm360_core::entrada::carimbo(&api.banco, &chave, antes)
        .await
        .unwrap();
    let campos = [
        ("nome", "Bia Souza"),
        ("telefone", "(34) 98888-0000"),
        ("marketing", "1"),
        ("termo", "2x"),
        ("carimbo", c.as_str()),
    ];
    let (st, _, _) = api
        .pedir_texto(envio_do_formulario(&chave, &campos, "192.0.2.1:1"))
        .await;
    assert_eq!(st, StatusCode::OK);
    let e = &api.get("/api/v1/entradas", Some(&t)).await.corpo["itens"][0];
    assert_eq!(e["nome"], "Bia Souza");
    assert_eq!(e["marketing"], false);
    assert_eq!(e["avisos"][0], "entrada.marketing_sem_termo");
}

// ------------------------------------------------------------------ titular

#[tokio::test]
async fn pedido_exportacao_e_anonimizacao_pela_api_cada_uma_com_a_sua_permissao() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&vendedor),
            json!({"nome": "Helena Prado", "documento": CPF, "contatos": [{"tipo": "email", "valor": "helena@exemplo.com.br"}]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let p = r.corpo["id"].as_i64().unwrap();
    let pedidos = format!("/api/v1/pessoas/{p}/pedidos");
    // o vendedor atende a pessoa, mas o pedido do titular e' do gestor
    let acesso = json!({"tipo": "acesso", "canal": "email"});
    let r = api
        .enviar("POST", &pedidos, Some(&vendedor), acesso.clone())
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api.enviar("POST", &pedidos, Some(&gestor), acesso).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    assert_eq!(r.corpo["dias_restantes"], 15);
    let acesso_id = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &pedidos,
            Some(&gestor),
            json!({"tipo": "acesso", "recebido_em": "2999-01-01"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "titular.data_futura"
    );
    let r = api.get("/api/v1/titular/pedidos", Some(&gestor)).await;
    assert_eq!(
        (r.corpo["abertos"].as_i64(), r.corpo["prazo_dias"].as_i64()),
        (Some(1), Some(15))
    );
    assert_eq!(
        api.get("/api/v1/titular/pedidos", Some(&vendedor))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    // exportar: JSON e planilha, com o dado inteiro
    let r = api
        .get(&format!("/api/v1/pessoas/{p}/exportacao"), Some(&gestor))
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        r.headers[header::CONTENT_DISPOSITION],
        format!("attachment; filename=\"pessoa-{p}.json\"")
    );
    assert_eq!(r.corpo["tabelas"]["pessoa"][0]["documento"], CPF);
    let (st, h, csv) = api
        .pedir_texto(
            Request::get(format!("/api/v1/pessoas/{p}/exportacao?formato=csv"))
                .header(header::AUTHORIZATION, format!("Bearer {gestor}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(h[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/csv"));
    assert!(csv.contains(&format!("pessoa;1;documento;{CPF}")));
    let r = api
        .get(&format!("/api/v1/pessoas/{p}/exportacao"), Some(&vendedor))
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api
        .get(
            &format!("/api/v1/pessoas/{p}/exportacao?formato=pdf"),
            Some(&gestor),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    // responder
    let rev = api.get(&pedidos, Some(&gestor)).await.corpo[0]["rev"]
        .as_i64()
        .unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/titular/pedidos/{acesso_id}/resposta"),
            Some(&gestor),
            json!({"acao": "atender", "rev": rev}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["estado"], "atendido");
    // eliminacao: so' o administrador ve a previa e anonimiza
    let r = api
        .enviar(
            "POST",
            &pedidos,
            Some(&gestor),
            json!({"tipo": "eliminacao"}),
        )
        .await;
    let elim = r.corpo["id"].as_i64().unwrap();
    let previa = format!("/api/v1/pessoas/{p}/anonimizacao");
    assert_eq!(
        api.get(&previa, Some(&gestor)).await.status,
        StatusCode::FORBIDDEN
    );
    let v = api.get(&previa, Some(&admin)).await;
    assert_eq!(v.status, StatusCode::OK, "{:?}", v.corpo);
    assert_eq!(v.corpo["contatos"], 1);
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/titular/pedidos/{elim}/resposta"),
            Some(&gestor),
            json!({"acao": "atender", "rev": 1}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(
        r.corpo["erro"]["codigo"],
        "titular.eliminacao_pela_anonimizacao"
    );
    let r = api
        .enviar(
            "POST",
            &previa,
            Some(&admin),
            json!({"pedido_id": elim, "hash": "0"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "titular.previa_mudou");
    let r = api
        .enviar(
            "POST",
            &previa,
            Some(&admin),
            json!({"pedido_id": elim, "hash": v.corpo["hash"]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["fichas"], json!([p]));
    assert_eq!(
        api.get(&format!("/api/v1/pessoas/{p}"), Some(&admin))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // o prazo: o gestor muda, de 1 a 30
    let r = api
        .enviar(
            "PUT",
            "/api/v1/titular/prazo",
            Some(&gestor),
            json!({"dias": 31, "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    let r = api
        .enviar(
            "PUT",
            "/api/v1/titular/prazo",
            Some(&gestor),
            json!({"dias": 30, "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    // volta a revisao nova: salvar de novo, sem reler, nao briga com a propria gravacao
    let de_novo = json!({"dias": 30, "rev": r.corpo["rev"]});
    let r = api
        .enviar("PUT", "/api/v1/titular/prazo", Some(&gestor), de_novo)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    // a outra tela, aberta antes, nao apaga o que esta gravou; e sem dizer o que leu, nao grava
    for (corpo, status) in [
        (json!({"dias": 5, "rev": 0}), StatusCode::CONFLICT),
        (json!({"dias": 5}), StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let r = api
            .enviar("PUT", "/api/v1/titular/prazo", Some(&gestor), corpo)
            .await;
        assert_eq!(r.status, status, "{:?}", r.corpo);
    }
    assert_eq!(
        api.get("/api/v1/titular/prazo", Some(&gestor)).await.corpo["dias"],
        30
    );
}

// ------------------------------------------------------------------ mascara e quem viu

/// O que a ficha de teste guarda e o perfil consulta nunca pode receber, em resposta nenhuma.
const SEGREDOS: &[&str] = &[
    "52998224725",
    "9822472",
    "99911-2233",
    "999112233",
    "helena.prado@",
    "zarquel",
    "Rua das Acacias",
    "apto 51",
    "Bairro Sigiloso",
    "Casa Sigilosa",
    "1990-05-12",
    "OBSERVACAO SIGILOSA",
    "NOTA SIGILOSA",
    "RESULTADO SIGILOSO",
    "PERDA SIGILOSA",
    "MENSAGEM SIGILOSA",
    "98888-7766",
];

/// Os ids que a catraca usa para preencher os caminhos.
struct Semeado {
    pessoa: i64,
    negocio: i64,
    tarefa: i64,
    funil: i64,
    entrada: i64,
}

/// Uma ficha com todo tipo de dado pessoal e texto livre: nota, tarefa feita, negocio perdido e uma entrada aceita
/// com mensagem.
async fn semear_segredos(api: &Api, quem: &str, admin: &str) -> Semeado {
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(quem),
            json!({"nome": "Helena Prado", "documento": CPF, "nascimento": "1990-05-12",
                   "observacao": "OBSERVACAO SIGILOSA",
                   "contatos": [{"tipo": "whatsapp", "valor": "(34) 99911-2233"},
                                {"tipo": "email", "valor": "helena.prado@zarquel.com.br"}],
                   "enderecos": [{"cep": "38400-123", "logradouro": "Rua das Acacias", "numero": "Casa Sigilosa",
                                  "complemento": "apto 51", "bairro": "Bairro Sigiloso", "cidade": "Uberlandia",
                                  "uf": "MG"}]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let pessoa = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/pessoas/{pessoa}/notas"),
            Some(quem),
            json!({"texto": "NOTA SIGILOSA"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED);
    let hoje = crm360_core::tempo::data_local(crm360_core::tempo::agora(), api.banco.fuso());
    let r = api
        .enviar(
            "POST",
            "/api/v1/tarefas",
            Some(quem),
            json!({"titulo": "Ligar", "dia": hoje.to_string(), "pessoa_id": pessoa}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let tarefa = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/tarefas/{tarefa}/concluir"),
            Some(quem),
            json!({"rev": 1, "resultado": "RESULTADO SIGILOSO"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let r = api
        .enviar(
            "POST",
            "/api/v1/negocios",
            Some(quem),
            json!({"pessoa_id": pessoa, "titulo": "Kit"}),
        )
        .await;
    let negocio = r.corpo["id"].as_i64().unwrap();
    let motivo = api.get("/api/v1/motivos-perda", Some(quem)).await.corpo[0]["id"]
        .as_i64()
        .unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/negocios/{negocio}/perder"),
            Some(quem),
            json!({"motivo_id": motivo, "texto": "PERDA SIGILOSA", "rev": 1}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let funil = api.get("/api/v1/funis", Some(quem)).await.corpo[0]["id"]
        .as_i64()
        .unwrap();
    // a entrada: chega pelo canal, a mensagem vai para a linha do tempo da ficha que nasce dela
    let r = api
        .enviar(
            "POST",
            "/api/v1/canais",
            Some(admin),
            json!({"tipo": "webhook", "nome": "Loja"}),
        )
        .await;
    let canal = r.corpo["origem"]["id"].as_i64().unwrap();
    let chave = r.corpo["origem"]["chave"].as_str().unwrap().to_string();
    let segredo = r.corpo["segredo"].as_str().unwrap().to_string();
    let rev = r.corpo["origem"]["rev"].as_i64().unwrap();
    api.enviar(
        "PUT",
        &format!("/api/v1/canais/{canal}"),
        Some(admin),
        json!({"nome": "Loja", "ativo": true, "pede_marketing": false, "sites": [], "rev": rev}),
    )
    .await;
    let corpo =
        r#"{"nome":"Bia Lopes","telefone":"(34) 98888-7766","mensagem":"MENSAGEM SIGILOSA"}"#;
    let r = api
        .pedir(envio_assinado(
            &chave,
            &segredo,
            "msg_seg",
            corpo,
            "192.0.2.9:1",
        ))
        .await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.corpo);
    let entrada = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/entradas/{entrada}/aceitar"),
            Some(admin),
            json!({"rev": 1, "ignorar_parecidas": true, "abrir_negocio": false}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    Semeado {
        pessoa,
        negocio,
        tarefa,
        funil,
        entrada,
    }
}

/// Todas as rotas GET do contrato, com os ids da semente no lugar de `{id}`.
fn rotas_de_leitura(s: &Semeado) -> Vec<String> {
    let contrato: Value = serde_json::from_str(include_str!("../openapi.json")).unwrap();
    let mut v = Vec::new();
    for (caminho, ops) in contrato["paths"].as_object().unwrap() {
        if ops.get("get").is_none() {
            continue;
        }
        let id = if caminho.starts_with("/negocios/") {
            s.negocio
        } else if caminho.starts_with("/tarefas/") {
            s.tarefa
        } else if caminho.starts_with("/funis/") {
            s.funil
        } else if caminho.starts_with("/entradas/") {
            s.entrada
        } else if caminho.starts_with("/finalidades/") || caminho.starts_with("/usuarios/") {
            1
        } else {
            s.pessoa
        };
        v.push(format!(
            "/api/v1{}",
            caminho.replace("{id}", &id.to_string())
        ));
    }
    v
}

#[tokio::test]
async fn consulta_nao_recebe_dado_pessoal_nem_texto_livre_em_rota_nenhuma() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let s = semear_segredos(&api, &gestor, &admin).await;
    let rotas = rotas_de_leitura(&s);
    assert!(rotas.len() >= 39, "{}", rotas.len());

    let mut lidas_pelo_leitor = Vec::new();
    let mut tudo_do_gestor = String::new();
    for uri in &rotas {
        for (token, de_quem) in [(&leitor, "leitor"), (&gestor, "gestor")] {
            let req = Request::get(uri.as_str())
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap();
            let (st, _, corpo) = api.pedir_texto(req).await;
            if de_quem == "gestor" {
                tudo_do_gestor.push_str(&corpo);
                continue;
            }
            for segredo in SEGREDOS {
                assert!(
                    !corpo.contains(segredo),
                    "{uri} entregou {segredo:?} ao perfil consulta: {corpo}"
                );
            }
            if st == StatusCode::OK {
                lidas_pelo_leitor.push(uri.clone());
            }
        }
    }
    // a catraca morde: as mesmas rotas, para quem ve, trazem cada segredo
    for segredo in SEGREDOS {
        assert!(
            tudo_do_gestor.contains(segredo),
            "a semente nao chegou ao gestor: {segredo:?}"
        );
    }
    // e o leitor leu de verdade as rotas da ficha, do negocio e da tarefa
    for esperada in [
        format!("/api/v1/pessoas/{}", s.pessoa),
        format!("/api/v1/pessoas/{}/eventos", s.pessoa),
        format!("/api/v1/pessoas/{}/tarefas", s.pessoa),
        format!("/api/v1/pessoas/{}/negocios", s.pessoa),
        format!("/api/v1/negocios/{}", s.negocio),
        format!("/api/v1/negocios/{}/eventos", s.negocio),
        format!("/api/v1/tarefas/{}", s.tarefa),
        "/api/v1/hoje".to_string(),
        "/api/v1/pessoas".to_string(),
    ] {
        assert!(
            lidas_pelo_leitor.contains(&esperada),
            "{esperada} nao respondeu 200 ao leitor"
        );
    }
    // a ficha da entrada tambem: a mensagem nao aparece na linha do tempo dela
    let lista = api.get("/api/v1/pessoas?texto=Bia", Some(&leitor)).await;
    let bia = lista.corpo["itens"][0]["id"].as_i64().unwrap();
    let (st, _, corpo) = api
        .pedir_texto(
            Request::get(format!("/api/v1/pessoas/{bia}"))
                .header(header::AUTHORIZATION, format!("Bearer {leitor}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        !corpo.contains("MENSAGEM SIGILOSA") && !corpo.contains("98888-7766"),
        "{corpo}"
    );
    assert!(corpo.contains("\"oculto\":true"), "{corpo}");
}

#[tokio::test]
async fn parecidas_so_para_quem_cadastra() {
    let api = Api::nova().await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    api.enviar(
        "POST",
        "/api/v1/pessoas",
        Some(&gestor),
        json!({"nome": "Helena Prado", "documento": CPF}),
    )
    .await;
    let pedido = json!({"documento": CPF});
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas/parecidas",
            Some(&leitor),
            pedido.clone(),
        )
        .await;
    assert_eq!(
        r.status,
        StatusCode::FORBIDDEN,
        "o leitor nao descobre o nome pelo documento"
    );
    let r = api
        .enviar("POST", "/api/v1/pessoas/parecidas", Some(&vendedor), pedido)
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo[0]["nome"], "Helena Prado");
}

#[tokio::test]
async fn ficha_e_lista_abertas_sem_mascara_ficam_em_quem_viu() {
    let api = Api::nova().await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let p = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&gestor),
            json!({"nome": "Helena Prado", "documento": CPF}),
        )
        .await
        .corpo["id"]
        .as_i64()
        .unwrap();
    let ficha = format!("/api/v1/pessoas/{p}");
    assert_eq!(
        api.get(&ficha, Some(&vendedor)).await.status,
        StatusCode::OK
    );
    assert_eq!(
        api.get(&ficha, Some(&vendedor)).await.status,
        StatusCode::OK
    );
    assert_eq!(api.get(&ficha, Some(&leitor)).await.status, StatusCode::OK);
    assert_eq!(
        api.get("/api/v1/pessoas/999999", Some(&vendedor))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        api.get("/api/v1/pessoas", Some(&vendedor)).await.status,
        StatusCode::OK
    );
    assert_eq!(
        api.get("/api/v1/pessoas", Some(&leitor)).await.status,
        StatusCode::OK
    );

    assert_eq!(
        api.get("/api/v1/trilha/vistos", Some(&vendedor))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let r = api.get("/api/v1/trilha/vistos", Some(&gestor)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let fichas = r.corpo["fichas"].as_array().unwrap();
    // so' a vendedora: a mascarada do leitor nao conta, o 404 nao conta
    assert_eq!(fichas.len(), 1, "{fichas:?}");
    assert_eq!(fichas[0]["usuario_nome"], "vendedor");
    assert_eq!(fichas[0]["pessoa_id"], p);
    assert_eq!(fichas[0]["vezes"], 2);
    let listas = r.corpo["listas"].as_array().unwrap();
    assert_eq!(listas.len(), 1, "{listas:?}");
    assert_eq!(
        (
            listas[0]["consultas"].as_i64(),
            listas[0]["linhas"].as_i64()
        ),
        (Some(1), Some(1))
    );
    let r = api
        .get(
            &format!("/api/v1/trilha/vistos?pessoa_id={p}"),
            Some(&gestor),
        )
        .await;
    assert_eq!(r.corpo["fichas"].as_array().unwrap().len(), 1);
    assert!(r.corpo["listas"].as_array().unwrap().is_empty());
    let r = api
        .get("/api/v1/trilha/vistos?desde=ontem", Some(&gestor))
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "desde");
}

#[tokio::test]
async fn fila_de_entradas_fica_em_quem_viu() {
    let api = Api::nova().await;
    let (chave, segredo, admin) = canal_ligado(&api).await;
    let r = api
        .pedir(envio_assinado(
            &chave,
            &segredo,
            "msg_1",
            ENVIO,
            "192.0.2.1:1",
        ))
        .await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    // quem nao tria nao ve a fila e nao deixa linha
    assert_eq!(
        api.get("/api/v1/entradas", Some(&leitor)).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        api.get("/api/v1/entradas", Some(&admin)).await.status,
        StatusCode::OK
    );
    assert_eq!(
        api.get(&format!("/api/v1/entradas/{id}"), Some(&admin))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        api.get("/api/v1/entradas/999999", Some(&admin))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // a contagem do menu nao mostra contato: nao conta
    assert_eq!(
        api.get("/api/v1/entradas/contagem", Some(&admin))
            .await
            .status,
        StatusCode::OK
    );
    let r = api.get("/api/v1/trilha/vistos", Some(&admin)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let entradas = r.corpo["entradas"].as_array().unwrap();
    assert_eq!(entradas.len(), 1, "{entradas:?}");
    assert_eq!(entradas[0]["entrada_id"], id);
    assert_eq!(entradas[0]["entrada_nome"], "Ana Souza");
    assert_eq!(entradas[0]["usuario_nome"], "admin");
    assert_eq!(entradas[0]["vezes"], 2);
    assert!(entradas[0]["pessoa_id"].is_null());
    // a trilha so' tem ids, nomes, dias e contas: o telefone de quem mandou nao volta por ela
    assert!(!r.corpo.to_string().contains("99999-0000"));
}

#[tokio::test]
async fn trilha_sensivel_mostra_o_que_tira_dado_do_sistema() {
    let api = Api::nova().await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    api.enviar(
        "POST",
        "/api/v1/pessoas",
        Some(&gestor),
        json!({"nome": "Helena Prado"}),
    )
    .await;
    let (st, _, _) = api
        .pedir_texto(
            Request::get("/api/v1/pessoas/exportar")
                .header(header::AUTHORIZATION, format!("Bearer {gestor}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    let r = api.get("/api/v1/trilha?alvo=sensivel", Some(&gestor)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let tipos: Vec<&str> = r.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["tipo"].as_str().unwrap())
        .collect();
    assert_eq!(
        tipos,
        ["pessoas.exportadas"],
        "nem a entrada na sessao nem o cadastro"
    );
}

#[tokio::test]
async fn livro_de_incidentes_pela_api_so_para_quem_gere() {
    let api = Api::nova().await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let novo = json!({"titulo": "Planilha enviada ao e-mail errado", "conhecido_em": "2026-01-05"});
    for quem in [&vendedor, &leitor] {
        let r = api
            .enviar("POST", "/api/v1/incidentes", Some(quem), novo.clone())
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
        assert_eq!(
            api.get("/api/v1/incidentes", Some(quem)).await.status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            api.get("/api/v1/controlador", Some(quem)).await.status,
            StatusCode::FORBIDDEN
        );
    }
    let r = api
        .enviar("POST", "/api/v1/incidentes", Some(&gestor), novo)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    assert_eq!(r.corpo["registrado_por"], "gestora");
    assert_eq!(r.corpo["pendencias"], json!(["avaliar"]));
    // 05/01/2026 (segunda) + 3 dias uteis
    assert_eq!(r.corpo["prazos"]["anpd"], "2026-01-08");
    for quem in [&vendedor, &leitor] {
        for caminho in [
            format!("/api/v1/incidentes/{id}"),
            format!("/api/v1/incidentes/{id}/formulario"),
        ] {
            assert_eq!(
                api.get(&caminho, Some(quem)).await.status,
                StatusCode::FORBIDDEN,
                "{caminho}"
            );
        }
        let r = api
            .enviar(
                "PUT",
                "/api/v1/controlador",
                Some(quem),
                json!({"controlador": "x", "documento": "", "pequeno_porte": false, "encarregado": "",
                       "contato_encarregado": "", "feriados": [], "rev": 0}),
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
    }
    let passos = format!("/api/v1/incidentes/{id}/passos");
    let avaliacao = json!({"rev": 0, "passo": {"tipo": "avaliacao", "dados": {
        "circunstancias": "Planilha com 40 clientes enviada a outro destinatario.",
        "categorias": ["identificacao", "contato"], "titulares": 40, "riscos": "Contato indevido.",
        "afeta_direitos": true, "criterios": ["financeiros"]}}});
    let r = api
        .enviar("POST", &passos, Some(&gestor), avaliacao.clone())
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["relevante"], true);
    assert_eq!(
        r.corpo["pendencias"],
        json!(["comunicar_anpd", "comunicar_titulares"])
    );
    // a tela que ainda mostrava a revisao 0
    let r = api.enviar("POST", &passos, Some(&gestor), avaliacao).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "incidente.mudou");
    // fora do prazo, sem o motivo
    let anpd = json!({"rev": 1, "passo": {"tipo": "comunicado_anpd", "dados": {
        "em": "2026-01-20", "conteudo": "Formulario enviado."}}});
    let r = api.enviar("POST", &passos, Some(&gestor), anpd).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "motivo_demora");
    let r = api
        .enviar(
            "POST",
            &passos,
            Some(&gestor),
            json!({"rev": 1, "passo": {"tipo": "encerrado"}}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "incidente.pendente");
    assert_eq!(
        api.enviar(
            "POST",
            &passos,
            Some(&vendedor),
            json!({"rev": 1, "passo": {"tipo": "encerrado"}})
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    // controlador e formulario
    let r = api
        .enviar(
            "PUT",
            "/api/v1/controlador",
            Some(&gestor),
            json!({"controlador": "Loja Exemplo Ltda", "documento": "11.222.333/0001-81", "pequeno_porte": false,
                   "encarregado": "Maria", "contato_encarregado": "privacidade@exemplo.com.br",
                   "feriados": ["2026-01-20"], "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(
        api.get("/api/v1/controlador", Some(&gestor)).await.corpo["controlador"],
        "Loja Exemplo Ltda"
    );
    let r = api
        .get(
            &format!("/api/v1/incidentes/{id}/formulario"),
            Some(&gestor),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let itens = r.corpo["itens"].as_array().unwrap();
    assert_eq!(itens.len(), 12);
    assert_eq!(itens[8]["valor"], "Loja Exemplo Ltda 11.222.333/0001-81");
    assert_eq!(r.corpo["completo"], false);
    assert_eq!(
        api.get("/api/v1/incidentes/999", Some(&gestor))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let r = api.get("/api/v1/incidentes", Some(&gestor)).await;
    assert_eq!(r.corpo["itens"][0]["id"], id);
    assert_eq!(r.corpo["itens"][0]["proximo_prazo"], "2026-01-08");
    // a trilha guarda o registro, o passo e a mudanca do controlador
    let r = api.get("/api/v1/trilha", Some(&gestor)).await;
    let tipos: Vec<&str> = r.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["tipo"].as_str().unwrap())
        .filter(|t| t.starts_with("incidente."))
        .collect();
    assert_eq!(tipos.len(), 3, "{tipos:?}");
}

// ------------------------------------------------------------------ avisos para outro sistema

/// Um recebedor de avisos neste computador: responde 204 e guarda os ids recebidos.
async fn recebedor_de_avisos() -> (SocketAddr, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use axum::routing::post;
    let caixa: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
    let c = caixa.clone();
    let app = Router::new().route(
        "/ok",
        post(move |h: axum::http::HeaderMap| {
            let c = c.clone();
            async move {
                let id = h
                    .get("webhook-id")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                c.lock().unwrap().push(id);
                StatusCode::NO_CONTENT
            }
        }),
    );
    let ouvinte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let end = ouvinte.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(ouvinte, app).await.unwrap();
    });
    (end, caixa)
}

fn destino_novo(url: &str, rede_interna: bool) -> Value {
    json!({"nome": "ERP", "url": url, "eventos": ["negocio.ganho"], "rede_interna": rede_interna})
}

#[tokio::test]
async fn avisos_so_o_administrador() {
    let api = Api::nova().await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    for quem in [&gestor, &vendedor, &leitor] {
        for uri in ["/api/v1/saidas", "/api/v1/saidas/eventos"] {
            assert_eq!(
                api.get(uri, Some(quem)).await.status,
                StatusCode::FORBIDDEN,
                "{uri}"
            );
        }
        let r = api
            .enviar(
                "POST",
                "/api/v1/saidas",
                Some(quem),
                destino_novo("https://erp.exemplo.com.br/a", false),
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
    }
    let admin = api.logado("admin", Perfil::Administrador).await;
    let r = api.get("/api/v1/saidas/eventos", Some(&admin)).await;
    assert_eq!(r.status, StatusCode::OK);
    let ganho = r
        .corpo
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["tipo"] == "negocio.ganho")
        .unwrap();
    assert_ne!(
        ganho["texto"], "evento.negocio.ganho",
        "o texto vem do catalogo"
    );
}

#[tokio::test]
async fn endereco_do_destino_e_conferido_antes_de_gravar() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    for (url, interna, codigo) in [
        ("https://localhost/a", true, "saida.rede_proibida"),
        ("https://127.0.0.1/a", true, "saida.rede_proibida"),
        (
            "https://169.254.169.254/latest/meta-data",
            true,
            "saida.rede_proibida",
        ),
        ("https://[::ffff:127.0.0.1]/a", true, "saida.rede_proibida"),
        ("https://2130706433/a", true, "saida.rede_proibida"),
        ("https://192.168.0.10/a", false, "saida.rede_interna"),
        ("http://erp.exemplo.com.br/a", false, "saida.url_sem_https"),
        (
            "https://u:s@erp.exemplo.com.br/a",
            false,
            "saida.url_com_senha",
        ),
    ] {
        let r = api
            .enviar(
                "POST",
                "/api/v1/saidas",
                Some(&admin),
                destino_novo(url, interna),
            )
            .await;
        assert_eq!(
            r.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{url}: {:?}",
            r.corpo
        );
        assert_eq!(
            r.corpo["erro"]["campos"][0]["codigo"], codigo,
            "{url}: {:?}",
            r.corpo
        );
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM saida_destino")
        .fetch_one(api.banco.pool())
        .await
        .unwrap();
    assert_eq!(n, 0, "nada gravado");
}

#[tokio::test]
async fn destino_pela_api_do_cadastro_a_exclusao() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/saidas",
            Some(&admin),
            destino_novo("https://erp.exemplo.com.br/avisos", false),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let segredo = r.corpo["segredo"].as_str().unwrap().to_string();
    assert!(segredo.starts_with("whsec_"));
    let id = r.corpo["destino"]["id"].as_i64().unwrap();
    assert_eq!(r.corpo["destino"]["ativo"], false);
    let lista = api.get("/api/v1/saidas", Some(&admin)).await;
    assert!(
        !lista.corpo.to_string().contains(&segredo),
        "o segredo nao volta"
    );
    let mut d = api
        .get(&format!("/api/v1/saidas/{id}"), Some(&admin))
        .await
        .corpo;
    d["ativo"] = json!(true);
    let r = api
        .enviar("PUT", &format!("/api/v1/saidas/{id}"), Some(&admin), d)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["ativo"], true);
    let rev = r.corpo["rev"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/saidas/{id}/segredo"),
            Some(&admin),
            json!({"rev": rev}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_ne!(r.corpo["segredo"], segredo.as_str());
    let rev = r.corpo["rev"].as_i64().unwrap();
    // sem o envio ligado (o servidor de teste), o Testar avisa em vez de fingir
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/saidas/{id}/testar"),
            Some(&admin),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "saida.sem_rede");
    let r = api
        .pedir(
            Request::delete(format!("/api/v1/saidas/{id}?rev={rev}"))
                .header(header::AUTHORIZATION, format!("Bearer {admin}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    assert_eq!(
        api.get(&format!("/api/v1/saidas/{id}"), Some(&admin))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let trilha: i64 =
        sqlx::query_scalar("SELECT count(*) FROM evento WHERE tipo = 'saida.destino'")
            .fetch_one(api.banco.pool())
            .await
            .unwrap();
    assert_eq!(trilha, 4, "criado, alterado, segredo, excluido");
}

#[tokio::test]
async fn testar_envia_de_verdade_e_fica_nas_tentativas() {
    let (end, caixa) = recebedor_de_avisos().await;
    let banco = Banco::em_memoria().await.unwrap();
    let estado = Estado::novo(banco.clone(), Config::default()).com_saida(std::sync::Arc::new(
        crm360_saida::Saida::nova(true).unwrap(),
    ));
    let api = Api {
        app: roteador(estado),
        banco,
    };
    let admin = api.logado("admin", Perfil::Administrador).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/saidas",
            Some(&admin),
            destino_novo(&format!("http://{end}/ok"), true),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["destino"]["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/saidas/{id}/testar"),
            Some(&admin),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["ok"], true);
    assert_eq!(r.corpo["resposta"], 204);
    assert_eq!(caixa.lock().unwrap().len(), 1);
    let r = api
        .get(&format!("/api/v1/saidas/{id}/tentativas"), Some(&admin))
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo[0]["tipo"], "teste");
    assert_eq!(r.corpo[0]["codigo"], "saida.entregue");
    // o teste nao se reenvia
    let entrega = r.corpo[0]["entrega_id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/saidas/entregas/{entrega}/reenviar"),
            Some(&admin),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "saida.nao_reenvia");
}

#[tokio::test]
async fn reenviar_todas_do_destino_pela_api() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let gestor = api.logado("gestor", Perfil::Gestor).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/saidas",
            Some(&admin),
            destino_novo("https://erp.exemplo.com.br/avisos", false),
        )
        .await;
    let id = r.corpo["destino"]["id"].as_i64().unwrap();
    let agora = crm360_core::tempo::agora_texto();
    sqlx::query("UPDATE saida_destino SET ativo = 1 WHERE id = ?")
        .bind(id)
        .execute(api.banco.pool())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO saida_entrega (destino_id, tipo, msg_id, estado, tentativas, proxima_em, criada_em)
         VALUES (?1, 'pessoa.cadastrada', 'msg_a', 'falhou', 10, ?2, ?2)",
    )
    .bind(id)
    .bind(&agora)
    .execute(api.banco.pool())
    .await
    .unwrap();
    let rota = format!("/api/v1/saidas/{id}/reenviar");
    let r = api.enviar("POST", &rota, Some(&gestor), json!({})).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let d = api
        .get(&format!("/api/v1/saidas/{id}"), Some(&admin))
        .await
        .corpo;
    assert_eq!(d["nao_entregues"], 1);
    let r = api.enviar("POST", &rota, Some(&admin), json!({})).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["entregas"], 1);
    let r = api.enviar("POST", &rota, Some(&admin), json!({})).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "saida.nada_a_reenviar");
}

// ------------------------------------------------------------------ consulta de CNPJ e CEP

/// Servicos de consulta falsos neste computador: respondem a empresa e o endereco do Testar.
async fn servicos_de_consulta() -> SocketAddr {
    use axum::routing::get;
    let app = Router::new()
        .route(
            "/cnpj/brasilapi/{chave}",
            get(
                |axum::extract::Path(chave): axum::extract::Path<String>| async move {
                    axum::Json(
                        json!({"cnpj": chave, "razao_social": "EMPRESA DE EXEMPLO LTDA",
                                  "nome_fantasia": "EXEMPLO", "municipio": "SAO PAULO", "uf": "SP",
                                  "descricao_situacao_cadastral": "ATIVA",
                                  "qsa": [{"nome_socio": "SOCIA DE EXEMPLO"}]}),
                    )
                },
            ),
        )
        .route(
            "/cep/viacep/{chave}/json/",
            get(|| async {
                axum::Json(
                    json!({"cep": "01001-000", "logradouro": "Praça da Sé", "bairro": "Sé",
                                  "localidade": "São Paulo", "uf": "SP"}),
                )
            }),
        );
    let ouvinte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let end = ouvinte.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(ouvinte, app).await.unwrap();
    });
    end
}

async fn api_com_consulta() -> Api {
    let end = servicos_de_consulta().await;
    let banco = Banco::em_memoria().await.unwrap();
    let c = crm360_saida::consulta::Consulta::nova(true)
        .unwrap()
        .com_base_de_teste(&format!("http://{end}"));
    let estado =
        Estado::novo(banco.clone(), Config::default()).com_consulta(std::sync::Arc::new(c));
    Api {
        app: roteador(estado),
        banco,
    }
}

#[tokio::test]
async fn consulta_quem_cadastra_e_so_o_administrador_liga_e_testa() {
    let api = api_com_consulta().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let r = api.get("/api/v1/consulta", Some(&vendedor)).await;
    assert_eq!(
        (r.status, &r.corpo),
        (StatusCode::OK, &json!({"ativa": false}))
    );
    assert_eq!(
        api.get("/api/v1/consulta", Some(&leitor)).await.status,
        StatusCode::FORBIDDEN
    );
    for uri in ["/api/v1/consulta/config", "/api/v1/consulta/provedores"] {
        assert_eq!(
            api.get(uri, Some(&vendedor)).await.status,
            StatusCode::FORBIDDEN,
            "{uri}"
        );
    }
    for (metodo, uri, corpo) in [
        (
            "PUT",
            "/api/v1/consulta/config",
            json!({"ativa": true, "cnpj": ["brasilapi"], "cep": ["viacep"], "rev": 0}),
        ),
        ("POST", "/api/v1/consulta/testar", json!({})),
    ] {
        let r = api.enviar(metodo, uri, Some(&vendedor), corpo).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{uri}");
    }
    let r = api
        .enviar(
            "POST",
            "/api/v1/consulta/cnpj",
            Some(&leitor),
            json!({"valor": "11222333000181"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    // desligada: o documento errado e' apontado, o certo e' conflito
    let r = api
        .enviar(
            "POST",
            "/api/v1/consulta/cnpj",
            Some(&vendedor),
            json!({"valor": CPF}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"], "consulta.so_cnpj",
        "{:?}",
        r.corpo
    );
    let r = api
        .enviar(
            "POST",
            "/api/v1/consulta/cnpj",
            Some(&vendedor),
            json!({"valor": "11222333000181"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "consulta.desligada");
    // o administrador testa antes de ligar
    let r = api
        .enviar("POST", "/api/v1/consulta/testar", Some(&admin), json!({}))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["ok"], true);
    assert_eq!(r.corpo["provedor_cnpj"], "brasilapi");
    assert_eq!(r.corpo["provedor_cep"], "viacep");
    let r = api.get("/api/v1/consulta/provedores", Some(&admin)).await;
    assert_eq!(r.corpo.as_array().unwrap().len(), 4);
    let r = api
        .enviar(
            "PUT",
            "/api/v1/consulta/config",
            Some(&admin),
            json!({"ativa": true, "cnpj": ["brasilapi"], "cep": ["viacep"], "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let r = api
        .enviar(
            "PUT",
            "/api/v1/consulta/config",
            Some(&admin),
            json!({"ativa": true, "cnpj": ["receitaws"], "cep": ["viacep"], "rev": r.corpo["rev"]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "consulta.provedor_desconhecido"
    );
    let r = api.get("/api/v1/consulta", Some(&vendedor)).await;
    assert_eq!(r.corpo, json!({"ativa": true}));
    // ligada: consulta e devolve sem o quadro de socios
    let r = api
        .enviar(
            "POST",
            "/api/v1/consulta/cnpj",
            Some(&vendedor),
            json!({"valor": "11.222.333/0001-81"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["situacao"], "ok");
    assert_eq!(
        r.corpo["empresa"]["razao_social"],
        "EMPRESA DE EXEMPLO LTDA"
    );
    assert!(!r.corpo.to_string().contains("SOCIA"));
    let r = api
        .enviar(
            "POST",
            "/api/v1/consulta/cep",
            Some(&vendedor),
            json!({"valor": "01001-000"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["endereco"]["cidade"], "São Paulo");
    let r = api
        .enviar(
            "POST",
            "/api/v1/consulta/cep",
            Some(&vendedor),
            json!({"valor": "00100-000"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "consulta.cep_invalido"
    );
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM evento WHERE tipo = 'consulta.configurada'")
            .fetch_one(api.banco.pool())
            .await
            .unwrap();
    assert_eq!(n, 1, "so' a configuracao gravada vai para a trilha");
}

#[tokio::test]
async fn muitas_consultas_do_mesmo_usuario_esperam_e_outro_usuario_segue() {
    let api = api_com_consulta().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    api.enviar(
        "PUT",
        "/api/v1/consulta/config",
        Some(&admin),
        json!({"ativa": true, "cnpj": ["brasilapi"], "cep": ["viacep"], "rev": 0}),
    )
    .await;
    for i in 0..crm360_api::CONSULTAS_POR_MINUTO {
        let r = api
            .enviar(
                "POST",
                "/api/v1/consulta/cnpj",
                Some(&vendedor),
                json!({"valor": "11222333000181"}),
            )
            .await;
        assert_eq!(
            r.status,
            StatusCode::OK,
            "{i}: a memoria local conta, mas ainda cabe"
        );
    }
    let r = api
        .enviar(
            "POST",
            "/api/v1/consulta/cep",
            Some(&vendedor),
            json!({"valor": "01001000"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(r.corpo["erro"]["codigo"], "consulta.limite_local");
    assert!((1..=60).contains(&espera(&r.headers)));
    let r = api
        .enviar(
            "POST",
            "/api/v1/consulta/cep",
            Some(&admin),
            json!({"valor": "01001000"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
}

#[tokio::test]
async fn servidor_sem_a_consulta_nao_oferece_o_botao_nem_consulta() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    api.enviar(
        "PUT",
        "/api/v1/consulta/config",
        Some(&admin),
        json!({"ativa": true, "cnpj": ["brasilapi"], "cep": ["viacep"], "rev": 0}),
    )
    .await;
    let r = api.get("/api/v1/consulta", Some(&admin)).await;
    assert_eq!(r.corpo, json!({"ativa": false}));
    for uri in ["/api/v1/consulta/testar", "/api/v1/consulta/cnpj"] {
        let r = api
            .enviar(
                "POST",
                uri,
                Some(&admin),
                json!({"valor": "11222333000181"}),
            )
            .await;
        assert_eq!(r.status, StatusCode::CONFLICT, "{uri}");
        assert_eq!(r.corpo["erro"]["codigo"], "consulta.sem_rede");
    }
}

// ------------------------------------------------------------------ servidor de e-mail

async fn api_com_email() -> Api {
    let banco = Banco::em_memoria().await.unwrap();
    let estado = Estado::novo(banco.clone(), Config::default())
        .com_email(std::sync::Arc::new(crm360_saida::email::Email::nova(true)));
    Api {
        app: roteador(estado),
        banco,
    }
}

/// Uma porta deste computador sem ninguem ouvindo.
async fn porta_fechada() -> u16 {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let p = l.local_addr().unwrap().port();
    drop(l);
    p
}

#[tokio::test]
async fn servidor_de_email_so_o_administrador_e_a_senha_nao_volta() {
    let api = api_com_email().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let gestor = api.logado("gestor", Perfil::Gestor).await;
    for (metodo, uri) in [
        ("GET", "/api/v1/email/config"),
        ("PUT", "/api/v1/email/config"),
        ("POST", "/api/v1/email/testar"),
        ("POST", "/api/v1/email/teste"),
    ] {
        let corpo = json!({"ligado": false, "servidor": "", "porta": 465, "seguranca": "tls", "usuario": "",
            "remetente": "", "nome_remetente": "", "hora_resumo": 7, "endereco": "", "rev": 0});
        let r = api.enviar(metodo, uri, Some(&gestor), corpo).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{metodo} {uri}");
    }
    let r = api.get("/api/v1/email/config", Some(&admin)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.corpo["ligado"], false);
    assert_eq!(r.corpo["seguranca"], "tls");
    assert_eq!(r.corpo["porta"], 465);
    // sem servidor: Testar nao tem o que testar
    let r = api
        .enviar("POST", "/api/v1/email/testar", Some(&admin), json!({}))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "email.sem_servidor");
    let r = api
        .enviar(
            "PUT",
            "/api/v1/email/config",
            Some(&admin),
            json!({"ligado": true, "servidor": "https://smtp.exemplo.com.br", "porta": 465,
                   "seguranca": "tls", "usuario": "", "remetente": "avisos@exemplo.com.br", "nome_remetente": "",
                   "hora_resumo": 7, "endereco": "", "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "email.servidor_invalido"
    );
    // cifra em claro nao existe
    let r = api
        .enviar(
            "PUT",
            "/api/v1/email/config",
            Some(&admin),
            json!({"ligado": false, "seguranca": "nenhuma"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    let porta = porta_fechada().await;
    let r = api
        .enviar(
            "PUT",
            "/api/v1/email/config",
            Some(&admin),
            json!({"ligado": false, "servidor": "127.0.0.1", "porta": porta, "seguranca": "starttls",
                   "usuario": "avisos", "senha": "senha do servidor",
                   "remetente": "avisos@exemplo.com.br", "nome_remetente": "Loja", "hora_resumo": 7,
                   "endereco": "", "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["senha_definida"], true);
    assert!(r.corpo.get("senha").is_none(), "{:?}", r.corpo);
    let r = api.get("/api/v1/email/config", Some(&admin)).await;
    assert!(!r.corpo.to_string().contains("senha do servidor"));
    assert_eq!(r.corpo["senha_definida"], true);
    // Testar: a falha do servidor vem com 200 e o codigo da etapa
    let r = api
        .enviar("POST", "/api/v1/email/testar", Some(&admin), json!({}))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(
        (r.corpo["ok"].clone(), r.corpo["codigo"].clone()),
        (json!(false), json!("email.conexao"))
    );
    // e-mail de teste: vai para quem pediu; sem e-mail no cadastro, recusa
    let r = api
        .enviar("POST", "/api/v1/email/teste", Some(&admin), json!({}))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "email.usuario_sem_email");
    sqlx::query("UPDATE usuario SET email = 'admin@exemplo.com.br' WHERE login = 'admin'")
        .execute(api.banco.pool())
        .await
        .unwrap();
    let r = api
        .enviar("POST", "/api/v1/email/teste", Some(&admin), json!({}))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["para"], "admin@exemplo.com.br");
    assert_eq!(r.corpo["codigo"], "email.conexao");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM evento WHERE tipo = 'email.configurado'")
        .fetch_one(api.banco.pool())
        .await
        .unwrap();
    assert_eq!(n, 1, "so' a configuracao gravada vai para a trilha");
}

#[tokio::test]
async fn servidor_sem_o_envio_de_email_grava_a_configuracao_e_nao_testa() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let r = api
        .enviar(
            "PUT",
            "/api/v1/email/config",
            Some(&admin),
            json!({"ligado": false, "servidor": "smtp.exemplo.com.br", "porta": 465, "seguranca": "tls", "usuario": "",
                   "remetente": "avisos@exemplo.com.br", "nome_remetente": "", "hora_resumo": 7, "endereco": "", "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    for uri in ["/api/v1/email/testar", "/api/v1/email/teste"] {
        let r = api.enviar("POST", uri, Some(&admin), json!({})).await;
        assert_eq!(r.status, StatusCode::CONFLICT, "{uri}");
        assert_eq!(r.corpo["erro"]["codigo"], "email.sem_rede");
    }
}

#[tokio::test]
async fn cada_um_muda_os_proprios_avisos_e_so_o_administrador_ve_a_fila() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let r = api.get("/api/v1/eu/avisos", Some(&vendedor)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(
        (
            &r.corpo["lead"],
            &r.corpo["resumo"],
            &r.corpo["pode_lead"],
            &r.corpo["servidor_ligado"]
        ),
        (&json!(true), &json!(true), &json!(true), &json!(false))
    );
    assert_eq!(r.corpo["hora_resumo"], 7);
    let r = api
        .enviar(
            "PUT",
            "/api/v1/eu/avisos",
            Some(&vendedor),
            json!({"lead": false, "resumo": true}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(
        (&r.corpo["lead"], &r.corpo["resumo"]),
        (&json!(false), &json!(true))
    );
    // o do administrador nao mudou
    let r = api.get("/api/v1/eu/avisos", Some(&admin)).await;
    assert_eq!(r.corpo["lead"], true);
    let r = api
        .enviar(
            "PUT",
            "/api/v1/eu/avisos",
            Some(&leitor),
            json!({"lead": true, "resumo": false}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "email.lead_sem_triagem"
    );
    assert_eq!(
        api.get("/api/v1/email/avisos", Some(&vendedor))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let r = api.get("/api/v1/email/avisos", Some(&admin)).await;
    assert_eq!((r.status, &r.corpo), (StatusCode::OK, &json!([])));
}

#[tokio::test]
async fn usuario_ganha_email_que_a_lista_mostra_e_ausente_mantem() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/usuarios",
            Some(&admin),
            json!({"login": "bia", "nome": "Bia Souza", "perfil": "vendedor", "email": "Bia@Exemplo.com.br"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            "/api/v1/usuarios",
            Some(&admin),
            json!({"login": "cid", "nome": "Cid", "perfil": "vendedor", "email": "BIA@exemplo.com.br"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "usuario.email_repetido"
    );
    let r = api
        .get(&format!("/api/v1/usuarios/{id}"), Some(&admin))
        .await;
    assert_eq!(r.corpo["email"], "bia@exemplo.com.br");
    let rev = r.corpo["rev"].as_i64().unwrap();
    // sem o campo: mantem
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/usuarios/{id}"),
            Some(&admin),
            json!({"nome": "Bia S.", "perfil": "vendedor", "ativo": true, "rev": rev}),
        )
        .await;
    assert!(r.status.is_success(), "{:?}", r.corpo);
    let r = api
        .get(&format!("/api/v1/usuarios/{id}"), Some(&admin))
        .await;
    assert_eq!(r.corpo["email"], "bia@exemplo.com.br");
    let rev = r.corpo["rev"].as_i64().unwrap();
    // vazio: apaga
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/usuarios/{id}"),
            Some(&admin),
            json!({"nome": "Bia S.", "perfil": "vendedor", "ativo": true, "email": "", "rev": rev}),
        )
        .await;
    assert!(r.status.is_success(), "{:?}", r.corpo);
    let r = api.get("/api/v1/usuarios", Some(&admin)).await;
    let bia = r
        .corpo
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == id)
        .unwrap()
        .clone();
    assert!(bia["email"].is_null(), "{bia:?}");
}

// ------------------------------------------------------------------ uso pela rede

#[tokio::test]
async fn uso_pela_rede_so_o_administrador_liga_e_a_autoridade_e_aberta() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let gestor = api.logado("gestor", Perfil::Gestor).await;
    assert_eq!(
        api.get("/api/v1/rede", Some(&gestor)).await.status,
        StatusCode::FORBIDDEN
    );
    let r = api
        .enviar(
            "PUT",
            "/api/v1/rede",
            Some(&gestor),
            json!({"ligado": true, "porta": 8361, "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api.get("/api/v1/rede", Some(&admin)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(
        r.corpo,
        json!({"config": {"ligado": false, "porta": 8361, "rev": 0}, "em_uso": false, "enderecos": [],
               "impressao": "", "reiniciar": false})
    );
    // sem autoridade ainda: 404, sem login
    assert_eq!(
        api.get("/api/v1/rede/autoridade.crt", None).await.status,
        StatusCode::NOT_FOUND
    );
    let r = api
        .enviar(
            "PUT",
            "/api/v1/rede",
            Some(&admin),
            json!({"ligado": true, "porta": 80, "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "rede.porta_invalida"
    );
    let r = api
        .enviar(
            "PUT",
            "/api/v1/rede",
            Some(&admin),
            json!({"ligado": true, "porta": 8443, "rev": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    // gravado mas nao valendo: feche e abra o programa
    assert_eq!(
        (&r.corpo["em_uso"], &r.corpo["reiniciar"]),
        (&json!(false), &json!(true))
    );
    // o executavel gera a autoridade ao abrir; aqui, direto pelo nucleo
    let c = crm360_core::rede::certificados(&api.banco, None, crm360_core::tempo::agora())
        .await
        .unwrap();
    let req = Request::get("/api/v1/rede/autoridade.crt")
        .body(Body::empty())
        .unwrap();
    let resp = api.app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()[header::CONTENT_TYPE],
        "application/x-x509-ca-cert"
    );
    assert!(resp.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .contains("gaiacrm360-autoridade.crt"));
    let corpo = String::from_utf8(
        resp.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    assert_eq!(corpo, crm360_core::rede::pem(&c.autoridade));
    let r = api.get("/api/v1/rede", Some(&admin)).await;
    assert_eq!(
        r.corpo["impressao"],
        crm360_core::rede::impressao(&c.autoridade)
    );
}

#[tokio::test]
async fn o_fuso_e_do_administrador_e_a_sessao_de_todos_passa_a_ele() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let gestor = api.logado("gestor", Perfil::Gestor).await;
    let corpo = json!({"minutos": -240, "rev": 0});
    for (metodo, c) in [("GET", json!(null)), ("PUT", corpo.clone())] {
        let r = api.enviar(metodo, "/api/v1/fuso", Some(&gestor), c).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{metodo}");
    }
    let r = api.get("/api/v1/fuso", Some(&admin)).await;
    assert_eq!(r.corpo, json!({"minutos": -180, "rev": 0}));
    let ruim = json!({"minutos": -200, "rev": 0});
    let r = api.enviar("PUT", "/api/v1/fuso", Some(&admin), ruim).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "minutos");
    let r = api
        .enviar("PUT", "/api/v1/fuso", Some(&admin), corpo.clone())
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let r = api.enviar("PUT", "/api/v1/fuso", Some(&admin), corpo).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "a revisao velha");
    let r = api.get("/api/v1/eu", Some(&gestor)).await;
    assert_eq!(r.corpo["fuso_minutos"], -240, "{:?}", r.corpo);
    // e quem ja' estava com a tela aberta sabe pelo pedido de cada minuto
    let r = api.get("/api/v1/tarefas/contagem", Some(&gestor)).await;
    assert_eq!(r.corpo["fuso_minutos"], -240, "{:?}", r.corpo);
}

#[tokio::test]
async fn com_a_rede_em_uso_a_tela_mostra_os_enderecos_e_o_cookie_e_seguro() {
    let banco = Banco::em_memoria().await.unwrap();
    let base = Estado::novo(
        banco.clone(),
        Config {
            cookie_seguro: false,
            ..Config::default()
        },
    )
    .com_rede(crm360_api::RedeEmUso {
        porta: 8361,
        enderecos: vec!["https://192.168.0.10:8361".into()],
    });
    let api = Api {
        app: roteador(base.clone()),
        banco: banco.clone(),
    };
    let admin = api.logado("admin", Perfil::Administrador).await;
    let r = api.get("/api/v1/rede", Some(&admin)).await;
    // em uso, mas o gravado e' desligado: reiniciar
    assert_eq!(
        (&r.corpo["em_uso"], &r.corpo["reiniciar"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(r.corpo["enderecos"], json!(["https://192.168.0.10:8361"]));
    api.enviar(
        "PUT",
        "/api/v1/rede",
        Some(&admin),
        json!({"ligado": true, "porta": 8361, "rev": 0}),
    )
    .await;
    let r = api.get("/api/v1/rede", Some(&admin)).await;
    assert_eq!(r.corpo["reiniciar"], false);
    // outra porta: so' vale ao abrir de novo
    let r = api
        .enviar(
            "PUT",
            "/api/v1/rede",
            Some(&admin),
            json!({"ligado": true, "porta": 8443, "rev": r.corpo["config"]["rev"]}),
        )
        .await;
    assert_eq!(r.corpo["reiniciar"], true);
    // o mesmo estado no ouvinte da rede: cookie com Secure; no do proprio computador, sem
    let rede = Api {
        app: roteador(base.com_cookie_seguro(true)),
        banco: banco.clone(),
    };
    let entrar = |app: &Api| {
        let req = Request::post("/api/v1/sessao")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"login": "admin", "senha": NOVA}).to_string(),
            ))
            .unwrap();
        app.app.clone().oneshot(req)
    };
    let c = entrar(&rede).await.unwrap();
    assert!(c.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .contains("Secure"));
    let c = entrar(&api).await.unwrap();
    assert!(!c.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .contains("Secure"));
}

// ------------------------------------------------------------------ anexos

/// Um PDF de `tamanho` bytes (o cabecalho e espacos); `n` muda o conteudo.
fn pdf_de(tamanho: usize, n: u32) -> Vec<u8> {
    let mut v = format!("%PDF-1.7\n% {n}\n").into_bytes();
    v.resize(tamanho.max(v.len()), b' ');
    v
}

async fn ficha_nova(api: &Api, t: &str, nome: &str) -> i64 {
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(t),
            json!({"nome": nome, "ignorar_parecidas": true}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    r.corpo["id"].as_i64().unwrap()
}

impl Api {
    /// Pedido cuja resposta sao bytes.
    async fn pedir_bytes(
        &self,
        req: Request<Body>,
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let r = self.app.clone().oneshot(req).await.unwrap();
        let status = r.status();
        let headers = r.headers().clone();
        let bytes = r.into_body().collect().await.unwrap().to_bytes();
        (status, headers, bytes.to_vec())
    }

    async fn baixar(&self, uri: &str, t: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let req = Request::get(uri)
            .header(header::AUTHORIZATION, format!("Bearer {t}"))
            .body(Body::empty())
            .unwrap();
        self.pedir_bytes(req).await
    }
}

#[tokio::test]
async fn anexo_pela_api_anexa_lista_baixa_como_download_e_remove() {
    let api = Api::nova().await;
    let t = api.logado("gestora", Perfil::Gestor).await;
    let id = ficha_nova(&api, &t, "Helena Prado").await;
    // 3 MB: passa do limite comum de corpo e chega ao nucleo
    let arquivo = pdf_de(3 * 1024 * 1024, 1);
    let uri = format!("/api/v1/pessoas/{id}/anexos");
    let pedido = json!({"nome": "Contrato São \"1\".pdf", "conteudo": em_base64(&arquivo)});
    let r = api.enviar("POST", &uri, Some(&t), pedido.clone()).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    assert_eq!(r.corpo["repetido"], false);
    let anexo_id = r.corpo["id"].as_i64().unwrap();
    let de_novo = api.enviar("POST", &uri, Some(&t), pedido).await;
    assert_eq!(de_novo.status, StatusCode::OK);
    assert_eq!(de_novo.corpo["repetido"], true);
    assert_eq!(de_novo.corpo["id"], anexo_id);
    let lista = api.get(&uri, Some(&t)).await;
    assert_eq!(lista.status, StatusCode::OK);
    assert_eq!(lista.corpo["itens"][0]["nome"], "Contrato São _1_.pdf");
    assert_eq!(lista.corpo["itens"][0]["tipo"], "pdf");
    assert_eq!(lista.corpo["itens"][0]["bytes"], arquivo.len());
    assert_eq!(lista.corpo["teto_bytes"], 10 * 1024 * 1024);
    assert_eq!(lista.corpo["mascarado"], false);
    let (st, h, bytes) = api.baixar(&format!("/api/v1/anexos/{anexo_id}"), &t).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(bytes, arquivo);
    assert_eq!(h[header::CONTENT_TYPE], "application/pdf");
    let disp = h[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(
        disp.starts_with("attachment; filename=\"Contrato S_o _1_.pdf\""),
        "{disp}"
    );
    assert!(
        disp.contains("filename*=UTF-8''Contrato%20S%C3%A3o%20_1_.pdf"),
        "{disp}"
    );
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(h[header::CACHE_CONTROL], "private, no-store");
    assert!(h[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .contains("sandbox"));
    // baixar e' ver dado pessoal: fica em quem viu
    let vistos: i64 = sqlx::query_scalar("SELECT count(*) FROM visto_ficha WHERE pessoa_id = ?")
        .bind(id)
        .fetch_one(api.banco.pool())
        .await
        .unwrap();
    assert_eq!(vistos, 1);
    let r = api
        .enviar(
            "DELETE",
            &format!("/api/v1/anexos/{anexo_id}"),
            Some(&t),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    let (st, _, _) = api.baixar(&format!("/api/v1/anexos/{anexo_id}"), &t).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let eventos = api
        .get(&format!("/api/v1/pessoas/{id}/eventos"), Some(&t))
        .await;
    let tipos: Vec<&str> = eventos.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["tipo"].as_str())
        .collect();
    assert!(
        tipos.contains(&"anexo.adicionado") && tipos.contains(&"anexo.removido"),
        "{tipos:?}"
    );
    assert!(
        !eventos.corpo.to_string().contains("Contrato"),
        "o evento nao leva o nome"
    );
}

#[tokio::test]
async fn anexo_acima_de_10_mb_e_422_e_corpo_acima_do_teto_da_rota_e_413() {
    let api = Api::nova().await;
    let t = api.logado("gestora", Perfil::Gestor).await;
    let id = ficha_nova(&api, &t, "Helena").await;
    let uri = format!("/api/v1/pessoas/{id}/anexos");
    let acima = pdf_de(10 * 1024 * 1024 + 1, 1);
    let r = api
        .enviar(
            "POST",
            &uri,
            Some(&t),
            json!({"nome": "a.pdf", "conteudo": em_base64(&acima)}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["codigo"], "anexo.grande");
    let enorme = "A".repeat(16 * 1024 * 1024);
    let r = api
        .enviar(
            "POST",
            &uri,
            Some(&t),
            json!({"nome": "b.pdf", "conteudo": enorme}),
        )
        .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.corpo_grande");
    assert!(r.corpo["erro"]["id"].is_string());
    let html = api
        .enviar(
            "POST",
            &uri,
            Some(&t),
            json!({"nome": "foto.png", "conteudo": em_base64(b"<html><script></script>")}),
        )
        .await;
    assert_eq!(html.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(html.corpo["erro"]["campos"][0]["codigo"], "anexo.tipo");
    // nas outras rotas o teto comum continua
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/pessoas/{id}/notas"),
            Some(&t),
            json!({"texto": "x".repeat(3 * 1024 * 1024)}),
        )
        .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn consulta_ve_que_ha_anexo_sem_o_nome_e_nao_baixa_nem_anexa_nem_remove() {
    let api = Api::nova().await;
    let t = api.logado("gestora", Perfil::Gestor).await;
    let c = api.logado("consulta", Perfil::Consulta).await;
    let id = ficha_nova(&api, &t, "Helena").await;
    let uri = format!("/api/v1/pessoas/{id}/anexos");
    let r = api
        .enviar(
            "POST",
            &uri,
            Some(&t),
            json!({"nome": "RG Helena.pdf", "conteudo": em_base64(&pdf_de(10, 1))}),
        )
        .await;
    let anexo_id = r.corpo["id"].as_i64().unwrap();
    let lista = api.get(&uri, Some(&c)).await;
    assert_eq!(lista.status, StatusCode::OK);
    assert_eq!(lista.corpo["mascarado"], true);
    assert_eq!(lista.corpo["itens"][0]["nome"], "");
    assert!(!lista.corpo.to_string().contains("Helena"));
    let (st, _, _) = api.baixar(&format!("/api/v1/anexos/{anexo_id}"), &c).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let r = api
        .enviar(
            "POST",
            &uri,
            Some(&c),
            json!({"nome": "x.pdf", "conteudo": em_base64(&pdf_de(10, 2))}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api
        .enviar(
            "DELETE",
            &format!("/api/v1/anexos/{anexo_id}"),
            Some(&c),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    // e sem sessao, nada
    assert_eq!(api.get(&uri, None).await.status, StatusCode::UNAUTHORIZED);
    let vistos: i64 = sqlx::query_scalar("SELECT count(*) FROM visto_ficha")
        .fetch_one(api.banco.pool())
        .await
        .unwrap();
    assert_eq!(vistos, 0, "a lista mascarada nao e' ver dado pessoal");
}

// ------------------------------------------------------------------ campos customizados

#[tokio::test]
async fn campo_customizado_so_o_administrador_configura_e_o_valor_vai_com_a_ficha() {
    let api = Api::nova().await;
    let adm = api.logado("ada", Perfil::Administrador).await;
    let g = api.logado("gil", Perfil::Gestor).await;
    let c = api.logado("cora", Perfil::Consulta).await;
    let novo = json!({"rotulo": "Renda", "tipo": "moeda", "sensivel": true});
    assert_eq!(
        api.enviar("POST", "/api/v1/campos", Some(&g), novo.clone())
            .await
            .status,
        StatusCode::FORBIDDEN,
        "gestor nao configura campo"
    );
    let r = api.enviar("POST", "/api/v1/campos", Some(&adm), novo).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let renda = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            "/api/v1/campos",
            Some(&adm),
            json!({"rotulo": "Plano", "tipo": "opcao", "opcoes": ["Ouro", "Prata"]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    // a lista: qualquer perfil le (o formulario precisa dela)
    let l = api.get("/api/v1/campos?alvo=pessoa", Some(&c)).await;
    assert_eq!(l.status, StatusCode::OK);
    assert_eq!(l.corpo["itens"][0]["chave"], "renda");
    assert_eq!(l.corpo["itens"][1]["opcoes"][1]["chave"], "prata");
    assert_eq!(l.corpo["max_ativos"], 30);
    // o valor com a ficha, e o erro no caminho do campo
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&g),
            json!({"nome": "Helena", "campos": {"renda": "dez", "plano": "prata"}}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["campo"], "campos.renda",
        "{:?}",
        r.corpo
    );
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&g),
            json!({"nome": "Helena", "campos": {"renda": "5.000", "plano": "prata"}}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let p = r.corpo["id"].as_i64().unwrap();
    let f = api.get(&format!("/api/v1/pessoas/{p}"), Some(&g)).await;
    assert_eq!(f.corpo["campos"][0]["valor"], "5.000,00");
    assert_eq!(f.corpo["campos"][1]["valor"], "prata");
    // a consulta nao ve o sensivel
    let f = api.get(&format!("/api/v1/pessoas/{p}"), Some(&c)).await;
    assert_eq!(f.corpo["campos"][0]["valor"], "");
    assert_eq!(f.corpo["campos"][0]["oculto"], true);
    assert_eq!(f.corpo["campos"][1]["valor"], "prata");
    // apagar com valor: 409 com o motivo; a ordem errada tambem
    let rev = l.corpo["itens"][0]["rev"].as_i64().unwrap();
    let r = api
        .enviar(
            "DELETE",
            &format!("/api/v1/campos/{renda}?rev={rev}"),
            Some(&adm),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "campo.com_valor");
    let r = api
        .enviar(
            "PUT",
            "/api/v1/campos/ordem",
            Some(&adm),
            json!({"alvo": "pessoa", "antes": [renda], "campos": [renda]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.corpo["erro"]["codigo"], "campo.ordem_invalida");
    // desativar pela alteracao
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/campos/{renda}"),
            Some(&adm),
            json!({"rotulo": "Renda", "tipo": "moeda", "ajuda": "", "obrigatorio": false, "sensivel": true, "ativo": false,
                   "opcoes": [], "rev": rev}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    let f = api.get(&format!("/api/v1/pessoas/{p}"), Some(&g)).await;
    assert_eq!(f.corpo["campos"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn campo_customizado_filtra_e_vira_coluna_na_lista_e_vai_e_volta_pela_planilha() {
    let api = Api::nova().await;
    let adm = api.logado("ada", Perfil::Administrador).await;
    let g = api.logado("gil", Perfil::Gestor).await;
    let c = api.logado("cora", Perfil::Consulta).await;
    for novo in [
        json!({"rotulo": "Plano", "tipo": "opcao", "opcoes": ["Ouro", "Prata"], "sensivel": true}),
        json!({"rotulo": "Renda", "tipo": "moeda"}),
    ] {
        let r = api.enviar("POST", "/api/v1/campos", Some(&adm), novo).await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    }
    // a planilha mapeia a coluna para o campo e o valor entra pelo tipo
    let csv = "Nome;Plano;Renda\nAna;Ouro;2.800\nBia;prata;10.000,00\nCaio;;\n";
    let pedido = json!({"arquivo": "c.csv", "conteudo": em_base64(csv.as_bytes())});
    let r = api
        .enviar(
            "POST",
            "/api/v1/importacoes/simular",
            Some(&g),
            pedido.clone(),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["campos"], json!([null, "plano", "renda"]));
    assert_eq!(r.corpo["mapa"], json!(["nome", null, null]));
    let r = api
        .enviar("POST", "/api/v1/importacoes", Some(&g), pedido)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    assert_eq!(r.corpo["lote"]["criadas"], 3);
    // coluna para dois campos: 422 no caminho
    let r = api
        .enviar(
            "POST",
            "/api/v1/importacoes/simular",
            Some(&g),
            json!({"arquivo": "c.csv", "conteudo": em_base64(csv.as_bytes()),
                   "mapa": ["nome", "observacao", null], "campos": [null, "plano", "renda"]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "campos");
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "importacao.coluna_em_dois"
    );

    // filtro e coluna pela URL
    let nomes = |corpo: &Value| -> Vec<String> {
        let mut v: Vec<String> = corpo["itens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["nome"].as_str().unwrap().to_string())
            .collect();
        v.sort();
        v
    };
    let r = api
        .get(
            "/api/v1/pessoas?campo=renda&campo_de=3.000&colunas=renda,plano",
            Some(&g),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(nomes(&r.corpo), ["Bia"]);
    assert_eq!(r.corpo["itens"][0]["campos"][0]["valor"], "10.000,00");
    assert_eq!(r.corpo["itens"][0]["campos"][1]["valor"], "prata");
    let r = api
        .get("/api/v1/pessoas?campo=plano&campo_vazio=true", Some(&g))
        .await;
    assert_eq!(nomes(&r.corpo), ["Caio"]);
    // a consulta: o sensivel sai oculto na coluna e nao filtra pelo valor
    let r = api
        .get(
            "/api/v1/pessoas?campo=renda&campo_de=3.000&colunas=plano",
            Some(&c),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["itens"][0]["campos"][0]["valor"], "");
    assert_eq!(r.corpo["itens"][0]["campos"][0]["oculto"], true);
    let r = api
        .get("/api/v1/pessoas?campo=plano&campo_valor=ouro", Some(&c))
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.corpo["erro"]["campos"][0]["campo"], "campo_valor");
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "campo.filtro_oculto"
    );
    let r = api
        .get("/api/v1/pessoas?colunas=plano,renda,x,y", Some(&g))
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["codigo"],
        "campo.colunas_demais"
    );

    // a exportacao leva os campos depois das colunas fixas
    let req = Request::get("/api/v1/pessoas/exportar")
        .header(header::AUTHORIZATION, format!("Bearer {g}"))
        .body(Body::empty())
        .unwrap();
    let (st, _, csv) = api.pedir_texto(req).await;
    assert_eq!(st, StatusCode::OK);
    let mut linhas = csv.lines();
    assert!(linhas.next().unwrap().ends_with(";Criado em;Plano;Renda"));
    assert!(csv
        .lines()
        .any(|l| l.starts_with("Ana;") && l.ends_with(";ouro;2.800,00")));
}

// ------------------------------------------------------------------ mensagem pelo WhatsApp

async fn finalidade_da_instalacao(api: &Api, t: &str, sistema: &str) -> i64 {
    let r = api.get("/api/v1/finalidades", Some(t)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    r.corpo
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["sistema"] == sistema)
        .unwrap()["id"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
async fn modelo_de_mensagem_so_gestor_e_administrador_mudam_e_quem_envia_ve_os_ativos() {
    let api = Api::nova().await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let vendedor = api.logado("vendedor", Perfil::Vendedor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let at = finalidade_da_instalacao(&api, &gestor, "atendimento").await;
    let novo = json!({"nome": "Retorno", "finalidade_id": at, "corpo": "Oi {{primeiro_nome}}"});
    for t in [&vendedor, &leitor] {
        let r = api
            .enviar("POST", "/api/v1/modelos", Some(t), novo.clone())
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{:?}", r.corpo);
    }
    let r = api
        .enviar(
            "POST",
            "/api/v1/modelos",
            Some(&gestor),
            json!({"nome": "Ruim", "finalidade_id": at, "corpo": "Oi {{cliente}}"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    assert!(r.corpo.to_string().contains("corpo"), "{:?}", r.corpo);
    let r = api
        .enviar("POST", "/api/v1/modelos", Some(&gestor), novo)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/modelos/{id}"),
            Some(&gestor),
            json!({"nome": "Retorno", "finalidade_id": at, "corpo": "Oi", "ativo": false, "rev": 1}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    let r = api.get("/api/v1/modelos", Some(&gestor)).await;
    assert_eq!(
        r.corpo["itens"].as_array().unwrap().len(),
        1,
        "{:?}",
        r.corpo
    );
    assert_eq!(r.corpo["variaveis"].as_array().unwrap().len(), 4);
    for t in [&vendedor, &leitor] {
        let r = api.get("/api/v1/modelos", Some(t)).await;
        assert_eq!(r.status, StatusCode::OK);
        assert!(
            r.corpo["itens"].as_array().unwrap().is_empty(),
            "{:?}",
            r.corpo
        );
    }
}

#[tokio::test]
async fn whatsapp_pela_api_previa_abre_com_o_link_e_marca_enviada() {
    let api = Api::nova().await;
    let gestor = api.logado("gestora", Perfil::Gestor).await;
    let vendedor = api.logado("Carla", Perfil::Vendedor).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let at = finalidade_da_instalacao(&api, &gestor, "atendimento").await;
    let mk = finalidade_da_instalacao(&api, &gestor, "marketing").await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&vendedor),
            json!({"nome": "Ana Souza", "ignorar_parecidas": true,
                   "contatos": [{"tipo": "whatsapp", "valor": "(34) 97777-0000"}]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let p = r.corpo["id"].as_i64().unwrap();
    let criar =
        |nome: &str, f: i64, corpo: &str| json!({"nome": nome, "finalidade_id": f, "corpo": corpo});
    let r = api
        .enviar(
            "POST",
            "/api/v1/modelos",
            Some(&gestor),
            criar("Oi", at, "Oi {{primeiro_nome}}, aqui e' {{atendente}}"),
        )
        .await;
    let oi = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            "/api/v1/modelos",
            Some(&gestor),
            criar("Oferta", mk, "Promocao"),
        )
        .await;
    let oferta = r.corpo["id"].as_i64().unwrap();

    // a consulta nao ve a previa nem abre conversa (leva o numero e o nome)
    let r = api
        .get(&format!("/api/v1/pessoas/{p}/whatsapp"), Some(&leitor))
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api
        .get(
            &format!("/api/v1/pessoas/{p}/whatsapp?modelo={oi}"),
            Some(&vendedor),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["texto"], "Oi Ana, aqui e' Carla");
    let c = r.corpo["numeros"][0]["contato_id"].as_i64().unwrap();
    let bloqueio = r.corpo["modelos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == oferta)
        .unwrap()["bloqueio"]
        .clone();
    assert_eq!(bloqueio, "mensagem.sem_consentimento");

    let abrir =
        |modelo: i64| json!({"contato_id": c, "modelo_id": modelo, "texto": "Oi Ana & cia"});
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/pessoas/{p}/whatsapp"),
            Some(&leitor),
            abrir(oi),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/pessoas/{p}/whatsapp"),
            Some(&vendedor),
            abrir(oferta),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{:?}", r.corpo);
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/pessoas/{p}/whatsapp"),
            Some(&vendedor),
            abrir(oi),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    assert_eq!(
        r.corpo["url"],
        "https://wa.me/5534977770000?text=Oi%20Ana%20%26%20cia"
    );
    let ev = r.corpo["evento_id"].as_i64().unwrap();
    let uri = format!("/api/v1/pessoas/{p}/whatsapp/{ev}/enviada");
    let r = api.enviar("POST", &uri, Some(&leitor), json!({})).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api.enviar("POST", &uri, Some(&vendedor), json!({})).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let r = api.enviar("POST", &uri, Some(&vendedor), json!({})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{:?}", r.corpo);

    // a linha do tempo mostra a conversa sem o texto nem o numero, inclusive para a consulta
    let r = api
        .get(&format!("/api/v1/pessoas/{p}/eventos"), Some(&leitor))
        .await;
    let tudo = r.corpo.to_string();
    assert!(
        tudo.contains("mensagem.aberta") && tudo.contains("mensagem.enviada"),
        "{tudo}"
    );
    assert!(!tudo.contains("cia") && !tudo.contains("97777"), "{tudo}");
}

#[tokio::test]
async fn campo_customizado_do_negocio_grava_com_o_negocio_e_a_consulta_nao_ve_o_texto() {
    let api = Api::nova().await;
    let adm = api.logado("ada", Perfil::Administrador).await;
    let g = api.logado("gil", Perfil::Gestor).await;
    let c = api.logado("cora", Perfil::Consulta).await;
    for novo in [
        json!({"alvo": "negocio", "rotulo": "Concorrente", "tipo": "texto"}),
        json!({"alvo": "negocio", "rotulo": "Potencia", "tipo": "numero", "obrigatorio": true}),
    ] {
        let r = api.enviar("POST", "/api/v1/campos", Some(&adm), novo).await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    }
    let l = api.get("/api/v1/campos?alvo=negocio", Some(&c)).await;
    assert_eq!(l.corpo["itens"][0]["alvo"], "negocio");
    assert_eq!(
        api.get("/api/v1/campos?alvo=pessoa", Some(&c)).await.corpo["itens"],
        json!([]),
        "o campo do negocio nao vai para a ficha"
    );
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&g),
            json!({"nome": "Helena"}),
        )
        .await;
    let p = r.corpo["id"].as_i64().unwrap();
    // sem o obrigatorio: 422 no caminho do campo
    let r = api
        .enviar(
            "POST",
            "/api/v1/negocios",
            Some(&g),
            json!({"pessoa_id": p, "titulo": "Kit"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        r.corpo["erro"]["campos"][0]["campo"], "campos.potencia",
        "{:?}",
        r.corpo
    );
    let r = api
        .enviar(
            "POST",
            "/api/v1/negocios",
            Some(&g),
            json!({"pessoa_id": p, "titulo": "Kit", "campos": {"potencia": "5,5", "concorrente": "Sol Forte"}}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let n = r.corpo["id"].as_i64().unwrap();
    let v = api.get(&format!("/api/v1/negocios/{n}"), Some(&g)).await;
    assert_eq!(v.corpo["campos"][0]["valor"], "Sol Forte");
    assert_eq!(v.corpo["campos"][1]["valor"], "5,5");
    // a consulta: o texto oculto no negocio e na lista da ficha
    for caminho in [
        format!("/api/v1/negocios/{n}"),
        format!("/api/v1/pessoas/{p}/negocios"),
    ] {
        let v = api.get(&caminho, Some(&c)).await;
        assert_eq!(v.status, StatusCode::OK);
        let tudo = v.corpo.to_string();
        assert!(!tudo.contains("Sol Forte"), "{caminho}: {tudo}");
        assert!(tudo.contains("\"oculto\":true"), "{caminho}: {tudo}");
        assert!(tudo.contains("5,5"), "{caminho}: o numero aparece: {tudo}");
    }
    // alterar: so' o campo, e o evento so' com a chave
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/negocios/{n}"),
            Some(&g),
            json!({"titulo": "Kit", "valor_centavos": 0, "previsao": "", "responsavel_id": null, "rev": 1,
                   "campos": {"concorrente": ""}}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["rev"], 2);
    let e = api
        .get(&format!("/api/v1/negocios/{n}/eventos"), Some(&g))
        .await;
    assert_eq!(
        e.corpo["itens"][0]["dados"]["campos"],
        json!(["campo:concorrente"])
    );
}

// ------------------------------------------------------------------ segmentos

#[tokio::test]
async fn segmento_pela_api_cria_conta_roda_na_lista_e_arquiva() {
    let api = Api::nova().await;
    let vendedor = api.logado("vendedora", Perfil::Vendedor).await;
    let outro = api.logado("outro", Perfil::Vendedor).await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    for nome in ["Ana Cliente", "Bia Interessada"] {
        let estagio = if nome.contains("Cliente") {
            "cliente"
        } else {
            "interessado"
        };
        let r = api
            .enviar(
                "POST",
                "/api/v1/pessoas",
                Some(&vendedor),
                json!({"nome": nome, "estagio": estagio, "ignorar_parecidas": true}),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    }
    let clientes = json!({"modo": "todos", "condicoes": [{"tipo": "estagio", "valor": "cliente"}]});
    // a contagem da pergunta em edicao, sem salvar; a pergunta vazia recusa (pegaria todo mundo)
    let r = api
        .enviar(
            "POST",
            "/api/v1/segmentos/contagem",
            Some(&vendedor),
            clientes.clone(),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["pessoas"], 1);
    let r = api
        .enviar(
            "POST",
            "/api/v1/segmentos/contagem",
            Some(&vendedor),
            json!({"modo": "todos", "condicoes": []}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    assert!(
        r.corpo.to_string().contains("segmento.sem_condicao"),
        "{:?}",
        r.corpo
    );
    let r = api
        .enviar(
            "POST",
            "/api/v1/segmentos",
            Some(&vendedor),
            json!({"nome": "Clientes", "compartilhado": true, "definicao": clientes}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    // o outro ve o compartilhado com a contagem e roda na lista, junto com o resto do filtro
    let r = api.get("/api/v1/segmentos", Some(&outro)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["max_por_usuario"], 50);
    let s = r.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .cloned()
        .unwrap();
    assert_eq!(
        (s["pessoas"].as_i64(), s["meu"].as_bool()),
        (Some(1), Some(false))
    );
    assert_eq!(s["autor"], "vendedora");
    let r = api
        .get(&format!("/api/v1/pessoas?segmento_id={id}"), Some(&outro))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let nomes: Vec<&str> = r.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["nome"].as_str().unwrap())
        .collect();
    assert_eq!(nomes, ["Ana Cliente"]);
    let r = api
        .get(
            &format!("/api/v1/pessoas?segmento_id={id}&texto=bia"),
            Some(&outro),
        )
        .await;
    assert!(
        r.corpo["itens"].as_array().unwrap().is_empty(),
        "{:?}",
        r.corpo
    );
    // so' quem criou altera; o administrador arquiva o compartilhado do outro
    let altera =
        json!({"nome": "Clientes", "compartilhado": false, "definicao": clientes, "rev": 1});
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/segmentos/{id}"),
            Some(&outro),
            altera.clone(),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{:?}", r.corpo);
    let r = api
        .enviar(
            "DELETE",
            &format!("/api/v1/segmentos/{id}?rev=1"),
            Some(&outro),
            Value::Null,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{:?}", r.corpo);
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/segmentos/{id}"),
            Some(&vendedor),
            altera.clone(),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/segmentos/{id}"),
            Some(&vendedor),
            altera,
        )
        .await;
    assert_eq!(
        r.status,
        StatusCode::CONFLICT,
        "versao velha: {:?}",
        r.corpo
    );
    // agora pessoal: o outro nem o encontra
    let r = api
        .get(&format!("/api/v1/pessoas?segmento_id={id}"), Some(&outro))
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{:?}", r.corpo);
    // quem criou roda o pessoal
    let r = api
        .get(
            &format!("/api/v1/pessoas?segmento_id={id}"),
            Some(&vendedor),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["itens"].as_array().unwrap().len(), 1);
    let r = api
        .enviar(
            "DELETE",
            &format!("/api/v1/segmentos/{id}?rev=2"),
            Some(&admin),
            Value::Null,
        )
        .await;
    assert_eq!(
        r.status,
        StatusCode::NOT_FOUND,
        "pessoal do outro: {:?}",
        r.corpo
    );
    let r = api
        .enviar(
            "DELETE",
            &format!("/api/v1/segmentos/{id}?rev=2"),
            Some(&vendedor),
            Value::Null,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    // o pronto nao se altera nem com o administrador
    let r = api.get("/api/v1/segmentos", Some(&admin)).await;
    let pronto = r.corpo["itens"][0].clone();
    assert_eq!(pronto["pronto"], true);
    let r = api
        .enviar(
            "DELETE",
            &format!("/api/v1/segmentos/{}?rev=1", pronto["id"]),
            Some(&admin),
            Value::Null,
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{:?}", r.corpo);
    assert!(
        r.corpo.to_string().contains("segmento.pronto"),
        "{:?}",
        r.corpo
    );
}

#[tokio::test]
async fn segmento_roda_com_a_mascara_de_quem_pede() {
    let api = Api::nova().await;
    let admin = api.logado("admin", Perfil::Administrador).await;
    let leitor = api.logado("leitor", Perfil::Consulta).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/campos",
            Some(&admin),
            json!({"alvo": "pessoa", "rotulo": "Plano", "tipo": "opcao", "opcoes": ["Ouro"], "sensivel": true}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&admin),
            json!({"nome": "Ana", "campos": {"plano": "ouro"}, "ignorar_parecidas": true}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let ouro = json!({"modo": "todos", "condicoes": [{"tipo": "campo", "chave": "plano", "valor": "ouro"}]});
    let r = api
        .enviar(
            "POST",
            "/api/v1/segmentos",
            Some(&admin),
            json!({"nome": "Ouro", "compartilhado": true, "definicao": ouro}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    let r = api.get("/api/v1/segmentos", Some(&leitor)).await;
    let s = r.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .cloned()
        .unwrap();
    assert_eq!(s["problema"], "segmento.oculto");
    assert!(
        s["pessoas"].is_null(),
        "a contagem diria o valor escondido: {s:?}"
    );
    let r = api
        .get(&format!("/api/v1/pessoas?segmento_id={id}"), Some(&leitor))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{:?}", r.corpo);
    assert!(
        r.corpo.to_string().contains("segmento.oculto"),
        "{:?}",
        r.corpo
    );
    let r = api
        .get(&format!("/api/v1/pessoas?segmento_id={id}"), Some(&admin))
        .await;
    assert_eq!(
        r.corpo["itens"].as_array().unwrap().len(),
        1,
        "{:?}",
        r.corpo
    );
    // o leitor salva os seus (e' so' uma pergunta) e nao arquiva o dos outros
    let r = api
        .enviar(
            "POST",
            "/api/v1/segmentos",
            Some(&leitor),
            json!({"nome": "Novos", "definicao": {"modo": "todos", "condicoes": [{"tipo": "criada", "dias": 7}]}}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let r = api
        .enviar(
            "DELETE",
            &format!("/api/v1/segmentos/{id}?rev=1"),
            Some(&leitor),
            Value::Null,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{:?}", r.corpo);
}

// ------------------------------------------------------------------ acao em lote

#[tokio::test]
async fn lote_pela_api_conta_confere_e_aplica_com_a_permissao_da_acao() {
    let api = Api::nova().await;
    let vendedor = api.logado("vendedora", Perfil::Vendedor).await;
    let gestor = api.logado("gestor", Perfil::Gestor).await;
    let consulta = api.logado("consulta", Perfil::Consulta).await;
    for (nome, estagio) in [
        ("Ana Cliente", "cliente"),
        ("Bia Cliente", "cliente"),
        ("Caio", "interessado"),
    ] {
        let r = api
            .enviar(
                "POST",
                "/api/v1/pessoas",
                Some(&vendedor),
                json!({"nome": nome, "estagio": estagio, "ignorar_parecidas": true}),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    }
    let vip = json!({"acao": "etiqueta_por", "etiqueta": "VIP"});
    let busca = json!({"estagio": "cliente"});
    // a previa conta a selecao (o filtro da lista), com o teto
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas/lote/previa",
            Some(&vendedor),
            json!({"busca": busca, "acao": vip}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo, json!({"total": 2, "teto": 500}));
    // quem so' le nao conta nem aplica
    for caminho in ["/api/v1/pessoas/lote/previa", "/api/v1/pessoas/lote"] {
        let r = api
            .enviar(
                "POST",
                caminho,
                Some(&consulta),
                json!({"busca": busca, "acao": vip, "total": 2}),
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{caminho}: {:?}", r.corpo);
    }
    // a contagem velha nao aplica
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas/lote",
            Some(&vendedor),
            json!({"busca": busca, "acao": vip, "total": 3}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{:?}", r.corpo);
    assert!(r.corpo.to_string().contains("lote.mudou"), "{:?}", r.corpo);
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas/lote",
            Some(&vendedor),
            json!({"busca": busca, "acao": vip, "total": 2}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(
        (
            r.corpo["total"].as_i64(),
            r.corpo["alterados"].as_i64(),
            r.corpo["sem_mudanca"].as_i64()
        ),
        (Some(2), Some(2), Some(0))
    );
    let l = api.get("/api/v1/pessoas?tag=vip", Some(&vendedor)).await;
    assert_eq!(
        l.corpo["itens"].as_array().unwrap().len(),
        2,
        "{:?}",
        l.corpo
    );
    // nada na selecao
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas/lote",
            Some(&vendedor),
            json!({"busca": {"estagio": "inativo"}, "acao": vip, "total": 0}),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    assert!(r.corpo.to_string().contains("lote.vazio"), "{:?}", r.corpo);
    // tarefa para outro: o vendedor nao pode, o gestor pode
    let dia = (crm360_core::tempo::agora() + std::time::Duration::from_secs(3 * 86_400))
        .date()
        .to_string();
    let tarefa = |resp: i64| json!({"acao": "tarefa", "titulo": "Ligar", "tipo_tarefa": "ligacao", "dia": &dia, "responsavel_id": resp});
    let eu = api.get("/api/v1/eu", Some(&gestor)).await.corpo["id"]
        .as_i64()
        .unwrap();
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas/lote",
            Some(&vendedor),
            json!({"busca": busca, "acao": tarefa(eu), "total": 2}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{:?}", r.corpo);
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas/lote",
            Some(&vendedor),
            json!({"busca": busca, "acao": {"acao": "tarefa", "titulo": "Ligar", "dia": &dia}, "total": 2}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["alterados"], 2);
    // a trilha tem o lote, sem a lista
    let t = api.get("/api/v1/trilha", Some(&gestor)).await;
    let txt = t.corpo.to_string();
    assert!(txt.contains("lote.aplicado"), "{txt}");
}

#[tokio::test]
async fn painel_pela_api_conta_o_dia_e_so_quem_gerencia_ve_a_equipe() {
    let api = Api::nova().await;
    let vendedor = api.logado("vendedora", Perfil::Vendedor).await;
    let gestor = api.logado("gestor", Perfil::Gestor).await;
    let consulta = api.logado("consulta", Perfil::Consulta).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&vendedor),
            json!({"nome": "Helena Prado", "origem": "site", "ignorar_parecidas": true}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let p = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            "/api/v1/negocios",
            Some(&vendedor),
            json!({"pessoa_id": p, "titulo": "Kit", "valor_centavos": 280000}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let id = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            &format!("/api/v1/negocios/{id}/ganhar"),
            Some(&vendedor),
            json!({"rev": 1}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    // quem gerencia: o dia de hoje com o ganho, a origem e a equipe
    let g = api.get("/api/v1/painel?periodo=hoje", Some(&gestor)).await;
    assert_eq!(g.status, StatusCode::OK, "{:?}", g.corpo);
    assert_eq!(g.corpo["fechados"]["ganhos"]["atual"], 1);
    assert_eq!(g.corpo["fechados"]["ganhos_valor"]["atual"], 280000);
    assert_eq!(g.corpo["fechados"]["ganhos"]["variacao"], Value::Null);
    assert_eq!(g.corpo["fechados"]["conversao"], 1000);
    assert_eq!(g.corpo["novas"]["total"]["atual"], 1);
    assert_eq!(g.corpo["origens"][0]["origem"], "site");
    assert_eq!(g.corpo["janela"]["de"], g.corpo["janela"]["ate"]);
    assert_eq!(g.corpo["equipe_visivel"], true);
    assert!(!g.corpo["equipe"].as_array().unwrap().is_empty());
    // o historico do funil: hoje e' o funil de agora (vazio: o negocio foi ganho)
    assert_eq!(
        g.corpo["historico"],
        json!([{"dia": g.corpo["janela"]["de"], "foto": {"abertos": 0, "valor_centavos": 0, "parados": 0}}])
    );
    // quem vende e quem consulta veem os mesmos numeros, sem a equipe
    for quem in [&vendedor, &consulta] {
        let v = api.get("/api/v1/painel?periodo=hoje", Some(quem)).await;
        assert_eq!(v.status, StatusCode::OK, "{:?}", v.corpo);
        assert_eq!(v.corpo["equipe_visivel"], false);
        assert_eq!(v.corpo["equipe"], json!([]));
        assert_eq!(v.corpo["fechados"], g.corpo["fechados"]);
    }
    // sem periodo: os ultimos 30 dias
    let d = api.get("/api/v1/painel", Some(&vendedor)).await;
    assert_eq!(d.status, StatusCode::OK, "{:?}", d.corpo);
    assert_eq!(d.corpo["novas"]["serie"].as_array().unwrap().len(), 30);
    // os dias que passaram sem o programa no ar: sem foto (`null`), nao zero
    let h = d.corpo["historico"].as_array().unwrap();
    assert_eq!(h.len(), 30);
    assert!(h[..29].iter().all(|x| x["foto"].is_null()), "{h:?}");
    assert!(h[29]["foto"].is_object());
    // periodo errado aponta o campo; periodo que nao existe e' pedido invalido; funil que nao existe, 404
    let r = api
        .get(
            "/api/v1/painel?periodo=personalizado&de=2026-11-10&ate=2026-11-01",
            Some(&vendedor),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    assert!(
        r.corpo.to_string().contains("painel.periodo_invertido"),
        "{:?}",
        r.corpo
    );
    let r = api.get("/api/v1/painel?periodo=ano", Some(&vendedor)).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    assert!(
        r.corpo.to_string().contains("geral.requisicao_invalida"),
        "{:?}",
        r.corpo
    );
    let r = api
        .get("/api/v1/painel?funil_id=999", Some(&vendedor))
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{:?}", r.corpo);
    // sem sessao, nada
    let r = api.get("/api/v1/painel", None).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{:?}", r.corpo);
}

#[tokio::test]
async fn cartao_do_painel_abre_a_lista_com_o_mesmo_numero_pela_api() {
    let api = Api::nova().await;
    let vendedor = api.logado("vendedora", Perfil::Vendedor).await;
    let consulta = api.logado("consulta", Perfil::Consulta).await;
    let mut pessoas = Vec::new();
    for (nome, origem) in [
        ("Helena Prado", "site"),
        ("Iris Lago", ""),
        ("Joao Reis", "site"),
    ] {
        let r = api
            .enviar(
                "POST",
                "/api/v1/pessoas",
                Some(&vendedor),
                json!({"nome": nome, "origem": origem, "ignorar_parecidas": true}),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
        pessoas.push(r.corpo["id"].as_i64().unwrap());
    }
    for (p, valor) in [(pessoas[0], 1000), (pessoas[1], 2000), (pessoas[1], 4000)] {
        let r = api
            .enviar(
                "POST",
                "/api/v1/negocios",
                Some(&vendedor),
                json!({"pessoa_id": p, "titulo": "Kit", "valor_centavos": valor}),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
        if valor == 4000 {
            let id = r.corpo["id"].as_i64().unwrap();
            let r = api
                .enviar(
                    "POST",
                    &format!("/api/v1/negocios/{id}/ganhar"),
                    Some(&vendedor),
                    json!({"rev": 1}),
                )
                .await;
            assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
        }
    }
    let p = api
        .get("/api/v1/painel?periodo=hoje", Some(&consulta))
        .await;
    assert_eq!(p.status, StatusCode::OK, "{:?}", p.corpo);
    let dia = p.corpo["janela"]["de"].as_str().unwrap().to_string();
    // ganhos de hoje: a lista de negocios da' o numero e o valor do cartao
    let g = api
        .get(
            &format!("/api/v1/negocios?estado=ganho&fechado_de={dia}&fechado_ate={dia}"),
            Some(&consulta),
        )
        .await;
    assert_eq!(g.status, StatusCode::OK, "{:?}", g.corpo);
    assert_eq!(
        g.corpo["quantidade"],
        p.corpo["fechados"]["ganhos"]["atual"]
    );
    assert_eq!(
        g.corpo["total_centavos"],
        p.corpo["fechados"]["ganhos_valor"]["atual"]
    );
    assert_eq!(g.corpo["itens"][0]["pessoa_nome"], "Iris Lago");
    // coorte de hoje, limite 1: os numeros sao de tudo, a pagina tem 1 e o cursor
    let c = api
        .get(
            &format!("/api/v1/negocios?criado_de={dia}&criado_ate={dia}&limite=1"),
            Some(&consulta),
        )
        .await;
    assert_eq!(c.status, StatusCode::OK, "{:?}", c.corpo);
    assert_eq!(c.corpo["quantidade"], p.corpo["coorte"]["criados"]);
    assert_eq!(c.corpo["quantidade"], 3);
    assert_eq!(c.corpo["total_centavos"], 7000);
    assert_eq!(c.corpo["itens"].as_array().unwrap().len(), 1);
    assert!(c.corpo["proxima"].is_i64());
    // pessoas novas, por origem e sem origem (`origem=` vazio), e a faixa "nunca"
    let novas = api
        .get(
            &format!("/api/v1/pessoas/contagem?criada_de={dia}&criada_ate={dia}"),
            Some(&consulta),
        )
        .await;
    assert_eq!(novas.status, StatusCode::OK, "{:?}", novas.corpo);
    assert_eq!(novas.corpo["pessoas"], p.corpo["novas"]["total"]["atual"]);
    for o in p.corpo["origens"].as_array().unwrap() {
        let origem = o["origem"].as_str().unwrap();
        let r = api
            .get(
                &format!(
                    "/api/v1/pessoas/contagem?criada_de={dia}&criada_ate={dia}&origem={origem}"
                ),
                Some(&consulta),
            )
            .await;
        assert_eq!(r.corpo["pessoas"], o["novas"], "origem {origem:?}");
    }
    let nunca = api
        .get("/api/v1/pessoas/contagem?contato=nunca", Some(&consulta))
        .await;
    assert_eq!(nunca.corpo["pessoas"], p.corpo["contato"]["nunca"]);
    assert_eq!(nunca.corpo["pessoas"], 3);
    // a lista com os mesmos filtros pega as mesmas pessoas
    let l = api
        .get("/api/v1/pessoas?origem=site&contato=nunca", Some(&consulta))
        .await;
    assert_eq!(l.status, StatusCode::OK, "{:?}", l.corpo);
    assert_eq!(l.corpo["itens"].as_array().unwrap().len(), 2);
    // filtro errado aponta o campo
    let r = api
        .get(
            "/api/v1/negocios?responsavel_id=1&sem_responsavel=true",
            Some(&consulta),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    assert!(
        r.corpo.to_string().contains("negocio.responsavel_duplo"),
        "{:?}",
        r.corpo
    );
    let r = api
        .get("/api/v1/pessoas/contagem?criada_de=amanha", Some(&consulta))
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    assert!(
        r.corpo.to_string().contains("pessoa.data_invalida"),
        "{:?}",
        r.corpo
    );
    let r = api
        .get("/api/v1/pessoas?contato=sempre", Some(&consulta))
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    // sem sessao, nada
    for rota in ["/api/v1/negocios", "/api/v1/pessoas/contagem"] {
        assert_eq!(
            api.get(rota, None).await.status,
            StatusCode::UNAUTHORIZED,
            "{rota}"
        );
    }
}

#[tokio::test]
async fn busca_global_agrupa_respeita_o_perfil_e_nao_repete_o_documento() {
    let api = Api::nova().await;
    let vendedor = api.logado("vendedora", Perfil::Vendedor).await;
    let consulta = api.logado("consulta", Perfil::Consulta).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&vendedor),
            json!({"nome": "Helena Prado", "documento": "529.982.247-25", "ignorar_parecidas": true,
                   "contatos": [{"tipo": "telefone", "valor": "(34) 99999-0101", "rotulo": "", "principal": true}]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let p = r.corpo["id"].as_i64().unwrap();
    let r = api
        .enviar(
            "POST",
            "/api/v1/negocios",
            Some(&vendedor),
            json!({"pessoa_id": p, "titulo": "Kit de inauguração", "valor_centavos": 280000}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    // a data e' relativa a hoje: uma data fixa vira passado e a tarefa e' recusada (tarefa.dia_passado)
    let amanha = (crm360_core::tempo::data_local(crm360_core::tempo::agora(), api.banco.fuso())
        + time::Duration::days(1))
    .to_string();
    let r = api
        .enviar(
            "POST",
            "/api/v1/tarefas",
            Some(&vendedor),
            json!({"titulo": "Ligar para a Helena", "dia": amanha, "pessoa_id": p}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);

    // quem vende: os tres grupos; quem ve dado pessoal fica em "quem viu"
    let r = api.get("/api/v1/busca?q=helena", Some(&vendedor)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert!(r.corpo.get("termo").is_none(), "{:?}", r.corpo);
    assert_eq!(r.corpo["pessoas"]["itens"][0]["id"], p);
    assert_eq!(r.corpo["pessoas"]["itens"][0]["nome"], "Helena Prado");
    assert_eq!(
        r.corpo["negocios"]["itens"][0]["titulo"],
        "Kit de inauguração"
    );
    assert_eq!(
        r.corpo["tarefas"]["itens"][0]["titulo"],
        "Ligar para a Helena"
    );
    let linhas: i64 = sqlx::query_scalar("SELECT coalesce(sum(linhas), 0) FROM visto_lista")
        .fetch_one(api.banco.pool())
        .await
        .unwrap();
    assert_eq!(linhas, 1);

    // pelo CPF inteiro acha, e a resposta nao repete o documento nem o telefone
    let r = api
        .get("/api/v1/busca?q=52998224725", Some(&consulta))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    assert_eq!(r.corpo["pessoas"]["itens"][0]["id"], p);
    let texto = r.corpo.to_string();
    for valor in ["52998224725", "529.982", "99999"] {
        assert!(!texto.contains(valor), "{valor} em {texto}");
    }
    // quem consulta nao ve dado pessoal: nao entra em "quem viu"
    let linhas: i64 = sqlx::query_scalar("SELECT coalesce(sum(linhas), 0) FROM visto_lista")
        .fetch_one(api.banco.pool())
        .await
        .unwrap();
    assert_eq!(linhas, 1);
    // e le pessoas e negocios: os tres grupos vem (tarefas: quem le pessoas, como GET /tarefas)
    assert!(r.corpo["negocios"].is_object(), "{:?}", r.corpo);
    assert!(r.corpo["tarefas"].is_object(), "{:?}", r.corpo);

    // termo curto aponta o campo
    let r = api.get("/api/v1/busca?q=%20h%20", Some(&vendedor)).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    assert!(
        r.corpo.to_string().contains("busca.termo_curto"),
        "{:?}",
        r.corpo
    );
    // sem sessao, 401
    let r = api.get("/api/v1/busca?q=helena", None).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{:?}", r.corpo);
}

// ------------------------------------------------------------------ alteracao com o corpo inteiro

/// Os campos que o 422 apontou como obrigatorios.
fn obrigatorios(r: &Resp) -> Vec<&str> {
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
    r.corpo["erro"]["campos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            assert_eq!(c["codigo"], "geral.obrigatorio", "{:?}", r.corpo);
            c["campo"].as_str().unwrap()
        })
        .collect()
}

#[tokio::test]
async fn alterar_com_o_corpo_pela_metade_e_recusado_e_nada_muda() {
    let api = Api::nova().await;
    let adm = api.logado("ada", Perfil::Administrador).await;

    // a pessoa: sem as listas, os contatos sairiam da ficha
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&adm),
            json!({"nome": "Helena", "contatos": [{"tipo": "email", "valor": "helena@exemplo.com.br"}]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let p = format!("/api/v1/pessoas/{}", r.corpo["id"]);
    let antes = api.get(&p, Some(&adm)).await.corpo;
    let r = api
        .enviar(
            "PUT",
            &p,
            Some(&adm),
            json!({"nome": "Helena S.", "rev": 1}),
        )
        .await;
    let faltam = obrigatorios(&r);
    assert!(faltam.contains(&"contatos"), "{faltam:?}");
    assert!(faltam.contains(&"responsavel_id"), "{faltam:?}");
    // estes dois podem faltar: `campos` so' muda o que vem, e a confirmacao so' vai depois do aviso
    assert!(!faltam.contains(&"campos"), "{faltam:?}");
    assert!(!faltam.contains(&"ignorar_parecidas"), "{faltam:?}");
    assert_eq!(api.get(&p, Some(&adm)).await.corpo, antes);

    // o negocio: sem o valor, a venda iria a zero no painel
    let r = api
        .enviar(
            "POST",
            "/api/v1/negocios",
            Some(&adm),
            json!({"pessoa_id": antes["pessoa"]["id"], "titulo": "Kit", "valor_centavos": 150_000, "previsao": "2027-01-10"}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let n = format!("/api/v1/negocios/{}", r.corpo["id"]);
    let antes = api.get(&n, Some(&adm)).await.corpo;
    let r = api
        .enviar(
            "PUT",
            &n,
            Some(&adm),
            json!({"titulo": "Kit solar", "rev": 1}),
        )
        .await;
    assert_eq!(
        obrigatorios(&r),
        ["previsao", "responsavel_id", "valor_centavos"]
    );
    assert_eq!(api.get(&n, Some(&adm)).await.corpo, antes);
    // inteiro, com o vazio dito, grava
    let r = api
        .enviar(
            "PUT",
            &n,
            Some(&adm),
            json!({"titulo": "Kit solar", "valor_centavos": 150_000, "previsao": "", "responsavel_id": null, "rev": 1}),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);

    // o servidor de e-mail: so' o nome do servidor desligaria os avisos e trocaria porta e cifra
    let inteiro = json!({"ligado": true, "servidor": "smtp.exemplo.com.br", "porta": 587, "seguranca": "starttls",
        "usuario": "", "remetente": "avisos@exemplo.com.br", "nome_remetente": "Loja", "hora_resumo": 9,
        "endereco": "", "rev": 0});
    let r = api
        .enviar("PUT", "/api/v1/email/config", Some(&adm), inteiro)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.corpo);
    let antes = r.corpo;
    let r = api
        .enviar(
            "PUT",
            "/api/v1/email/config",
            Some(&adm),
            json!({"servidor": "smtp2.exemplo.com.br"}),
        )
        .await;
    let faltam = obrigatorios(&r);
    assert!(
        faltam.contains(&"ligado") && faltam.contains(&"porta"),
        "{faltam:?}"
    );
    assert!(
        !faltam.contains(&"senha"),
        "sem senha mantem a gravada: {faltam:?}"
    );
    assert_eq!(
        api.get("/api/v1/email/config", Some(&adm)).await.corpo,
        antes
    );

    // uma lista no lugar do objeto nao escapa da conferencia
    let r = api
        .enviar("PUT", "/api/v1/eu/avisos", Some(&adm), json!([true, false]))
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.corpo);
}

#[tokio::test]
async fn opcao_sem_dizer_se_esta_ativa_nao_se_arquiva() {
    let api = Api::nova().await;
    let adm = api.logado("ada", Perfil::Administrador).await;
    let r = api
        .enviar(
            "POST",
            "/api/v1/campos",
            Some(&adm),
            json!({"rotulo": "Plano", "tipo": "opcao", "opcoes": ["Ouro", "Prata"]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.corpo);
    let r = api
        .enviar(
            "PUT",
            &format!("/api/v1/campos/{}", r.corpo["id"]),
            Some(&adm),
            json!({"rotulo": "Plano", "tipo": "opcao", "ajuda": "", "obrigatorio": false, "sensivel": false,
                   "ativo": true, "rev": 1,
                   "opcoes": [{"chave": "ouro", "rotulo": "Ouro"}, {"chave": "prata", "rotulo": "Prata", "ativa": false}]}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    let l = api.get("/api/v1/campos?alvo=pessoa", Some(&adm)).await;
    let opcoes = &l.corpo["itens"][0]["opcoes"];
    assert_eq!(opcoes[0]["ativa"], true, "{opcoes:?}");
    assert_eq!(opcoes[1]["ativa"], false, "{opcoes:?}");
}

#[tokio::test]
async fn ordenar_campos_com_a_lista_velha_e_conflito() {
    let api = Api::nova().await;
    let adm = api.logado("ada", Perfil::Administrador).await;
    let mut ids = Vec::new();
    for rotulo in ["A", "B", "C"] {
        let r = api
            .enviar(
                "POST",
                "/api/v1/campos",
                Some(&adm),
                json!({"rotulo": rotulo, "tipo": "texto"}),
            )
            .await;
        ids.push(r.corpo["id"].as_i64().unwrap());
    }
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    let ordenar = |antes: Vec<i64>, campos: Vec<i64>| {
        api.enviar(
            "PUT",
            "/api/v1/campos/ordem",
            Some(&adm),
            json!({"alvo": "pessoa", "antes": antes, "campos": campos}),
        )
    };
    // as duas telas abertas viram A, B, C; a primeira sobe o C
    let r = ordenar(vec![a, b, c], vec![a, c, b]).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    // a segunda sobe o B a partir da lista velha: nao desfaz a primeira sem avisar
    let r = ordenar(vec![a, b, c], vec![b, a, c]).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{:?}", r.corpo);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.conflito");
    let l = api.get("/api/v1/campos?alvo=pessoa", Some(&adm)).await;
    let ficou: Vec<i64> = l.corpo["itens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ficou, [a, c, b]);
    // o mesmo pedido de novo (a resposta se perdeu): ja' esta' assim, nao e' conflito
    let r = ordenar(vec![a, b, c], vec![a, c, b]).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{:?}", r.corpo);
    // sem dizer a ordem que viu: 422, com o nome do campo
    let r = api
        .enviar(
            "PUT",
            "/api/v1/campos/ordem",
            Some(&adm),
            json!({"alvo": "pessoa", "campos": [c, b, a]}),
        )
        .await;
    assert_eq!(obrigatorios(&r), ["antes"]);
}

#[test]
fn toda_rota_put_exige_o_corpo_inteiro() {
    let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/rotas");
    let mut vistas = 0;
    for arquivo in std::fs::read_dir(pasta).unwrap() {
        let caminho = arquivo.unwrap().path();
        let fonte = std::fs::read_to_string(&caminho).unwrap();
        for trecho in fonte.split("#[utoipa::path(").skip(1) {
            if !trecho.starts_with("put,") {
                continue;
            }
            vistas += 1;
            let assinatura = trecho.split(") -> ").next().unwrap();
            assert!(
                assinatura.contains(": CorpoInteiro<"),
                "{}: {}",
                caminho.display(),
                assinatura.lines().next().unwrap()
            );
        }
    }
    assert!(vistas >= 20, "a varredura achou so' {vistas} rotas put");
}

/// A resposta se perdeu e a pessoa tentou de novo: a mesma `chave_pedido` devolve o que o primeiro pedido criou.
#[tokio::test]
async fn criar_de_novo_com_a_mesma_chave_devolve_o_mesmo_registro() {
    let api = Api::nova().await;
    let gestor = api.logado("gestor", Perfil::Gestor).await;
    let dia = (crm360_core::tempo::agora().date() + time::Duration::days(2)).to_string();
    let corpo = json!({"titulo": "Ligar", "dia": dia, "chave_pedido": "k1"});
    let mut ids = Vec::new();
    for _ in 0..2 {
        let r = api
            .enviar("POST", "/api/v1/tarefas", Some(&gestor), corpo.clone())
            .await;
        assert!(r.status.is_success(), "{:?}", r.corpo);
        ids.push(r.corpo["id"].clone());
    }
    assert_eq!(ids[0], ids[1]);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM tarefa")
        .fetch_one(api.banco.pool())
        .await
        .unwrap();
    assert_eq!(n, 1);
    let longa = json!({"titulo": "Ligar", "dia": dia, "chave_pedido": "k".repeat(65)});
    let r = api
        .enviar("POST", "/api/v1/tarefas", Some(&gestor), longa)
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
}

// ------------------------------------------------------------------ quem so' mandou um envio, e quem divide o contato

#[tokio::test]
async fn os_envios_do_titular_pela_api_pedem_permissao_e_conferem_o_que_chega() {
    let api = Api::nova().await;
    let admin = api.logado("ana", Perfil::Administrador).await;
    let consulta = api.logado("cris", Perfil::Consulta).await;
    let vendedor = api.logado("vera", Perfil::Vendedor).await;
    let id = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&admin),
            json!({"nome": "Helena Prado"}),
        )
        .await
        .corpo["id"]
        .as_i64()
        .unwrap();
    for (caminho, quem) in [
        (format!("/api/v1/pessoas/{id}/envios-em-duvida"), &consulta),
        ("/api/v1/titular/guarda-de-envios".to_string(), &consulta),
    ] {
        let r = api.get(&caminho, Some(quem)).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{caminho}");
    }
    let corpo = json!({ "dias": 180, "rev": 0 });
    let r = api
        .enviar(
            "PUT",
            "/api/v1/titular/guarda-de-envios",
            Some(&vendedor),
            corpo.clone(),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api
        .enviar(
            "PUT",
            "/api/v1/titular/guarda-de-envios",
            Some(&admin),
            corpo,
        )
        .await;
    assert_eq!(
        (r.status, r.corpo["dias"].as_i64()),
        (StatusCode::OK, Some(180))
    );
    let r = api
        .enviar(
            "POST",
            "/api/v1/entradas/999/ficha-do-titular",
            Some(&consulta),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = api
        .enviar(
            "POST",
            "/api/v1/entradas/999/ficha-do-titular",
            Some(&admin),
            json!({}),
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    for (envios, status) in [("", 200), ("abc", 422), ("7", 409)] {
        let r = api
            .get(
                &format!("/api/v1/pessoas/{id}/exportacao?envios={envios}"),
                Some(&admin),
            )
            .await;
        assert_eq!(r.status.as_u16(), status, "{envios:?}");
    }
}

/// Outra gravacao segura o banco (uma importacao grande): ler continua, e gravar diz "tente de novo", nao "erro interno".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn com_o_banco_ocupado_ler_responde_e_gravar_diz_para_tentar_de_novo() {
    use crm360_core::cofre::{self, Segredo};
    let pasta = std::env::temp_dir().join(format!("crm360-api-ocupado-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let db = pasta.join("crm.db");
    let segredo = Segredo::novo_em_arquivo(&pasta.join("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&db, &segredo).unwrap();
    // em memoria ha' uma conexao so': o banco nunca estaria ocupado
    let banco = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let api = Api {
        app: roteador(Estado::novo(banco.clone(), Config::default())),
        banco,
    };
    let t = api.logado("ana", Perfil::Administrador).await;
    let ficha = json!({ "nome": "Helena Prado" });
    let r = api
        .enviar("POST", "/api/v1/pessoas", Some(&t), ficha.clone())
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.corpo);
    let uri = format!("/api/v1/pessoas/{}", r.corpo["id"]);
    // o uso da sessao tambem se anota: a de 2 minutos atras grava neste pedido
    sqlx::query("UPDATE sessao SET usada_em = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-2 minutes')")
        .execute(api.banco.pool())
        .await
        .unwrap();
    let canal = api
        .formulario(&t, "Site", "", &["https://loja.exemplo.com.br"])
        .await;
    let carimbo = carimbo_de(&api, &canal).await;
    let campos = [
        ("nome", "Rita Alves"),
        ("email", "rita@exemplo.com.br"),
        ("mensagem", "Quero um orcamento"),
        ("carimbo", carimbo.as_str()),
    ];
    let trava = api
        .banco
        .pool()
        .begin_with("BEGIN IMMEDIATE")
        .await
        .unwrap();
    for uri in [uri.as_str(), "/api/v1/pessoas"] {
        let r = api.get(uri, Some(&t)).await;
        assert_eq!(r.status, StatusCode::OK, "{uri}: {}", r.corpo);
    }
    let r = api
        .enviar("POST", "/api/v1/pessoas", Some(&t), ficha.clone())
        .await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE, "{}", r.corpo);
    assert_eq!(r.corpo["erro"]["codigo"], "geral.ocupado");
    assert_eq!(r.headers[header::RETRY_AFTER], "5");
    // o visitante do site recebe a pagina de volta com o que escreveu, e o segundo clique entra
    let (st, h, html) = api
        .pedir_texto(envio_do_formulario(&canal, &campos, "192.0.2.1:1"))
        .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(h[header::RETRY_AFTER], "5");
    assert!(html.contains("Quero um orcamento") && html.contains(&carimbo));
    assert!(html.contains("tente de novo"), "{html}");
    let csp = h[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(
        csp.ends_with("frame-ancestors https://loja.exemplo.com.br"),
        "{csp}"
    );
    drop(trava);
    let (st, _, html) = api
        .pedir_texto(envio_do_formulario(&canal, &campos, "192.0.2.1:1"))
        .await;
    assert_eq!(st, StatusCode::OK, "{html}");
    assert_eq!(api.contagem(&t).await, 1);
    let r = api
        .enviar(
            "POST",
            "/api/v1/pessoas",
            Some(&t),
            json!({ "nome": "Rita Alves" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.corpo);
    api.banco.fechar().await;
    let _ = std::fs::remove_dir_all(&pasta);
}

/// Duas paginas abertas no mesmo segundo sao dois visitantes: o segundo contato nao se perde como repeticao do primeiro.
#[tokio::test]
async fn dois_visitantes_no_mesmo_segundo_viram_dois_contatos() {
    let api = Api::nova().await;
    let t = api.logado("admin", Perfil::Administrador).await;
    let chave = api.formulario(&t, "Site", "", &[]).await;
    let antes = crm360_core::tempo::agora() - time::Duration::seconds(10);
    for (nome, telefone) in [("Ana", "(34) 99999-0001"), ("Bia", "(34) 99999-0002")] {
        let c = crm360_core::entrada::carimbo(&api.banco, &chave, antes)
            .await
            .unwrap();
        let campos = [
            ("nome", nome),
            ("telefone", telefone),
            ("mensagem", "Quero um orcamento"),
            ("site", ""),
            ("carimbo", c.as_str()),
        ];
        // o clique dobrado de cada um continua valendo uma vez
        for _ in 0..2 {
            let (st, _, html) = api
                .pedir_texto(envio_do_formulario(&chave, &campos, "192.0.2.1:1"))
                .await;
            assert_eq!(st, StatusCode::OK);
            assert!(html.contains("Recebemos seu contato"), "{html}");
        }
    }
    assert_eq!(api.contagem(&t).await, 2);
}

/// Quem ve o contato mascarado procura um numero e outro; em serie, para descobrir de quem e' cada um, para no limite.
#[tokio::test]
async fn quem_ve_mascarado_nao_testa_numeros_em_serie() {
    let api = Api::nova().await;
    let consulta = api.logado("leitor", Perfil::Consulta).await;
    let vende = api.logado("vende", Perfil::Vendedor).await;
    let uri = |n: usize| format!("/api/v1/pessoas?texto=349{n:08}");
    let teto = crm360_api::BUSCAS_INTEIRAS_POR_HORA;
    // nome comprido nao e' numero, por mais que se digite; e o mesmo telefone em outra grafia e' o mesmo
    let letra = |n: usize| char::from(b'a' + u8::try_from(n % 26).unwrap());
    let mut livres: Vec<String> = (0..=teto)
        .map(|n| format!("Maria%20Aparecida%20{}{}", letra(n / 26), letra(n)))
        .collect();
    livres.extend(["(34)%2090000-0000", "%2B5534900000000", "34%2090000%200000"].map(String::from));
    for texto in &livres {
        for caminho in ["pessoas?texto", "busca?q"] {
            let r = api
                .get(&format!("/api/v1/{caminho}={texto}"), Some(&consulta))
                .await;
            assert_eq!(r.status, StatusCode::OK, "{texto}");
        }
    }
    for n in 0..teto {
        for quem in [&consulta, &vende] {
            assert_eq!(api.get(&uri(n), Some(quem)).await.status, StatusCode::OK);
        }
    }
    for caminho in [
        uri(teto),
        format!("/api/v1/pessoas/contagem?texto=349{teto:08}"),
        format!("/api/v1/busca?q=349{teto:08}"),
        "/api/v1/pessoas?texto=ana@exemplo.com.br".to_string(),
        "/api/v1/pessoas?texto=529.982.247-25".to_string(),
        // o que a busca corta (depois de 80 caracteres) nao esconde o e-mail
        format!("/api/v1/busca?q=a@b.co{}x", "%20".repeat(80)),
    ] {
        let r = api.get(&caminho, Some(&consulta)).await;
        assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{caminho}");
        assert_eq!(r.corpo["erro"]["codigo"], "pessoa.muitas_buscas");
        assert!(r.headers.contains_key(header::RETRY_AFTER));
        assert_eq!(api.get(&caminho, Some(&vende)).await.status, StatusCode::OK);
    }
    // o que ja' procurou, e o nome, continuam
    for caminho in [uri(0), "/api/v1/pessoas?texto=ana".to_string()] {
        assert_eq!(
            api.get(&caminho, Some(&consulta)).await.status,
            StatusCode::OK
        );
    }
}

/// Dois CPFs que lembram o mesmo telefone (com o zero da operadora e com o nono digito) sao dois valores no limite.
#[tokio::test]
async fn dois_documentos_que_lembram_o_mesmo_telefone_contam_dois() {
    use crm360_core::documento::cpf_valido;
    let banco = Banco::em_memoria().await.unwrap();
    let (a, b) = (0..10_000_000)
        .map(|n| (format!("0157{n:07}"), format!("1597{n:07}")))
        .find(|(a, b)| cpf_valido(a) && cpf_valido(b))
        .unwrap();
    let telefone = |t: &str| banco.pais().telefone_chave(t);
    assert_eq!(telefone(&a), telefone(&b));
    let valor = |t: &str| crm360_core::pessoa::dado_inteiro(&banco, t).unwrap();
    assert_ne!(valor(&a), valor(&b));
}

/// O pedido que a tela faz sozinha nao regrava a hora de uso da sessao.
#[tokio::test]
async fn o_pedido_que_a_tela_faz_sozinha_nao_segura_a_sessao() {
    let api = Api::nova().await;
    let t = api.logado("ana", Perfil::Vendedor).await;
    let velha = crm360_core::tempo::texto(crm360_core::tempo::agora() - time::Duration::minutes(9));
    sqlx::query("UPDATE sessao SET usada_em = ?")
        .bind(&velha)
        .execute(api.banco.pool())
        .await
        .unwrap();
    let usada = || async {
        sqlx::query_scalar::<_, String>("SELECT max(usada_em) FROM sessao")
            .fetch_one(api.banco.pool())
            .await
            .unwrap()
    };
    let sozinha = Request::get("/api/v1/tarefas/contagem")
        .header(header::AUTHORIZATION, format!("Bearer {t}"))
        .header(crm360_tipos::acesso::CABECALHO_SEM_USO, "1")
        .body(Body::empty())
        .unwrap();
    assert_eq!(api.pedir(sozinha).await.status, StatusCode::OK);
    assert_eq!(usada().await, velha);
    let r = api.get("/api/v1/tarefas/contagem", Some(&t)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(usada().await > velha);
}

/// `/pessoas/abc`: o 404 de sempre, no formato dos outros erros, em toda rota do contrato que tem numero no endereco.
#[tokio::test]
async fn endereco_com_letra_no_lugar_do_numero_responde_no_formato() {
    let api = Api::nova().await;
    let t = api.logado("admin", Perfil::Administrador).await;
    let contrato: Value = serde_json::from_str(include_str!("../openapi.json")).unwrap();
    let mut vistas = 0;
    for (caminho, ops) in contrato["paths"].as_object().unwrap() {
        if !caminho.contains("{id}") {
            continue;
        }
        let uri = format!("/api/v1{}", caminho.replace("{id}", "abc"));
        for metodo in ["get", "post", "put", "delete"] {
            if ops.get(metodo).is_none() {
                continue;
            }
            vistas += 1;
            let r = api
                .enviar(&metodo.to_uppercase(), &uri, Some(&t), json!({}))
                .await;
            assert_eq!(r.status, StatusCode::NOT_FOUND, "{metodo} {uri}");
            assert_eq!(r.corpo["erro"]["codigo"], "geral.nao_encontrado", "{uri}");
        }
    }
    assert!(vistas > 70, "{vistas}");
}
