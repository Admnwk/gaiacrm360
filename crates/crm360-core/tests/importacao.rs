// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Importacao de planilha e exportacao, cada teste num banco novo em memoria.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::importacao::{self, celula, ler, sugerir_mapa, LINHAS_MAX};
use crm360_core::pessoa::{self, Visao};
use crm360_core::{negocio, tempo};
use crm360_tipos::importacao::{AcaoLinha, CampoPlanilha, PedidoImportacao};
use crm360_tipos::negocio::NovoNegocio;
use crm360_tipos::pessoa::{Contato, PessoaEntrada, TipoContato, TipoPessoa};

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

async fn usuario(b: &Banco) -> Autor {
    Autor::usuario(b.criar_usuario_para_teste("ana", true).await.unwrap())
}

fn pedido(arquivo: &str, conteudo: &[u8]) -> PedidoImportacao {
    PedidoImportacao {
        arquivo: arquivo.into(),
        conteudo: BASE64.encode(conteudo),
        mapa: None,
        campos: None,
    }
}

async fn contar(b: &Banco, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(b.pool())
        .await
        .unwrap()
}

fn campo(r: Result<impl std::fmt::Debug, Erro>) -> (String, &'static str) {
    match r {
        Err(Erro::Campos(v)) => (v[0].campo.clone(), v[0].codigo),
        outro => panic!("esperava erro de campo, veio {outro:?}"),
    }
}

