// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mescla de fichas com desfazer e nome parecido, cada teste num banco novo em memoria.

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::pessoa::{self, Visao};
use crm360_core::texto::{jaro_winkler, semelhanca_de_nomes};
use crm360_core::{mescla, negocio, tempo};
use crm360_tipos::mescla::{CampoMescla, Escolha, Lado, PedidoMescla};
use crm360_tipos::negocio::NovoNegocio;
use crm360_tipos::pessoa::{
    Contato, Endereco, Estagio, PessoaEntrada, TipoContato, TipoPessoa, VinculoEntrada,
};

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn contato(t: TipoContato, v: &str) -> Contato {
    Contato {
        id: None,
        tipo: t,
        valor: v.into(),
        rotulo: String::new(),
        principal: false,
    }
}

fn entrada(nome: &str) -> PessoaEntrada {
    PessoaEntrada {
        nome: nome.into(),
        ignorar_parecidas: true,
        ..Default::default()
    }
}

async fn salvar(b: &Banco, e: PessoaEntrada) -> i64 {
    pessoa::salvar(b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id
}

fn pedido(f: i64, s: i64) -> PedidoMescla {
    PedidoMescla {
        ficou_id: f,
        saiu_id: s,
        ..Default::default()
    }
}

/// Planeja e mescla com o hash do plano (as escolhas dadas).
async fn mesclar(b: &Banco, f: i64, s: i64, escolhas: Vec<Escolha>) -> i64 {
    let mut p = pedido(f, s);
    p.escolhas = escolhas;
    p.hash = mescla::planejar(b, &p).await.unwrap().hash;
    mescla::mesclar(b, &p, &Autor::sistema(), tempo::agora())
        .await
        .unwrap()
}

async fn contar(b: &Banco, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(b.pool())
        .await
        .unwrap()
}

async fn ficha(b: &Banco, id: i64) -> crm360_tipos::pessoa::Ficha {
    pessoa::ficha(b, id, Visao { ver_pii: true }, tempo::agora())
        .await
        .unwrap()
}

fn conflito(r: Result<impl std::fmt::Debug, Erro>) -> &'static str {
    match r {
        Err(Erro::Conflito(c)) => c,
        outro => panic!("esperava conflito, veio {outro:?}"),
    }
}

const CPF: &str = "52998224725";
const CPF_2: &str = "12345678909";

// ------------------------------------------------------------------ nome parecido

#[test]
fn jaro_winkler_bate_com_os_valores_de_referencia() {
    assert!((jaro_winkler("martha", "marhta") - 0.9611).abs() < 0.001);
    assert!((jaro_winkler("dwayne", "duane") - 0.84).abs() < 0.001);
    assert_eq!(jaro_winkler("ana", "ana"), 1.0);
    assert_eq!(jaro_winkler("abc", "xyz"), 0.0);
}

#[test]
fn nome_que_soa_igual_e_parecido_e_nome_de_uma_palavra_nao_se_compara() {
    for (a, b) in [
        ("Ana Souza", "Ana Sousa"),
        ("Felipe Lima", "Phelipe Lima"),
        ("Thiago Reis", "Tiago Reis"),
        ("José da Silva", "Jose Silva"),
        ("Cecília Kuhn", "Secília Kuhn"),
    ] {
        assert!(
            semelhanca_de_nomes(a, b) >= pessoa::NOME_PARECIDO,
            "{a} x {b}"
        );
        // o som e' o mesmo: a forma fonetica e' igual, nao so' parecida
        assert_eq!(
            crm360_core::texto::fonetica(a),
            crm360_core::texto::fonetica(b),
            "{a} x {b}"
        );
    }
    for (a, b) in [("Ana Souza", "Bia Lima"), ("Ana Souza", "Ana Santos Rocha")] {
        assert!(
            semelhanca_de_nomes(a, b) < pessoa::NOME_PARECIDO,
            "{a} x {b}"
        );
    }
    assert_eq!(semelhanca_de_nomes("Ana", "Ana"), 0.0);
}

#[tokio::test]
async fn nome_parecido_e_so_aviso_e_nao_barra_o_cadastro() {
    let b = banco().await;
    let ana = salvar(&b, entrada("Ana Souza")).await;
    let excluida = salvar(&b, entrada("Ana Sousa")).await;
    pessoa::excluir(&b, excluida, 1, &Autor::sistema())
        .await
        .unwrap();
    let v = pessoa::nomes_parecidos(&b, "Ana  Souza", None)
        .await
        .unwrap();
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].id, v[0].motivo.as_str()), (ana, "duplicidade.nome"));
    assert!(pessoa::nomes_parecidos(&b, "Ana Souza", Some(ana))
        .await
        .unwrap()
        .is_empty());
    // o cadastro com o mesmo nome passa (homonimo nao e' duplicidade)
    let e = PessoaEntrada {
        nome: "Ana Souza".into(),
        ..Default::default()
    };
    assert!(pessoa::salvar(&b, None, e, &Autor::sistema()).await.is_ok());
}

// ------------------------------------------------------------------ plano

#[tokio::test]
async fn plano_mostra_so_o_que_difere_com_o_sugerido_e_o_que_passa() {
    let b = banco().await;
    let u = b.criar_usuario_para_teste("vera", true).await.unwrap();
    let mut ef = entrada("Ana Souza");
    ef.contatos = vec![contato(TipoContato::Whatsapp, "34 99999-0000")];
    ef.tags = vec!["vip".into()];
    ef.estagio = Estagio::Interessado;
    let f = salvar(&b, ef).await;
    let mut es = entrada("Ana S.");
    es.documento = CPF.into();
    es.responsavel_id = Some(u);
    es.estagio = Estagio::Cliente;
    es.contatos = vec![
        contato(TipoContato::Telefone, "(34) 9999-0000"),
        contato(TipoContato::Email, "ana@exemplo.com.br"),
    ];
    es.tags = vec!["vip".into(), "antiga".into()];
    es.enderecos = vec![Endereco {
        cidade: "Uberaba".into(),
        uf: "MG".into(),
        principal: true,
        ..Default::default()
    }];
    let s = salvar(&b, es).await;
    let p = mescla::planejar(&b, &pedido(f, s)).await.unwrap();
    assert_eq!(p.bloqueio, None);
    let campos: Vec<(CampoMescla, Lado)> = p.campos.iter().map(|v| (v.campo, v.escolha)).collect();
    assert_eq!(
        campos,
        vec![
            (CampoMescla::Nome, Lado::Ficou),
            (CampoMescla::Documento, Lado::Saiu),
            (CampoMescla::Estagio, Lado::Saiu),
            (CampoMescla::Responsavel, Lado::Saiu),
        ]
    );
    let resp = p
        .campos
        .iter()
        .find(|v| v.campo == CampoMescla::Responsavel)
        .unwrap();
    assert_eq!(resp.saiu, "vera");
    // o telefone e' o mesmo numero sem o nono digito: nao passa; o e-mail passa; "vip" a que fica ja' tem
    assert_eq!((p.contatos, p.enderecos, p.etiquetas), (1, 1, 1));
    assert_eq!(p.eventos, 1);
}

#[tokio::test]
async fn documentos_ou_tipos_diferentes_nao_se_mesclam() {
    let b = banco().await;
    let mut e1 = entrada("Ana");
    e1.documento = CPF.into();
    let mut e2 = entrada("Ana");
    e2.documento = CPF_2.into();
    let (f, s) = (salvar(&b, e1).await, salvar(&b, e2).await);
    let p = mescla::planejar(&b, &pedido(f, s)).await.unwrap();
    assert_eq!(p.bloqueio.as_deref(), Some("mescla.documentos_diferentes"));
    let mut pd = pedido(f, s);
    pd.hash = p.hash;
    assert_eq!(
        conflito(mescla::mesclar(&b, &pd, &Autor::sistema(), tempo::agora()).await),
        "mescla.documentos_diferentes"
    );
    let mut pj = entrada("Ana Ltda");
    pj.tipo = TipoPessoa::Juridica;
    let pj = salvar(&b, pj).await;
    let p = mescla::planejar(&b, &pedido(f, pj)).await.unwrap();
    assert_eq!(p.bloqueio.as_deref(), Some("mescla.tipos_diferentes"));
    assert!(matches!(
        mescla::planejar(&b, &pedido(f, f)).await,
        Err(Erro::Campos(_))
    ));
}

