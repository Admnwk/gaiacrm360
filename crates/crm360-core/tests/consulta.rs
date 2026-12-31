// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Consulta de CNPJ e CEP: o pedido conferido, a leitura de cada servico, a decisao, a memoria local e a
//! configuracao. A rede e' da borda e nao entra aqui: as respostas tem o formato que os servicos devolveram de
//! verdade (o quadro de socios trocado por nomes de exemplo).

use crm360_core::banco::Banco;
use crm360_core::consulta::{
    self, decidir, ler, razao_sem_cpf, Assunto, Leitura, Pergunta, Preparo, Provedor, Resposta,
    CAMPO_MAX, CEP_DE_TESTE, CNPJ_DE_TESTE,
};
use crm360_core::erro::Erro;
use crm360_core::evento::Autor;
use crm360_core::pais::{Brasil, RegrasDoPais};
use crm360_core::titular::{self};
use crm360_core::{pessoa, tempo};
use crm360_tipos::consulta::{ConfigConsulta, EmpresaConsultada, EnderecoConsultado, Situacao};
use crm360_tipos::pessoa::{PessoaEntrada, TipoPessoa};
use crm360_tipos::titular::{CanalPedido, NovoPedido, PedidoAnonimizacao, TipoPedido};
use serde_json::{json, Value};
use time::macros::datetime;
use time::{Duration, OffsetDateTime};

/// 28/11/2026 12h em Brasilia.
const AGORA: OffsetDateTime = datetime!(2026-11-28 15:00:00 UTC);
/// CNPJ alfanumerico do exemplo da Receita: o formato vale e a empresa nao existe.
const ALFA: &str = "12ABC34501DE35";

/// Grava com a revisao de agora (os testes de revisao velha estao em `configuracao.rs`).
async fn salvar_config(
    b: &Banco,
    c: &ConfigConsulta,
    autor: &Autor,
) -> Result<ConfigConsulta, Erro> {
    let rev = consulta::config(b).await.map_or(0, |g| g.rev);
    consulta::salvar_config(b, &ConfigConsulta { rev, ..c.clone() }, autor).await
}

async fn banco() -> Banco {
    Banco::em_memoria().await.expect("banco em memoria")
}

fn eu() -> Autor {
    Autor::sistema()
}

async fn ligar(b: &Banco) {
    let c = ConfigConsulta {
        ativa: true,
        ..Default::default()
    };
    salvar_config(b, &c, &eu()).await.unwrap();
}

fn resposta(status: u16, corpo: Value) -> Resposta {
    Resposta {
        status,
        corpo: Some(corpo),
    }
}

fn pergunta_cnpj(chave: &str) -> Pergunta {
    Pergunta {
        assunto: Assunto::Cnpj,
        chave: chave.into(),
        uf: None,
        provedores: vec![Provedor::BrasilApiCnpj, Provedor::OpenCnpj],
    }
}

fn pergunta_cep(chave: &str, uf: &'static str) -> Pergunta {
    Pergunta {
        assunto: Assunto::Cep,
        chave: chave.into(),
        uf: Some(uf),
        provedores: vec![Provedor::ViaCep, Provedor::BrasilApiCep],
    }
}

/// A resposta da BrasilAPI para o CNPJ do Testar (28/11/2026), so' com os campos lidos e um socio de exemplo.
fn brasilapi_cnpj() -> Value {
    json!({
        "uf": "DF", "cep": "70040912", "cnpj": CNPJ_DE_TESTE, "email": "", "porte": "DEMAIS",
        "bairro": "ASA NORTE", "numero": "SN", "municipio": "BRASILIA",
        "logradouro": "SAUN QUADRA 5 BLOCO B TORRE I, II, III",
        "complemento": "ANDAR T I SL S101 A S1602",
        "razao_social": "BANCO DO BRASIL SA", "nome_fantasia": "DIRECAO GERAL",
        "natureza_juridica": "Sociedade de Economia Mista", "codigo_natureza_juridica": 2038,
        "descricao_situacao_cadastral": "ATIVA", "situacao_cadastral": 2,
        "descricao_tipo_de_logradouro": "QUADRA", "data_inicio_atividade": "1966-08-01",
        "ddd_telefone_1": "6134939002",
        "qsa": [{"nome_socio": "SOCIA DE EXEMPLO", "cnpj_cpf_do_socio": "***982247**",
                 "qualificacao_socio": "Diretor"}]
    })
}

