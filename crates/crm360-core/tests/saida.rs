// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Avisos para outro sistema: cadastro do destino, a fila que nasce do evento, o corpo montado na entrega e a regra
//! de cada tentativa. Cada teste num banco novo em memoria; a rede e' da borda e nao entra aqui.

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::saida::{
    self, espera, Desfecho, Pacote, Tentou, DESTINOS_MAX, REGISTRO_MAX, RETENTATIVAS,
    TENTATIVAS_MAX,
};
use crm360_core::{entrada, negocio, pessoa, tempo};
use crm360_tipos::negocio::NovoNegocio;
use crm360_tipos::pessoa::{Contato, PessoaEntrada, TipoContato};
use crm360_tipos::saida::{AlteraDestino, Destino, NovoDestino};
use serde_json::Value;
use sqlx::Row;
use time::{Duration, OffsetDateTime};

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn agora() -> OffsetDateTime {
    tempo::agora()
}

fn eu() -> Autor {
    Autor::sistema()
}

fn novo(eventos: &[&str]) -> NovoDestino {
    NovoDestino {
        nome: "ERP".into(),
        url: "https://erp.exemplo.com.br/avisos".into(),
        eventos: eventos.iter().map(|e| e.to_string()).collect(),
        com_contato: false,
        rede_interna: false,
    }
}

fn altera(d: &Destino) -> AlteraDestino {
    AlteraDestino {
        nome: d.nome.clone(),
        url: d.url.clone(),
        eventos: d.eventos.clone(),
        com_contato: d.com_contato,
        rede_interna: d.rede_interna,
        ativo: d.ativo,
        rev: d.rev,
    }
}

/// Um destino ligado que assina `eventos`.
async fn ligado(b: &Banco, eventos: &[&str], com_contato: bool) -> Destino {
    let mut n = novo(eventos);
    n.com_contato = com_contato;
    let d = saida::criar(b, &n, &eu(), agora()).await.unwrap().destino;
    let mut a = altera(&d);
    a.ativo = true;
    saida::alterar(b, d.id, &a, &eu(), agora()).await.unwrap()
}

async fn ficha(b: &Banco, nome: &str) -> i64 {
    let e = PessoaEntrada {
        nome: nome.into(),
        contatos: vec![Contato {
            id: None,
            tipo: TipoContato::Email,
            valor: format!(
                "{}@exemplo.com.br",
                nome.split_whitespace().next().unwrap_or("x").to_lowercase()
            ),
            rotulo: String::new(),
            principal: true,
        }],
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &eu()).await.unwrap().id
}

fn campos(r: Result<impl std::fmt::Debug, Erro>) -> Vec<(String, &'static str)> {
    match r {
        Err(Erro::Campos(v)) => v.into_iter().map(|p| (p.campo, p.codigo)).collect(),
        outro => panic!("esperava erro de campo, veio {outro:?}"),
    }
}

fn conflito(r: Result<impl std::fmt::Debug, Erro>) -> &'static str {
    match r {
        Err(Erro::Conflito(c)) => c,
        outro => panic!("esperava conflito, veio {outro:?}"),
    }
}

fn corpo(p: &Pacote) -> Value {
    serde_json::from_slice(&p.corpo).unwrap()
}

fn resposta(n: u16) -> Tentou {
    Tentou {
        resposta: Some(n),
        codigo: if (200..300).contains(&n) {
            "saida.entregue"
        } else {
            "saida.recusada"
        },
        duracao_ms: 12,
    }
}

