// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dois (ou oito) ao mesmo tempo, num banco em arquivo: clique duplo, duas estacoes, rotina e tela. Um ganha, os
//! outros recebem o conflito, e o banco fecha a conta. Nenhum dos testes aceita "banco ocupado".

mod apoio;

use apoio::{contar, em_arquivo, passaram, simultaneo};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_core::banco::Banco;
use crm360_core::evento::Autor;
use crm360_core::pessoa::{self, Visao};
use crm360_core::{
    consentimento, entrada, importacao, incidente, lote, mensagem, mescla, negocio, rede, segmento,
    tarefa, tempo, titular,
};
use crm360_tipos::consentimento::{Acao, Canal, MotivoRevogacao, NovoConsentimento, NovoTermo};
use crm360_tipos::entrada::{Aceitar, AlteraOrigem, Envio, NovaOrigem, TipoOrigem};
use crm360_tipos::importacao::PedidoImportacao;
use crm360_tipos::incidente::{NovoIncidente, NovoPasso, Passo};
use crm360_tipos::lote::{AcaoLote, PedidoLote, TipoAcaoLote};
use crm360_tipos::mensagem::{AbrirConversa, NovoModelo};
use crm360_tipos::mescla::PedidoMescla;
use crm360_tipos::negocio::NovoNegocio;
use crm360_tipos::pessoa::{BuscaPessoas, Contato, PessoaEntrada, TipoContato};
use crm360_tipos::tarefa::{Concluir, NovaTarefa};
use crm360_tipos::titular::{CanalPedido, NovoPedido, TipoPedido};

/// Quantos de cada vez: o pool do programa tem 8 conexoes.
const N: usize = 8;

fn sistema() -> Autor {
    Autor::sistema()
}

fn nova_ficha(nome: &str) -> PessoaEntrada {
    PessoaEntrada {
        nome: nome.into(),
        ignorar_parecidas: true,
        ..Default::default()
    }
}

async fn ficha(b: &Banco, nome: &str) -> i64 {
    pessoa::salvar(b, None, nova_ficha(nome), &sistema())
        .await
        .unwrap()
        .id
}

async fn abrir_negocio(b: &Banco, pessoa_id: i64) -> i64 {
    let n = NovoNegocio {
        pessoa_id,
        titulo: "Cozinha".into(),
        ..Default::default()
    };
    negocio::criar(b, &n, &sistema()).await.unwrap().id
}

fn amanha(b: &Banco) -> String {
    tempo::data_texto(tempo::data_local(tempo::agora(), b.fuso()) + time::Duration::days(1))
}

#[tokio::test]
async fn pessoa_a_mesma_ficha_nas_maos_de_oito_so_uma_gravacao_vale() {
    let (_p, b, _) = em_arquivo("d-pessoa").await;
    let id = ficha(&b, "Helena").await;
    let r = simultaneo(N, |i| {
        let b = b.clone();
        async move {
            let e = PessoaEntrada {
                rev: 1,
                ..nova_ficha(&format!("Helena {i}"))
            };
            pessoa::salvar(&b, Some(id), e, &Autor::sistema()).await
        }
    })
    .await;
    assert_eq!(passaram(&r), 1, "{r:?}");
    assert_eq!(contar(&b, "SELECT rev FROM pessoa").await, 2);
    b.fechar().await;
}

#[tokio::test]
async fn pessoa_o_mesmo_documento_em_oito_cadastros_cria_uma_ficha() {
    let (_p, b, _) = em_arquivo("d-documento").await;
    let r = simultaneo(N, |i| {
        let b = b.clone();
        async move {
            let e = PessoaEntrada {
                documento: "52998224725".into(),
                ..nova_ficha(&format!("Helena {i}"))
            };
            pessoa::salvar(&b, None, e, &Autor::sistema()).await
        }
    })
    .await;
    assert_eq!(passaram(&r), 1, "{r:?}");
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa").await, 1);
    b.fechar().await;
}

