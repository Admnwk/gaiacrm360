// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A foto diaria do funil: a de hoje e' o bloco do funil do painel (mesma conta), o dia sem foto e' "sem foto" (nunca
//! zero), a foto do dia que corre se refaz, e cada dia e' o da organizacao.

use crm360_core::banco::Banco;
use crm360_core::evento::Autor;
use crm360_core::painel;
use crm360_core::{funil, negocio, pessoa};
use crm360_tipos::negocio::{NovoFunil, NovoNegocio};
use crm360_tipos::painel::{BuscaPainel, FotoFunil, Painel, Periodo, PontoFunil};
use crm360_tipos::pessoa::PessoaEntrada;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};

/// Segunda, 30/11/2026, 12:00 em Brasilia.
const AGORA: OffsetDateTime = datetime!(2026-11-30 15:00 UTC);

fn eu() -> Autor {
    Autor::sistema()
}

async fn sql(b: &Banco, comando: &str, id: i64, valor: &str) {
    sqlx::query(sqlx::AssertSqlSafe(comando.to_string()))
        .bind(valor)
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
}

async fn pessoa(b: &Banco, nome: &str) -> i64 {
    let e = PessoaEntrada {
        nome: nome.into(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &eu()).await.unwrap().id
}

/// Negocio aberto na etapa desde o instante dado (UTC): (id, rev).
async fn negocio_em(
    b: &Banco,
    pessoa_id: i64,
    etapa_id: i64,
    valor: i64,
    responsavel: Option<i64>,
    desde: &str,
) -> (i64, i64) {
    let g = negocio::criar(
        b,
        &NovoNegocio {
            pessoa_id,
            titulo: "Proposta".into(),
            valor_centavos: valor,
            etapa_id: Some(etapa_id),
            responsavel_id: responsavel,
            ..Default::default()
        },
        &eu(),
    )
    .await
    .unwrap();
    sql(
        b,
        "UPDATE negocio SET criado_em = ?1, etapa_desde = ?1 WHERE id = ?2",
        g.id,
        desde,
    )
    .await;
    (g.id, g.rev)
}

struct Cena {
    b: Banco,
    vera: i64,
    sem_responsavel: (i64, i64),
    outro_funil: i64,
}

/// Funil padrao: na 1a etapa (parado depois de 5 dias) um negocio da Vera desde 20/11, R$ 10,00; na 2a um sem
/// responsavel desde 28/11, R$ 25,00. Fora da conta: um ganho, um de ficha excluida, um excluido. Outro funil com um
/// aberto de R$ 99,00.
async fn cena() -> Cena {
    let b = Banco::em_memoria().await.unwrap();
    let vera = b.criar_usuario_para_teste("vera", true).await.unwrap();
    let e: Vec<i64> = funil::funis(&b, false).await.unwrap()[0]
        .etapas
        .iter()
        .map(|e| e.id)
        .collect();
    sqlx::query("UPDATE etapa SET dias_parado = 5 WHERE id = ?")
        .bind(e[0])
        .execute(b.pool())
        .await
        .unwrap();
    let ana = pessoa(&b, "Ana").await;
    negocio_em(&b, ana, e[0], 1000, Some(vera), "2026-11-20T12:00:00Z").await;
    let sem_responsavel = negocio_em(&b, ana, e[1], 2500, None, "2026-11-28T12:00:00Z").await;
    let (g, rev) = negocio_em(&b, ana, e[0], 4000, Some(vera), "2026-11-02T12:00:00Z").await;
    negocio::ganhar(&b, g, rev, &eu()).await.unwrap();
    let (x, rev) = negocio_em(&b, ana, e[0], 700, Some(vera), "2026-11-02T12:00:00Z").await;
    negocio::excluir(&b, x, rev, &eu()).await.unwrap();
    let rui = pessoa(&b, "Rui").await;
    negocio_em(&b, rui, e[0], 300, Some(vera), "2026-11-02T12:00:00Z").await;
    sql(
        &b,
        "UPDATE pessoa SET excluido_em = ? WHERE id = ?",
        rui,
        "2026-11-29T12:00:00Z",
    )
    .await;
    let outro_funil = funil::criar_funil(
        &b,
        &NovoFunil {
            nome: "Parcerias".into(),
            etapas: vec!["Conversa".into()],
        },
        &eu(),
    )
    .await
    .unwrap();
    let f2 = funil::funis(&b, false)
        .await
        .unwrap()
        .into_iter()
        .find(|f| f.id == outro_funil)
        .unwrap()
        .etapas[0]
        .id;
    negocio_em(&b, ana, f2, 9900, None, "2026-11-02T12:00:00Z").await;
    Cena {
        b,
        vera,
        sem_responsavel,
        outro_funil,
    }
}

async fn ler_em(b: &Banco, q: BuscaPainel, agora: OffsetDateTime) -> Painel {
    painel::ler(b, &q, true, agora).await.unwrap()
}

async fn ler(b: &Banco, q: BuscaPainel) -> Painel {
    ler_em(b, q, AGORA).await
}

fn dias(de: &str, ate: &str, funil_id: Option<i64>, responsavel_id: Option<i64>) -> BuscaPainel {
    BuscaPainel {
        periodo: Periodo::Personalizado,
        de: de.into(),
        ate: ate.into(),
        funil_id,
        responsavel_id,
    }
}

/// O dia 30/11 lido no dia seguinte: o que ficou guardado na foto.
async fn guardado(
    b: &Banco,
    funil_id: Option<i64>,
    responsavel_id: Option<i64>,
) -> Option<FotoFunil> {
    let p = ler_em(
        b,
        dias("2026-11-30", "2026-11-30", funil_id, responsavel_id),
        AGORA + Duration::days(1),
    )
    .await;
    assert_eq!(p.historico.len(), 1);
    p.historico[0].foto
}

fn hoje(responsavel_id: Option<i64>) -> BuscaPainel {
    BuscaPainel {
        periodo: Periodo::Hoje,
        responsavel_id,
        ..Default::default()
    }
}

fn foto(abertos: i64, valor_centavos: i64, parados: i64) -> Option<FotoFunil> {
    Some(FotoFunil {
        abertos,
        valor_centavos,
        parados,
    })
}

fn soma(p: &Painel) -> Option<FotoFunil> {
    let e = &p.funil.etapas;
    foto(
        e.iter().map(|x| x.abertos).sum(),
        e.iter().map(|x| x.valor_centavos).sum(),
        e.iter().map(|x| x.parados).sum(),
    )
}

fn ponto(dia: &str, foto: Option<FotoFunil>) -> PontoFunil {
    PontoFunil {
        dia: dia.into(),
        foto,
    }
}

#[tokio::test]
async fn a_foto_guardada_e_o_funil_do_painel_naquele_dia() {
    let c = cena().await;
    assert_eq!(painel::fotografar(&c.b, AGORA).await.unwrap(), "2026-11-30");
    for r in [None, Some(c.vera)] {
        let naquele_dia = ler(&c.b, hoje(r)).await;
        assert_eq!(
            guardado(&c.b, None, r).await,
            soma(&naquele_dia),
            "responsavel {r:?}"
        );
    }
    // e o numero esperado, para a conferencia acima nao passar com os dois lados vazios
    assert_eq!(guardado(&c.b, None, None).await, foto(2, 3500, 1));
    assert_eq!(guardado(&c.b, None, Some(c.vera)).await, foto(1, 1000, 1));
    // negocio que sobrou numa etapa arquivada (reaberto, por exemplo) fica fora dos dois lados
    sqlx::query(
        "UPDATE etapa SET arquivada_em = '2026-11-30T14:00:00Z' WHERE id = (SELECT etapa_id FROM negocio WHERE id = ?)",
    )
    .bind(c.sem_responsavel.0)
    .execute(c.b.pool())
    .await
    .unwrap();
    painel::fotografar(&c.b, AGORA).await.unwrap();
    let naquele_dia = ler(&c.b, hoje(None)).await;
    assert_eq!(guardado(&c.b, None, None).await, soma(&naquele_dia));
    assert_eq!(guardado(&c.b, None, None).await, foto(1, 1000, 1));
}

#[tokio::test]
async fn o_dia_que_corre_e_o_funil_de_agora_mesmo_com_foto_velha() {
    let c = cena().await;
    // sem foto nenhuma: hoje ja' aparece
    let p = ler(&c.b, hoje(None)).await;
    assert_eq!(p.historico, [ponto("2026-11-30", foto(2, 3500, 1))]);
    assert_eq!(p.historico[0].foto, soma(&p));
    // a foto das 12:00 ficou para tras: o ganho depois dela ja' conta hoje
    painel::fotografar(&c.b, AGORA).await.unwrap();
    let (id, rev) = c.sem_responsavel;
    negocio::ganhar(&c.b, id, rev, &eu()).await.unwrap();
    let p = ler(&c.b, hoje(None)).await;
    assert_eq!(p.historico, [ponto("2026-11-30", foto(1, 1000, 1))]);
    assert_eq!(p.historico[0].foto, soma(&p));
}

#[tokio::test]
async fn dia_que_passou_sem_foto_e_sem_foto_e_o_parado_e_o_do_dia_da_foto() {
    let c = cena().await;
    // 25/11: o da Vera esta' ha' 5 dias na etapa (limite 5): ainda nao parado (parado e' passar do limite)
    painel::fotografar(&c.b, datetime!(2026-11-25 15:00 UTC))
        .await
        .unwrap();
    let p = ler(&c.b, dias("2026-11-23", "2026-11-30", None, None)).await;
    assert_eq!(
        p.historico,
        [
            ponto("2026-11-23", None),
            ponto("2026-11-24", None),
            ponto("2026-11-25", foto(2, 3500, 0)),
            ponto("2026-11-26", None),
            ponto("2026-11-27", None),
            ponto("2026-11-28", None),
            ponto("2026-11-29", None),
            ponto("2026-11-30", foto(2, 3500, 1)),
        ]
    );
    // periodo que acaba antes de hoje: so' fotos
    let p = ler(&c.b, dias("2026-11-24", "2026-11-25", None, None)).await;
    assert_eq!(
        p.historico,
        [
            ponto("2026-11-24", None),
            ponto("2026-11-25", foto(2, 3500, 0))
        ]
    );
}

#[tokio::test]
async fn funil_vazio_na_foto_e_zero_e_nao_sem_foto() {
    let b = Banco::em_memoria().await.unwrap();
    painel::fotografar(&b, AGORA).await.unwrap();
    let p = ler_em(
        &b,
        dias("2026-11-29", "2026-11-30", None, None),
        AGORA + Duration::days(1),
    )
    .await;
    assert_eq!(
        p.historico,
        [
            ponto("2026-11-29", None),
            ponto("2026-11-30", foto(0, 0, 0))
        ]
    );
}

#[tokio::test]
async fn a_foto_do_dia_que_corre_se_refaz_sem_duplicar() {
    let c = cena().await;
    painel::fotografar(&c.b, AGORA).await.unwrap();
    let (id, rev) = c.sem_responsavel;
    negocio::ganhar(&c.b, id, rev, &eu()).await.unwrap();
    painel::fotografar(&c.b, AGORA + Duration::minutes(10))
        .await
        .unwrap();
    assert_eq!(guardado(&c.b, None, None).await, foto(1, 1000, 1));
    let (fotos, tirada): (i64, String) =
        sqlx::query_as("SELECT COUNT(*), MAX(tirada_em) FROM painel_foto")
            .fetch_one(c.b.pool())
            .await
            .unwrap();
    assert_eq!((fotos, tirada.as_str()), (1, "2026-11-30T15:10:00Z"));
}

#[tokio::test]
async fn o_dia_da_foto_e_o_da_organizacao() {
    let c = cena().await;
    // 01/12 02:30 UTC = 30/11 23:30 em Brasilia
    let dia = painel::fotografar(&c.b, datetime!(2026-12-01 02:30 UTC))
        .await
        .unwrap();
    assert_eq!(dia, "2026-11-30");
    let dias: Vec<String> = sqlx::query_scalar("SELECT dia FROM painel_foto")
        .fetch_all(c.b.pool())
        .await
        .unwrap();
    assert_eq!(dias, ["2026-11-30"]);
}

#[tokio::test]
async fn cada_funil_tem_o_seu_historico() {
    let c = cena().await;
    painel::fotografar(&c.b, AGORA).await.unwrap();
    assert_eq!(
        guardado(&c.b, Some(c.outro_funil), None).await,
        foto(1, 9900, 0)
    );
    // a Vera nao tem negocio no outro funil: zero na foto, nao "sem foto"
    assert_eq!(
        guardado(&c.b, Some(c.outro_funil), Some(c.vera)).await,
        foto(0, 0, 0)
    );
}

#[tokio::test]
async fn dois_responsaveis_na_mesma_etapa_ficam_separados_na_foto() {
    let b = Banco::em_memoria().await.unwrap();
    let vera = b.criar_usuario_para_teste("vera", true).await.unwrap();
    let joao = b.criar_usuario_para_teste("joao", true).await.unwrap();
    let etapa = funil::funis(&b, false).await.unwrap()[0].etapas[0].id;
    let ana = pessoa(&b, "Ana").await;
    negocio_em(&b, ana, etapa, 100, Some(vera), "2026-11-29T12:00:00Z").await;
    negocio_em(&b, ana, etapa, 200, Some(joao), "2026-11-29T12:00:00Z").await;
    negocio_em(&b, ana, etapa, 400, None, "2026-11-29T12:00:00Z").await;
    painel::fotografar(&b, AGORA).await.unwrap();
    assert_eq!(guardado(&b, None, Some(vera)).await, foto(1, 100, 0));
    assert_eq!(guardado(&b, None, Some(joao)).await, foto(1, 200, 0));
    assert_eq!(guardado(&b, None, None).await, foto(3, 700, 0));
}