async fn estado(b: &Banco, entrega_id: i64) -> (String, i64, String) {
    let r = sqlx::query("SELECT estado, tentativas, proxima_em FROM saida_entrega WHERE id = ?")
        .bind(entrega_id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    (r.get(0), r.get(1), r.get(2))
}

/// Enfileira e reserva tudo o que chegou a vez agora.
async fn uma_rodada(b: &Banco, quando: OffsetDateTime) -> Vec<Pacote> {
    saida::enfileirar(b, quando).await.unwrap();
    saida::reservar(b, quando, 100).await.unwrap()
}

// ------------------------------------------------------------------ cadastro

#[tokio::test]
async fn destino_nasce_desligado_com_segredo_mostrado_uma_vez() {
    let b = banco().await;
    let c = saida::criar(&b, &novo(&["pessoa.cadastrada"]), &eu(), agora())
        .await
        .unwrap();
    assert!(!c.destino.ativo);
    assert!(c.segredo.starts_with("whsec_"), "{}", c.segredo);
    let json = serde_json::to_string(&saida::listar(&b, agora()).await.unwrap()).unwrap();
    assert!(!json.contains(&c.segredo), "a lista nao devolve o segredo");
}

#[tokio::test]
async fn cadastro_confere_nome_endereco_e_eventos() {
    let b = banco().await;
    let mut n = novo(&[]);
    n.nome = "  ".into();
    n.url = "ftp://x".into();
    let v = campos(saida::criar(&b, &n, &eu(), agora()).await);
    assert!(v.contains(&("nome".into(), "geral.obrigatorio")), "{v:?}");
    assert!(v.contains(&("url".into(), "saida.url_invalida")), "{v:?}");
    assert!(v.contains(&("eventos".into(), "saida.sem_evento")), "{v:?}");
    let v = campos(saida::criar(&b, &novo(&["pessoa.excluida"]), &eu(), agora()).await);
    assert_eq!(v, vec![("eventos".into(), "saida.evento_desconhecido")]);
    let mut n = novo(&["pessoa.cadastrada"]);
    n.url = "https://erp.exemplo.com.br/a b".into();
    let v = campos(saida::criar(&b, &n, &eu(), agora()).await);
    assert_eq!(v, vec![("url".into(), "saida.url_invalida")]);
}

#[tokio::test]
async fn sem_https_so_na_rede_interna() {
    let b = banco().await;
    let mut n = novo(&["pessoa.cadastrada"]);
    n.url = "http://192.168.0.10/avisos".into();
    let v = campos(saida::criar(&b, &n, &eu(), agora()).await);
    assert_eq!(v, vec![("url".into(), "saida.url_sem_https")]);
    n.rede_interna = true;
    saida::criar(&b, &n, &eu(), agora()).await.unwrap();
}

#[tokio::test]
async fn limite_de_destinos() {
    let b = banco().await;
    for _ in 0..DESTINOS_MAX {
        saida::criar(&b, &novo(&["pessoa.cadastrada"]), &eu(), agora())
            .await
            .unwrap();
    }
    let r = saida::criar(&b, &novo(&["pessoa.cadastrada"]), &eu(), agora()).await;
    assert_eq!(conflito(r), "saida.destinos_demais");
}

#[tokio::test]
async fn trilha_do_destino_sem_o_segredo() {
    let b = banco().await;
    let c = saida::criar(&b, &novo(&["pessoa.cadastrada"]), &eu(), agora())
        .await
        .unwrap();
    let g = saida::girar_segredo(&b, c.destino.id, c.destino.rev, &eu(), agora())
        .await
        .unwrap();
    let dados: Vec<String> =
        sqlx::query_scalar("SELECT dados FROM evento WHERE tipo = 'saida.destino' ORDER BY id")
            .fetch_all(b.pool())
            .await
            .unwrap();
    assert_eq!(dados.len(), 2, "{dados:?}");
    for d in &dados {
        assert!(!d.contains(&c.segredo) && !d.contains(&g.segredo), "{d}");
    }
}

#[tokio::test]
async fn alterar_com_revisao_velha_e_conflito() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    let mut a = altera(&d);
    a.rev -= 1;
    a.nome = "Outro".into();
    assert_eq!(
        conflito(saida::alterar(&b, d.id, &a, &eu(), agora()).await),
        "geral.conflito"
    );
}

// ------------------------------------------------------------------ a fila

#[tokio::test]
async fn ligar_comeca_do_evento_mais_novo() {
    let b = banco().await;
    ficha(&b, "Antes de ligar").await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    assert!(
        uma_rodada(&b, agora()).await.is_empty(),
        "o que veio antes de ligar nao sai"
    );
    let p = ficha(&b, "Depois de ligar").await;
    let v = uma_rodada(&b, agora()).await;
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].destino_id, d.id);
    assert_eq!(corpo(&v[0])["data"]["pessoa"]["id"], p);
}

#[tokio::test]
async fn desligado_nao_enfileira_e_tipo_nao_assinado_nao_entra() {
    let b = banco().await;
    let d = saida::criar(&b, &novo(&["negocio.ganho"]), &eu(), agora())
        .await
        .unwrap()
        .destino;
    ficha(&b, "Ana").await;
    assert_eq!(saida::enfileirar(&b, agora()).await.unwrap(), 0);
    let mut a = altera(&d);
    a.ativo = true;
    saida::alterar(&b, d.id, &a, &eu(), agora()).await.unwrap();
    ficha(&b, "Bia").await;
    assert_eq!(
        saida::enfileirar(&b, agora()).await.unwrap(),
        0,
        "pessoa.cadastrada nao assinado"
    );
}

#[tokio::test]
async fn enfileirar_de_novo_nao_duplica() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    assert_eq!(saida::enfileirar(&b, agora()).await.unwrap(), 1);
    assert_eq!(saida::enfileirar(&b, agora()).await.unwrap(), 0);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM saida_entrega")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn cada_destino_recebe_o_seu() {
    let b = banco().await;
    let d1 = ligado(&b, &["pessoa.cadastrada"], false).await;
    let d2 = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let v = uma_rodada(&b, agora()).await;
    let mut destinos: Vec<i64> = v.iter().map(|p| p.destino_id).collect();
    destinos.sort_unstable();
    assert_eq!(destinos, vec![d1.id, d2.id]);
    assert_ne!(v[0].msg_id, v[1].msg_id);
}

#[tokio::test]
async fn reservada_nao_sai_duas_vezes() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    assert_eq!(uma_rodada(&b, agora()).await.len(), 1);
    assert!(saida::reservar(&b, agora(), 100).await.unwrap().is_empty());
}

#[tokio::test]
async fn reserva_vencida_volta_para_a_fila_com_o_mesmo_id() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let p = uma_rodada(&b, agora()).await.remove(0);
    let depois = agora() + saida::RESERVA + Duration::seconds(1);
    let v = saida::reservar(&b, depois, 100).await.unwrap();
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].msg_id, p.msg_id);
    assert_eq!(
        v[0].tentativa, 2,
        "a queda conta como tentativa: o aviso pode ter saido"
    );
}

/// A rodada que demorou alem do prazo perdeu a entrega para a seguinte: o resultado dela nao cai na reserva da outra.
#[tokio::test]
async fn so_a_dona_da_reserva_grava_o_resultado() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let t = agora();
    let lenta = uma_rodada(&b, t).await.remove(0);
    let depois = t + saida::RESERVA + Duration::seconds(1);
    let nova = saida::reservar(&b, depois, 100).await.unwrap().remove(0);
    assert_eq!(lenta.entrega_id, nova.entrega_id);
    assert_eq!(
        conflito(saida::registrar(&b, &lenta, resposta(204), depois).await),
        "saida.entrega_encerrada"
    );
    assert_eq!(
        saida::registrar(&b, &nova, resposta(204), depois)
            .await
            .unwrap(),
        Desfecho::Entregue
    );
}