/// A resposta do OpenCNPJ para o mesmo CNPJ (28/11/2026), com o complemento como veio (espacos repetidos).
fn opencnpj() -> Value {
    json!({
        "cnpj": CNPJ_DE_TESTE, "razao_social": "BANCO DO BRASIL SA", "nome_fantasia": "DIRECAO GERAL",
        "situacao_cadastral": "Ativa", "data_inicio_atividade": "1966-08-01",
        "codigo_natureza_juridica": "2038", "natureza_juridica": "Sociedade de Economia Mista",
        "tipo_logradouro": "QUADRA", "logradouro": "SAUN QUADRA 5 BLOCO B TORRE I, II, III", "numero": "SN",
        "complemento": "ANDAR T I SL S101 A S1602       T II SL C101", "bairro": "ASA NORTE",
        "cep": "70040912", "uf": "DF", "municipio": "BRASILIA",
        "QSA": [{"nome_socio": "SOCIA DE EXEMPLO", "cnpj_cpf_socio": "***982247**"}]
    })
}

/// A resposta do ViaCEP para o CEP do Testar (28/11/2026).
fn viacep() -> Value {
    json!({
        "cep": "01001-000", "logradouro": "Praça da Sé", "complemento": "lado ímpar", "unidade": "",
        "bairro": "Sé", "localidade": "São Paulo", "uf": "SP", "estado": "São Paulo", "ibge": "3550308"
    })
}

/// A resposta da BrasilAPI para o mesmo CEP (28/11/2026).
fn brasilapi_cep() -> Value {
    json!({
        "cep": "01001000", "state": "SP", "city": "São Paulo", "neighborhood": "Sé", "street": "Praça da Sé",
        "service": "open-cep"
    })
}

/// O 404 da BrasilAPI de CEP: o mesmo para CEP que nao existe e para servicos fora do ar (28/11/2026).
fn brasilapi_cep_404() -> Value {
    json!({"name": "CepPromiseError", "message": "Todos os serviços de CEP retornaram erro.",
           "type": "service_error", "errors": []})
}

fn empresa(l: Leitura) -> EmpresaConsultada {
    match l {
        Leitura::Empresa(e) => e,
        outra => panic!("esperava empresa, veio {outra:?}"),
    }
}

fn endereco(l: Leitura) -> EnderecoConsultado {
    match l {
        Leitura::Endereco(e) => e,
        outra => panic!("esperava endereco, veio {outra:?}"),
    }
}

fn campo<T: std::fmt::Debug>(r: Result<T, Erro>) -> (String, &'static str) {
    match r {
        Err(Erro::Campos(v)) if v.len() == 1 => (v[0].campo.clone(), v[0].codigo),
        outro => panic!("esperava um campo, veio {outro:?}"),
    }
}

fn conflito<T: std::fmt::Debug>(r: Result<T, Erro>) -> &'static str {
    match r {
        Err(Erro::Conflito(c)) => c,
        outro => panic!("esperava conflito, veio {outro:?}"),
    }
}

// ------------------------------------------------------------------ o pedido

#[test]
fn so_cnpj_valido_sai_e_cpf_nunca() {
    assert_eq!(
        consulta::chave_cnpj("00.000.000/0001-91").unwrap(),
        CNPJ_DE_TESTE
    );
    assert_eq!(consulta::chave_cnpj("12.abc.345/01de-35").unwrap(), ALFA);
    assert_eq!(
        campo(consulta::chave_cnpj("00000000000192")),
        ("documento".into(), "pessoa.cnpj_invalido")
    );
    assert_eq!(
        campo(consulta::chave_cnpj("529.982.247-25")),
        ("documento".into(), "consulta.so_cnpj")
    );
    assert_eq!(campo(consulta::chave_cnpj("")).1, "pessoa.cnpj_invalido");
}

#[test]
fn o_cep_tem_de_estar_na_faixa_de_um_estado() {
    let p = Brasil;
    assert_eq!(p.uf_do_cep("01001000"), Some("SP"));
    assert_eq!(p.uf_do_cep("00100000"), None, "abaixo da primeira faixa");
    assert_eq!(p.uf_do_cep("99999999"), Some("RS"));
    // o Distrito Federal e Goias se alternam
    assert_eq!(p.uf_do_cep("72799999"), Some("DF"));
    assert_eq!(p.uf_do_cep("72800000"), Some("GO"));
    assert_eq!(p.uf_do_cep("73000000"), Some("DF"));
    assert_eq!(p.uf_do_cep("73700000"), Some("GO"));
    assert_eq!(p.uf_do_cep("68900000"), Some("AP"));
    assert_eq!(p.uf_do_cep("69300000"), Some("RR"));
    assert_eq!(p.uf_do_cep("0100100"), None);
    assert_eq!(p.uf_do_cep("0100100a"), None);
}