async fn canal(b: &Banco) -> i64 {
    let n = NovaOrigem {
        tipo: TipoOrigem::Formulario,
        nome: "Site".into(),
        pede_marketing: false,
        sites: Vec::new(),
    };
    let o = entrada::criar_origem(b, &n, &sistema(), tempo::agora())
        .await
        .unwrap()
        .origem;
    let a = AlteraOrigem {
        nome: o.nome.clone(),
        ativo: true,
        sites: Vec::new(),
        pede_marketing: false,
        rev: o.rev,
    };
    entrada::alterar_origem(b, o.id, &a, &sistema(), tempo::agora())
        .await
        .unwrap();
    o.id
}

fn envio(nome: &str) -> Envio {
    Envio {
        nome: nome.into(),
        email: "helena@exemplo.com.br".into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn entrada_o_mesmo_aviso_oito_vezes_entra_uma_vez() {
    let (_p, b, _) = em_arquivo("d-entrada").await;
    let o = canal(&b).await;
    let r = simultaneo(N, |_| {
        let b = b.clone();
        async move { entrada::receber(&b, o, "pedido-77", &envio("Helena"), tempo::agora()).await }
    })
    .await;
    // repetir o envio nao e' erro: todos respondem com a mesma entrada
    assert_eq!(passaram(&r), N, "{r:?}");
    assert_eq!(contar(&b, "SELECT count(*) FROM entrada").await, 1);
    b.fechar().await;
}

#[tokio::test]
async fn entrada_aceita_por_oito_vira_uma_ficha() {
    let (_p, b, _) = em_arquivo("d-aceitar").await;
    let o = canal(&b).await;
    let id = entrada::receber(&b, o, "", &envio("Helena"), tempo::agora())
        .await
        .unwrap()
        .id;
    let rev = entrada::por_id(&b, id).await.unwrap().rev;
    let r = simultaneo(N, |_| {
        let b = b.clone();
        async move {
            let a = Aceitar {
                rev,
                ..Default::default()
            };
            entrada::aceitar(&b, id, &a, &Autor::sistema()).await
        }
    })
    .await;
    assert_eq!(passaram(&r), 1, "{r:?}");
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa").await, 1);
    b.fechar().await;
}

#[tokio::test]
async fn mescla_pedida_por_oito_acontece_uma_vez() {
    let (_p, b, _) = em_arquivo("d-mescla").await;
    let (a, c) = (ficha(&b, "Helena").await, ficha(&b, "Helena Prado").await);
    let mut p = PedidoMescla {
        ficou_id: a,
        saiu_id: c,
        ..Default::default()
    };
    p.hash = mescla::planejar(&b, &p).await.unwrap().hash;
    let r = simultaneo(N, |_| {
        let (b, p) = (b.clone(), p.clone());
        async move { mescla::mesclar(&b, &p, &Autor::sistema(), tempo::agora()).await }
    })
    .await;
    assert_eq!(passaram(&r), 1, "{r:?}");
    assert_eq!(contar(&b, "SELECT count(*) FROM mescla").await, 1);
    b.fechar().await;
}

#[tokio::test]
async fn importacao_de_oito_da_mesma_planilha_nao_dobra_quem_tem_contato() {
    let (_p, b, _) = em_arquivo("d-importar").await;
    let r = simultaneo(N, |_| {
        let b = b.clone();
        async move {
            let p = PedidoImportacao {
                arquivo: "clientes.csv".into(),
                conteudo: BASE64.encode("nome;email\nHelena;helena@exemplo.com.br\n"),
                mapa: None,
                campos: None,
            };
            importacao::importar(&b, &p, &Autor::sistema(), tempo::agora()).await
        }
    })
    .await;
    passaram(&r);
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa").await, 1);
    b.fechar().await;
}

#[tokio::test]
async fn negocio_ganho_por_oito_fecha_uma_vez() {
    let (_p, b, _) = em_arquivo("d-negocio").await;
    let p = ficha(&b, "Helena").await;
    let id = abrir_negocio(&b, p).await;
    let r = simultaneo(N, |_| {
        let b = b.clone();
        async move { negocio::ganhar(&b, id, 1, &Autor::sistema()).await }
    })
    .await;
    assert_eq!(passaram(&r), 1, "{r:?}");
    let ganhos = "SELECT count(*) FROM evento WHERE tipo = 'negocio.ganho'";
    assert_eq!(contar(&b, ganhos).await, 1);
    b.fechar().await;
}

#[tokio::test]
async fn tarefa_concluida_por_oito_conta_uma_vez() {
    let (_p, b, _) = em_arquivo("d-tarefa").await;
    let u = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let a = tarefa::Alcance::usuario(u, true);
    let n = NovaTarefa {
        titulo: "Ligar".into(),
        dia: amanha(&b),
        ..Default::default()
    };
    let id = tarefa::criar(&b, &n, &a).await.unwrap().id;
    let r = simultaneo(N, |_| {
        let b = b.clone();
        async move {
            let c = Concluir {
                rev: 1,
                resultado: "falei".into(),
            };
            tarefa::concluir(&b, id, &c, &a).await
        }
    })
    .await;
    assert_eq!(passaram(&r), 1, "{r:?}");
    let feitas = "SELECT count(*) FROM evento WHERE tipo = 'tarefa.feita'";
    assert_eq!(contar(&b, feitas).await, 1);
    b.fechar().await;
}

#[tokio::test]
async fn lote_de_etiqueta_por_oito_muda_cada_ficha_uma_vez() {
    let (_p, b, _) = em_arquivo("d-lote").await;
    let u = b.criar_usuario_para_teste("ana", true).await.unwrap();
    ficha(&b, "Helena").await;
    ficha(&b, "Caio").await;
    let quem = lote::Quem {
        leitor: segmento::Quem {
            usuario_id: Some(u),
            visao: Visao { ver_pii: true },
            de_todos: false,
        },
        alcance: tarefa::Alcance::usuario(u, true),
    };
    let r = simultaneo(N, |_| {
        let b = b.clone();
        async move {
            let p = PedidoLote {
                busca: BuscaPessoas::default(),
                acao: AcaoLote {
                    acao: TipoAcaoLote::EtiquetaPor,
                    etiqueta: "feira".into(),
                    ..Default::default()
                },
                total: 2,
                ..Default::default()
            };
            lote::aplicar(&b, &p, &quem, tempo::agora()).await
        }
    })
    .await;
    assert_eq!(passaram(&r), N, "{r:?}");
    let alterados: i64 = r.iter().map(|x| x.as_ref().unwrap().alterados).sum();
    assert_eq!(alterados, 2, "so' o primeiro lote muda alguma coisa");
    let mudancas = "SELECT count(*) FROM evento WHERE tipo = 'pessoa.alterada'";
    assert_eq!(contar(&b, mudancas).await, 2);
    b.fechar().await;
}

#[tokio::test]
async fn incidente_dois_passos_sobre_a_mesma_leitura_so_um_entra() {
    let (_p, b, _) = em_arquivo("d-incidente").await;
    let agora = tempo::agora();
    let n = NovoIncidente {
        titulo: "Notebook furtado".into(),
        conhecido_em: tempo::data_texto(tempo::data_local(agora, b.fuso())),
        ..Default::default()
    };
    let i = incidente::registrar(&b, &n, &sistema(), agora)
        .await
        .unwrap();
    let r = simultaneo(N, |_| {
        let b = b.clone();
        async move {
            let a = crm360_tipos::incidente::Avaliacao {
                circunstancias: "Levado do carro.".into(),
                riscos: "Golpe por telefone.".into(),
                categorias: vec![crm360_tipos::incidente::Categoria::Contato],
                titulares: 3,
                ..Default::default()
            };
            let n = NovoPasso {
                rev: 0,
                passo: Passo::Avaliacao(a),
            };
            incidente::acrescentar(&b, i.id, &n, &Autor::sistema(), agora).await
        }
    })
    .await;
    assert_eq!(passaram(&r), 1, "{r:?}");
    assert_eq!(contar(&b, "SELECT count(*) FROM incidente_passo").await, 1);
    b.fechar().await;
}

#[tokio::test]
async fn rede_oito_pedem_o_certificado_e_nasce_uma_autoridade() {
    let (_p, b, _) = em_arquivo("d-rede").await;
    let r = simultaneo(N, |_| {
        let b = b.clone();
        async move { rede::certificados(&b, None, tempo::agora()).await }
    })
    .await;
    assert!(r.iter().all(Result::is_ok), "algum pedido falhou");
    let primeira = &r[0].as_ref().unwrap().autoridade;
    assert!(r
        .iter()
        .all(|c| &c.as_ref().unwrap().autoridade == primeira));
    b.fechar().await;
}

/// O mesmo pedido do titular registrado oito vezes (clique duplo, dois atendentes) teria oito prazos correndo.
#[tokio::test]
async fn titular_o_mesmo_pedido_por_oito_abre_um_so() {
    let (_p, b, _) = em_arquivo("d-titular").await;
    let id = ficha(&b, "Helena").await;
    let r = simultaneo(N, |_| {
        let b = b.clone();
        async move {
            let n = NovoPedido {
                tipo: TipoPedido::Acesso,
                canal: CanalPedido::Telefone,
                recebido_em: String::new(),
            };
            titular::abrir_pedido(&b, id, &n, &Autor::sistema(), tempo::agora()).await
        }
    })
    .await;
    assert_eq!(passaram(&r), 1, "{r:?}");
    assert_eq!(contar(&b, "SELECT count(*) FROM pedido_titular").await, 1);
    b.fechar().await;
}

/// A pessoa revoga enquanto a conversa de marketing esta' sendo aberta: quem grava por ultimo ve a revogacao.
#[tokio::test]
async fn mensagem_revogacao_no_meio_da_abertura_nao_abre_a_conversa() {
    let (_p, b, _) = em_arquivo("d-mensagem").await;
    let mk = consentimento::da_instalacao(&b, "marketing").await.unwrap();
    let termo = consentimento::publicar_termo(
        &b,
        mk,
        &NovoTermo {
            texto: "Quero receber ofertas.".into(),
            pede_renovar: false,
            versao_atual: 0,
        },
        &sistema(),
    )
    .await
    .unwrap()
    .id;
    let e = PessoaEntrada {
        contatos: vec![Contato {
            id: None,
            tipo: TipoContato::Whatsapp,
            valor: "(34) 97777-0000".into(),
            rotulo: String::new(),
            principal: true,
        }],
        ..nova_ficha("Helena")
    };
    let p = pessoa::salvar(&b, None, e, &sistema()).await.unwrap().id;
    let contato_id = contar(&b, "SELECT id FROM pessoa_contato").await;
    let concede = NovoConsentimento {
        finalidade_id: mk,
        acao: Acao::Concede,
        canal: Canal::Telefone,
        termo_id: Some(termo),
        motivo: None,
    };
    consentimento::registrar(&b, p, &concede, &sistema())
        .await
        .unwrap();
    let modelo = mensagem::criar_modelo(
        &b,
        &NovoModelo {
            nome: "Oferta".into(),
            finalidade_id: mk,
            corpo: "Promocao".into(),
        },
        &sistema(),
    )
    .await
    .unwrap();
    let revoga = NovoConsentimento {
        acao: Acao::Revoga,
        termo_id: None,
        motivo: Some(MotivoRevogacao::PedidoDoTitular),
        ..concede
    };
    // a trava de escrita fica com o teste: a abertura comeca, confere o que quiser conferir e para na trava
    let mut trava = b.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    let abertura = {
        let b = b.clone();
        tokio::spawn(async move {
            let a = AbrirConversa {
                contato_id,
                modelo_id: Some(modelo),
                texto: "Oi".into(),
            };
            mensagem::abrir(&b, p, &a, &Autor::sistema()).await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    // a revogacao (a mesma linha que `registrar` grava) entra e sai antes de a abertura gravar
    sqlx::query(
        "INSERT INTO consentimento (pessoa_id, finalidade_id, acao, canal, motivo, em)
         VALUES (?, ?, 'revoga', 'telefone', ?, ?)",
    )
    .bind(p)
    .bind(revoga.finalidade_id)
    .bind(revoga.motivo.map(MotivoRevogacao::codigo))
    .bind(tempo::agora_texto())
    .execute(&mut *trava)
    .await
    .unwrap();
    trava.commit().await.unwrap();
    let r = abertura.await.unwrap();
    assert!(
        matches!(
            r,
            Err(crm360_core::erro::Erro::Conflito(
                "mensagem.sem_consentimento"
            ))
        ),
        "{r:?}"
    );
    b.fechar().await;
}

/// O mesmo pedido de criar (a mesma chave) repetido: a resposta do primeiro se perdeu, a pessoa tentou de novo.
#[tokio::test]
async fn o_mesmo_pedido_de_criar_oito_vezes_cria_um_e_todos_recebem_o_mesmo() {
    let (_p, b, _) = em_arquivo("d-repetido").await;
    let u = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let a = tarefa::Alcance::usuario(u, true);
    let pessoa_id = ficha(&b, "Helena").await;
    let dia = amanha(&b);
    let r = simultaneo(N, |_| {
        let (b, dia) = (b.clone(), dia.clone());
        async move {
            let agora = tempo::agora();
            let chave = "k1".to_string();
            let n = NovoNegocio {
                pessoa_id,
                titulo: "Cozinha".into(),
                chave_pedido: chave.clone(),
                ..Default::default()
            };
            let negocio = negocio::criar(&b, &n, &a.autor).await?.id;
            let t = NovaTarefa {
                titulo: "Ligar".into(),
                dia,
                chave_pedido: chave.clone(),
                ..Default::default()
            };
            let tarefa = tarefa::criar(&b, &t, &a).await?.id;
            let i = NovoIncidente {
                titulo: "Notebook furtado".into(),
                conhecido_em: tempo::data_texto(tempo::data_local(agora, b.fuso())),
                chave_pedido: chave,
                ..Default::default()
            };
            let incidente = incidente::registrar(&b, &i, &a.autor, agora).await?.id;
            Ok((negocio, tarefa, incidente))
        }
    })
    .await;
    assert_eq!(passaram(&r), N, "{r:?}");
    let primeiro = *r[0].as_ref().unwrap();
    assert!(r.iter().all(|x| *x.as_ref().unwrap() == primeiro), "{r:?}");
    for t in ["negocio", "tarefa", "incidente"] {
        let sql = format!("SELECT count(*) FROM {t}");
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_one(b.pool())
            .await
            .unwrap();
        assert_eq!(n, 1, "{t}");
    }
    // outra chave, ou nenhuma, e' outro pedido; a chave de outra pessoa nao vale para esta
    for (chave, autor) in [("k2", a.autor), ("", a.autor), ("k1", sistema())] {
        let n = NovoNegocio {
            pessoa_id,
            titulo: "Cozinha".into(),
            chave_pedido: chave.into(),
            ..Default::default()
        };
        negocio::criar(&b, &n, &autor).await.unwrap();
    }
    assert_eq!(contar(&b, "SELECT count(*) FROM negocio").await, 4);
    b.fechar().await;
}

#[tokio::test]
async fn lote_de_tarefa_repetido_nao_dobra_as_tarefas() {
    let (_p, b, _) = em_arquivo("d-lote-tarefa").await;
    let u = b.criar_usuario_para_teste("ana", true).await.unwrap();
    ficha(&b, "Helena").await;
    ficha(&b, "Caio").await;
    let quem = lote::Quem {
        leitor: segmento::Quem {
            usuario_id: Some(u),
            visao: Visao { ver_pii: true },
            de_todos: false,
        },
        alcance: tarefa::Alcance::usuario(u, true),
    };
    let dia = amanha(&b);
    let r = simultaneo(N, |_| {
        let (b, dia) = (b.clone(), dia.clone());
        async move {
            let p = PedidoLote {
                busca: BuscaPessoas::default(),
                acao: AcaoLote {
                    acao: TipoAcaoLote::Tarefa,
                    titulo: "Ligar".into(),
                    dia,
                    ..Default::default()
                },
                total: 2,
                chave_pedido: "lote-1".into(),
            };
            lote::aplicar(&b, &p, &quem, tempo::agora()).await
        }
    })
    .await;
    assert_eq!(passaram(&r), N, "{r:?}");
    for x in &r {
        let f = x.as_ref().unwrap();
        assert_eq!((f.total, f.alterados, f.sem_mudanca), (2, 2, 0));
    }
    assert_eq!(contar(&b, "SELECT count(*) FROM tarefa").await, 2);
    b.fechar().await;
}
