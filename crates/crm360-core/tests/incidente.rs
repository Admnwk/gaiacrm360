// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Livro de incidentes: o calendario dos prazos, o registro so' de insercao, as regras de cada passo, os 12 itens do
//! comunicado e o arquivo ao lado que devolve o livro ao banco restaurado.

mod apoio;

use std::collections::BTreeSet;
use std::path::PathBuf;

use crm360_core::backup;
use crm360_core::banco::Banco;
use crm360_core::cofre::{self, Segredo};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::incidente::{self, anos_depois, dias_uteis_depois, relevante};
use crm360_tipos::incidente::{
    Avaliacao, Categoria, Complemento, ComunicadoAnpd, ComunicadoTitulares, ConfigIncidente,
    Criterio, Declaracao, EstadoIncidente, Incidente, Meio, NovoIncidente, NovoPasso, Passo,
    Pendencia, SemComunicacao,
};
use time::macros::{date, datetime};
use time::OffsetDateTime;

/// Sabado, 28/11/2026, 12h em Brasilia.
const AGORA: OffsetDateTime = datetime!(2026-11-28 15:00:00 UTC);

/// Grava com a revisao de agora (os testes de revisao velha estao em `configuracao.rs`).
async fn salvar_config(
    b: &Banco,
    c: &ConfigIncidente,
    autor: &Autor,
) -> Result<ConfigIncidente, Erro> {
    let rev = incidente::config(b).await.map_or(0, |g| g.rev);
    incidente::salvar_config(b, &ConfigIncidente { rev, ..c.clone() }, autor).await
}

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

async fn usuario(b: &Banco, login: &str) -> Autor {
    Autor::usuario(b.criar_usuario_para_teste(login, true).await.unwrap())
}

async fn registrar(b: &Banco, conhecido_em: &str) -> Incidente {
    let n = NovoIncidente {
        titulo: "Notebook da recepcao furtado".into(),
        conhecido_em: conhecido_em.into(),
        ocorrido_em: String::new(),
        chave_pedido: String::new(),
    };
    incidente::registrar(b, &n, &Autor::sistema(), AGORA)
        .await
        .unwrap()
}

async fn passo(b: &Banco, i: &Incidente, p: Passo) -> Result<Incidente, Erro> {
    let n = NovoPasso {
        rev: i.rev,
        passo: p,
    };
    incidente::acrescentar(b, i.id, &n, &Autor::sistema(), AGORA).await
}

fn avaliacao(afeta: bool, criterios: &[Criterio]) -> Avaliacao {
    Avaliacao {
        circunstancias: "Notebook com a planilha de clientes levado do carro.".into(),
        causa: "Planilha copiada para fora do sistema.".into(),
        categorias: vec![Categoria::Identificacao, Categoria::Contato],
        titulares: 120,
        idosos: 4,
        total_tratados: 900,
        medidas_antes: "Disco sem cifra.".into(),
        medidas_depois: "Senhas trocadas, aviso aos clientes.".into(),
        riscos: "Golpe por telefone em nome da loja.".into(),
        afeta_direitos: afeta,
        criterios: criterios.to_vec(),
        ..Default::default()
    }
}

fn anpd(em: &str, motivo: &str) -> Passo {
    Passo::ComunicadoAnpd(ComunicadoAnpd {
        em: em.into(),
        protocolo: "00261.000123/2026-11".into(),
        conteudo: "Comunicado pelo formulario.".into(),
        motivo_demora: motivo.into(),
    })
}

fn titulares(em: &str) -> Passo {
    Passo::ComunicadoTitulares(ComunicadoTitulares {
        em: em.into(),
        meios: vec![Meio::Email, Meio::Mensagem, Meio::Email],
        individual: true,
        conteudo: "Seus dados de contato podem ter sido expostos.".into(),
        motivo_demora: String::new(),
    })
}

fn campo(e: &Erro) -> (String, &'static str) {
    match e {
        Erro::Campos(v) => (v[0].campo.clone(), v[0].codigo),
        outro => panic!("esperava erro de campo, veio {outro:?}"),
    }
}

fn conflito(e: &Erro) -> &'static str {
    match e {
        Erro::Conflito(c) => c,
        outro => panic!("esperava conflito, veio {outro:?}"),
    }
}

// ------------------------------------------------------------------ calendario