/// A rodada que caiu (ou entregou e nao conseguiu gravar) deixa a entrega reservada; cada volta gasta uma tentativa,
/// fica no registro do destino e, na ultima, a entrega desiste em vez de sair sem fim.
#[tokio::test]
async fn reserva_vencida_sem_resultado_gasta_tentativa_e_desiste_na_ultima() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let mut t = agora();
    let p = uma_rodada(&b, t).await.remove(0);
    for i in 1..TENTATIVAS_MAX {
        t += saida::RESERVA + Duration::seconds(1);
        let v = saida::reservar(&b, t, 100).await.unwrap();
        assert_eq!(v.len(), 1, "volta {i}");
        assert_eq!(v[0].tentativa, i + 1);
    }
    t += saida::RESERVA + Duration::seconds(1);
    assert!(saida::reservar(&b, t, 100).await.unwrap().is_empty());
    let (e, feitas, _) = estado(&b, p.entrega_id).await;
    assert_eq!((e.as_str(), feitas), ("falhou", TENTATIVAS_MAX));
    let registro = saida::tentativas(&b, d.id, 100).await.unwrap();
    assert_eq!(registro.len(), TENTATIVAS_MAX as usize);
    assert!(registro.iter().all(|r| r.codigo == "saida.sem_resultado"));
}

/// A lista de eventos do destino que nao se le (JSON valido, mas nao uma lista de nomes) nao anda o cursor: o evento
/// espera a lista ser arrumada, em vez de passar sem sair.
#[tokio::test]
async fn eventos_ilegiveis_nao_andam_o_cursor() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    sqlx::query("UPDATE saida_destino SET eventos = '{}' WHERE id = ?")
        .bind(d.id)
        .execute(b.pool())
        .await
        .unwrap();
    ficha(&b, "Ana").await;
    assert!(uma_rodada(&b, agora()).await.is_empty());
    sqlx::query("UPDATE saida_destino SET eventos = '[\"pessoa.cadastrada\"]' WHERE id = ?")
        .bind(d.id)
        .execute(b.pool())
        .await
        .unwrap();
    assert_eq!(uma_rodada(&b, agora()).await.len(), 1);
}

// ------------------------------------------------------------------ o corpo

#[tokio::test]
async fn corpo_sem_contato_nao_leva_nome_nem_email() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana Souza").await;
    let p = uma_rodada(&b, agora()).await.remove(0);
    let texto = String::from_utf8(p.corpo.clone()).unwrap();
    assert!(
        !texto.contains("Ana") && !texto.contains("exemplo.com.br"),
        "{texto}"
    );
    let c = corpo(&p);
    assert_eq!(c["type"], "pessoa.cadastrada");
    assert_eq!(c["data"]["pessoa"]["estagio"], "interessado");
    assert!(c["timestamp"].as_str().unwrap().ends_with('Z'));
}

#[tokio::test]
async fn corpo_com_contato_leva_nome_e_email() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], true).await;
    ficha(&b, "Ana Souza").await;
    let c = corpo(&uma_rodada(&b, agora()).await.remove(0));
    assert_eq!(c["data"]["pessoa"]["nome"], "Ana Souza");
    assert_eq!(c["data"]["pessoa"]["email"], "ana@exemplo.com.br");
}

#[tokio::test]
async fn negocio_sem_contato_nao_leva_titulo() {
    let b = banco().await;
    ligado(&b, &["negocio.aberto"], false).await;
    let p = ficha(&b, "Ana").await;
    let n = NovoNegocio {
        pessoa_id: p,
        titulo: "Casa da Ana".into(),
        valor_centavos: 150_000,
        ..Default::default()
    };
    negocio::criar(&b, &n, &eu()).await.unwrap();
    let pc = uma_rodada(&b, agora()).await.remove(0);
    let texto = String::from_utf8(pc.corpo.clone()).unwrap();
    assert!(!texto.contains("Casa da Ana"), "{texto}");
    let c = corpo(&pc);
    assert_eq!(c["data"]["negocio"]["valor_centavos"], 150_000);
    assert_eq!(c["data"]["negocio"]["estado"], "aberto");
}

#[tokio::test]
async fn ficha_anonimizada_cancela_sem_sair() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], true).await;
    let p = ficha(&b, "Ana").await;
    saida::enfileirar(&b, agora()).await.unwrap();
    sqlx::query("UPDATE pessoa SET anonimizada_em = ? WHERE id = ?")
        .bind(tempo::agora_texto())
        .bind(p)
        .execute(b.pool())
        .await
        .unwrap();
    assert!(saida::reservar(&b, agora(), 100).await.unwrap().is_empty());
    let (e, _, _) = estado(&b, 1).await;
    assert_eq!(e, "cancelada");
}

#[tokio::test]
async fn evento_anonimizado_cancela_sem_sair() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], true).await;
    ficha(&b, "Ana").await;
    saida::enfileirar(&b, agora()).await.unwrap();
    sqlx::query("UPDATE evento SET dados = '{}', anonimizado = 1 WHERE tipo = 'pessoa.cadastrada'")
        .execute(b.pool())
        .await
        .unwrap();
    assert!(saida::reservar(&b, agora(), 100).await.unwrap().is_empty());
    assert_eq!(estado(&b, 1).await.0, "cancelada");
}

