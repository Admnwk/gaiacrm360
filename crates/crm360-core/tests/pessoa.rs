// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cadastro de pessoa, duplicidade, linha do tempo e ficha 360, cada teste num banco novo em memoria.
//! Documentos: os ficticios de `higiene_documentos.txt`. Telefones: ficticios.

mod apoio;

use crm360_core::banco::Banco;
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::pessoa::{self, Visao};
use crm360_tipos::pessoa::{
    BuscaPessoas, Contato, Endereco, Estagio, GrupoEvento, PessoaEntrada, TipoContato, TipoPessoa,
    VinculoEntrada,
};
use time::macros::datetime;
use time::OffsetDateTime;

const CPF: &str = "529.982.247-25";
const CPF_2: &str = "123.456.789-09";
const CNPJ: &str = "11.222.333/0001-81";
const CNPJ_ALFA: &str = "12.ABC.345/01DE-35";

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn eu() -> Autor {
    Autor::sistema()
}

fn agora() -> OffsetDateTime {
    datetime!(2026-11-26 15:00 UTC)
}

fn tudo() -> Visao {
    Visao { ver_pii: true }
}

fn pf(nome: &str) -> PessoaEntrada {
    PessoaEntrada {
        nome: nome.into(),
        ..Default::default()
    }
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

fn com_fone(nome: &str, fone: &str) -> PessoaEntrada {
    PessoaEntrada {
        contatos: vec![contato(TipoContato::Telefone, fone)],
        ..pf(nome)
    }
}

/// Os codigos de campo de um erro de preenchimento.
fn campos(r: Result<impl std::fmt::Debug, Erro>) -> Vec<(String, &'static str)> {
    match r {
        Err(Erro::Campos(v)) => v.into_iter().map(|p| (p.campo, p.codigo)).collect(),
        outro => panic!("esperava erro de campo, veio {outro:?}"),
    }
}

async fn tipos_de_evento(b: &Banco, id: i64) -> Vec<String> {
    let mut v: Vec<String> = pessoa::eventos(b, id, None, 100)
        .await
        .unwrap()
        .itens
        .into_iter()
        .map(|e| e.tipo)
        .collect();
    v.reverse();
    v
}

// ------------------------------------------------------------------ preenchimento

#[tokio::test]
async fn nome_vazio_ou_so_espaco_reprova_no_campo_nome() {
    let b = banco().await;
    for nome in ["", "   "] {
        let r = pessoa::salvar(&b, None, pf(nome), &eu()).await;
        assert_eq!(campos(r), [("nome".into(), "geral.obrigatorio")]);
    }
}

#[tokio::test]
async fn todos_os_erros_vem_juntos() {
    let b = banco().await;
    let e = PessoaEntrada {
        documento: "529.982.247-24".into(),
        contatos: vec![
            contato(TipoContato::Telefone, "99999-0000"),
            contato(TipoContato::Email, "helena@"),
        ],
        enderecos: vec![Endereco {
            cep: "3840".into(),
            uf: "XX".into(),
            ..Default::default()
        }],
        ..pf(" ")
    };
    let c = campos(pessoa::salvar(&b, None, e, &eu()).await);
    assert_eq!(
        c,
        [
            ("nome".into(), "geral.obrigatorio"),
            ("documento".into(), "pessoa.cpf_invalido"),
            ("contatos.0.valor".into(), "pessoa.telefone_invalido"),
            ("contatos.1.valor".into(), "pessoa.email_invalido"),
            ("enderecos.0.cep".into(), "pessoa.cep_invalido"),
            ("enderecos.0.uf".into(), "pessoa.uf_invalida"),
        ]
    );
}

#[tokio::test]
async fn documento_com_mascara_grava_sem_mascara() {
    let b = banco().await;
    let g = pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            documento: CPF.into(),
            ..pf("Helena Prado")
        },
        &eu(),
    )
    .await
    .unwrap();
    let f = pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    assert_eq!(f.pessoa.documento, "52998224725");
}

#[tokio::test]
async fn cpf_em_pessoa_juridica_e_cnpj_em_fisica_reprovam() {
    let b = banco().await;
    let pj = PessoaEntrada {
        tipo: TipoPessoa::Juridica,
        documento: CPF.into(),
        ..pf("Prado Ltda")
    };
    assert_eq!(
        campos(pessoa::salvar(&b, None, pj, &eu()).await),
        [("documento".into(), "pessoa.cnpj_invalido")]
    );
    let fisica = PessoaEntrada {
        documento: CNPJ.into(),
        ..pf("Helena Prado")
    };
    assert_eq!(
        campos(pessoa::salvar(&b, None, fisica, &eu()).await),
        [("documento".into(), "pessoa.cpf_invalido")]
    );
}

#[tokio::test]
async fn cnpj_alfanumerico_e_aceito() {
    let b = banco().await;
    let pj = PessoaEntrada {
        tipo: TipoPessoa::Juridica,
        documento: CNPJ_ALFA.into(),
        ..pf("Prado Ltda")
    };
    let g = pessoa::salvar(&b, None, pj, &eu()).await.unwrap();
    assert_eq!(
        pessoa::ficha(&b, g.id, tudo(), agora())
            .await
            .unwrap()
            .pessoa
            .documento,
        "12ABC34501DE35"
    );
}

#[tokio::test]
async fn nascimento_invalido_ou_no_futuro_reprova() {
    let b = banco().await;
    for data in [
        "2026-02-30",
        "26/11/1990",
        "2999-01-01",
        "0001-01-01",
        "0199-05-10",
    ] {
        let e = PessoaEntrada {
            nascimento: data.into(),
            ..pf("Helena Prado")
        };
        assert_eq!(
            campos(pessoa::salvar(&b, None, e, &eu()).await),
            [("nascimento".into(), "pessoa.nascimento_invalido")],
            "{data}"
        );
    }
    let ok = PessoaEntrada {
        nascimento: "1990-05-17".into(),
        ..pf("Helena Prado")
    };
    pessoa::salvar(&b, None, ok, &eu()).await.unwrap();
}

#[tokio::test]
async fn texto_longo_demais_reprova() {
    let b = banco().await;
    let e = pf(&"a".repeat(201));
    assert_eq!(
        campos(pessoa::salvar(&b, None, e, &eu()).await),
        [("nome".into(), "geral.muito_longo")]
    );
}

// ------------------------------------------------------------------ duplicidade

#[tokio::test]
async fn documento_duplicado_entre_fichas_vivas_reprova() {
    let b = banco().await;
    pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            documento: CPF.into(),
            ..pf("Helena Prado")
        },
        &eu(),
    )
    .await
    .unwrap();
    let outra = PessoaEntrada {
        documento: "52998224725".into(),
        ..pf("Helena P.")
    };
    assert_eq!(
        campos(pessoa::salvar(&b, None, outra, &eu()).await),
        [("documento".into(), "pessoa.documento_duplicado")]
    );
}

