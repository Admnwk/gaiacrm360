// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Painel: o periodo e o anterior em dias da organizacao, o percentual sem base inventada e cada bloco contado ao
//! vivo, com a ficha excluida fora e a consulta que falha como erro (nunca zero).

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::painel::{self, COORTE_DIAS};
use crm360_core::{funil, negocio, pessoa};
use crm360_tipos::negocio::{NovoNegocio, Perder};
use crm360_tipos::painel::{BuscaPainel, Janela, Medida, Periodo};
use crm360_tipos::pessoa::{Estagio, PessoaEntrada};
use time::macros::{date, datetime};
use time::{Date, OffsetDateTime, UtcOffset};

/// Segunda, 30/11/2026, 12:00 em Brasilia.
const AGORA: OffsetDateTime = datetime!(2026-11-30 15:00 UTC);
const HOJE: Date = date!(2026 - 11 - 30);

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn eu() -> Autor {
    Autor::sistema()
}

fn busca(periodo: Periodo) -> BuscaPainel {
    BuscaPainel {
        periodo,
        ..Default::default()
    }
}

fn personalizado(de: &str, ate: &str) -> BuscaPainel {
    BuscaPainel {
        periodo: Periodo::Personalizado,
        de: de.into(),
        ate: ate.into(),
        ..Default::default()
    }
}

fn janela(de: &str, ate: &str, anterior_de: &str, anterior_ate: &str) -> Janela {
    Janela {
        de: de.into(),
        ate: ate.into(),
        anterior_de: anterior_de.into(),
        anterior_ate: anterior_ate.into(),
    }
}

fn campos<T: std::fmt::Debug>(r: Result<T, Erro>) -> Vec<(String, &'static str)> {
    match r {
        Err(Erro::Campos(p)) => p.into_iter().map(|p| (p.campo, p.codigo)).collect(),
        outro => panic!("esperava campos, veio {outro:?}"),
    }
}

async fn ler(b: &Banco, q: &BuscaPainel) -> crm360_tipos::painel::Painel {
    painel::ler(b, q, true, AGORA).await.expect("painel")
}

async fn usuario(b: &Banco, login: &str) -> i64 {
    b.criar_usuario_para_teste(login, true).await.unwrap()
}

async fn pessoa_com(b: &Banco, nome: &str, f: impl FnOnce(&mut PessoaEntrada)) -> i64 {
    let mut e = PessoaEntrada {
        nome: nome.into(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    f(&mut e);
    pessoa::salvar(b, None, e, &eu()).await.unwrap().id
}

async fn pessoa(b: &Banco, nome: &str) -> i64 {
    pessoa_com(b, nome, |_| {}).await
}

async fn sql(b: &Banco, comando: &str, id: i64, valor: &str) {
    sqlx::query(sqlx::AssertSqlSafe(comando.to_string()))
        .bind(valor)
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
}

/// Pessoa cadastrada no instante dado (UTC).
async fn cadastrada_em(b: &Banco, id: i64, em: &str) {
    sql(b, "UPDATE pessoa SET criado_em = ? WHERE id = ?", id, em).await;
}

async fn etapas(b: &Banco) -> Vec<i64> {
    funil::funis(b, false).await.unwrap()[0]
        .etapas
        .iter()
        .map(|e| e.id)
        .collect()
}

async fn motivos(b: &Banco) -> Vec<(i64, String)> {
    funil::motivos(b)
        .await
        .unwrap()
        .into_iter()
        .map(|m| (m.id, m.nome))
        .collect()
}

/// Negocio aberto na etapa, com o valor, o responsavel e o instante de abertura (UTC).
async fn negocio_em(
    b: &Banco,
    pessoa_id: i64,
    etapa_id: i64,
    valor: i64,
    responsavel: Option<i64>,
    criado_em: &str,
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
        criado_em,
    )
    .await;
    (g.id, g.rev)
}

async fn ganho_em(b: &Banco, (id, rev): (i64, i64), em: &str) {
    negocio::ganhar(b, id, rev, &eu()).await.unwrap();
    sql(b, "UPDATE negocio SET fechado_em = ? WHERE id = ?", id, em).await;
}

async fn perdido_em(b: &Banco, (id, rev): (i64, i64), motivo_id: i64, em: &str) {
    negocio::perder(
        b,
        id,
        &Perder {
            motivo_id,
            texto: "x".into(),
            rev,
        },
        &eu(),
    )
    .await
    .unwrap();
    sql(b, "UPDATE negocio SET fechado_em = ? WHERE id = ?", id, em).await;
}

/// Tarefa direto no banco: (dia, hora, responsavel, concluida_em).
async fn tarefa(b: &Banco, pessoa_id: i64, dia: &str, hora: &str, u: i64, feita: Option<&str>) {
    sqlx::query(
        "INSERT INTO tarefa (titulo, tipo, dia, hora, pessoa_id, responsavel_id, estado, concluida_em, criado_em,
                             atualizado_em)
         VALUES ('Ligar', 'ligacao', ?, ?, ?, ?, ?, ?, '2026-11-01T12:00:00Z', '2026-11-01T12:00:00Z')",
    )
    .bind(dia)
    .bind(hora)
    .bind(pessoa_id)
    .bind(u)
    .bind(if feita.is_some() { "feita" } else { "aberta" })
    .bind(feita)
    .execute(b.pool())
    .await
    .unwrap();
}

