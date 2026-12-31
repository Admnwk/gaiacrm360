// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os avisos por e-mail: quem recebe, a rajada do aviso de entradas, a janela do resumo da manha, a reserva sem envio
//! dobrado, as retentativas, o texto montado no envio (sem dado de cliente) e o expurgo. A rede e' da borda.

mod apoio;

use apoio::{em_arquivo, simultaneo};
use crm360_core::aviso_email::{self as aviso, codigo, Montagem, Resultado as Envio};
use crm360_core::banco::Banco;
use crm360_core::email::{self, codigo as cod_email};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::{tarefa, tempo, usuario};
use crm360_tipos::acesso::{NovoUsuario, Perfil};
use crm360_tipos::email::{EstadoAviso, SalvaEmail, SalvaPreferenciaAvisos, Seguranca, TipoAviso};
use crm360_tipos::tarefa::NovaTarefa;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};

/// 02/12/2026, 07h em Brasilia (10h UTC): a hora padrao do resumo.
const SETE: OffsetDateTime = datetime!(2026-12-02 10:00:00 UTC);

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn eu() -> Autor {
    Autor::sistema()
}

async fn ligar(b: &Banco, ligado: bool) {
    let s = SalvaEmail {
        ligado,
        servidor: "smtp.exemplo.com.br".into(),
        porta: 465,
        seguranca: Seguranca::Tls,
        usuario: String::new(),
        senha: None,
        remetente: "avisos@exemplo.com.br".into(),
        nome_remetente: "Loja".into(),
        hora_resumo: 7,
        endereco: "http://192.168.0.10:8530/".into(),
        rev: email::config(b).await.unwrap().rev,
    };
    email::salvar_config(b, &s, &eu()).await.unwrap();
}

async fn pessoa_da_equipe(b: &Banco, login: &str, perfil: Perfil, email: &str) -> i64 {
    usuario::criar(
        b,
        NovoUsuario {
            login: login.into(),
            nome: format!("Nome {login}"),
            perfil,
            senha: "cafe com leite toda manha".into(),
            email: email.into(),
        },
        &eu(),
    )
    .await
    .unwrap()
}

/// Uma entrada nova na fila, recebida em `em`.
async fn entrada(b: &Banco, nome: &str, em: OffsetDateTime) {
    sqlx::query(
        "INSERT OR IGNORE INTO origem_entrada (id, tipo, nome, chave, ativo, criado_em, atualizado_em)
         VALUES (1, 'formulario', 'Site', 'chave-teste', 1, ?1, ?1)",
    )
    .bind(tempo::texto(em))
    .execute(b.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO entrada (origem_id, recebida_em, nome, email) VALUES (1, ?, ?, 'lead@cliente.com.br')")
        .bind(tempo::texto(em))
        .bind(nome)
        .execute(b.pool())
        .await
        .unwrap();
}

/// (tipo, login, estado) de cada aviso, por id.
async fn avisos(b: &Banco) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT a.tipo, u.login, a.estado FROM aviso_email a JOIN usuario u ON u.id = a.usuario_id ORDER BY a.id",
    )
    .fetch_all(b.pool())
    .await
    .unwrap()
}

fn de(v: &[(&str, &str, &str)]) -> Vec<(String, String, String)> {
    v.iter()
        .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
        .collect()
}

fn ok(message_id: &str) -> Envio {
    Envio {
        ok: true,
        codigo: cod_email::ENVIADO,
        resposta: None,
        message_id: message_id.into(),
    }
}

fn falha(codigo: &'static str, resposta: Option<u16>) -> Envio {
    Envio {
        ok: false,
        codigo,
        resposta,
        message_id: String::new(),
    }
}

// ------------------------------------------------------------------ quem recebe

#[tokio::test]
async fn servidor_desligado_nao_enfileira_nada() {
    let b = banco().await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    entrada(&b, "Cliente Um", SETE - Duration::minutes(2)).await;
    assert_eq!(aviso::enfileirar(&b, SETE).await.unwrap(), 0);
    ligar(&b, false).await;
    assert_eq!(aviso::enfileirar(&b, SETE).await.unwrap(), 0);
    assert!(avisos(&b).await.is_empty());
}

