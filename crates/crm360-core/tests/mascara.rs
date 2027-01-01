// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mascara de dado pessoal para quem nao ve (perfil consulta), aplicada no nucleo, e a trilha de quem viu sem
//! mascara. Documentos: os ficticios de `higiene_documentos.txt`. Telefones: ficticios.

use crm360_core::banco::Banco;
use crm360_core::evento::Autor;
use crm360_core::pessoa::{self, Visao};
use crm360_core::{mascara, usuario, visto};
use crm360_tipos::acesso::{BuscaVistos, NovoUsuario, Perfil};
use crm360_tipos::negocio::{EstadoNegocio, Negocio};
use crm360_tipos::pessoa::{
    BuscaPessoas, Contato, Endereco, Evento, PessoaEntrada, TipoContato, TipoPessoa,
};
use crm360_tipos::tarefa::{EstadoTarefa, Tarefa, TipoTarefa};
use serde_json::json;
use time::macros::datetime;
use time::OffsetDateTime;

const CPF: &str = "529.982.247-25";

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn agora() -> OffsetDateTime {
    datetime!(2026-11-26 15:00 UTC)
}

fn contato(tipo: TipoContato, valor: &str) -> Contato {
    Contato {
        id: None,
        tipo,
        valor: valor.into(),
        rotulo: String::new(),
        principal: false,
    }
}

async fn usuario(b: &Banco, login: &str) -> i64 {
    usuario::criar(
        b,
        NovoUsuario {
            login: login.into(),
            nome: format!("Usuario {login}"),
            perfil: Perfil::Vendedor,
            senha: "senha provisoria longa".into(),
            email: String::new(),
        },
        &Autor::sistema(),
    )
    .await
    .unwrap()
}

fn ficha_completa() -> PessoaEntrada {
    PessoaEntrada {
        nome: "Helena Prado".into(),
        documento: CPF.into(),
        nascimento: "1990-05-12".into(),
        observacao: "Prefere ligacao depois das 18h; marido se chama Joao".into(),
        contatos: vec![
            contato(TipoContato::Whatsapp, "(34) 99911-2233"),
            contato(TipoContato::Email, "helena.prado@exemplo.com.br"),
            contato(TipoContato::Site, "https://exemplo.com.br"),
        ],
        enderecos: vec![Endereco {
            id: None,
            rotulo: "casa".into(),
            cep: "38400-123".into(),
            logradouro: "Rua das Acacias".into(),
            numero: "1234".into(),
            complemento: "apto 51".into(),
            bairro: "Centro".into(),
            cidade: "Uberlandia".into(),
            uf: "MG".into(),
            principal: true,
        }],
        ..Default::default()
    }
}

fn evento(tipo: &str, dados: serde_json::Value) -> Evento {
    Evento {
        id: 1,
        em: "2026-11-26T15:00:00Z".into(),
        tipo: tipo.into(),
        pessoa_id: Some(1),
        usuario_id: None,
        autor: String::new(),
        dados,
        origem: "humano".into(),
        anonimizado: false,
        oculto: false,
    }
}

// ------------------------------------------------------------------ por tipo

#[test]
fn documento_mostra_o_comeco_e_o_digito_e_nunca_o_meio() {
    assert_eq!(mascara::documento("52998224725"), "529.***.***-25");
    assert_eq!(mascara::documento("11222333000181"), "11.***.***/****-81");
    assert_eq!(mascara::documento("12ABC34501DE35"), "12.***.***/****-35");
    assert_eq!(
        mascara::documento("123"),
        "***",
        "forma desconhecida nao mostra nada"
    );
    assert_eq!(mascara::documento(""), "");
}

#[test]
fn telefone_mostra_o_ddd_e_os_quatro_ultimos() {
    assert_eq!(mascara::telefone("(34) 99911-2233"), "(34) *****-2233");
    assert_eq!(mascara::telefone("+55 34 3211-2233"), "(34) ****-2233");
    assert_eq!(mascara::telefone("99911-2233"), "*****-2233");
    assert_eq!(mascara::telefone("+1 415 555 2671"), "+*******2671");
    assert_eq!(mascara::telefone("12"), "***");
    assert_eq!(mascara::telefone(""), "");
}