#[tokio::test]
async fn excluir_libera_o_documento_e_registra_o_evento() {
    let b = banco().await;
    let g = pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            documento: CPF.into(),
            ..pf("Helena Prado")
        },
        &eu(),
    )
    .await
    .unwrap();
    pessoa::excluir(&b, g.id, g.rev, &eu()).await.unwrap();
    assert!(matches!(
        pessoa::ficha(&b, g.id, tudo(), agora()).await,
        Err(Erro::NaoEncontrado)
    ));
    assert_eq!(
        tipos_de_evento(&b, g.id).await,
        ["pessoa.cadastrada", "pessoa.excluida"]
    );
    pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            documento: CPF.into(),
            ..pf("Helena Prado")
        },
        &eu(),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn excluir_com_revisao_velha_e_conflito_e_nada_muda() {
    let b = banco().await;
    let g = pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    let r = pessoa::excluir(&b, g.id, g.rev + 7, &eu()).await;
    assert!(matches!(r, Err(Erro::Conflito(_))), "{r:?}");
    pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    assert_eq!(tipos_de_evento(&b, g.id).await, ["pessoa.cadastrada"]);
}

#[tokio::test]
async fn mesmo_celular_com_e_sem_o_nono_digito_pede_confirmacao() {
    let b = banco().await;
    let a = pessoa::salvar(&b, None, com_fone("Helena Prado", "(34) 99999-0000"), &eu())
        .await
        .unwrap();
    match pessoa::salvar(&b, None, com_fone("Helena", "34 9999-0000"), &eu()).await {
        Err(Erro::Duplicidade(p)) => {
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].id, a.id);
            assert_eq!(p[0].motivo, "duplicidade.telefone");
        }
        outro => panic!("esperava duplicidade, veio {outro:?}"),
    }
    let confirmado = PessoaEntrada {
        ignorar_parecidas: true,
        ..com_fone("Helena", "34 9999-0000")
    };
    pessoa::salvar(&b, None, confirmado, &eu()).await.unwrap();
}

#[tokio::test]
async fn telefone_e_whatsapp_sao_o_mesmo_numero_e_email_ignora_maiuscula() {
    let b = banco().await;
    let e = PessoaEntrada {
        contatos: vec![
            contato(TipoContato::Whatsapp, "+55 34 99999-0000"),
            contato(TipoContato::Email, "Helena@Exemplo.com.br"),
        ],
        ..pf("Helena Prado")
    };
    let a = pessoa::salvar(&b, None, e, &eu()).await.unwrap();
    let p = pessoa::parecidas(
        &b,
        "",
        &[contato(TipoContato::Telefone, "34999990000")],
        None,
    )
    .await
    .unwrap();
    assert_eq!(p.iter().map(|x| x.id).collect::<Vec<_>>(), [a.id]);
    let p = pessoa::parecidas(
        &b,
        "",
        &[contato(TipoContato::Email, " helena@exemplo.com.br")],
        None,
    )
    .await
    .unwrap();
    assert_eq!(p[0].motivo, "duplicidade.email");
    let p = pessoa::parecidas(
        &b,
        "",
        &[contato(TipoContato::Email, " helena@exemplo.com.br")],
        Some(a.id),
    )
    .await
    .unwrap();
    assert!(
        p.is_empty(),
        "a propria ficha nao e' parecida com ela mesma"
    );
}