#[tokio::test]
async fn so_quem_pode_triar_ativo_com_email_e_sem_desligar_recebe_o_de_entradas() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    pessoa_da_equipe(&b, "chefe", Perfil::Administrador, "chefe@exemplo.com.br").await;
    pessoa_da_equipe(&b, "leitor", Perfil::Consulta, "leitor@exemplo.com.br").await;
    pessoa_da_equipe(&b, "semmail", Perfil::Vendedor, "").await;
    let inativo = pessoa_da_equipe(&b, "inativo", Perfil::Vendedor, "inativo@exemplo.com.br").await;
    sqlx::query("UPDATE usuario SET ativo = 0 WHERE id = ?")
        .bind(inativo)
        .execute(b.pool())
        .await
        .unwrap();
    let quieta = pessoa_da_equipe(&b, "quieta", Perfil::Vendedor, "quieta@exemplo.com.br").await;
    aviso::salvar_preferencia(
        &b,
        quieta,
        &SalvaPreferenciaAvisos {
            lead: false,
            resumo: false,
        },
    )
    .await
    .unwrap();
    // antes das 7h no fuso: so' o de entradas
    let antes = SETE - Duration::hours(2);
    entrada(&b, "Cliente Um", antes - Duration::minutes(2)).await;
    assert_eq!(aviso::enfileirar(&b, antes).await.unwrap(), 2);
    assert_eq!(
        avisos(&b).await,
        de(&[("lead", "ana", "pendente"), ("lead", "chefe", "pendente")])
    );
}

#[tokio::test]
async fn preferencia_tem_padrao_pelo_perfil_e_cada_um_muda_a_sua() {
    let b = banco().await;
    ligar(&b, true).await;
    let ana = pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let leitor = pessoa_da_equipe(&b, "leitor", Perfil::Consulta, "").await;
    let p = aviso::preferencia(&b, ana).await.unwrap();
    assert!(
        p.lead && p.resumo && p.pode_lead && p.servidor_ligado,
        "{p:?}"
    );
    assert_eq!(p.email.as_deref(), Some("ana@exemplo.com.br"));
    assert_eq!(p.hora_resumo, 7);
    let p = aviso::preferencia(&b, leitor).await.unwrap();
    assert!(!p.lead && !p.resumo && !p.pode_lead, "{p:?}");
    assert_eq!(p.email, None);
    // quem nao tria nao liga o de entradas; o resumo pode
    match aviso::salvar_preferencia(
        &b,
        leitor,
        &SalvaPreferenciaAvisos {
            lead: true,
            resumo: true,
        },
    )
    .await
    {
        Err(Erro::Campos(v)) => assert_eq!(
            (v[0].campo.as_str(), v[0].codigo),
            ("lead", codigo::LEAD_SEM_TRIAGEM)
        ),
        outro => panic!("{outro:?}"),
    }
    let p = aviso::salvar_preferencia(
        &b,
        leitor,
        &SalvaPreferenciaAvisos {
            lead: false,
            resumo: true,
        },
    )
    .await
    .unwrap();
    assert!(!p.lead && p.resumo);
    let p = aviso::salvar_preferencia(
        &b,
        ana,
        &SalvaPreferenciaAvisos {
            lead: false,
            resumo: true,
        },
    )
    .await
    .unwrap();
    assert!(!p.lead && p.resumo);
    assert_eq!(aviso::preferencia(&b, ana).await.unwrap(), p);
}

// ------------------------------------------------------------------ rajada

