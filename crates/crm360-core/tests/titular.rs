// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Direitos do titular: pedido com prazo, exportar tudo, anonimizar pelo mapa e a lista de supressao.

mod apoio;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_core::banco::Banco;
use crm360_core::cofre::{self, Segredo};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::titular::{self, Destino, Grupo, MAPA, MARCADOR};
use crm360_core::{backup, entrada, importacao, mescla, negocio, pessoa, tempo};
use crm360_tipos::entrada::{Aceitar, AlteraOrigem, Envio, NovaOrigem, TipoOrigem};
use crm360_tipos::importacao::PedidoImportacao;
use crm360_tipos::mescla::PedidoMescla;
use crm360_tipos::negocio::NovoNegocio;
use crm360_tipos::pessoa::{Contato, Endereco, PessoaEntrada, TipoContato};
use crm360_tipos::titular::{
    AcaoPedido, CanalPedido, EstadoPedido, FormatoExportacao, MotivoRecusa, NovoPedido,
    PedidoAnonimizacao, PrazoTitular, RespostaPedido, TipoPedido,
};
use serde_json::Value;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};

const CPF: &str = "52998224725";
const FONE: &str = "(11) 98765-4321";
const EMAIL: &str = "helena.prado@exemplo.com.br";
/// 27/11/2026 12h em Brasilia.
const AGORA: OffsetDateTime = datetime!(2026-11-27 15:00:00 UTC);

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

async fn usuario(b: &Banco, login: &str) -> Autor {
    Autor::usuario(b.criar_usuario_para_teste(login, true).await.unwrap())
}

fn contato(tipo: TipoContato, valor: &str) -> Contato {
    Contato {
        id: None,
        tipo,
        valor: valor.into(),
        rotulo: "casa".into(),
        principal: false,
    }
}

async fn ficha(b: &Banco, nome: &str) -> i64 {
    let e = PessoaEntrada {
        nome: nome.into(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

/// O PDF anexado a Helena (o nome do arquivo tem o nome dela).
const PDF_HELENA: &[u8] = b"%PDF-1.7\n% RG da titular\n%%EOF\n";

/// A titular com tudo: documento, contatos, endereco, etiqueta, campo customizado, nota, anexo, negocio aberto e
/// ganho, tarefas.
async fn helena(b: &Banco) -> i64 {
    crm360_core::campo::criar(
        b,
        &crm360_tipos::campo::NovoCampo {
            rotulo: "Apelido".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let e = PessoaEntrada {
        campos: [("apelido".to_string(), "Leninha".to_string())].into(),
        nome: "Helena Prado".into(),
        documento: CPF.into(),
        nascimento: "1990-05-04".into(),
        origem: "Feira do bairro".into(),
        observacao: "=HYPERLINK(\"http://x\")".into(),
        contatos: vec![
            contato(TipoContato::Whatsapp, FONE),
            contato(TipoContato::Email, EMAIL),
        ],
        enderecos: vec![Endereco {
            cep: "01310-100".into(),
            logradouro: "Avenida Paulista".into(),
            numero: "1000".into(),
            cidade: "Sao Paulo".into(),
            uf: "SP".into(),
            ..Default::default()
        }],
        tags: vec!["gestante".into()],
        ignorar_parecidas: true,
        ..Default::default()
    };
    let id = pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id;
    pessoa::nota(b, id, "Falou que o marido Joao decide", &Autor::sistema())
        .await
        .unwrap();
    crm360_core::anexo::anexar(
        b,
        id,
        &crm360_tipos::anexo::NovoAnexo {
            nome: "RG Helena Prado.pdf".into(),
            conteudo: BASE64.encode(PDF_HELENA),
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    for titulo in ["Cozinha planejada", "Armario Helena"] {
        negocio::criar(
            b,
            &NovoNegocio {
                pessoa_id: id,
                titulo: titulo.into(),
                valor_centavos: 150_000,
                previsao: String::new(),
                responsavel_id: None,
                etapa_id: None,
                campos: Default::default(),
                chave_pedido: String::new(),
            },
            &Autor::sistema(),
        )
        .await
        .unwrap();
    }
    let ganho: (i64, i64) = sqlx::query_as(
        "SELECT id, rev FROM negocio WHERE pessoa_id = ? AND titulo = 'Armario Helena'",
    )
    .bind(id)
    .fetch_one(b.pool())
    .await
    .unwrap();
    negocio::ganhar(b, ganho.0, ganho.1, &Autor::sistema())
        .await
        .unwrap();
    let resp = b.criar_usuario_para_teste("resp", true).await.unwrap();
    for (titulo, estado, resultado) in [
        ("Ligar para a Helena", "aberta", ""),
        ("Visita Helena", "feita", "Atendeu o marido"),
    ] {
        sqlx::query(
            "INSERT INTO tarefa (titulo, tipo, dia, pessoa_id, responsavel_id, estado, resultado, concluida_em,
                                 criado_em, atualizado_em)
             VALUES (?, 'ligacao', '2026-11-30', ?, ?, ?, ?, CASE WHEN ? = 'feita' THEN '2026-11-27T10:00:00Z' END,
                     '2026-11-27T10:00:00Z', '2026-11-27T10:00:00Z')",
        )
        .bind(titulo)
        .bind(id)
        .bind(resp)
        .bind(estado)
        .bind(resultado)
        .bind(estado)
        .execute(b.pool())
        .await
        .unwrap();
    }
    id
}

async fn canal(b: &Banco) -> i64 {
    let c = entrada::criar_origem(
        b,
        &NovaOrigem {
            tipo: TipoOrigem::Formulario,
            nome: "Site".into(),
            pede_marketing: false,
            sites: Vec::new(),
        },
        &Autor::sistema(),
        tempo::agora(),
    )
    .await
    .unwrap()
    .origem;
    entrada::alterar_origem(
        b,
        c.id,
        &AlteraOrigem {
            nome: c.nome,
            ativo: true,
            pede_marketing: false,
            sites: Vec::new(),
            rev: c.rev,
        },
        &Autor::sistema(),
        tempo::agora(),
    )
    .await
    .unwrap();
    c.id
}

async fn enviar(b: &Banco, origem: i64, nome: &str, email: &str, mensagem: &str) -> i64 {
    let e = Envio {
        nome: nome.into(),
        email: email.into(),
        mensagem: mensagem.into(),
        utm_term: "cozinha helena".into(),
        ..Default::default()
    };
    entrada::receber(b, origem, "", &e, tempo::agora())
        .await
        .unwrap()
        .id
}

fn novo(tipo: TipoPedido) -> NovoPedido {
    NovoPedido {
        tipo,
        canal: CanalPedido::Email,
        recebido_em: String::new(),
    }
}

async fn eliminacao(b: &Banco, pessoa_id: i64, eu: &Autor) -> i64 {
    titular::abrir_pedido(b, pessoa_id, &novo(TipoPedido::Eliminacao), eu, AGORA)
        .await
        .unwrap()
        .id
}

async fn anonimizar(b: &Banco, pessoa_id: i64, eu: &Autor) -> Vec<i64> {
    let pedido_id = eliminacao(b, pessoa_id, eu).await;
    let hash = titular::previa(b, pessoa_id).await.unwrap().hash;
    titular::anonimizar(
        b,
        pessoa_id,
        &PedidoAnonimizacao {
            pedido_id,
            hash,
            ..Default::default()
        },
        eu,
        tempo::agora(),
    )
    .await
    .unwrap()
    .fichas
}

async fn contar(b: &Banco, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(b.pool())
        .await
        .unwrap()
}

fn conflito<T: std::fmt::Debug>(r: Result<T, Erro>) -> &'static str {
    match r {
        Err(Erro::Conflito(c)) => c,
        outro => panic!("esperava conflito, veio {outro:?}"),
    }
}

fn campo<T: std::fmt::Debug>(r: Result<T, Erro>) -> (String, &'static str) {
    match r {
        Err(Erro::Campos(v)) => (v[0].campo.clone(), v[0].codigo),
        outro => panic!("esperava erro de campo, veio {outro:?}"),
    }
}

async fn grupo(b: &Banco, id: i64) -> Grupo {
    let mut c = b.pool().acquire().await.unwrap();
    titular::grupo(&mut c, id).await.unwrap()
}

async fn mesclar(b: &Banco, ficou: i64, saiu: i64) -> i64 {
    let mut p = PedidoMescla {
        ficou_id: ficou,
        saiu_id: saiu,
        ..Default::default()
    };
    p.hash = mescla::planejar(b, &p).await.unwrap().hash;
    mescla::mesclar(b, &p, &Autor::sistema(), tempo::agora())
        .await
        .unwrap()
}

// ------------------------------------------------------------------ o mapa

#[tokio::test]
async fn o_mapa_tem_toda_coluna_de_toda_tabela_e_nada_a_mais() {
    let b = banco().await;
    let vivas: BTreeSet<(String, String)> = sqlx::query_as(
        "SELECT m.name, p.name FROM sqlite_master m, pragma_table_info(m.name) p
         WHERE m.type = 'table' AND m.name NOT LIKE 'sqlite_%' AND m.name <> '_sqlx_migrations'",
    )
    .fetch_all(b.pool())
    .await
    .unwrap()
    .into_iter()
    .collect();
    let no_mapa: BTreeSet<(String, String)> = MAPA
        .iter()
        .flat_map(|t| {
            t.colunas
                .iter()
                .map(|(c, _)| (t.nome.to_string(), c.to_string()))
        })
        .collect();
    let sem_destino: Vec<_> = vivas.difference(&no_mapa).collect();
    let a_mais: Vec<_> = no_mapa.difference(&vivas).collect();
    assert!(
        sem_destino.is_empty(),
        "coluna sem destino no mapa: {sem_destino:?}"
    );
    assert!(
        a_mais.is_empty(),
        "o mapa tem coluna que nao existe: {a_mais:?}"
    );
    // e nenhuma tabela repetida
    let nomes: Vec<&str> = MAPA.iter().map(|t| t.nome).collect();
    let unicos: BTreeSet<&str> = nomes.iter().copied().collect();
    assert_eq!(nomes.len(), unicos.len());
}

/// As linhas do titular por tabela, pela chave primaria (texto do JSON da linha sem as colunas da chave).
async fn retrato(b: &Banco, g: &Grupo) -> BTreeMap<String, BTreeMap<String, Value>> {
    let mut c = b.pool().acquire().await.unwrap();
    let mut r = BTreeMap::new();
    for t in MAPA {
        let mut linhas = BTreeMap::new();
        for l in t.linhas(&mut c, g).await.unwrap() {
            let chave: Vec<String> = t
                .ordem
                .split(',')
                .map(|k| l[k.trim()].to_string())
                .collect();
            linhas.insert(chave.join("|"), l);
        }
        r.insert(t.nome.to_string(), linhas);
    }
    r
}

#[tokio::test]
async fn a_anonimizacao_faz_com_cada_coluna_o_que_o_mapa_diz() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    let origem = canal(&b).await;
    let sem_ficha = enviar(&b, origem, "Helena Prado", EMAIL, "Quero orcamento").await;
    // vinculo nos dois sentidos: ela numa empresa, e outra pessoa ligada a ela
    let loja = ficha(&b, "Prado Moveis").await;
    let vizinha = ficha(&b, "Vizinha").await;
    sqlx::query(
        "INSERT INTO vinculo (pessoa_id, empresa_id, cargo) VALUES (?, ?, 'socia'), (?, ?, 'indicada pela Helena')",
    )
    .bind(id)
    .bind(loja)
    .bind(vizinha)
    .bind(id)
    .execute(b.pool())
    .await
    .unwrap();
    let g = grupo(&b, id).await;
    assert!(g.entradas.contains(&sem_ficha));
    let antes = retrato(&b, &g).await;
    assert_eq!(antes["vinculo"].len(), 2);
    for t in [
        "pessoa",
        "pessoa_contato",
        "pessoa_endereco",
        "pessoa_tag",
        "evento",
        "negocio",
        "tarefa",
        "entrada",
        "anexo",
        "anexo_conteudo",
        "campo_valor",
    ] {
        assert!(!antes[t].is_empty(), "o teste precisa de linha em {t}");
    }
    anonimizar(&b, id, &eu).await;
    let depois = retrato(&b, &g).await;
    for t in MAPA {
        let (a, d) = (&antes[t.nome], &depois[t.nome]);
        for (chave, la) in a {
            let apagada = t.colunas.iter().all(|(_, x)| *x == Destino::Apaga);
            if apagada {
                assert!(!d.contains_key(chave), "{}: a linha {chave} ficou", t.nome);
                continue;
            }
            let ld = d
                .get(chave)
                .unwrap_or_else(|| panic!("{}: a linha {chave} sumiu", t.nome));
            for (col, destino) in t.colunas {
                match destino {
                    Destino::Vira(v) => {
                        let esperado = if *v == "{}" {
                            serde_json::json!({})
                        } else {
                            Value::from(*v)
                        };
                        assert_eq!(ld[*col], esperado, "{}.{col} na linha {chave}", t.nome);
                    }
                    Destino::Fica => {
                        assert_eq!(ld[*col], la[*col], "{}.{col} na linha {chave}", t.nome)
                    }
                    Destino::Muda | Destino::Fora | Destino::Apaga => {}
                }
            }
        }
    }
}

#[tokio::test]
async fn depois_de_anonimizar_o_documento_os_contatos_e_os_textos_nao_aparecem_no_banco() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    let origem = canal(&b).await;
    enviar(&b, origem, "Helena Prado", EMAIL, "Ligue no 11987654321").await;
    let agulhas = [
        CPF,
        "11987654321",
        "98765-4321",
        EMAIL,
        "Helena",
        "Paulista",
        "01310",
        "gestante",
        "marido",
        "HYPERLINK",
        "Feira do bairro",
        "1990-05-04",
        "RG Helena",
    ];
    assert!(
        !titular::varrer(&b, CPF).await.unwrap().is_empty(),
        "a varredura acha antes"
    );
    anonimizar(&b, id, &eu).await;
    for a in agulhas {
        assert_eq!(titular::varrer(&b, a).await.unwrap(), vec![], "{a}");
    }
}

// ------------------------------------------------------------------ pedidos

#[tokio::test]
async fn o_pedido_tem_prazo_de_15_dias_contados_de_quando_chegou() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    let id = ficha(&b, "Caio").await;
    let p = titular::abrir_pedido(&b, id, &novo(TipoPedido::Acesso), &eu, AGORA)
        .await
        .unwrap();
    assert_eq!(
        (p.recebido_em.as_str(), p.prazo.as_str()),
        ("2026-11-27", "2026-12-12")
    );
    assert_eq!(p.dias_restantes, Some(15));
    assert_eq!(
        (p.estado, p.criado_por.as_str()),
        (EstadoPedido::Aberto, "ana")
    );
    assert!(p.ficha_aberta);
    // chegou por carta ha' 20 dias: ja' esta' atrasado
    let n = NovoPedido {
        tipo: TipoPedido::Confirmacao,
        canal: CanalPedido::Carta,
        recebido_em: "2026-11-07".into(),
    };
    let velho = titular::abrir_pedido(&b, id, &n, &eu, AGORA).await.unwrap();
    assert_eq!(velho.prazo, "2026-11-22");
    assert_eq!(velho.dias_restantes, Some(-5));
    let lista = titular::pedidos(&b, EstadoPedido::Aberto, AGORA)
        .await
        .unwrap();
    assert_eq!(
        (lista.abertos, lista.atrasados, lista.prazo_dias),
        (2, 1, Some(15))
    );
    // o mais urgente primeiro
    assert_eq!(lista.itens[0].id, velho.id);
    // o evento fica na linha do tempo da pessoa
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'titular.pedido_aberto'"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn data_do_pedido_no_futuro_ou_ilegivel_e_recusada() {
    let b = banco().await;
    let id = ficha(&b, "Caio").await;
    for (data, codigo) in [
        ("2026-11-28", "titular.data_futura"),
        ("27/11/2026", "titular.data_invalida"),
    ] {
        let n = NovoPedido {
            recebido_em: data.into(),
            ..novo(TipoPedido::Acesso)
        };
        let r = titular::abrir_pedido(&b, id, &n, &Autor::sistema(), AGORA).await;
        assert_eq!(campo(r), ("recebido_em".to_string(), codigo));
    }
    let r =
        titular::abrir_pedido(&b, 999, &novo(TipoPedido::Acesso), &Autor::sistema(), AGORA).await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)));
}