#[tokio::test]
async fn homonimo_sem_documento_nem_contato_nao_e_parecida() {
    let b = banco().await;
    pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    assert!(pessoa::parecidas(&b, "", &[], None)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn editar_sem_mudar_o_contato_repetido_nao_pede_confirmacao_de_novo() {
    let b = banco().await;
    pessoa::salvar(&b, None, com_fone("Helena Prado", "(34) 99999-0000"), &eu())
        .await
        .unwrap();
    let e = PessoaEntrada {
        ignorar_parecidas: true,
        ..com_fone("Helena", "(34) 99999-0000")
    };
    let g = pessoa::salvar(&b, None, e, &eu()).await.unwrap();
    let f = pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    let mut e = com_fone("Helena Souza", "(34) 99999-0000");
    e.contatos[0].id = Some(f.contatos[0].id);
    e.rev = g.rev;
    pessoa::salvar(&b, Some(g.id), e, &eu()).await.unwrap();
}

// ------------------------------------------------------------------ edicao

#[tokio::test]
async fn edicao_concorrente_e_conflito_e_nada_e_gravado() {
    let b = banco().await;
    let g = pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    let primeira = PessoaEntrada {
        rev: g.rev,
        ..pf("Helena Souza")
    };
    pessoa::salvar(&b, Some(g.id), primeira, &eu())
        .await
        .unwrap();
    let segunda = PessoaEntrada {
        rev: g.rev,
        ..pf("Helena Lima")
    };
    let r = pessoa::salvar(&b, Some(g.id), segunda, &eu()).await;
    assert!(matches!(r, Err(Erro::Conflito("geral.conflito"))), "{r:?}");
    assert_eq!(
        pessoa::ficha(&b, g.id, tudo(), agora())
            .await
            .unwrap()
            .pessoa
            .nome,
        "Helena Souza"
    );
}

#[tokio::test]
async fn editar_ficha_que_nao_existe_e_nao_encontrado() {
    let b = banco().await;
    let r = pessoa::salvar(&b, Some(999), pf("Helena Prado"), &eu()).await;
    assert!(matches!(r, Err(Erro::NaoEncontrado)), "{r:?}");
}

#[tokio::test]
async fn contato_mascarado_devolvido_pelo_id_mantem_cada_um_o_seu() {
    // dois telefones com a mesma mascara: o fonte trocava um pelo outro, aqui cada um volta pelo id
    let b = banco().await;
    let e = PessoaEntrada {
        documento: CPF.into(),
        contatos: vec![
            contato(TipoContato::Telefone, "(34) 99911-0000"),
            contato(TipoContato::Telefone, "(34) 99922-0000"),
        ],
        ..pf("Helena Prado")
    };
    let g = pessoa::salvar(&b, None, e, &eu()).await.unwrap();
    let vista = pessoa::ficha(&b, g.id, Visao { ver_pii: false }, agora())
        .await
        .unwrap();
    assert!(vista.mascarado);
    assert_ne!(vista.pessoa.documento, "52998224725");
    assert_eq!(
        vista.contatos[0].valor, vista.contatos[1].valor,
        "mesma mascara"
    );
    // devolve na ordem trocada
    let devolvidos = vec![
        Contato {
            id: Some(vista.contatos[1].id),
            ..contato(TipoContato::Telefone, &vista.contatos[1].valor)
        },
        Contato {
            id: Some(vista.contatos[0].id),
            ..contato(TipoContato::Telefone, &vista.contatos[0].valor)
        },
    ];
    let edit = PessoaEntrada {
        documento: vista.pessoa.documento.clone(),
        contatos: devolvidos,
        rev: g.rev,
        ..pf("Helena Prado")
    };
    pessoa::salvar(&b, Some(g.id), edit, &eu()).await.unwrap();
    let f = pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    assert_eq!(f.pessoa.documento, "52998224725");
    let mut valores: Vec<String> = f.contatos.iter().map(|c| c.valor.clone()).collect();
    valores.sort();
    assert_eq!(valores, ["(34) 99911-0000", "(34) 99922-0000"]);
}

#[tokio::test]
async fn valor_mascarado_sem_origem_reprova() {
    let b = banco().await;
    // ficha nova com documento mascarado: o fonte gravava o documento vazio sem avisar
    let e = PessoaEntrada {
        documento: "529******25".into(),
        ..pf("Helena Prado")
    };
    assert_eq!(
        campos(pessoa::salvar(&b, None, e, &eu()).await),
        [("documento".into(), "pessoa.cpf_invalido")]
    );
    let e = PessoaEntrada {
        contatos: vec![contato(TipoContato::Telefone, "349******00")],
        ..pf("Helena Prado")
    };
    assert_eq!(
        campos(pessoa::salvar(&b, None, e, &eu()).await),
        [("contatos.0.valor".into(), "pessoa.telefone_invalido")]
    );
}

#[tokio::test]
async fn etiquetas_ficam_minusculas_sem_repeticao() {
    let b = banco().await;
    let e = PessoaEntrada {
        tags: vec![
            " VIP ".into(),
            "vip".into(),
            "".into(),
            "Feira  2026".into(),
        ],
        ..pf("Helena Prado")
    };
    let g = pessoa::salvar(&b, None, e, &eu()).await.unwrap();
    assert_eq!(
        pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap().tags,
        ["feira 2026", "vip"]
    );
}

/// "família" com o acento junto e com o acento separado da letra (texto copiado do macOS, por exemplo).
const JUNTO: &str = "fam\u{ed}lia";
const SEPARADO: &str = "fami\u{301}lia";

#[tokio::test]
async fn etiqueta_com_o_acento_separado_e_a_mesma_etiqueta() {
    let b = banco().await;
    let com = |nome: &str, tags: &[&str]| PessoaEntrada {
        tags: tags.iter().map(|t| t.to_string()).collect(),
        ..pf(nome)
    };
    let g = pessoa::salvar(&b, None, com("Helena Prado", &[JUNTO, SEPARADO]), &eu())
        .await
        .unwrap();
    assert_eq!(
        pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap().tags,
        [JUNTO]
    );
    pessoa::salvar(&b, None, com("Maria Lima", &[SEPARADO]), &eu())
        .await
        .unwrap();
    let e = pessoa::etiquetas(&b).await.unwrap();
    assert_eq!(e.len(), 1, "uma etiqueta so' na lista de etiquetas");
    for t in [JUNTO, SEPARADO] {
        assert_eq!(com_etiqueta(&b, t).await, 2, "{t:?}");
    }
}

/// Quantas fichas a lista filtrada pela etiqueta traz.
async fn com_etiqueta(b: &Banco, t: &str) -> usize {
    let busca = BuscaPessoas {
        tag: Some(t.into()),
        ..Default::default()
    };
    let r = pessoa::listar(b, &busca, tudo(), agora()).await.unwrap();
    r.itens.len()
}

#[tokio::test]
async fn as_etiquetas_gravadas_com_o_acento_separado_se_juntam_ao_abrir_o_banco() {
    let (p, b, chave) = apoio::em_arquivo("etiqueta-antiga").await;
    let mut ids = Vec::new();
    for nome in ["Ana Souza", "Bia Lima", "Caio Prado"] {
        ids.push(pessoa::salvar(&b, None, pf(nome), &eu()).await.unwrap().id);
    }
    // a ultima forma mistura: um acento junto e o outro separado
    for (id, t) in [
        (ids[0], JUNTO),
        (ids[0], SEPARADO),
        (ids[1], SEPARADO),
        (ids[2], "educa\u{e7}a\u{303}o"),
    ] {
        sqlx::query("INSERT INTO pessoa_tag (pessoa_id, tag) VALUES (?, ?)")
            .bind(id)
            .bind(t)
            .execute(b.pool())
            .await
            .unwrap();
    }
    b.fechar().await;
    let b = Banco::abrir_cifrado(&p.arq("crm.db"), &chave)
        .await
        .unwrap();
    let gravadas: Vec<(i64, String)> =
        sqlx::query_as("SELECT pessoa_id, tag FROM pessoa_tag ORDER BY pessoa_id, tag")
            .fetch_all(b.pool())
            .await
            .unwrap();
    assert_eq!(
        gravadas,
        [
            (ids[0], JUNTO.to_string()),
            (ids[1], JUNTO.to_string()),
            (ids[2], "educa\u{e7}\u{e3}o".to_string()),
        ]
    );
    assert_eq!(com_etiqueta(&b, JUNTO).await, 2);
    assert_eq!(pessoa::juntar_etiquetas(&b).await.unwrap(), 0, "ja' feito");
    b.fechar().await;
}

#[tokio::test]
async fn um_principal_por_tipo_e_sem_marcar_o_primeiro_vira_o_principal() {
    let b = banco().await;
    let mut e = PessoaEntrada {
        contatos: vec![
            contato(TipoContato::Telefone, "(34) 99911-0000"),
            contato(TipoContato::Telefone, "(34) 99922-0000"),
            contato(TipoContato::Email, "a@exemplo.com.br"),
            contato(TipoContato::Email, "b@exemplo.com.br"),
        ],
        ..pf("Helena Prado")
    };
    e.contatos[1].principal = true;
    e.contatos[2].principal = true;
    e.contatos[3].principal = true;
    let g = pessoa::salvar(&b, None, e, &eu()).await.unwrap();
    let f = pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    let principais: Vec<&str> = f
        .contatos
        .iter()
        .filter(|c| c.principal)
        .map(|c| c.valor.as_str())
        .collect();
    assert_eq!(principais.len(), 2);
    assert!(principais.contains(&"(34) 99922-0000"));
    assert!(principais.contains(&"a@exemplo.com.br"));

    let g2 = pessoa::salvar(&b, None, com_fone("Ana Lima", "(34) 99933-0000"), &eu())
        .await
        .unwrap();
    let f2 = pessoa::ficha(&b, g2.id, tudo(), agora()).await.unwrap();
    assert!(
        f2.contatos[0].principal,
        "sem marcar, o primeiro vira o principal"
    );
}

#[tokio::test]
async fn endereco_parcial_fica_e_o_principal_enviado_e_respeitado() {
    let b = banco().await;
    let e = PessoaEntrada {
        enderecos: vec![
            Endereco::default(),
            Endereco {
                bairro: "Centro".into(),
                numero: "10".into(),
                ..Default::default()
            },
            Endereco {
                cep: "38400-100".into(),
                uf: "mg".into(),
                principal: true,
                ..Default::default()
            },
        ],
        ..pf("Helena Prado")
    };
    let g = pessoa::salvar(&b, None, e, &eu()).await.unwrap();
    let f = pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    assert_eq!(f.enderecos.len(), 2, "so' o totalmente vazio sai");
    assert!(f.enderecos[0].principal);
    assert_eq!(f.enderecos[0].cep, "38400100");
    assert_eq!(f.enderecos[0].uf, "MG");
    assert_eq!(f.enderecos[1].bairro, "Centro");
}

fn rua(logradouro: &str, numero: &str) -> Endereco {
    Endereco {
        logradouro: logradouro.into(),
        numero: numero.into(),
        cidade: "Uberaba".into(),
        uf: "MG".into(),
        ..Default::default()
    }
}

/// A ficha com os enderecos, e o id de cada um na ordem em que entraram.
async fn com_enderecos(b: &Banco, nome: &str, enderecos: Vec<Endereco>) -> (i64, Vec<Endereco>) {
    let e = PessoaEntrada {
        enderecos,
        ..pf(nome)
    };
    let id = pessoa::salvar(b, None, e, &eu()).await.unwrap().id;
    (id, enderecos_da(b, id).await)
}

async fn enderecos_da(b: &Banco, id: i64) -> Vec<Endereco> {
    let f = pessoa::ficha(b, id, tudo(), agora()).await.unwrap();
    f.enderecos
}

#[tokio::test]
async fn com_o_id_o_endereco_corrigido_e_o_mesmo() {
    let b = banco().await;
    let (id, antes) = com_enderecos(
        &b,
        "Helena Prado",
        vec![rua("Rua A", "1"), rua("Rua B", "2")],
    )
    .await;
    let ids: Vec<i64> = antes.iter().filter_map(|e| e.id).collect();
    assert_eq!(ids.len(), 2, "{antes:?}");
    let salvar = |enderecos: Vec<Endereco>, rev| {
        let e = PessoaEntrada {
            enderecos,
            rev,
            ..pf("Helena Prado")
        };
        let b = b.clone();
        async move { pessoa::salvar(&b, Some(id), e, &eu()).await.unwrap().rev }
    };
    // devolver como veio, com ou sem o id, nao muda nada
    let sem_id: Vec<Endereco> = (antes.iter().cloned())
        .map(|e| Endereco { id: None, ..e })
        .collect();
    assert_eq!(salvar(antes.clone(), 1).await, 1);
    assert_eq!(salvar(sem_id, 1).await, 1);
    assert_eq!(tipos_de_evento(&b, id).await, ["pessoa.cadastrada"]);
    // outra rua e outro numero; o novo, sem id, e' igual ao que o primeiro era
    let corrigido = Endereco {
        id: antes[0].id,
        ..rua("Avenida C", "30")
    };
    let rev = salvar(
        vec![rua("Rua A", "1"), antes[1].clone(), corrigido.clone()],
        1,
    )
    .await;
    assert_eq!(rev, 2);
    let depois = enderecos_da(&b, id).await;
    assert_eq!(depois.len(), 3);
    let do_id = |i: i64| depois.iter().find(|e| e.id == Some(i)).unwrap();
    assert_eq!(do_id(ids[0]).logradouro, "Avenida C");
    assert_eq!(do_id(ids[1]).logradouro, "Rua B");
}

#[tokio::test]
async fn o_id_de_outra_ficha_nao_toca_nela_e_o_repetido_vira_linha_nova() {
    let b = banco().await;
    let (outra, dela) = com_enderecos(&b, "Bruno Lima", vec![rua("Rua da outra", "7")]).await;
    let (id, meus) = com_enderecos(&b, "Helena Prado", vec![rua("Rua A", "1")]).await;
    let com = |e: &Endereco, r: &str| Endereco {
        id: e.id,
        ..rua(r, "9")
    };
    let fone = |id, valor| Contato {
        id,
        ..contato(TipoContato::Telefone, valor)
    };
    let e = PessoaEntrada {
        enderecos: vec![
            com(&dela[0], "Invasora"),
            com(&meus[0], "Primeira"),
            com(&meus[0], "Segunda"),
        ],
        contatos: vec![fone(None, "(34) 99999-0001")],
        rev: 1,
        ..pf("Helena Prado")
    };
    pessoa::salvar(&b, Some(id), e, &eu()).await.unwrap();
    assert_eq!(enderecos_da(&b, outra).await, dela);
    let ficou = enderecos_da(&b, id).await;
    let mut ruas: Vec<&str> = ficou.iter().map(|e| e.logradouro.as_str()).collect();
    ruas.sort_unstable();
    assert_eq!(ruas, ["Invasora", "Primeira", "Segunda"]);
    let primeira = ficou.iter().find(|e| e.logradouro == "Primeira").unwrap();
    assert_eq!(primeira.id, meus[0].id);

    // o contato com o id repetido tambem: os dois ficam
    let f = pessoa::ficha(&b, id, tudo(), agora()).await.unwrap();
    let gravado = Some(f.contatos[0].id);
    let e = PessoaEntrada {
        enderecos: ficou,
        contatos: vec![
            fone(gravado, "(34) 99999-0002"),
            fone(gravado, "(34) 99999-0003"),
        ],
        rev: 2,
        ..pf("Helena Prado")
    };
    pessoa::salvar(&b, Some(id), e, &eu()).await.unwrap();
    let f = pessoa::ficha(&b, id, tudo(), agora()).await.unwrap();
    let valores: Vec<&str> = f.contatos.iter().map(|c| c.valor.as_str()).collect();
    assert_eq!(valores, ["(34) 99999-0002", "(34) 99999-0003"]);
    assert_eq!(Some(f.contatos[0].id), gravado);
}

/// A tela aberta reconhece cada um pelo id: se o do que saiu voltasse em outro, ela mexeria no errado.
#[tokio::test]
async fn o_id_do_que_saiu_da_ficha_nao_volta_em_outro() {
    let b = banco().await;
    let com = |valor: &str, numero: &str, rev| PessoaEntrada {
        enderecos: vec![rua("Rua A", numero)],
        contatos: vec![contato(TipoContato::Telefone, valor)],
        rev,
        ..pf("Helena Prado")
    };
    let id = pessoa::salvar(&b, None, com("(34) 99999-0001", "1", 0), &eu())
        .await
        .unwrap()
        .id;
    let mut antes = (0, 0);
    for (valor, numero, rev) in [
        ("(34) 99999-0001", "1", 1),
        ("(34) 99999-0002", "2", 1),
        ("", "", 2),
        ("(34) 99999-0003", "3", 3),
    ] {
        let mut e = com(valor, numero, rev);
        if valor.is_empty() {
            (e.enderecos, e.contatos) = (vec![], vec![]);
        }
        pessoa::salvar(&b, Some(id), e, &eu()).await.unwrap();
        let f = pessoa::ficha(&b, id, tudo(), agora()).await.unwrap();
        if let (Some(c), Some(en)) = (f.contatos.first(), f.enderecos.first()) {
            let agora = (c.id, en.id.unwrap());
            assert!(
                agora.0 > antes.0 && agora.1 > antes.1,
                "{antes:?} {agora:?}"
            );
            antes = agora;
        }
    }
    // em outra ficha tambem nao: a mescla pode trazer a linha para esta
    let e = PessoaEntrada {
        enderecos: vec![],
        contatos: vec![],
        rev: 4,
        ..pf("Helena Prado")
    };
    pessoa::salvar(&b, Some(id), e, &eu()).await.unwrap();
    let (_, outra) = com_enderecos(&b, "Bruno Lima", vec![rua("Rua B", "9")]).await;
    assert!(outra[0].id.unwrap() > antes.1);
}

#[tokio::test]
async fn responsavel_tem_de_ser_usuario_ativo() {
    let b = banco().await;
    let ativo = b.criar_usuario_para_teste("ana", true).await.unwrap();
    let inativo = b.criar_usuario_para_teste("bia", false).await.unwrap();
    let e = PessoaEntrada {
        responsavel_id: Some(inativo),
        ..pf("Helena Prado")
    };
    assert_eq!(
        campos(pessoa::salvar(&b, None, e, &eu()).await),
        [("responsavel_id".into(), "pessoa.responsavel_invalido")]
    );
    let e = PessoaEntrada {
        responsavel_id: Some(999),
        ..pf("Helena Prado")
    };
    assert_eq!(
        campos(pessoa::salvar(&b, None, e, &eu()).await),
        [("responsavel_id".into(), "pessoa.responsavel_invalido")]
    );
    let e = PessoaEntrada {
        responsavel_id: Some(ativo),
        ..pf("Helena Prado")
    };
    pessoa::salvar(&b, None, e, &eu()).await.unwrap();
}

#[tokio::test]
async fn responsavel_que_saiu_nao_trava_a_edicao_do_resto_da_ficha() {
    let b = banco().await;
    let marina = usuario(&b, "marina", "Marina Souza").await;
    let outra = b.criar_usuario_para_teste("bia", false).await.unwrap();
    let e = PessoaEntrada {
        responsavel_id: Some(marina),
        ..pf("Helena Prado")
    };
    let g = pessoa::salvar(&b, None, e.clone(), &eu()).await.unwrap();
    crm360_core::usuario::alterar(
        &b,
        marina,
        crm360_tipos::acesso::AlteraUsuario {
            nome: "Marina Souza".into(),
            perfil: crm360_tipos::acesso::Perfil::Vendedor,
            ativo: false,
            email: None,
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    // mexer so' no nome: o responsavel gravado continua, mesmo inativo
    let g = pessoa::salvar(
        &b,
        Some(g.id),
        PessoaEntrada {
            nome: "Helena Prado Lima".into(),
            rev: g.rev,
            ..e.clone()
        },
        &eu(),
    )
    .await
    .unwrap();
    assert_eq!(g.rev, 2);
    // trocar para outro inativo continua reprovado
    let r = pessoa::salvar(
        &b,
        Some(g.id),
        PessoaEntrada {
            nome: "Helena Prado Lima".into(),
            responsavel_id: Some(outra),
            rev: g.rev,
            ..e
        },
        &eu(),
    )
    .await;
    assert_eq!(
        campos(r),
        [("responsavel_id".into(), "pessoa.responsavel_invalido")]
    );
}

#[tokio::test]
async fn vinculo_so_com_empresa_viva_e_aparece_dos_dois_lados() {
    let b = banco().await;
    let emp = pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            tipo: TipoPessoa::Juridica,
            documento: CNPJ.into(),
            ..pf("Prado Ltda")
        },
        &eu(),
    )
    .await
    .unwrap();
    let outra_pf = pessoa::salvar(&b, None, pf("Ana Lima"), &eu())
        .await
        .unwrap();
    let ruim = PessoaEntrada {
        vinculos: vec![VinculoEntrada {
            empresa_id: outra_pf.id,
            cargo: String::new(),
        }],
        ..pf("Helena Prado")
    };
    assert_eq!(
        campos(pessoa::salvar(&b, None, ruim, &eu()).await),
        [("vinculos.0.empresa_id".into(), "pessoa.empresa_invalida")]
    );

    let e = PessoaEntrada {
        vinculos: vec![VinculoEntrada {
            empresa_id: emp.id,
            cargo: "Compras".into(),
        }],
        ..pf("Helena Prado")
    };
    let p = pessoa::salvar(&b, None, e, &eu()).await.unwrap();
    let fp = pessoa::ficha(&b, p.id, tudo(), agora()).await.unwrap();
    assert_eq!(
        (fp.vinculos[0].outra_id, fp.vinculos[0].cargo.as_str()),
        (emp.id, "Compras")
    );
    let fe = pessoa::ficha(&b, emp.id, tudo(), agora()).await.unwrap();
    assert_eq!(fe.vinculos[0].outra_nome, "Helena Prado");

    pessoa::excluir(&b, p.id, p.rev, &eu()).await.unwrap();
    assert!(
        pessoa::ficha(&b, emp.id, tudo(), agora())
            .await
            .unwrap()
            .vinculos
            .is_empty(),
        "excluida some do outro lado"
    );
}

#[tokio::test]
async fn empresa_nao_tem_vinculo_de_empresa() {
    let b = banco().await;
    let emp = pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            tipo: TipoPessoa::Juridica,
            ..pf("Prado Ltda")
        },
        &eu(),
    )
    .await
    .unwrap();
    let e = PessoaEntrada {
        tipo: TipoPessoa::Juridica,
        vinculos: vec![VinculoEntrada {
            empresa_id: emp.id,
            cargo: String::new(),
        }],
        ..pf("Lima Ltda")
    };
    assert_eq!(
        campos(pessoa::salvar(&b, None, e, &eu()).await),
        [("vinculos".into(), "pessoa.vinculo_so_pf")]
    );
}