fn medida(atual: i64, anterior: i64, variacao: Option<i64>) -> Medida {
    Medida {
        atual,
        anterior,
        variacao,
    }
}

// ------------------------------------------------------------------ periodo

#[test]
fn janela_dos_periodos_prontos() {
    let casos = [
        (
            Periodo::Hoje,
            janela("2026-11-30", "2026-11-30", "2026-11-29", "2026-11-29"),
        ),
        (
            Periodo::Dias7,
            janela("2026-11-24", "2026-11-30", "2026-11-17", "2026-11-23"),
        ),
        (
            Periodo::Dias30,
            janela("2026-11-01", "2026-11-30", "2026-10-02", "2026-10-31"),
        ),
        (
            Periodo::Mes,
            janela("2026-11-01", "2026-11-30", "2026-10-01", "2026-10-30"),
        ),
        (
            Periodo::MesAnterior,
            janela("2026-10-01", "2026-10-31", "2026-09-01", "2026-09-30"),
        ),
    ];
    for (p, esperada) in casos {
        assert_eq!(painel::janela(&busca(p), HOJE).unwrap(), esperada, "{p:?}");
    }
}

#[test]
fn mes_compara_o_mesmo_trecho_e_corta_no_fim_do_mes() {
    let mes = |hoje| painel::janela(&busca(Periodo::Mes), hoje).unwrap();
    let anterior = |hoje| painel::janela(&busca(Periodo::MesAnterior), hoje).unwrap();
    // 31 de marco contra fevereiro: o dia 31 cai no ultimo dia de fevereiro
    assert_eq!(
        mes(date!(2026 - 03 - 31)),
        janela("2026-03-01", "2026-03-31", "2026-02-01", "2026-02-28")
    );
    // virada do ano
    assert_eq!(
        mes(date!(2026 - 01 - 10)),
        janela("2026-01-01", "2026-01-10", "2025-12-01", "2025-12-10")
    );
    assert_eq!(
        anterior(date!(2026 - 03 - 31)),
        janela("2026-02-01", "2026-02-28", "2026-01-01", "2026-01-31")
    );
    assert_eq!(
        anterior(date!(2026 - 01 - 10)),
        janela("2025-12-01", "2025-12-31", "2025-11-01", "2025-11-30")
    );
}

#[test]
fn personalizado_compara_o_mesmo_numero_de_dias_logo_antes() {
    assert_eq!(
        painel::janela(&personalizado("2026-11-01", "2026-11-10"), HOJE).unwrap(),
        janela("2026-11-01", "2026-11-10", "2026-10-22", "2026-10-31")
    );
    // 366 dias, contando os dois, ainda cabe
    assert_eq!(
        painel::janela(&personalizado("2025-11-30", "2026-11-30"), HOJE)
            .unwrap()
            .anterior_ate,
        "2025-11-29"
    );
}