#[tokio::test]
async fn o_prazo_e_parametro_de_1_a_30_dias() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    assert_eq!(
        titular::prazo(&b).await.unwrap(),
        PrazoTitular { dias: 15, rev: 0 }
    );
    for ruim in [0, 31] {
        let r = titular::salvar_prazo(&b, PrazoTitular { dias: ruim, rev: 0 }, &eu).await;
        assert_eq!(campo(r), ("dias".to_string(), "titular.prazo_invalido"));
    }
    titular::salvar_prazo(&b, PrazoTitular { dias: 30, rev: 0 }, &eu)
        .await
        .unwrap();
    let id = ficha(&b, "Caio").await;
    let p = titular::abrir_pedido(&b, id, &novo(TipoPedido::Acesso), &eu, AGORA)
        .await
        .unwrap();
    assert_eq!(p.prazo, "2026-12-27");
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'titular.prazo'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn responder_e_uma_vez_so_e_recusar_pede_o_motivo() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    let id = ficha(&b, "Caio").await;
    let p = titular::abrir_pedido(&b, id, &novo(TipoPedido::Correcao), &eu, AGORA)
        .await
        .unwrap();
    let sem_motivo = RespostaPedido {
        acao: AcaoPedido::Recusar,
        motivo: None,
        rev: p.rev,
    };
    let r = titular::responder(&b, p.id, &sem_motivo, &eu, AGORA).await;
    assert_eq!(campo(r), ("motivo".to_string(), "geral.obrigatorio"));
    let velha = RespostaPedido {
        acao: AcaoPedido::Atender,
        motivo: None,
        rev: p.rev + 1,
    };
    assert_eq!(
        conflito(titular::responder(&b, p.id, &velha, &eu, AGORA).await),
        "geral.conflito"
    );
    let ok = RespostaPedido {
        acao: AcaoPedido::Recusar,
        motivo: Some(MotivoRecusa::Identidade),
        rev: p.rev,
    };
    let feito = titular::responder(&b, p.id, &ok, &eu, AGORA).await.unwrap();
    assert_eq!(
        (feito.estado, feito.motivo_recusa, feito.dias_restantes),
        (EstadoPedido::Recusado, Some(MotivoRecusa::Identidade), None)
    );
    assert_eq!(feito.resolvido_por, "ana");
    let de_novo = RespostaPedido {
        rev: feito.rev,
        ..ok
    };
    assert_eq!(
        conflito(titular::responder(&b, p.id, &de_novo, &eu, AGORA).await),
        "titular.pedido_respondido"
    );
    let atendidos = titular::pedidos(&b, EstadoPedido::Recusado, AGORA)
        .await
        .unwrap();
    assert_eq!(atendidos.itens.len(), 1);
    assert_eq!(atendidos.abertos, 0);
}

#[tokio::test]
async fn a_eliminacao_nao_se_atende_pela_resposta_so_anonimizando() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    let id = ficha(&b, "Caio").await;
    let p = titular::abrir_pedido(&b, id, &novo(TipoPedido::Eliminacao), &eu, AGORA)
        .await
        .unwrap();
    let r = RespostaPedido {
        acao: AcaoPedido::Atender,
        motivo: None,
        rev: p.rev,
    };
    assert_eq!(
        conflito(titular::responder(&b, p.id, &r, &eu, AGORA).await),
        "titular.eliminacao_pela_anonimizacao"
    );
    // recusar pode (retencao legal, identidade)
    let r = RespostaPedido {
        acao: AcaoPedido::Recusar,
        motivo: Some(MotivoRecusa::RetencaoLegal),
        rev: p.rev,
    };
    titular::responder(&b, p.id, &r, &eu, AGORA).await.unwrap();
}

