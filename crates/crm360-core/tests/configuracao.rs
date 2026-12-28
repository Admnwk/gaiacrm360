// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Duas pessoas na mesma tela de configuracao: quem salva por ultimo com a leitura velha recebe o conflito, e o que a
//! outra gravou fica. Vale para as seis configuracoes que a tela muda.

mod apoio;

use apoio::{contar, em_arquivo, passaram, simultaneo};
use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::{backup, consulta, email, incidente, rede, titular};
use crm360_tipos::consulta::ConfigConsulta;
use crm360_tipos::email::SalvaEmail;
use crm360_tipos::incidente::ConfigIncidente;
use crm360_tipos::rede::ConfigRede;
use crm360_tipos::titular::PrazoTitular;

fn conflito<T: std::fmt::Debug>(r: Result<T, Erro>) {
    assert!(matches!(r, Err(Erro::Conflito("geral.conflito"))), "{r:?}");
}

async fn banco() -> Banco {
    Banco::em_memoria().await.unwrap()
}

#[tokio::test]
async fn controlador_a_leitura_velha_nao_apaga_o_pequeno_porte_da_outra() {
    let b = banco().await;
    let eu = Autor::sistema();
    let lida = incidente::config(&b).await.unwrap();
    assert_eq!(lida.rev, 0, "ninguem gravou ainda");
    let ana = ConfigIncidente {
        pequeno_porte: true,
        ..lida.clone()
    };
    let gravada = incidente::salvar_config(&b, &ana, &eu).await.unwrap();
    assert_ne!(gravada.rev, 0);
    let bia = ConfigIncidente {
        controlador: "Loja da Bia".into(),
        ..lida
    };
    conflito(incidente::salvar_config(&b, &bia, &eu).await);
    let agora = incidente::config(&b).await.unwrap();
    assert_eq!(agora, gravada);
    // com a revisao que voltou da gravacao, a segunda mudanca entra
    let bia = ConfigIncidente {
        controlador: "Loja da Bia".into(),
        ..agora
    };
    let g = incidente::salvar_config(&b, &bia, &eu).await.unwrap();
    assert!(g.pequeno_porte && g.controlador == "Loja da Bia");
}

#[tokio::test]
async fn consulta_email_rede_prazo_e_regra_do_backup_recusam_a_leitura_velha() {
    let b = banco().await;
    let eu = Autor::sistema();
    let c = ConfigConsulta {
        ativa: true,
        ..consulta::config(&b).await.unwrap()
    };
    let g = consulta::salvar_config(&b, &c, &eu).await.unwrap();
    conflito(consulta::salvar_config(&b, &c, &eu).await);
    consulta::salvar_config(&b, &g, &eu).await.unwrap();

    let e = SalvaEmail {
        servidor: "smtp.exemplo.com.br".into(),
        ..Default::default()
    };
    let g = email::salvar_config(&b, &e, &eu).await.unwrap();
    assert_eq!(g.rev, email::config(&b).await.unwrap().rev);
    conflito(email::salvar_config(&b, &e, &eu).await);
    email::salvar_config(&b, &SalvaEmail { rev: g.rev, ..e }, &eu)
        .await
        .unwrap();

    let r = ConfigRede {
        ligado: true,
        ..rede::config(&b).await.unwrap()
    };
    let g = rede::salvar_config(&b, &r, &eu).await.unwrap();
    conflito(rede::salvar_config(&b, &r, &eu).await);
    rede::salvar_config(&b, &g, &eu).await.unwrap();

    let p = PrazoTitular {
        dias: 10,
        ..titular::prazo(&b).await.unwrap()
    };
    titular::salvar_prazo(&b, p, &eu).await.unwrap();
    conflito(titular::salvar_prazo(&b, PrazoTitular { dias: 5, ..p }, &eu).await);
    assert_eq!(titular::prazo(&b).await.unwrap().dias, 10);

    let u = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let (p, rev) = backup::politica_com_rev(&b).await.unwrap();
    let p = backup::Politica { diarios: 30, ..p };
    backup::salvar_politica(&b, &p, rev, u).await.unwrap();
    let outra = backup::Politica { diarios: 3, ..p };
    conflito(backup::salvar_politica(&b, &outra, rev, u).await);
    assert_eq!(backup::politica(&b).await.unwrap().diarios, 30);
}

/// O gravado nao leva o `rev` (seria outra configuracao a cada leitura), e o que nao se le se troca com qualquer uma.
#[tokio::test]
async fn o_rev_nao_vai_para_o_banco_e_o_ilegivel_se_conserta_gravando() {
    let b = banco().await;
    let eu = Autor::sistema();
    let c = ConfigConsulta {
        ativa: true,
        ..Default::default()
    };
    consulta::salvar_config(&b, &c, &eu).await.unwrap();
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM configuracao WHERE json_type(valor, '$.rev') IS NOT NULL"
        )
        .await,
        0
    );
    sqlx::query("UPDATE configuracao SET valor = '{\"ativa\":\"talvez\"}'")
        .execute(b.pool())
        .await
        .unwrap();
    assert!(consulta::config(&b).await.is_err());
    consulta::salvar_config(&b, &c, &eu).await.unwrap();
    assert!(consulta::config(&b).await.unwrap().ativa);
}

#[tokio::test]
async fn oito_salvam_juntos_e_um_so_grava() {
    let (_p, b, _) = em_arquivo("d-config").await;
    let r = simultaneo(8, |i| {
        let b = b.clone();
        async move {
            let c = ConfigIncidente {
                controlador: format!("Loja {i}"),
                ..Default::default()
            };
            incidente::salvar_config(&b, &c, &Autor::sistema()).await
        }
    })
    .await;
    assert_eq!(passaram(&r), 1, "{r:?}");
    let mudancas = "SELECT count(*) FROM evento WHERE tipo = 'incidente.configurado'";
    assert_eq!(contar(&b, mudancas).await, 1);
    b.fechar().await;
}

/// O banco fechado e aberto de novo da' a mesma revisao: a tela que ficou aberta durante o reinicio ainda salva.
#[tokio::test]
async fn a_revisao_e_a_mesma_depois_de_reabrir_o_banco() {
    let (p, b, chave) = em_arquivo("rev-config").await;
    let c = ConfigRede {
        ligado: true,
        ..Default::default()
    };
    let rev = rede::salvar_config(&b, &c, &Autor::sistema())
        .await
        .unwrap()
        .rev;
    b.fechar().await;
    let b = Banco::abrir_cifrado(&p.arq("crm.db"), &chave)
        .await
        .unwrap();
    assert_eq!(rede::config(&b).await.unwrap().rev, rev);
    b.fechar().await;
}