#[test]
fn personalizado_errado_aponta_o_campo() {
    let erro = |de, ate| campos(painel::janela(&personalizado(de, ate), HOJE));
    assert_eq!(
        erro("2025-11-29", "2026-11-30"),
        vec![("de".to_string(), "painel.periodo_longo")]
    );
    assert_eq!(
        erro("2026-11-10", "2026-11-01"),
        vec![("ate".to_string(), "painel.periodo_invertido")]
    );
    assert_eq!(
        erro("2026-11-10", "2026-12-01"),
        vec![("ate".to_string(), "painel.periodo_futuro")]
    );
    assert_eq!(
        erro("2026-13-01", "2026-11-30"),
        vec![("de".to_string(), "painel.data_invalida")]
    );
    assert_eq!(
        erro("", ""),
        vec![
            ("de".to_string(), "geral.obrigatorio"),
            ("ate".to_string(), "geral.obrigatorio")
        ]
    );
    // datas sao so' do personalizado: no pronto, recusa em vez de ignorar
    let mut q = busca(Periodo::Dias7);
    q.ate = "2026-11-30".into();
    assert_eq!(
        campos(painel::janela(&q, HOJE)),
        vec![("ate".to_string(), "painel.datas_so_personalizado")]
    );
}

#[test]
fn variacao_sem_base_nao_inventa_percentual() {
    assert_eq!(painel::variacao(0, 0), Some(0));
    assert_eq!(painel::variacao(5, 0), None);
    assert_eq!(painel::variacao(150, 100), Some(500));
    assert_eq!(painel::variacao(50, 100), Some(-500));
    assert_eq!(painel::variacao(100, 100), Some(0));
    // arredonda o meio para longe do zero
    assert_eq!(painel::variacao(1, 3), Some(-667));
    assert_eq!(painel::variacao(2, 3), Some(-333));
    assert_eq!(
        painel::variacao(1_000_000_000_000_000, 1),
        Some(999_999_999_999_999_000)
    );
    assert_eq!(painel::proporcao(0, 0), None);
    assert_eq!(painel::proporcao(1, 3), Some(333));
    assert_eq!(painel::proporcao(2, 3), Some(667));
    assert_eq!(painel::proporcao(3, 3), Some(1000));
}

// ------------------------------------------------------------------ blocos

#[tokio::test]
async fn funil_na_ordem_com_etapa_vazia_e_parados() {
    let b = banco().await;
    let e = etapas(&b).await;
    let ana = pessoa(&b, "Ana").await;
    // "novo" tem limite de 3 dias: aberto ha' 10 dias esta parado, ha' 1 dia nao
    negocio_em(&b, ana, e[0], 1000, None, "2026-11-20T15:00:00Z").await;
    negocio_em(&b, ana, e[0], 2500, None, "2026-11-29T15:00:00Z").await;
    negocio_em(&b, ana, e[2], 700, None, "2026-11-29T15:00:00Z").await;
    let fechado = negocio_em(&b, ana, e[2], 900, None, "2026-11-29T15:00:00Z").await;
    ganho_em(&b, fechado, "2026-11-30T12:00:00Z").await;
    let p = ler(&b, &busca(Periodo::Dias30)).await;
    let linhas: Vec<(i64, i64, i64, i64)> = p
        .funil
        .etapas
        .iter()
        .map(|x| (x.etapa_id, x.abertos, x.valor_centavos, x.parados))
        .collect();
    assert_eq!(
        linhas,
        vec![
            (e[0], 2, 3500, 1),
            (e[1], 0, 0, 0),
            (e[2], 1, 700, 0),
            (e[3], 0, 0, 0)
        ]
    );
    assert!(p.funil.funil_id.is_some());
    assert!(!p.funil.etapas[0].nome.is_empty());
}

#[tokio::test]
async fn funil_pedido_que_nao_existe_e_nao_encontrado() {
    let b = banco().await;
    let mut q = busca(Periodo::Dias30);
    q.funil_id = Some(999);
    assert!(matches!(
        painel::ler(&b, &q, true, AGORA).await,
        Err(Erro::NaoEncontrado)
    ));
}

