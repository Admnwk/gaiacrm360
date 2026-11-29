// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mensagem pelo WhatsApp: o modelo com variaveis fechadas, o texto de uma passada que recusa o que nao sabe
//! trocar, o numero so' de contato que abre conversa, o consentimento pela finalidade e o registro antes do link.

use crm360_core::banco::Banco;
use crm360_core::consentimento;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::mensagem::{self, codificar, renderizar, Falha, CORPO_MAX, TEXTO_MAX};
use crm360_core::pessoa;
use crm360_tipos::consentimento::{
    Acao, AlteraFinalidade, BaseLegal, Canal, NovaFinalidade, NovoConsentimento, NovoTermo,
};
use crm360_tipos::mensagem::{AbrirConversa, AlteraModelo, NovoModelo};
use crm360_tipos::pessoa::{Contato, PessoaEntrada, TipoContato, TipoPessoa};

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

async fn usuario(b: &Banco, login: &str) -> Autor {
    Autor::usuario(b.criar_usuario_para_teste(login, true).await.unwrap())
}

fn contato(tipo: TipoContato, valor: &str, principal: bool) -> Contato {
    Contato {
        id: None,
        tipo,
        valor: valor.into(),
        rotulo: String::new(),
        principal,
    }
}

async fn ficha_com(b: &Banco, nome: &str, contatos: Vec<Contato>, responsavel: Option<i64>) -> i64 {
    let e = PessoaEntrada {
        nome: nome.into(),
        contatos,
        responsavel_id: responsavel,
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

async fn contatos_da(b: &Banco, pessoa_id: i64) -> Vec<i64> {
    sqlx::query_scalar("SELECT id FROM pessoa_contato WHERE pessoa_id = ? ORDER BY id")
        .bind(pessoa_id)
        .fetch_all(b.pool())
        .await
        .unwrap()
}

async fn finalidade(b: &Banco, sistema: &str) -> i64 {
    consentimento::da_instalacao(b, sistema).await.unwrap()
}

async fn modelo(b: &Banco, nome: &str, finalidade_id: i64, corpo: &str) -> i64 {
    let n = NovoModelo {
        nome: nome.into(),
        finalidade_id,
        corpo: corpo.into(),
    };
    mensagem::criar_modelo(b, &n, &Autor::sistema())
        .await
        .unwrap()
}

fn campos<T: std::fmt::Debug>(r: Result<T, Erro>) -> Vec<(String, &'static str)> {
    match r {
        Err(Erro::Campos(ps)) => ps.into_iter().map(|p| (p.campo, p.codigo)).collect(),
        outro => panic!("esperava campos, veio {outro:?}"),
    }
}

async fn contar(b: &Banco, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(b.pool())
        .await
        .unwrap()
}

async fn consentir_marketing(b: &Banco, pessoa_id: i64) {
    let m = finalidade(b, "marketing").await;
    let f = consentimento::finalidade(b, m).await.unwrap();
    let termo = match f.termo {
        Some(t) => t.id,
        None => {
            let n = NovoTermo {
                texto: "Quero receber ofertas.".into(),
                pede_renovar: false,
                versao_atual: 0,
            };
            consentimento::publicar_termo(b, m, &n, &Autor::sistema())
                .await
                .unwrap()
                .id
        }
    };
    let n = NovoConsentimento {
        finalidade_id: m,
        acao: Acao::Concede,
        canal: Canal::Telefone,
        termo_id: Some(termo),
        motivo: None,
    };
    consentimento::registrar(b, pessoa_id, &n, &Autor::sistema())
        .await
        .unwrap();
}

// ------------------------------------------------------------------ texto

const VARS: &[(&str, &str)] = &[
    ("primeiro_nome", "Ana"),
    ("nome", "Ana Souza"),
    ("responsavel", ""),
];

#[test]
fn as_variaveis_trocam_numa_passada_com_ou_sem_espaco() {
    assert_eq!(
        renderizar("Oi {{primeiro_nome}}, tudo bem? {{ nome }}", VARS).as_deref(),
        Ok("Oi Ana, tudo bem? Ana Souza")
    );
    assert_eq!(
        renderizar("sem variavel", VARS).as_deref(),
        Ok("sem variavel")
    );
    // o valor que tem chaves nao e' trocado de novo
    let v = [("nome", "{{primeiro_nome}}"), ("primeiro_nome", "Ana")];
    assert_eq!(
        renderizar("{{nome}} e {{primeiro_nome}}", &v).as_deref(),
        Ok("{{primeiro_nome}} e Ana")
    );
}

#[test]
fn variavel_desconhecida_aberta_ou_vazia_recusa_com_o_nome() {
    assert_eq!(
        renderizar("Oi {{cliente}}", VARS),
        Err(Falha::Desconhecida("cliente".into()))
    );
    assert_eq!(renderizar("Oi {{nome", VARS), Err(Falha::Aberta));
    assert_eq!(
        renderizar("Fala com {{responsavel}}", VARS),
        Err(Falha::Vazia("responsavel".into()))
    );
    assert_eq!(
        Falha::Desconhecida("x".into()).codigo(),
        "mensagem.variavel_desconhecida"
    );
    assert_eq!(Falha::Aberta.codigo(), "mensagem.chave_aberta");
    assert_eq!(Falha::Vazia("x".into()).codigo(), "mensagem.variavel_vazia");
}

#[test]
fn o_texto_vai_no_link_por_cento_byte_a_byte() {
    assert_eq!(
        codificar("Olá & 100%\nok?#"),
        "Ol%C3%A1%20%26%20100%25%0Aok%3F%23"
    );
    assert_eq!(codificar("a-b_c.d~"), "a-b_c.d~");
    assert_eq!(
        mensagem::link("5534999990000", "Oi Ana"),
        "https://wa.me/5534999990000?text=Oi%20Ana"
    );
}

// ------------------------------------------------------------------ modelos

#[tokio::test]
async fn modelo_confere_nome_corpo_variaveis_e_finalidade() {
    let b = banco().await;
    let at = finalidade(&b, "atendimento").await;
    let r = mensagem::criar_modelo(
        &b,
        &NovoModelo {
            nome: "  ".into(),
            finalidade_id: 999,
            corpo: "Oi {{cliente}}".into(),
        },
        &Autor::sistema(),
    )
    .await;
    assert_eq!(
        campos(r),
        vec![
            ("nome".into(), "geral.obrigatorio"),
            ("finalidade_id".into(), "mensagem.finalidade_invalida"),
            ("corpo".into(), "mensagem.variavel_desconhecida"),
        ]
    );
    let longo = NovoModelo {
        nome: "x".repeat(61),
        finalidade_id: at,
        corpo: "a".repeat(CORPO_MAX + 1),
    };
    assert_eq!(
        campos(mensagem::criar_modelo(&b, &longo, &Autor::sistema()).await),
        vec![
            ("nome".into(), "geral.muito_longo"),
            ("corpo".into(), "geral.muito_longo"),
        ]
    );
    let vazio = NovoModelo {
        nome: "Vazio".into(),
        finalidade_id: at,
        corpo: " \n ".into(),
    };
    assert_eq!(
        campos(mensagem::criar_modelo(&b, &vazio, &Autor::sistema()).await),
        vec![("corpo".into(), "geral.obrigatorio")]
    );
    let aberto = NovoModelo {
        nome: "Aberto".into(),
        finalidade_id: at,
        corpo: "Oi {{nome".into(),
    };
    assert_eq!(
        campos(mensagem::criar_modelo(&b, &aberto, &Autor::sistema()).await),
        vec![("corpo".into(), "mensagem.chave_aberta")]
    );
    assert_eq!(contar(&b, "SELECT count(*) FROM modelo_mensagem").await, 0);
}

#[tokio::test]
async fn nome_repetido_sem_acento_nem_caixa_recusa_entre_os_ativos() {
    let b = banco().await;
    let at = finalidade(&b, "atendimento").await;
    let id = modelo(&b, "Lembrete", at, "Oi {{primeiro_nome}}").await;
    let r = mensagem::criar_modelo(
        &b,
        &NovoModelo {
            nome: " LEMBRÉTE ".into(),
            finalidade_id: at,
            corpo: "x".into(),
        },
        &Autor::sistema(),
    )
    .await;
    assert_eq!(campos(r), vec![("nome".into(), "mensagem.nome_repetido")]);
    // desativado, o nome fica livre
    let m = mensagem::modelos(&b, true).await.unwrap().itens.remove(0);
    let a = AlteraModelo {
        nome: m.nome,
        finalidade_id: at,
        corpo: m.corpo,
        ativo: false,
        rev: m.rev,
    };
    mensagem::alterar_modelo(&b, id, &a, &Autor::sistema())
        .await
        .unwrap();
    modelo(&b, "lembrete", at, "Outro").await;
}

#[tokio::test]
async fn alterar_confere_a_versao_e_o_evento_nao_leva_o_texto() {
    let b = banco().await;
    let at = finalidade(&b, "atendimento").await;
    let eu = usuario(&b, "gestora").await;
    let id = modelo(&b, "Retorno", at, "Texto SIGILOSO {{nome}}").await;
    let a = AlteraModelo {
        nome: "Retorno da visita".into(),
        finalidade_id: at,
        corpo: "Oi {{primeiro_nome}}".into(),
        ativo: true,
        rev: 1,
    };
    mensagem::alterar_modelo(&b, id, &a, &eu).await.unwrap();
    let r = mensagem::alterar_modelo(&b, id, &a, &eu).await;
    assert!(matches!(r, Err(Erro::Conflito("geral.conflito"))), "{r:?}");
    let r = mensagem::alterar_modelo(&b, 999, &a, &eu).await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)), "{r:?}");
    let m = &mensagem::modelos(&b, true).await.unwrap().itens[0];
    assert_eq!((m.nome.as_str(), m.rev), ("Retorno da visita", 2));
    let dados: Vec<String> = sqlx::query_scalar(
        "SELECT dados FROM evento WHERE tipo = 'modelo.configurado' ORDER BY id",
    )
    .fetch_all(b.pool())
    .await
    .unwrap();
    assert_eq!(dados.len(), 2, "{dados:?}");
    assert!(
        dados
            .iter()
            .all(|d| !d.contains("SIGILOSO") && !d.contains("{{")),
        "{dados:?}"
    );
}