#[tokio::test]
async fn o_banco_recusa_mudar_ou_apagar_o_pedido() {
    let b = banco().await;
    let id = ficha(&b, "Caio").await;
    let p = titular::abrir_pedido(&b, id, &novo(TipoPedido::Acesso), &Autor::sistema(), AGORA)
        .await
        .unwrap();
    for sql in [
        "UPDATE pedido_titular SET tipo = 'eliminacao'",
        "UPDATE pedido_titular SET prazo = '2027-01-01'",
        "DELETE FROM pedido_titular",
    ] {
        let r = sqlx::query(sql).execute(b.pool()).await;
        assert!(r.is_err(), "{sql}");
    }
    // responder e' a unica mudanca, e uma vez
    sqlx::query("UPDATE pedido_titular SET estado = 'atendido', resolvido_em = 'x', rev = rev + 1 WHERE id = ?")
        .bind(p.id)
        .execute(b.pool())
        .await
        .unwrap();
    let r = sqlx::query(
        "UPDATE pedido_titular SET estado = 'recusado', motivo_recusa = 'outro' WHERE id = ?",
    )
    .bind(p.id)
    .execute(b.pool())
    .await;
    assert!(r.is_err(), "respondido nao muda de novo");
}

// ------------------------------------------------------------------ o grupo

#[tokio::test]
async fn o_grupo_sobe_e_desce_a_mescla_e_a_desfeita_separa() {
    let b = banco().await;
    let a = ficha(&b, "Ana").await;
    let a2 = ficha(&b, "Ana B.").await;
    let a3 = ficha(&b, "Ana Beatriz").await;
    let outra = ficha(&b, "Bruna").await;
    mesclar(&b, a, a2).await;
    mesclar(&b, a3, a).await;
    for pela in [a, a2, a3] {
        assert_eq!(
            grupo(&b, pela).await.pessoas,
            vec![a, a2, a3],
            "pela ficha {pela}"
        );
    }
    assert_eq!(grupo(&b, outra).await.pessoas, vec![outra]);
    // mescla desfeita: as duas voltam a ser pessoas separadas (a mais nova primeiro)
    let m: (i64, i64) = sqlx::query_as("SELECT id, rev FROM mescla WHERE ficou_id = ?")
        .bind(a3)
        .fetch_one(b.pool())
        .await
        .unwrap();
    mescla::desfazer(&b, m.0, m.1, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    assert_eq!(grupo(&b, a3).await.pessoas, vec![a3]);
    assert_eq!(grupo(&b, a2).await.pessoas, vec![a, a2]);
    // mas a mescla desfeita ainda e' do grupo das duas (a linha do tempo dela tem o nome das duas)
    assert!(grupo(&b, a3).await.mesclas.contains(&m.0));
}

#[tokio::test]
async fn os_envios_sem_ficha_com_o_mesmo_contato_sao_da_pessoa_e_os_de_outra_ficha_nao() {
    let b = banco().await;
    let id = helena(&b).await;
    let origem = canal(&b).await;
    let dela = enviar(&b, origem, "Helena Prado", EMAIL, "").await;
    let de_outro = enviar(&b, origem, "Marta", "marta@exemplo.com.br", "").await;
    // um envio com o e-mail dela aceito noutra ficha (a mae, que usou o e-mail da filha) nao e' da pessoa
    let mae = enviar(&b, origem, "Marta Prado", EMAIL, "").await;
    let aceito = entrada::aceitar(
        &b,
        mae,
        &Aceitar {
            rev: 1,
            ignorar_parecidas: true,
            abrir_negocio: false,
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let g = grupo(&b, id).await;
    assert!(g.entradas.contains(&dela));
    assert!(!g.entradas.contains(&de_outro));
    assert!(!g.entradas.contains(&mae), "{aceito:?}");
    assert!(g.chaves.contains(&format!("doc:{CPF}")));
    assert!(g
        .chaves
        .iter()
        .any(|k| k.starts_with("contato:") && k.contains("helena.prado")));
}

// ------------------------------------------------------------------ exportar

#[tokio::test]
async fn exportar_leva_tudo_o_que_o_sistema_tem_da_pessoa_e_nada_da_equipe() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    let id = helena(&b).await;
    let absorvida = ficha(&b, "Helena da Feira").await;
    pessoa::nota(&b, absorvida, "Nota da ficha antiga", &Autor::sistema())
        .await
        .unwrap();
    mesclar(&b, id, absorvida).await;
    titular::abrir_pedido(&b, id, &novo(TipoPedido::Portabilidade), &eu, AGORA)
        .await
        .unwrap();
    let pela_absorvida = titular::exportar(&b, absorvida, FormatoExportacao::Json, &[], &eu, AGORA)
        .await
        .unwrap();
    let j: Value = serde_json::from_str(&pela_absorvida).unwrap();
    assert_eq!(j["formato"], "gaiacrm360.titular.v1");
    assert_eq!(j["fichas"], serde_json::json!([id, absorvida]));
    let t = &j["tabelas"];
    assert_eq!(t["pessoa"].as_array().unwrap().len(), 2);
    assert_eq!(t["pessoa"][0]["documento"], CPF);
    // a tabela sem rowid sai, pela chave primaria
    assert_eq!(t["pessoa_tag"][0]["tag"], "gestante");
    assert_eq!(t["pessoa_contato"].as_array().unwrap().len(), 2);
    assert_eq!(t["negocio"].as_array().unwrap().len(), 2);
    assert_eq!(t["tarefa"].as_array().unwrap().len(), 2);
    assert_eq!(t["pedido_titular"][0]["tipo"], "portabilidade");
    // o anexo, com o arquivo em base64
    assert_eq!(t["anexo"][0]["nome"], "RG Helena Prado.pdf");
    assert_eq!(t["anexo_conteudo"][0]["dados"], BASE64.encode(PDF_HELENA));
    // o valor do campo customizado (a definicao e' da configuracao e nao vai)
    assert_eq!(t["campo_valor"][0]["texto"], "Leninha");
    assert!(t.get("campo_def").is_none(), "{:?}", t.get("campo_def"));
    // a linha do tempo das duas fichas, com o conteudo como JSON
    let notas: Vec<&Value> = t["evento"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["tipo"] == "pessoa.nota")
        .collect();
    assert_eq!(notas.len(), 2);
    assert!(notas
        .iter()
        .any(|e| e["dados"]["texto"] == "Nota da ficha antiga"));
    assert!(t["mescla"][0]["registro"].is_object());
    // o registro das finalidades (para que, base, por quanto tempo)
    assert_eq!(j["finalidades"][0]["base_legal"], "contrato");
    // da equipe e dos segredos, nada
    for fora in [
        "usuario",
        "sessao",
        "origem_entrada",
        "instalacao",
        "supressao",
        "configuracao",
    ] {
        assert!(t.get(fora).is_none(), "{fora}");
    }
    assert!(!pela_absorvida.contains("senha_hash"));
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'titular.exportado'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn a_planilha_da_pessoa_tem_uma_linha_por_campo_e_neutraliza_formula() {
    let b = banco().await;
    let id = helena(&b).await;
    let csv = titular::exportar(
        &b,
        id,
        FormatoExportacao::Csv,
        &[],
        &Autor::sistema(),
        AGORA,
    )
    .await
    .unwrap();
    assert!(csv.starts_with("\u{FEFF}Tabela;Linha;Campo;Valor\r\n"));
    assert!(csv.contains(&format!("pessoa;1;documento;{CPF}\r\n")));
    // o =HYPERLINK da observacao nao vira formula no Excel
    assert!(
        csv.contains("pessoa;1;observacao;\"'=HYPERLINK(\"\"http://x\"\")\"\r\n"),
        "{csv}"
    );
    assert!(csv.contains("finalidade;1;nome;Atendimento\r\n"));
    // o arquivo nao entra na celula: a planilha diz o tamanho
    assert!(
        csv.contains("anexo;1;nome;RG Helena Prado.pdf\r\n"),
        "{csv}"
    );
    assert!(!csv.contains(&BASE64.encode(PDF_HELENA)));
    assert!(
        csv.contains("anexo_conteudo;1;dados;(arquivo de cerca de"),
        "{csv}"
    );
}

#[tokio::test]
async fn exportar_a_ficha_que_nao_existe_e_nao_encontrado() {
    let b = banco().await;
    let r = titular::exportar(
        &b,
        42,
        FormatoExportacao::Json,
        &[],
        &Autor::sistema(),
        AGORA,
    )
    .await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)));
}

// ------------------------------------------------------------------ previa e anonimizacao

#[tokio::test]
async fn a_previa_conta_o_que_some_o_que_fica_e_nao_grava_nada() {
    let b = banco().await;
    let id = helena(&b).await;
    let origem = canal(&b).await;
    enviar(&b, origem, "Helena Prado", EMAIL, "").await;
    let eventos = contar(&b, "SELECT count(*) FROM evento").await;
    let v = titular::previa(&b, id).await.unwrap();
    assert_eq!(v.fichas.len(), 1);
    assert_eq!(
        (v.contatos, v.enderecos, v.etiquetas, v.vinculos),
        (2, 1, 1, 0)
    );
    assert_eq!((v.negocios_abertos, v.negocios_fechados), (1, 1));
    assert_eq!((v.tarefas_abertas, v.tarefas_feitas), (1, 1));
    assert_eq!(v.entradas, 1);
    assert_eq!(v.anexos, 1);
    assert_eq!(v.campos_extras, 1);
    assert!(v.eventos >= 5, "{v:?}");
    // documento, whatsapp e e-mail
    assert_eq!(v.impressoes, 3);
    assert_eq!(v.bloqueio, None);
    assert_eq!(v.hash.len(), 64);
    assert_eq!(contar(&b, "SELECT count(*) FROM evento").await, eventos);
    // a mesma ficha, a mesma previa
    assert_eq!(titular::previa(&b, id).await.unwrap().hash, v.hash);
}