// ------------------------------------------------------------------ linha do tempo

#[tokio::test]
async fn cadastro_alteracao_e_estagio_viram_evento_sem_o_valor_do_dado_pessoal() {
    let b = banco().await;
    let g = pessoa::salvar(
        &b,
        None,
        PessoaEntrada {
            documento: CPF.into(),
            ..pf("Helena Prado")
        },
        &eu(),
    )
    .await
    .unwrap();
    let e = PessoaEntrada {
        documento: CPF_2.into(),
        estagio: Estagio::Cliente,
        rev: g.rev,
        ..pf("Helena Prado")
    };
    pessoa::salvar(&b, Some(g.id), e, &eu()).await.unwrap();
    let ev = pessoa::eventos(&b, g.id, None, 10).await.unwrap().itens;
    let tipos: Vec<&str> = ev.iter().rev().map(|e| e.tipo.as_str()).collect();
    assert_eq!(
        tipos,
        ["pessoa.cadastrada", "pessoa.alterada", "pessoa.estagio"]
    );
    let alterada = ev.iter().find(|e| e.tipo == "pessoa.alterada").unwrap();
    assert_eq!(
        alterada.dados["campos"],
        serde_json::json!(["documento", "estagio"])
    );
    let texto = alterada.dados.to_string();
    assert!(
        !texto.contains("52998224725") && !texto.contains("12345678909"),
        "{texto}"
    );
    let estagio = ev.iter().find(|e| e.tipo == "pessoa.estagio").unwrap();
    assert_eq!(
        estagio.dados,
        serde_json::json!({"de": "interessado", "para": "cliente"})
    );
}