#[tokio::test]
async fn o_cep_conferido_e_so_digitos_com_o_estado_da_faixa() {
    let b = banco().await;
    assert_eq!(
        consulta::chave_cep(&b, "01001-000").unwrap(),
        ("01001000".into(), "SP")
    );
    assert_eq!(
        campo(consulta::chave_cep(&b, "00100-000")),
        ("cep".into(), "consulta.cep_invalido")
    );
    assert_eq!(
        campo(consulta::chave_cep(&b, "0100-100")),
        ("cep".into(), "consulta.cep_invalido")
    );
}

#[tokio::test]
async fn nasce_desligada_e_nada_e_perguntado() {
    let b = banco().await;
    assert!(!consulta::config(&b).await.unwrap().ativa);
    assert!(!consulta::estado(&b).await.unwrap().ativa);
    assert_eq!(
        conflito(consulta::preparar_cnpj(&b, CNPJ_DE_TESTE, AGORA).await),
        "consulta.desligada"
    );
    assert_eq!(
        conflito(consulta::preparar_cep(&b, CEP_DE_TESTE, AGORA).await),
        "consulta.desligada"
    );
    // o documento errado e' apontado antes, mesmo desligada
    assert_eq!(
        campo(consulta::preparar_cnpj(&b, "52998224725", AGORA).await).1,
        "consulta.so_cnpj"
    );
}

#[tokio::test]
async fn ligada_pergunta_aos_servicos_na_ordem_da_configuracao() {
    let b = banco().await;
    let c = ConfigConsulta {
        ativa: true,
        cnpj: vec!["opencnpj".into(), "brasilapi".into(), "opencnpj".into()],
        cep: vec!["brasilapi".into()],
        rev: 0,
    };
    let gravada = salvar_config(&b, &c, &eu()).await.unwrap();
    assert_eq!(gravada.cnpj, vec!["opencnpj", "brasilapi"], "sem repetir");
    let Preparo::Perguntar(p) = consulta::preparar_cnpj(&b, "00.000.000/0001-91", AGORA)
        .await
        .unwrap()
    else {
        panic!("sem memoria, pergunta");
    };
    assert_eq!(p.chave, CNPJ_DE_TESTE);
    assert_eq!(
        p.provedores,
        vec![Provedor::OpenCnpj, Provedor::BrasilApiCnpj]
    );
    let Preparo::Perguntar(p) = consulta::preparar_cep(&b, "01001-000", AGORA)
        .await
        .unwrap()
    else {
        panic!("sem memoria, pergunta");
    };
    assert_eq!((p.chave.as_str(), p.uf), ("01001000", Some("SP")));
    assert_eq!(p.provedores, vec![Provedor::BrasilApiCep]);
}

#[test]
fn o_endereco_de_cada_servico_e_fixo_e_leva_so_a_chave() {
    assert_eq!(
        Provedor::BrasilApiCnpj.endereco(ALFA),
        "https://brasilapi.com.br/api/cnpj/v1/12ABC34501DE35"
    );
    assert_eq!(
        Provedor::OpenCnpj.endereco(CNPJ_DE_TESTE),
        "https://api.opencnpj.org/00000000000191"
    );
    assert_eq!(
        Provedor::ViaCep.endereco("01001000"),
        "https://viacep.com.br/ws/01001000/json/"
    );
    assert_eq!(
        Provedor::BrasilApiCep.endereco("01001000"),
        "https://brasilapi.com.br/api/cep/v2/01001000"
    );
    assert_eq!(
        Provedor::de(Assunto::Cep, "opencnpj"),
        None,
        "servico de outro assunto"
    );
    assert_eq!(consulta::provedores().len(), 4);
}

// ------------------------------------------------------------------ configuracao

#[tokio::test]
async fn servico_desconhecido_e_ligada_sem_servico_sao_recusados_e_a_mudanca_vai_para_a_trilha() {
    let b = banco().await;
    let c = ConfigConsulta {
        ativa: false,
        cnpj: vec!["receitaws".into()],
        cep: vec!["viacep".into()],
        rev: 0,
    };
    assert_eq!(
        campo(salvar_config(&b, &c, &eu()).await),
        ("cnpj".into(), "consulta.provedor_desconhecido")
    );
    let c = ConfigConsulta {
        ativa: true,
        cnpj: vec!["brasilapi".into()],
        cep: vec![],
        rev: 0,
    };
    assert_eq!(
        campo(salvar_config(&b, &c, &eu()).await),
        ("cep".into(), "consulta.sem_provedor")
    );
    // desligada pode ficar sem servico
    let c = ConfigConsulta {
        ativa: false,
        cnpj: vec![],
        cep: vec![],
        rev: 0,
    };
    salvar_config(&b, &c, &eu()).await.unwrap();
    ligar(&b).await;
    let g = consulta::config(&b).await.unwrap();
    assert_eq!(
        g,
        ConfigConsulta {
            ativa: true,
            rev: g.rev,
            ..Default::default()
        }
    );
    let dados: Vec<String> = sqlx::query_scalar(
        "SELECT dados FROM evento WHERE tipo = 'consulta.configurada' ORDER BY id",
    )
    .fetch_all(b.pool())
    .await
    .unwrap();
    assert_eq!(dados.len(), 2);
    let ultimo: Value = serde_json::from_str(&dados[1]).unwrap();
    assert_eq!(
        ultimo,
        json!({"ativa": true, "cnpj": ["brasilapi", "opencnpj"], "cep": ["viacep", "brasilapi"]})
    );
}