#[tokio::test]
async fn fechados_no_periodo_e_no_anterior_pelo_dia_local() {
    let b = banco().await;
    let e = etapas(&b).await;
    let m = motivos(&b).await;
    let ana = pessoa(&b, "Ana").await;
    let abre = "2026-09-01T12:00:00Z";
    // periodo: 01/11..30/11; anterior: 02/10..31/10 (Brasilia)
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 1000, None, abre).await,
        "2026-11-30T12:00:00Z",
    )
    .await;
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 3000, None, abre).await,
        "2026-11-01T03:00:00Z",
    )
    .await;
    // 01/11 02:00 UTC = 31/10 23:00 em Brasilia: e' do anterior
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 500, None, abre).await,
        "2026-11-01T02:00:00Z",
    )
    .await;
    perdido_em(
        &b,
        negocio_em(&b, ana, e[0], 800, None, abre).await,
        m[0].0,
        "2026-11-10T12:00:00Z",
    )
    .await;
    // 01/10 e' antes do anterior: nao conta
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 9999, None, abre).await,
        "2026-10-01T12:00:00Z",
    )
    .await;
    let f = ler(&b, &busca(Periodo::Dias30)).await.fechados;
    assert_eq!(f.ganhos, medida(2, 1, Some(1000)));
    assert_eq!(f.ganhos_valor, medida(4000, 500, Some(7000)));
    assert_eq!(f.perdidos, medida(1, 0, None));
    assert_eq!(f.perdidos_valor, medida(800, 0, None));
    assert_eq!(f.conversao, Some(667));
    assert_eq!(f.conversao_anterior, Some(1000));
}

#[tokio::test]
async fn sem_negocio_fechado_nao_ha_conversao() {
    let b = banco().await;
    let p = ler(&b, &busca(Periodo::Hoje)).await;
    assert_eq!(p.fechados.conversao, None);
    assert_eq!(p.fechados.ganhos, medida(0, 0, Some(0)));
    assert_eq!(p.coorte.conversao, None);
    assert!(p.coorte.madura);
}

#[tokio::test]
async fn coorte_conta_os_abertos_no_periodo_e_diz_se_ja_amadureceu() {
    let b = banco().await;
    let e = etapas(&b).await;
    let m = motivos(&b).await;
    let ana = pessoa(&b, "Ana").await;
    let no_mes = "2026-11-05T12:00:00Z";
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 1, None, no_mes).await,
        "2026-11-20T12:00:00Z",
    )
    .await;
    perdido_em(
        &b,
        negocio_em(&b, ana, e[0], 1, None, no_mes).await,
        m[0].0,
        "2026-11-21T12:00:00Z",
    )
    .await;
    negocio_em(&b, ana, e[0], 1, None, no_mes).await;
    negocio_em(&b, ana, e[0], 1, None, no_mes).await;
    // aberto antes do periodo e ganho dentro: e' do resultado, nao da coorte
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 1, None, "2026-10-15T12:00:00Z").await,
        "2026-11-20T12:00:00Z",
    )
    .await;
    let c = ler(&b, &busca(Periodo::Mes)).await.coorte;
    assert_eq!((c.criados, c.ganhos, c.perdidos, c.abertos), (4, 1, 1, 2));
    assert_eq!(c.conversao, Some(250));
    assert!(!c.madura, "ainda ha' aberto e o periodo acabou hoje");
    // o mesmo mes visto depois de COORTE_DIAS: madura
    let depois = AGORA + time::Duration::days(COORTE_DIAS);
    let q = personalizado("2026-11-01", "2026-11-30");
    let c = painel::ler(&b, &q, true, depois).await.unwrap().coorte;
    assert!(c.madura);
    // um dia antes, nao
    let c = painel::ler(&b, &q, true, depois - time::Duration::days(1))
        .await
        .unwrap()
        .coorte;
    assert!(!c.madura);
}

#[tokio::test]
async fn coorte_sem_aberto_ja_e_madura() {
    let b = banco().await;
    let e = etapas(&b).await;
    let ana = pessoa(&b, "Ana").await;
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 1, None, "2026-11-29T12:00:00Z").await,
        "2026-11-30T12:00:00Z",
    )
    .await;
    let c = ler(&b, &busca(Periodo::Dias7)).await.coorte;
    assert_eq!((c.criados, c.ganhos, c.conversao), (1, 1, Some(1000)));
    assert!(c.madura);
}