#[tokio::test]
async fn segredo_girado_assina_com_os_dois_por_um_dia() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    saida::girar_segredo(&b, d.id, d.rev, &eu(), agora())
        .await
        .unwrap();
    ficha(&b, "Ana").await;
    let p = uma_rodada(&b, agora()).await.remove(0);
    assert_eq!(p.segredos.len(), 2);
    ficha(&b, "Bia").await;
    let tarde = agora() + entrada::SEGREDO_ANTERIOR_VALE + Duration::minutes(1);
    let p = uma_rodada(&b, tarde).await.remove(0);
    assert_eq!(p.segredos.len(), 1, "o anterior venceu");
}

// ------------------------------------------------------------------ a tentativa

#[tokio::test]
async fn aceita_e_entregue_e_zera_as_falhas() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let p = uma_rodada(&b, agora()).await.remove(0);
    let r = saida::registrar(&b, &p, resposta(204), agora()).await;
    assert_eq!(r.unwrap(), Desfecho::Entregue);
    assert_eq!(estado(&b, p.entrega_id).await.0, "entregue");
    let d = saida::por_id(&b, d.id, agora()).await.unwrap();
    assert!(d.ultimo_sucesso_em.is_some());
    assert_eq!(d.falhas_seguidas, 0);
    assert_eq!(d.pendentes, 0);
}

#[tokio::test]
async fn falha_volta_depois_da_primeira_espera() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let t = agora();
    let p = uma_rodada(&b, t).await.remove(0);
    let r = saida::registrar(&b, &p, resposta(500), t).await;
    assert_eq!(r.unwrap(), Desfecho::Tentar);
    let (e, n, proxima) = estado(&b, p.entrega_id).await;
    assert_eq!((e.as_str(), n), ("pendente", 1));
    let espera = tempo::ler(&proxima).unwrap() - tempo::ler(&tempo::texto(t)).unwrap();
    assert!(
        espera >= Duration::seconds(4) && espera <= Duration::seconds(6),
        "{espera}"
    );
    assert!(
        saida::reservar(&b, t, 100).await.unwrap().is_empty(),
        "antes da hora nao sai"
    );
    let v = saida::reservar(&b, t + Duration::seconds(6), 100)
        .await
        .unwrap();
    assert_eq!(v[0].tentativa, 2);
    assert_eq!(v[0].msg_id, p.msg_id);
}

#[tokio::test]
async fn desiste_na_ultima_tentativa() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let mut t = agora();
    let mut p = uma_rodada(&b, t).await.remove(0);
    for i in 1..=TENTATIVAS_MAX {
        let d = saida::registrar(&b, &p, resposta(503), t).await.unwrap();
        if i < TENTATIVAS_MAX {
            assert_eq!(d, Desfecho::Tentar, "tentativa {i}");
            t = tempo::ler(&estado(&b, p.entrega_id).await.2).unwrap();
            p = saida::reservar(&b, t, 100).await.unwrap().remove(0);
            assert_eq!(p.tentativa, i + 1);
        } else {
            assert_eq!(d, Desfecho::Falhou, "tentativa {i}");
        }
    }
    assert_eq!(estado(&b, p.entrega_id).await.0, "falhou");
}

#[tokio::test]
async fn resposta_410_desliga_na_hora_e_cancela_o_resto() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    ficha(&b, "Bia").await;
    let v = uma_rodada(&b, agora()).await;
    assert_eq!(v.len(), 2);
    let r = saida::registrar(&b, &v[0], resposta(410), agora()).await;
    assert_eq!(r.unwrap(), Desfecho::Desligou);
    let d = saida::por_id(&b, d.id, agora()).await.unwrap();
    assert!(!d.ativo);
    assert_eq!(d.desligado_motivo.as_deref(), Some("removido"));
    assert_eq!(estado(&b, v[1].entrega_id).await.0, "cancelada");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM evento WHERE tipo = 'saida.desligado'")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(n, 1);
    // a outra entrega, que estava no meio do envio, chega tarde e nao reabre nada
    let tarde = saida::registrar(&b, &v[1], resposta(200), agora()).await;
    assert_eq!(conflito(tarde), "saida.entrega_encerrada");
}

/// Falha a entrega em toda tentativa, da hora `t` em diante, ate' ela acabar. Devolve o ultimo desfecho e quando foi.
async fn falhar_ate_o_fim(
    b: &Banco,
    mut p: Pacote,
    mut t: OffsetDateTime,
) -> (Desfecho, OffsetDateTime) {
    loop {
        let d = saida::registrar(b, &p, resposta(500), t).await.unwrap();
        if d != Desfecho::Tentar {
            return (d, t);
        }
        t = tempo::ler(&estado(b, p.entrega_id).await.2).unwrap();
        p = saida::reservar(b, t, 100).await.unwrap().remove(0);
    }
}

#[tokio::test]
async fn cinco_dias_seguidos_de_falha_desligam() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let t = agora();
    let p = uma_rodada(&b, t).await.remove(0);
    let (fim, quando) = falhar_ate_o_fim(&b, p, t).await;
    assert_eq!(fim, Desfecho::Falhou, "a primeira acaba antes dos 5 dias");
    assert!(quando - t < saida::DIAS_SEM_SUCESSO);
    ficha(&b, "Bia").await;
    let t = quando + Duration::hours(1);
    let p = uma_rodada(&b, t).await.remove(0);
    let (fim, _) = falhar_ate_o_fim(&b, p, t).await;
    assert_eq!(fim, Desfecho::Desligou, "nada entrou em mais de 5 dias");
    let d = saida::por_id(&b, d.id, agora()).await.unwrap();
    assert!(!d.ativo);
    assert_eq!(d.desligado_motivo.as_deref(), Some("falhas"));
}