#[tokio::test]
async fn o_testar_usa_o_cnpj_e_o_cep_publicos_mesmo_desligada() {
    let b = banco().await;
    let (cnpj, cep) = consulta::perguntas_do_teste(&b).await.unwrap();
    assert_eq!(cnpj.chave, CNPJ_DE_TESTE);
    assert_eq!(
        cnpj.provedores,
        vec![Provedor::BrasilApiCnpj, Provedor::OpenCnpj]
    );
    assert_eq!((cep.chave.as_str(), cep.uf), (CEP_DE_TESTE, Some("SP")));
    let c = ConfigConsulta {
        ativa: false,
        cnpj: vec![],
        cep: vec!["viacep".into()],
        rev: 0,
    };
    salvar_config(&b, &c, &eu()).await.unwrap();
    assert_eq!(
        conflito(consulta::perguntas_do_teste(&b).await),
        "consulta.sem_provedor"
    );
}

// ------------------------------------------------------------------ a leitura

#[test]
fn a_empresa_da_brasilapi_vem_sem_o_quadro_de_socios() {
    let e = empresa(ler(
        Provedor::BrasilApiCnpj,
        Some(&resposta(200, brasilapi_cnpj())),
        &pergunta_cnpj(CNPJ_DE_TESTE),
    ));
    assert_eq!(
        e,
        EmpresaConsultada {
            cnpj: CNPJ_DE_TESTE.into(),
            razao_social: "BANCO DO BRASIL SA".into(),
            fantasia: "DIRECAO GERAL".into(),
            situacao_cadastral: "ATIVA".into(),
            abertura: "1966-08-01".into(),
            natureza: "Sociedade de Economia Mista".into(),
            endereco: EnderecoConsultado {
                cep: "70040912".into(),
                // o nome ja' traz o tipo: nao repete
                logradouro: "SAUN QUADRA 5 BLOCO B TORRE I, II, III".into(),
                numero: "SN".into(),
                complemento: "ANDAR T I SL S101 A S1602".into(),
                bairro: "ASA NORTE".into(),
                cidade: "BRASILIA".into(),
                uf: "DF".into(),
            },
        }
    );
    let texto = serde_json::to_string(&e).unwrap();
    assert!(!texto.contains("SOCIA"), "{texto}");
    assert!(!texto.contains("982247"), "{texto}");
}

#[test]
fn a_empresa_do_opencnpj_vem_com_espacos_simples_e_situacao_em_maiuscula() {
    let e = empresa(ler(
        Provedor::OpenCnpj,
        Some(&resposta(200, opencnpj())),
        &pergunta_cnpj(CNPJ_DE_TESTE),
    ));
    assert_eq!(e.situacao_cadastral, "ATIVA");
    assert_eq!(
        e.endereco.complemento,
        "ANDAR T I SL S101 A S1602 T II SL C101"
    );
    assert_eq!(
        e.endereco.logradouro,
        "SAUN QUADRA 5 BLOCO B TORRE I, II, III"
    );
    assert!(!serde_json::to_string(&e).unwrap().contains("SOCIA"));
}

#[test]
fn o_tipo_do_logradouro_vai_na_frente_quando_o_nome_nao_traz() {
    let mut v = brasilapi_cnpj();
    v["descricao_tipo_de_logradouro"] = json!("AVENIDA");
    v["logradouro"] = json!("PAULISTA");
    let e = empresa(ler(
        Provedor::BrasilApiCnpj,
        Some(&resposta(200, v)),
        &pergunta_cnpj(CNPJ_DE_TESTE),
    ));
    assert_eq!(e.endereco.logradouro, "AVENIDA PAULISTA");
}

