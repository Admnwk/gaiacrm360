// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O fuso da organizacao: parametro gravado, que vale na hora e na proxima abertura.

mod apoio;

use apoio::{contar, em_arquivo, passaram, simultaneo};
use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::{fuso, tempo};
use crm360_tipos::fuso::{FusoDaOrganizacao, FUSOS};
use time::macros::{date, datetime};
use time::UtcOffset;

fn pedido(minutos: i32, rev: i64) -> FusoDaOrganizacao {
    FusoDaOrganizacao { minutos, rev }
}

#[tokio::test]
async fn o_fuso_vale_na_hora_em_toda_copia_do_banco() {
    let b = Banco::em_memoria().await.unwrap();
    let outra = b.clone();
    assert_eq!(fuso::ler(&b).await.unwrap(), pedido(-180, 0));
    // 0h30 em Brasilia, 23h30 da vespera no Amazonas
    let agora = datetime!(2026-03-10 03:30 UTC);
    assert_eq!(
        tempo::data_local(agora, outra.fuso()),
        date!(2026 - 03 - 10)
    );
    let g = fuso::salvar(&b, pedido(-240, 0), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(fuso::ler(&b).await.unwrap(), g);
    assert_eq!(
        tempo::data_local(agora, outra.fuso()),
        date!(2026 - 03 - 09)
    );
    let sql = "SELECT count(*) FROM evento WHERE tipo = 'fuso.mudou' AND dados LIKE '%-240%'";
    assert_eq!(contar(&b, sql).await, 1);
}

#[tokio::test]
async fn so_os_fusos_da_lista_e_a_revisao_velha_nao_passa() {
    let b = Banco::em_memoria().await.unwrap();
    for ruim in [0, 180, -181, -360, i32::MIN] {
        let r = fuso::salvar(&b, pedido(ruim, 0), &Autor::sistema()).await;
        let Err(Erro::Campos(p)) = r else {
            panic!("{ruim}: {r:?}")
        };
        assert_eq!(
            (p[0].campo.as_str(), p[0].codigo),
            ("minutos", "fuso.invalido")
        );
    }
    let mut rev = 0;
    for m in FUSOS {
        rev = fuso::salvar(&b, pedido(m, rev), &Autor::sistema())
            .await
            .unwrap()
            .rev;
        assert_eq!(i32::from(b.fuso().whole_minutes()), m);
    }
    let r = fuso::salvar(&b, pedido(-240, 0), &Autor::sistema()).await;
    assert!(matches!(r, Err(Erro::Conflito("geral.conflito"))), "{r:?}");
    assert_eq!(b.fuso().whole_hours(), -5, "a recusada nao troca nada");
}

#[tokio::test]
async fn dois_ao_mesmo_tempo_so_um_grava_e_o_que_vale_e_o_gravado() {
    let (_p, b, _) = em_arquivo("fuso-dois").await;
    let r = simultaneo(8, |i| {
        let b = b.clone();
        let m = FUSOS[i % FUSOS.len()];
        async move { fuso::salvar(&b, pedido(m, 0), &Autor::sistema()).await }
    })
    .await;
    assert_eq!(passaram(&r), 1);
    let gravado = fuso::ler(&b).await.unwrap().minutos;
    assert_eq!(i32::from(b.fuso().whole_minutes()), gravado);
}

#[tokio::test]
async fn o_gravado_vale_ao_abrir_de_novo_e_o_ilegivel_se_conserta_pela_tela() {
    let (pasta, b, chave) = em_arquivo("fuso-abrir").await;
    let arquivo = pasta.arq("crm.db");
    fuso::salvar(&b, pedido(-300, 0), &Autor::sistema())
        .await
        .unwrap();
    b.fechar().await;
    let b = Banco::abrir_cifrado(&arquivo, &chave).await.unwrap();
    assert_eq!(b.fuso(), UtcOffset::from_hms(-5, 0, 0).unwrap());
    for estragado in ["{\"minutos\":\"x\"}", "{\"minutos\":7}"] {
        sqlx::query("UPDATE configuracao SET valor = ? WHERE chave = 'fuso'")
            .bind(estragado)
            .execute(b.pool())
            .await
            .unwrap();
        let r = fuso::ler(&b).await;
        assert!(
            matches!(r, Err(Erro::Conflito("configuracao.ilegivel"))),
            "{r:?}"
        );
    }
    b.fechar().await;
    // abre com o de Brasilia, e gravar por cima e' o conserto
    let b = Banco::abrir_cifrado(&arquivo, &chave).await.unwrap();
    assert_eq!(b.fuso().whole_hours(), -3);
    fuso::salvar(&b, pedido(-240, 0), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(b.fuso().whole_hours(), -4);
}