/// Dias sem evento nao sao dias de falha: a primeira recusa depois deles so' espera a proxima tentativa.
#[tokio::test]
async fn dias_sem_evento_nao_contam_como_falha() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let p = uma_rodada(&b, agora()).await.remove(0);
    saida::registrar(&b, &p, resposta(200), agora())
        .await
        .unwrap();
    ficha(&b, "Bia").await;
    let t = agora() + Duration::days(30);
    let p = uma_rodada(&b, t).await.remove(0);
    let r = saida::registrar(&b, &p, resposta(500), t).await.unwrap();
    assert_eq!(r, Desfecho::Tentar, "um mes calmo, uma falha");
    assert!(saida::por_id(&b, d.id, t).await.unwrap().ativo);
    // nem quando essa entrega acaba as tentativas: ainda nao faz 5 dias que falha
    let t = t + Duration::minutes(1);
    let p = saida::reservar(&b, t, 100).await.unwrap().remove(0);
    let (fim, _) = falhar_ate_o_fim(&b, p, t).await;
    assert_eq!(fim, Desfecho::Falhou);
}

#[tokio::test]
async fn religar_comeca_a_contagem_de_novo() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let p = uma_rodada(&b, agora()).await.remove(0);
    saida::registrar(&b, &p, resposta(200), agora())
        .await
        .unwrap();
    let mut a = altera(&saida::por_id(&b, d.id, agora()).await.unwrap());
    a.ativo = false;
    let d = saida::alterar(&b, d.id, &a, &eu(), agora()).await.unwrap();
    let t = agora() + Duration::days(10);
    let mut a = altera(&d);
    a.ativo = true;
    let d = saida::alterar(&b, d.id, &a, &eu(), t).await.unwrap();
    ficha(&b, "Bia").await;
    let p = uma_rodada(&b, t).await.remove(0);
    let r = saida::registrar(&b, &p, resposta(500), t).await.unwrap();
    assert_eq!(r, Desfecho::Tentar);
    assert!(saida::por_id(&b, d.id, t).await.unwrap().ativo);
}

/// O computador do servidor passou a semana desligado com um aviso na fila: a primeira falha da volta (a rede ainda nem
/// subiu) nao desliga o destino.
#[tokio::test]
async fn servidor_desligado_por_dias_nao_desliga_o_destino() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let t = agora();
    let p = uma_rodada(&b, t).await.remove(0);
    saida::registrar(&b, &p, resposta(500), t).await.unwrap();
    let t = t + Duration::days(7);
    let p = saida::reservar(&b, t, 100).await.unwrap().remove(0);
    let r = saida::registrar(&b, &p, resposta(500), t).await.unwrap();
    assert_eq!(r, Desfecho::Tentar);
    assert!(saida::por_id(&b, d.id, t).await.unwrap().ativo);
}

/// A falha de antes da ultima entrega, ou de antes de religar, nao entra na conta dos 5 dias.
#[tokio::test]
async fn entrega_aceita_e_religar_apagam_as_falhas_de_antes() {
    for religar in [false, true] {
        let b = banco().await;
        let d = ligado(&b, &["pessoa.cadastrada"], false).await;
        ficha(&b, "Ana").await;
        let t = agora();
        let p = uma_rodada(&b, t).await.remove(0);
        saida::registrar(&b, &p, resposta(500), t).await.unwrap();
        let t = t + Duration::minutes(1);
        if religar {
            for ativo in [false, true] {
                let mut a = altera(&saida::por_id(&b, d.id, t).await.unwrap());
                a.ativo = ativo;
                saida::alterar(&b, d.id, &a, &eu(), t).await.unwrap();
            }
        } else {
            let p = saida::reservar(&b, t, 100).await.unwrap().remove(0);
            saida::registrar(&b, &p, resposta(200), t).await.unwrap();
        }
        ficha(&b, "Bia").await;
        let t = t + Duration::days(6);
        let p = uma_rodada(&b, t).await.remove(0);
        let (fim, _) = falhar_ate_o_fim(&b, p, t).await;
        assert_eq!(fim, Desfecho::Falhou, "religar = {religar}");
    }
}

/// As falhas do endereco antigo nao contam contra o novo.
#[tokio::test]
async fn endereco_novo_comeca_a_contagem_de_novo() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let t = agora();
    let p = uma_rodada(&b, t).await.remove(0);
    falhar_ate_o_fim(&b, p, t).await;
    let t = t + Duration::days(6);
    let mut a = altera(&saida::por_id(&b, d.id, t).await.unwrap());
    a.url = "https://novo.exemplo.com.br/avisos".into();
    let d = saida::alterar(&b, d.id, &a, &eu(), t).await.unwrap();
    assert_eq!(d.falhas_seguidas, 0);
    ficha(&b, "Bia").await;
    let p = uma_rodada(&b, t).await.remove(0);
    assert_eq!(falhar_ate_o_fim(&b, p, t).await.0, Desfecho::Falhou);
    // mudar so' o nome nao perdoa
    let mut a = altera(&saida::por_id(&b, d.id, t).await.unwrap());
    a.nome = "ERP novo".into();
    let d = saida::alterar(&b, d.id, &a, &eu(), t).await.unwrap();
    assert_eq!(d.falhas_seguidas, TENTATIVAS_MAX);
}