#[test]
fn o_empresario_individual_sai_sem_o_cpf_do_fim_da_razao() {
    assert_eq!(
        razao_sem_cpf("MARIA EXEMPLO 52998224725", "2135"),
        "MARIA EXEMPLO"
    );
    assert_eq!(
        razao_sem_cpf("MARIA EXEMPLO 52998224725", "213-5"),
        "MARIA EXEMPLO"
    );
    // outra natureza fica como veio, mesmo terminando em digitos
    assert_eq!(
        razao_sem_cpf("CONDOMINIO 12345678901", "3085"),
        "CONDOMINIO 12345678901"
    );
    // so' 11 digitos no fim
    assert_eq!(
        razao_sem_cpf("MARIA 1234567890", "2135"),
        "MARIA 1234567890"
    );
    let mut v = brasilapi_cnpj();
    v["cnpj"] = json!(ALFA);
    v["razao_social"] = json!("MARIA EXEMPLO 52998224725");
    v["codigo_natureza_juridica"] = json!(2135);
    let e = empresa(ler(
        Provedor::BrasilApiCnpj,
        Some(&resposta(200, v)),
        &pergunta_cnpj(ALFA),
    ));
    assert_eq!(e.razao_social, "MARIA EXEMPLO");
    assert!(!serde_json::to_string(&e).unwrap().contains("52998224725"));
}

#[test]
fn resposta_de_outro_cnpj_ou_sem_razao_nao_vale() {
    let p = pergunta_cnpj(ALFA);
    assert_eq!(
        ler(
            Provedor::BrasilApiCnpj,
            Some(&resposta(200, brasilapi_cnpj())),
            &p
        ),
        Leitura::Caiu
    );
    let mut v = brasilapi_cnpj();
    v["razao_social"] = json!("   ");
    assert_eq!(
        ler(
            Provedor::BrasilApiCnpj,
            Some(&resposta(200, v)),
            &pergunta_cnpj(CNPJ_DE_TESTE)
        ),
        Leitura::Caiu
    );
    assert_eq!(
        ler(Provedor::OpenCnpj, Some(&resposta(200, json!([1, 2]))), &p),
        Leitura::Caiu
    );
}

#[test]
fn so_o_nao_existe_com_certeza_conta_como_nao_existe() {
    let p = pergunta_cnpj(ALFA);
    let nao = json!({"message": "CNPJ 12.ABC.345/01DE-35 não encontrado.", "type": "not_found",
                     "name": "NotFoundError"});
    assert_eq!(
        ler(Provedor::BrasilApiCnpj, Some(&resposta(404, nao)), &p),
        Leitura::NaoExiste
    );
    assert_eq!(
        ler(Provedor::BrasilApiCnpj, Some(&resposta(404, json!({}))), &p),
        Leitura::Caiu,
        "404 sem o tipo nao prova nada"
    );
    assert_eq!(
        ler(
            Provedor::OpenCnpj,
            Some(&Resposta {
                status: 404,
                corpo: None
            }),
            &p
        ),
        Leitura::NaoExiste
    );
    let c = pergunta_cep("01001999", "SP");
    assert_eq!(
        ler(
            Provedor::BrasilApiCep,
            Some(&resposta(404, brasilapi_cep_404())),
            &c
        ),
        Leitura::Caiu,
        "o 404 de CEP da BrasilAPI vem igual para fora do ar"
    );
    for erro in [json!({"erro": "true"}), json!({"erro": true})] {
        assert_eq!(
            ler(Provedor::ViaCep, Some(&resposta(200, erro)), &c),
            Leitura::NaoExiste
        );
    }
}

#[test]
fn limite_fora_do_ar_e_resposta_estranha() {
    let p = pergunta_cnpj(CNPJ_DE_TESTE);
    for prov in [Provedor::BrasilApiCnpj, Provedor::OpenCnpj] {
        assert_eq!(
            ler(prov, Some(&resposta(429, json!({}))), &p),
            Leitura::Limite
        );
        assert_eq!(
            ler(prov, Some(&resposta(500, json!({}))), &p),
            Leitura::Caiu
        );
        assert_eq!(
            ler(prov, Some(&resposta(400, json!({}))), &p),
            Leitura::Caiu
        );
        assert_eq!(
            ler(prov, Some(&resposta(301, json!({}))), &p),
            Leitura::Caiu
        );
        assert_eq!(ler(prov, None, &p), Leitura::Caiu, "nao respondeu");
        assert_eq!(
            ler(
                prov,
                Some(&Resposta {
                    status: 200,
                    corpo: None
                }),
                &p
            ),
            Leitura::Caiu,
            "corpo grande demais ou que nao e' JSON"
        );
    }
    let c = pergunta_cep(CEP_DE_TESTE, "SP");
    assert_eq!(
        ler(Provedor::ViaCep, Some(&resposta(429, json!({}))), &c),
        Leitura::Limite
    );
    assert_eq!(
        ler(Provedor::ViaCep, Some(&resposta(400, json!({}))), &c),
        Leitura::Caiu
    );
}

