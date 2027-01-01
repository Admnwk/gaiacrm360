// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A busca global: acento e caixa nao importam, todas as palavras em qualquer ordem, igual > comeca > palavra >
//! contem, documento e contato so' pelo valor inteiro, grupo sem permissao nem roda, grupo que falha nao derruba os
//! outros, excluido e anonimizado nao aparecem. Mais a catraca: todo gravador de titulo grava `titulo_busca`.

use std::path::{Path, PathBuf};

use crm360_core::banco::Banco;
use crm360_core::busca::{self, Fontes};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::pessoa::Visao;
use crm360_core::tarefa::Alcance;
use crm360_core::{negocio, pessoa, tarefa, tempo, titular};
use crm360_tipos::busca::ResultadoBusca;
use crm360_tipos::negocio::{AlteraNegocio, NovoNegocio};
use crm360_tipos::pessoa::{BuscaPessoas, Contato, PessoaEntrada, TipoContato};
use crm360_tipos::tarefa::{AlteraTarefa, Concluir, EstadoTarefa, NovaTarefa};
use crm360_tipos::titular::{CanalPedido, NovoPedido, PedidoAnonimizacao, TipoPedido};

#[test]
fn acento_decomposto_e_caixa_dao_a_mesma_forma_comparavel() {
    use crm360_core::texto::comparavel;
    // "e" + acento agudo combinante (U+0301), como sai de um texto em NFD (copiado do macOS, por exemplo)
    assert_eq!(comparavel("Jose\u{301}"), comparavel("José"));
    assert_eq!(comparavel("JOSE\u{301}  ANTO\u{302}NIO"), "jose antonio");
    assert_eq!(
        comparavel("Conceic\u{327}a\u{303}o"),
        comparavel("CONCEIÇÃO")
    );
}