/// O envio ao endereco antigo que ainda estava no ar: nem a falha nem o 410 dele contam contra o novo.
#[tokio::test]
async fn resposta_do_endereco_antigo_nao_mexe_no_novo() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    ficha(&b, "Bia").await;
    ficha(&b, "Caio").await;
    ficha(&b, "Davi").await;
    let v = uma_rodada(&b, agora()).await;
    let mut a = altera(&saida::por_id(&b, d.id, agora()).await.unwrap());
    a.url = "https://novo.exemplo.com.br/avisos".into();
    saida::alterar(&b, d.id, &a, &eu(), agora()).await.unwrap();
    for (p, n) in v.iter().take(2).zip([410, 500]) {
        let r = saida::registrar(&b, p, resposta(n), agora()).await;
        assert_eq!(r.unwrap(), Desfecho::Tentar, "{n}: vai ao endereco novo");
    }
    let d = saida::por_id(&b, d.id, agora()).await.unwrap();
    assert!(d.ativo);
    assert_eq!((d.falhas_seguidas, d.pendentes), (0, 4));
    // o novo falha; o sucesso do antigo, que chega depois, nao perdoa nem vira o ultimo sucesso dele
    let t = agora() + Duration::minutes(1);
    let novo = saida::reservar(&b, t, 100).await.unwrap().remove(0);
    saida::registrar(&b, &novo, resposta(500), t).await.unwrap();
    let r = saida::registrar(&b, &v[2], resposta(200), t).await;
    assert_eq!(r.unwrap(), Desfecho::Entregue);
    let d = saida::por_id(&b, d.id, t).await.unwrap();
    assert_eq!((d.falhas_seguidas, d.ultimo_sucesso_em), (1, None));
}

/// A falha gravada com o relogio adiantado nao segura a contagem ate' aquele dia.
#[tokio::test]
async fn falha_com_o_relogio_adiantado_conta_de_agora() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let p = uma_rodada(&b, agora()).await.remove(0);
    saida::registrar(&b, &p, resposta(500), agora() + Duration::days(300))
        .await
        .unwrap();
    let p = saida::reservar(&b, agora(), 100).await.unwrap().remove(0);
    saida::registrar(&b, &p, resposta(500), agora())
        .await
        .unwrap();
    let desde: String = sqlx::query_scalar("SELECT falhas_desde FROM saida_destino WHERE id = ?")
        .bind(d.id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert!(tempo::ler(&desde).unwrap() <= agora(), "{desde}");
}

/// A internet que cai na sexta e volta no domingo: a entrega ainda tem tentativa para a volta.
#[tokio::test]
async fn dois_dias_fora_do_ar_ainda_entregam() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let inicio = agora();
    let mut t = inicio;
    let mut p = uma_rodada(&b, t).await.remove(0);
    while t - inicio < Duration::days(2) {
        let d = saida::registrar(&b, &p, resposta(503), t).await.unwrap();
        assert_eq!(d, Desfecho::Tentar, "desistiu em {}", t - inicio);
        t = tempo::ler(&estado(&b, p.entrega_id).await.2).unwrap();
        p = saida::reservar(&b, t, 100).await.unwrap().remove(0);
    }
    let d = saida::registrar(&b, &p, resposta(200), t).await.unwrap();
    assert_eq!(d, Desfecho::Entregue);
}

#[tokio::test]
async fn sucesso_recente_segura_o_destino_ligado() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let t = agora() + Duration::days(4);
    let p = uma_rodada(&b, t).await.remove(0);
    saida::registrar(&b, &p, resposta(200), t).await.unwrap();
    ficha(&b, "Bia").await;
    let t = agora() + Duration::days(6);
    let p = uma_rodada(&b, t).await.remove(0);
    assert_eq!(
        saida::registrar(&b, &p, resposta(500), t).await.unwrap(),
        Desfecho::Tentar,
        "conta desde a ultima entrega, nao desde que ligou"
    );
}

#[tokio::test]
async fn desligar_pelo_administrador_cancela_e_religar_pula_o_atrasado() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    saida::enfileirar(&b, agora()).await.unwrap();
    let mut a = altera(&saida::por_id(&b, d.id, agora()).await.unwrap());
    a.ativo = false;
    let d = saida::alterar(&b, d.id, &a, &eu(), agora()).await.unwrap();
    assert_eq!(d.pendentes, 0);
    assert_eq!(estado(&b, 1).await.0, "cancelada");
    ficha(&b, "Bia (com o destino desligado)").await;
    let mut a = altera(&d);
    a.ativo = true;
    let d = saida::alterar(&b, d.id, &a, &eu(), agora()).await.unwrap();
    assert_eq!(d.falhas_seguidas, 0);
    assert!(uma_rodada(&b, agora()).await.is_empty());
}

#[tokio::test]
async fn teste_tem_uma_tentativa_e_nunca_desliga() {
    let b = banco().await;
    let d = saida::criar(&b, &novo(&["pessoa.cadastrada"]), &eu(), agora())
        .await
        .unwrap()
        .destino;
    let p = saida::teste(&b, d.id, agora()).await.unwrap();
    assert_eq!(corpo(&p)["type"], "teste");
    let r = saida::registrar(&b, &p, resposta(410), agora()).await;
    assert_eq!(r.unwrap(), Desfecho::Falhou);
    let d = saida::por_id(&b, d.id, agora()).await.unwrap();
    assert_eq!(d.desligado_motivo, None);
    assert_eq!(d.falhas_seguidas, 0);
    assert_eq!(
        conflito(saida::reenviar(&b, p.entrega_id, agora()).await),
        "saida.nao_reenvia"
    );
}