#[test]
fn o_endereco_do_viacep_e_da_brasilapi() {
    let c = pergunta_cep(CEP_DE_TESTE, "SP");
    let e = endereco(ler(Provedor::ViaCep, Some(&resposta(200, viacep())), &c));
    assert_eq!(
        e,
        EnderecoConsultado {
            cep: "01001000".into(),
            logradouro: "Praça da Sé".into(),
            numero: String::new(),
            complemento: "lado ímpar".into(),
            bairro: "Sé".into(),
            cidade: "São Paulo".into(),
            uf: "SP".into(),
        }
    );
    let e = endereco(ler(
        Provedor::BrasilApiCep,
        Some(&resposta(200, brasilapi_cep())),
        &c,
    ));
    assert_eq!(
        (
            e.logradouro.as_str(),
            e.bairro.as_str(),
            e.cidade.as_str(),
            e.uf.as_str()
        ),
        ("Praça da Sé", "Sé", "São Paulo", "SP")
    );
}

#[test]
fn endereco_de_outro_estado_ou_de_outro_cep_nao_vale() {
    let mut v = viacep();
    v["uf"] = json!("PR");
    assert_eq!(
        ler(
            Provedor::ViaCep,
            Some(&resposta(200, v)),
            &pergunta_cep(CEP_DE_TESTE, "SP")
        ),
        Leitura::Caiu,
        "o servico disse PR e a faixa e' de SP"
    );
    assert_eq!(
        ler(
            Provedor::ViaCep,
            Some(&resposta(200, viacep())),
            &pergunta_cep("01001001", "SP")
        ),
        Leitura::Caiu
    );
    let mut v = viacep();
    v["localidade"] = json!("");
    assert_eq!(
        ler(
            Provedor::ViaCep,
            Some(&resposta(200, v)),
            &pergunta_cep(CEP_DE_TESTE, "SP")
        ),
        Leitura::Caiu
    );
}

#[test]
fn texto_de_fora_entra_sem_controle_e_com_tamanho_maximo() {
    let c = pergunta_cep(CEP_DE_TESTE, "SP");
    let mut v = viacep();
    v["logradouro"] = json!("Rua\u{0}\u{1b}[31m  Um\n\tDois");
    v["bairro"] = json!("x".repeat(CAMPO_MAX + 50));
    v["complemento"] = json!(12);
    let e = endereco(ler(Provedor::ViaCep, Some(&resposta(200, v)), &c));
    assert_eq!(e.logradouro, "Rua [31m Um Dois");
    assert_eq!(e.bairro.chars().count(), CAMPO_MAX);
    assert_eq!(e.complemento, "12");
}

#[test]
fn a_data_de_abertura_vira_aaaa_mm_dd_ou_fica_vazia() {
    let p = pergunta_cnpj(CNPJ_DE_TESTE);
    for (veio, fica) in [
        ("1966-08-01", "1966-08-01"),
        ("01/08/1966", "1966-08-01"),
        ("1966-08-01T00:00:00", "1966-08-01"),
        ("31/02/1966", ""),
        ("ontem", ""),
        ("ção/çã/çãoç", ""),
    ] {
        let mut v = brasilapi_cnpj();
        v["data_inicio_atividade"] = json!(veio);
        let e = empresa(ler(Provedor::BrasilApiCnpj, Some(&resposta(200, v)), &p));
        assert_eq!(e.abertura, fica, "{veio}");
    }
}

// ------------------------------------------------------------------ a decisao

#[test]
fn nao_existe_so_quando_todos_disseram_que_nao() {
    use Leitura::{Caiu, Limite, NaoExiste};
    let achou = Leitura::Endereco(EnderecoConsultado::default());
    assert_eq!(decidir(&[NaoExiste, NaoExiste]), Situacao::NaoEncontrado);
    assert_eq!(decidir(&[NaoExiste]), Situacao::NaoEncontrado);
    assert_eq!(
        decidir(&[NaoExiste, Caiu]),
        Situacao::Indisponivel,
        "um caiu"
    );
    assert_eq!(decidir(&[Caiu, NaoExiste]), Situacao::Indisponivel);
    assert_eq!(decidir(&[NaoExiste, Limite]), Situacao::Limite);
    assert_eq!(decidir(&[Limite, Caiu]), Situacao::Limite);
    assert_eq!(decidir(&[Caiu, Caiu]), Situacao::Indisponivel);
    assert_eq!(decidir(&[]), Situacao::Indisponivel);
    assert_eq!(decidir(&[Caiu, Limite, achou]), Situacao::Ok);
}