#[tokio::test]
async fn perdas_por_motivo_da_maior_para_a_menor() {
    let b = banco().await;
    let e = etapas(&b).await;
    let m = motivos(&b).await;
    let ana = pessoa(&b, "Ana").await;
    let abre = "2026-10-01T12:00:00Z";
    let dia = "2026-11-15T12:00:00Z";
    perdido_em(
        &b,
        negocio_em(&b, ana, e[0], 100, None, abre).await,
        m[0].0,
        dia,
    )
    .await;
    perdido_em(
        &b,
        negocio_em(&b, ana, e[0], 100, None, abre).await,
        m[1].0,
        dia,
    )
    .await;
    perdido_em(
        &b,
        negocio_em(&b, ana, e[0], 300, None, abre).await,
        m[1].0,
        dia,
    )
    .await;
    // fora do periodo
    perdido_em(
        &b,
        negocio_em(&b, ana, e[0], 100, None, abre).await,
        m[2].0,
        "2026-10-15T12:00:00Z",
    )
    .await;
    let p = ler(&b, &busca(Periodo::Dias30)).await.perdas;
    let linhas: Vec<(i64, &str, i64, i64)> = p
        .iter()
        .map(|x| (x.motivo_id, x.nome.as_str(), x.negocios, x.valor_centavos))
        .collect();
    assert_eq!(
        linhas,
        vec![
            (m[1].0, m[1].1.as_str(), 2, 400),
            (m[0].0, m[0].1.as_str(), 1, 100)
        ]
    );
}

#[tokio::test]
async fn tarefas_vencidas_de_hoje_e_feitas() {
    let b = banco().await;
    let u = usuario(&b, "vera").await;
    let ana = pessoa(&b, "Ana").await;
    // agora: 30/11 12:00 em Brasilia
    tarefa(&b, ana, "2026-11-29", "", u, None).await; // vencida
    tarefa(&b, ana, "2026-11-30", "09:00", u, None).await; // vencida hoje
    tarefa(&b, ana, "2026-11-30", "15:00", u, None).await; // de hoje
    tarefa(&b, ana, "2026-11-30", "", u, None).await; // de hoje (o dia todo)
    tarefa(&b, ana, "2026-12-01", "", u, None).await; // futura
                                                      // 7 dias: 24/11..30/11; anterior: 17/11..23/11
    tarefa(&b, ana, "2026-11-20", "", u, Some("2026-11-25T12:00:00Z")).await; // no periodo
    tarefa(&b, ana, "2026-11-20", "", u, Some("2026-11-24T02:00:00Z")).await; // 23/11 local: anterior
    tarefa(&b, ana, "2026-11-20", "", u, Some("2026-11-17T12:00:00Z")).await; // anterior
    tarefa(&b, ana, "2026-11-20", "", u, Some("2026-11-16T12:00:00Z")).await; // antes do anterior
    let t = ler(&b, &busca(Periodo::Dias7)).await.tarefas;
    assert_eq!((t.vencidas, t.hoje), (2, 2));
    assert_eq!(t.feitas, medida(1, 2, Some(-500)));
}

#[tokio::test]
async fn contato_por_faixa_so_de_quem_esta_ativo() {
    let b = banco().await;
    let notas = [
        ("A", Some("2026-11-29T12:00:00Z")), // 1 dia
        ("B", Some("2026-11-23T12:00:00Z")), // 7 dias
        ("C", Some("2026-11-22T12:00:00Z")), // 8 dias
        ("D", Some("2026-10-31T12:00:00Z")), // 30 dias
        ("E", Some("2026-10-30T12:00:00Z")), // 31 dias
        ("F", Some("2026-09-01T12:00:00Z")), // 90 dias
        ("G", Some("2026-08-31T12:00:00Z")), // 91 dias
        ("H", None),
    ];
    for (nome, nota) in notas {
        let id = pessoa(&b, nome).await;
        if let Some(em) = nota {
            b.registrar_nota_em_para_teste(id, em).await.unwrap();
        }
    }
    // inativo nao entra
    pessoa_com(&b, "Inativa", |e| e.estagio = Estagio::Inativo).await;
    let c = ler(&b, &busca(Periodo::Hoje)).await.contato;
    assert_eq!(
        (c.ate_7, c.de_8_a_30, c.de_31_a_90, c.mais_de_90, c.nunca),
        (2, 2, 2, 1, 1)
    );
}