const TUDO: Fontes = Fontes {
    pessoas: true,
    negocios: true,
    tarefas: true,
};

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn eu() -> Autor {
    Autor::sistema()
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

fn contato(tipo: TipoContato, valor: &str) -> Contato {
    Contato {
        id: None,
        tipo,
        valor: valor.into(),
        rotulo: String::new(),
        principal: false,
    }
}

async fn pessoa_de(b: &Banco, nome: &str) -> i64 {
    pessoa_com(b, nome, |_| {}).await
}

async fn negocio_de(b: &Banco, pessoa_id: i64, titulo: &str) -> i64 {
    let n = NovoNegocio {
        pessoa_id,
        titulo: titulo.into(),
        ..Default::default()
    };
    negocio::criar(b, &n, &eu()).await.unwrap().id
}

/// Amanha no fuso da organizacao: data fixa vira passado e a tarefa e' recusada (`tarefa.dia_passado`).
fn amanha(b: &Banco) -> String {
    (tempo::data_local(tempo::agora(), b.fuso()) + time::Duration::days(1)).to_string()
}

async fn tarefa_de(b: &Banco, u: i64, pessoa_id: Option<i64>, titulo: &str) -> i64 {
    let n = NovaTarefa {
        titulo: titulo.into(),
        dia: amanha(b),
        pessoa_id,
        ..Default::default()
    };
    tarefa::criar(b, &n, &Alcance::usuario(u, false))
        .await
        .unwrap()
        .id
}

async fn buscar(b: &Banco, q: &str) -> ResultadoBusca {
    busca::buscar(b, q, TUDO).await.unwrap()
}

fn pessoas(r: &ResultadoBusca) -> Vec<String> {
    let g = r.pessoas.as_ref().expect("grupo de pessoas");
    assert_eq!(g.erro, None);
    g.itens.iter().map(|p| p.nome.clone()).collect()
}

fn negocios(r: &ResultadoBusca) -> Vec<String> {
    let g = r.negocios.as_ref().expect("grupo de negocios");
    assert_eq!(g.erro, None);
    g.itens.iter().map(|n| n.titulo.clone()).collect()
}

fn tarefas(r: &ResultadoBusca) -> Vec<String> {
    let g = r.tarefas.as_ref().expect("grupo de tarefas");
    assert_eq!(g.erro, None);
    g.itens.iter().map(|t| t.titulo.clone()).collect()
}

async fn sql(b: &Banco, comando: &str) {
    sqlx::query(sqlx::AssertSqlSafe(comando.to_string()))
        .execute(b.pool())
        .await
        .unwrap();
}

#[tokio::test]
async fn termo_curto_e_recusado() {
    let b = banco().await;
    for curto in ["", "  ", " a "] {
        match busca::buscar(&b, curto, TUDO).await {
            Err(Erro::Campos(p)) => {
                assert_eq!(p.len(), 1);
                assert_eq!(
                    (p[0].campo.as_str(), p[0].codigo),
                    ("q", "busca.termo_curto")
                );
            }
            outro => panic!("{curto:?}: esperava campos, veio {outro:?}"),
        }
    }
    // 90 caracteres: o termo e' cortado em 80, e o nome de 80 "x" acha (sem o corte, nao acharia)
    pessoa_de(&b, &"x".repeat(80)).await;
    assert_eq!(
        pessoas(&buscar(&b, &format!("  {}  ", "x".repeat(90))).await).len(),
        1
    );
}

#[tokio::test]
async fn acento_caixa_e_palavras_fora_de_ordem() {
    let b = banco().await;
    pessoa_de(&b, "João da Silva").await;
    pessoa_de(&b, "Joana Prado").await;
    assert_eq!(pessoas(&buscar(&b, "JOAO").await), ["João da Silva"]);
    assert_eq!(pessoas(&buscar(&b, "silva joão").await), ["João da Silva"]);
    // todas as palavras precisam estar: "joao prado" nao e' ninguem
    assert!(pessoas(&buscar(&b, "joao prado").await).is_empty());
}

/// A lista, os seletores, a contagem, a exportacao e o lote usam o mesmo filtro: tem de achar o que o topo acha.
#[tokio::test]
async fn a_lista_acha_as_palavras_soltas_como_a_busca_do_topo() {
    let b = banco().await;
    let agora = tempo::agora();
    let visao = Visao { ver_pii: true };
    let silva = pessoa_de(&b, "Maria da Silva").await;
    pessoa_de(&b, "Maria Souza").await;
    pessoa_de(&b, "Joao Silva").await;
    for (q, acha) in [
        ("maria silva", vec![silva]),
        ("SILVA  maria", vec![silva]),
        ("maria da silva", vec![silva]),
        ("maria prado", vec![]),
        ("maria %", vec![]),
    ] {
        let f = BuscaPessoas {
            texto: q.into(),
            ..Default::default()
        };
        let lista = pessoa::listar(&b, &f, visao, agora).await.unwrap();
        let ids: Vec<i64> = lista.itens.iter().map(|p| p.id).collect();
        assert_eq!(ids, acha, "lista: {q}");
        let n = pessoa::contar(&b, &f, visao, agora).await.unwrap();
        assert_eq!(n, acha.len() as i64, "contagem: {q}");
        let topo = buscar(&b, q).await;
        assert_eq!(pessoas(&topo).len(), acha.len(), "topo: {q}");
    }
    // texto comprido: o SQL nao cresce sem fim, e o que passa do teto ainda aperta a busca
    for q in [
        "maria ".repeat(5_000),
        format!("{}zulmira", "maria ".repeat(25)),
    ] {
        let f = BuscaPessoas {
            texto: q,
            ..Default::default()
        };
        assert_eq!(pessoa::contar(&b, &f, visao, agora).await.unwrap(), 0);
    }
}

#[tokio::test]
async fn igual_comeca_palavra_contem_nessa_ordem() {
    let b = banco().await;
    // criadas fora da ordem esperada, para a ordem nao vir do id
    for nome in ["Joana", "Maria Ana", "Anabela", "Ana"] {
        pessoa_de(&b, nome).await;
    }
    assert_eq!(
        pessoas(&buscar(&b, "ana").await),
        ["Ana", "Anabela", "Maria Ana", "Joana"]
    );
    // empate: o nome mais curto primeiro, depois o mais antigo
    let b = banco().await;
    for nome in ["Ana Beatriz", "Ana Lu", "Ana Bia"] {
        pessoa_de(&b, nome).await;
    }
    assert_eq!(
        pessoas(&buscar(&b, "ana").await),
        ["Ana Lu", "Ana Bia", "Ana Beatriz"]
    );
}

#[tokio::test]
async fn coringa_digitado_e_literal() {
    let b = banco().await;
    pessoa_de(&b, "Loja 50% Off").await;
    pessoa_de(&b, "Loja 500 Off").await;
    pessoa_de(&b, "a_b Comercio").await;
    pessoa_de(&b, "axb Comercio").await;
    pessoa_de(&b, "Barra \\ Invertida").await;
    pessoa_de(&b, "Barra X Invertida").await;
    assert_eq!(pessoas(&buscar(&b, "50%").await), ["Loja 50% Off"]);
    assert_eq!(pessoas(&buscar(&b, "a_b").await), ["a_b Comercio"]);
    assert_eq!(
        pessoas(&buscar(&b, "barra \\").await),
        ["Barra \\ Invertida"]
    );
}

#[tokio::test]
async fn documento_e_contato_so_pelo_valor_inteiro() {
    let b = banco().await;
    pessoa_com(&b, "Helena Prado", |e| {
        e.documento = "529.982.247-25".into();
        e.contatos = vec![
            contato(TipoContato::Telefone, "(34) 99999-0101"),
            contato(TipoContato::Email, "helena@exemplo.com.br"),
        ];
    })
    .await;
    for inteiro in [
        "52998224725",
        "529.982.247-25",
        "(34) 99999-0101",
        "34999990101",
        "HELENA@exemplo.com.br",
    ] {
        assert_eq!(
            pessoas(&buscar(&b, inteiro).await),
            ["Helena Prado"],
            "{inteiro}"
        );
    }
    for trecho in [
        "529982",
        "99999-0101",
        "99999",
        "helena@exemplo",
        "exemplo.com.br",
    ] {
        assert!(pessoas(&buscar(&b, trecho).await).is_empty(), "{trecho}");
    }
    // o documento inteiro e' o achado exato: vem antes de um nome que tem os mesmos digitos
    pessoa_de(&b, "Loja 52998224725").await;
    assert_eq!(
        pessoas(&buscar(&b, "52998224725").await),
        ["Helena Prado", "Loja 52998224725"]
    );
}

#[tokio::test]
async fn cinco_por_grupo_e_mais() {
    let b = banco().await;
    for i in 1..=5 {
        pessoa_de(&b, &format!("Cliente {i}")).await;
    }
    let r = buscar(&b, "cliente").await;
    assert_eq!(pessoas(&r).len(), 5);
    assert!(!r.pessoas.unwrap().mais);
    pessoa_de(&b, "Cliente 6").await;
    let r = buscar(&b, "cliente").await;
    assert_eq!(pessoas(&r).len(), 5);
    assert!(r.pessoas.unwrap().mais);
}

#[tokio::test]
async fn sem_permissao_o_grupo_nao_vem() {
    let b = banco().await;
    let p = pessoa_de(&b, "Ana Ribeiro").await;
    negocio_de(&b, p, "Plano da Ana").await;
    let u = b.criar_usuario_para_teste("vera", true).await.unwrap();
    tarefa_de(&b, u, Some(p), "Ligar para a Ana").await;
    for (f, pessoas_, negocios_, tarefas_) in [
        (
            Fontes {
                pessoas: false,
                ..TUDO
            },
            false,
            true,
            true,
        ),
        (
            Fontes {
                negocios: false,
                ..TUDO
            },
            true,
            false,
            true,
        ),
        (
            Fontes {
                tarefas: false,
                ..TUDO
            },
            true,
            true,
            false,
        ),
    ] {
        let r = busca::buscar(&b, "ana", f).await.unwrap();
        assert_eq!(r.pessoas.is_some(), pessoas_);
        assert_eq!(r.negocios.is_some(), negocios_);
        assert_eq!(r.tarefas.is_some(), tarefas_);
    }
}

#[tokio::test]
async fn grupo_que_falha_nao_derruba_os_outros() {
    let b = banco().await;
    pessoa_de(&b, "Ana Ribeiro").await;
    sql(&b, "ALTER TABLE tarefa RENAME TO tarefa_fora").await;
    let r = buscar(&b, "ana").await;
    assert_eq!(pessoas(&r), ["Ana Ribeiro"]);
    let t = r.tarefas.expect("grupo de tarefas");
    assert!(t.itens.is_empty());
    assert_eq!(t.erro.as_deref(), Some("geral.interno"));
}

#[tokio::test]
async fn negocio_pelo_titulo_e_pelo_nome_da_pessoa() {
    let b = banco().await;
    let ana = pessoa_de(&b, "Ana Ribeiro").await;
    let bruno = pessoa_de(&b, "Bruno Costa").await;
    negocio_de(&b, bruno, "Mercado Banana").await;
    negocio_de(&b, ana, "Consultoria").await;
    negocio_de(&b, bruno, "Reforma da fachada").await;
    let r = buscar(&b, "ana").await;
    // titulo antes de nome da pessoa
    assert_eq!(negocios(&r), ["Mercado Banana", "Consultoria"]);
    let n = &r.negocios.as_ref().unwrap().itens[1];
    assert_eq!((n.pessoa_id, n.pessoa.as_str()), (ana, "Ana Ribeiro"));
    assert_eq!(
        negocios(&buscar(&b, "FACHADA").await),
        ["Reforma da fachada"]
    );
}

#[tokio::test]
async fn titulo_alterado_acha_pelo_novo_e_nao_pelo_antigo() {
    let b = banco().await;
    let p = pessoa_de(&b, "Ana Ribeiro").await;
    let n = negocio_de(&b, p, "Plano mensal").await;
    let a = AlteraNegocio {
        titulo: "Implantação completa".into(),
        rev: 1,
        ..Default::default()
    };
    negocio::alterar(&b, n, &a, &eu()).await.unwrap();
    assert!(negocios(&buscar(&b, "mensal").await).is_empty());
    assert_eq!(
        negocios(&buscar(&b, "implantacao").await),
        ["Implantação completa"]
    );

    let u = b.criar_usuario_para_teste("vera", true).await.unwrap();
    let t = tarefa_de(&b, u, Some(p), "Ligar amanhã").await;
    let alt = AlteraTarefa {
        rev: 1,
        titulo: "Visita técnica".into(),
        dia: amanha(&b),
        responsavel_id: u,
        ..Default::default()
    };
    tarefa::alterar(&b, t, &alt, &Alcance::usuario(u, false), tempo::agora())
        .await
        .unwrap();
    assert!(tarefas(&buscar(&b, "amanha").await).is_empty());
    assert_eq!(tarefas(&buscar(&b, "tecnica").await), ["Visita técnica"]);
}

#[tokio::test]
async fn tarefas_abertas_antes_das_feitas() {
    let b = banco().await;
    let u = b.criar_usuario_para_teste("vera", true).await.unwrap();
    let feita = tarefa_de(&b, u, None, "Ligar para o fornecedor").await;
    tarefa_de(&b, u, None, "Ligar para o fornecedor de novo").await;
    tarefa::concluir(
        &b,
        feita,
        &Concluir {
            rev: 1,
            resultado: String::new(),
        },
        &Alcance::usuario(u, false),
    )
    .await
    .unwrap();
    let r = buscar(&b, "ligar").await;
    let g = r.tarefas.unwrap();
    let estados: Vec<EstadoTarefa> = g.itens.iter().map(|t| t.estado).collect();
    assert_eq!(estados, [EstadoTarefa::Aberta, EstadoTarefa::Feita]);
}

#[tokio::test]
async fn excluido_nao_aparece() {
    let b = banco().await;
    let p = pessoa_de(&b, "Ana Ribeiro").await;
    let n = negocio_de(&b, p, "Plano da Ana").await;
    let u = b.criar_usuario_para_teste("vera", true).await.unwrap();
    let t = tarefa_de(&b, u, Some(p), "Ligar para a Ana").await;
    tarefa::excluir(&b, t, 1, &Alcance::usuario(u, false))
        .await
        .unwrap();
    negocio::excluir(&b, n, 1, &eu()).await.unwrap();
    let r = buscar(&b, "ana").await;
    assert!(negocios(&r).is_empty());
    assert!(tarefas(&r).is_empty());
    let rev: i64 = sqlx::query_scalar("SELECT rev FROM pessoa WHERE id = ?")
        .bind(p)
        .fetch_one(b.pool())
        .await
        .unwrap();
    pessoa::excluir(&b, p, rev, &eu()).await.unwrap();
    assert!(pessoas(&buscar(&b, "ana").await).is_empty());
}

#[tokio::test]
async fn anonimizado_nao_aparece_nem_pelo_titulo_antigo() {
    let b = banco().await;
    let p = pessoa_com(&b, "Helena Prado", |e| {
        e.documento = "529.982.247-25".into()
    })
    .await;
    negocio_de(&b, p, "Kit da Helena").await;
    // o fechado e a feita nao sao excluidos pela anonimizacao: ficam, so' com o titulo apagado
    let ganho = negocio_de(&b, p, "Consultoria da Helena").await;
    negocio::ganhar(&b, ganho, 1, &eu()).await.unwrap();
    let u = b.criar_usuario_para_teste("vera", true).await.unwrap();
    tarefa_de(&b, u, Some(p), "Ligar para a Helena").await;
    let feita = tarefa_de(&b, u, Some(p), "Visitar a Helena").await;
    tarefa::concluir(
        &b,
        feita,
        &Concluir {
            rev: 1,
            resultado: String::new(),
        },
        &Alcance::usuario(u, false),
    )
    .await
    .unwrap();
    let pedido = titular::abrir_pedido(
        &b,
        p,
        &NovoPedido {
            tipo: TipoPedido::Eliminacao,
            canal: CanalPedido::Email,
            recebido_em: String::new(),
        },
        &eu(),
        tempo::agora(),
    )
    .await
    .unwrap()
    .id;
    let hash = titular::previa(&b, p).await.unwrap().hash;
    titular::anonimizar(
        &b,
        p,
        &PedidoAnonimizacao {
            pedido_id: pedido,
            hash,
            ..Default::default()
        },
        &eu(),
        tempo::agora(),
    )
    .await
    .unwrap();
    for q in [
        "helena",
        "52998224725",
        "kit",
        "consultoria",
        "ligar",
        "visitar",
        "anonimizado",
    ] {
        let r = buscar(&b, q).await;
        assert!(pessoas(&r).is_empty(), "{q}");
        assert!(negocios(&r).is_empty(), "{q}");
        assert!(tarefas(&r).is_empty(), "{q}");
    }
}

#[tokio::test]
async fn ao_abrir_preenche_o_titulo_de_busca_que_falta() {
    let b = banco().await;
    let p = pessoa_de(&b, "Ana Ribeiro").await;
    negocio_de(&b, p, "Implantação").await;
    let u = b.criar_usuario_para_teste("vera", true).await.unwrap();
    tarefa_de(&b, u, None, "Visita técnica").await;
    // como um banco que veio da versao sem a coluna
    sql(&b, "UPDATE negocio SET titulo_busca = NULL").await;
    sql(&b, "UPDATE tarefa SET titulo_busca = NULL").await;
    assert!(negocios(&buscar(&b, "implantacao").await).is_empty());
    let n = busca::preencher(&b).await.unwrap();
    assert_eq!(n, 2);
    assert_eq!(negocios(&buscar(&b, "implantacao").await), ["Implantação"]);
    assert_eq!(tarefas(&buscar(&b, "tecnica").await), ["Visita técnica"]);
    // o que ja' tem nao e' refeito
    assert_eq!(busca::preencher(&b).await.unwrap(), 0);
}

fn fontes(pasta: &Path, saida: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(pasta).expect("pasta do fonte") {
        let p = e.expect("entrada").path();
        if p.is_dir() {
            fontes(&p, saida);
        } else if p.extension().is_some_and(|x| x == "rs") {
            saida.push(p);
        }
    }
}

/// Todo SQL que grava `titulo` de negocio ou tarefa grava tambem `titulo_busca`: o gravador novo que esquecer deixa a
/// busca achando o titulo velho (ou o nao achando).
#[test]
fn todo_gravador_de_titulo_grava_o_titulo_de_busca() {
    let mut arquivos = Vec::new();
    fontes(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut arquivos,
    );
    let mut gravadores = 0;
    let mut faltam = Vec::new();
    for arq in arquivos {
        let texto = std::fs::read_to_string(&arq).unwrap();
        for tabela in ["negocio", "tarefa"] {
            for inicio in [
                format!("INSERT INTO {tabela} ("),
                format!("UPDATE {tabela} SET"),
            ] {
                for (i, _) in texto.match_indices(&inicio) {
                    // o comando ate' o fim do literal (aspas) ou o WHERE
                    let resto = &texto[i..];
                    let fim = resto[1..].find(['"', '#']).map_or(resto.len(), |f| f + 1);
                    let comando = &resto[..fim];
                    let comando = comando.split(" WHERE ").next().unwrap_or(comando);
                    if !comando.contains("titulo") {
                        continue;
                    }
                    gravadores += 1;
                    if !comando.contains("titulo_busca") {
                        faltam.push(format!(
                            "{}: {}",
                            arq.display(),
                            comando.lines().next().unwrap_or("")
                        ));
                    }
                }
            }
        }
    }
    assert!(
        gravadores >= 7,
        "a catraca nao achou os gravadores: {gravadores}"
    );
    assert!(
        faltam.is_empty(),
        "gravam titulo sem titulo_busca: {faltam:#?}"
    );
}
