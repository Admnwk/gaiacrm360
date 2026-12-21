// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O envio de verdade, para um recebedor neste computador (o servidor de teste aceita o proprio computador so' com a
//! opcao `local`): assinatura, resposta, redirecionamento que nao se segue e a rodada inteira da fila.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::Router;
use crm360_core::banco::Banco;
use crm360_core::entrada::conferir_assinatura;
use crm360_core::evento::Autor;
use crm360_core::saida::{self, Desfecho};
use crm360_core::{pessoa, tempo};
use crm360_saida::{rodada, testar, Saida};
use crm360_tipos::pessoa::PessoaEntrada;
use crm360_tipos::saida::{AlteraDestino, NovoDestino};

#[derive(Debug, Clone)]
struct Recebido {
    caminho: String,
    id: String,
    horario: String,
    assinatura: String,
    tipo: String,
    corpo: Vec<u8>,
}

type Caixa = Arc<Mutex<Vec<Recebido>>>;

async fn receber(
    State(caixa): State<Caixa>,
    Path(caminho): Path<String>,
    h: HeaderMap,
    corpo: axum::body::Bytes,
) -> axum::response::Response {
    let v = |n: &str| {
        h.get(n)
            .and_then(|x| x.to_str().ok())
            .unwrap_or("")
            .to_string()
    };
    caixa.lock().unwrap().push(Recebido {
        caminho: caminho.clone(),
        id: v("webhook-id"),
        horario: v("webhook-timestamp"),
        assinatura: v("webhook-signature"),
        tipo: v("content-type"),
        corpo: corpo.to_vec(),
    });
    match caminho.as_str() {
        "ok" => StatusCode::NO_CONTENT.into_response(),
        "fim" => StatusCode::GONE.into_response(),
        "desvio" => (StatusCode::FOUND, [("location", "/ok")]).into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn recebedor() -> (SocketAddr, Caixa) {
    let caixa: Caixa = Arc::default();
    let app = Router::new()
        .route("/{caminho}", post(receber))
        .with_state(caixa.clone());
    let ouvinte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let end = ouvinte.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(ouvinte, app).await.unwrap();
    });
    (end, caixa)
}

/// Um destino na rede interna apontando para o recebedor; devolve (id, segredo).
async fn destino(b: &Banco, end: SocketAddr, caminho: &str, ligado: bool) -> (i64, String) {
    let n = NovoDestino {
        nome: "Recebedor".into(),
        url: format!("http://{end}/{caminho}"),
        eventos: vec!["pessoa.cadastrada".into()],
        com_contato: false,
        rede_interna: true,
    };
    let c = saida::criar(b, &n, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    let id = c.destino.id;
    if ligado {
        let d = c.destino;
        let a = AlteraDestino {
            nome: d.nome,
            url: d.url,
            eventos: d.eventos,
            com_contato: d.com_contato,
            rede_interna: d.rede_interna,
            ativo: true,
            rev: d.rev,
        };
        saida::alterar(b, d.id, &a, &Autor::sistema(), tempo::agora())
            .await
            .unwrap();
    }
    (id, c.segredo)
}

fn saida_local() -> Arc<Saida> {
    Arc::new(Saida::nova(true).unwrap())
}

#[tokio::test]
async fn teste_chega_assinado_e_a_assinatura_confere() {
    let (end, caixa) = recebedor().await;
    let b = Banco::em_memoria().await.unwrap();
    let (id, segredo) = destino(&b, end, "ok", false).await;
    let (d, t) = testar(&b, &saida_local(), id).await.unwrap();
    assert_eq!(
        (d, t.resposta, t.codigo),
        (Desfecho::Entregue, Some(204), "saida.entregue")
    );
    let r = caixa.lock().unwrap()[0].clone();
    assert_eq!(r.tipo, "application/json");
    assert!(r.id.starts_with("msg_"), "{}", r.id);
    conferir_assinatura(
        &[&segredo],
        &r.id,
        &r.horario,
        &r.corpo,
        &r.assinatura,
        tempo::agora(),
    )
    .expect("a assinatura confere com o segredo do destino");
    let corpo: serde_json::Value = serde_json::from_slice(&r.corpo).unwrap();
    assert_eq!(corpo["type"], "teste");
}

/// Sem nenhum segredo que assine (o gravado nao se le), o aviso nao sai sem assinatura: o dado nao vai.
#[tokio::test]
async fn sem_segredo_que_assine_nada_sai() {
    let (end, caixa) = recebedor().await;
    let b = Banco::em_memoria().await.unwrap();
    let (id, _) = destino(&b, end, "ok", false).await;
    sqlx::query("UPDATE saida_destino SET segredo = '!!!' WHERE id = ?")
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
    let (d, t) = testar(&b, &saida_local(), id).await.unwrap();
    assert_eq!(
        (d, t.resposta, t.codigo),
        (Desfecho::Falhou, None, "saida.sem_segredo")
    );
    assert!(caixa.lock().unwrap().is_empty());
}

#[tokio::test]
async fn redirecionamento_nao_se_segue() {
    let (end, caixa) = recebedor().await;
    let b = Banco::em_memoria().await.unwrap();
    let (id, _) = destino(&b, end, "desvio", false).await;
    let (d, t) = testar(&b, &saida_local(), id).await.unwrap();
    assert_eq!(
        (d, t.resposta, t.codigo),
        (Desfecho::Falhou, Some(302), "saida.redirecionou")
    );
    let caminhos: Vec<String> = caixa
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.caminho.clone())
        .collect();
    assert_eq!(
        caminhos,
        vec!["desvio".to_string()],
        "o /ok nao foi chamado"
    );
}