#[tokio::test]
async fn anonimizar_pede_o_pedido_de_eliminacao_aberto_da_pessoa_e_a_previa_de_agora() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    let outra = ficha(&b, "Bruna").await;
    let hash = titular::previa(&b, id).await.unwrap().hash;
    let acesso = titular::abrir_pedido(&b, id, &novo(TipoPedido::Acesso), &eu, AGORA)
        .await
        .unwrap()
        .id;
    let de_outra = eliminacao(&b, outra, &eu).await;
    for pedido_id in [acesso, de_outra, 999] {
        let p = PedidoAnonimizacao {
            pedido_id,
            hash: hash.clone(),
            ..Default::default()
        };
        let r = titular::anonimizar(&b, id, &p, &eu, AGORA).await;
        assert_eq!(conflito(r), "titular.pedido_invalido", "pedido {pedido_id}");
    }
    let certo = eliminacao(&b, id, &eu).await;
    // a ficha mudou depois da previa (o pedido aberto entrou na conta; outra nota tambem)
    pessoa::nota(&b, id, "mais uma", &Autor::sistema())
        .await
        .unwrap();
    let p = PedidoAnonimizacao {
        pedido_id: certo,
        hash,
        ..Default::default()
    };
    assert_eq!(
        conflito(titular::anonimizar(&b, id, &p, &eu, AGORA).await),
        "titular.previa_mudou"
    );
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM pessoa WHERE anonimizada_em IS NOT NULL"
        )
        .await,
        0,
        "nada foi feito"
    );
    let p = PedidoAnonimizacao {
        pedido_id: certo,
        hash: titular::previa(&b, id).await.unwrap().hash,
        ..Default::default()
    };
    let feito = titular::anonimizar(&b, id, &p, &eu, AGORA).await.unwrap();
    assert_eq!(feito.fichas, vec![id]);
    let pedido = titular::pedido(&b, certo, AGORA).await.unwrap();
    assert_eq!(pedido.estado, EstadoPedido::Atendido);
    assert_eq!(pedido.pessoa_nome, MARCADOR);
}

#[tokio::test]
async fn a_ficha_anonimizada_sai_da_lista_libera_o_documento_e_guarda_o_negocio_ganho() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    anonimizar(&b, id, &eu).await;
    let r = pessoa::ficha(&b, id, pessoa::Visao { ver_pii: true }, AGORA).await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)));
    // o documento fica livre para um cadastro novo (a pessoa pode voltar um dia)
    let e = PessoaEntrada {
        nome: "Helena Prado".into(),
        documento: CPF.into(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(&b, None, e, &Autor::sistema())
        .await
        .unwrap();
    // o ganho fica com valor e data, o aberto sai do funil, a tarefa aberta sai da agenda
    let negocios: Vec<(String, String, i64, Option<String>)> = sqlx::query_as(
        "SELECT titulo, estado, valor_centavos, excluido_em FROM negocio WHERE pessoa_id = ? ORDER BY id",
    )
    .bind(id)
    .fetch_all(b.pool())
    .await
    .unwrap();
    assert_eq!(negocios[0].0, MARCADOR);
    assert_eq!(
        (negocios[0].1.as_str(), negocios[0].3.is_some()),
        ("aberto", true)
    );
    assert_eq!(
        (
            negocios[1].1.as_str(),
            negocios[1].2,
            negocios[1].3.is_none()
        ),
        ("ganho", 150_000, true)
    );
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM tarefa WHERE estado = 'aberta' AND excluido_em IS NULL"
        )
        .await,
        0
    );
    // o fato fica na linha do tempo, sem conteudo, e a anonimizacao e' o ultimo fato
    let ultimo: (String, String) = sqlx::query_as(
        "SELECT tipo, dados FROM evento WHERE pessoa_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(id)
    .fetch_one(b.pool())
    .await
    .unwrap();
    assert_eq!(ultimo.0, "titular.pedido_atendido");
    assert_eq!(
        contar(&b, &format!("SELECT count(*) FROM evento WHERE pessoa_id = {id} AND tipo = 'pessoa.nota' AND dados = '{{}}' AND anonimizado = 1")).await,
        1
    );
}

#[tokio::test]
async fn anonimizar_de_novo_ou_pedir_eliminacao_da_anonimizada_e_conflito() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    // duas fichas da mesma pessoa, cada uma com o seu pedido, que depois viraram uma
    let outra = ficha(&b, "Helena da Feira").await;
    let pedido_id = eliminacao(&b, id, &eu).await;
    let sobra = eliminacao(&b, outra, &eu).await;
    mesclar(&b, id, outra).await;
    let hash = titular::previa(&b, id).await.unwrap().hash;
    let p = PedidoAnonimizacao {
        pedido_id,
        hash,
        ..Default::default()
    };
    titular::anonimizar(&b, id, &p, &eu, tempo::agora())
        .await
        .unwrap();
    let r = titular::abrir_pedido(&b, id, &novo(TipoPedido::Eliminacao), &eu, AGORA).await;
    assert_eq!(conflito(r), "titular.ja_anonimizada");
    let v = titular::previa(&b, id).await.unwrap();
    assert_eq!(v.bloqueio.as_deref(), Some("titular.ja_anonimizada"));
    // o outro pedido de eliminacao aberto foi atendido pela mesma anonimizacao, e nao serve de novo
    let s = titular::pedido(&b, sobra, AGORA).await.unwrap();
    assert_eq!((s.estado, s.ficha_aberta), (EstadoPedido::Atendido, false));
    let p = PedidoAnonimizacao {
        pedido_id: sobra,
        hash: v.hash,
        ..Default::default()
    };
    assert_eq!(
        conflito(titular::anonimizar(&b, id, &p, &eu, AGORA).await),
        "titular.pedido_invalido"
    );
    // pedido de acesso depois da eliminacao vale: a exportacao mostra o que ficou
    titular::abrir_pedido(&b, id, &novo(TipoPedido::Acesso), &eu, AGORA)
        .await
        .unwrap();
}

#[tokio::test]
async fn pedido_pela_ficha_absorvida_anonimiza_a_que_ficou_e_a_mescla_nao_se_desfaz() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let ficou = helena(&b).await;
    let saiu = ficha(&b, "Helena da Feira").await;
    let m = mesclar(&b, ficou, saiu).await;
    let fichas = anonimizar(&b, saiu, &eu).await;
    assert_eq!(fichas, vec![ficou, saiu]);
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM pessoa WHERE anonimizada_em IS NOT NULL"
        )
        .await,
        2
    );
    assert!(titular::varrer(&b, CPF).await.unwrap().is_empty());
    let rev: i64 = sqlx::query_scalar("SELECT rev FROM mescla WHERE id = ?")
        .bind(m)
        .fetch_one(b.pool())
        .await
        .unwrap();
    let r = mescla::desfazer(&b, m, rev, &Autor::sistema(), tempo::agora()).await;
    assert_eq!(conflito(r), "mescla.anonimizada");
}

#[tokio::test]
async fn o_envio_novo_da_pessoa_sai_da_fila_e_nao_volta() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    let origem = canal(&b).await;
    let e = enviar(&b, origem, "Helena Prado", EMAIL, "").await;
    anonimizar(&b, id, &eu).await;
    let l = entrada::por_id(&b, e).await.unwrap();
    assert_eq!(l.estado, crm360_tipos::entrada::EstadoEntrada::Descartada);
    assert_eq!((l.nome.as_str(), l.email.as_str()), (MARCADOR, ""));
    let r = entrada::reabrir(&b, e, l.rev, &Autor::sistema()).await;
    assert_eq!(conflito(r), "entrada.anonimizada");
    assert_eq!(entrada::contagem(&b).await.unwrap().novas, 0);
}

// ------------------------------------------------------------------ lista de supressao

#[tokio::test]
async fn a_planilha_nao_traz_de_volta_quem_pediu_a_eliminacao() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    anonimizar(&b, id, &eu).await;
    // o mesmo CPF, o mesmo WhatsApp (sem o nono digito, como telefone) e o mesmo e-mail em maiuscula
    let planilha = format!(
        "Nome;CPF;Telefone;E-mail\nHelena Prado;529.982.247-25;;\nH. Prado;;11 8765-4321;\nHelena;;;{}\nOutra Pessoa;;;outra@exemplo.com.br\n",
        EMAIL.to_uppercase()
    );
    let p = PedidoImportacao {
        arquivo: "clientes.csv".into(),
        conteudo: BASE64.encode(planilha.as_bytes()),
        mapa: None,
        campos: None,
    };
    let (_, s) = importacao::importar(&b, &p, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    assert_eq!((s.criar, s.duplicadas), (1, 3), "{:?}", s.linhas);
    let motivos: Vec<&str> = s
        .linhas
        .iter()
        .filter(|l| !l.motivo.is_empty())
        .map(|l| l.motivo.as_str())
        .collect();
    assert_eq!(motivos, vec!["importacao.titular_suprimido"; 3]);
    assert!(titular::varrer(&b, CPF).await.unwrap().is_empty());
}

#[tokio::test]
async fn o_envio_novo_de_quem_pediu_a_eliminacao_chega_com_aviso() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    let origem = canal(&b).await;
    anonimizar(&b, id, &eu).await;
    let volta = enviar(&b, origem, "Helena Prado", EMAIL, "Voltei").await;
    let outro = enviar(&b, origem, "Marta", "marta@exemplo.com.br", "").await;
    let avisos = |e: crm360_tipos::entrada::Entrada| e.avisos;
    assert!(avisos(entrada::por_id(&b, volta).await.unwrap())
        .contains(&"entrada.titular_suprimido".to_string()));
    assert!(!avisos(entrada::por_id(&b, outro).await.unwrap())
        .contains(&"entrada.titular_suprimido".to_string()));
}

