// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A consulta de CNPJ e CEP de verdade, contra servicos falsos neste computador (a base de teste so' vale com a opcao
//! `local`): a ordem, parar no primeiro que achou, a memoria local, o teto da resposta, o redirecionamento que nao
//! se segue e o Testar.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use crm360_core::banco::Banco;
use crm360_core::consulta::{self, Provedor, BYTES_MAX, CNPJ_DE_TESTE};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_saida::consulta::Consulta;
use crm360_tipos::consulta::{ConfigConsulta, Situacao};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// O que cada servico falso responde: (codigo, corpo, cabecalho extra).
type Roteiro = Arc<Mutex<HashMap<String, (u16, String, Option<(String, String)>)>>>;
/// Quantas vezes cada servico foi perguntado, e o ultimo caminho.
type Contas = Arc<Mutex<HashMap<String, (usize, String)>>>;

#[derive(Clone)]
struct Falso {
    roteiro: Roteiro,
    contas: Contas,
}

async fn responder(
    State(f): State<Falso>,
    Path((assunto, servico, resto)): Path<(String, String, String)>,
) -> axum::response::Response {
    let chave = format!("{assunto}/{servico}");
    {
        let mut c = f.contas.lock().unwrap();
        let e = c.entry(chave.clone()).or_default();
        e.0 += 1;
        e.1 = resto;
    }
    let Some((codigo, corpo, extra)) = f.roteiro.lock().unwrap().get(&chave).cloned() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let status = StatusCode::from_u16(codigo).unwrap();
    match extra {
        Some((n, v)) => (
            status,
            [(n, v), ("content-type".into(), "application/json".into())],
            corpo,
        )
            .into_response(),
        None => (status, [("content-type", "application/json")], corpo).into_response(),
    }
}

async fn servicos() -> (SocketAddr, Falso) {
    let f = Falso {
        roteiro: Arc::default(),
        contas: Arc::default(),
    };
    let app = Router::new()
        .route("/{assunto}/{servico}/{*resto}", get(responder))
        .with_state(f.clone());
    let ouvinte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let end = ouvinte.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(ouvinte, app).await.unwrap();
    });
    (end, f)
}

impl Falso {
    fn responde(&self, servico: &str, codigo: u16, corpo: serde_json::Value) {
        self.roteiro
            .lock()
            .unwrap()
            .insert(servico.into(), (codigo, corpo.to_string(), None));
    }

    fn responde_texto(
        &self,
        servico: &str,
        codigo: u16,
        corpo: String,
        extra: Option<(&str, &str)>,
    ) {
        self.roteiro.lock().unwrap().insert(
            servico.into(),
            (codigo, corpo, extra.map(|(n, v)| (n.into(), v.into()))),
        );
    }

    fn vezes(&self, servico: &str) -> usize {
        self.contas.lock().unwrap().get(servico).map_or(0, |c| c.0)
    }

    fn caminho(&self, servico: &str) -> String {
        self.contas
            .lock()
            .unwrap()
            .get(servico)
            .map(|c| c.1.clone())
            .unwrap_or_default()
    }
}

async fn banco(ativa: bool) -> Banco {
    let b = Banco::em_memoria().await.unwrap();
    let c = ConfigConsulta {
        ativa,
        ..Default::default()
    };
    consulta::salvar_config(&b, &c, &Autor::sistema())
        .await
        .unwrap();
    b
}

fn consulta_em(end: SocketAddr) -> Consulta {
    Consulta::nova(true)
        .unwrap()
        .com_base_de_teste(&format!("http://{end}"))
}

fn empresa() -> serde_json::Value {
    json!({"cnpj": CNPJ_DE_TESTE, "razao_social": "BANCO DO BRASIL SA", "nome_fantasia": "DIRECAO GERAL",
           "situacao_cadastral": "Ativa", "municipio": "BRASILIA", "uf": "DF", "cep": "70040912",
           "QSA": [{"nome_socio": "SOCIA DE EXEMPLO"}]})
}

fn endereco() -> serde_json::Value {
    json!({"cep": "01001-000", "logradouro": "Praça da Sé", "bairro": "Sé", "localidade": "São Paulo",
           "uf": "SP"})
}

#[test]
fn a_base_de_teste_so_vale_com_a_opcao_local() {
    let fora = Consulta::nova(false)
        .unwrap()
        .com_base_de_teste("http://127.0.0.1:9");
    assert_eq!(
        fora.endereco(Provedor::ViaCep, "01001000"),
        "https://viacep.com.br/ws/01001000/json/"
    );
    let teste = Consulta::nova(true)
        .unwrap()
        .com_base_de_teste("http://127.0.0.1:9/");
    assert_eq!(
        teste.endereco(Provedor::ViaCep, "01001000"),
        "http://127.0.0.1:9/cep/viacep/01001000/json/"
    );
}