#[tokio::test]
async fn origens_das_novas_com_ganhos_e_outras() {
    let b = banco().await;
    let e = etapas(&b).await;
    let mut ids = Vec::new();
    // 9 origens com 9..1 pessoas e 1 sem origem: as 8 maiores, depois as outras somadas
    for (i, origem) in ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
        .iter()
        .enumerate()
    {
        for k in 0..(9 - i) {
            let id = pessoa_com(&b, &format!("P {origem} {k}"), |x| {
                x.origem = (*origem).into()
            })
            .await;
            cadastrada_em(&b, id, "2026-11-10T12:00:00Z").await;
            ids.push(id);
        }
    }
    let sem = pessoa(&b, "Sem origem").await;
    cadastrada_em(&b, sem, "2026-11-10T12:00:00Z").await;
    // cadastrada antes do periodo: nao e' nova, mas o ganho dela conta na origem
    let velha = pessoa_com(&b, "Velha", |x| x.origem = "b".into()).await;
    cadastrada_em(&b, velha, "2026-01-10T12:00:00Z").await;
    ganho_em(
        &b,
        negocio_em(&b, velha, e[0], 1, None, "2026-11-01T12:00:00Z").await,
        "2026-11-20T12:00:00Z",
    )
    .await;
    let o = ler(&b, &busca(Periodo::Dias30)).await.origens;
    let linhas: Vec<(&str, bool, i64, i64)> = o
        .iter()
        .map(|x| (x.origem.as_str(), x.outras, x.novas, x.ganhos))
        .collect();
    assert_eq!(
        linhas,
        vec![
            ("a", false, 9, 0),
            ("b", false, 8, 1),
            ("c", false, 7, 0),
            ("d", false, 6, 0),
            ("e", false, 5, 0),
            ("f", false, 4, 0),
            ("g", false, 3, 0),
            ("h", false, 2, 0),
            ("", true, 2, 0),
        ]
    );
}

#[tokio::test]
async fn novas_por_dia_e_por_semana() {
    let b = banco().await;
    for (nome, em) in [
        ("A", "2026-11-30T12:00:00Z"),
        ("B", "2026-11-30T13:00:00Z"),
        ("C", "2026-11-28T12:00:00Z"),
        ("D", "2026-11-23T12:00:00Z"), // fora dos 7 dias, dentro do anterior
        ("E", "2026-10-15T12:00:00Z"),
    ] {
        let id = pessoa(&b, nome).await;
        cadastrada_em(&b, id, em).await;
    }
    let n = ler(&b, &busca(Periodo::Dias7)).await.novas;
    assert_eq!(n.total, medida(3, 1, Some(2000)));
    assert!(!n.por_semana);
    let serie: Vec<(&str, i64)> = n.serie.iter().map(|p| (p.dia.as_str(), p.valor)).collect();
    assert_eq!(
        serie,
        vec![
            ("2026-11-24", 0),
            ("2026-11-25", 0),
            ("2026-11-26", 0),
            ("2026-11-27", 0),
            ("2026-11-28", 1),
            ("2026-11-29", 0),
            ("2026-11-30", 2)
        ]
    );
    // 32 dias: por semana, a ultima mais curta
    let n = ler(&b, &personalizado("2026-10-30", "2026-11-30"))
        .await
        .novas;
    assert!(n.por_semana);
    let serie: Vec<(&str, i64)> = n.serie.iter().map(|p| (p.dia.as_str(), p.valor)).collect();
    assert_eq!(
        serie,
        vec![
            ("2026-10-30", 0),
            ("2026-11-06", 0),
            ("2026-11-13", 0),
            ("2026-11-20", 1),
            ("2026-11-27", 3)
        ]
    );
    // 31 dias ainda e' por dia
    let n = ler(&b, &personalizado("2026-10-31", "2026-11-30"))
        .await
        .novas;
    assert!(!n.por_semana);
    assert_eq!(n.serie.len(), 31);
}