#[tokio::test]
async fn a_lista_guarda_so_impressoes_e_o_banco_nao_a_muda() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    anonimizar(&b, id, &eu).await;
    let impressoes: Vec<String> = sqlx::query_scalar("SELECT impressao FROM supressao_chave")
        .fetch_all(b.pool())
        .await
        .unwrap();
    assert_eq!(impressoes.len(), 3);
    assert!(impressoes.iter().all(|i| i.len() == 64 && !i.contains(CPF)));
    // o gatilho recusa (e nao so' a chave estrangeira: a lista sem as impressoes tambem nao se apaga)
    for sql in [
        "UPDATE supressao SET pessoas = '[]'",
        "DELETE FROM supressao",
        "DELETE FROM supressao_chave",
        "UPDATE supressao_chave SET impressao = 'x'",
    ] {
        let e = sqlx::query(sql).execute(b.pool()).await.unwrap_err();
        assert!(e.to_string().contains("supressao_nao_se_"), "{sql}: {e}");
    }
}

// ------------------------------------------------------------------ backup de antes

struct Pasta(PathBuf);

impl Pasta {
    fn nova(nome: &str) -> Self {
        let p = std::env::temp_dir().join(format!("crm360-titular-{nome}-{}", std::process::id()));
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
async fn restaurar_um_backup_de_antes_da_eliminacao_anonimiza_de_novo_ao_abrir() {
    let p = Pasta::nova("restaurar");
    let db = p.0.join("dados").join("crm.db");
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    let s = Segredo::novo_em_arquivo(&p.0.join("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    // uma pessoa nova com o mesmo id depois da restauracao nao pode ser confundida: so' conta a ficha de antes
    let pasta = p.0.join("backup");
    let antes = backup::fazer(&b, &pasta, AGORA - Duration::hours(1), &Autor::sistema())
        .await
        .unwrap();
    anonimizar(&b, id, &eu).await;
    let arquivo = titular::caminho_da_supressao(&db);
    let linhas = std::fs::read_to_string(&arquivo).unwrap();
    assert_eq!(linhas.lines().count(), 1);
    assert!(!linhas.contains(CPF) && !linhas.contains("Helena"));
    // dois backups ao mesmo tempo podem repetir a linha: ela vale uma vez, e o banco abre
    std::fs::write(&arquivo, linhas.repeat(2)).unwrap();
    b.fechar().await;
    backup::restaurar(&pasta.join(&antes.nome), &db, &s, AGORA)
        .await
        .unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let anonimizada: Option<String> =
        sqlx::query_scalar("SELECT anonimizada_em FROM pessoa WHERE id = ?")
            .bind(id)
            .fetch_one(b.pool())
            .await
            .unwrap();
    assert!(anonimizada.is_some(), "a ficha voltou com o backup e ficou");
    assert!(titular::varrer(&b, CPF).await.unwrap().is_empty());
    assert!(titular::varrer(&b, "Helena").await.unwrap().is_empty());
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'titular.reaplicada'"
        )
        .await,
        1
    );
    // abrir de novo nao refaz nada
    b.fechar().await;
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'titular.reaplicada'"
        )
        .await,
        1
    );
    // a lista do arquivo entrou no banco restaurado, e o banco devolve ao arquivo o que ele nao tinha
    assert!(contar(&b, "SELECT count(*) FROM supressao").await >= 1);
    b.fechar().await;
}

#[tokio::test]
async fn a_ficha_nova_com_o_mesmo_id_depois_da_restauracao_nao_e_a_pessoa() {
    let p = Pasta::nova("mesmo-id");
    let db = p.0.join("dados").join("crm.db");
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    let s = Segredo::novo_em_arquivo(&p.0.join("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let eu = usuario(&b, "admin").await;
    let pasta = p.0.join("backup");
    // o backup e' de antes da ficha existir
    let antes = backup::fazer(&b, &pasta, AGORA - Duration::hours(1), &Autor::sistema())
        .await
        .unwrap();
    let id = helena(&b).await;
    anonimizar(&b, id, &eu).await;
    b.fechar().await;
    backup::restaurar(&pasta.join(&antes.nome), &db, &s, AGORA)
        .await
        .unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    // depois de restaurar, a proxima ficha ganha o mesmo id; ela e' outra pessoa e nasceu depois da eliminacao
    let nova = ficha(&b, "Rita Alves").await;
    assert_eq!(nova, id);
    b.fechar().await;
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let nome: String = sqlx::query_scalar("SELECT nome FROM pessoa WHERE id = ?")
        .bind(nova)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(nome, "Rita Alves");
    b.fechar().await;
}

#[tokio::test]
async fn a_lista_no_arquivo_de_outro_banco_nao_vale_aqui() {
    let p = Pasta::nova("outro-banco");
    let db = p.0.join("crm.db");
    let s = Segredo::novo_em_arquivo(&p.0.join("crm.segredo")).unwrap();
    let (chave, _) = cofre::criar(&db, &s).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    let id = helena(&b).await;
    b.fechar().await;
    // uma linha de outro banco (outra impressao do banco) com o id desta ficha
    let linha = format!(
        "{{\"v\":1,\"banco\":\"0000000000000000\",\"marca\":\"x\",\"em\":\"2026-01-01T00:00:00Z\",\"pessoas\":[{id}],\"impressoes\":[]}}\n"
    );
    std::fs::write(titular::caminho_da_supressao(&db), linha).unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM pessoa WHERE anonimizada_em IS NOT NULL"
        )
        .await,
        0
    );
    assert_eq!(contar(&b, "SELECT count(*) FROM supressao").await, 0);
    b.fechar().await;
}

/// Faltou luz no meio de uma linha da lista: o resto fica ilegivel e sem fim de linha. A eliminacao seguinte nao pode
/// colar nele (viraria uma linha ilegivel so' e nao seria refeita depois de restaurar um backup de antes), e a linha
/// que nao se le vai para a trilha, uma vez.
#[tokio::test]
async fn linha_cortada_na_lista_nao_engole_a_eliminacao_seguinte_e_aparece_na_trilha() {
    let (p, b, chave) = apoio::em_arquivo("supressao-cortada").await;
    let db = p.arq("crm.db");
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    let pasta = p.arq("backup");
    let antes = backup::fazer(&b, &pasta, AGORA - Duration::hours(1), &Autor::sistema())
        .await
        .unwrap();
    let arquivo = titular::caminho_da_supressao(&db);
    std::fs::write(&arquivo, "{\"v\":1,\"banco\":\"ab").unwrap();
    anonimizar(&b, id, &eu).await;
    b.fechar().await;
    let s = cofre::Segredo::de_arquivo(&p.arq("crm.segredo")).unwrap();
    backup::restaurar(&pasta.join(&antes.nome), &db, &s, AGORA)
        .await
        .unwrap();
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    assert!(titular::varrer(&b, CPF).await.unwrap().is_empty());
    let ilegivel = "SELECT count(*) FROM evento WHERE tipo = 'titular.supressao_ilegivel'";
    assert_eq!(contar(&b, ilegivel).await, 1);
    b.fechar().await;
    // abrir de novo nao repete o aviso
    let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
    assert_eq!(contar(&b, ilegivel).await, 1);
    b.fechar().await;
}

#[tokio::test]
async fn pedido_no_ultimo_dia_ainda_nao_esta_atrasado() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    let id = ficha(&b, "Caio").await;
    let n = NovoPedido {
        tipo: TipoPedido::Acesso,
        canal: CanalPedido::Carta,
        recebido_em: "2026-11-12".into(),
    };
    let p = titular::abrir_pedido(&b, id, &n, &eu, AGORA).await.unwrap();
    assert_eq!(
        (p.prazo.as_str(), p.dias_restantes),
        ("2026-11-27", Some(0))
    );
    let l = titular::pedidos(&b, EstadoPedido::Aberto, AGORA)
        .await
        .unwrap();
    assert_eq!((l.abertos, l.atrasados), (1, 0));
    let l = titular::pedidos(&b, EstadoPedido::Aberto, AGORA + Duration::days(1))
        .await
        .unwrap();
    assert_eq!((l.abertos, l.atrasados), (1, 1));
}

/// O mesmo tipo de pedido, ainda aberto, da mesma pessoa (ou de uma ficha mesclada com ela): um prazo so'.
#[tokio::test]
async fn pedido_repetido_da_mesma_pessoa_recusa_enquanto_o_primeiro_esta_aberto() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    let (id, outra) = (ficha(&b, "Caio").await, ficha(&b, "Caio Prado").await);
    let mut m = PedidoMescla {
        ficou_id: id,
        saiu_id: outra,
        ..Default::default()
    };
    m.hash = mescla::planejar(&b, &m).await.unwrap().hash;
    mescla::mesclar(&b, &m, &eu, AGORA).await.unwrap();
    let p = titular::abrir_pedido(&b, id, &novo(TipoPedido::Acesso), &eu, AGORA)
        .await
        .unwrap();
    for ficha in [id, outra] {
        let r = titular::abrir_pedido(&b, ficha, &novo(TipoPedido::Acesso), &eu, AGORA).await;
        assert!(
            matches!(r, Err(Erro::Conflito("titular.pedido_repetido"))),
            "{r:?}"
        );
    }
    // o que chegou antes do aberto tem prazo mais curto: a recusa diz como fazer valer a data dele
    let antes = NovoPedido {
        recebido_em: "2026-11-20".into(),
        ..novo(TipoPedido::Acesso)
    };
    let r = titular::abrir_pedido(&b, id, &antes, &eu, AGORA).await;
    assert!(
        matches!(r, Err(Erro::Conflito("titular.pedido_mais_antigo"))),
        "{r:?}"
    );
    // outro tipo entra, e o respondido nao segura o novo
    titular::abrir_pedido(&b, id, &novo(TipoPedido::Correcao), &eu, AGORA)
        .await
        .unwrap();
    let r = RespostaPedido {
        acao: AcaoPedido::Atender,
        motivo: None,
        rev: p.rev,
    };
    titular::responder(&b, p.id, &r, &eu, AGORA).await.unwrap();
    titular::abrir_pedido(&b, id, &novo(TipoPedido::Acesso), &eu, AGORA)
        .await
        .unwrap();
}