#[test]
fn dias_uteis_pulam_fim_de_semana_feriado_nacional_e_local_sem_contar_o_dia_de_partida() {
    let nada = BTreeSet::new();
    // quinta 19/11/2026: 20/11 e' feriado nacional, 21 e 22 fim de semana
    assert_eq!(
        dias_uteis_depois(date!(2026 - 11 - 19), 3, &nada),
        date!(2026 - 11 - 25)
    );
    assert_eq!(
        dias_uteis_depois(date!(2026 - 11 - 19), 1, &nada),
        date!(2026 - 11 - 23)
    );
    assert_eq!(
        dias_uteis_depois(date!(2026 - 11 - 19), 0, &nada),
        date!(2026 - 11 - 19)
    );
    // conhecido no sabado: segunda conta como o 1o
    assert_eq!(
        dias_uteis_depois(date!(2026 - 11 - 28), 1, &nada),
        date!(2026 - 11 - 30)
    );
    // 24/12 e' util, 25/12 nao
    assert_eq!(
        dias_uteis_depois(date!(2026 - 12 - 23), 2, &nada),
        date!(2026 - 12 - 28)
    );
    // feriado local
    let locais: BTreeSet<_> = [date!(2026 - 11 - 23)].into();
    assert_eq!(
        dias_uteis_depois(date!(2026 - 11 - 19), 3, &locais),
        date!(2026 - 11 - 26)
    );
}

#[test]
fn guarda_de_cinco_anos_e_29_de_fevereiro_vai_para_1_de_marco() {
    assert_eq!(anos_depois(date!(2026 - 11 - 28), 5), date!(2031 - 11 - 28));
    assert_eq!(anos_depois(date!(2028 - 02 - 29), 5), date!(2033 - 03 - 01));
    assert_eq!(anos_depois(date!(2028 - 02 - 29), 4), date!(2032 - 02 - 29));
}

#[test]
fn comunicar_e_cumulativo_afeta_direitos_e_ao_menos_um_criterio() {
    assert!(!relevante(&avaliacao(true, &[])));
    assert!(!relevante(&avaliacao(false, &[Criterio::Financeiros])));
    assert!(relevante(&avaliacao(true, &[Criterio::LargaEscala])));
}

// ------------------------------------------------------------------ registro

#[tokio::test]
async fn registro_guarda_cinco_anos_contados_do_registro_nao_do_conhecimento() {
    let b = banco().await;
    let i = registrar(&b, "2026-06-10").await;
    // registrado hoje (28/11/2026): 5 anos daqui, nao de junho
    assert_eq!(i.guardar_ate, "2031-11-28");
    assert_eq!(i.conhecido_em, "2026-06-10");
    assert_eq!(i.estado, EstadoIncidente::Aberto);
    assert_eq!(i.relevante, None);
    assert_eq!(i.pendencias, [Pendencia::Avaliar]);
    assert_eq!(i.rev, 0);
}

#[tokio::test]
async fn registro_confere_titulo_e_datas() {
    let b = banco().await;
    let reg = |titulo: &str, conhecido: &str, ocorrido: &str| NovoIncidente {
        titulo: titulo.into(),
        conhecido_em: conhecido.into(),
        ocorrido_em: ocorrido.into(),
        chave_pedido: String::new(),
    };
    let s = Autor::sistema();
    for (n, esperado) in [
        (
            reg("  ", "2026-11-20", ""),
            ("titulo", "incidente.obrigatorio"),
        ),
        (
            reg("x", "2026-11-29", ""),
            ("conhecido_em", "incidente.data_futura"),
        ),
        (
            reg("x", "20/11/2026", ""),
            ("conhecido_em", "incidente.data_invalida"),
        ),
        (
            reg("x", "2026-11-20", "2026-11-21"),
            ("ocorrido_em", "incidente.ocorrido_depois"),
        ),
        (
            reg(&"x".repeat(121), "2026-11-20", ""),
            ("titulo", "incidente.texto_longo"),
        ),
    ] {
        let e = incidente::registrar(&b, &n, &s, AGORA).await.unwrap_err();
        assert_eq!(campo(&e), (esperado.0.to_string(), esperado.1), "{n:?}");
    }
    // hoje vale, e o dia em que aconteceu pode ser o mesmo do conhecimento
    let i = incidente::registrar(&b, &reg(" Furto ", "2026-11-28", "2026-11-28"), &s, AGORA)
        .await
        .unwrap();
    assert_eq!(
        (i.titulo.as_str(), i.ocorrido_em.as_str()),
        ("Furto", "2026-11-28")
    );
}