#[tokio::test]
async fn o_de_entradas_agrupa_em_rajada_e_conta_so_as_novas_desde_o_anterior() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t0 = SETE - Duration::hours(3);
    // sem entrada nova, nada
    assert_eq!(aviso::enfileirar(&b, t0).await.unwrap(), 0);
    entrada(&b, "Cliente Um", t0 - Duration::minutes(1)).await;
    entrada(&b, "Cliente Dois", t0 - Duration::minutes(1)).await;
    assert_eq!(aviso::enfileirar(&b, t0).await.unwrap(), 1);
    // pendente absorve o que chega ate' o envio
    entrada(&b, "Cliente Tres", t0 + Duration::seconds(20)).await;
    assert_eq!(
        aviso::enfileirar(&b, t0 + Duration::seconds(30))
            .await
            .unwrap(),
        0
    );
    let r = aviso::reservar(&b, t0 + Duration::seconds(30), 10)
        .await
        .unwrap();
    assert_eq!(r.len(), 1);
    let enviar_em = t0 + Duration::seconds(40);
    match aviso::montar(&b, &r[0], enviar_em).await.unwrap() {
        Montagem::Enviar { para, mensagem, .. } => {
            assert_eq!(para.email, "ana@exemplo.com.br");
            assert!(mensagem.assunto.contains('3'), "{}", mensagem.assunto);
            assert!(
                mensagem.texto.contains("http://192.168.0.10:8530/entradas"),
                "{}",
                mensagem.texto
            );
            for nome in ["Cliente", "lead@cliente"] {
                assert!(
                    !mensagem.texto.contains(nome) && !mensagem.assunto.contains(nome),
                    "{}",
                    mensagem.texto
                );
            }
        }
        outro => panic!("{outro:?}"),
    }
    aviso::registrar(&b, &r[0], &ok("<a@exemplo.com.br>"), enviar_em)
        .await
        .unwrap();
    // nova entrada 5 min depois: espera a rajada (10 min do anterior)
    entrada(&b, "Cliente Quatro", enviar_em + Duration::minutes(5)).await;
    assert_eq!(
        aviso::enfileirar(&b, enviar_em + Duration::minutes(6))
            .await
            .unwrap(),
        0
    );
    let depois = enviar_em + Duration::minutes(11);
    assert_eq!(aviso::enfileirar(&b, depois).await.unwrap(), 1);
    let r = aviso::reservar(&b, depois, 10).await.unwrap();
    match aviso::montar(&b, &r[0], depois).await.unwrap() {
        Montagem::Enviar { mensagem, .. } => {
            assert!(mensagem.assunto.contains('1'), "{}", mensagem.assunto)
        }
        outro => panic!("{outro:?}"),
    }
}

/// A entrada que chega no mesmo segundo do envio, depois da contagem, entra no aviso seguinte (antes, a janela
/// comecava depois daquele segundo e ela nunca virava aviso).
#[tokio::test]
async fn entrada_no_mesmo_segundo_do_envio_anterior_vira_aviso() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t0 = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t0 - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t0).await.unwrap();
    let r = aviso::reservar(&b, t0, 10).await.unwrap();
    assert!(matches!(
        aviso::montar(&b, &r[0], t0).await.unwrap(),
        Montagem::Enviar { .. }
    ));
    entrada(&b, "Cliente Dois", t0).await;
    aviso::registrar(&b, &r[0], &ok("<a@exemplo.com.br>"), t0)
        .await
        .unwrap();
    let depois = t0 + aviso::RAJADA + Duration::minutes(1);
    assert_eq!(aviso::enfileirar(&b, depois).await.unwrap(), 1);
    let r = aviso::reservar(&b, depois, 10).await.unwrap();
    match aviso::montar(&b, &r[0], depois).await.unwrap() {
        Montagem::Enviar { mensagem, .. } => {
            assert!(mensagem.assunto.starts_with('1'), "{}", mensagem.assunto)
        }
        outro => panic!("{outro:?}"),
    }
}

/// A entrada que o aviso enviado ja' contou nao conta de novo no seguinte, nem quando chegou no mesmo segundo do envio:
/// o aviso seguinte comeca depois da ultima entrada que o anterior viu (pelo numero dela, nao pelo horario).
#[tokio::test]
async fn entrada_ja_contada_no_mesmo_segundo_nao_gera_outro_aviso() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t0 = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t0 - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t0).await.unwrap();
    let r = aviso::reservar(&b, t0, 10).await.unwrap();
    entrada(&b, "Cliente Dois", t0).await;
    match aviso::montar(&b, &r[0], t0).await.unwrap() {
        Montagem::Enviar { mensagem, .. } => {
            assert!(mensagem.assunto.starts_with('2'), "{}", mensagem.assunto)
        }
        outro => panic!("{outro:?}"),
    }
    aviso::registrar(&b, &r[0], &ok("<a@exemplo.com.br>"), t0)
        .await
        .unwrap();
    let depois = t0 + aviso::RAJADA + Duration::minutes(1);
    assert_eq!(aviso::enfileirar(&b, depois).await.unwrap(), 0);
    assert_eq!(avisos(&b).await, de(&[("lead", "ana", "enviado")]));
}