async fn ficha_com(
    b: &Banco,
    nome: &str,
    documento: &str,
    contatos: &[(TipoContato, &str)],
) -> i64 {
    let e = PessoaEntrada {
        nome: nome.into(),
        documento: documento.into(),
        contatos: contatos
            .iter()
            .map(|(t, v)| Contato {
                id: None,
                tipo: *t,
                valor: (*v).into(),
                rotulo: String::new(),
                principal: false,
            })
            .collect(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

const CPF: &str = "52998224725";
const CPF_2: &str = "12345678909";
const CNPJ: &str = "11222333000181";

// ------------------------------------------------------------------ ler

#[test]
fn utf8_com_bom_e_ponto_e_virgula() {
    let p = ler("\u{FEFF}Nome;E-mail\r\nAna;ana@exemplo.com.br\r\n".as_bytes()).unwrap();
    assert_eq!(p.codificacao, "utf-8");
    assert_eq!(p.separador, ';');
    assert_eq!(p.cabecalho, vec!["Nome", "E-mail"]);
    assert_eq!(
        p.linhas,
        vec![(2, vec!["Ana".to_string(), "ana@exemplo.com.br".to_string()])]
    );
}

#[test]
fn windows_1252_do_excel_vira_texto_certo() {
    let p = ler(b"Nome;Cidade\nJos\xe9;S\xe3o Paulo\nRen\xea \x80;Bras\xedlia\n").unwrap();
    assert_eq!(p.codificacao, "windows-1252");
    assert_eq!(p.linhas[0].1, vec!["José", "São Paulo"]);
    assert_eq!(p.linhas[1].1, vec!["Renê €", "Brasília"]);
}

#[test]
fn utf16_com_bom() {
    let mut b = vec![0xFF, 0xFE];
    for u in "Nome\tCidade\nZé\tCuritiba\n".encode_utf16() {
        b.extend_from_slice(&u.to_le_bytes());
    }
    let p = ler(&b).unwrap();
    assert_eq!(p.codificacao, "utf-16");
    assert_eq!(p.separador, '\t');
    assert_eq!(p.linhas[0].1, vec!["Zé", "Curitiba"]);
}

#[test]
fn xlsx_binario_vazio_e_so_cabecalho_sao_recusados() {
    assert_eq!(ler(b"PK\x03\x04resto"), Err("importacao.xlsx"));
    assert_eq!(ler(b"Nome\x00;x\n"), Err("importacao.nao_e_texto"));
    assert_eq!(ler(b""), Err("importacao.vazio"));
    assert_eq!(ler(b"\n\n  \n"), Err("importacao.vazio"));
    assert_eq!(ler(b"Nome;Telefone\n;\n"), Err("importacao.sem_linhas"));
}

#[test]
fn separador_pela_coerencia_e_pela_linha_sep_do_excel() {
    let p = ler(b"Nome,Cidade\n\"Souza, Ana\",Recife\nBia,Natal\n").unwrap();
    assert_eq!(p.separador, ',');
    assert_eq!(p.linhas[0].1, vec!["Souza, Ana", "Recife"]);
    // nomes com virgula numa planilha de ponto e virgula: o ponto e virgula ganha
    let p = ler(b"Nome;Cidade\nSouza, Ana;Recife\nLima, Bia;Natal\n").unwrap();
    assert_eq!(p.separador, ';');
    let p = ler(b"sep=,\nNome,Cidade\nAna,Recife\n").unwrap();
    assert_eq!(p.separador, ',');
    assert_eq!(p.cabecalho, vec!["Nome", "Cidade"]);
    assert_eq!(p.linhas[0].0, 3);
}

#[test]
fn aspas_protegem_separador_aspa_e_quebra_de_linha() {
    let p =
        ler(b"Nome;Obs\n\"Ana \"\"Tia\"\"\";\"linha 1\nlinha 2; com ponto e virgula\"\nBia;ok\n")
            .unwrap();
    assert_eq!(p.linhas.len(), 2);
    assert_eq!(
        p.linhas[0].1,
        vec!["Ana \"Tia\"", "linha 1\nlinha 2; com ponto e virgula"]
    );
    assert_eq!(p.linhas[1], (3, vec!["Bia".to_string(), "ok".to_string()]));
    // aspa no meio do campo (sem abrir o campo com aspa) e' so' uma aspa
    let p = ler(b"Nome;Obs\nCai;TV 5\" tela; e mais\n").unwrap();
    assert_eq!(p.linhas[0].1, vec!["Cai", "TV 5\" tela", " e mais"]);
}

#[test]
fn linha_vazia_e_pulada_e_os_limites_valem() {
    let p = ler(b"Nome\n\nAna\n ; \nBia\n").unwrap();
    let nums: Vec<i64> = p.linhas.iter().map(|(n, _)| *n).collect();
    assert_eq!(nums, vec![3, 5]);
    let muitas = format!("Nome\n{}", "x\n".repeat(LINHAS_MAX + 1));
    assert_eq!(ler(muitas.as_bytes()), Err("importacao.linhas_demais"));
    let colunas = (0..61)
        .map(|i| format!("c{i}"))
        .collect::<Vec<_>>()
        .join(";")
        + "\nx\n";
    assert_eq!(ler(colunas.as_bytes()), Err("importacao.colunas_demais"));
}

#[test]
fn cabecalho_vira_campo_por_sinonimo_e_contato_nao_e_nome() {
    let cab: Vec<String> = [
        "Nome",
        "Contato",
        "E-mail",
        "CPF/CNPJ",
        "Celular",
        "Endereço",
        "Número",
        "Etiquetas",
        "Nome completo",
        "Coluna X",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    use CampoPlanilha::*;
    assert_eq!(
        sugerir_mapa(&cab),
        vec![
            Some(Nome),
            None,
            Some(Email),
            Some(Documento),
            Some(Telefone),
            Some(Logradouro),
            Some(Numero),
            Some(Etiquetas),
            None,
            None
        ]
    );
    // com "Contato" antes de "Nome", o nome continua sendo a coluna Nome
    let cab: Vec<String> = vec!["Contato".into(), "Nome".into()];
    assert_eq!(sugerir_mapa(&cab), vec![None, Some(Nome)]);
}

// ------------------------------------------------------------------ simular e importar

const PLANILHA: &str = "Nome;Telefone;WhatsApp;E-mail;CPF/CNPJ;Nascimento;Cidade;UF;Etiquetas\n\
Ana Souza;(34) 99999-0000;34 99999-0000;ana@exemplo.com.br;;05/03/1990;Uberlândia;mg;cliente antigo, vip\n\
Padaria Boa;(34) 3333-4444;;;11222333000181;;;;\n\
Caio;;;caio@exemplo.com.br;529.982.247-26;;;;\n";

#[tokio::test]
async fn simular_nao_grava_e_importar_grava_a_mesma_conta() {
    let b = banco().await;
    let eu = usuario(&b).await;
    let p = pedido("clientes.csv", PLANILHA.as_bytes());
    let s = importacao::simular(&b, &p, &eu).await.unwrap();
    assert_eq!((s.total, s.criar, s.duplicadas, s.erros), (3, 2, 0, 1));
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa").await, 0);
    assert_eq!(contar(&b, "SELECT count(*) FROM evento").await, 0);
    let (lote, r) = importacao::importar(&b, &p, &eu, tempo::agora())
        .await
        .unwrap();
    assert_eq!((r.criar, r.duplicadas, r.erros), (2, 0, 1));
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa").await, 2);
    assert_eq!(
        contar(
            &b,
            &format!("SELECT count(*) FROM pessoa WHERE importacao_id = {lote}")
        )
        .await,
        2
    );
    let l = importacao::lote(&b, lote).await.unwrap();
    assert_eq!(
        (l.arquivo.as_str(), l.criadas, l.erros),
        ("clientes.csv", 2, 1)
    );
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'importacao.feita'"
        )
        .await,
        1
    );
    assert_eq!(
        contar(&b, "SELECT count(*) FROM evento WHERE tipo = 'pessoa.cadastrada' AND origem = 'importacao'").await,
        2
    );
}

#[tokio::test]
async fn a_linha_vira_a_ficha_certa() {
    let b = banco().await;
    let eu = usuario(&b).await;
    importacao::importar(
        &b,
        &pedido("clientes.csv", PLANILHA.as_bytes()),
        &eu,
        tempo::agora(),
    )
    .await
    .unwrap();
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM pessoa ORDER BY id")
        .fetch_all(b.pool())
        .await
        .unwrap();
    let ana = pessoa::ficha(&b, ids[0], Visao { ver_pii: true }, tempo::agora())
        .await
        .unwrap();
    assert_eq!(ana.pessoa.nascimento, "1990-03-05");
    assert_eq!(ana.pessoa.origem, "Planilha clientes.csv");
    assert_eq!(ana.pessoa.responsavel_id, eu.usuario_id);
    // o mesmo celular nas duas colunas vira um contato so', de WhatsApp
    let tipos: Vec<TipoContato> = ana.contatos.iter().map(|c| c.tipo).collect();
    assert_eq!(
        tipos
            .iter()
            .filter(|t| **t == TipoContato::Whatsapp)
            .count(),
        1
    );
    assert!(!tipos.contains(&TipoContato::Telefone));
    assert!(tipos.contains(&TipoContato::Email));
    assert_eq!(ana.tags, vec!["cliente antigo", "vip"]);
    assert_eq!(ana.enderecos[0].cidade, "Uberlândia");
    assert_eq!(ana.enderecos[0].uf, "MG");
    let padaria = pessoa::ficha(&b, ids[1], Visao { ver_pii: true }, tempo::agora())
        .await
        .unwrap();
    assert_eq!(padaria.pessoa.tipo, TipoPessoa::Juridica);
    assert_eq!(padaria.contatos[0].tipo, TipoContato::Telefone);
    assert!(padaria.enderecos.is_empty());
}

#[tokio::test]
async fn linha_com_erro_diz_o_campo_e_a_mensagem() {
    let b = banco().await;
    let s = importacao::simular(&b, &pedido("x.csv", PLANILHA.as_bytes()), &Autor::sistema())
        .await
        .unwrap();
    let caio = s.linhas.iter().find(|l| l.nome == "Caio").unwrap();
    assert_eq!(caio.acao, AcaoLinha::Erro);
    assert_eq!(caio.linha, 4);
    assert_eq!(caio.erros[0].campo, "documento");
    assert_eq!(caio.erros[0].codigo, "pessoa.cpf_invalido");
    assert!(caio.erros[0].mensagem.starts_with("CPF inválido"));
    let s = importacao::simular(
        &b,
        &pedido(
            "x.csv",
            b"Nome;E-mail;Telefone\nBia;bia@;\n;sem@nome.com.br;\nCai;;12345\n",
        ),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!(s.erros, 3);
    let campos: Vec<&str> = s
        .linhas
        .iter()
        .map(|l| l.erros[0].codigo.as_str())
        .collect();
    assert_eq!(
        campos,
        vec![
            "pessoa.email_invalido",
            "geral.obrigatorio",
            "pessoa.telefone_invalido"
        ]
    );
}

#[tokio::test]
async fn duplicada_no_banco_por_documento_telefone_sem_o_nono_digito_e_email() {
    let b = banco().await;
    let ana = ficha_com(&b, "Ana", "", &[(TipoContato::Whatsapp, "(34) 99999-0000")]).await;
    let bia = ficha_com(&b, "Bia", CPF, &[]).await;
    let cai = ficha_com(&b, "Cai", "", &[(TipoContato::Email, "cai@exemplo.com.br")]).await;
    let excluida = ficha_com(
        &b,
        "Duda",
        "",
        &[(TipoContato::Email, "duda@exemplo.com.br")],
    )
    .await;
    pessoa::excluir(&b, excluida, 1, &Autor::sistema())
        .await
        .unwrap();
    let csv = format!(
        "Nome;Telefone;CPF;E-mail\nAna S;34 9999-0000;;\nBia L;;{CPF};\nCai R;;;CAI@exemplo.com.br\nDuda;;;duda@exemplo.com.br\n"
    );
    let s = importacao::simular(&b, &pedido("x.csv", csv.as_bytes()), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!((s.criar, s.duplicadas), (1, 3));
    let dup: Vec<(Option<i64>, &str)> = s
        .linhas
        .iter()
        .filter(|l| l.acao == AcaoLinha::Duplicada)
        .map(|l| (l.ficha_id, l.motivo.as_str()))
        .collect();
    assert_eq!(
        dup,
        vec![
            (Some(ana), "duplicidade.telefone"),
            (Some(bia), "duplicidade.documento"),
            (Some(cai), "duplicidade.email")
        ]
    );
}

#[tokio::test]
async fn duplicada_dentro_do_arquivo_aponta_a_linha_de_cima() {
    let b = banco().await;
    let csv = format!(
        "Nome;Telefone;E-mail;CPF\nAna;34 99999-0000;;\nAna 2;(34) 9999-0000;;\nBia;;bia@exemplo.com.br;\nBia 2;;Bia@Exemplo.com.br;\nCai;;;{CPF}\nCai 2;;;{CPF}\nDuda;;;{CPF_2}\n"
    );
    let s = importacao::simular(&b, &pedido("x.csv", csv.as_bytes()), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!((s.criar, s.duplicadas), (4, 3));
    let rep: Vec<(i64, Option<i64>)> = s
        .linhas
        .iter()
        .filter(|l| l.acao == AcaoLinha::Duplicada)
        .map(|l| (l.linha, l.repete_a_linha))
        .collect();
    assert_eq!(rep, vec![(3, Some(2)), (5, Some(4)), (7, Some(6))]);
    assert!(s
        .linhas
        .iter()
        .filter(|l| l.acao == AcaoLinha::Duplicada)
        .all(|l| l.motivo == "importacao.repetida_no_arquivo"));
}

#[tokio::test]
async fn linha_com_erro_nao_segura_a_de_baixo_com_o_mesmo_contato() {
    let b = banco().await;
    let s = importacao::simular(
        &b,
        &pedido(
            "x.csv",
            b"Nome;E-mail;CPF\n;ana@exemplo.com.br;\nAna;ana@exemplo.com.br;\n",
        ),
        &Autor::sistema(),
    )
    .await
    .unwrap();
    assert_eq!((s.criar, s.duplicadas, s.erros), (1, 0, 1));
}

#[tokio::test]
async fn mapa_escolhido_pela_pessoa_e_conferido() {
    let b = banco().await;
    let csv = b"Cliente;Contato\nAna;34 99999-0000\n";
    let mut p = pedido("x.csv", csv);
    let s = importacao::simular(&b, &p, &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(s.mapa, vec![Some(CampoPlanilha::Nome), None]);
    // a coluna "Contato" e' telefone, dito pela pessoa
    p.mapa = Some(vec![
        Some(CampoPlanilha::Nome),
        Some(CampoPlanilha::Telefone),
    ]);
    importacao::importar(&b, &p, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa_contato").await, 1);
    // celular na coluna de telefone vira WhatsApp
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM pessoa_contato WHERE tipo = 'whatsapp'"
        )
        .await,
        1
    );
    p.mapa = Some(vec![Some(CampoPlanilha::Nome), Some(CampoPlanilha::Nome)]);
    assert_eq!(
        campo(importacao::simular(&b, &p, &Autor::sistema()).await),
        ("mapa".into(), "importacao.campo_repetido")
    );
    p.mapa = Some(vec![None, Some(CampoPlanilha::Telefone)]);
    assert_eq!(
        campo(importacao::simular(&b, &p, &Autor::sistema()).await),
        ("mapa".into(), "importacao.sem_nome")
    );
    p.mapa = Some(vec![Some(CampoPlanilha::Nome)]);
    assert_eq!(
        campo(importacao::simular(&b, &p, &Autor::sistema()).await),
        ("mapa".into(), "importacao.mapa_invalido")
    );
    let mut ruim = pedido("x.csv", b"");
    ruim.conteudo = "@@@".into();
    assert_eq!(
        campo(importacao::simular(&b, &ruim, &Autor::sistema()).await),
        ("conteudo".into(), "importacao.nao_e_texto")
    );
}

#[tokio::test]
async fn o_mesmo_arquivo_de_novo_e_avisado_e_tudo_sai_duplicado() {
    let b = banco().await;
    let p = pedido("clientes.csv", PLANILHA.as_bytes());
    let antes = importacao::simular(&b, &p, &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(antes.ja_importado_em, None);
    importacao::importar(&b, &p, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    let de_novo = importacao::simular(&b, &p, &Autor::sistema())
        .await
        .unwrap();
    assert!(de_novo.ja_importado_em.is_some());
    assert_eq!((de_novo.criar, de_novo.duplicadas), (0, 2));
}

/// A linha so' com o nome nao tem documento nem contato para achar a ficha: quem a reconhece e' o proprio arquivo.
#[tokio::test]
async fn linha_so_com_nome_nao_nasce_de_novo_do_mesmo_arquivo() {
    let b = banco().await;
    let p = pedido("nomes.csv", "Nome\nMaria\nMaria\nJosé\n".as_bytes());
    let eu = Autor::sistema();
    let (lote, s) = importacao::importar(&b, &p, &eu, tempo::agora())
        .await
        .unwrap();
    assert_eq!((s.criar, s.duplicadas), (3, 0), "no arquivo, sao tres");
    let (_, s) = importacao::importar(&b, &p, &eu, tempo::agora())
        .await
        .unwrap();
    assert_eq!((s.criar, s.duplicadas), (0, 3));
    assert_eq!(s.linhas[0].motivo, "importacao.ja_veio_do_arquivo");
    assert!(s.linhas[0].ficha_id.is_some());
    // outro arquivo com o mesmo nome e' outra pessoa
    let outro = pedido("outros.csv", "Nome\nMaria\n".as_bytes());
    let s = importacao::simular(&b, &outro, &eu).await.unwrap();
    assert_eq!((s.criar, s.duplicadas), (1, 0));
    // desfeita, o arquivo entra de novo
    let rev: i64 = importacao::lotes(&b)
        .await
        .unwrap()
        .iter()
        .find(|l| l.id == lote)
        .unwrap()
        .rev;
    importacao::desfazer(&b, lote, rev, &eu, tempo::agora())
        .await
        .unwrap();
    let s = importacao::simular(&b, &p, &eu).await.unwrap();
    assert_eq!((s.criar, s.duplicadas), (3, 0));
    // a ficha com movimento fica quando se desfaz, e continua respondendo pela linha dela
    let (lote, _) = importacao::importar(&b, &p, &eu, tempo::agora())
        .await
        .unwrap();
    let jose: i64 =
        sqlx::query_scalar("SELECT id FROM pessoa WHERE nome = 'José' AND excluido_em IS NULL")
            .fetch_one(b.pool())
            .await
            .unwrap();
    crm360_core::pessoa::nota(&b, jose, "ligou", &eu)
        .await
        .unwrap();
    let rev = importacao::lote(&b, lote).await.unwrap().rev;
    importacao::desfazer(&b, lote, rev, &eu, tempo::agora())
        .await
        .unwrap();
    let s = importacao::simular(&b, &p, &eu).await.unwrap();
    assert_eq!((s.criar, s.duplicadas), (2, 1));
}

/// O homonimo sem contato que nao entrou da primeira vez entra na segunda: a ficha do outro nao responde por ele.
#[tokio::test]
async fn homonimo_sem_contato_que_falhou_entra_quando_o_arquivo_volta() {
    let b = banco().await;
    let eu = Autor::sistema();
    let p = pedido(
        "homonimos.csv",
        "Nome;Telefone;Nascimento\nJoão Silva;;31/02/1990\nJoão Silva;(34) 99999-1111;\n"
            .as_bytes(),
    );
    let (_, s) = importacao::importar(&b, &p, &eu, tempo::agora())
        .await
        .unwrap();
    assert_eq!((s.criar, s.erros), (1, 1), "{:?}", s.linhas);
    // o que barrava a linha deixa de barrar: sem a coluna, ela entra
    let sem = PedidoImportacao {
        mapa: Some(vec![
            Some(CampoPlanilha::Nome),
            Some(CampoPlanilha::Telefone),
            None,
        ]),
        ..p
    };
    let s = importacao::simular(&b, &sem, &eu).await.unwrap();
    assert_eq!(
        (s.criar, s.duplicadas, s.erros),
        (1, 1, 0),
        "{:?}",
        s.linhas
    );
}

/// A linha com contato que nao vale e' erro nas duas vezes: nao toma a ficha do homonimo sem contato.
#[tokio::test]
async fn contato_invalido_continua_erro_quando_o_arquivo_volta() {
    let b = banco().await;
    let eu = Autor::sistema();
    let p = pedido("ana.csv", b"Nome;Email\nAna;ana.sem.arroba\nAna;\n");
    let (_, s) = importacao::importar(&b, &p, &eu, tempo::agora())
        .await
        .unwrap();
    assert_eq!((s.criar, s.erros), (1, 1), "{:?}", s.linhas);
    let s = importacao::simular(&b, &p, &eu).await.unwrap();
    assert_eq!(
        (s.criar, s.duplicadas, s.erros),
        (0, 1, 1),
        "{:?}",
        s.linhas
    );
}

/// Uma ficha responde por uma linha so', e a que a planilha achou pelo telefone nao responde por mais ninguem.
#[tokio::test]
async fn cada_ficha_do_arquivo_responde_por_uma_linha() {
    let eu = Autor::sistema();
    for (texto, editar) in [
        ("Nome;Telefone;Nascimento\nAna;;\nAna;;31/02/1990\n", false),
        (
            "Nome;Telefone;Nascimento\nAna;(34) 99999-1111;\nAna;;31/02/1990\n",
            true,
        ),
    ] {
        let b = banco().await;
        let p = pedido("ana.csv", texto.as_bytes());
        let (_, s) = importacao::importar(&b, &p, &eu, tempo::agora())
            .await
            .unwrap();
        assert_eq!((s.criar, s.erros), (1, 1), "{texto}");
        if editar {
            // alguem mexeu na ficha: ela poderia ter ganhado o telefone depois
            sqlx::query("UPDATE pessoa SET rev = 2")
                .execute(b.pool())
                .await
                .unwrap();
        }
        let sem = PedidoImportacao {
            mapa: Some(vec![
                Some(CampoPlanilha::Nome),
                Some(CampoPlanilha::Telefone),
                None,
            ]),
            ..p
        };
        let s = importacao::simular(&b, &sem, &eu).await.unwrap();
        assert_eq!((s.criar, s.duplicadas, s.erros), (1, 1, 0), "{texto}");
    }
}

#[tokio::test]
async fn erro_de_banco_no_meio_desfaz_a_importacao_inteira() {
    let b = banco().await;
    sqlx::query(
        "CREATE TRIGGER explode BEFORE INSERT ON pessoa WHEN NEW.nome = 'Padaria Boa'
         BEGIN SELECT RAISE(ABORT, 'falha simulada'); END",
    )
    .execute(b.pool())
    .await
    .unwrap();
    let r = importacao::importar(
        &b,
        &pedido("x.csv", PLANILHA.as_bytes()),
        &Autor::sistema(),
        tempo::agora(),
    )
    .await;
    assert!(matches!(r, Err(Erro::Interno(_))), "{r:?}");
    assert_eq!(contar(&b, "SELECT count(*) FROM pessoa").await, 0);
    assert_eq!(contar(&b, "SELECT count(*) FROM importacao").await, 0);
    assert_eq!(contar(&b, "SELECT count(*) FROM evento").await, 0);
}

// ------------------------------------------------------------------ desfazer

#[tokio::test]
async fn desfazer_exclui_so_as_fichas_sem_movimento_e_uma_vez_so() {
    let b = banco().await;
    let csv = b"Nome;E-mail\nAna;ana@exemplo.com.br\nBia;bia@exemplo.com.br\nCai;cai@exemplo.com.br\nDuda;duda@exemplo.com.br\n";
    let p = pedido("lote.csv", csv);
    let (lote, _) = importacao::importar(&b, &p, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM pessoa ORDER BY id")
        .fetch_all(b.pool())
        .await
        .unwrap();
    // Bia ganhou nota, Cai ganhou negocio, Duda foi editada; Ana ficou parada
    pessoa::nota(&b, ids[1], "ligou", &Autor::sistema())
        .await
        .unwrap();
    negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: ids[2],
            titulo: "Kit".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let mut duda = PessoaEntrada {
        nome: "Duda Melo".into(),
        rev: 1,
        ignorar_parecidas: true,
        ..Default::default()
    };
    duda.contatos.push(Contato {
        id: None,
        tipo: TipoContato::Email,
        valor: "duda@exemplo.com.br".into(),
        rotulo: String::new(),
        principal: true,
    });
    pessoa::salvar(&b, Some(ids[3]), duda, &Autor::sistema())
        .await
        .unwrap();

    let rev = importacao::lote(&b, lote).await.unwrap().rev;
    let r = importacao::desfazer(&b, lote, rev + 1, &Autor::sistema(), tempo::agora()).await;
    assert!(matches!(r, Err(Erro::Conflito("geral.conflito"))), "{r:?}");
    let d = importacao::desfazer(&b, lote, rev, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    assert_eq!(d.excluidas, 1);
    let mantidas: Vec<&str> = d.mantidas.iter().map(|m| m.nome.as_str()).collect();
    assert_eq!(mantidas, vec!["Bia", "Cai", "Duda Melo"]);
    assert_eq!(
        contar(
            &b,
            &format!(
                "SELECT count(*) FROM pessoa WHERE id = {} AND excluido_em IS NOT NULL",
                ids[0]
            )
        )
        .await,
        1
    );
    assert_eq!(
        contar(&b, "SELECT count(*) FROM evento WHERE tipo = 'pessoa.excluida' AND json_extract(dados, '$.importacao_id') IS NOT NULL").await,
        1
    );
    let l = importacao::lote(&b, lote).await.unwrap();
    assert!(l.desfeita_em.is_some());
    let r = importacao::desfazer(&b, lote, l.rev, &Autor::sistema(), tempo::agora()).await;
    assert!(
        matches!(r, Err(Erro::Conflito("importacao.ja_desfeita"))),
        "{r:?}"
    );
    // desfeito, o mesmo arquivo nao e' mais "ja' importado"
    assert_eq!(
        importacao::simular(&b, &p, &Autor::sistema())
            .await
            .unwrap()
            .ja_importado_em,
        None
    );
}

// ------------------------------------------------------------------ exportar

#[test]
fn celula_que_o_excel_leria_como_formula_ganha_apostrofo() {
    assert_eq!(celula("=1+1"), "'=1+1");
    assert_eq!(celula("@SOMA(A1)"), "'@SOMA(A1)");
    assert_eq!(
        celula("  =HYPERLINK(\"x\")"),
        "\"'  =HYPERLINK(\"\"x\"\")\""
    );
    assert_eq!(celula("-2+3+cmd|' /C calc'!A0"), "'-2+3+cmd|' /C calc'!A0");
    assert_eq!(celula("\tx"), "'\tx");
    assert_eq!(celula("\u{FF1D}1+1"), "'\u{FF1D}1+1");
    // telefone so' de digitos e sinais nao e' formula
    assert_eq!(celula("+55 34 99999-0000"), "+55 34 99999-0000");
    assert_eq!(celula("-10"), "-10");
    assert_eq!(celula("Rua A; 10"), "\"Rua A; 10\"");
    assert_eq!(celula("diz \"oi\""), "\"diz \"\"oi\"\"\"");
    assert_eq!(celula("linha 1\nlinha 2"), "linha 1 linha 2");
    assert_eq!(celula("Ana"), "Ana");
}

#[tokio::test]
async fn exportar_gera_o_csv_do_excel_registra_e_volta_pela_importacao() {
    let b = banco().await;
    importacao::importar(
        &b,
        &pedido("clientes.csv", PLANILHA.as_bytes()),
        &Autor::sistema(),
        tempo::agora(),
    )
    .await
    .unwrap();
    let csv = importacao::exportar(&b, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    assert!(csv.starts_with("\u{FEFF}Nome;Tipo;CPF/CNPJ;Telefone;WhatsApp;E-mail;"));
    // o mesmo numero nas duas colunas ficou um contato so': o da coluna WhatsApp
    assert!(csv.contains("Ana Souza;Física;;;34 99999-0000;ana@exemplo.com.br;"));
    assert!(csv.contains("cliente antigo, vip"));
    assert!(csv.contains(&format!("Padaria Boa;Jurídica;{CNPJ};(34) 3333-4444;")));
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'pessoas.exportadas'"
        )
        .await,
        1
    );
    // a planilha exportada volta pela importacao: as colunas casam e tudo e' a mesma gente
    let s = importacao::simular(&b, &pedido("export.csv", csv.as_bytes()), &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(s.mapa[0], Some(CampoPlanilha::Nome));
    assert_eq!(s.mapa[4], Some(CampoPlanilha::Whatsapp));
    assert_eq!((s.criar, s.duplicadas, s.erros), (0, 2, 0));
}

/// A aspa que ninguem fechou engoliria as linhas de baixo como se fossem parte da celula.
#[test]
fn aspas_que_nao_fecham_sao_recusadas_em_vez_de_engolir_linhas() {
    for ruim in [
        "Nome;Telefone\nAna;1\n\"Bar do Ze;2\nCaio;3\n",
        // duas que abrem: a segunda fecharia a primeira, e as linhas do meio sumiriam
        "Nome;Telefone\n\"Ze;1\nAna;2\nCaio;3\n\"Bar;4\nEva;5\n",
    ] {
        assert_eq!(
            importacao::ler(ruim.as_bytes()).map(|p| p.linhas.len()),
            Err("importacao.aspas_abertas"),
            "{ruim}"
        );
    }
    let bom = "Nome;Telefone\n\"Bar \"\"do\"\" Ze\" ;2\nCaio;3";
    assert_eq!(importacao::ler(bom.as_bytes()).unwrap().linhas.len(), 2);
}

/// A aspa solta que fecha certinho linhas abaixo (15 polegadas) nao se distingue de uma celula de duas linhas: a previa
/// avisa, e quem importa confere.
#[tokio::test]
async fn celula_que_junta_linhas_do_arquivo_e_avisada_na_previa() {
    let b = banco().await;
    for (texto, juntadas) in [
        (
            "Nome;Origem;Observacao\n\"Ana;1;a\nBia;2;b\nTV 15\";3;c\n",
            1,
        ),
        ("Nome;Origem;Observacao\nAna;1;\"uma\nduas\"\n", 0),
    ] {
        let s = importacao::simular(&b, &pedido("x.csv", texto.as_bytes()), &Autor::sistema())
            .await
            .unwrap();
        assert_eq!(s.juntadas, juntadas, "{texto}");
    }
}

#[test]
fn a_linha_sep_vale_com_qualquer_quebra_de_linha() {
    for q in ["\n", "\r\n", "\r"] {
        let texto = ["sep=|", "Nome|Telefone", "Ana|1", "Caio|2"].join(q);
        let p = importacao::ler(texto.as_bytes()).unwrap_or_else(|e| panic!("{q:?}: {e}"));
        assert_eq!(p.separador, '|', "{q:?}");
        assert_eq!(p.cabecalho, ["Nome", "Telefone"], "{q:?}");
        // o numero da linha e' o do arquivo aberto na planilha
        assert_eq!(
            p.linhas.iter().map(|l| l.0).collect::<Vec<_>>(),
            [3, 4],
            "{q:?}"
        );
    }
}