#[test]
fn email_mostra_o_comeco_do_nome_e_do_dominio() {
    assert_eq!(
        mascara::email("helena.prado@exemplo.com.br"),
        "he***@e***.com.br"
    );
    assert_eq!(mascara::email("ana@gmail.com"), "a***@g***.com");
    assert_eq!(mascara::email("sem-arroba"), "***");
    assert_eq!(mascara::email(""), "");
}

#[test]
fn cep_e_nascimento() {
    assert_eq!(mascara::cep("38400-123"), "38400-***");
    assert_eq!(mascara::cep("x"), "***");
    assert_eq!(mascara::nascimento("1990-05-12"), "**/**/****");
    assert_eq!(mascara::nascimento(""), "");
}

#[test]
fn contato_mascara_telefone_e_email_e_deixa_site_e_rede() {
    assert_eq!(
        mascara::contato(TipoContato::Telefone, "(34) 3211-2233"),
        "(34) ****-2233"
    );
    assert_eq!(
        mascara::contato(TipoContato::Whatsapp, "(34) 99911-2233"),
        "(34) *****-2233"
    );
    assert_eq!(
        mascara::contato(TipoContato::Email, "ana@gmail.com"),
        "a***@g***.com"
    );
    assert_eq!(
        mascara::contato(TipoContato::Site, "https://exemplo.com.br"),
        "https://exemplo.com.br"
    );
    assert_eq!(mascara::contato(TipoContato::Rede, "@helena"), "@helena");
}

#[test]
fn endereco_fica_so_com_cidade_uf_e_o_comeco_do_cep() {
    let mut e = ficha_completa().enderecos.remove(0);
    mascara::endereco(&mut e);
    assert_eq!(e.logradouro, "");
    assert_eq!(e.numero, "");
    assert_eq!(e.complemento, "");
    assert_eq!(e.bairro, "");
    assert_eq!(e.cep, "38400-***");
    assert_eq!((e.cidade.as_str(), e.uf.as_str()), ("Uberlandia", "MG"));
    assert_eq!(e.rotulo, "casa");
    assert!(e.principal);
}

#[test]
fn evento_fica_so_com_as_chaves_que_nao_sao_texto_livre() {
    let mut e = evento(
        "entrada.aceita",
        json!({"entrada_id": 3, "origem": "Site", "utm_source": "google", "mensagem": "Meu CPF e 529.982.247-25",
               "empresa": "Prado ME", "pagina": "https://x/?email=a@b.c", "referencia": "https://y"}),
    );
    mascara::evento(&mut e);
    assert!(e.oculto);
    assert_eq!(
        e.dados,
        json!({"entrada_id": 3, "origem": "Site", "utm_source": "google"})
    );

    let mut nota = evento("pessoa.nota", json!({"texto": "Ligou chorando"}));
    mascara::evento(&mut nota);
    assert!(nota.oculto);
    assert_eq!(nota.dados, json!({}));

    // chave que o mapa nao conhece nasce escondida
    let mut novo = evento(
        "tarefa.feita",
        json!({"titulo": "Ligar", "resultado": "Atendeu", "nova": "x"}),
    );
    mascara::evento(&mut novo);
    assert_eq!(novo.dados, json!({"titulo": "Ligar"}));

    // sem nada a esconder, nao marca
    let mut limpo = evento(
        "pessoa.estagio",
        json!({"de": "interessado", "para": "cliente"}),
    );
    mascara::evento(&mut limpo);
    assert!(!limpo.oculto);
    assert_eq!(limpo.dados, json!({"de": "interessado", "para": "cliente"}));
}