/// Um aviso de entradas sem comeco (nem horario nem numero) nao sai: contar tudo mandaria "N novas" com o total da
/// fila inteira.
#[tokio::test]
async fn aviso_de_entradas_sem_comeco_nao_sai_com_o_total_da_fila() {
    let b = banco().await;
    ligar(&b, true).await;
    let ana = pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t0 = SETE - Duration::hours(3);
    entrada(&b, "Cliente Antigo", t0 - Duration::days(30)).await;
    sqlx::query(
        "INSERT INTO aviso_email (tipo, usuario_id, chave, proxima_em, criado_em, atualizado_em)
         VALUES ('lead', ?1, 'sem-comeco', ?2, ?2, ?2)",
    )
    .bind(ana)
    .bind(tempo::texto(t0))
    .execute(b.pool())
    .await
    .unwrap();
    let r = aviso::reservar(&b, t0, 10).await.unwrap();
    assert_eq!(r.len(), 1);
    assert!(aviso::montar(&b, &r[0], t0).await.is_err());
}

/// Oito rodadas ao mesmo tempo (processos no mesmo banco), cada uma no seu segundo, criam um aviso de entradas so'.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn oito_rodadas_juntas_criam_um_aviso_de_entradas_so() {
    let (_p, b, _) = em_arquivo("d-aviso").await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t0 = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t0 - Duration::minutes(1)).await;
    let r = simultaneo(8, |i| {
        let b = b.clone();
        async move { aviso::enfileirar(&b, t0 + Duration::seconds(i as i64)).await }
    })
    .await;
    let criados: u64 = r.into_iter().map(|x| x.unwrap()).sum();
    assert_eq!(criados, 1);
    assert_eq!(avisos(&b).await, de(&[("lead", "ana", "pendente")]));
    b.fechar().await;
}

#[tokio::test]
async fn aviso_preso_por_erro_de_configuracao_nao_ganha_um_segundo_na_fila() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t0 = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t0 - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t0).await.unwrap();
    let r = aviso::reservar(&b, t0, 10).await.unwrap();
    aviso::registrar(&b, &r[0], &falha(cod_email::AUTH, Some(535)), t0)
        .await
        .unwrap();
    // passou da rajada, chegou outra entrada, e o primeiro segue pendente: ele mesmo vai contar as duas
    let depois = t0 + Duration::minutes(15);
    entrada(&b, "Cliente Dois", depois - Duration::minutes(1)).await;
    assert_eq!(aviso::enfileirar(&b, depois).await.unwrap(), 0);
    assert_eq!(avisos(&b).await.len(), 1);
    let r = aviso::reservar(&b, depois, 10).await.unwrap();
    match aviso::montar(&b, &r[0], depois).await.unwrap() {
        Montagem::Enviar { mensagem, .. } => {
            assert!(mensagem.assunto.starts_with('2'), "{}", mensagem.assunto)
        }
        outro => panic!("{outro:?}"),
    }
}

#[tokio::test]
async fn entrada_triada_antes_do_envio_cancela_o_aviso_vazio() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t0 = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t0 - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t0).await.unwrap();
    sqlx::query("UPDATE entrada SET estado = 'descartada', motivo = 'spam'")
        .execute(b.pool())
        .await
        .unwrap();
    let r = aviso::reservar(&b, t0, 10).await.unwrap();
    assert_eq!(
        aviso::montar(&b, &r[0], t0).await.unwrap(),
        Montagem::Cancelar(codigo::VAZIO)
    );
    aviso::cancelar(&b, &r[0], codigo::VAZIO, t0).await.unwrap();
    assert_eq!(avisos(&b).await, de(&[("lead", "ana", "cancelado")]));
}