#[tokio::test]
async fn pergunta_na_ordem_para_no_primeiro_que_achou_e_guarda() {
    let (end, f) = servicos().await;
    let b = banco(true).await;
    f.responde("cnpj/brasilapi", 503, json!({}));
    f.responde("cnpj/opencnpj", 200, empresa());
    let c = consulta_em(end);
    let r = c.cnpj(&b, "00.000.000/0001-91").await.unwrap();
    assert_eq!(
        (r.situacao, r.provedor.as_str(), r.do_cache),
        (Situacao::Ok, "opencnpj", false)
    );
    assert_eq!(r.empresa.unwrap().razao_social, "BANCO DO BRASIL SA");
    assert_eq!(
        f.caminho("cnpj/opencnpj"),
        CNPJ_DE_TESTE,
        "so' a chave vai no endereco"
    );
    assert_eq!(
        (f.vezes("cnpj/brasilapi"), f.vezes("cnpj/opencnpj")),
        (1, 1)
    );
    // a segunda vem da memoria
    let r = c.cnpj(&b, CNPJ_DE_TESTE).await.unwrap();
    assert!(r.do_cache);
    assert_eq!(
        (f.vezes("cnpj/brasilapi"), f.vezes("cnpj/opencnpj")),
        (1, 1)
    );
    // achou no primeiro: o segundo nao e' perguntado
    f.responde("cep/viacep", 200, endereco());
    let r = c.cep(&b, "01001-000").await.unwrap();
    assert_eq!((r.situacao, r.provedor.as_str()), (Situacao::Ok, "viacep"));
    assert_eq!(f.caminho("cep/viacep"), "01001000/json/");
    assert_eq!(f.vezes("cep/brasilapi"), 0);
}

#[tokio::test]
async fn um_disse_que_nao_e_o_outro_caiu_e_indisponivel_e_nao_se_guarda() {
    let (end, f) = servicos().await;
    let b = banco(true).await;
    f.responde("cep/viacep", 200, json!({"erro": "true"}));
    f.responde("cep/brasilapi", 500, json!({}));
    let c = consulta_em(end);
    let r = c.cep(&b, "01001999").await.unwrap();
    assert_eq!(r.situacao, Situacao::Indisponivel);
    c.cep(&b, "01001999").await.unwrap();
    assert_eq!(f.vezes("cep/viacep"), 2, "fora do ar nao fica na memoria");
    // os dois dizendo que nao: nao existe
    f.responde(
        "cep/brasilapi",
        404,
        json!({"type": "not_found", "name": "NotFoundError"}),
    );
    let r = c.cep(&b, "01001999").await.unwrap();
    assert_eq!(r.situacao, Situacao::NaoEncontrado);
}

#[tokio::test]
async fn limite_de_um_servico_e_limite() {
    let (end, f) = servicos().await;
    let b = banco(true).await;
    f.responde("cnpj/brasilapi", 429, json!({}));
    f.responde("cnpj/opencnpj", 404, json!({}));
    let r = consulta_em(end).cnpj(&b, CNPJ_DE_TESTE).await.unwrap();
    assert_eq!(r.situacao, Situacao::Limite);
}

#[tokio::test]
async fn resposta_maior_que_o_teto_e_descartada() {
    let (end, f) = servicos().await;
    let b = banco(true).await;
    let mut grande = empresa();
    grande["lixo"] = json!("x".repeat(BYTES_MAX));
    f.responde("cnpj/brasilapi", 200, grande);
    f.responde("cnpj/opencnpj", 404, json!({}));
    let r = consulta_em(end).cnpj(&b, CNPJ_DE_TESTE).await.unwrap();
    assert_eq!(
        r.situacao,
        Situacao::Indisponivel,
        "o grande conta como caiu"
    );
    // logo abaixo do teto passa
    let mut cabe = empresa();
    let falta = BYTES_MAX - cabe.to_string().len() - 20;
    cabe["lixo"] = json!("x".repeat(falta));
    assert!(cabe.to_string().len() <= BYTES_MAX);
    f.responde("cnpj/brasilapi", 200, cabe);
    let c = consulta_em(end);
    let r = c.cnpj(&b, "00000000000191").await.unwrap();
    assert_eq!(r.situacao, Situacao::Ok);
}