// ------------------------------------------------------------------ a memoria local

async fn achou_cnpj(b: &Banco, agora: OffsetDateTime) {
    let p = pergunta_cnpj(CNPJ_DE_TESTE);
    let l = ler(Provedor::OpenCnpj, Some(&resposta(200, opencnpj())), &p);
    let r = consulta::concluir_cnpj(
        b,
        &p,
        &[
            (Provedor::BrasilApiCnpj, Leitura::Caiu),
            (Provedor::OpenCnpj, l),
        ],
        agora,
    )
    .await
    .unwrap();
    assert_eq!(
        (r.situacao, r.provedor.as_str(), r.do_cache),
        (Situacao::Ok, "opencnpj", false)
    );
}

#[tokio::test]
async fn achou_fica_30_dias_na_memoria_sem_o_quadro_de_socios() {
    let b = banco().await;
    ligar(&b).await;
    achou_cnpj(&b, AGORA).await;
    let Preparo::Pronto(r) = consulta::preparar_cnpj(&b, CNPJ_DE_TESTE, AGORA + Duration::days(29))
        .await
        .unwrap()
    else {
        panic!("dentro dos 30 dias vem da memoria");
    };
    assert!(r.do_cache);
    assert_eq!(
        (r.situacao, r.provedor.as_str()),
        (Situacao::Ok, "opencnpj")
    );
    assert_eq!(r.empresa.unwrap().razao_social, "BANCO DO BRASIL SA");
    let dados: String = sqlx::query_scalar("SELECT dados FROM consulta_cache")
        .fetch_one(b.pool())
        .await
        .unwrap();
    assert!(
        !dados.contains("SOCIA") && !dados.contains("QSA"),
        "{dados}"
    );
    assert!(matches!(
        consulta::preparar_cnpj(&b, CNPJ_DE_TESTE, AGORA + Duration::days(30))
            .await
            .unwrap(),
        Preparo::Perguntar(_)
    ));
}

#[tokio::test]
async fn nao_existe_fica_1_dia_e_fora_do_ar_nao_fica() {
    let b = banco().await;
    ligar(&b).await;
    let p = pergunta_cep("01001999", "SP");
    let r = consulta::concluir_cep(
        &b,
        &p,
        &[
            (Provedor::ViaCep, Leitura::NaoExiste),
            (Provedor::BrasilApiCep, Leitura::NaoExiste),
        ],
        AGORA,
    )
    .await
    .unwrap();
    assert_eq!((r.situacao, r.endereco), (Situacao::NaoEncontrado, None));
    let Preparo::Pronto(r) = consulta::preparar_cep(&b, "01001-999", AGORA + Duration::hours(23))
        .await
        .unwrap()
    else {
        panic!("dentro de 1 dia vem da memoria");
    };
    assert_eq!((r.situacao, r.do_cache), (Situacao::NaoEncontrado, true));
    assert!(matches!(
        consulta::preparar_cep(&b, "01001999", AGORA + Duration::hours(24))
            .await
            .unwrap(),
        Preparo::Perguntar(_)
    ));
    // fora do ar e limite nao se guardam
    let c = pergunta_cep(CEP_DE_TESTE, "SP");
    for leituras in [
        vec![
            (Provedor::ViaCep, Leitura::NaoExiste),
            (Provedor::BrasilApiCep, Leitura::Caiu),
        ],
        vec![(Provedor::ViaCep, Leitura::Limite)],
    ] {
        let r = consulta::concluir_cep(&b, &c, &leituras, AGORA)
            .await
            .unwrap();
        assert_ne!(r.situacao, Situacao::Ok);
        assert!(matches!(
            consulta::preparar_cep(&b, CEP_DE_TESTE, AGORA)
                .await
                .unwrap(),
            Preparo::Perguntar(_)
        ));
    }
}

#[tokio::test]
async fn a_linha_vencida_sai_na_consulta_seguinte() {
    let b = banco().await;
    ligar(&b).await;
    achou_cnpj(&b, AGORA).await;
    let p = pergunta_cep(CEP_DE_TESTE, "SP");
    let l = ler(Provedor::ViaCep, Some(&resposta(200, viacep())), &p);
    consulta::concluir_cep(&b, &p, &[(Provedor::ViaCep, l)], AGORA + Duration::days(31))
        .await
        .unwrap();
    let chaves: Vec<String> = sqlx::query_scalar("SELECT chave FROM consulta_cache ORDER BY chave")
        .fetch_all(b.pool())
        .await
        .unwrap();
    assert_eq!(chaves, vec![CEP_DE_TESTE.to_string()]);
}