#[tokio::test]
async fn pequeno_porte_e_o_declarado_no_dia_do_registro_e_dobra_os_prazos() {
    let b = banco().await;
    let cfg = ConfigIncidente {
        pequeno_porte: true,
        ..Default::default()
    };
    salvar_config(&b, &cfg, &Autor::sistema()).await.unwrap();
    let dobro = registrar(&b, "2026-11-19").await;
    assert!(dobro.pequeno_porte);
    assert_eq!(dobro.prazos.dias_uteis, 6);
    assert_eq!(dobro.prazos.anpd, "2026-11-30");
    assert_eq!(dobro.prazos.titulares, "2026-11-30");
    // a declaracao nao dobra: 3 dias uteis depois do fim do prazo dos titulares
    assert_eq!(dobro.prazos.declaracao, "2026-12-03");

    salvar_config(&b, &ConfigIncidente::default(), &Autor::sistema())
        .await
        .unwrap();
    let simples = registrar(&b, "2026-11-19").await;
    assert!(!simples.pequeno_porte);
    assert_eq!(simples.prazos.anpd, "2026-11-25");
    assert_eq!(simples.prazos.declaracao, "2026-11-30");
    // o registrado antes continua em dobro
    assert!(incidente::ler(&b, dobro.id).await.unwrap().pequeno_porte);
}

#[tokio::test]
async fn feriado_local_da_configuracao_entra_no_prazo() {
    let b = banco().await;
    let cfg = ConfigIncidente {
        feriados: vec!["2026-11-23".into(), " 2026-11-23 ".into(), String::new()],
        ..Default::default()
    };
    let salvo = salvar_config(&b, &cfg, &Autor::sistema()).await.unwrap();
    assert_eq!(salvo.feriados, ["2026-11-23"]);
    let i = registrar(&b, "2026-11-19").await;
    assert_eq!(i.prazos.anpd, "2026-11-26");
    let ruim = ConfigIncidente {
        feriados: vec!["23/11".into()],
        ..Default::default()
    };
    let e = salvar_config(&b, &ruim, &Autor::sistema())
        .await
        .unwrap_err();
    assert_eq!(campo(&e), ("feriados".into(), "incidente.data_invalida"));
}

#[tokio::test]
async fn o_banco_recusa_mudar_ou_apagar_o_livro() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-19").await;
    passo(&b, &i, Passo::Avaliacao(avaliacao(false, &[])))
        .await
        .unwrap();
    for sql in [
        "UPDATE incidente SET titulo = 'outro'",
        "DELETE FROM incidente",
        "UPDATE incidente_passo SET dados = '{}'",
        "DELETE FROM incidente_passo",
    ] {
        let e = sqlx::query(sql).execute(b.pool()).await.unwrap_err();
        assert!(e.to_string().contains("incidente_nao_se_"), "{sql}: {e}");
    }
}

// ------------------------------------------------------------------ passos