#[test]
fn negocio_e_tarefa_perdem_o_texto_livre() {
    let mut n = Negocio {
        id: 1,
        pessoa_id: 1,
        pessoa_nome: "Helena".into(),
        funil_id: 1,
        funil_nome: "Vendas".into(),
        etapa_id: 1,
        etapa_nome: "Proposta".into(),
        titulo: "Kit".into(),
        valor_centavos: 100,
        previsao: String::new(),
        responsavel_id: None,
        responsavel_nome: String::new(),
        estado: EstadoNegocio::Perdido,
        motivo_perda_id: Some(1),
        motivo_perda: "Preco".into(),
        motivo_texto: "Separou do marido".into(),
        fechado_em: None,
        etapa_desde: String::new(),
        dias_na_etapa: 0,
        parado: false,
        rev: 1,
        criado_em: String::new(),
        campos: Vec::new(),
        exemplo: false,
    };
    mascara::negocio(&mut n);
    assert_eq!(n.motivo_texto, "");
    assert_eq!(n.motivo_perda, "Preco");
    let mut t = Tarefa {
        id: 1,
        titulo: "Ligar".into(),
        tipo: TipoTarefa::Ligacao,
        dia: "2026-11-26".into(),
        hora: String::new(),
        pessoa_id: Some(1),
        pessoa_nome: "Helena".into(),
        negocio_id: None,
        negocio_titulo: String::new(),
        responsavel_id: 1,
        responsavel_nome: String::new(),
        estado: EstadoTarefa::Feita,
        resultado: "Disse que esta doente".into(),
        concluida_em: None,
        atrasada: false,
        rev: 1,
        criado_em: String::new(),
        criado_por: None,
        exemplo: false,
    };
    mascara::tarefa(&mut t);
    assert_eq!(t.resultado, "");
    assert_eq!(t.titulo, "Ligar");
}

#[test]
fn quem_grava_ficha_ve_o_dado_pessoal() {
    // a ficha mascarada nao serve para editar: o endereco e a observacao voltariam vazios e a lista que vem e' a
    // que fica. Perfil que escreve sem ver dado pessoal precisa de outro desenho antes de existir.
    use crm360_tipos::acesso::Permissao;
    for p in Perfil::TODOS {
        if p.pode(Permissao::PessoaEscrever) {
            assert!(p.pode(Permissao::DadoPessoalVer), "{p:?}");
        }
    }
}

// ------------------------------------------------------------------ na ficha e na lista