#[tokio::test]
async fn quem_envia_ve_so_os_ativos_e_a_lista_traz_as_variaveis() {
    let b = banco().await;
    let at = finalidade(&b, "atendimento").await;
    modelo(&b, "B", at, "b").await;
    let id = modelo(&b, "A", at, "a").await;
    let a = AlteraModelo {
        nome: "A".into(),
        finalidade_id: at,
        corpo: "a".into(),
        ativo: false,
        rev: 1,
    };
    mensagem::alterar_modelo(&b, id, &a, &Autor::sistema())
        .await
        .unwrap();
    let todos = mensagem::modelos(&b, true).await.unwrap();
    let nomes: Vec<&str> = todos.itens.iter().map(|m| m.nome.as_str()).collect();
    assert_eq!(nomes, ["A", "B"]);
    let ativos = mensagem::modelos(&b, false).await.unwrap();
    assert_eq!(ativos.itens.len(), 1);
    let chaves: Vec<&str> = ativos.variaveis.iter().map(|v| v.chave.as_str()).collect();
    assert_eq!(
        chaves,
        ["primeiro_nome", "nome", "responsavel", "atendente"]
    );
    assert!(ativos.variaveis.iter().all(|v| !v.descricao.is_empty()));
    assert_eq!(ativos.corpo_max, CORPO_MAX as i64);
}