#[tokio::test]
async fn plano_visto_que_mudou_no_meio_nao_mescla() {
    let b = banco().await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let s = salvar(&b, entrada("Ana S.")).await;
    let mut p = pedido(f, s);
    p.hash = mescla::planejar(&b, &p).await.unwrap().hash;
    pessoa::nota(&b, s, "ligou", &Autor::sistema())
        .await
        .unwrap();
    let mut e = entrada("Ana S. Lima");
    e.rev = 1;
    pessoa::salvar(&b, Some(s), e, &Autor::sistema())
        .await
        .unwrap();
    assert_eq!(
        conflito(mescla::mesclar(&b, &p, &Autor::sistema(), tempo::agora()).await),
        "mescla.plano_mudou"
    );
    let mut errado = pedido(f, s);
    errado.hash = "x".into();
    assert_eq!(
        conflito(mescla::mesclar(&b, &errado, &Autor::sistema(), tempo::agora()).await),
        "mescla.plano_mudou"
    );
    assert_eq!(contar(&b, "SELECT count(*) FROM mescla").await, 0);
}

// ------------------------------------------------------------------ mesclar

#[tokio::test]
async fn mesclar_passa_tudo_para_a_que_fica_e_a_historia_aparece_nela() {
    let b = banco().await;
    let mut ef = entrada("Ana Souza");
    ef.contatos = vec![contato(TipoContato::Whatsapp, "34 99999-0000")];
    let f = salvar(&b, ef).await;
    let mut es = entrada("Ana S.");
    es.documento = CPF.into();
    es.contatos = vec![
        contato(TipoContato::Telefone, "(34) 9999-0000"),
        contato(TipoContato::Email, "ana@exemplo.com.br"),
    ];
    es.tags = vec!["antiga".into()];
    let s = salvar(&b, es).await;
    let n = negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: s,
            titulo: "Kit".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap()
    .id;
    pessoa::nota(&b, s, "pediu orçamento", &Autor::sistema())
        .await
        .unwrap();
    let id = mesclar(&b, f, s, vec![]).await;
    assert!(id > 0);
    let fic = ficha(&b, f).await;
    assert_eq!(fic.pessoa.nome, "Ana Souza");
    assert_eq!(fic.pessoa.documento, CPF);
    // o estagio sugerido e' o mais adiantado: a que saiu tinha negocio aberto
    assert_eq!(fic.pessoa.estagio, Estagio::EmNegociacao);
    assert_eq!(fic.contatos.len(), 2);
    assert_eq!(fic.tags, vec!["antiga"]);
    assert_eq!(
        negocio::por_id(&b, n, tempo::agora())
            .await
            .unwrap()
            .pessoa_id,
        f
    );
    // a linha do tempo da que ficou traz a da que saiu (a nota, o negocio) e a mescla
    let tipos: Vec<&str> = fic.eventos.iter().map(|e| e.tipo.as_str()).collect();
    assert!(tipos.contains(&"pessoa.nota"));
    assert!(tipos.contains(&"negocio.aberto"));
    assert!(tipos.contains(&"pessoa.mesclada"));
    assert_eq!(fic.resumo.dias_sem_contato, Some(0));
    let lista = pessoa::listar(
        &b,
        &Default::default(),
        Visao { ver_pii: true },
        tempo::agora(),
    )
    .await
    .unwrap();
    assert_eq!(lista.itens.len(), 1);
    assert_eq!(lista.itens[0].dias_sem_contato, Some(0));
    assert!(matches!(
        pessoa::ficha(&b, s, Visao { ver_pii: true }, tempo::agora()).await,
        Err(Erro::NaoEncontrado)
    ));
    assert_eq!(
        contar(
            &b,
            &format!("SELECT mesclada_em FROM pessoa WHERE id = {s}")
        )
        .await,
        f
    );
    assert_eq!(
        contar(
            &b,
            "SELECT count(*) FROM evento WHERE tipo = 'pessoa.absorvida'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn escolha_da_pessoa_vale_no_lugar_do_sugerido() {
    let b = banco().await;
    let f = salvar(&b, entrada("Ana S.")).await;
    let s = salvar(&b, entrada("Ana Souza Lima")).await;
    mesclar(
        &b,
        f,
        s,
        vec![Escolha {
            campo: CampoMescla::Nome,
            lado: Lado::Saiu,
        }],
    )
    .await;
    assert_eq!(ficha(&b, f).await.pessoa.nome, "Ana Souza Lima");
    let achou = pessoa::listar(
        &b,
        &crm360_tipos::pessoa::BuscaPessoas {
            texto: "lima".into(),
            ..Default::default()
        },
        Visao { ver_pii: true },
        tempo::agora(),
    )
    .await
    .unwrap();
    assert_eq!(achou.itens.len(), 1, "a busca acha pelo nome novo");
}

#[tokio::test]
async fn vinculo_que_a_que_fica_ja_tem_nao_duplica() {
    let b = banco().await;
    let mut empresa = entrada("Padaria");
    empresa.tipo = TipoPessoa::Juridica;
    let e = salvar(&b, empresa).await;
    let mut ef = entrada("Ana");
    ef.vinculos = vec![VinculoEntrada {
        empresa_id: e,
        cargo: "dona".into(),
    }];
    let f = salvar(&b, ef).await;
    let mut es = entrada("Ana S.");
    es.vinculos = vec![VinculoEntrada {
        empresa_id: e,
        cargo: "socia".into(),
    }];
    let s = salvar(&b, es).await;
    let p = mescla::planejar(&b, &pedido(f, s)).await.unwrap();
    assert_eq!(p.vinculos, 0);
    mesclar(&b, f, s, vec![]).await;
    assert_eq!(
        contar(
            &b,
            &format!("SELECT count(*) FROM vinculo WHERE pessoa_id = {f}")
        )
        .await,
        1
    );
}

// ------------------------------------------------------------------ desfazer

/// Registro que nao se le: nada se desfaz pela metade dizendo que deu certo.
#[tokio::test]
async fn desfazer_com_o_registro_estragado_para_e_nao_muda_nada() {
    let b = banco().await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let mut es = entrada("Ana S.");
    es.contatos = vec![contato(TipoContato::Email, "ana@exemplo.com.br")];
    let s = salvar(&b, es).await;
    let id = mesclar(&b, f, s, vec![]).await;
    let rev = mescla::da_ficha(&b, f).await.unwrap()[0].rev;
    let bom: String = sqlx::query_scalar("SELECT registro FROM mescla WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    for (caminho, valor) in [
        ("$.contatos", "[\"um\"]"),
        ("$.contatos", "7"),
        ("$.antes.nome", "7"),
        ("$.antes", "null"),
        ("$.depois", "{}"),
    ] {
        sqlx::query("UPDATE mescla SET registro = json_set(?, ?, json(?)) WHERE id = ?")
            .bind(&bom)
            .bind(caminho)
            .bind(valor)
            .bind(id)
            .execute(b.pool())
            .await
            .unwrap();
        let r = mescla::desfazer(&b, id, rev, &Autor::sistema(), tempo::agora()).await;
        assert!(
            matches!(r, Err(Erro::Interno(_))),
            "{caminho} = {valor}: {r:?}"
        );
        assert!(mescla::da_ficha(&b, f).await.unwrap()[0]
            .desfeita_em
            .is_none());
    }
    sqlx::query("UPDATE mescla SET registro = ? WHERE id = ?")
        .bind(&bom)
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
    mescla::desfazer(&b, id, rev, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
}

#[tokio::test]
async fn desfazer_devolve_o_que_ainda_esta_na_que_ficou_e_mantem_o_que_mudou_depois() {
    let b = banco().await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let mut es = entrada("Ana S.");
    es.documento = CPF.into();
    es.contatos = vec![contato(TipoContato::Email, "ana@exemplo.com.br")];
    es.tags = vec!["antiga".into()];
    let s = salvar(&b, es).await;
    let n = negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: s,
            titulo: "Kit".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap()
    .id;
    let id = mesclar(&b, f, s, vec![]).await;
    // depois da mescla: o nome da que ficou muda e ela ganha um negocio novo
    let mut e = entrada("Ana Souza Lima");
    e.documento = CPF.into();
    e.rev = ficha(&b, f).await.pessoa.rev;
    e.contatos = ficha(&b, f)
        .await
        .contatos
        .iter()
        .map(|c| Contato {
            id: Some(c.id),
            tipo: c.tipo,
            valor: c.valor.clone(),
            rotulo: c.rotulo.clone(),
            principal: c.principal,
        })
        .collect();
    e.tags = vec!["antiga".into()];
    pessoa::salvar(&b, Some(f), e, &Autor::sistema())
        .await
        .unwrap();
    let novo = negocio::criar(
        &b,
        &NovoNegocio {
            pessoa_id: f,
            titulo: "Outro".into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap()
    .id;
    let lista = mescla::da_ficha(&b, f).await.unwrap();
    assert_eq!(lista[0].saiu_nome, "Ana S.");
    let r = mescla::desfazer(&b, id, lista[0].rev + 1, &Autor::sistema(), tempo::agora()).await;
    assert_eq!(conflito(r), "geral.conflito");
    let d = mescla::desfazer(&b, id, lista[0].rev, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    assert_eq!(d.saiu_id, s);
    // o nome nao veio da mescla (era o da que ficou): mudar depois nao e' conflito; o documento volta
    assert!(d.campos_mantidos.is_empty());
    let fs = ficha(&b, s).await;
    assert_eq!(fs.pessoa.documento, CPF);
    assert_eq!(fs.contatos.len(), 1);
    let ff = ficha(&b, f).await;
    assert_eq!(
        ff.pessoa.nome, "Ana Souza Lima",
        "o nome mudou depois: fica"
    );
    assert_eq!(
        ff.pessoa.documento, "",
        "o documento nao mudou depois: volta"
    );
    assert!(ff.contatos.is_empty());
    assert!(ff.tags.is_empty());
    assert_eq!(
        negocio::por_id(&b, n, tempo::agora())
            .await
            .unwrap()
            .pessoa_id,
        s
    );
    assert_eq!(
        negocio::por_id(&b, novo, tempo::agora())
            .await
            .unwrap()
            .pessoa_id,
        f
    );
    let lista = mescla::da_ficha(&b, f).await.unwrap();
    assert!(lista[0].desfeita_em.is_some());
    let r = mescla::desfazer(&b, id, lista[0].rev, &Autor::sistema(), tempo::agora()).await;
    assert_eq!(conflito(r), "mescla.ja_desfeita");
}

#[tokio::test]
async fn desfazer_mescla_de_antes_das_etiquetas_se_juntarem_tira_so_a_que_veio_da_outra() {
    const JUNTO: &str = "fam\u{ed}lia";
    const SEPARADO: &str = "fami\u{301}lia";
    let b = banco().await;
    // (as da que fica, as da que sai, as que a que fica tem depois de desfazer), como ate' a 0.8.0: cada forma era uma
    for (dela, da_outra, depois) in [
        (vec![], vec!["antiga", SEPARADO], vec![]),
        (vec![JUNTO], vec!["antiga", SEPARADO], vec![JUNTO]),
        (vec![SEPARADO], vec!["antiga", JUNTO], vec![JUNTO]),
        (vec![], vec![JUNTO, SEPARADO], vec![]),
    ] {
        let f = salvar(&b, entrada("Ana Souza")).await;
        let s = salvar(&b, entrada("Ana S.")).await;
        for (id, tags) in [(f, &dela), (s, &da_outra)] {
            for t in tags {
                por_etiqueta(&b, id, t).await;
            }
        }
        let id = mesclar(&b, f, s, vec![]).await;
        assert_eq!(pessoa::juntar_etiquetas(&b).await.unwrap(), 1);
        assert!(ficha(&b, f).await.tags.contains(&JUNTO.to_string()));
        let rev = mescla::da_ficha(&b, f).await.unwrap()[0].rev;
        mescla::desfazer(&b, id, rev, &Autor::sistema(), tempo::agora())
            .await
            .unwrap();
        assert_eq!(ficha(&b, f).await.tags, depois, "{dela:?} {da_outra:?}");
        assert!(ficha(&b, s).await.tags.contains(&JUNTO.to_string()));
    }
}

/// Poe na ficha a etiqueta direto no banco, na forma dada.
async fn por_etiqueta(b: &Banco, id: i64, t: &str) {
    sqlx::query("INSERT INTO pessoa_tag (pessoa_id, tag) VALUES (?, ?)")
        .bind(id)
        .bind(t)
        .execute(b.pool())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_etiqueta_que_veio_em_duas_mesclas_antigas_sai_com_a_primeira() {
    for formas in [
        ["fami\u{301}lia", "fam\u{ed}lia"],
        ["fam\u{ed}lia", "fami\u{301}lia"],
    ] {
        let b = banco().await;
        let f = salvar(&b, entrada("Ana Souza")).await;
        let mut feitas = Vec::new();
        for t in formas {
            let s = salvar(&b, entrada("Ana S.")).await;
            por_etiqueta(&b, s, t).await;
            feitas.push(mesclar(&b, f, s, vec![]).await);
        }
        pessoa::juntar_etiquetas(&b).await.unwrap();
        for (id, sobra) in [(feitas[1], 1), (feitas[0], 0)] {
            let m = mescla::da_ficha(&b, f).await.unwrap();
            let rev = m.iter().find(|m| m.id == id).unwrap().rev;
            mescla::desfazer(&b, id, rev, &Autor::sistema(), tempo::agora())
                .await
                .unwrap();
            assert_eq!(ficha(&b, f).await.tags.len(), sobra, "{formas:?}");
        }
    }
}

/// A etiqueta que veio em duas mesclas, com a primeira ja' tirada da ficha pela pessoa: desfazer a segunda tira a dela.
#[tokio::test]
async fn juntar_etiquetas_deixa_como_esta_a_que_foi_tirada_e_veio_de_novo() {
    for (primeira, segunda) in [
        ("vip", "vip"),
        ("fami\u{301}lia", "fami\u{301}lia"),
        ("fam\u{ed}lia", "fam\u{ed}lia"),
        ("fami\u{301}lia", "fam\u{ed}lia"),
        ("fam\u{ed}lia", "fami\u{301}lia"),
    ] {
        let b = banco().await;
        let f = salvar(&b, entrada("Ana Souza")).await;
        let s1 = salvar(&b, entrada("Ana S.")).await;
        por_etiqueta(&b, s1, primeira).await;
        mesclar(&b, f, s1, vec![]).await;
        sqlx::query("DELETE FROM pessoa_tag WHERE pessoa_id = ?")
            .bind(f)
            .execute(b.pool())
            .await
            .unwrap();
        let s2 = salvar(&b, entrada("Ana So.")).await;
        por_etiqueta(&b, s2, segunda).await;
        let id = mesclar(&b, f, s2, vec![]).await;
        // o que faz o acerto rodar pode estar em outra ficha
        let outra = salvar(&b, entrada("Bia Lima")).await;
        por_etiqueta(&b, outra, "ac\u{327}a\u{303}o").await;
        assert!(pessoa::juntar_etiquetas(&b).await.unwrap() > 0);
        let m = mescla::da_ficha(&b, f).await.unwrap();
        let rev = m.iter().find(|m| m.id == id).unwrap().rev;
        mescla::desfazer(&b, id, rev, &Autor::sistema(), tempo::agora())
            .await
            .unwrap();
        assert!(ficha(&b, f).await.tags.is_empty(), "{segunda:?}");
    }
}

/// Desfazer a primeira mescla, cuja etiqueta a pessoa ja' tinha tirado, nao leva a que veio na segunda.
#[tokio::test]
async fn desfazer_a_mescla_da_etiqueta_ja_tirada_deixa_a_que_veio_depois() {
    for (tirada, veio) in [
        ("fami\u{301}lia", "fam\u{ed}lia"),
        ("fam\u{ed}lia", "fami\u{301}lia"),
    ] {
        let b = banco().await;
        let f = salvar(&b, entrada("Ana Souza")).await;
        let s1 = salvar(&b, entrada("Ana S.")).await;
        por_etiqueta(&b, s1, tirada).await;
        let primeira = mesclar(&b, f, s1, vec![]).await;
        sqlx::query("DELETE FROM pessoa_tag WHERE pessoa_id = ?")
            .bind(f)
            .execute(b.pool())
            .await
            .unwrap();
        let s2 = salvar(&b, entrada("Ana So.")).await;
        por_etiqueta(&b, s2, veio).await;
        mesclar(&b, f, s2, vec![]).await;
        pessoa::juntar_etiquetas(&b).await.unwrap();
        let m = mescla::da_ficha(&b, f).await.unwrap();
        let rev = m.iter().find(|m| m.id == primeira).unwrap().rev;
        mescla::desfazer(&b, primeira, rev, &Autor::sistema(), tempo::agora())
            .await
            .unwrap();
        assert_eq!(ficha(&b, f).await.tags, ["fam\u{ed}lia"], "{veio:?}");
    }
}

#[tokio::test]
async fn juntar_etiquetas_nao_mexe_no_registro_que_nao_se_le() {
    let b = banco().await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let s = salvar(&b, entrada("Ana S.")).await;
    por_etiqueta(&b, s, "fami\u{301}lia").await;
    let id = mesclar(&b, f, s, vec![]).await;
    sqlx::query(
        "UPDATE mescla SET registro = json_set(registro, '$.tags', json_array(1, ?)) WHERE id = ?",
    )
    .bind("fami\u{301}lia")
    .bind(id)
    .execute(b.pool())
    .await
    .unwrap();
    assert_eq!(pessoa::juntar_etiquetas(&b).await.unwrap(), 1);
    let rev = mescla::da_ficha(&b, f).await.unwrap()[0].rev;
    let r = mescla::desfazer(&b, id, rev, &Autor::sistema(), tempo::agora()).await;
    assert!(matches!(r, Err(Erro::Interno(_))), "{r:?}");
}

#[tokio::test]
async fn campo_que_mudou_depois_da_mescla_fica_e_e_avisado() {
    let b = banco().await;
    let f = salvar(&b, entrada("Ana S.")).await;
    let s = salvar(&b, entrada("Ana Souza")).await;
    let id = mesclar(
        &b,
        f,
        s,
        vec![Escolha {
            campo: CampoMescla::Nome,
            lado: Lado::Saiu,
        }],
    )
    .await;
    let mut e = entrada("Ana Souza Rocha");
    e.rev = ficha(&b, f).await.pessoa.rev;
    pessoa::salvar(&b, Some(f), e, &Autor::sistema())
        .await
        .unwrap();
    let rev = mescla::da_ficha(&b, f).await.unwrap()[0].rev;
    let d = mescla::desfazer(&b, id, rev, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    assert_eq!(d.campos_mantidos, vec![CampoMescla::Nome]);
    assert_eq!(ficha(&b, f).await.pessoa.nome, "Ana Souza Rocha");
}

#[tokio::test]
async fn em_cadeia_desfaz_a_mais_nova_primeiro_e_a_historia_segue_a_cadeia() {
    let b = banco().await;
    let a = salvar(&b, entrada("Ana")).await;
    let bb = salvar(&b, entrada("Ana B")).await;
    let c = salvar(&b, entrada("Ana C")).await;
    pessoa::nota(&b, bb, "nota da B", &Autor::sistema())
        .await
        .unwrap();
    let m1 = mesclar(&b, a, bb, vec![]).await;
    let m2 = mesclar(&b, c, a, vec![]).await;
    let tipos: Vec<String> = ficha(&b, c)
        .await
        .eventos
        .iter()
        .map(|e| e.tipo.clone())
        .collect();
    assert!(
        tipos.contains(&"pessoa.nota".to_string()),
        "a nota da B chega a C pela cadeia"
    );
    let rev1 = mescla::da_ficha(&b, a).await.unwrap()[0].rev;
    let r = mescla::desfazer(&b, m1, rev1, &Autor::sistema(), tempo::agora()).await;
    assert_eq!(conflito(r), "mescla.desfazer_a_mais_nova");
    let rev2 = mescla::da_ficha(&b, c).await.unwrap()[0].rev;
    mescla::desfazer(&b, m2, rev2, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    mescla::desfazer(&b, m1, rev1, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    assert_eq!(
        contar(&b, "SELECT count(*) FROM pessoa WHERE excluido_em IS NULL").await,
        3
    );
}

#[tokio::test]
async fn desfazer_recusa_quando_o_documento_que_voltaria_esta_em_outra_ficha() {
    let b = banco().await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let mut es = entrada("Ana S.");
    es.documento = CPF.into();
    let s = salvar(&b, es).await;
    // a que fica nao leva o documento; ele fica livre e outra ficha o pega
    let id = mesclar(
        &b,
        f,
        s,
        vec![Escolha {
            campo: CampoMescla::Documento,
            lado: Lado::Ficou,
        }],
    )
    .await;
    let mut outra = entrada("Outra");
    outra.documento = CPF.into();
    salvar(&b, outra).await;
    let rev = mescla::da_ficha(&b, f).await.unwrap()[0].rev;
    let r = mescla::desfazer(&b, id, rev, &Autor::sistema(), tempo::agora()).await;
    assert_eq!(conflito(r), "mescla.documento_em_uso");
    assert_eq!(
        contar(&b, "SELECT count(*) FROM mescla WHERE desfeita_em IS NULL").await,
        1
    );
}

// ------------------------------------------------------------------ anexos

fn anexo_pdf(nome: &str, n: u32) -> crm360_tipos::anexo::NovoAnexo {
    use base64::Engine as _;
    crm360_tipos::anexo::NovoAnexo {
        nome: nome.into(),
        conteudo: base64::engine::general_purpose::STANDARD
            .encode(format!("%PDF-1.7\n% {n}\n").as_bytes()),
    }
}

async fn dono_do_anexo(b: &Banco, a: i64) -> i64 {
    sqlx::query_scalar("SELECT pessoa_id FROM anexo WHERE id = ?")
        .bind(a)
        .fetch_one(b.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn o_anexo_passa_para_a_que_fica_o_repetido_fica_na_que_sai_e_desfazer_devolve() {
    use crm360_core::anexo;
    let b = banco().await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let s = salvar(&b, entrada("Ana S.")).await;
    let sistema = Autor::sistema();
    let so_dela = anexo::anexar(&b, s, &anexo_pdf("RG.pdf", 1), &sistema)
        .await
        .unwrap()
        .id;
    let nas_duas = anexo::anexar(&b, s, &anexo_pdf("contrato.pdf", 2), &sistema)
        .await
        .unwrap()
        .id;
    anexo::anexar(&b, f, &anexo_pdf("contrato assinado.pdf", 2), &sistema)
        .await
        .unwrap();
    let plano = mescla::planejar(&b, &pedido(f, s)).await.unwrap();
    assert_eq!(plano.anexos, 1, "o repetido nao passa");
    let id = mesclar(&b, f, s, vec![]).await;
    assert_eq!(dono_do_anexo(&b, so_dela).await, f);
    assert_eq!(
        dono_do_anexo(&b, nas_duas).await,
        s,
        "a que fica ja' tem o arquivo"
    );
    let na_que_fica = anexo::listar(&b, f, Visao { ver_pii: true }).await.unwrap();
    assert_eq!(na_que_fica.itens.len(), 2);
    let rev = mescla::da_ficha(&b, f).await.unwrap()[0].rev;
    mescla::desfazer(&b, id, rev, &sistema, tempo::agora())
        .await
        .unwrap();
    assert_eq!(dono_do_anexo(&b, so_dela).await, s, "desfazer devolve");
    assert_eq!(dono_do_anexo(&b, nas_duas).await, s);
    assert_eq!(
        contar(&b, "SELECT count(*) FROM anexo_conteudo").await,
        3,
        "nada foi copiado nem apagado"
    );
}

#[tokio::test]
async fn anexo_novo_depois_do_plano_muda_o_hash() {
    use crm360_core::anexo;
    let b = banco().await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let s = salvar(&b, entrada("Ana S.")).await;
    let visto = mescla::planejar(&b, &pedido(f, s)).await.unwrap();
    anexo::anexar(&b, s, &anexo_pdf("RG.pdf", 1), &Autor::sistema())
        .await
        .unwrap();
    let mut p = pedido(f, s);
    p.hash = visto.hash;
    let r = mescla::mesclar(&b, &p, &Autor::sistema(), tempo::agora()).await;
    assert!(
        matches!(r, Err(Erro::Conflito("mescla.plano_mudou"))),
        "{r:?}"
    );
}

// ------------------------------------------------------------------ campos customizados

async fn campo_texto(b: &Banco, rotulo: &str) {
    crm360_core::campo::criar(
        b,
        &crm360_tipos::campo::NovoCampo {
            rotulo: rotulo.into(),
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
}

async fn com_campos(b: &Banco, nome: &str, pares: &[(&str, &str)]) -> i64 {
    let mut e = entrada(nome);
    e.campos = pares
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    salvar(b, e).await
}

fn valor_de(f: &crm360_tipos::pessoa::Ficha, chave: &str) -> String {
    f.campos
        .iter()
        .find(|c| c.chave == chave)
        .map(|c| c.valor.clone())
        .unwrap_or_default()
}

#[tokio::test]
async fn o_campo_passa_so_onde_a_que_fica_nao_tem_valor_e_desfazer_devolve() {
    let b = banco().await;
    campo_texto(&b, "Apelido").await;
    campo_texto(&b, "Time").await;
    let f = com_campos(&b, "Ana Souza", &[("apelido", "Aninha")]).await;
    let s = com_campos(&b, "Ana S.", &[("apelido", "Nana"), ("time", "Galo")]).await;
    let plano = mescla::planejar(&b, &pedido(f, s)).await.unwrap();
    assert_eq!(plano.campos_extras, 1, "o apelido fica o da que fica");
    let id = mesclar(&b, f, s, vec![]).await;
    let depois = ficha(&b, f).await;
    assert_eq!(valor_de(&depois, "apelido"), "Aninha");
    assert_eq!(valor_de(&depois, "time"), "Galo");
    assert_eq!(
        contar(
            &b,
            &format!("SELECT count(*) FROM campo_valor WHERE pessoa_id = {s}")
        )
        .await,
        1,
        "o apelido da que sai fica nela"
    );
    let rev = mescla::da_ficha(&b, f).await.unwrap()[0].rev;
    mescla::desfazer(&b, id, rev, &Autor::sistema(), tempo::agora())
        .await
        .unwrap();
    let volta = ficha(&b, s).await;
    assert_eq!(valor_de(&volta, "apelido"), "Nana");
    assert_eq!(valor_de(&volta, "time"), "Galo", "desfazer devolve");
    assert_eq!(valor_de(&ficha(&b, f).await, "time"), "");
}

#[tokio::test]
async fn campo_novo_na_que_sai_depois_do_plano_muda_o_hash() {
    let b = banco().await;
    campo_texto(&b, "Time").await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let s = salvar(&b, entrada("Ana S.")).await;
    let visto = mescla::planejar(&b, &pedido(f, s)).await.unwrap();
    sqlx::query("INSERT INTO campo_valor (campo_id, pessoa_id, texto) VALUES (1, ?, 'Galo')")
        .bind(s)
        .execute(b.pool())
        .await
        .unwrap();
    let mut p = pedido(f, s);
    p.hash = visto.hash;
    let r = mescla::mesclar(&b, &p, &Autor::sistema(), tempo::agora()).await;
    assert!(
        matches!(r, Err(Erro::Conflito("mescla.plano_mudou"))),
        "{r:?}"
    );
}

#[tokio::test]
async fn nome_parecido_compara_todas_as_fichas_vivas_e_nao_so_as_recentes() {
    let b = banco().await;
    let ana = salvar(&b, entrada("Ana Souza")).await;
    // 50 mil fichas mais novas que a dela, de nomes que nao se parecem
    sqlx::query(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 50000)
         INSERT INTO pessoa (tipo, nome, nome_busca, criado_em, atualizado_em)
         SELECT 'pf', 'Zeca ' || i, 'zeca ' || i, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z' FROM n",
    )
    .execute(b.pool())
    .await
    .unwrap();
    let v = pessoa::nomes_parecidos(&b, "Ana  Souza", None)
        .await
        .unwrap();
    assert_eq!(v.iter().map(|p| p.id).collect::<Vec<_>>(), [ana]);
}

// ------------------------------------------------------------------ desfazer depois de editar a que ficou

fn endereco(rua: &str, numero: &str) -> Endereco {
    Endereco {
        logradouro: rua.into(),
        numero: numero.into(),
        cidade: "Uberaba".into(),
        uf: "MG".into(),
        ..Default::default()
    }
}

/// Salva a ficha como a tela faz: carrega tudo, muda o que `f` diz e devolve a ficha inteira.
async fn editar(b: &Banco, id: i64, f: impl FnOnce(&mut PessoaEntrada)) {
    let v = ficha(b, id).await;
    let mut e = PessoaEntrada {
        tipo: v.pessoa.tipo,
        nome: v.pessoa.nome,
        fantasia: v.pessoa.fantasia,
        documento: v.pessoa.documento,
        nascimento: v.pessoa.nascimento,
        estagio: v.pessoa.estagio,
        origem: v.pessoa.origem,
        responsavel_id: v.pessoa.responsavel_id,
        observacao: v.pessoa.observacao,
        contatos: v
            .contatos
            .iter()
            .map(|c| Contato {
                id: Some(c.id),
                tipo: c.tipo,
                valor: c.valor.clone(),
                rotulo: c.rotulo.clone(),
                principal: c.principal,
            })
            .collect(),
        enderecos: v.enderecos,
        tags: v.tags,
        vinculos: v
            .vinculos
            .iter()
            .map(|x| VinculoEntrada {
                empresa_id: x.outra_id,
                cargo: x.cargo.clone(),
            })
            .collect(),
        rev: v.pessoa.rev,
        ignorar_parecidas: true,
        ..Default::default()
    };
    f(&mut e);
    pessoa::salvar(b, Some(id), e, &Autor::sistema())
        .await
        .unwrap();
}

async fn desfazer(b: &Banco, id: i64) -> crm360_tipos::mescla::MesclaDesfeita {
    let rev = sqlx::query_scalar("SELECT rev FROM mescla WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    mescla::desfazer(b, id, rev, &Autor::sistema(), tempo::agora())
        .await
        .unwrap()
}

fn ruas(f: &crm360_tipos::pessoa::Ficha) -> Vec<&str> {
    f.enderecos.iter().map(|e| e.logradouro.as_str()).collect()
}

fn valores(f: &crm360_tipos::pessoa::Ficha) -> Vec<&str> {
    f.contatos.iter().map(|c| c.valor.as_str()).collect()
}

/// A Ana com um endereco e a Ana S. com endereco, empresa e e-mail, mescladas. Devolve (a que ficou, a que saiu, a mescla).
async fn duas_anas(b: &Banco) -> (i64, i64, i64) {
    let mut empresa = entrada("Padaria");
    empresa.tipo = TipoPessoa::Juridica;
    let empresa = salvar(b, empresa).await;
    let mut ef = entrada("Ana Souza");
    ef.enderecos = vec![endereco("Rua da Ana", "1")];
    let f = salvar(b, ef).await;
    let mut es = entrada("Ana S.");
    es.enderecos = vec![endereco("Rua da outra", "2")];
    es.contatos = vec![contato(TipoContato::Email, "outra@exemplo.com.br")];
    es.vinculos = vec![VinculoEntrada {
        empresa_id: empresa,
        cargo: "socia".into(),
    }];
    let s = salvar(b, es).await;
    let id = mesclar(b, f, s, vec![]).await;
    (f, s, id)
}

#[tokio::test]
async fn desfazer_devolve_endereco_e_vinculo_mesmo_com_a_ficha_editada_no_meio() {
    for com_id in [true, false] {
        let b = banco().await;
        let (f, s, id) = duas_anas(&b).await;
        editar(&b, f, |e| {
            e.nome = "Ana Souza Lima".into();
            // corrigir o endereco e o cargo nao faz deles outro endereco nem outro vinculo
            for en in &mut e.enderecos {
                en.complemento = "casa".into();
                if com_id {
                    // com o id, nem mudar a rua e o numero
                    en.logradouro = en.logradouro.replace("Rua", "Avenida");
                    en.numero.push('0');
                } else {
                    en.id = None;
                }
            }
            e.vinculos[0].cargo = "gerente".into();
        })
        .await;
        let d = desfazer(&b, id).await;
        assert_eq!(d.faltaram, 0, "{com_id}");
        let (ff, fs) = (ficha(&b, f).await, ficha(&b, s).await);
        let via = if com_id { "Avenida" } else { "Rua" };
        assert_eq!(ruas(&ff), [format!("{via} da Ana")]);
        assert_eq!(ruas(&fs), [format!("{via} da outra")]);
        assert!(ff.vinculos.is_empty());
        assert_eq!(fs.vinculos.len(), 1);
        assert_eq!(fs.vinculos[0].cargo, "gerente");
    }
}

#[tokio::test]
async fn o_que_entrou_no_lugar_do_que_se_tirou_fica_na_que_ficou_e_o_desfazer_diz_que_faltou() {
    use crm360_core::anexo;
    let b = banco().await;
    let sistema = Autor::sistema();
    let (f, s, id) = duas_anas(&b).await;
    editar(&b, f, |e| {
        e.contatos = vec![contato(TipoContato::Email, "nova@exemplo.com.br")];
        e.enderecos = vec![endereco("Rua da Ana", "1"), endereco("Rua nova", "9")];
        e.vinculos.clear();
    })
    .await;
    // o vinculo novo pega o numero que ficou livre
    let mut outra = entrada("Mercado");
    outra.tipo = TipoPessoa::Juridica;
    let outra = salvar(&b, outra).await;
    editar(&b, f, |e| {
        e.vinculos = vec![VinculoEntrada {
            empresa_id: outra,
            cargo: String::new(),
        }];
    })
    .await;
    let d = desfazer(&b, id).await;
    assert_eq!(d.faltaram, 3, "o e-mail, o endereco e o vinculo tirados");
    assert_eq!(ficha(&b, f).await.vinculos[0].outra_id, outra);
    let (ff, fs) = (ficha(&b, f).await, ficha(&b, s).await);
    assert_eq!(valores(&ff), ["nova@exemplo.com.br"]);
    assert_eq!(ruas(&ff), ["Rua da Ana", "Rua nova"]);
    assert!(valores(&fs).is_empty() && ruas(&fs).is_empty() && fs.vinculos.is_empty());

    // o anexo: o numero do que se removeu nao volta a ser usado, nem para outra ficha
    let velho = anexo::anexar(&b, s, &anexo_pdf("RG.pdf", 1), &sistema)
        .await
        .unwrap()
        .id;
    let id = mesclar(&b, f, s, vec![]).await;
    anexo::remover(&b, velho, &sistema).await.unwrap();
    let novo = anexo::anexar(&b, f, &anexo_pdf("CNH.pdf", 2), &sistema)
        .await
        .unwrap()
        .id;
    assert_ne!(novo, velho);
    let d = desfazer(&b, id).await;
    assert_eq!(d.faltaram, 1);
    assert_eq!(dono_do_anexo(&b, novo).await, f);
}

#[tokio::test]
async fn a_etiqueta_tirada_e_posta_de_novo_a_mao_nao_sai_ao_desfazer() {
    let b = banco().await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let mut es = entrada("Ana S.");
    es.tags = vec!["vip".into(), "antiga".into()];
    let s = salvar(&b, es).await;
    let id = mesclar(&b, f, s, vec![]).await;
    editar(&b, f, |e| e.tags.retain(|t| t != "vip")).await;
    editar(&b, f, |e| e.tags.push("vip".into())).await;
    let d = desfazer(&b, id).await;
    assert_eq!(d.faltaram, 0, "a etiqueta nunca saiu da outra ficha");
    assert_eq!(ficha(&b, f).await.tags, ["vip"]);
    assert_eq!(ficha(&b, s).await.tags, ["antiga", "vip"]);
}

#[tokio::test]
async fn em_cadeia_o_que_se_tirou_na_ultima_ficha_nao_volta_trocado() {
    let b = banco().await;
    let (a, s, m1) = duas_anas(&b).await;
    let c = salvar(&b, entrada("Ana C")).await;
    let m2 = mesclar(&b, c, a, vec![]).await;
    editar(&b, c, |e| {
        e.contatos = vec![contato(TipoContato::Email, "nova@exemplo.com.br")];
    })
    .await;
    assert_eq!(desfazer(&b, m2).await.faltaram, 1);
    assert_eq!(desfazer(&b, m1).await.faltaram, 1);
    assert_eq!(valores(&ficha(&b, c).await), ["nova@exemplo.com.br"]);
    assert!(valores(&ficha(&b, a).await).is_empty());
    let fs = ficha(&b, s).await;
    assert!(valores(&fs).is_empty());
    assert_eq!(ruas(&fs), ["Rua da outra"]);
    assert_eq!(ruas(&ficha(&b, a).await), ["Rua da Ana"]);
}

/// O contato se apagou na ultima ficha da cadeia, e o numero dele foi para um contato novo da ficha do meio.
#[tokio::test]
async fn em_cadeia_o_numero_livre_que_foi_para_a_ficha_do_meio_fica_nela() {
    let b = banco().await;
    let (a, s, m1) = duas_anas(&b).await;
    let c = salvar(&b, entrada("Ana C")).await;
    let m2 = mesclar(&b, c, a, vec![]).await;
    editar(&b, c, |e| e.contatos.clear()).await;
    desfazer(&b, m2).await;
    editar(&b, a, |e| {
        e.contatos = vec![contato(TipoContato::Email, "da-ana@exemplo.com.br")];
    })
    .await;
    assert_eq!(desfazer(&b, m1).await.faltaram, 1);
    assert_eq!(valores(&ficha(&b, a).await), ["da-ana@exemplo.com.br"]);
    assert!(valores(&ficha(&b, s).await).is_empty());
}

#[tokio::test]
async fn o_que_ja_nao_esta_na_que_ficou_conta_no_que_falta() {
    let b = banco().await;
    let (_, s, id) = duas_anas(&b).await;
    let c = salvar(&b, entrada("Ana C")).await;
    sqlx::query("UPDATE pessoa_contato SET pessoa_id = ?")
        .bind(c)
        .execute(b.pool())
        .await
        .unwrap();
    assert_eq!(desfazer(&b, id).await.faltaram, 1);
    assert!(valores(&ficha(&b, s).await).is_empty());
}

#[tokio::test]
async fn o_campo_mudado_depois_fica_na_que_ficou_e_a_que_saiu_volta_com_o_dela() {
    let b = banco().await;
    campo_texto(&b, "Time").await;
    campo_texto(&b, "Apelido").await;
    let time = |v: &str| std::collections::BTreeMap::from([("time".to_string(), v.to_string())]);
    for (depois, na_que_ficou) in [("Cruzeiro", "Cruzeiro"), ("", ""), ("Galo", "")] {
        let f = salvar(&b, entrada("Ana Souza")).await;
        let s = com_campos(&b, "Ana S.", &[("time", "Galo")]).await;
        let id = mesclar(&b, f, s, vec![]).await;
        editar(&b, f, |e| e.campos = time(depois)).await;
        let d = desfazer(&b, id).await;
        assert_eq!(d.faltaram, 0);
        assert_eq!(valor_de(&ficha(&b, f).await, "time"), na_que_ficou);
        assert_eq!(valor_de(&ficha(&b, s).await, "time"), "Galo", "{depois:?}");
    }
    // em cadeia, com o valor trocado na ultima
    let a = salvar(&b, entrada("Ana")).await;
    let s = com_campos(&b, "Ana B", &[("time", "Galo")]).await;
    let c = salvar(&b, entrada("Ana C")).await;
    let m1 = mesclar(&b, a, s, vec![]).await;
    let m2 = mesclar(&b, c, a, vec![]).await;
    editar(&b, c, |e| e.campos = time("Cruzeiro")).await;
    desfazer(&b, m2).await;
    desfazer(&b, m1).await;
    for (id, valor) in [(a, ""), (s, "Galo"), (c, "Cruzeiro")] {
        assert_eq!(valor_de(&ficha(&b, id).await, "time"), valor);
    }
}

#[tokio::test]
async fn o_campo_que_mudou_de_tipo_ou_perdeu_a_opcao_nao_volta_e_o_desfazer_diz() {
    use crm360_core::campo;
    use crm360_tipos::campo::{AlvoCampo, NovoCampo, TipoCampo};
    let b = banco().await;
    let id_campo = campo::criar(
        &b,
        &NovoCampo {
            rotulo: "Time".into(),
            tipo: TipoCampo::Texto,
            ..Default::default()
        },
        &Autor::sistema(),
    )
    .await
    .unwrap();
    let f = salvar(&b, entrada("Ana Souza")).await;
    let s = com_campos(&b, "Ana S.", &[("time", "Galo")]).await;
    let id = mesclar(&b, f, s, vec![]).await;
    editar(&b, f, |e| {
        e.campos.insert("time".into(), String::new());
    })
    .await;
    sqlx::query("UPDATE campo_def SET tipo = 'data' WHERE id = ?")
        .bind(id_campo)
        .execute(b.pool())
        .await
        .unwrap();
    assert_eq!(desfazer(&b, id).await.faltaram, 1);
    assert_eq!(valor_de(&ficha(&b, s).await, "time"), "");
    // de volta a texto e mesclada de novo, agora como lista em que "Galo" nao esta
    for tipo in ["texto", "opcao"] {
        sqlx::query("UPDATE campo_def SET tipo = ? WHERE id = ?")
            .bind(tipo)
            .bind(id_campo)
            .execute(b.pool())
            .await
            .unwrap();
        if tipo == "texto" {
            editar(&b, s, |e| {
                e.campos.insert("time".into(), "Galo".into());
            })
            .await;
        }
    }
    let id = mesclar(&b, f, s, vec![]).await;
    assert_eq!(desfazer(&b, id).await.faltaram, 1);
    assert_eq!(
        campo::listar(&b, AlvoCampo::Pessoa)
            .await
            .unwrap()
            .itens
            .len(),
        1
    );
}

#[tokio::test]
async fn com_a_que_ficou_excluida_a_outra_ainda_volta() {
    let b = banco().await;
    let (f, s, id) = duas_anas(&b).await;
    let rev = ficha(&b, f).await.pessoa.rev;
    pessoa::excluir(&b, f, rev, &Autor::sistema())
        .await
        .unwrap();
    let d = desfazer(&b, id).await;
    assert_eq!((d.saiu_id, d.faltaram), (s, 0));
    let fs = ficha(&b, s).await;
    assert_eq!(valores(&fs), ["outra@exemplo.com.br"]);
    assert_eq!(ruas(&fs), ["Rua da outra"]);
    assert_eq!(
        contar(
            &b,
            &format!("SELECT count(*) FROM pessoa WHERE id = {f} AND excluido_em IS NOT NULL")
        )
        .await,
        1,
        "a que ficou continua excluida"
    );
}

#[tokio::test]
async fn o_endereco_da_outra_vira_o_principal_de_quem_nao_tinha_e_sai_na_planilha() {
    let b = banco().await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let mut es = entrada("Ana S.");
    es.enderecos = vec![endereco("Rua da outra", "2")];
    es.contatos = vec![
        contato(TipoContato::Email, "um@exemplo.com.br"),
        contato(TipoContato::Email, "dois@exemplo.com.br"),
    ];
    es.contatos[1].principal = true;
    let s = salvar(&b, es).await;
    let id = mesclar(&b, f, s, vec![]).await;
    let principal = |f: &crm360_tipos::pessoa::Ficha| -> (Vec<bool>, Vec<(String, bool)>) {
        (
            f.enderecos.iter().map(|e| e.principal).collect(),
            f.contatos
                .iter()
                .map(|c| (c.valor.clone(), c.principal))
                .collect(),
        )
    };
    let esperado = (
        vec![true],
        vec![
            ("dois@exemplo.com.br".to_string(), true),
            ("um@exemplo.com.br".to_string(), false),
        ],
    );
    assert_eq!(principal(&ficha(&b, f).await), esperado);
    // a base de antes, com o endereco sem o principal, tambem sai na planilha
    for sql in ["SELECT 1", "UPDATE pessoa_endereco SET principal = 0"] {
        sqlx::query(sql).execute(b.pool()).await.unwrap();
        let csv = crm360_core::importacao::exportar(&b, &Autor::sistema(), tempo::agora())
            .await
            .unwrap();
        assert!(csv.contains("Rua da outra"), "{sql}: {csv}");
    }
    desfazer(&b, id).await;
    assert_eq!(principal(&ficha(&b, s).await), esperado, "volta como era");
}

/// A mescla feita pela versao anterior nao guardava os valores, e editar a ficha trocava os numeros das linhas.
#[tokio::test]
async fn a_mescla_da_versao_anterior_ganha_o_registro_completo_ao_abrir() {
    let b = banco().await;
    campo_texto(&b, "Time").await;
    for editada in [false, true] {
        let f = salvar(&b, entrada("Ana Souza")).await;
        let mut es = entrada("Ana S.");
        es.enderecos = vec![endereco("Rua da outra", "2")];
        es.contatos = vec![contato(TipoContato::Email, "outra@exemplo.com.br")];
        es.campos = [("time".to_string(), "Galo".to_string())].into();
        let s = salvar(&b, es).await;
        let id = mesclar(&b, f, s, vec![]).await;
        // como a 0.8.1 gravava: os ids dos campos, e nada dos valores
        sqlx::query(
            "UPDATE mescla SET registro = json_set(
                 json_remove(registro, '$.versao', '$.campos_valores', '$.principais'), '$.campos_extras',
                 json((SELECT json_group_array(id) FROM campo_valor WHERE pessoa_id = ?)))
             WHERE id = ?",
        )
        .bind(f)
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
        if editada {
            editar(&b, f, |e| e.nome = "Ana Souza Lima".into()).await;
        }
        assert_eq!(mescla::completar_registros(&b).await.unwrap(), 1);
        assert_eq!(
            mescla::completar_registros(&b).await.unwrap(),
            0,
            "uma vez so'"
        );
        let d = desfazer(&b, id).await;
        let fs = ficha(&b, s).await;
        assert_eq!(
            valores(&fs),
            ["outra@exemplo.com.br"],
            "o contato nunca trocou de numero"
        );
        if editada {
            // nao ha' como saber se o numero ainda e' da mesma linha: fica onde esta', e quem desfez e' avisado
            assert_eq!(d.faltaram, 2);
            assert!(ruas(&fs).is_empty());
            assert_eq!(ruas(&ficha(&b, f).await), ["Rua da outra"]);
        } else {
            assert_eq!(d.faltaram, 0);
            assert_eq!(ruas(&fs), ["Rua da outra"]);
            assert_eq!(valor_de(&fs, "time"), "Galo");
        }
    }
}

#[tokio::test]
async fn o_ultimo_contato_segue_a_cadeia_inteira_na_lista_como_na_ficha() {
    let b = banco().await;
    let a = salvar(&b, entrada("Ana")).await;
    let m = salvar(&b, entrada("Ana B")).await;
    let c = salvar(&b, entrada("Ana C")).await;
    pessoa::nota(&b, c, "ligou", &Autor::sistema())
        .await
        .unwrap();
    mesclar(&b, m, c, vec![]).await;
    mesclar(&b, a, m, vec![]).await;
    assert_eq!(ficha(&b, a).await.resumo.dias_sem_contato, Some(0));
    let lista = pessoa::listar(
        &b,
        &Default::default(),
        Visao { ver_pii: true },
        tempo::agora(),
    )
    .await
    .unwrap();
    assert_eq!(lista.itens[0].dias_sem_contato, Some(0));
}

#[tokio::test]
async fn o_vinculo_refeito_depois_da_mescla_de_empresas_fica_com_a_que_ficou() {
    let b = banco().await;
    let mut empresas = Vec::new();
    for nome in ["Padaria", "Padaria Ltda"] {
        let mut e = entrada(nome);
        e.tipo = TipoPessoa::Juridica;
        empresas.push(salvar(&b, e).await);
    }
    let (f, s) = (empresas[0], empresas[1]);
    let vinculo = |empresa_id| VinculoEntrada {
        empresa_id,
        cargo: String::new(),
    };
    let mut leo = entrada("Leo");
    leo.vinculos = vec![vinculo(s)];
    let leo = salvar(&b, leo).await;
    for (antiga, refeito) in [(false, true), (true, true), (true, false)] {
        let id = mesclar(&b, f, s, vec![]).await;
        if antiga {
            sqlx::query(
                "UPDATE mescla SET registro = json_remove(registro, '$.versao') WHERE id = ?",
            )
            .bind(id)
            .execute(b.pool())
            .await
            .unwrap();
        }
        if refeito {
            if antiga {
                // a versao anterior regravava com outro id, que podia ser o mesmo numero
                editar(&b, leo, |e| e.nome.push('o')).await;
            } else {
                editar(&b, leo, |e| e.vinculos.clear()).await;
                editar(&b, leo, |e| e.vinculos = vec![vinculo(f)]).await;
            }
        }
        mescla::completar_registros(&b).await.unwrap();
        let d = desfazer(&b, id).await;
        assert_eq!(d.faltaram, i64::from(refeito), "{antiga} {refeito}");
        let esperada = if refeito { f } else { s };
        assert_eq!(ficha(&b, leo).await.vinculos[0].outra_id, esperada);
        editar(&b, leo, |e| e.vinculos = vec![vinculo(s)]).await;
    }
}

#[tokio::test]
async fn a_mescla_antiga_nao_devolve_contato_nem_anexo_que_pode_ser_outro() {
    use crm360_core::anexo;
    let b = banco().await;
    let sistema = Autor::sistema();
    let f = salvar(&b, entrada("Ana Souza")).await;
    let mut es = entrada("Ana S.");
    es.contatos = vec![contato(TipoContato::Email, "outra@exemplo.com.br")];
    let s = salvar(&b, es).await;
    let velho = anexo::anexar(&b, s, &anexo_pdf("RG.pdf", 1), &sistema)
        .await
        .unwrap()
        .id;
    let id = mesclar(&b, f, s, vec![]).await;
    let antes: String = sqlx::query_scalar("SELECT registro FROM mescla WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    editar(&b, f, |e| {
        e.contatos = vec![contato(TipoContato::Email, "nova@exemplo.com.br")];
    })
    .await;
    anexo::remover(&b, velho, &sistema).await.unwrap();
    // na 0.8.1 o registro nao mudava, e o anexo novo pegava o numero do removido
    sqlx::query("UPDATE mescla SET registro = json_remove(?, '$.versao') WHERE id = ?")
        .bind(&antes)
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
    let novo = anexo::anexar(&b, f, &anexo_pdf("CNH.pdf", 2), &sistema)
        .await
        .unwrap()
        .id;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "BEGIN; PRAGMA defer_foreign_keys = ON;
         UPDATE anexo SET id = {velho} WHERE id = {novo};
         UPDATE anexo_conteudo SET anexo_id = {velho} WHERE anexo_id = {novo}; COMMIT;"
    )))
    .execute(b.pool())
    .await
    .unwrap();
    assert_eq!(mescla::completar_registros(&b).await.unwrap(), 1);
    assert_eq!(desfazer(&b, id).await.faltaram, 2);
    assert_eq!(valores(&ficha(&b, f).await), ["nova@exemplo.com.br"]);
    assert_eq!(dono_do_anexo(&b, velho).await, f);
}

/// A acao em lote deixa o mesmo tipo de evento da edicao, e nunca regravou endereco, vinculo nem campo.
#[tokio::test]
async fn a_mescla_antiga_so_com_acao_em_lote_depois_volta_inteira() {
    let b = banco().await;
    let (f, s, id) = duas_anas(&b).await;
    sqlx::query("UPDATE mescla SET registro = json_remove(registro, '$.versao')")
        .execute(b.pool())
        .await
        .unwrap();
    crm360_core::evento::registrar(
        &mut b.pool().acquire().await.unwrap(),
        &Autor::sistema(),
        &tempo::agora_texto(),
        crm360_core::evento::Novo::de_pessoa(
            crm360_core::evento::tipo::PESSOA_ALTERADA,
            f,
            serde_json::json!({ "campos": ["tags"], "lote_id": 1 }),
        ),
    )
    .await
    .unwrap();
    assert_eq!(mescla::completar_registros(&b).await.unwrap(), 1);
    assert_eq!(desfazer(&b, id).await.faltaram, 0);
    let fs = ficha(&b, s).await;
    assert_eq!(ruas(&fs), ["Rua da outra"]);
    assert_eq!(fs.vinculos.len(), 1);
}

#[tokio::test]
async fn o_endereco_trocado_por_outro_do_mesmo_predio_fica_na_que_ficou() {
    for (de, para) in [
        (
            ("38010-000", "Rua X", "10", "apto 101"),
            ("38010-000", "Rua X", "10", "apto 202"),
        ),
        (
            ("38010-000", "Rua X", "", ""),
            ("38010-000", "Rua Y", "", ""),
        ),
    ] {
        let b = banco().await;
        let com = |(cep, rua, numero, complemento): (&str, &str, &str, &str)| Endereco {
            cep: cep.into(),
            complemento: complemento.into(),
            ..endereco(rua, numero)
        };
        let f = salvar(&b, entrada("Ana Souza")).await;
        let mut es = entrada("Ana S.");
        es.enderecos = vec![com(de)];
        let s = salvar(&b, es).await;
        let id = mesclar(&b, f, s, vec![]).await;
        editar(&b, f, |e| e.enderecos = vec![com(para)]).await;
        assert_eq!(desfazer(&b, id).await.faltaram, 1, "{para:?}");
        assert_eq!(ficha(&b, f).await.enderecos[0].complemento, para.3);
        assert_eq!(ficha(&b, f).await.enderecos[0].logradouro, para.1);
        assert!(ruas(&ficha(&b, s).await).is_empty());
    }
}

/// O registro da mescla e a linha do tempo vao na copia dos dados do titular: desfeita, o dado da outra nao vai.
#[tokio::test]
async fn desfeita_a_mescla_a_copia_de_uma_nao_leva_o_dado_da_outra() {
    use crm360_tipos::titular::FormatoExportacao;
    let b = banco().await;
    campo_texto(&b, "Time").await;
    let f = salvar(&b, entrada("Ana Souza")).await;
    let s = com_campos(&b, "Bia Lima", &[("time", "Galo")]).await;
    editar(&b, s, |e| {
        e.documento = "12345678909".into();
        e.observacao = "Prefere a tarde".into();
        e.tags = vec!["feirante".into()];
    })
    .await;
    let id = mesclar(&b, f, s, vec![]).await;
    let registro: String = sqlx::query_scalar("SELECT registro FROM mescla WHERE id = ?")
        .bind(id)
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert!(registro.contains("12345678909"), "{registro}");
    desfazer(&b, id).await;
    let copia = |pessoa: i64| {
        let b = b.clone();
        async move {
            crm360_core::titular::exportar(
                &b,
                pessoa,
                FormatoExportacao::Json,
                &[],
                &Autor::sistema(),
                tempo::agora(),
            )
            .await
            .unwrap()
        }
    };
    let confere = |ana: String, bia: String| {
        for dela in [
            "Galo",
            "Bia Lima",
            "12345678909",
            "Prefere a tarde",
            "feirante",
        ] {
            assert!(bia.contains(dela), "{dela}");
            assert!(!ana.contains(dela), "{dela}: {ana}");
        }
        assert!(
            ana.contains("Ana Souza") && !bia.contains("Ana Souza"),
            "{bia}"
        );
    };
    confere(copia(f).await, copia(s).await);
    // a desfeita ate' a 0.8.1 guardava o registro: abrir o banco o tira
    sqlx::query("UPDATE mescla SET registro = ? WHERE id = ?")
        .bind(&registro)
        .bind(id)
        .execute(b.pool())
        .await
        .unwrap();
    mescla::completar_registros(&b).await.unwrap();
    confere(copia(f).await, copia(s).await);
}