/// Um servico que responde em pedacos, sem dizer o tamanho: a empresa do Testar em JSON valido com `n` bytes no total
/// (o campo `lixo` enche). Sem o teto, a resposta seria lida inteira e aceita.
async fn sem_tamanho(n: usize) -> SocketAddr {
    let inicio = format!(
        r#"{{"cnpj":"{CNPJ_DE_TESTE}","razao_social":"BANCO DO BRASIL SA","municipio":"BRASILIA","uf":"DF","lixo":""#
    );
    let mut corpo = inicio.into_bytes();
    corpo.resize(n - 2, b'x');
    corpo.extend_from_slice(b"\"}");
    let corpo = Arc::new(corpo);
    let ouvinte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let end = ouvinte.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = ouvinte.accept().await else {
                return;
            };
            let corpo = Arc::clone(&corpo);
            tokio::spawn(async move {
                let mut lido = [0u8; 2048];
                let _ = s.read(&mut lido).await;
                let _ = s
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ntransfer-encoding: chunked\r\n\r\n")
                    .await;
                for pedaco in corpo.chunks(16 * 1024) {
                    let cabeca = format!("{:x}\r\n", pedaco.len());
                    if s.write_all(cabeca.as_bytes()).await.is_err()
                        || s.write_all(pedaco).await.is_err()
                        || s.write_all(b"\r\n").await.is_err()
                    {
                        return;
                    }
                }
                let _ = s.write_all(b"0\r\n\r\n").await;
            });
        }
    });
    end
}

fn pergunta_do_teste() -> consulta::Pergunta {
    consulta::Pergunta {
        assunto: consulta::Assunto::Cnpj,
        chave: CNPJ_DE_TESTE.into(),
        uf: None,
        provedores: vec![Provedor::BrasilApiCnpj],
    }
}

#[tokio::test]
async fn resposta_sem_tamanho_que_passa_do_teto_para_de_ser_lida() {
    // abaixo do teto a mesma resposta vale: o que muda e' so' o tamanho
    let c = consulta_em(sem_tamanho(BYTES_MAX - 100).await);
    let l = c.ler(&pergunta_do_teste()).await;
    assert!(l[0].1.achou(), "{l:?}");
    let c = consulta_em(sem_tamanho(BYTES_MAX + 100).await);
    let l = c.ler(&pergunta_do_teste()).await;
    assert_eq!(l, vec![(Provedor::BrasilApiCnpj, consulta::Leitura::Caiu)]);
}

#[tokio::test]
async fn redirecionamento_nao_se_segue() {
    let (end, f) = servicos().await;
    let b = banco(true).await;
    f.responde("cnpj/opencnpj", 200, empresa());
    let destino = format!("http://{end}/cnpj/opencnpj/{CNPJ_DE_TESTE}");
    f.responde_texto(
        "cnpj/brasilapi",
        302,
        String::new(),
        Some(("location", &destino)),
    );
    let c = Consulta::nova(true)
        .unwrap()
        .com_base_de_teste(&format!("http://{end}"));
    let p = consulta::Pergunta {
        assunto: consulta::Assunto::Cnpj,
        chave: CNPJ_DE_TESTE.into(),
        uf: None,
        provedores: vec![Provedor::BrasilApiCnpj],
    };
    assert_eq!(
        c.ler(&p).await,
        vec![(Provedor::BrasilApiCnpj, consulta::Leitura::Caiu)]
    );
    assert_eq!(f.vezes("cnpj/opencnpj"), 0, "o desvio nao foi seguido");
    drop(b);
}

#[tokio::test]
async fn servico_que_nao_responde_e_indisponivel_e_desligada_nao_pergunta() {
    // uma porta fechada neste computador
    let ouvinte = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let end = ouvinte.local_addr().unwrap();
    drop(ouvinte);
    let b = banco(true).await;
    let r = consulta_em(end).cnpj(&b, CNPJ_DE_TESTE).await.unwrap();
    assert_eq!(r.situacao, Situacao::Indisponivel);
    let (end, f) = servicos().await;
    let b = banco(false).await;
    f.responde("cnpj/brasilapi", 200, empresa());
    match consulta_em(end).cnpj(&b, CNPJ_DE_TESTE).await {
        Err(Erro::Conflito(c)) => assert_eq!(c, "consulta.desligada"),
        outro => panic!("{outro:?}"),
    }
    assert_eq!(f.vezes("cnpj/brasilapi"), 0);
}

#[tokio::test]
async fn o_testar_consulta_os_dois_agora_sem_a_memoria() {
    let (end, f) = servicos().await;
    let b = banco(false).await;
    f.responde("cnpj/brasilapi", 200, empresa());
    f.responde("cep/viacep", 200, endereco());
    let c = consulta_em(end);
    let t = c.testar(&b).await.unwrap();
    assert!(t.ok);
    assert_eq!(
        (
            t.cnpj,
            t.provedor_cnpj.as_str(),
            t.cep,
            t.provedor_cep.as_str()
        ),
        (Situacao::Ok, "brasilapi", Situacao::Ok, "viacep")
    );
    c.testar(&b).await.unwrap();
    assert_eq!(f.vezes("cnpj/brasilapi"), 2, "o Testar nao usa a memoria");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM consulta_cache")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(n, 0);
    f.responde("cep/viacep", 500, json!({}));
    f.responde("cep/brasilapi", 500, json!({}));
    let t = c.testar(&b).await.unwrap();
    assert!(!t.ok);
    assert_eq!(t.cep, Situacao::Indisponivel);
}