// ------------------------------------------------------------------ previa

#[tokio::test]
async fn previa_lista_so_numeros_que_abrem_conversa_o_whatsapp_primeiro() {
    let b = banco().await;
    let p = ficha_com(
        &b,
        "Ana Souza",
        vec![
            // o celular e' o principal dos telefones: o WhatsApp vem antes mesmo assim
            contato(TipoContato::Telefone, "(34) 3333-0000", false),
            contato(TipoContato::Telefone, "(34) 98888-0000", true),
            contato(TipoContato::Email, "ana@exemplo.com", true),
            contato(TipoContato::Whatsapp, "(34) 97777-0000", false),
            contato(TipoContato::Whatsapp, "0800 000 0000", false),
        ],
        None,
    )
    .await;
    let ids = contatos_da(&b, p).await;
    let pr = mensagem::previa(&b, p, None, &Autor::sistema())
        .await
        .unwrap();
    let numeros: Vec<(i64, &str, bool)> = pr
        .numeros
        .iter()
        .map(|n| (n.contato_id, n.valor.as_str(), n.whatsapp))
        .collect();
    assert_eq!(
        numeros,
        [
            (ids[3], "(34) 97777-0000", true),
            (ids[1], "(34) 98888-0000", false)
        ]
    );
    assert_eq!(pr.texto, "");
    assert_eq!(pr.texto_max, TEXTO_MAX as i64);
}