#[tokio::test]
async fn equipe_so_para_quem_compara_e_com_os_sem_responsavel() {
    let b = banco().await;
    let e = etapas(&b).await;
    let m = motivos(&b).await;
    let vera = usuario(&b, "vera").await;
    let rui = usuario(&b, "rui").await;
    let ana = pessoa(&b, "Ana").await;
    let abre = "2026-11-02T12:00:00Z";
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 500, Some(vera), abre).await,
        "2026-11-20T12:00:00Z",
    )
    .await;
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 900, Some(rui), abre).await,
        "2026-11-20T12:00:00Z",
    )
    .await;
    perdido_em(
        &b,
        negocio_em(&b, ana, e[0], 1, Some(rui), abre).await,
        m[0].0,
        "2026-11-21T12:00:00Z",
    )
    .await;
    negocio_em(&b, ana, e[0], 1, Some(vera), abre).await;
    negocio_em(&b, ana, e[0], 1, None, abre).await;
    tarefa(&b, ana, "2026-11-20", "", vera, None).await;
    let p = ler(&b, &busca(Periodo::Dias30)).await;
    assert!(p.equipe_visivel);
    let linhas: Vec<(Option<i64>, i64, i64, i64, i64, i64)> = p
        .equipe
        .iter()
        .map(|x| {
            (
                x.usuario_id,
                x.abertos,
                x.ganhos,
                x.ganhos_valor,
                x.perdidos,
                x.tarefas_vencidas,
            )
        })
        .collect();
    assert_eq!(
        linhas,
        vec![
            (Some(rui), 0, 1, 900, 1, 0),
            (Some(vera), 1, 1, 500, 0, 1),
            (None, 1, 0, 0, 0, 0)
        ]
    );
    assert_eq!(p.equipe[0].nome, "rui");
    let sem = painel::ler(&b, &busca(Periodo::Dias30), false, AGORA)
        .await
        .unwrap();
    assert!(!sem.equipe_visivel);
    assert!(sem.equipe.is_empty());
    // o resto do painel e' o mesmo
    assert_eq!(sem.fechados, p.fechados);
}

#[tokio::test]
async fn equipe_sem_quem_so_consulta_a_menos_que_tenha_numero() {
    let b = banco().await;
    let e = etapas(&b).await;
    let vera = usuario(&b, "vera").await;
    let paula = usuario(&b, "paula").await;
    let saiu = usuario(&b, "saiu").await;
    sql(
        &b,
        "UPDATE usuario SET perfil = ? WHERE id = ?",
        paula,
        "consulta",
    )
    .await;
    let ana = pessoa(&b, "Ana").await;
    // quem saiu da empresa ainda tem negocio aberto: aparece, com o nome
    negocio_em(&b, ana, e[0], 1, Some(saiu), "2026-11-02T12:00:00Z").await;
    sqlx::query("UPDATE usuario SET ativo = 0 WHERE id = ?")
        .bind(saiu)
        .execute(b.pool())
        .await
        .unwrap();
    let ids = |p: &crm360_tipos::painel::Painel| -> Vec<(Option<i64>, String)> {
        p.equipe
            .iter()
            .map(|m| (m.usuario_id, m.nome.clone()))
            .collect()
    };
    let p = ler(&b, &busca(Periodo::Dias30)).await;
    assert_eq!(
        ids(&p),
        vec![(Some(saiu), "saiu".into()), (Some(vera), "vera".into())]
    );
    // a consulta com um negocio entra
    negocio_em(&b, ana, e[0], 1, Some(paula), "2026-11-02T12:00:00Z").await;
    let p = ler(&b, &busca(Periodo::Dias30)).await;
    assert!(
        ids(&p).contains(&(Some(paula), "paula".into())),
        "{:?}",
        ids(&p)
    );
}

#[tokio::test]
async fn responsavel_filtra_todos_os_blocos() {
    let b = banco().await;
    let e = etapas(&b).await;
    let vera = usuario(&b, "vera").await;
    let rui = usuario(&b, "rui").await;
    let da_vera = pessoa_com(&b, "Da Vera", |x| {
        x.responsavel_id = Some(vera);
        x.origem = "site".into();
    })
    .await;
    let do_rui = pessoa_com(&b, "Do Rui", |x| x.responsavel_id = Some(rui)).await;
    cadastrada_em(&b, da_vera, "2026-11-30T12:00:00Z").await;
    cadastrada_em(&b, do_rui, "2026-11-30T12:00:00Z").await;
    negocio_em(&b, da_vera, e[0], 10, Some(vera), "2026-11-30T12:00:00Z").await;
    negocio_em(&b, do_rui, e[0], 20, Some(rui), "2026-11-30T12:00:00Z").await;
    ganho_em(
        &b,
        negocio_em(&b, do_rui, e[0], 30, Some(rui), "2026-11-30T12:00:00Z").await,
        "2026-11-30T13:00:00Z",
    )
    .await;
    tarefa(&b, do_rui, "2026-11-29", "", rui, None).await;
    tarefa(&b, da_vera, "2026-11-30", "", vera, None).await;
    let mut q = busca(Periodo::Hoje);
    q.responsavel_id = Some(vera);
    let p = ler(&b, &q).await;
    assert_eq!(
        (p.funil.etapas[0].abertos, p.funil.etapas[0].valor_centavos),
        (1, 10)
    );
    assert_eq!(p.fechados.ganhos.atual, 0);
    assert_eq!(p.coorte.criados, 1);
    assert_eq!((p.tarefas.vencidas, p.tarefas.hoje), (0, 1));
    assert_eq!(p.novas.total.atual, 1);
    assert_eq!(p.contato.nunca, 1);
    assert_eq!(p.origens.len(), 1);
    assert_eq!(p.origens[0].origem, "site");
    let ids: Vec<Option<i64>> = p.equipe.iter().map(|x| x.usuario_id).collect();
    assert_eq!(ids, vec![Some(vera)]);
}