#[tokio::test]
async fn prazo_gravado_que_nao_se_le_e_erro_e_nunca_vira_15_dias() {
    let b = banco().await;
    let eu = usuario(&b, "ana").await;
    let id = ficha(&b, "Caio").await;
    for valor in ["{\"dias\":\"dez\"}", "{\"dias\":90}", "[]"] {
        sqlx::query(
            "INSERT INTO configuracao (chave, valor, atualizado_em) VALUES ('titular.prazo', ?, '2026-11-27')
             ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
        )
        .bind(valor)
        .execute(b.pool())
        .await
        .unwrap();
        let r = titular::abrir_pedido(&b, id, &novo(TipoPedido::Acesso), &eu, AGORA).await;
        assert!(
            matches!(r, Err(Erro::Conflito("configuracao.ilegivel"))),
            "{valor}: {r:?}"
        );
        // a tela onde ele se conserta continua abrindo, sem dizer um prazo que ninguem escolheu
        let l = titular::pedidos(&b, EstadoPedido::Aberto, AGORA)
            .await
            .unwrap();
        assert_eq!((l.prazo_dias, l.prazo_rev), (None, 0), "{valor}");
    }
    titular::salvar_prazo(&b, PrazoTitular { dias: 10, rev: 0 }, &eu)
        .await
        .unwrap();
    let l = titular::pedidos(&b, EstadoPedido::Aberto, AGORA)
        .await
        .unwrap();
    assert_eq!(l.prazo_dias, Some(10));
}

// ------------------------------------------------------------------ quem divide o contato e quem so' mandou um envio

async fn enviar_com(b: &Banco, origem: i64, nome: &str, documento: &str, email: &str) -> i64 {
    let e = Envio {
        nome: nome.into(),
        documento: documento.into(),
        email: email.into(),
        mensagem: "mensagem de quem mandou".into(),
        ..Default::default()
    };
    entrada::receber(b, origem, "", &e, tempo::agora())
        .await
        .unwrap()
        .id
}

const OUTRO_CPF: &str = "12345678909";

#[tokio::test]
async fn o_envio_de_quem_divide_o_contato_so_entra_se_quem_atende_confirmar() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    let origem = canal(&b).await;
    let dela = enviar_com(&b, origem, "HELENA  prado", "", EMAIL).await;
    let com_doc = enviar_com(&b, origem, "Lena", CPF, "lena@exemplo.com.br").await;
    let da_filha = enviar_com(&b, origem, "Marta Prado", "", EMAIL).await;
    let de_outra = enviar_com(&b, origem, "Helena Prado", OUTRO_CPF, EMAIL).await;
    let g = grupo(&b, id).await;
    assert_eq!(g.entradas, [dela, com_doc]);
    assert_eq!(
        g.em_duvida,
        [da_filha, de_outra],
        "o nome e' o mesmo e o documento e' outro: quem atende decide"
    );
    assert!(!g.chaves.contains(&format!("doc:{OUTRO_CPF}")));
    let duvida = titular::envios_em_duvida(&b, id).await.unwrap();
    assert_eq!(
        duvida
            .iter()
            .map(|d| (d.id, d.nome.as_str(), d.outro_documento))
            .collect::<Vec<_>>(),
        [
            (de_outra, "Helena Prado", true),
            (da_filha, "Marta Prado", false)
        ]
    );
    let alheio = enviar_com(&b, origem, "Rita", "", "rita@exemplo.com.br").await;

    let copia = |confirmados: Vec<i64>| {
        let b = b.clone();
        async move { titular::exportar(&b, id, FormatoExportacao::Json, &confirmados, &eu, AGORA).await }
    };
    let sem = copia(vec![]).await.unwrap();
    assert!(!sem.contains("Marta") && !sem.contains(OUTRO_CPF));
    let com = copia(vec![da_filha]).await.unwrap();
    assert!(com.contains("Marta Prado") && !com.contains(OUTRO_CPF));
    assert!(copia(vec![de_outra]).await.unwrap().contains(OUTRO_CPF));
    // o que nao esta' em duvida nao se confirma
    assert_eq!(conflito(copia(vec![alheio]).await), "titular.previa_mudou");

    // a eliminacao deixa o da filha como estava
    let pedido_id = eliminacao(&b, id, &eu).await;
    let v = titular::previa(&b, id).await.unwrap();
    assert_eq!(v.entradas, 2);
    assert_eq!(v.envios_em_duvida.len(), 2);
    let p = |envios| PedidoAnonimizacao {
        pedido_id,
        hash: v.hash.clone(),
        envios,
    };
    let r = titular::anonimizar(&b, id, &p(vec![alheio]), &eu, AGORA).await;
    assert_eq!(conflito(r), "titular.previa_mudou");
    titular::anonimizar(&b, id, &p(vec![]), &eu, AGORA)
        .await
        .unwrap();
    for (envio, nome) in [
        (dela, MARCADOR),
        (com_doc, MARCADOR),
        (da_filha, "Marta Prado"),
        (de_outra, "Helena Prado"),
    ] {
        assert_eq!(entrada::por_id(&b, envio).await.unwrap().nome, nome);
    }
}

#[tokio::test]
async fn envio_novo_em_duvida_depois_da_previa_muda_o_hash() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    let origem = canal(&b).await;
    let pedido_id = eliminacao(&b, id, &eu).await;
    let hash = titular::previa(&b, id).await.unwrap().hash;
    enviar_com(&b, origem, "Marta Prado", "", EMAIL).await;
    let p = PedidoAnonimizacao {
        pedido_id,
        hash,
        ..Default::default()
    };
    let r = titular::anonimizar(&b, id, &p, &eu, AGORA).await;
    assert_eq!(conflito(r), "titular.previa_mudou");
}

#[tokio::test]
async fn quem_so_mandou_o_envio_ganha_ficha_para_pedir_e_e_eliminado_por_ela() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let origem = canal(&b).await;
    let e = enviar_com(&b, origem, "Rita Alves", "", "rita@exemplo.com.br").await;
    let rev = entrada::por_id(&b, e).await.unwrap().rev;
    let d = crm360_tipos::entrada::Descartar {
        rev,
        motivo: crm360_tipos::entrada::MotivoDescarte::ForaDoPerfil,
        texto: String::new(),
    };
    entrada::descartar(&b, e, &d, &eu).await.unwrap();
    let id = titular::ficha_do_envio(&b, e, false, &eu).await.unwrap();
    // o clique repetido abre a mesma
    assert_eq!(
        titular::ficha_do_envio(&b, e, false, &eu).await.unwrap(),
        id
    );
    let ver = pessoa::Visao { ver_pii: true };
    let f = pessoa::ficha(&b, id, ver, AGORA).await.unwrap();
    assert_eq!(f.pessoa.nome, "Rita Alves");
    assert_eq!(f.pessoa.estagio, crm360_tipos::pessoa::Estagio::Inativo);
    assert_eq!(
        entrada::por_id(&b, e).await.unwrap().estado,
        crm360_tipos::entrada::EstadoEntrada::Descartada
    );
    // com o nome corrigido na ficha, o envio continua sendo dela
    sqlx::query("UPDATE pessoa SET nome = 'Rita de Cassia' WHERE id = ?")
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
    assert_eq!(grupo(&b, id).await.entradas, [e]);
    anonimizar(&b, id, &eu).await;
    assert!(titular::varrer(&b, "rita@").await.unwrap().is_empty());
    assert!(titular::varrer(&b, "Rita").await.unwrap().is_empty());
    let r = titular::ficha_do_envio(&b, e, false, &eu).await;
    assert_eq!(conflito(r), "entrada.anonimizada");

    // quem divide o contato com uma ficha: a tela mostra a parecida, e so' com a confirmacao abre outra
    let h = helena(&b).await;
    let da_filha = enviar_com(&b, origem, "Marta Prado", "", EMAIL).await;
    let r = titular::ficha_do_envio(&b, da_filha, false, &eu).await;
    assert!(
        matches!(r, Err(Erro::Duplicidade(ref v)) if v[0].id == h),
        "{r:?}"
    );
    let marta = titular::ficha_do_envio(&b, da_filha, true, &eu)
        .await
        .unwrap();
    assert_eq!(grupo(&b, marta).await.entradas, [da_filha]);
    // com ficha de pedido aberta por ele, o envio deixou de ser duvida na ficha da Helena
    assert!(grupo(&b, h).await.em_duvida.is_empty());
}