#[tokio::test]
async fn incidente_relevante_pede_anpd_titulares_e_declaracao_antes_de_encerrar() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-19").await;
    let i = passo(
        &b,
        &i,
        Passo::Avaliacao(avaliacao(true, &[Criterio::Financeiros])),
    )
    .await
    .unwrap();
    assert_eq!(i.relevante, Some(true));
    assert_eq!(
        i.pendencias,
        [Pendencia::ComunicarAnpd, Pendencia::ComunicarTitulares]
    );
    let e = passo(&b, &i, Passo::Encerrado).await.unwrap_err();
    assert_eq!(conflito(&e), "incidente.pendente");
    let e = passo(
        &b,
        &i,
        Passo::SemComunicacao(SemComunicacao {
            motivo: "achamos que nao".into(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(conflito(&e), "incidente.relevante_comunica");

    let i = passo(&b, &i, anpd("2026-11-23", "")).await.unwrap();
    assert_eq!(i.pendencias, [Pendencia::ComunicarTitulares]);
    let e = passo(&b, &i, anpd("2026-11-24", "")).await.unwrap_err();
    assert_eq!(conflito(&e), "incidente.ja_comunicado");
    let e = passo(
        &b,
        &i,
        Passo::DeclaracaoTitulares(Declaracao {
            em: "2026-11-24".into(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(conflito(&e), "incidente.declarar_sem_comunicado");

    let i = passo(&b, &i, titulares("2026-11-24")).await.unwrap();
    assert_eq!(i.pendencias, [Pendencia::Declarar]);
    // meio repetido sai uma vez
    assert_eq!(
        i.comunicado_titulares.as_ref().unwrap().meios,
        [Meio::Email, Meio::Mensagem]
    );
    let e = passo(
        &b,
        &i,
        Passo::DeclaracaoTitulares(Declaracao {
            em: "2026-11-23".into(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(campo(&e), ("em".into(), "incidente.antes_do_conhecimento"));
    let i = passo(
        &b,
        &i,
        Passo::DeclaracaoTitulares(Declaracao {
            em: "2026-11-26".into(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(i.pendencias, [Pendencia::Encerrar]);

    let i = passo(&b, &i, Passo::Encerrado).await.unwrap();
    assert_eq!(i.estado, EstadoIncidente::Encerrado);
    assert!(i.encerrado_em.is_some());
    assert!(i.pendencias.is_empty());
    // encerrado: so' complemento
    let e = passo(
        &b,
        &i,
        Passo::Avaliacao(avaliacao(true, &[Criterio::Sigilo])),
    )
    .await
    .unwrap_err();
    assert_eq!(conflito(&e), "incidente.encerrado");
    let i = passo(
        &b,
        &i,
        Passo::ComplementoAnpd(Complemento {
            em: "2026-11-27".into(),
            conteudo: "Causa confirmada pela pericia.".into(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(i.complementos.len(), 1);
    assert_eq!(i.rev, 6);
    assert_eq!(i.passos.len(), 6);
}

#[tokio::test]
async fn complemento_conta_vinte_dias_uteis_da_comunicacao_nao_do_conhecimento() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-19").await;
    assert_eq!(i.prazos.complemento, None);
    let i = passo(&b, &i, anpd("2026-11-23", "")).await.unwrap();
    // 24/11 + 20 dias uteis; do conhecimento (3 + 20) daria 23/12
    assert_eq!(i.prazos.complemento.as_deref(), Some("2026-12-21"));
    let e = passo(
        &b,
        &i,
        Passo::ComplementoAnpd(Complemento {
            em: "2026-11-20".into(),
            conteudo: "x".into(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(campo(&e), ("em".into(), "incidente.antes_do_conhecimento"));
}

#[tokio::test]
async fn comunicado_fora_do_prazo_pede_o_motivo_da_demora() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-19").await;
    // prazo 25/11; no ultimo dia nao pede
    let e = passo(&b, &i, anpd("2026-11-26", "  ")).await.unwrap_err();
    assert_eq!(
        campo(&e),
        ("motivo_demora".into(), "incidente.motivo_demora")
    );
    let i2 = passo(&b, &i, anpd("2026-11-26", "Esperamos a pericia."))
        .await
        .unwrap();
    assert_eq!(
        i2.comunicado_anpd.unwrap().motivo_demora,
        "Esperamos a pericia."
    );

    let j = registrar(&b, "2026-11-19").await;
    let j = passo(&b, &j, anpd("2026-11-25", "")).await.unwrap();
    assert_eq!(j.comunicado_anpd.as_ref().unwrap().motivo_demora, "");
    let mut atrasado = titulares("2026-11-27");
    let e = passo(&b, &j, atrasado.clone()).await.unwrap_err();
    assert_eq!(
        campo(&e),
        ("motivo_demora".into(), "incidente.motivo_demora")
    );
    if let Passo::ComunicadoTitulares(c) = &mut atrasado {
        c.motivo_demora = "Base de contatos desatualizada.".into();
    }
    passo(&b, &j, atrasado).await.unwrap();
}

#[tokio::test]
async fn datas_dos_envios_nao_vem_antes_do_conhecimento_nem_depois_de_hoje() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-19").await;
    for (em, codigo) in [
        ("2026-11-18", "incidente.antes_do_conhecimento"),
        ("2026-11-29", "incidente.data_futura"),
        ("ontem", "incidente.data_invalida"),
    ] {
        let e = passo(&b, &i, anpd(em, "motivo")).await.unwrap_err();
        assert_eq!(campo(&e), ("em".into(), codigo), "{em}");
    }
    let mut sem_meio = titulares("2026-11-20");
    if let Passo::ComunicadoTitulares(c) = &mut sem_meio {
        c.meios.clear();
    }
    let e = passo(&b, &i, sem_meio).await.unwrap_err();
    assert_eq!(campo(&e), ("meios".into(), "incidente.sem_meio"));
}

#[tokio::test]
async fn nao_comunicar_pede_avaliacao_que_nao_obrigue_e_o_motivo() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-19").await;
    let sem = |m: &str| Passo::SemComunicacao(SemComunicacao { motivo: m.into() });
    let e = passo(&b, &i, sem("baixo risco")).await.unwrap_err();
    assert_eq!(conflito(&e), "incidente.avaliar_antes");
    // um criterio sem efeito sobre direitos nao obriga
    let i = passo(
        &b,
        &i,
        Passo::Avaliacao(avaliacao(false, &[Criterio::Financeiros])),
    )
    .await
    .unwrap();
    assert_eq!(i.relevante, Some(false));
    assert_eq!(i.pendencias, [Pendencia::Justificar]);
    let e = passo(&b, &i, sem("   ")).await.unwrap_err();
    assert_eq!(campo(&e), ("motivo".into(), "incidente.obrigatorio"));
    let i = passo(&b, &i, sem("Arquivo cifrado; a chave nao saiu."))
        .await
        .unwrap();
    assert_eq!(i.pendencias, [Pendencia::Encerrar]);
    let e = passo(&b, &i, sem("de novo")).await.unwrap_err();
    assert_eq!(conflito(&e), "incidente.ja_justificado");
    // a avaliacao nova que obriga volta a pedir as comunicacoes
    let i = passo(
        &b,
        &i,
        Passo::Avaliacao(avaliacao(true, &[Criterio::Autenticacao])),
    )
    .await
    .unwrap();
    assert_eq!(
        i.pendencias,
        [Pendencia::ComunicarAnpd, Pendencia::ComunicarTitulares]
    );
    // e a historia fica: as duas avaliacoes, a vigente e' a mais nova
    let avaliacoes = i
        .passos
        .iter()
        .filter(|p| matches!(p.passo, Passo::Avaliacao(_)))
        .count();
    assert_eq!(avaliacoes, 2);
    assert_eq!(i.avaliacao.unwrap().criterios, [Criterio::Autenticacao]);
}

#[tokio::test]
async fn avaliacao_confere_os_numeros_e_os_campos_do_registro() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-19").await;
    let casos: Vec<(Avaliacao, &str, &str)> = vec![
        (
            Avaliacao {
                categorias: vec![],
                ..avaliacao(false, &[])
            },
            "categorias",
            "incidente.sem_categoria",
        ),
        (
            Avaliacao {
                criancas: 100,
                adolescentes: 20,
                idosos: 4,
                ..avaliacao(false, &[])
            },
            "titulares",
            "incidente.vulneraveis_demais",
        ),
        (
            Avaliacao {
                total_tratados: 50,
                ..avaliacao(false, &[])
            },
            "total_tratados",
            "incidente.total_menor",
        ),
        (
            Avaliacao {
                titulares: -1,
                idosos: 0,
                ..avaliacao(false, &[])
            },
            "titulares",
            "incidente.numero_invalido",
        ),
        (
            Avaliacao {
                riscos: " ".into(),
                ..avaliacao(false, &[])
            },
            "riscos",
            "incidente.obrigatorio",
        ),
        (
            Avaliacao {
                circunstancias: String::new(),
                ..avaliacao(false, &[])
            },
            "circunstancias",
            "incidente.obrigatorio",
        ),
    ];
    for (a, c, codigo) in casos {
        let e = passo(&b, &i, Passo::Avaliacao(a)).await.unwrap_err();
        assert_eq!(campo(&e), (c.into(), codigo));
    }
    // total 0 = nao informado; categoria repetida sai uma vez
    let a = Avaliacao {
        total_tratados: 0,
        categorias: vec![Categoria::Documento, Categoria::Documento],
        ..avaliacao(false, &[])
    };
    let i = passo(&b, &i, Passo::Avaliacao(a)).await.unwrap();
    assert_eq!(i.avaliacao.unwrap().categorias, [Categoria::Documento]);
}

#[tokio::test]
async fn revisao_velha_e_conflito_e_nao_grava() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-19").await;
    passo(&b, &i, Passo::Avaliacao(avaliacao(false, &[])))
        .await
        .unwrap();
    // a tela ainda mostrava a revisao 0
    let e = passo(
        &b,
        &i,
        Passo::Avaliacao(avaliacao(true, &[Criterio::Sigilo])),
    )
    .await
    .unwrap_err();
    assert_eq!(conflito(&e), "incidente.mudou");
    let agora = incidente::ler(&b, i.id).await.unwrap();
    assert_eq!(agora.rev, 1);
    assert_eq!(agora.relevante, Some(false));
    assert!(matches!(
        incidente::ler(&b, 999).await.unwrap_err(),
        Erro::NaoEncontrado
    ));
}

#[tokio::test]
async fn trilha_registra_quem_registrou_e_cada_passo() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let n = NovoIncidente {
        titulo: "E-mail enviado ao destinatario errado".into(),
        conhecido_em: "2026-11-27".into(),
        ocorrido_em: "2026-11-26".into(),
        chave_pedido: String::new(),
    };
    let i = incidente::registrar(&b, &n, &ana, AGORA).await.unwrap();
    assert_eq!(i.registrado_por, "ana");
    let n = NovoPasso {
        rev: 0,
        passo: Passo::Avaliacao(avaliacao(false, &[])),
    };
    let i = incidente::acrescentar(&b, i.id, &n, &ana, AGORA)
        .await
        .unwrap();
    assert_eq!(i.passos[0].por, "ana");
    let tipos: Vec<(String, Option<i64>)> = sqlx::query_as(
        "SELECT tipo, alvo_id FROM evento WHERE tipo LIKE 'incidente.%' ORDER BY id",
    )
    .fetch_all(b.pool())
    .await
    .unwrap();
    assert_eq!(
        tipos,
        [
            ("incidente.registrado".into(), Some(i.id)),
            ("incidente.passo".into(), Some(i.id))
        ]
    );
}

// ------------------------------------------------------------------ lista e formulario

#[tokio::test]
async fn lista_poe_os_abertos_primeiro_com_o_proximo_prazo() {
    let b = banco().await;
    let velho = registrar(&b, "2026-11-02").await;
    let velho = passo(&b, &velho, Passo::Avaliacao(avaliacao(false, &[])))
        .await
        .unwrap();
    let velho = passo(
        &b,
        &velho,
        Passo::SemComunicacao(SemComunicacao {
            motivo: "Sem dado pessoal.".into(),
        }),
    )
    .await
    .unwrap();
    passo(&b, &velho, Passo::Encerrado).await.unwrap();
    let novo = registrar(&b, "2026-11-19").await;
    let novo = passo(
        &b,
        &novo,
        Passo::Avaliacao(avaliacao(true, &[Criterio::Sigilo])),
    )
    .await
    .unwrap();
    let antigo_aberto = registrar(&b, "2026-11-01").await;

    let l = incidente::listar(&b, AGORA).await.unwrap();
    let ids: Vec<i64> = l.itens.iter().map(|i| i.id).collect();
    assert_eq!(ids, [novo.id, antigo_aberto.id, velho.id]);
    let n = &l.itens[0];
    assert_eq!(n.proximo_prazo.as_deref(), Some("2026-11-25"));
    // vencido ha' 3 dias
    assert_eq!(n.dias_restantes, Some(-3));
    // sem avaliacao o prazo ja' corre: domingo 01/11, 02/11 feriado, 3 dias uteis = 05/11
    assert_eq!(l.itens[1].proximo_prazo.as_deref(), Some("2026-11-05"));
    assert_eq!(l.itens[1].dias_restantes, Some(-23));
    assert_eq!(l.itens[2].estado, EstadoIncidente::Encerrado);
    assert!(l.itens[2].pendencias.is_empty());
}

#[tokio::test]
async fn formulario_monta_os_12_itens_e_diz_o_que_falta() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-19").await;
    let f = incidente::formulario(&b, i.id, AGORA).await.unwrap();
    let incisos: Vec<&str> = f.itens.iter().map(|i| i.inciso.as_str()).collect();
    assert_eq!(
        incisos,
        ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII"]
    );
    assert!(!f.completo);
    let falta: Vec<&str> = f
        .itens
        .iter()
        .filter(|i| i.falta)
        .map(|i| i.inciso.as_str())
        .collect();
    // sem avaliacao, sem controlador e ja' fora do prazo (25/11) sem comunicar
    assert_eq!(
        falta,
        ["I", "II", "III", "IV", "V", "VI", "VIII", "IX", "XI", "XII"]
    );
    assert!(f
        .itens
        .iter()
        .all(|i| !i.rotulo.is_empty() && !i.rotulo.starts_with("incidente.")));

    let cfg = ConfigIncidente {
        controlador: "Loja Exemplo Ltda".into(),
        documento: "11.222.333/0001-81".into(),
        pequeno_porte: false,
        encarregado: "Maria Souza".into(),
        contato_encarregado: "privacidade@exemplo.com.br".into(),
        feriados: vec![],
        rev: 0,
    };
    salvar_config(&b, &cfg, &Autor::sistema()).await.unwrap();
    let i = passo(
        &b,
        &i,
        Passo::Avaliacao(avaliacao(true, &[Criterio::Financeiros])),
    )
    .await
    .unwrap();
    passo(&b, &i, anpd("2026-11-26", "Esperamos a pericia."))
        .await
        .unwrap();
    let f = incidente::formulario(&b, i.id, AGORA).await.unwrap();
    let falta: Vec<&str> = f
        .itens
        .iter()
        .filter(|i| i.falta)
        .map(|i| i.inciso.as_str())
        .collect();
    assert!(falta.is_empty(), "{falta:?}");
    assert!(f.completo);
    let valor = |inciso: &str| {
        f.itens
            .iter()
            .find(|i| i.inciso == inciso)
            .unwrap()
            .valor
            .clone()
    };
    assert_eq!(valor("I"), "Dados pessoais gerais: identificação, contato");
    assert_eq!(valor("II"), "120 (0 crianças, 0 adolescentes, 4 idosos)");
    assert_eq!(valor("V"), "Esperamos a pericia.");
    assert_eq!(
        valor("VII"),
        "Ocorrência: não se sabe; Conhecimento: 19/11/2026"
    );
    assert_eq!(valor("IX"), "Loja Exemplo Ltda 11.222.333/0001-81");
    assert_eq!(valor("X"), "Não se aplica.");
    assert_eq!(valor("XII"), "900");
}

// ------------------------------------------------------------------ arquivo ao lado

struct Pasta(PathBuf);

impl Pasta {
    fn nova(nome: &str) -> Self {
        let p =
            std::env::temp_dir().join(format!("crm360-incidente-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn backup_de_antes_restaurado_recebe_o_livro_de_volta_e_cifrado_no_arquivo() {
    let p = Pasta::nova("restaurar");
    let db = p.0.join("dados").join("crm.db");
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    let s = Segredo::novo_em_arquivo(&p.0.join("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let antes = registrar(&b, "2026-11-02").await;
    let c = backup::fazer(&b, &p.0.join("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    // quem registra depois do backup nao existe no banco restaurado
    let bia = usuario(&b, "bia").await;
    let n = NovoIncidente {
        titulo: "Notebook da recepcao furtado".into(),
        conhecido_em: "2026-11-19".into(),
        ocorrido_em: String::new(),
        chave_pedido: String::new(),
    };
    let depois = incidente::registrar(&b, &n, &bia, AGORA).await.unwrap();
    assert_eq!(depois.registrado_por, "bia");
    let depois = passo(
        &b,
        &depois,
        Passo::Avaliacao(avaliacao(true, &[Criterio::Sigilo])),
    )
    .await
    .unwrap();
    passo(&b, &depois, anpd("2026-11-23", "")).await.unwrap();
    b.fechar().await;

    let arquivo = incidente::caminho_dos_incidentes(&db);
    let bruto = std::fs::read_to_string(&arquivo).unwrap();
    assert_eq!(bruto.lines().count(), 4, "2 incidentes e 2 passos");
    assert!(!bruto.contains("Notebook"), "o arquivo ao lado vai cifrado");
    assert!(!bruto.contains("2026-11-19"));

    backup::restaurar(&p.0.join("backup").join(&c.nome), &db, &s, AGORA)
        .await
        .unwrap();
    let chave = cofre::abrir(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let l = incidente::listar(&b, AGORA).await.unwrap();
    assert_eq!(l.itens.len(), 2);
    let volta = l
        .itens
        .iter()
        .find(|i| i.conhecido_em == "2026-11-19")
        .unwrap();
    let volta = incidente::ler(&b, volta.id).await.unwrap();
    assert_eq!(volta.rev, 2);
    assert_eq!(volta.relevante, Some(true));
    assert_eq!(volta.comunicado_anpd.unwrap().em, "2026-11-23");
    assert_eq!(volta.guardar_ate, depois.guardar_ate);
    assert_eq!(volta.registrado_por, "");
    assert!(l.itens.iter().any(|i| i.id == antes.id));
    let devolvido: Vec<String> =
        sqlx::query_scalar("SELECT dados FROM evento WHERE tipo = 'incidente.devolvido'")
            .fetch_all(b.pool())
            .await
            .unwrap();
    assert_eq!(devolvido.len(), 1);
    assert!(devolvido[0].contains("\"incidentes\":1") && devolvido[0].contains("\"passos\":2"));
    b.fechar().await;

    // abrir de novo nao duplica nada nem o arquivo
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    assert_eq!(incidente::listar(&b, AGORA).await.unwrap().itens.len(), 2);
    b.fechar().await;
    assert_eq!(
        std::fs::read_to_string(&arquivo).unwrap().lines().count(),
        4
    );
}

#[tokio::test]
async fn arquivo_que_faltava_e_refeito_ao_abrir_e_linha_estranha_e_ignorada() {
    let p = Pasta::nova("refazer");
    let db = p.0.join("crm.db");
    let s = Segredo::novo_em_arquivo(&p.0.join("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    registrar(&b, "2026-11-19").await;
    b.fechar().await;
    let arquivo = incidente::caminho_dos_incidentes(&db);
    std::fs::write(&arquivo, "lixo\n{\"v\":1,\"n\":\"AAAA\",\"c\":\"AAAA\"}\n").unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    assert_eq!(incidente::listar(&b, AGORA).await.unwrap().itens.len(), 1);
    b.fechar().await;
    let linhas = std::fs::read_to_string(&arquivo).unwrap();
    assert_eq!(
        linhas.lines().count(),
        3,
        "as 2 estranhas ficam e o registro volta: {linhas}"
    );
}

/// Calendario gravado que nao se le nao vira "sem feriado" (o prazo sairia errado calado): da erro com nome.
#[tokio::test]
async fn configuracao_ilegivel_da_erro_em_vez_de_zerar_os_feriados() {
    let b = banco().await;
    let c = ConfigIncidente {
        feriados: vec!["2026-12-08".into()],
        ..Default::default()
    };
    salvar_config(&b, &c, &Autor::sistema()).await.unwrap();
    sqlx::query(
        "UPDATE configuracao SET valor = '{\"feriados\":\"nenhum\"}' WHERE chave = 'controlador'",
    )
    .execute(b.pool())
    .await
    .unwrap();
    let e = incidente::config(&b).await.unwrap_err();
    assert_eq!(e.codigo(), "configuracao.ilegivel");
    let g = salvar_config(&b, &c, &Autor::sistema()).await.unwrap();
    assert_eq!(g.feriados, c.feriados);
    assert_eq!(incidente::config(&b).await.unwrap(), g);
}

/// O passo gravado que nao se le nao some do livro (o registro e' de 5 anos): a leitura diz o que houve.
#[tokio::test]
async fn passo_que_nao_se_le_e_erro_e_nao_some_do_livro() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-27").await;
    sqlx::query(
        "INSERT INTO incidente_passo (marca, incidente_id, tipo, dados, em)
         VALUES ('m1', ?, 'avaliacao', '{\"categorias\":[\"inventada\"]}', '2026-11-27T12:00:00Z')",
    )
    .bind(i.id)
    .execute(b.pool())
    .await
    .unwrap();
    let r = incidente::ler(&b, i.id).await;
    assert!(
        matches!(r, Err(Erro::Conflito("incidente.ilegivel"))),
        "{r:?}"
    );
    // no livro ele aparece marcado, e os prazos dos outros continuam la'
    let outro = registrar(&b, "2026-11-26").await;
    let livro = incidente::listar(&b, AGORA).await.unwrap().itens;
    let quais: Vec<_> = livro
        .iter()
        .map(|x| (x.id, x.ilegivel, x.proximo_prazo.is_some()))
        .collect();
    assert_eq!(quais, vec![(i.id, true, false), (outro.id, false, true)]);
}

/// O prazo do complemento conta do dia do comunicado: dia que nao se le e' erro, e nao um incidente sem esse prazo.
#[tokio::test]
async fn dia_do_comunicado_que_nao_se_le_nao_some_com_o_prazo() {
    let b = banco().await;
    let i = registrar(&b, "2026-11-27").await;
    sqlx::query(
        "INSERT INTO incidente_passo (marca, incidente_id, tipo, dados, em)
         VALUES ('m1', ?, 'comunicado_anpd', '{\"em\":\"xx\"}', '2026-11-27T12:00:00Z')",
    )
    .bind(i.id)
    .execute(b.pool())
    .await
    .unwrap();
    let r = incidente::ler(&b, i.id).await;
    assert!(
        matches!(r, Err(Erro::Conflito("incidente.ilegivel"))),
        "{r:?}"
    );
}

/// Faltou luz no meio de uma linha do livro: a linha seguinte nao cola no resto, e o que nao se le vai para a trilha.
#[tokio::test]
async fn linha_cortada_no_livro_nao_engole_a_seguinte_e_aparece_na_trilha() {
    let (p, b, chave) = apoio::em_arquivo("livro-cortado").await;
    let db = p.arq("crm.db");
    let c = backup::fazer(&b, &p.arq("backup"), AGORA, &Autor::sistema())
        .await
        .unwrap();
    std::fs::write(
        incidente::caminho_dos_incidentes(&db),
        "{\"v\":1,\"n\":\"ab",
    )
    .unwrap();
    registrar(&b, "2026-11-27").await;
    b.fechar().await;
    let s = Segredo::de_arquivo(&p.arq("crm.segredo")).unwrap();
    backup::restaurar(&p.arq("backup").join(&c.nome), &db, &s, AGORA)
        .await
        .unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    assert_eq!(incidente::listar(&b, AGORA).await.unwrap().itens.len(), 1);
    let ilegivel = "SELECT count(*) FROM evento WHERE tipo = 'incidente.arquivo_ilegivel'";
    assert_eq!(apoio::contar(&b, ilegivel).await, 1);
    b.fechar().await;
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    assert_eq!(apoio::contar(&b, ilegivel).await, 1, "um aviso so'");
    b.fechar().await;
}