#[tokio::test]
async fn ficha_excluida_nao_conta_em_nada() {
    let b = banco().await;
    let e = etapas(&b).await;
    let u = usuario(&b, "vera").await;
    let ana = pessoa(&b, "Ana").await;
    cadastrada_em(&b, ana, "2026-11-30T12:00:00Z").await;
    negocio_em(&b, ana, e[0], 10, None, "2026-11-30T12:00:00Z").await;
    ganho_em(
        &b,
        negocio_em(&b, ana, e[0], 10, None, "2026-11-30T12:00:00Z").await,
        "2026-11-30T13:00:00Z",
    )
    .await;
    tarefa(&b, ana, "2026-11-29", "", u, None).await;
    sql(
        &b,
        "UPDATE pessoa SET excluido_em = ? WHERE id = ?",
        ana,
        "2026-11-30T14:00:00Z",
    )
    .await;
    let p = ler(&b, &busca(Periodo::Hoje)).await;
    assert_eq!(p.funil.etapas[0].abertos, 0);
    assert_eq!(p.fechados.ganhos.atual, 0);
    assert_eq!(p.coorte.criados, 0);
    assert_eq!(p.tarefas.vencidas, 0);
    assert_eq!(p.novas.total.atual, 0);
    assert_eq!(p.contato.nunca, 0);
    assert!(p.origens.is_empty());
    assert!(p
        .equipe
        .iter()
        .all(|m| m.abertos == 0 && m.ganhos == 0 && m.tarefas_vencidas == 0));
}

#[tokio::test]
async fn negocio_excluido_nao_conta() {
    let b = banco().await;
    let e = etapas(&b).await;
    let ana = pessoa(&b, "Ana").await;
    let (id, _) = negocio_em(&b, ana, e[0], 10, None, "2026-11-30T12:00:00Z").await;
    sql(
        &b,
        "UPDATE negocio SET excluido_em = ? WHERE id = ?",
        id,
        "2026-11-30T14:00:00Z",
    )
    .await;
    let p = ler(&b, &busca(Periodo::Hoje)).await;
    assert_eq!(p.funil.etapas[0].abertos, 0);
    assert_eq!(p.coorte.criados, 0);
}

#[tokio::test]
async fn consulta_que_falha_e_erro_e_nunca_zero() {
    let b = banco().await;
    sqlx::query("ALTER TABLE tarefa RENAME TO tarefa_fora")
        .execute(b.pool())
        .await
        .unwrap();
    assert!(matches!(
        painel::ler(&b, &busca(Periodo::Dias30), true, AGORA).await,
        Err(Erro::Interno(_))
    ));
}

#[tokio::test]
async fn periodo_errado_nao_consulta() {
    let b = banco().await;
    assert_eq!(
        campos(painel::ler(&b, &personalizado("2026-11-10", "2026-11-01"), true, AGORA).await),
        vec![("ate".to_string(), "painel.periodo_invertido")]
    );
}

#[tokio::test]
async fn hoje_e_o_dia_do_fuso_da_organizacao() {
    // 01/12 01:00 UTC ainda e' 30/11 em Brasilia
    let b = banco().await;
    let p = painel::ler(
        &b,
        &busca(Periodo::Hoje),
        true,
        datetime!(2026-12-01 01:00 UTC),
    )
    .await
    .unwrap();
    assert_eq!(p.janela.de, "2026-11-30");
    let b = banco().await.com_fuso(UtcOffset::UTC);
    let p = painel::ler(
        &b,
        &busca(Periodo::Hoje),
        true,
        datetime!(2026-12-01 01:00 UTC),
    )
    .await
    .unwrap();
    assert_eq!(p.janela.de, "2026-12-01");
}