#[tokio::test]
async fn sem_a_opcao_de_teste_o_proprio_computador_e_recusado_antes_de_sair() {
    let (end, caixa) = recebedor().await;
    let b = Banco::em_memoria().await.unwrap();
    let (id, _) = destino(&b, end, "ok", false).await;
    let s = Saida::nova(false).unwrap();
    let (d, t) = testar(&b, &s, id).await.unwrap();
    assert_eq!(
        (d, t.resposta, t.codigo),
        (Desfecho::Falhou, None, "saida.rede_proibida")
    );
    assert!(caixa.lock().unwrap().is_empty(), "nada saiu");
}

#[tokio::test]
async fn nome_que_resolve_para_o_proprio_computador_e_recusado_na_conexao() {
    let (end, caixa) = recebedor().await;
    let b = Banco::em_memoria().await.unwrap();
    // `localhost` passa pela conferencia do endereco so' com a opcao de teste; sem ela, quem recusa e' a resolucao
    let n = NovoDestino {
        nome: "Por nome".into(),
        url: format!("http://localhost.:{}/ok", end.port()),
        eventos: vec!["pessoa.cadastrada".into()],
        com_contato: false,
        rede_interna: true,
    };
    let id = saida::criar(&b, &n, &Autor::sistema(), tempo::agora())
        .await
        .unwrap()
        .destino
        .id;
    let s = Saida::nova(false).unwrap();
    let (_, t) = testar(&b, &s, id).await.unwrap();
    assert_eq!((t.resposta, t.codigo), (None, "saida.rede_proibida"));
    assert!(caixa.lock().unwrap().is_empty());
}

#[tokio::test]
async fn rodada_entrega_o_evento_novo_uma_vez() {
    let (end, caixa) = recebedor().await;
    let b = Banco::em_memoria().await.unwrap();
    destino(&b, end, "ok", true).await;
    let e = PessoaEntrada {
        nome: "Ana".into(),
        ..Default::default()
    };
    pessoa::salvar(&b, None, e, &Autor::sistema())
        .await
        .unwrap();
    let s = saida_local();
    assert_eq!(rodada(&b, &s).await.unwrap(), 1);
    assert_eq!(rodada(&b, &s).await.unwrap(), 0, "a entregue nao volta");
    let v = caixa.lock().unwrap().clone();
    assert_eq!(v.len(), 1);
    let corpo: serde_json::Value = serde_json::from_slice(&v[0].corpo).unwrap();
    assert_eq!(corpo["type"], "pessoa.cadastrada");
    assert!(
        !String::from_utf8_lossy(&v[0].corpo).contains("Ana"),
        "sem contato por padrao"
    );
}

#[tokio::test]
async fn resposta_410_desliga_pela_rodada() {
    let (end, _caixa) = recebedor().await;
    let b = Banco::em_memoria().await.unwrap();
    let (id, _) = destino(&b, end, "fim", true).await;
    let e = PessoaEntrada {
        nome: "Ana".into(),
        ..Default::default()
    };
    pessoa::salvar(&b, None, e, &Autor::sistema())
        .await
        .unwrap();
    rodada(&b, &saida_local()).await.unwrap();
    let d = saida::por_id(&b, id, tempo::agora()).await.unwrap();
    assert!(!d.ativo);
    assert_eq!(d.desligado_motivo.as_deref(), Some("removido"));
}