#[tokio::test]
async fn reenviar_o_que_falhou_com_o_destino_ligado() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let mut t = agora();
    let mut p = uma_rodada(&b, t).await.remove(0);
    for _ in 0..TENTATIVAS_MAX {
        saida::registrar(&b, &p, resposta(500), t).await.unwrap();
        t = tempo::ler(&estado(&b, p.entrega_id).await.2).unwrap();
        if let Some(x) = saida::reservar(&b, t, 100).await.unwrap().pop() {
            p = x;
        }
    }
    let primeiro = p.msg_id.clone();
    // a entrega que ainda esta pendente nao se reenvia
    ficha(&b, "Bia").await;
    saida::enfileirar(&b, t).await.unwrap();
    let pendente: i64 = sqlx::query_scalar("SELECT max(id) FROM saida_entrega")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(
        conflito(saida::reenviar(&b, pendente, t).await),
        "saida.nao_reenvia"
    );
    saida::reenviar(&b, p.entrega_id, t).await.unwrap();
    let v = saida::reservar(&b, t, 100).await.unwrap();
    let de_novo = v.iter().find(|x| x.entrega_id == p.entrega_id).unwrap();
    assert_eq!(de_novo.msg_id, primeiro);
    assert_eq!(de_novo.tentativa, 1);
    let _ = d;
}

/// Depois de dias fora do ar, um clique poe de novo na fila tudo o que nao chegou: o que desistiu, o que foi cancelado
/// com o destino e o que esperava a proxima tentativa. O teste, a ficha anonimizada e o que e' velho demais ficam.
#[tokio::test]
async fn reenviar_todas_pega_tudo_o_que_nao_chegou() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    for n in ["Ana", "Bia", "Caio", "Davi", "Eva", "Fabio", "Gil"] {
        ficha(&b, n).await;
    }
    let t = agora();
    let v = uma_rodada(&b, t).await;
    assert_eq!(v.len(), 7);
    let teste = saida::teste(&b, d.id, t).await.unwrap();
    saida::registrar(&b, &teste, resposta(500), t)
        .await
        .unwrap();
    let marcar = |id: i64, estado: &'static str, codigo: &'static str, criada: OffsetDateTime| {
        let b = b.clone();
        async move {
            sqlx::query(
                "UPDATE saida_entrega SET estado = ?, ultimo_codigo = ?, criada_em = ?, tentativas = 3,
                        encerrada_em = ?, reservada_ate = NULL WHERE id = ?",
            )
            .bind(estado)
            .bind(codigo)
            .bind(tempo::texto(criada))
            .bind(tempo::texto(t))
            .bind(id)
            .execute(b.pool())
            .await
            .unwrap();
        }
    };
    let dias = |n: i64| t - Duration::days(n);
    marcar(v[0].entrega_id, "falhou", "saida.sem_resposta", dias(2)).await;
    marcar(
        v[1].entrega_id,
        "cancelada",
        "saida.destino_desligado",
        dias(29),
    )
    .await;
    marcar(v[2].entrega_id, "cancelada", "saida.anonimizado", dias(2)).await;
    marcar(v[3].entrega_id, "falhou", "saida.sem_resposta", dias(31)).await;
    marcar(v[4].entrega_id, "entregue", "saida.entregue", dias(2)).await;
    // a da Eva chegou; a do Fabio espera a segunda tentativa; a do Gil esta' saindo agora
    saida::registrar(&b, &v[5], resposta(503), t).await.unwrap();

    // a da Helena acabou de entrar na fila: ainda nao falhou
    ficha(&b, "Helena").await;
    saida::enfileirar(&b, t).await.unwrap();

    let d = saida::por_id(&b, d.id, t).await.unwrap();
    assert_eq!(d.nao_entregues, 3);
    assert_eq!(saida::listar(&b, t).await.unwrap()[0].nao_entregues, 3);
    assert_eq!(saida::reenviar_todas(&b, d.id, &eu(), t).await.unwrap(), 3);
    let mut de_novo = saida::reservar(&b, t, 100).await.unwrap();
    de_novo.retain(|p| v.iter().any(|x| x.entrega_id == p.entrega_id));
    let mut ids: Vec<&str> = de_novo.iter().map(|p| p.msg_id.as_str()).collect();
    let mut esperados = vec![&v[0].msg_id[..], &v[1].msg_id[..], &v[5].msg_id[..]];
    ids.sort_unstable();
    esperados.sort_unstable();
    assert_eq!(ids, esperados, "os mesmos ids de mensagem");
    assert!(de_novo.iter().all(|p| p.tentativa == 1));
    // o segundo clique nao poe nada de novo
    assert_eq!(
        conflito(saida::reenviar_todas(&b, d.id, &eu(), t).await),
        "saida.nada_a_reenviar"
    );
    let trilha: Vec<String> = sqlx::query_scalar(
        "SELECT dados FROM evento WHERE tipo = 'saida.destino' AND dados LIKE '%reenviado%'",
    )
    .fetch_all(b.pool())
    .await
    .unwrap();
    assert_eq!(trilha.len(), 1);
    assert!(trilha[0].contains("\"entregas\":3"), "{}", trilha[0]);
}