#[tokio::test]
async fn previa_troca_as_variaveis_e_diz_o_bloqueio_de_cada_modelo() {
    let b = banco().await;
    let at = finalidade(&b, "atendimento").await;
    let mk = finalidade(&b, "marketing").await;
    let vendedora = usuario(&b, "Carla").await;
    let p = ficha_com(
        &b,
        "Ana Souza",
        vec![contato(TipoContato::Whatsapp, "(34) 97777-0000", true)],
        None,
    )
    .await;
    let boas = modelo(
        &b,
        "Boas-vindas",
        at,
        "Oi {{primeiro_nome}}, aqui e' {{atendente}}.",
    )
    .await;
    let oferta = modelo(&b, "Oferta", mk, "Promocao para {{nome}}").await;
    let resp = modelo(&b, "Responsavel", at, "Fale com {{responsavel}}").await;

    let pr = mensagem::previa(&b, p, Some(boas), &vendedora)
        .await
        .unwrap();
    assert_eq!(pr.modelo_id, Some(boas));
    assert_eq!(pr.texto, "Oi Ana, aqui e' Carla.");
    let bloqueio = |id: i64| {
        pr.modelos
            .iter()
            .find(|m| m.id == id)
            .map(|m| (m.bloqueio.clone(), m.motivo.is_empty()))
            .unwrap()
    };
    assert_eq!(bloqueio(boas), (String::new(), true));
    assert_eq!(
        bloqueio(oferta),
        ("mensagem.sem_consentimento".into(), false)
    );
    assert_eq!(bloqueio(resp), ("mensagem.variavel_vazia".into(), false));

    // escolher um modelo bloqueado nao traz texto
    let pr = mensagem::previa(&b, p, Some(oferta), &vendedora)
        .await
        .unwrap();
    assert_eq!(pr.texto, "");

    consentir_marketing(&b, p).await;
    let pr = mensagem::previa(&b, p, Some(oferta), &vendedora)
        .await
        .unwrap();
    assert_eq!(pr.texto, "Promocao para Ana Souza");
}