#[tokio::test]
async fn gravar_sem_mudar_nada_nao_cria_evento_nem_revisao() {
    let b = banco().await;
    let g = pessoa::salvar(&b, None, com_fone("Helena Prado", "(34) 99999-0000"), &eu())
        .await
        .unwrap();
    let f = pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    let mut e = com_fone("Helena Prado", "(34) 99999-0000");
    e.contatos[0].id = Some(f.contatos[0].id);
    e.rev = g.rev;
    let g2 = pessoa::salvar(&b, Some(g.id), e, &eu()).await.unwrap();
    assert_eq!(g2.rev, g.rev);
    assert_eq!(tipos_de_evento(&b, g.id).await, ["pessoa.cadastrada"]);
}

#[tokio::test]
async fn evento_nao_se_altera_nem_se_apaga_no_banco() {
    let b = banco().await;
    let g = pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    let pool = b.pool();
    let up = sqlx::query("UPDATE evento SET tipo = 'outro' WHERE pessoa_id = ?")
        .bind(g.id)
        .execute(pool)
        .await;
    assert!(up.unwrap_err().to_string().contains("evento_nao_se_altera"));
    let del = sqlx::query("DELETE FROM evento WHERE pessoa_id = ?")
        .bind(g.id)
        .execute(pool)
        .await;
    assert!(del.unwrap_err().to_string().contains("evento_nao_se_apaga"));
    // a anonimizacao e' a unica alteracao aceita
    sqlx::query("UPDATE evento SET dados = '{}', anonimizado = 1 WHERE pessoa_id = ?")
        .bind(g.id)
        .execute(pool)
        .await
        .unwrap();
    let de_novo = sqlx::query("UPDATE evento SET dados = '{\"x\":1}' WHERE pessoa_id = ?")
        .bind(g.id)
        .execute(pool)
        .await;
    assert!(de_novo.is_err(), "anonimizado nao volta");
}