// ------------------------------------------------------------------ resumo da manha

#[tokio::test]
async fn resumo_so_na_janela_da_manha_uma_vez_por_dia_e_nao_sai_vazio() {
    let b = banco().await;
    ligar(&b, true).await;
    let ana = pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let resumos = |b: Banco| async move {
        avisos(&b)
            .await
            .into_iter()
            .filter(|a| a.0 == "resumo")
            .count()
    };
    // 06h59 no fuso: ainda nao
    aviso::enfileirar(&b, SETE - Duration::minutes(1))
        .await
        .unwrap();
    assert_eq!(resumos(b.clone()).await, 0);
    // 07h: um; de novo no mesmo dia, nada
    aviso::enfileirar(&b, SETE).await.unwrap();
    aviso::enfileirar(&b, SETE + Duration::hours(1))
        .await
        .unwrap();
    assert_eq!(resumos(b.clone()).await, 1);
    // sem nada a dizer: cancelado
    let r = aviso::reservar(&b, SETE, 10).await.unwrap();
    assert_eq!(r[0].tipo, TipoAviso::Resumo);
    assert_eq!(
        aviso::montar(&b, &r[0], SETE).await.unwrap(),
        Montagem::Cancelar(codigo::VAZIO)
    );
    aviso::cancelar(&b, &r[0], codigo::VAZIO, SETE)
        .await
        .unwrap();
    // outro dia, com tarefa de hoje e atrasada (datas a partir do dia real: a tarefa nao nasce no passado)
    let hoje_real = tempo::data_local(tempo::agora(), b.fuso());
    let amanha =
        time::PrimitiveDateTime::new(hoje_real + Duration::days(1), time::macros::time!(7:00))
            .assume_offset(b.fuso());
    for dia in [hoje_real, hoje_real + Duration::days(1)].map(tempo::data_texto) {
        tarefa::criar(
            &b,
            &NovaTarefa {
                titulo: "Ligar para a cliente".into(),
                dia,
                responsavel_id: Some(ana),
                ..Default::default()
            },
            &tarefa::Alcance::usuario(ana, false),
        )
        .await
        .unwrap();
    }
    aviso::enfileirar(&b, amanha).await.unwrap();
    let r = aviso::reservar(&b, amanha, 10).await.unwrap();
    match aviso::montar(&b, &r[0], amanha).await.unwrap() {
        Montagem::Enviar { mensagem, .. } => {
            assert!(
                mensagem.texto.contains("atrasadas: 1"),
                "{}",
                mensagem.texto
            );
            assert!(mensagem.texto.contains("de hoje: 1"), "{}", mensagem.texto);
            assert!(
                !mensagem.texto.contains("Ligar para a cliente"),
                "{}",
                mensagem.texto
            );
        }
        outro => panic!("{outro:?}"),
    }
}

#[tokio::test]
async fn servidor_ligado_as_21h_nao_manda_o_resumo_da_manha() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    // 11h em diante (fim da janela de 4 h) e 21h: nada
    for h in [4, 14] {
        aviso::enfileirar(&b, SETE + Duration::hours(h))
            .await
            .unwrap();
    }
    assert!(avisos(&b).await.is_empty());
    // o que ficou pendente e so' sai depois da janela e' cancelado
    aviso::enfileirar(&b, SETE + Duration::hours(3))
        .await
        .unwrap();
    let tarde = SETE + Duration::hours(4) + Duration::minutes(1);
    let r = aviso::reservar(&b, tarde, 10).await.unwrap();
    assert_eq!(
        aviso::montar(&b, &r[0], tarde).await.unwrap(),
        Montagem::Cancelar(codigo::FORA_DA_JANELA)
    );
}

// ------------------------------------------------------------------ reserva e tentativas