#[tokio::test]
async fn primeiro_nome_da_empresa_e_a_fantasia() {
    let b = banco().await;
    let at = finalidade(&b, "atendimento").await;
    let e = PessoaEntrada {
        tipo: TipoPessoa::Juridica,
        nome: "Padaria Pao Quente Ltda".into(),
        fantasia: "Pao Quente".into(),
        contatos: vec![contato(TipoContato::Whatsapp, "(34) 97777-0000", true)],
        ignorar_parecidas: true,
        ..Default::default()
    };
    let p = pessoa::salvar(&b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id;
    let m = modelo(&b, "Oi", at, "Oi {{primeiro_nome}}").await;
    let pr = mensagem::previa(&b, p, Some(m), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(pr.texto, "Oi Pao Quente");
}

// ------------------------------------------------------------------ abrir e enviada

#[tokio::test]
async fn abrir_registra_antes_do_link_sem_o_texto_nem_o_numero() {
    let b = banco().await;
    let at = finalidade(&b, "atendimento").await;
    let eu = usuario(&b, "carla").await;
    let p = ficha_com(
        &b,
        "Ana Souza",
        vec![contato(TipoContato::Telefone, "(34) 98888-7766", true)],
        None,
    )
    .await;
    let c = contatos_da(&b, p).await[0];
    let m = modelo(&b, "Retorno", at, "Oi {{primeiro_nome}}").await;
    let aberta = mensagem::abrir(
        &b,
        p,
        &AbrirConversa {
            contato_id: c,
            modelo_id: Some(m),
            texto: "Oi Ana, TEXTO EDITADO & pronto".into(),
        },
        &eu,
    )
    .await
    .unwrap();
    assert_eq!(
        aberta.url,
        "https://wa.me/5534988887766?text=Oi%20Ana%2C%20TEXTO%20EDITADO%20%26%20pronto"
    );
    let (tipo, dados, pessoa_id): (String, String, i64) =
        sqlx::query_as("SELECT tipo, dados, pessoa_id FROM evento WHERE id = ?")
            .bind(aberta.evento_id)
            .fetch_one(b.pool())
            .await
            .unwrap();
    assert_eq!((tipo.as_str(), pessoa_id), ("mensagem.aberta", p));
    assert!(
        dados.contains("Retorno") && dados.contains(&format!("\"contato_id\":{c}")),
        "{dados}"
    );
    assert!(
        !dados.contains("EDITADO") && !dados.contains("98888") && !dados.contains("5534"),
        "{dados}"
    );
}

#[tokio::test]
async fn abrir_sem_modelo_e_atendimento_e_confere_o_texto() {
    let b = banco().await;
    let p = ficha_com(
        &b,
        "Ana",
        vec![contato(TipoContato::Whatsapp, "(34) 97777-0000", true)],
        None,
    )
    .await;
    let c = contatos_da(&b, p).await[0];
    let pedir = |texto: String| AbrirConversa {
        contato_id: c,
        modelo_id: None,
        texto,
    };
    assert_eq!(
        campos(mensagem::abrir(&b, p, &pedir("  ".into()), &Autor::sistema()).await),
        vec![("texto".into(), "geral.obrigatorio")]
    );
    assert_eq!(
        campos(mensagem::abrir(&b, p, &pedir("a".repeat(TEXTO_MAX + 1)), &Autor::sistema()).await),
        vec![("texto".into(), "geral.muito_longo")]
    );
    let ok = mensagem::abrir(&b, p, &pedir("Oi".into()), &Autor::sistema())
        .await
        .unwrap();
    assert!(ok.url.starts_with("https://wa.me/5534977770000?text="));
    let dados: String = sqlx::query_scalar("SELECT dados FROM evento WHERE id = ?")
        .bind(ok.evento_id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert!(
        dados.contains("\"finalidade\":\"Atendimento\"") || dados.contains("atendimento"),
        "{dados}"
    );
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'mensagem.aberta'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn sem_numero_que_abra_conversa_recusa_e_nada_se_registra() {
    let b = banco().await;
    let p = ficha_com(
        &b,
        "Ana",
        vec![
            contato(TipoContato::Telefone, "(34) 3333-0000", true),
            contato(TipoContato::Whatsapp, "0800 000 0000", false),
        ],
        None,
    )
    .await;
    let outra = ficha_com(
        &b,
        "Bia",
        vec![contato(TipoContato::Whatsapp, "(34) 97777-0000", true)],
        None,
    )
    .await;
    let do_fixo = contatos_da(&b, p).await;
    let da_outra = contatos_da(&b, outra).await[0];
    for c in [do_fixo[0], do_fixo[1], da_outra, 999] {
        let r = mensagem::abrir(
            &b,
            p,
            &AbrirConversa {
                contato_id: c,
                modelo_id: None,
                texto: "Oi".into(),
            },
            &Autor::sistema(),
        )
        .await;
        assert_eq!(
            campos(r),
            vec![("contato_id".into(), "mensagem.sem_numero")],
            "{c}"
        );
    }
    assert!(mensagem::previa(&b, p, None, &Autor::sistema())
        .await
        .unwrap()
        .numeros
        .is_empty());
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo LIKE 'mensagem.%'"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn marketing_so_com_consentimento_e_servico_segue_depois_de_revogar() {
    let b = banco().await;
    let at = finalidade(&b, "atendimento").await;
    let mk = finalidade(&b, "marketing").await;
    let p = ficha_com(
        &b,
        "Ana",
        vec![contato(TipoContato::Whatsapp, "(34) 97777-0000", true)],
        None,
    )
    .await;
    let c = contatos_da(&b, p).await[0];
    let oferta = modelo(&b, "Oferta", mk, "Promocao").await;
    let servico = modelo(&b, "Servico", at, "Seu pedido chegou").await;
    let pedir = |modelo_id| AbrirConversa {
        contato_id: c,
        modelo_id: Some(modelo_id),
        texto: "Oi".into(),
    };
    let r = mensagem::abrir(&b, p, &pedir(oferta), &Autor::sistema()).await;
    assert!(
        matches!(r, Err(Erro::Conflito("mensagem.sem_consentimento"))),
        "{r:?}"
    );
    consentir_marketing(&b, p).await;
    mensagem::abrir(&b, p, &pedir(oferta), &Autor::sistema())
        .await
        .unwrap();
    let revoga = NovoConsentimento {
        finalidade_id: mk,
        acao: Acao::Revoga,
        canal: Canal::Whatsapp,
        termo_id: None,
        motivo: Some(crm360_tipos::consentimento::MotivoRevogacao::PedidoDoTitular),
    };
    consentimento::registrar(&b, p, &revoga, &Autor::sistema())
        .await
        .unwrap();
    let r = mensagem::abrir(&b, p, &pedir(oferta), &Autor::sistema()).await;
    assert!(
        matches!(r, Err(Erro::Conflito("mensagem.sem_consentimento"))),
        "{r:?}"
    );
    mensagem::abrir(&b, p, &pedir(servico), &Autor::sistema())
        .await
        .unwrap();
}

#[tokio::test]
async fn modelo_desativado_ou_de_finalidade_desligada_nao_se_usa() {
    let b = banco().await;
    let p = ficha_com(
        &b,
        "Ana",
        vec![contato(TipoContato::Whatsapp, "(34) 97777-0000", true)],
        None,
    )
    .await;
    let c = contatos_da(&b, p).await[0];
    let nova = NovaFinalidade {
        nome: "Pos-venda".into(),
        descricao: "Acompanhar a entrega.".into(),
        dados: "nome e telefone".into(),
        base_legal: BaseLegal::Contrato,
        ..Default::default()
    };
    let f = consentimento::criar_finalidade(&b, &nova, &Autor::sistema())
        .await
        .unwrap()
        .id;
    let m = modelo(&b, "Entrega", f, "Chegou").await;
    let pedir = AbrirConversa {
        contato_id: c,
        modelo_id: Some(m),
        texto: "Chegou".into(),
    };
    mensagem::abrir(&b, p, &pedir, &Autor::sistema())
        .await
        .unwrap();
    let atual = consentimento::finalidade(&b, f).await.unwrap();
    let desliga = AlteraFinalidade {
        nome: atual.nome.clone(),
        descricao: atual.descricao.clone(),
        dados: atual.dados.clone(),
        base_legal: atual.base_legal,
        retencao: atual.retencao.clone(),
        acesso: atual.acesso.clone(),
        compartilhamento: atual.compartilhamento.clone(),
        ativo: false,
        rev: atual.rev,
    };
    consentimento::alterar_finalidade(&b, f, &desliga, &Autor::sistema())
        .await
        .unwrap();
    let r = mensagem::abrir(&b, p, &pedir, &Autor::sistema()).await;
    assert_eq!(
        campos(r),
        vec![("modelo_id".into(), "mensagem.modelo_indisponivel")]
    );
    let pr = mensagem::previa(&b, p, None, &Autor::sistema())
        .await
        .unwrap();
    assert!(pr.modelos.iter().all(|x| x.id != m), "{:?}", pr.modelos);

    let at = finalidade(&b, "atendimento").await;
    let m2 = modelo(&b, "Velho", at, "x").await;
    let a = AlteraModelo {
        nome: "Velho".into(),
        finalidade_id: at,
        corpo: "x".into(),
        ativo: false,
        rev: 1,
    };
    mensagem::alterar_modelo(&b, m2, &a, &Autor::sistema())
        .await
        .unwrap();
    let r = mensagem::abrir(
        &b,
        p,
        &AbrirConversa {
            modelo_id: Some(m2),
            ..pedir.clone()
        },
        &Autor::sistema(),
    )
    .await;
    assert_eq!(
        campos(r),
        vec![("modelo_id".into(), "mensagem.modelo_indisponivel")]
    );
    let r = mensagem::abrir(
        &b,
        p,
        &AbrirConversa {
            modelo_id: Some(999),
            ..pedir
        },
        &Autor::sistema(),
    )
    .await;
    assert_eq!(
        campos(r),
        vec![("modelo_id".into(), "mensagem.modelo_indisponivel")]
    );
}

#[tokio::test]
async fn ficha_excluida_ou_anonimizada_nao_abre_conversa() {
    let b = banco().await;
    let contatos = || vec![contato(TipoContato::Whatsapp, "(34) 97777-0000", true)];
    let excluida = ficha_com(&b, "Ana", contatos(), None).await;
    let anonima = ficha_com(&b, "Bia", contatos(), None).await;
    let c1 = contatos_da(&b, excluida).await[0];
    let c2 = contatos_da(&b, anonima).await[0];
    pessoa::excluir(&b, excluida, 1, &Autor::sistema())
        .await
        .unwrap();
    sqlx::query("UPDATE pessoa SET anonimizada_em = '2026-11-29T00:00:00Z' WHERE id = ?")
        .bind(anonima)
        .execute(b.pool())
        .await
        .unwrap();
    for (p, c) in [(excluida, c1), (anonima, c2), (999, c1)] {
        let r = mensagem::abrir(
            &b,
            p,
            &AbrirConversa {
                contato_id: c,
                modelo_id: None,
                texto: "Oi".into(),
            },
            &Autor::sistema(),
        )
        .await;
        assert!(matches!(r, Err(Erro::NaoEncontrado)), "{p}: {r:?}");
        let r = mensagem::previa(&b, p, None, &Autor::sistema()).await;
        assert!(matches!(r, Err(Erro::NaoEncontrado)), "{p}: {r:?}");
    }
}

#[tokio::test]
async fn marcar_enviada_conta_como_contato_uma_vez_so() {
    let b = banco().await;
    let p = ficha_com(
        &b,
        "Ana",
        vec![contato(TipoContato::Whatsapp, "(34) 97777-0000", true)],
        None,
    )
    .await;
    let outra = ficha_com(&b, "Bia", vec![], None).await;
    let c = contatos_da(&b, p).await[0];
    let aberta = mensagem::abrir(
        &b,
        p,
        &AbrirConversa {
            contato_id: c,
            modelo_id: None,
            texto: "Oi".into(),
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    // aberta nao e' contato: a pessoa pode nem ter recebido
    let ficha = pessoa::ficha(
        &b,
        p,
        pessoa::Visao { ver_pii: true },
        crm360_core::tempo::agora(),
    )
    .await
    .unwrap();
    assert_eq!(
        ficha.resumo.dias_sem_contato, None,
        "{:?}",
        ficha.resumo.dias_sem_contato
    );

    let r = mensagem::marcar_enviada(&b, outra, aberta.evento_id, &Autor::sistema()).await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)), "{r:?}");
    let nota: i64 = pessoa::nota(&b, p, "ligou", &Autor::sistema())
        .await
        .unwrap();
    let r = mensagem::marcar_enviada(&b, p, nota, &Autor::sistema()).await;
    assert!(
        matches!(r, Err(Erro::NaoEncontrado)),
        "evento que nao e' mensagem.aberta: {r:?}"
    );

    mensagem::marcar_enviada(&b, p, aberta.evento_id, &Autor::sistema())
        .await
        .unwrap();
    let r = mensagem::marcar_enviada(&b, p, aberta.evento_id, &Autor::sistema()).await;
    assert!(
        matches!(r, Err(Erro::Conflito("mensagem.ja_enviada"))),
        "{r:?}"
    );
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'mensagem.enviada'"
        )
        .await,
        1
    );
    let ficha = pessoa::ficha(
        &b,
        p,
        pessoa::Visao { ver_pii: true },
        crm360_core::tempo::agora(),
    )
    .await
    .unwrap();
    assert_eq!(
        ficha.resumo.dias_sem_contato,
        Some(0),
        "enviada conta como contato"
    );
    assert!(crm360_core::evento::tipo::CONTATO_REAL.contains(&"mensagem.enviada"));
    assert!(!crm360_core::evento::tipo::CONTATO_REAL.contains(&"mensagem.aberta"));
}