#[tokio::test]
async fn reenviar_todas_pede_o_destino_ligado_e_so_mexe_no_dele() {
    let b = banco().await;
    let um = ligado(&b, &["pessoa.cadastrada"], false).await;
    let outro = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    for p in uma_rodada(&b, agora()).await {
        saida::registrar(&b, &p, resposta(500), agora())
            .await
            .unwrap();
    }
    assert_eq!(
        saida::reenviar_todas(&b, um.id, &eu(), agora())
            .await
            .unwrap(),
        1
    );
    let o = saida::por_id(&b, outro.id, agora()).await.unwrap();
    assert_eq!(o.nao_entregues, 1, "o outro destino nao mudou");
    let mut a = altera(&o);
    a.ativo = false;
    saida::alterar(&b, o.id, &a, &eu(), agora()).await.unwrap();
    assert_eq!(
        conflito(saida::reenviar_todas(&b, o.id, &eu(), agora()).await),
        "saida.nao_reenvia"
    );
    // ligado de novo, o que foi cancelado com ele ainda se reenvia
    let mut a = altera(&saida::por_id(&b, o.id, agora()).await.unwrap());
    a.ativo = true;
    saida::alterar(&b, o.id, &a, &eu(), agora()).await.unwrap();
    assert_eq!(
        saida::reenviar_todas(&b, o.id, &eu(), agora())
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn registro_guarda_so_as_mais_novas() {
    let b = banco().await;
    let d = saida::criar(&b, &novo(&["pessoa.cadastrada"]), &eu(), agora())
        .await
        .unwrap()
        .destino;
    for _ in 0..REGISTRO_MAX + 5 {
        let p = saida::teste(&b, d.id, agora()).await.unwrap();
        saida::registrar(&b, &p, resposta(200), agora())
            .await
            .unwrap();
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM saida_tentativa")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(n, REGISTRO_MAX);
    let v = saida::tentativas(&b, d.id, 10).await.unwrap();
    assert_eq!(v.len(), 10);
    assert!(v[0].id > v[9].id, "a mais nova primeiro");
    assert_eq!(v[0].resposta, Some(200));
}

#[test]
fn espera_tem_folga_de_dez_por_cento_e_acaba() {
    assert_eq!(espera(0), None);
    for (i, base) in RETENTATIVAS.iter().enumerate() {
        for _ in 0..50 {
            let e = espera(i as i64 + 1).unwrap();
            assert!(e >= *base * 0.9 && e <= *base * 1.1, "{i}: {e} x {base}");
        }
    }
    assert_eq!(espera(RETENTATIVAS.len() as i64 + 1), None);
}

#[tokio::test]
async fn destino_desligado_nao_sai_nem_com_entrega_esperando() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    saida::enfileirar(&b, agora()).await.unwrap();
    // desligado por fora da regra (banco restaurado, edicao manual): a fila confere o destino na hora de sair
    sqlx::query("UPDATE saida_destino SET ativo = 0 WHERE id = ?")
        .bind(d.id)
        .execute(b.pool())
        .await
        .unwrap();
    assert!(saida::reservar(&b, agora(), 100).await.unwrap().is_empty());
    assert_eq!(estado(&b, 1).await.0, "pendente");
}

#[tokio::test]
async fn reenviar_com_o_destino_desligado_e_recusado() {
    let b = banco().await;
    let d = ligado(&b, &["pessoa.cadastrada"], false).await;
    ficha(&b, "Ana").await;
    let mut t = agora();
    let mut p = uma_rodada(&b, t).await.remove(0);
    for _ in 0..TENTATIVAS_MAX {
        saida::registrar(&b, &p, resposta(500), t).await.unwrap();
        t = tempo::ler(&estado(&b, p.entrega_id).await.2).unwrap();
        if let Some(x) = saida::reservar(&b, t, 100).await.unwrap().pop() {
            p = x;
        }
    }
    assert_eq!(estado(&b, p.entrega_id).await.0, "falhou");
    let mut a = altera(&saida::por_id(&b, d.id, agora()).await.unwrap());
    a.ativo = false;
    saida::alterar(&b, d.id, &a, &eu(), agora()).await.unwrap();
    assert_eq!(
        conflito(saida::reenviar(&b, p.entrega_id, t).await),
        "saida.nao_reenvia"
    );
}

/// O relogio do servidor esteve tres dias adiantado e voltou: a entrega que esperava e a que estava saindo nao ficam presas
/// ate' la'.
#[tokio::test]
async fn relogio_que_esteve_adiantado_nao_prende_a_fila() {
    let b = banco().await;
    ligado(&b, &["pessoa.cadastrada"], false).await;
    let adiantado = agora() + Duration::days(3);
    ficha(&b, "Ana").await;
    let p = uma_rodada(&b, adiantado).await.remove(0);
    saida::registrar(&b, &p, resposta(500), adiantado)
        .await
        .unwrap();
    let r = saida::reservar(&b, agora(), 100).await.unwrap();
    assert_eq!(r.len(), 1, "a que esperava a segunda tentativa");
    // a espera de verdade continua valendo
    saida::registrar(&b, &r[0], resposta(500), agora())
        .await
        .unwrap();
    assert!(saida::reservar(&b, agora(), 100).await.unwrap().is_empty());

    ficha(&b, "Bia").await;
    assert_eq!(uma_rodada(&b, adiantado).await.len(), 2);
    // as duas ficaram reservadas la' na frente: a da Bia sai ja'; a da Ana volta para a espera que tinha, de 5 minutos
    let r = saida::reservar(&b, agora(), 100).await.unwrap();
    assert_eq!(r.len(), 1, "a reservada pela rodada que caiu");
    let depois = agora() + Duration::minutes(7);
    assert_eq!(saida::reservar(&b, depois, 100).await.unwrap().len(), 2);
}