#[tokio::test]
async fn a_reserva_nao_entrega_o_mesmo_aviso_duas_vezes_e_volta_se_a_rodada_morreu() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t0 = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t0 - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t0).await.unwrap();
    assert_eq!(aviso::reservar(&b, t0, 10).await.unwrap().len(), 1);
    assert!(
        aviso::reservar(&b, t0, 10).await.unwrap().is_empty(),
        "ja' reservado"
    );
    // a rodada caiu sem registrar: depois do prazo da reserva, volta
    let depois = t0 + aviso::RESERVA + Duration::seconds(1);
    assert_eq!(aviso::reservar(&b, depois, 10).await.unwrap().len(), 1);
}

/// A rodada que caiu (ou enviou e nao conseguiu gravar) deixa o aviso reservado: quando a reserva vence, ele volta, mas
/// a volta gasta uma tentativa (o e-mail pode ter saido) e na quinta desiste, em vez de reenviar sem fim.
#[tokio::test]
async fn reserva_vencida_sem_resultado_gasta_tentativa_e_desiste_na_quinta() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let mut t = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t).await.unwrap();
    for n in 0..5 {
        assert_eq!(
            aviso::reservar(&b, t, 10).await.unwrap().len(),
            1,
            "reserva {n}"
        );
        t += aviso::RESERVA + Duration::seconds(1);
    }
    assert!(aviso::reservar(&b, t, 10).await.unwrap().is_empty());
    let l = aviso::listar(&b, 10).await.unwrap();
    assert_eq!(
        (l[0].estado, l[0].tentativas, l[0].codigo.as_str()),
        (EstadoAviso::Falhou, 5, codigo::SEM_RESULTADO)
    );
}

/// A rodada que demorou alem do prazo perdeu o aviso para a seguinte: o resultado dela (ou o cancelamento) nao cai na
/// reserva da outra.
#[tokio::test]
async fn so_a_dona_da_reserva_grava_o_resultado() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t).await.unwrap();
    let lenta = aviso::reservar(&b, t, 10).await.unwrap().remove(0);
    let depois = t + aviso::RESERVA + Duration::seconds(1);
    let nova = aviso::reservar(&b, depois, 10).await.unwrap().remove(0);
    assert_eq!(lenta.id, nova.id);
    assert!(
        aviso::registrar(&b, &lenta, &ok("<lenta@exemplo.com.br>"), depois)
            .await
            .is_err()
    );
    aviso::cancelar(&b, &lenta, codigo::VAZIO, depois)
        .await
        .unwrap();
    assert_eq!(avisos(&b).await, de(&[("lead", "ana", "enviando")]));
    assert_eq!(
        aviso::registrar(&b, &nova, &ok("<nova@exemplo.com.br>"), depois)
            .await
            .unwrap(),
        EstadoAviso::Enviado
    );
}

#[tokio::test]
async fn falha_espera_1_5_30_120_min_e_desiste_na_quinta_e_erro_de_configuracao_nao_conta() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let mut t = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t).await.unwrap();
    // erro de configuracao: volta em 5 min sem gastar tentativa
    let r = aviso::reservar(&b, t, 10).await.unwrap();
    let e = aviso::registrar(&b, &r[0], &falha(cod_email::AUTH, Some(535)), t)
        .await
        .unwrap();
    assert_eq!(e, EstadoAviso::Pendente);
    let lista = aviso::listar(&b, 10).await.unwrap();
    assert_eq!(lista[0].tentativas, 0);
    assert_eq!(lista[0].codigo, cod_email::AUTH);
    assert_eq!(lista[0].resposta, Some(535));
    assert_eq!(lista[0].proxima_em, tempo::texto(t + Duration::minutes(5)));
    t += Duration::minutes(5);
    for (n, espera) in [1i64, 5, 30, 120].into_iter().enumerate() {
        let r = aviso::reservar(&b, t, 10).await.unwrap();
        assert_eq!(r.len(), 1, "tentativa {}", n + 1);
        let e = aviso::registrar(&b, &r[0], &falha(cod_email::TEMPORARIO, Some(451)), t)
            .await
            .unwrap();
        assert_eq!(e, EstadoAviso::Pendente);
        let l = aviso::listar(&b, 10).await.unwrap();
        assert_eq!(l[0].tentativas, n as i64 + 1);
        assert_eq!(l[0].proxima_em, tempo::texto(t + Duration::minutes(espera)));
        // antes da hora, nao reserva
        assert!(
            aviso::reservar(&b, t + Duration::minutes(espera) - Duration::seconds(1), 10)
                .await
                .unwrap()
                .is_empty()
        );
        t += Duration::minutes(espera);
    }
    let r = aviso::reservar(&b, t, 10).await.unwrap();
    let e = aviso::registrar(&b, &r[0], &falha(cod_email::CONEXAO, None), t)
        .await
        .unwrap();
    assert_eq!(e, EstadoAviso::Falhou);
    assert_eq!(aviso::listar(&b, 10).await.unwrap()[0].tentativas, 5);
}