#[tokio::test]
async fn o_testar_nao_mexe_na_memoria() {
    let p = pergunta_cnpj(CNPJ_DE_TESTE);
    let l = ler(
        Provedor::BrasilApiCnpj,
        Some(&resposta(200, brasilapi_cnpj())),
        &p,
    );
    let r = consulta::resultado_cnpj(&[(Provedor::BrasilApiCnpj, l)]);
    assert_eq!(
        (r.situacao, r.provedor.as_str()),
        (Situacao::Ok, "brasilapi")
    );
    let c = pergunta_cep(CEP_DE_TESTE, "SP");
    let r = consulta::resultado_cep(&[(Provedor::ViaCep, Leitura::Limite)]);
    assert_eq!((r.situacao, r.endereco), (Situacao::Limite, None));
    assert_eq!(c.chave, CEP_DE_TESTE);
}

// ------------------------------------------------------------------ titular

#[tokio::test]
async fn anonimizar_o_empresario_individual_apaga_a_memoria_do_cnpj_dele() {
    let b = banco().await;
    ligar(&b).await;
    let eu = Autor::usuario(b.criar_usuario_para_teste("admin", true).await.unwrap());
    let e = PessoaEntrada {
        tipo: TipoPessoa::Juridica,
        nome: "MARIA EXEMPLO".into(),
        documento: "12.ABC.345/01DE-35".into(),
        ignorar_parecidas: true,
        ..Default::default()
    };
    let id = pessoa::salvar(&b, None, e, &Autor::sistema())
        .await
        .unwrap()
        .id;
    let p = pergunta_cnpj(ALFA);
    let mut v = brasilapi_cnpj();
    v["cnpj"] = json!(ALFA);
    v["razao_social"] = json!("MARIA EXEMPLO 52998224725");
    v["codigo_natureza_juridica"] = json!(2135);
    let l = ler(Provedor::BrasilApiCnpj, Some(&resposta(200, v)), &p);
    let agora = tempo::agora();
    consulta::concluir_cnpj(&b, &p, &[(Provedor::BrasilApiCnpj, l)], agora)
        .await
        .unwrap();
    let c = pergunta_cep(CEP_DE_TESTE, "SP");
    let l = ler(Provedor::ViaCep, Some(&resposta(200, viacep())), &c);
    consulta::concluir_cep(&b, &c, &[(Provedor::ViaCep, l)], agora)
        .await
        .unwrap();
    assert!(!titular::varrer(&b, "MARIA EXEMPLO")
        .await
        .unwrap()
        .is_empty());
    // a exportacao do titular leva a memoria do CNPJ dele
    let pedido = NovoPedido {
        tipo: TipoPedido::Eliminacao,
        canal: CanalPedido::Email,
        recebido_em: String::new(),
    };
    let pedido_id = titular::abrir_pedido(&b, id, &pedido, &eu, agora)
        .await
        .unwrap()
        .id;
    let hash = titular::previa(&b, id).await.unwrap().hash;
    titular::anonimizar(
        &b,
        id,
        &PedidoAnonimizacao {
            pedido_id,
            hash,
            ..Default::default()
        },
        &eu,
        agora,
    )
    .await
    .unwrap();
    assert_eq!(titular::varrer(&b, "MARIA EXEMPLO").await.unwrap(), vec![]);
    assert_eq!(titular::varrer(&b, ALFA).await.unwrap(), vec![]);
    let ficou: Vec<String> = sqlx::query_scalar("SELECT assunto FROM consulta_cache")
        .fetch_all(b.pool())
        .await
        .unwrap();
    assert_eq!(ficou, vec!["cep".to_string()], "o CEP nao e' de ninguem");
}

/// Configuracao gravada que nao se le nao vira "desligada": da erro com nome, e gravar de novo conserta.
#[tokio::test]
async fn configuracao_ilegivel_da_erro_em_vez_de_desligar() {
    let b = banco().await;
    ligar(&b).await;
    sqlx::query(
        "UPDATE configuracao SET valor = '{\"ativa\":\"sim\"}' WHERE chave = 'consulta_externa'",
    )
    .execute(b.pool())
    .await
    .unwrap();
    assert_eq!(
        conflito(consulta::config(&b).await),
        "configuracao.ilegivel"
    );
    assert_eq!(
        conflito(consulta::estado(&b).await),
        "configuracao.ilegivel"
    );
    ligar(&b).await;
    assert!(consulta::estado(&b).await.unwrap().ativa);
}