#[tokio::test]
async fn ficha_mascarada_tira_endereco_observacao_e_texto_das_notas() {
    let b = banco().await;
    let g = pessoa::salvar(&b, None, ficha_completa(), &Autor::sistema())
        .await
        .unwrap();
    pessoa::nota(&b, g.id, "Contou que esta gravida", &Autor::sistema())
        .await
        .unwrap();

    let f = pessoa::ficha(&b, g.id, Visao { ver_pii: false }, agora())
        .await
        .unwrap();
    assert!(f.mascarado);
    assert_eq!(f.pessoa.documento, "529.***.***-25");
    assert_eq!(f.pessoa.nascimento, "**/**/****");
    assert_eq!(f.pessoa.observacao, "");
    let valores: Vec<&str> = f.contatos.iter().map(|c| c.valor.as_str()).collect();
    assert!(valores.contains(&"(34) *****-2233"), "{valores:?}");
    assert!(valores.contains(&"he***@e***.com.br"), "{valores:?}");
    assert!(valores.contains(&"https://exemplo.com.br"), "{valores:?}");
    assert_eq!(f.enderecos[0].logradouro, "");
    assert_eq!(f.enderecos[0].cidade, "Uberlandia");
    let nota = f.eventos.iter().find(|e| e.tipo == "pessoa.nota").unwrap();
    assert!(nota.oculto);
    assert!(nota.dados.get("texto").is_none());
    // tudo serializado: nenhum pedaco do que se esconde
    let tudo = serde_json::to_string(&f).unwrap();
    for segredo in [
        "52998224725",
        "99911",
        "helena.prado",
        "Acacias",
        "1234",
        "apto 51",
        "Centro",
        "gravida",
        "Joao",
        "1990",
    ] {
        assert!(!tudo.contains(segredo), "{segredo} vazou: {tudo}");
    }

    // a mesma ficha para quem ve: inteira
    let f = pessoa::ficha(&b, g.id, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert!(!f.mascarado);
    assert_eq!(f.pessoa.documento, "52998224725");
    assert_eq!(f.enderecos[0].logradouro, "Rua das Acacias");
    let nota = f.eventos.iter().find(|e| e.tipo == "pessoa.nota").unwrap();
    assert!(!nota.oculto);
    assert_eq!(nota.dados["texto"], "Contou que esta gravida");
}

#[tokio::test]
async fn linha_do_tempo_mascarada_pela_pagina_seguinte_tambem() {
    let b = banco().await;
    let g = pessoa::salvar(&b, None, ficha_completa(), &Autor::sistema())
        .await
        .unwrap();
    pessoa::nota(&b, g.id, "Texto sigiloso", &Autor::sistema())
        .await
        .unwrap();
    let p = pessoa::eventos_do_grupo(&b, g.id, None, None, 50, Visao { ver_pii: false })
        .await
        .unwrap();
    let nota = p.itens.iter().find(|e| e.tipo == "pessoa.nota").unwrap();
    assert!(nota.oculto);
    assert!(!serde_json::to_string(&p).unwrap().contains("sigiloso"));
    let p = pessoa::eventos_do_grupo(&b, g.id, None, None, 50, Visao { ver_pii: true })
        .await
        .unwrap();
    assert!(serde_json::to_string(&p).unwrap().contains("sigiloso"));
}

#[tokio::test]
async fn contato_mascarado_devolvido_continua_o_gravado_com_a_mascara_nova() {
    let b = banco().await;
    let g = pessoa::salvar(&b, None, ficha_completa(), &Autor::sistema())
        .await
        .unwrap();
    let vista = pessoa::ficha(&b, g.id, Visao { ver_pii: false }, agora())
        .await
        .unwrap();
    let edit = PessoaEntrada {
        nome: "Helena Prado".into(),
        documento: vista.pessoa.documento.clone(),
        nascimento: vista.pessoa.nascimento.clone(),
        contatos: vista
            .contatos
            .iter()
            .map(|c| Contato {
                id: Some(c.id),
                ..contato(c.tipo, &c.valor)
            })
            .collect(),
        rev: g.rev,
        ..Default::default()
    };
    pessoa::salvar(&b, Some(g.id), edit, &Autor::sistema())
        .await
        .unwrap();
    let f = pessoa::ficha(&b, g.id, Visao { ver_pii: true }, agora())
        .await
        .unwrap();
    assert_eq!(f.pessoa.documento, "52998224725");
    assert_eq!(f.pessoa.nascimento, "1990-05-12");
    let mut valores: Vec<String> = f.contatos.iter().map(|c| c.valor.clone()).collect();
    valores.sort();
    assert_eq!(
        valores,
        [
            "(34) 99911-2233",
            "helena.prado@exemplo.com.br",
            "https://exemplo.com.br"
        ]
    );
}

#[tokio::test]
async fn lista_mascarada_com_a_mesma_mascara_da_ficha() {
    let b = banco().await;
    pessoa::salvar(&b, None, ficha_completa(), &Autor::sistema())
        .await
        .unwrap();
    let r = pessoa::listar(
        &b,
        &BuscaPessoas::default(),
        Visao { ver_pii: false },
        agora(),
    )
    .await
    .unwrap();
    assert_eq!(r.itens[0].telefone, "(34) *****-2233");
    assert_eq!(r.itens[0].email, "he***@e***.com.br");
}

#[tokio::test]
async fn busca_so_casa_documento_e_contato_inteiros() {
    let b = banco().await;
    pessoa::salvar(&b, None, ficha_completa(), &Autor::sistema())
        .await
        .unwrap();
    let achar = |texto: &str| {
        let b = b.clone();
        let texto = texto.to_string();
        async move {
            pessoa::listar(
                &b,
                &BuscaPessoas {
                    texto,
                    ..Default::default()
                },
                Visao { ver_pii: false },
                agora(),
            )
            .await
            .unwrap()
            .itens
            .len()
        }
    };
    assert_eq!(achar(CPF).await, 1, "documento inteiro acha");
    assert_eq!(achar("34999112233").await, 1, "telefone inteiro acha");
    assert_eq!(achar("helena.prado@exemplo.com.br").await, 1);
    // pedaco nunca acha: nao da' para adivinhar o documento ou o numero aos poucos
    for pedaco in [
        "529982",
        "5299822472",
        "99911",
        "999112233",
        "helena.prado@",
        "@exemplo.com.br",
    ] {
        assert_eq!(achar(pedaco).await, 0, "{pedaco}");
    }
}

#[tokio::test]
async fn pessoa_juridica_mascara_o_cnpj() {
    let b = banco().await;
    let g = pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            tipo: TipoPessoa::Juridica,
            nome: "Prado Comercio".into(),
            documento: "11.222.333/0001-81".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let f = pessoa::ficha(&b, g.id, Visao { ver_pii: false }, agora())
        .await
        .unwrap();
    assert_eq!(f.pessoa.documento, "11.***.***/****-81");
}

// ------------------------------------------------------------------ quem viu

#[tokio::test]
async fn quem_viu_a_ficha_conta_uma_linha_por_dia_com_as_vezes() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let bia = usuario(&b, "bia").await;
    let p = pessoa::salvar(&b, None, ficha_completa(), &Autor::sistema())
        .await
        .unwrap()
        .id;
    let q = pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            nome: "Maria Lima".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap()
    .id;
    visto::ficha(&b, ana, p, datetime!(2026-11-26 12:00 UTC))
        .await
        .unwrap();
    visto::ficha(&b, ana, p, datetime!(2026-11-26 18:30 UTC))
        .await
        .unwrap();
    // 02:30 UTC do dia 27 ainda e' dia 26 em Brasilia
    visto::ficha(&b, ana, p, datetime!(2026-11-27 02:30 UTC))
        .await
        .unwrap();
    visto::ficha(&b, ana, p, datetime!(2026-11-27 13:00 UTC))
        .await
        .unwrap();
    visto::ficha(&b, bia, q, datetime!(2026-11-27 14:00 UTC))
        .await
        .unwrap();
    // a lista do dia: aparece sem filtro e some no filtro por ficha
    visto::lista(&b, bia, 3, datetime!(2026-11-27 14:01 UTC))
        .await
        .unwrap();

    let r = visto::relatorio(&b, &BuscaVistos::default()).await.unwrap();
    let linhas: Vec<(String, i64, i64, i64)> = r
        .fichas
        .iter()
        .map(|v| (v.dia.clone(), v.usuario_id, v.pessoa_id, v.vezes))
        .collect();
    assert_eq!(
        linhas,
        [
            ("2026-11-27".into(), bia, q, 1),
            ("2026-11-27".into(), ana, p, 1),
            ("2026-11-26".into(), ana, p, 3),
        ]
    );
    let dia26 = &r.fichas[2];
    assert_eq!(dia26.primeiro_em, "2026-11-26T12:00:00Z");
    assert_eq!(dia26.ultimo_em, "2026-11-27T02:30:00Z");
    assert_eq!(dia26.usuario_nome, "Usuario ana");
    assert_eq!(dia26.pessoa_nome, "Helena Prado");
    assert!(!r.cortado);
    assert_eq!(r.listas.len(), 1);

    let so_ana = visto::relatorio(
        &b,
        &BuscaVistos {
            usuario_id: Some(ana),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(so_ana.fichas.len(), 2);
    let so_q = visto::relatorio(
        &b,
        &BuscaVistos {
            pessoa_id: Some(q),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(so_q.fichas.len(), 1);
    assert!(so_q.listas.is_empty(), "filtro por ficha nao traz a lista");
    let periodo = visto::relatorio(
        &b,
        &BuscaVistos {
            desde: Some("2026-11-27".into()),
            ate: Some("2026-11-27".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(periodo.fichas.len(), 2);
}

#[tokio::test]
async fn quem_viu_a_lista_soma_consultas_e_linhas_do_dia() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    visto::lista(&b, ana, 50, datetime!(2026-11-26 12:00 UTC))
        .await
        .unwrap();
    visto::lista(&b, ana, 7, datetime!(2026-11-26 12:01 UTC))
        .await
        .unwrap();
    visto::lista(&b, ana, 0, datetime!(2026-11-26 12:02 UTC))
        .await
        .unwrap();
    let r = visto::relatorio(&b, &BuscaVistos::default()).await.unwrap();
    assert_eq!(r.listas.len(), 1);
    assert_eq!((r.listas[0].consultas, r.listas[0].linhas), (3, 57));
    assert_eq!(r.listas[0].ultimo_em, "2026-11-26T12:02:00Z");
}

#[tokio::test]
async fn registro_de_quem_viu_so_cresce_e_guarda_um_ano() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let p = pessoa::salvar(&b, None, ficha_completa(), &Autor::sistema())
        .await
        .unwrap()
        .id;
    visto::ficha(&b, ana, p, datetime!(2025-11-20 12:00 UTC))
        .await
        .unwrap();
    visto::lista(&b, ana, 5, datetime!(2025-11-20 12:00 UTC))
        .await
        .unwrap();
    for sql in [
        "UPDATE visto_ficha SET vezes = 0",
        "UPDATE visto_ficha SET pessoa_id = pessoa_id + 1",
        "UPDATE visto_ficha SET dia = '2025-11-21'",
        "UPDATE visto_ficha SET primeiro_em = '2020-01-01T00:00:00Z'",
        "UPDATE visto_lista SET linhas = 1",
        "DELETE FROM visto_ficha",
        "DELETE FROM visto_lista",
    ] {
        let e = sqlx::query(sql).execute(b.pool()).await;
        let msg = format!("{e:?}");
        assert!(
            msg.contains("visto_so_cresce") || msg.contains("visto_na_guarda"),
            "{sql}: {msg}"
        );
    }
    // dentro de um ano, o expurgo nao tira nada
    assert_eq!(
        visto::expurgar(&b, datetime!(2026-11-19 12:00 UTC))
            .await
            .unwrap(),
        0
    );
    // passou um ano do registro: o primeiro registro do dia novo leva os vencidos (a ficha sozinha, sem a lista)
    visto::ficha(&b, ana, p, datetime!(2026-11-26 12:00 UTC))
        .await
        .unwrap();
    let r = visto::relatorio(&b, &BuscaVistos::default()).await.unwrap();
    assert_eq!(r.fichas.len(), 1, "{:?}", r.fichas);
    assert_eq!(r.fichas[0].dia, "2026-11-26");
    visto::lista(&b, ana, 1, datetime!(2026-11-26 12:00 UTC))
        .await
        .unwrap();
    let r = visto::relatorio(&b, &BuscaVistos::default()).await.unwrap();
    assert_eq!(r.listas.len(), 1);
    assert_eq!(r.listas[0].dia, "2026-11-26");
}

#[tokio::test]
async fn quem_viu_ficha_anonimizada_mostra_o_marcador() {
    let b = banco().await;
    let ana = usuario(&b, "ana").await;
    let p = pessoa::salvar(&b, None, ficha_completa(), &Autor::sistema())
        .await
        .unwrap()
        .id;
    visto::ficha(&b, ana, p, agora()).await.unwrap();
    sqlx::query("UPDATE pessoa SET nome = '[anonimizado]' WHERE id = ?")
        .bind(p)
        .execute(b.pool())
        .await
        .unwrap();
    let r = visto::relatorio(&b, &BuscaVistos::default()).await.unwrap();
    assert_eq!(r.fichas[0].pessoa_nome, "[anonimizado]");
}

#[tokio::test]
async fn filtro_de_dia_invalido_e_recusado() {
    let b = banco().await;
    let r = visto::relatorio(
        &b,
        &BuscaVistos {
            desde: Some("ontem".into()),
            ..Default::default()
        },
    )
    .await;
    assert!(r.is_err());
}