#[tokio::test]
async fn nota_vazia_reprova_e_nota_conta_como_contato() {
    let b = banco().await;
    let g = pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    assert_eq!(
        campos(pessoa::nota(&b, g.id, "  \n ", &eu()).await),
        [("texto".into(), "pessoa.nota_vazia")]
    );
    assert!(matches!(
        pessoa::nota(&b, 999, "oi", &eu()).await,
        Err(Erro::NaoEncontrado)
    ));
    let f = pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    assert_eq!(f.resumo.dias_sem_contato, None, "cadastro nao e' contato");
    pessoa::nota(&b, g.id, "Ligou pedindo proposta", &eu())
        .await
        .unwrap();
    let f = pessoa::ficha(&b, g.id, tudo(), OffsetDateTime::now_utc())
        .await
        .unwrap();
    assert_eq!(f.resumo.dias_sem_contato, Some(0));
    assert_eq!(f.eventos[0].tipo, "pessoa.nota");
    assert_eq!(f.eventos[0].dados["texto"], "Ligou pedindo proposta");
}

#[tokio::test]
async fn dias_sem_contato_contam_na_data_do_fuso_da_organizacao() {
    let b = banco().await; // fuso padrao: -03:00
    let g = pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    // 26/11 01:00 UTC = 25/11 22:00 em Brasilia
    b.registrar_nota_em_para_teste(g.id, "2026-11-26T01:00:00Z")
        .await
        .unwrap();
    let f = pessoa::ficha(&b, g.id, tudo(), datetime!(2026-11-26 12:00 UTC))
        .await
        .unwrap();
    assert_eq!(f.resumo.dias_sem_contato, Some(1), "em UTC dava 0");
}