#[tokio::test]
async fn o_envio_descartado_perde_os_dados_depois_do_prazo_que_a_organizacao_escolheu() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let origem = canal(&b).await;
    let mut ids = Vec::new();
    for nome in ["Velho Um", "Novo Dois", "Pedido Tres", "Fila Quatro"] {
        let email = format!("{}@exemplo.com.br", nome[..4].to_lowercase());
        ids.push(enviar_com(&b, origem, nome, "", &email).await);
    }
    for (id, dias) in [(ids[0], 31), (ids[1], 29), (ids[2], 31)] {
        let d = crm360_tipos::entrada::Descartar {
            rev: 1,
            motivo: crm360_tipos::entrada::MotivoDescarte::Outro,
            texto: "Velho Um ligou".into(),
        };
        entrada::descartar(&b, id, &d, &eu).await.unwrap();
        sqlx::query("UPDATE entrada SET decidida_em = ? WHERE id = ?")
            .bind(tempo::texto(AGORA - Duration::days(dias)))
            .bind(id)
            .execute(b.pool())
            .await
            .unwrap();
    }
    titular::ficha_do_envio(&b, ids[2], false, &eu)
        .await
        .unwrap();
    // sem ninguem escolher, guarda sempre
    assert_eq!(titular::guarda_de_envios(&b).await.unwrap().dias, 0);
    assert_eq!(titular::expurgar_envios(&b, AGORA).await.unwrap(), 0);
    let g = |dias, rev| crm360_tipos::titular::GuardaDeEnvios { dias, rev };
    let r = titular::salvar_guarda_de_envios(&b, g(3651, 0), &eu).await;
    assert_eq!(campo(r), ("dias".to_string(), "titular.guarda_invalida"));
    let gravada = titular::salvar_guarda_de_envios(&b, g(30, 0), &eu)
        .await
        .unwrap();
    let r = titular::salvar_guarda_de_envios(&b, g(10, 0), &eu).await;
    assert_eq!(conflito(r), "geral.conflito");
    assert_eq!(titular::guarda_de_envios(&b).await.unwrap(), gravada);
    let outra = titular::salvar_guarda_de_envios(&b, g(31, gravada.rev), &eu)
        .await
        .unwrap();
    titular::salvar_guarda_de_envios(&b, g(30, outra.rev), &eu)
        .await
        .unwrap();

    assert_eq!(titular::expurgar_envios(&b, AGORA).await.unwrap(), 1);
    assert_eq!(titular::expurgar_envios(&b, AGORA).await.unwrap(), 0);
    let mut nomes = Vec::new();
    for id in &ids {
        nomes.push(entrada::por_id(&b, *id).await.unwrap().nome);
    }
    assert_eq!(nomes, [MARCADOR, "Novo Dois", "Pedido Tres", "Fila Quatro"]);
    assert!(titular::varrer(&b, "velh@").await.unwrap().is_empty());
    assert_eq!(
        contar(
            &b,
            "SELECT json_extract(dados, '$.quantos') FROM evento WHERE tipo = 'titular.envios_expurgados'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn a_consulta_do_cnpj_do_envio_some_com_a_eliminacao_e_a_vencida_some_sozinha() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let id = helena(&b).await;
    let origem = canal(&b).await;
    enviar_com(&b, origem, "Helena Prado", "", EMAIL).await;
    const CNPJ: &str = "11222333000181";
    sqlx::query("UPDATE entrada SET documento = ?")
        .bind(CNPJ)
        .execute(b.pool())
        .await
        .unwrap();
    // o envio aceito na ficha, com o CNPJ de empresario individual, que leva o nome da pessoa
    sqlx::query("UPDATE entrada SET pessoa_id = ?, estado = 'juntada', decidida_em = ?")
        .bind(id)
        .bind(tempo::texto(AGORA))
        .execute(b.pool())
        .await
        .unwrap();
    for (chave, ate) in [
        (CNPJ, AGORA + Duration::days(9)),
        ("22333444000100", AGORA - Duration::days(1)),
        ("33444555000100", AGORA + Duration::days(9)),
    ] {
        sqlx::query(
            "INSERT INTO consulta_cache (assunto, chave, situacao, dados, provedor, consultado_em, valido_ate)
             VALUES ('cnpj', ?, 'ok', '{\"razao\":\"HELENA PRADO 123\"}', 'brasilapi', ?, ?)",
        )
        .bind(chave)
        .bind(tempo::texto(AGORA))
        .bind(tempo::texto(ate))
        .execute(b.pool())
        .await
        .unwrap();
    }
    let guardadas = "SELECT count(*) FROM consulta_cache";
    assert_eq!(
        crm360_core::consulta::limpar_vencidas(&b, AGORA)
            .await
            .unwrap(),
        1
    );
    assert_eq!(contar(&b, guardadas).await, 2);
    anonimizar(&b, id, &eu).await;
    assert_eq!(contar(&b, guardadas).await, 1);
}

/// O banco num arquivo, com a Helena, a filha que divide o e-mail e um backup de antes da eliminacao.
struct Restauravel {
    p: Pasta,
    db: PathBuf,
    s: Segredo,
    chave: cofre::Chave,
    copia: PathBuf,
    helena: i64,
    da_filha: i64,
}

impl Restauravel {
    async fn novo(nome: &str) -> (Self, Banco, Autor) {
        let p = Pasta::nova(nome);
        let db = p.0.join("crm.db");
        let s = Segredo::novo_em_arquivo(&p.0.join("crm.segredo")).unwrap();
        let (chave, _) = cofre::criar(&db, &s).unwrap();
        let b = Banco::abrir_cifrado(&db, &chave).await.unwrap();
        let eu = usuario(&b, "admin").await;
        let helena = helena(&b).await;
        let origem = canal(&b).await;
        let da_filha = enviar_com(&b, origem, "Marta Prado", "", EMAIL).await;
        let pasta = p.0.join("backup");
        let copia = backup::fazer(&b, &pasta, AGORA - Duration::hours(1), &Autor::sistema())
            .await
            .unwrap();
        let copia = pasta.join(copia.nome);
        let r = Self {
            p,
            db,
            s,
            chave,
            copia,
            helena,
            da_filha,
        };
        (r, b, eu)
    }

    async fn restaurar(&self) -> Banco {
        backup::restaurar(&self.copia, &self.db, &self.s, AGORA)
            .await
            .unwrap();
        Banco::abrir_cifrado(&self.db, &self.chave).await.unwrap()
    }
}

async fn eliminar_com(b: &Banco, id: i64, eu: &Autor, envios: Vec<i64>) {
    let pedido_id = eliminacao(b, id, eu).await;
    let hash = titular::previa(b, id).await.unwrap().hash;
    let p = PedidoAnonimizacao {
        pedido_id,
        hash,
        envios,
    };
    titular::anonimizar(b, id, &p, eu, tempo::agora())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_eliminacao_refeita_repete_a_escolha_dos_envios_em_duvida() {
    for confirmado in [false, true] {
        let (r, b, eu) = Restauravel::novo("refeita").await;
        let envios = if confirmado { vec![r.da_filha] } else { vec![] };
        eliminar_com(&b, r.helena, &eu, envios).await;
        b.fechar().await;
        let b = r.restaurar().await;
        assert!(titular::varrer(&b, CPF).await.unwrap().is_empty());
        let nome = entrada::por_id(&b, r.da_filha).await.unwrap().nome;
        assert_eq!(nome == MARCADOR, confirmado, "{nome}");
        b.fechar().await;
        assert!(r.p.0.exists());
    }
}

#[tokio::test]
async fn a_eliminacao_refeita_nao_pega_outra_pessoa_que_ganhou_o_mesmo_id() {
    let (r, b, eu) = Restauravel::novo("outro-no-mesmo-id").await;
    // no backup, o id e' de outra pessoa, cadastrada noutra hora: o banco voltou atras e seguiu por outro caminho
    anonimizar(&b, r.helena, &eu).await;
    b.fechar().await;
    let arquivo = titular::caminho_da_supressao(&r.db);
    let linha = std::fs::read_to_string(&arquivo).unwrap();
    let mut v: Value = serde_json::from_str(linha.trim()).unwrap();
    let data = v["criadas"][0].as_str().unwrap().to_string();
    v["criadas"][0] = "2020-01-01T00:00:00Z".into();
    std::fs::write(&arquivo, format!("{v}\n")).unwrap();
    let b = r.restaurar().await;
    assert!(
        !titular::varrer(&b, CPF).await.unwrap().is_empty(),
        "e' outra pessoa: fica"
    );
    b.fechar().await;
    // a linha da versao anterior, sem a data: vale para quem ja' existia na eliminacao
    let sem_a_data = |em: &str| {
        let mut v = v.clone();
        v.as_object_mut().unwrap().remove("criadas");
        v["em"] = em.into();
        format!("{v}\n")
    };
    let antes = tempo::texto(tempo::ler(&data).unwrap() - Duration::seconds(1));
    for (em, some) in [(antes.as_str(), false), (data.as_str(), true)] {
        std::fs::write(&arquivo, sem_a_data(em)).unwrap();
        let b = r.restaurar().await;
        assert_eq!(titular::varrer(&b, CPF).await.unwrap().is_empty(), some);
        b.fechar().await;
    }
}

/// A eliminacao que nao entrou no banco nao pode ficar no arquivo: a proxima abertura a faria sozinha.
#[tokio::test]
async fn a_eliminacao_que_nao_gravou_nao_deixa_linha_no_arquivo_ao_lado() {
    let (r, b, eu) = Restauravel::novo("nao-gravou").await;
    // o ultimo passo antes do commit falha
    sqlx::query(
        "CREATE TRIGGER falha BEFORE UPDATE ON pedido_titular BEGIN SELECT RAISE(ABORT, 'disco cheio'); END",
    )
    .execute(b.pool())
    .await
    .unwrap();
    let pedido_id = eliminacao(&b, r.helena, &eu).await;
    let hash = titular::previa(&b, r.helena).await.unwrap().hash;
    let p = PedidoAnonimizacao {
        pedido_id,
        hash,
        ..Default::default()
    };
    assert!(titular::anonimizar(&b, r.helena, &p, &eu, AGORA)
        .await
        .is_err());
    assert!(!titular::caminho_da_supressao(&r.db).exists());
    b.fechar().await;
    let b = Banco::abrir_cifrado(&r.db, &r.chave).await.unwrap();
    assert!(!titular::varrer(&b, CPF).await.unwrap().is_empty());
    b.fechar().await;
}

/// A ficha aberta a partir do envio nasceu depois do backup: restaurado, so' o envio volta.
#[tokio::test]
async fn a_eliminacao_refeita_alcanca_o_envio_cuja_ficha_o_backup_nao_tem() {
    let (r, b, eu) = Restauravel::novo("so-o-envio").await;
    let rita = titular::ficha_do_envio(&b, r.da_filha, true, &eu)
        .await
        .unwrap();
    eliminar_com(&b, rita, &eu, vec![]).await;
    b.fechar().await;
    let b = r.restaurar().await;
    assert!(titular::varrer(&b, "Marta").await.unwrap().is_empty());
    assert!(!titular::varrer(&b, "Helena").await.unwrap().is_empty());
    b.fechar().await;
}

/// O arquivo ao lado nao aceitou a linha: a abertura seguinte completa, com os envios que quem atendeu confirmou.
#[tokio::test]
async fn a_linha_que_faltou_no_arquivo_ao_lado_volta_inteira_na_abertura() {
    let (r, b, eu) = Restauravel::novo("faltou-a-linha").await;
    eliminar_com(&b, r.helena, &eu, vec![r.da_filha]).await;
    let criada: String = sqlx::query_scalar("SELECT criado_em FROM pessoa WHERE id = ?")
        .bind(r.helena)
        .fetch_one(b.pool())
        .await
        .unwrap();
    b.fechar().await;
    let arquivo = titular::caminho_da_supressao(&r.db);
    std::fs::remove_file(&arquivo).unwrap();
    let b = Banco::abrir_cifrado(&r.db, &r.chave).await.unwrap();
    b.fechar().await;
    let v: Value = serde_json::from_str(std::fs::read_to_string(&arquivo).unwrap().trim()).unwrap();
    assert_eq!(v["criadas"], serde_json::json!([criada]));
    let b = r.restaurar().await;
    assert_eq!(
        entrada::por_id(&b, r.da_filha).await.unwrap().nome,
        MARCADOR
    );
    b.fechar().await;
}

#[tokio::test]
async fn a_ficha_do_envio_mesclada_vale_pela_que_ficou() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let origem = canal(&b).await;
    let envio = enviar_com(&b, origem, "Rita Alves", "", "rita@exemplo.com.br").await;
    let d = crm360_tipos::entrada::Descartar {
        rev: 1,
        motivo: crm360_tipos::entrada::MotivoDescarte::ForaDoPerfil,
        texto: String::new(),
    };
    entrada::descartar(&b, envio, &d, &eu).await.unwrap();
    let do_envio = titular::ficha_do_envio(&b, envio, false, &eu)
        .await
        .unwrap();
    let fica = ficha(&b, "Rita A.").await;
    let mut p = PedidoMescla {
        ficou_id: fica,
        saiu_id: do_envio,
        ..Default::default()
    };
    p.hash = mescla::planejar(&b, &p).await.unwrap().hash;
    mescla::mesclar(&b, &p, &eu, AGORA).await.unwrap();
    // o pedido repetido abre a que ficou
    assert_eq!(
        titular::ficha_do_envio(&b, envio, false, &eu)
            .await
            .unwrap(),
        fica
    );
    // outra pessoa com o mesmo e-mail e o mesmo nome nao leva o envio
    let mut e = PessoaEntrada {
        nome: "Rita Alves".into(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    e.contatos = vec![contato(TipoContato::Email, "rita@exemplo.com.br")];
    let xara = pessoa::salvar(&b, None, e, &eu).await.unwrap().id;
    let g = grupo(&b, xara).await;
    assert!(g.entradas.is_empty() && g.em_duvida.is_empty(), "{g:?}");
    // e o prazo dos descartados nao o alcanca, enquanto houver ficha
    let guarda = crm360_tipos::titular::GuardaDeEnvios { dias: 1, rev: 0 };
    titular::salvar_guarda_de_envios(&b, guarda, &eu)
        .await
        .unwrap();
    let depois = tempo::agora() + Duration::days(9);
    assert_eq!(titular::expurgar_envios(&b, depois).await.unwrap(), 0);
    sqlx::query("UPDATE pessoa SET excluido_em = ? WHERE id = ?")
        .bind(tempo::texto(AGORA))
        .bind(fica)
        .execute(b.pool())
        .await
        .unwrap();
    assert_eq!(titular::expurgar_envios(&b, depois).await.unwrap(), 1);
}

/// O prazo mudou para "guardar sempre" enquanto o expurgo esperava a vez de gravar.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn o_expurgo_que_esperava_a_vez_usa_o_prazo_novo() {
    let (r, b, eu) = Restauravel::novo("prazo-no-meio").await;
    let d = crm360_tipos::entrada::Descartar {
        rev: 1,
        motivo: crm360_tipos::entrada::MotivoDescarte::ForaDoPerfil,
        texto: String::new(),
    };
    entrada::descartar(&b, r.da_filha, &d, &eu).await.unwrap();
    let g = |dias, rev| crm360_tipos::titular::GuardaDeEnvios { dias, rev };
    titular::salvar_guarda_de_envios(&b, g(1, 0), &eu)
        .await
        .unwrap();
    let mut trava = b.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    let (b2, depois) = (b.clone(), tempo::agora() + Duration::days(9));
    let expurgo = tokio::spawn(async move { titular::expurgar_envios(&b2, depois).await });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    sqlx::query("UPDATE configuracao SET valor = json_set(valor, '$.dias', 0) WHERE chave = 'titular.guarda_de_envios'")
        .execute(&mut *trava)
        .await
        .unwrap();
    trava.commit().await.unwrap();
    assert_eq!(expurgo.await.unwrap().unwrap(), 0);
    assert_eq!(
        entrada::por_id(&b, r.da_filha).await.unwrap().nome,
        "Marta Prado"
    );
    b.fechar().await;
}

/// A empresa eliminada leva o vinculo; o numero dele, livre, vai para outro, que nao e' da mescla de ninguem.
#[tokio::test]
async fn o_vinculo_que_sumiu_com_a_eliminacao_sai_da_mescla_dos_outros() {
    let b = banco().await;
    let eu = usuario(&b, "admin").await;
    let mut empresas = Vec::new();
    for nome in ["Padaria", "Mercado"] {
        let e = PessoaEntrada {
            nome: nome.into(),
            tipo: crm360_tipos::pessoa::TipoPessoa::Juridica,
            ..Default::default()
        };
        empresas.push(pessoa::salvar(&b, None, e, &eu).await.unwrap().id);
    }
    let (fica, sai) = (ficha(&b, "Ana Souza").await, ficha(&b, "Ana S.").await);
    let vincular = |pessoa_id: i64, empresa_id: i64| {
        let b = b.clone();
        async move {
            sqlx::query("INSERT INTO vinculo (pessoa_id, empresa_id, cargo) VALUES (?, ?, '')")
                .bind(pessoa_id)
                .bind(empresa_id)
                .execute(b.pool())
                .await
                .unwrap()
                .last_insert_rowid()
        }
    };
    let velho = vincular(sai, empresas[0]).await;
    let mut p = PedidoMescla {
        ficou_id: fica,
        saiu_id: sai,
        ..Default::default()
    };
    p.hash = mescla::planejar(&b, &p).await.unwrap().hash;
    let m = mescla::mesclar(&b, &p, &eu, AGORA).await.unwrap();
    anonimizar(&b, empresas[0], &eu).await;
    assert_eq!(
        vincular(fica, empresas[1]).await,
        velho,
        "o numero voltou a ser usado"
    );
    let d = mescla::desfazer(&b, m, 1, &eu, AGORA).await.unwrap();
    assert_eq!(d.faltaram, 1);
    let de_quem: i64 = sqlx::query_scalar("SELECT pessoa_id FROM vinculo WHERE id = ?")
        .bind(velho)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert_eq!(de_quem, fica);
}

/// O que cada envio poe na lista de supressao: so' o que e' da pessoa que pediu.
#[tokio::test]
async fn da_lista_de_supressao_so_o_que_e_da_pessoa_no_envio() {
    const CNPJ: &str = "11222333000181";
    const NOVO: &str = "novo@exemplo.com.br";
    // (documento da ficha, nome no envio, documento no envio, outra ficha com esse documento e o e-mail novo,
    //  vai o documento, vai o e-mail novo)
    for (da_ficha, nome, doc, outra, vai_doc, vai_email) in [
        // a empresa em que trabalha: nem o CNPJ nem o contato da empresa
        (CPF, "Padaria Prado", CNPJ, false, false, false),
        ("", "Padaria Prado", CNPJ, false, false, false),
        // ela mesma, com o CNPJ do negocio dela: o contato e' dela
        (CPF, "Rita Alves", CNPJ, false, false, true),
        ("", "Rita Alves", CNPJ, false, true, true),
        // o que ja' e' de outra ficha fica com ela
        ("", "Rita Alves", CNPJ, true, false, false),
        // quem atende confirmou, e um CPF e' de pessoa
        ("", "R. Alves Costa", OUTRO_CPF, false, true, true),
        // sem documento no envio
        (CPF, "Rita A. Costa", "", false, false, true),
    ] {
        let caso = format!("{da_ficha:?} {nome} {doc:?} {outra}");
        let b = banco().await;
        let eu = usuario(&b, "admin").await;
        let origem = canal(&b).await;
        let com = |nome: &str, documento: &str, contatos: Vec<Contato>| PessoaEntrada {
            nome: nome.into(),
            documento: documento.into(),
            tipo: if documento.len() == 14 {
                crm360_tipos::pessoa::TipoPessoa::Juridica
            } else {
                Default::default()
            },
            contatos,
            ignorar_parecidas: true,
            ..Default::default()
        };
        let e = com(
            "Rita Alves",
            da_ficha,
            vec![contato(TipoContato::Telefone, FONE)],
        );
        let rita = pessoa::salvar(&b, None, e, &eu).await.unwrap().id;
        if outra {
            let e = com("Padaria", doc, vec![contato(TipoContato::Email, NOVO)]);
            pessoa::salvar(&b, None, e, &eu).await.unwrap();
        }
        let e = Envio {
            nome: nome.into(),
            documento: doc.into(),
            email: NOVO.into(),
            telefone: FONE.into(),
            ..Default::default()
        };
        let envio = entrada::receber(&b, origem, "", &e, tempo::agora())
            .await
            .unwrap()
            .id;
        let g = grupo(&b, rita).await;
        eliminar_com(&b, rita, &eu, g.em_duvida).await;
        let l = entrada::por_id(&b, envio).await.unwrap();
        assert_eq!(l.nome, MARCADOR, "{caso}");
        // a planilha com um dado de cada vez diz o que ficou na lista
        let barrada = |cabecalho: &'static str, valor: &str| {
            let planilha = format!("Nome;{cabecalho}\nQualquer Nome;{valor}\n");
            let p = PedidoImportacao {
                arquivo: "clientes.csv".into(),
                conteudo: BASE64.encode(planilha.as_bytes()),
                mapa: None,
                campos: None,
            };
            let b = b.clone();
            async move {
                let (_, s) = importacao::importar(&b, &p, &Autor::sistema(), tempo::agora())
                    .await
                    .unwrap();
                s.linhas
                    .iter()
                    .any(|l| l.motivo == "importacao.titular_suprimido")
            }
        };
        assert!(
            barrada("Telefone", FONE).await,
            "{caso}: o contato da ficha"
        );
        assert_eq!(barrada("E-mail", NOVO).await, vai_email, "{caso}: e-mail");
        if !doc.is_empty() {
            assert_eq!(barrada("CPF/CNPJ", doc).await, vai_doc, "{caso}: documento");
        }
    }
}