#[tokio::test]
async fn recusa_permanente_do_servidor_desiste_na_hora_sem_retentar() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t).await.unwrap();
    let r = aviso::reservar(&b, t, 10).await.unwrap();
    // 550: a caixa nao existe; tentar de novo daqui a 1 minuto da' a mesma resposta
    let e = aviso::registrar(&b, &r[0], &falha(cod_email::RECUSADO, Some(550)), t)
        .await
        .unwrap();
    assert_eq!(e, EstadoAviso::Falhou);
    let l = aviso::listar(&b, 10).await.unwrap();
    assert_eq!(l[0].tentativas, 1);
    assert_eq!(l[0].codigo, cod_email::RECUSADO);
    assert_eq!(l[0].resposta, Some(550));
    assert!(aviso::reservar(&b, t + Duration::days(1), 10)
        .await
        .unwrap()
        .is_empty());
    assert!(aviso::definitivo(cod_email::RECUSADO));
    assert!(!aviso::definitivo(cod_email::TEMPORARIO));
    assert!(!aviso::definitivo(cod_email::CONEXAO));
    assert!(!aviso::definitivo(cod_email::AUTH));
}

#[tokio::test]
async fn enviado_guarda_o_message_id_e_o_registro_atrasado_nao_mexe() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t).await.unwrap();
    let r = aviso::reservar(&b, t, 10).await.unwrap();
    assert_eq!(
        aviso::registrar(&b, &r[0], &ok("<x@exemplo.com.br>"), t)
            .await
            .unwrap(),
        EstadoAviso::Enviado
    );
    let id: Option<String> = sqlx::query_scalar("SELECT message_id FROM aviso_email")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(id.as_deref(), Some("<x@exemplo.com.br>"));
    // um segundo registro (rodada que achou que era dela) nao muda o enviado
    assert!(
        aviso::registrar(&b, &r[0], &falha(cod_email::CONEXAO, None), t)
            .await
            .is_err()
    );
    assert_eq!(avisos(&b).await, de(&[("lead", "ana", "enviado")]));
}

#[tokio::test]
async fn usuario_que_saiu_ou_ficou_sem_email_cancela_o_que_estava_na_fila() {
    let b = banco().await;
    ligar(&b, true).await;
    let ana = pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t).await.unwrap();
    // saiu da equipe
    sqlx::query("UPDATE usuario SET ativo = 0 WHERE id = ?")
        .bind(ana)
        .execute(b.pool())
        .await
        .unwrap();
    let r = aviso::reservar(&b, t, 10).await.unwrap();
    assert_eq!(
        aviso::montar(&b, &r[0], t).await.unwrap(),
        Montagem::Cancelar(codigo::SEM_DESTINO)
    );
    // voltou, mas sem e-mail
    sqlx::query("UPDATE usuario SET ativo = 1, email = NULL WHERE id = ?")
        .bind(ana)
        .execute(b.pool())
        .await
        .unwrap();
    assert_eq!(
        aviso::montar(&b, &r[0], t).await.unwrap(),
        Montagem::Cancelar(codigo::SEM_DESTINO)
    );
    ligar(&b, false).await;
    assert_eq!(
        aviso::montar(&b, &r[0], t).await.unwrap(),
        Montagem::Cancelar(codigo::DESLIGADO)
    );
}