async fn usuario(b: &Banco, login: &str, nome: &str) -> i64 {
    crm360_core::usuario::criar(
        b,
        crm360_tipos::acesso::NovoUsuario {
            login: login.into(),
            nome: nome.into(),
            perfil: crm360_tipos::acesso::Perfil::Vendedor,
            senha: "senha provisoria longa".into(),
            email: String::new(),
        },
        &eu(),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn o_evento_diz_o_nome_de_quem_fez_e_o_do_sistema_vem_vazio() {
    let b = banco().await;
    let marina = usuario(&b, "marina", "Marina Souza").await;
    let g = pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    pessoa::nota(&b, g.id, "Prefere contato a tarde", &Autor::usuario(marina))
        .await
        .unwrap();
    let p = pessoa::eventos(&b, g.id, None, 10).await.unwrap();
    assert_eq!(p.itens[0].tipo, "pessoa.nota");
    assert_eq!(p.itens[0].autor, "Marina Souza");
    assert_eq!(p.itens[1].tipo, "pessoa.cadastrada");
    assert_eq!(p.itens[1].autor, "", "o sistema nao tem nome");
}

#[tokio::test]
async fn a_ficha_traz_o_nome_do_responsavel_e_o_cursor_da_linha_do_tempo() {
    let b = banco().await;
    let marina = usuario(&b, "marina", "Marina Souza").await;
    let e = PessoaEntrada {
        responsavel_id: Some(marina),
        ..pf("Helena Prado")
    };
    let g = pessoa::salvar(&b, None, e, &eu()).await.unwrap();
    let f = pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    assert_eq!(f.responsavel_nome, "Marina Souza");
    assert_eq!(f.eventos.len(), 1);
    assert_eq!(
        f.eventos_proxima, None,
        "um evento so': nao ha mais antigos"
    );

    for i in 0..25 {
        pessoa::nota(&b, g.id, &format!("nota {i}"), &eu())
            .await
            .unwrap();
    }
    let f = pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    assert_eq!(f.eventos.len(), 20);
    let cursor = f.eventos_proxima.expect("ha mais antigos");
    assert_eq!(cursor, f.eventos[19].id);
    let resto = pessoa::eventos(&b, g.id, Some(cursor), 50).await.unwrap();
    assert_eq!(resto.itens.len(), 6, "5 notas e o cadastro");
    assert_eq!(resto.itens[5].tipo, "pessoa.cadastrada");

    let sem = pessoa::salvar(&b, None, pf("Maria Lima"), &eu())
        .await
        .unwrap();
    let f = pessoa::ficha(&b, sem.id, tudo(), agora()).await.unwrap();
    assert_eq!(f.responsavel_nome, "");
}

#[tokio::test]
async fn a_lista_traz_os_dias_sem_contato_no_fuso_da_organizacao() {
    let b = banco().await; // fuso padrao: -03:00
    let com = pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    let sem = pessoa::salvar(&b, None, pf("Maria Lima"), &eu())
        .await
        .unwrap();
    // 26/11 01:00 UTC = 25/11 22:00 em Brasilia; a nota mais nova e' a que vale
    b.registrar_nota_em_para_teste(com.id, "2026-11-20T15:00:00Z")
        .await
        .unwrap();
    b.registrar_nota_em_para_teste(com.id, "2026-11-26T01:00:00Z")
        .await
        .unwrap();
    let r = pessoa::listar(
        &b,
        &BuscaPessoas::default(),
        tudo(),
        datetime!(2026-11-26 12:00 UTC),
    )
    .await
    .unwrap();
    let achar = |id: i64| r.itens.iter().find(|p| p.id == id).unwrap().clone();
    assert_eq!(achar(com.id).dias_sem_contato, Some(1), "em UTC dava 0");
    assert_eq!(
        achar(com.id).ultimo_contato.as_deref(),
        Some("2026-11-26T01:00:00Z")
    );
    assert_eq!(
        achar(sem.id).dias_sem_contato,
        None,
        "cadastro nao e' contato"
    );
    assert_eq!(achar(sem.id).ultimo_contato, None);
}

#[tokio::test]
async fn linha_do_tempo_pagina_por_cursor_do_mais_novo_ao_mais_antigo() {
    let b = banco().await;
    let g = pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    for i in 0..5 {
        pessoa::nota(&b, g.id, &format!("nota {i}"), &eu())
            .await
            .unwrap();
    }
    let p1 = pessoa::eventos(&b, g.id, None, 4).await.unwrap();
    assert_eq!(p1.itens.len(), 4);
    assert_eq!(p1.itens[0].dados["texto"], "nota 4");
    let p2 = pessoa::eventos(&b, g.id, p1.proxima, 4).await.unwrap();
    assert_eq!(p2.itens.len(), 2);
    assert_eq!(p2.itens[1].tipo, "pessoa.cadastrada");
    assert_eq!(p2.proxima, None);
}

// ------------------------------------------------------------------ lista e busca

#[tokio::test]
async fn busca_por_nome_sem_acento_por_telefone_em_qualquer_grafia_e_por_documento() {
    let b = banco().await;
    let e = PessoaEntrada {
        documento: CPF.into(),
        ..com_fone("José Antônio Prado", "(34) 99999-0000")
    };
    let a = pessoa::salvar(&b, None, e, &eu()).await.unwrap();
    pessoa::salvar(&b, None, pf("Maria Lima"), &eu())
        .await
        .unwrap();
    for texto in [
        "jose antonio",
        "PRADO",
        "34 9999-0000",
        "+55 34 99999 0000",
        "529.982.247-25",
    ] {
        let busca = BuscaPessoas {
            texto: texto.into(),
            ..Default::default()
        };
        let r = pessoa::listar(&b, &busca, tudo(), agora()).await.unwrap();
        assert_eq!(
            r.itens.iter().map(|p| p.id).collect::<Vec<_>>(),
            [a.id],
            "{texto}"
        );
    }
    // sem o escape, "e%o" e "e_a" virariam curinga e achariam "jose antonio prado" e "maria lima"
    for curinga in ["e%o", "a_l", "%", "_"] {
        let busca = BuscaPessoas {
            texto: curinga.into(),
            ..Default::default()
        };
        assert!(
            pessoa::listar(&b, &busca, tudo(), agora())
                .await
                .unwrap()
                .itens
                .is_empty(),
            "{curinga}"
        );
    }
    let busca = BuscaPessoas {
        texto: "100%".into(),
        ..Default::default()
    };
    assert!(
        pessoa::listar(&b, &busca, tudo(), agora())
            .await
            .unwrap()
            .itens
            .is_empty(),
        "% nao e' curinga"
    );
}

#[tokio::test]
async fn lista_mascara_contato_e_filtra_por_estagio_e_etiqueta() {
    let b = banco().await;
    let e = PessoaEntrada {
        estagio: Estagio::Cliente,
        tags: vec!["vip".into()],
        ..com_fone("Helena Prado", "(34) 99999-0000")
    };
    let a = pessoa::salvar(&b, None, e, &eu()).await.unwrap();
    pessoa::salvar(&b, None, pf("Maria Lima"), &eu())
        .await
        .unwrap();
    let r = pessoa::listar(
        &b,
        &BuscaPessoas {
            estagio: Some(Estagio::Cliente),
            ..Default::default()
        },
        Visao { ver_pii: false },
        agora(),
    )
    .await
    .unwrap();
    assert_eq!(r.itens.len(), 1);
    assert_eq!(r.itens[0].id, a.id);
    assert!(r.itens[0].telefone.contains('*'), "{}", r.itens[0].telefone);
    let r = pessoa::listar(
        &b,
        &BuscaPessoas {
            tag: Some("VIP".into()),
            ..Default::default()
        },
        tudo(),
        agora(),
    )
    .await
    .unwrap();
    assert_eq!(r.itens[0].telefone, "(34) 99999-0000");
}

#[tokio::test]
async fn lista_pagina_por_cursor() {
    let b = banco().await;
    for i in 0..5 {
        pessoa::salvar(&b, None, pf(&format!("Pessoa {i}")), &eu())
            .await
            .unwrap();
    }
    let p1 = pessoa::listar(
        &b,
        &BuscaPessoas {
            limite: 3,
            ..Default::default()
        },
        tudo(),
        agora(),
    )
    .await
    .unwrap();
    assert_eq!(p1.itens.len(), 3);
    let p2 = pessoa::listar(
        &b,
        &BuscaPessoas {
            limite: 3,
            antes_de: p1.proxima,
            ..Default::default()
        },
        tudo(),
        agora(),
    )
    .await
    .unwrap();
    assert_eq!(p2.itens.len(), 2);
    assert_eq!(p2.proxima, None);
    let mut todos: Vec<i64> = p1.itens.iter().chain(&p2.itens).map(|p| p.id).collect();
    todos.dedup();
    assert_eq!(todos.len(), 5);
}

// ------------------------------------------------------------------ recortes para a edicao e os filtros

#[tokio::test]
async fn a_linha_do_tempo_recorta_por_grupo_com_contagem_e_cursor() {
    let b = banco().await;
    let g = pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    for t in ["nota a", "nota b", "nota c"] {
        pessoa::nota(&b, g.id, t, &eu()).await.unwrap();
    }
    let g = pessoa::salvar(
        &b,
        Some(g.id),
        PessoaEntrada {
            rev: g.rev,
            ..pf("Helena Prado Lima")
        },
        &eu(),
    )
    .await
    .unwrap();
    // mudar o estagio grava a alteracao e a mudanca de estagio: 2 eventos
    pessoa::salvar(
        &b,
        Some(g.id),
        PessoaEntrada {
            rev: g.rev,
            estagio: Estagio::Cliente,
            ..pf("Helena Prado Lima")
        },
        &eu(),
    )
    .await
    .unwrap();

    let f = pessoa::ficha(&b, g.id, tudo(), agora()).await.unwrap();
    assert_eq!(f.resumo.eventos, 7);
    assert_eq!(f.resumo.notas, 3);
    assert_eq!(f.resumo.mudancas, 4);

    let n1 = pessoa::eventos_do_grupo(
        &b,
        g.id,
        Some(GrupoEvento::Notas),
        None,
        2,
        pessoa::Visao { ver_pii: true },
    )
    .await
    .unwrap();
    let textos: Vec<&str> = n1
        .itens
        .iter()
        .map(|e| e.dados["texto"].as_str().unwrap())
        .collect();
    assert_eq!(textos, ["nota c", "nota b"]);
    let n2 = pessoa::eventos_do_grupo(
        &b,
        g.id,
        Some(GrupoEvento::Notas),
        n1.proxima,
        2,
        pessoa::Visao { ver_pii: true },
    )
    .await
    .unwrap();
    assert_eq!(n2.itens.len(), 1);
    assert_eq!(n2.itens[0].dados["texto"], "nota a");
    assert_eq!(n2.proxima, None, "a ultima nota encerra o cursor");

    let m = pessoa::eventos_do_grupo(
        &b,
        g.id,
        Some(GrupoEvento::Mudancas),
        None,
        50,
        pessoa::Visao { ver_pii: true },
    )
    .await
    .unwrap();
    let tipos: Vec<&str> = m.itens.iter().map(|e| e.tipo.as_str()).collect();
    assert_eq!(
        tipos,
        [
            "pessoa.estagio",
            "pessoa.alterada",
            "pessoa.alterada",
            "pessoa.cadastrada"
        ]
    );
    let tudo_ = pessoa::eventos_do_grupo(&b, g.id, None, None, 50, pessoa::Visao { ver_pii: true })
        .await
        .unwrap();
    assert_eq!(tudo_.itens.len(), 7);
}

#[tokio::test]
async fn as_etiquetas_contam_so_fichas_vivas_da_mais_usada_para_a_menos() {
    let b = banco().await;
    let com = |nome: &str, tags: &[&str]| PessoaEntrada {
        tags: tags.iter().map(|t| t.to_string()).collect(),
        ..pf(nome)
    };
    pessoa::salvar(&b, None, com("Ana", &["vip", "atacado"]), &eu())
        .await
        .unwrap();
    pessoa::salvar(&b, None, com("Bia", &["VIP"]), &eu())
        .await
        .unwrap();
    pessoa::salvar(&b, None, com("Caio", &["bairro"]), &eu())
        .await
        .unwrap();
    let excluida = pessoa::salvar(&b, None, com("Davi", &["atacado", "zeta"]), &eu())
        .await
        .unwrap();
    pessoa::excluir(&b, excluida.id, excluida.rev, &eu())
        .await
        .unwrap();
    let e: Vec<(String, i64)> = pessoa::etiquetas(&b)
        .await
        .unwrap()
        .into_iter()
        .map(|e| (e.nome, e.pessoas))
        .collect();
    assert_eq!(
        e,
        [
            ("vip".to_string(), 2),
            ("atacado".to_string(), 1),
            ("bairro".to_string(), 1)
        ],
        "zeta so' esta na ficha excluida; empate em ordem alfabetica"
    );
}

#[tokio::test]
async fn a_lista_filtra_por_tipo_para_achar_a_empresa_do_vinculo() {
    let b = banco().await;
    let pj = PessoaEntrada {
        tipo: TipoPessoa::Juridica,
        ..pf("Padaria Prado")
    };
    let empresa = pessoa::salvar(&b, None, pj, &eu()).await.unwrap();
    pessoa::salvar(&b, None, pf("Helena Prado"), &eu())
        .await
        .unwrap();
    let busca = BuscaPessoas {
        texto: "prado".into(),
        tipo: Some(TipoPessoa::Juridica),
        ..Default::default()
    };
    let r = pessoa::listar(&b, &busca, tudo(), agora()).await.unwrap();
    assert_eq!(
        r.itens.iter().map(|p| p.id).collect::<Vec<_>>(),
        [empresa.id]
    );
    let busca = BuscaPessoas {
        tipo: Some(TipoPessoa::Fisica),
        ..Default::default()
    };
    let r = pessoa::listar(&b, &busca, tudo(), agora()).await.unwrap();
    assert_eq!(r.itens.len(), 1);
    assert_eq!(r.itens[0].nome, "Helena Prado");
}

#[tokio::test]
async fn responsaveis_sao_os_usuarios_ativos_em_ordem_de_nome() {
    let b = banco().await;
    let zeca = usuario(&b, "zeca", "Zeca Alves").await;
    let marina = usuario(&b, "marina", "Marina Souza").await;
    let saiu = usuario(&b, "saiu", "Ana Saiu").await;
    crm360_core::usuario::alterar(
        &b,
        saiu,
        crm360_tipos::acesso::AlteraUsuario {
            nome: "Ana Saiu".into(),
            perfil: crm360_tipos::acesso::Perfil::Vendedor,
            ativo: false,
            email: None,
            rev: 1,
        },
        &eu(),
    )
    .await
    .unwrap();
    let r: Vec<(i64, String)> = crm360_core::usuario::responsaveis(&b)
        .await
        .unwrap()
        .into_iter()
        .map(|r| (r.id, r.nome))
        .collect();
    assert_eq!(
        r,
        [
            (marina, "Marina Souza".to_string()),
            (zeca, "Zeca Alves".to_string())
        ]
    );
}