#[tokio::test]
async fn expurgo_apaga_o_encerrado_com_mais_de_90_dias_e_deixa_o_pendente() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    pessoa_da_equipe(&b, "bia", Perfil::Vendedor, "bia@exemplo.com.br").await;
    let t = SETE - Duration::hours(3);
    entrada(&b, "Cliente Um", t - Duration::minutes(1)).await;
    aviso::enfileirar(&b, t).await.unwrap();
    let r = aviso::reservar(&b, t, 1).await.unwrap();
    aviso::registrar(&b, &r[0], &ok("<x@exemplo.com.br>"), t)
        .await
        .unwrap();
    assert_eq!(
        aviso::expurgar(&b, t + Duration::days(90)).await.unwrap(),
        0
    );
    assert_eq!(
        aviso::expurgar(&b, t + Duration::days(90) + Duration::minutes(1))
            .await
            .unwrap(),
        1
    );
    // o outro (pendente) fica
    assert_eq!(avisos(&b).await.len(), 1);
}

#[test]
fn todo_codigo_de_cancelamento_tem_texto() {
    use crm360_core::mensagens::{texto, Idioma};
    for c in [
        codigo::VAZIO,
        codigo::FORA_DA_JANELA,
        codigo::SEM_DESTINO,
        codigo::DESLIGADO,
        codigo::SEM_RESULTADO,
    ] {
        assert_ne!(texto(c, Idioma::PtBr), c, "{c}");
    }
    assert!(aviso::de_configuracao(cod_email::AUTH));
    assert!(aviso::de_configuracao(cod_email::TLS));
    assert!(!aviso::de_configuracao(cod_email::TEMPORARIO));
    assert!(!aviso::de_configuracao(cod_email::CONEXAO));
}

/// O relogio do servidor esteve um ano adiantado e voltou: o aviso que esperava sai, o que estava saindo volta, e o ja'
/// enviado nao segura os proximos.
#[tokio::test]
async fn relogio_que_esteve_adiantado_nao_prende_os_avisos() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t0 = SETE - Duration::hours(3);
    let adiantado = t0 + Duration::days(365);
    entrada(&b, "Cliente Um", adiantado).await;
    assert_eq!(aviso::enfileirar(&b, adiantado).await.unwrap(), 1);
    let r = aviso::reservar(&b, t0, 10).await.unwrap();
    assert_eq!(r.len(), 1, "o que esperava");
    assert!(aviso::reservar(&b, t0, 10).await.unwrap().is_empty());
    let depois = t0 + aviso::RESERVA + Duration::seconds(1);
    let r = aviso::reservar(&b, adiantado, 10).await.unwrap();
    assert_eq!(r.len(), 1);
    let r = aviso::reservar(&b, depois, 10).await.unwrap();
    assert_eq!(r.len(), 1, "o que estava saindo");
    aviso::registrar(&b, &r[0], &ok("<1@x>"), depois)
        .await
        .unwrap();
    // o enviado tem a data de criacao la' na frente
    entrada(&b, "Cliente Dois", depois).await;
    assert_eq!(aviso::enfileirar(&b, depois).await.unwrap(), 1);
}

/// O aviso cancelado sem contar, com o relogio um mes adiantado, nao deixa o seguinte contando a partir de la'.
#[tokio::test]
async fn aviso_cancelado_com_o_relogio_adiantado_nao_zera_a_contagem() {
    let b = banco().await;
    ligar(&b, true).await;
    pessoa_da_equipe(&b, "ana", Perfil::Vendedor, "ana@exemplo.com.br").await;
    let t0 = SETE - Duration::hours(3);
    let adiantado = t0 + Duration::days(30);
    entrada(&b, "Cliente Um", adiantado).await;
    assert_eq!(aviso::enfileirar(&b, adiantado).await.unwrap(), 1);
    let r = aviso::reservar(&b, adiantado, 10).await.unwrap();
    aviso::cancelar(&b, &r[0], codigo::DESLIGADO, adiantado)
        .await
        .unwrap();
    sqlx::query("DELETE FROM entrada")
        .execute(b.pool())
        .await
        .unwrap();
    entrada(&b, "Cliente Dois", t0).await;
    assert_eq!(aviso::enfileirar(&b, t0).await.unwrap(), 1);
}
