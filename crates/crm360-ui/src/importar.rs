// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Importar planilha: escolher o arquivo, conferir o campo de cada coluna, ver a simulacao (o que vira ficha, o que
//! ja' existe e o que tem erro, linha por linha) e so' entao importar. Embaixo, as importacoes feitas, cada uma com
//! "Desfazer".

use crm360_tipos::acesso::Permissao;
use crm360_tipos::campo::Campos;
use crm360_tipos::importacao::{
    AcaoLinha, CampoPlanilha, Desfeita, Importacao, Importada, LinhaSimulada, PedidoImportacao,
    Simulacao,
};
use crm360_tipos::pessoa::Revisao;
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::arquivo::{escolhido, Escolhido};
use crate::entrar::Falha;
use crate::formato::{data, hora};
use crate::textos::t;
use crate::{use_eu, Catalogo, Rota};

/// O nome do campo na lista de escolha.
pub(crate) fn nome_do_campo(c: CampoPlanilha) -> &'static str {
    match c {
        CampoPlanilha::Nome => t("importar.campo.nome"),
        CampoPlanilha::Fantasia => t("importar.campo.fantasia"),
        CampoPlanilha::Documento => t("importar.campo.documento"),
        CampoPlanilha::Telefone => t("importar.campo.telefone"),
        CampoPlanilha::Whatsapp => t("importar.campo.whatsapp"),
        CampoPlanilha::Email => t("importar.campo.email"),
        CampoPlanilha::Nascimento => t("importar.campo.nascimento"),
        CampoPlanilha::Cep => t("importar.campo.cep"),
        CampoPlanilha::Logradouro => t("importar.campo.logradouro"),
        CampoPlanilha::Numero => t("importar.campo.numero"),
        CampoPlanilha::Complemento => t("importar.campo.complemento"),
        CampoPlanilha::Bairro => t("importar.campo.bairro"),
        CampoPlanilha::Cidade => t("importar.campo.cidade"),
        CampoPlanilha::Uf => t("importar.campo.uf"),
        CampoPlanilha::Etiquetas => t("importar.campo.etiquetas"),
        CampoPlanilha::Origem => t("importar.campo.origem"),
        CampoPlanilha::Observacao => t("importar.campo.observacao"),
    }
}

/// O mapa com a coluna `i` indo para `campo`: o campo sai da coluna que o tinha (um campo, uma coluna).
pub(crate) fn trocar_campo(
    mapa: &[Option<CampoPlanilha>],
    i: usize,
    campo: Option<CampoPlanilha>,
) -> Vec<Option<CampoPlanilha>> {
    mapa.iter()
        .enumerate()
        .map(|(j, m)| {
            if j == i {
                campo
            } else if campo.is_some() && *m == campo {
                None
            } else {
                *m
            }
        })
        .collect()
}

/// O campo de cada coluna: o fixo (`mapa`) e o customizado (`campos`).
pub(crate) type Colunas = (Vec<Option<CampoPlanilha>>, Vec<Option<String>>);

/// O valor da opcao do seletor de um campo customizado.
pub(crate) fn opcao_do_campo(chave: &str) -> String {
    format!("campo:{chave}")
}

/// A coluna `i` vai para o que o seletor escolheu (`""` ignora, o codigo de um campo fixo ou `campo:<chave>`): o
/// destino sai da coluna que o tinha (um campo, uma coluna) e a coluna fica com um so'.
pub(crate) fn escolher_coluna(
    mapa: &[Option<CampoPlanilha>],
    campos: &[Option<String>],
    i: usize,
    valor: &str,
) -> Colunas {
    let n = mapa.len();
    let mut campos: Vec<Option<String>> =
        (0..n).map(|j| campos.get(j).cloned().flatten()).collect();
    match valor.strip_prefix("campo:") {
        Some(chave) => {
            let mapa = trocar_campo(mapa, i, None);
            for (j, c) in campos.iter_mut().enumerate() {
                if j == i {
                    *c = Some(chave.to_string());
                } else if c.as_deref() == Some(chave) {
                    *c = None;
                }
            }
            (mapa, campos)
        }
        None => {
            campos[i] = None;
            (
                trocar_campo(mapa, i, CampoPlanilha::do_codigo(valor)),
                campos,
            )
        }
    }
}

/// A frase da linha que fica de fora: por que.
pub(crate) fn por_que(l: &LinhaSimulada, catalogo: &Catalogo) -> String {
    match l.acao {
        AcaoLinha::Criar => String::new(),
        AcaoLinha::Duplicada => match (l.repete_a_linha, l.ficha_id) {
            (Some(n), _) => t("importar.repete_linha").replace("{n}", &n.to_string()),
            (None, Some(_)) => t("importar.ja_existe")
                .replace("{nome}", &l.ficha_nome)
                .replace("{motivo}", &catalogo.texto(&l.motivo)),
            (None, None) => catalogo.texto(&l.motivo),
        },
        AcaoLinha::Erro => l
            .erros
            .iter()
            .map(|e| e.mensagem.clone())
            .collect::<Vec<_>>()
            .join(" "),
    }
}

#[component]
pub(crate) fn Importar() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut arquivo = use_signal(|| None::<(String, String)>);
    let mut simulacao = use_signal(|| None::<Simulacao>);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut feita = use_signal(|| None::<Importada>);
    let mut ocupado = use_signal(|| false);
    let mut recarga = use_signal(|| 0_u32);
    // o campo de arquivo guarda o ultimo escolhido e nao avisa quando o mesmo e' escolhido de novo: a cada leitura
    // ele e' recriado vazio
    let mut campo_arquivo = use_signal(|| 0_u32);
    let lotes = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Vec<Importacao>>("/importacoes").await
    });
    if !eu.perfil.pode(Permissao::PessoaImportar) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("importar.sem_acesso")} }
            }
        };
    }

    let simular = move |colunas: Option<Colunas>| async move {
        let Some((nome, conteudo)) = arquivo() else {
            return;
        };
        ocupado.set(true);
        erro.set(None);
        let (mapa, campos) = match colunas {
            Some((m, c)) => (Some(m), Some(c)),
            None => (None, None),
        };
        let p = PedidoImportacao {
            arquivo: nome,
            conteudo,
            mapa,
            campos,
        };
        match api
            .enviar::<Simulacao, _>(Metodo::Post, "/importacoes/simular", &p)
            .await
        {
            Ok(s) => simulacao.set(Some(s)),
            Err(e) => {
                simulacao.set(None);
                erro.set(Some(e));
            }
        }
        ocupado.set(false);
    };
    let escolher = move |ev: FormEvent| async move {
        ocupado.set(true);
        // no aplicativo a pagina le o arquivo do campo: o campo so' e' recriado vazio depois
        let lido = escolhido(ev, "arquivo", 0).await;
        campo_arquivo += 1;
        if lido != Escolhido::Nenhum {
            feita.set(None);
            simulacao.set(None);
            erro.set(None);
        }
        match lido {
            Escolhido::Nenhum => {}
            Escolhido::Lido { nome, conteudo } => {
                arquivo.set(Some((nome, conteudo)));
                simular(None).await;
            }
            Escolhido::Grande { .. } | Escolhido::NaoLeu => erro.set(Some(ErroApi {
                mensagem: t("importar.nao_leu").into(),
                ..Default::default()
            })),
        }
        ocupado.set(false);
    };
    let importar = move |_| async move {
        let (Some((nome, conteudo)), Some(s)) = (arquivo(), simulacao()) else {
            return;
        };
        if ocupado() {
            return;
        }
        ocupado.set(true);
        erro.set(None);
        let p = PedidoImportacao {
            arquivo: nome,
            conteudo,
            mapa: Some(s.mapa.clone()),
            campos: Some(s.campos.clone()),
        };
        match api
            .enviar::<Importada, _>(Metodo::Post, "/importacoes", &p)
            .await
        {
            Ok(r) => {
                feita.set(Some(r));
                simulacao.set(None);
                arquivo.set(None);
                recarga += 1;
            }
            Err(e) => erro.set(Some(e)),
        }
        ocupado.set(false);
    };

    let s = simulacao();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("importar.titulo")} }
                p { class: "suave", {t("importar.explica")} }
            }
            Link { class: "botao contorno pequeno", id: "voltar-pessoas", to: Rota::Pessoas {}, {t("importar.voltar")} }
        }
        if let Some(r) = feita() {
            div { class: "aviso ok", id: "importada", role: "status",
                span { {t("importar.feita").replace("{n}", &r.lote.criadas.to_string())} }
                Link { class: "link", to: Rota::Pessoas {}, {t("importar.ver_pessoas")} }
            }
        }
        div { class: "cartao", style: "margin-bottom:12px",
            label { class: "campo",
                span { {t("importar.arquivo")} }
                for k in [campo_arquivo()] {
                    input { key: "{k}", r#type: "file", id: "arquivo", accept: ".csv,.txt,text/csv", disabled: ocupado(), onchange: escolher }
                }
                small { class: "legenda", {t("importar.arquivo_dica")} }
            }
            if ocupado() { p { class: "suave", id: "conferindo", {t("importar.conferindo")} } }
            if let Some(e) = erro() { div { id: "erro-importar", Falha { erro: e } } }
        }
        if let Some(s) = s {
            Conferir { s, simular, importar, ocupado }
        }
        Lotes { lotes: lotes.read().clone(), recarga }
    }
}

#[component]
fn Conferir(
    s: Simulacao,
    simular: Callback<Option<Colunas>>,
    importar: Callback<MouseEvent>,
    ocupado: Signal<bool>,
) -> Element {
    let api = use_api();
    let eu = use_eu();
    let catalogo = use_context::<Signal<Catalogo>>();
    let cat = catalogo.read().clone();
    let definidos = use_resource(move || async move {
        api.ler::<Campos>("/campos?alvo=pessoa")
            .await
            .map_err(|e| api.faltou(e))
            .map(|c| c.itens.into_iter().filter(|d| d.ativo).collect::<Vec<_>>())
            .unwrap_or_default()
    });
    let definidos = definidos.read().clone().unwrap_or_default();
    let mapa = s.mapa.clone();
    let campos = s.campos.clone();
    let fora: Vec<LinhaSimulada> = s
        .linhas
        .iter()
        .filter(|l| l.acao != AcaoLinha::Criar)
        .cloned()
        .collect();
    let amostra: Vec<LinhaSimulada> = s
        .linhas
        .iter()
        .filter(|l| l.acao == AcaoLinha::Criar)
        .cloned()
        .collect();
    rsx! {
        div { class: "cartao", id: "conferir", style: "margin-bottom:12px",
            div { class: "secao",
                h2 { "{s.arquivo}" }
                span { class: "legenda", {t("importar.leitura").replace("{c}", &s.codificacao).replace("{s}", &s.separador)} }
            }
            if let Some(quando) = s.ja_importado_em.clone() {
                div { class: "aviso", id: "ja-importado",
                    {t("importar.ja_importado").replace("{quando}", &format!("{} {}", data(&quando, eu.fuso_minutos), hora(&quando, eu.fuso_minutos)))}
                }
            }
            if s.juntadas > 0 {
                div { class: "aviso", id: "linhas-juntadas", role: "status", {t("importar.juntadas").replace("{n}", &s.juntadas.to_string())} }
            }
            div { class: "grade g4",
                div { class: "cartao numero-do-dia", div { class: "legenda", {t("importar.total")} } div { class: "numero", id: "num-total", "{s.total}" } }
                div { class: "cartao numero-do-dia", div { class: "legenda", {t("importar.criar")} } div { class: "numero", id: "num-criar", "{s.criar}" } }
                div { class: "cartao numero-do-dia", div { class: "legenda", {t("importar.duplicadas")} } div { class: if s.duplicadas > 0 { "numero t-atencao" } else { "numero" }, id: "num-duplicadas", "{s.duplicadas}" } }
                div { class: "cartao numero-do-dia", div { class: "legenda", {t("importar.erros")} } div { class: if s.erros > 0 { "numero t-perigo" } else { "numero" }, id: "num-erros", "{s.erros}" } }
            }
            h3 { {t("importar.colunas")} }
            p { class: "legenda", {t("importar.colunas_dica")} }
            div { class: "colunas", id: "colunas",
                for (i, cab) in s.cabecalho.iter().enumerate() {
                    label { class: "campo coluna-mapa", "data-coluna": "{i}",
                        span { class: "quebra", if cab.is_empty() { {t("importar.sem_titulo")} } else { "{cab}" } }
                        select {
                            disabled: ocupado(),
                            onchange: {
                                let mapa = mapa.clone();
                                let campos = campos.clone();
                                move |ev: FormEvent| {
                                    simular.call(Some(escolher_coluna(&mapa, &campos, i, &ev.value())));
                                }
                            },
                            {
                                let fixo = mapa.get(i).copied().flatten();
                                let meu = campos.get(i).cloned().flatten();
                                rsx! {
                                    option { value: "", selected: fixo.is_none() && meu.is_none(), {t("importar.ignorar")} }
                                    for c in CampoPlanilha::TODOS {
                                        option { value: "{c.codigo()}", selected: fixo == Some(c), {nome_do_campo(c)} }
                                    }
                                    if !definidos.is_empty() {
                                        optgroup { label: t("importar.campos_customizados"),
                                            for d in definidos.iter() {
                                                option { value: opcao_do_campo(&d.chave), selected: meu.as_deref() == Some(d.chave.as_str()), "{d.rotulo}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !fora.is_empty() {
                h3 { {t("importar.de_fora")} }
                div { class: "lista", id: "linhas-fora",
                    for l in fora {
                        div { class: "linha", "data-linha": "{l.linha}", "data-acao": if l.acao == AcaoLinha::Erro { "erro" } else { "duplicada" },
                            div { class: "meio",
                                div { b { {t("importar.linha").replace("{n}", &l.linha.to_string())} } " · {l.nome}" }
                                div { class: "legenda resultado", {por_que(&l, &cat)} }
                            }
                            if let Some(id) = l.ficha_id {
                                Link { class: "link", to: Rota::Ficha { id }, {t("importar.abrir_ficha")} }
                            }
                        }
                    }
                }
            }
            if !amostra.is_empty() {
                h3 { {t("importar.amostra")} }
                p { class: "legenda", {amostra.iter().map(|l| l.nome.clone()).collect::<Vec<_>>().join(", ")} }
            }
            p { class: "legenda", {t("importar.sem_consentimento")} }
            div { class: "acoes fim",
                button {
                    class: "botao cheio",
                    id: "importar",
                    disabled: ocupado() || s.criar == 0,
                    onclick: move |ev| importar.call(ev),
                    {t("importar.importar").replace("{n}", &s.criar.to_string())}
                }
            }
        }
    }
}

#[component]
fn Lotes(lotes: Option<Result<Vec<Importacao>, ErroApi>>, recarga: Signal<u32>) -> Element {
    match lotes {
        None => rsx! {},
        Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
        Some(Ok(v)) if v.is_empty() => rsx! {},
        Some(Ok(v)) => rsx! {
            div { class: "cartao", id: "lotes",
                h2 { {t("importar.feitas")} }
                for l in v {
                    Lote { key: "{l.id}-{l.rev}", l, recarga }
                }
            }
        },
    }
}

#[component]
fn Lote(l: Importacao, recarga: Signal<u32>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut confirmar = use_signal(|| false);
    let mut resultado = use_signal(|| None::<Desfeita>);
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let id = l.id;
    let rev = l.rev;
    let desfazer = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        match api
            .enviar::<Desfeita, _>(
                Metodo::Post,
                &format!("/importacoes/{id}/desfazer"),
                &Revisao { rev },
            )
            .await
        {
            Ok(d) => {
                resultado.set(Some(d));
                confirmar.set(false);
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let quando = format!(
        "{} {}",
        data(&l.feita_em, eu.fuso_minutos),
        hora(&l.feita_em, eu.fuso_minutos)
    );
    let contas = t("importar.contas")
        .replace("{c}", &l.criadas.to_string())
        .replace("{d}", &l.duplicadas.to_string())
        .replace("{e}", &l.erros.to_string());
    rsx! {
        div { class: "item lote", "data-lote": "{id}",
            div { class: "secao",
                div { class: "meio",
                    b { "{l.arquivo}" }
                    div { class: "legenda", "{quando} · {l.feita_por} · {contas}" }
                }
                if l.desfeita_em.is_some() || resultado().is_some() {
                    span { class: "pilula p-ina", {t("importar.desfeita")} }
                } else if !confirmar() {
                    button { class: "botao pequeno", "data-desfazer-lote": "{id}", onclick: move |_| confirmar.set(true), {t("importar.desfazer")} }
                }
            }
            if confirmar() && resultado().is_none() {
                div { class: "aviso",
                    span { {t("importar.desfazer_explica")} }
                    div { class: "acoes",
                        button { class: "botao pequeno", onclick: move |_| confirmar.set(false), {t("geral.cancelar")} }
                        button { class: "botao perigo pequeno", "data-confirmar-desfazer": "{id}", disabled: enviando(), onclick: desfazer, {t("importar.desfazer_confirmar")} }
                    }
                }
            }
            if let Some(d) = resultado() {
                div { class: "aviso ok", "data-desfeito": "{id}", role: "status",
                    div {
                        div { {t("importar.excluidas").replace("{n}", &d.excluidas.to_string())} }
                        if !d.mantidas.is_empty() {
                            div { {t("importar.mantidas")} " " {d.mantidas.iter().map(|m| m.nome.clone()).collect::<Vec<_>>().join(", ")} }
                        }
                        button { class: "link", onclick: move |_| recarga += 1, {t("importar.atualizar")} }
                    }
                }
            }
            if let Some(e) = erro() { Falha { erro: e } }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::erro::ErroCampo;
    use std::collections::BTreeMap;

    #[test]
    fn um_campo_vai_para_uma_coluna_so() {
        use CampoPlanilha::*;
        let mapa = vec![Some(Nome), None, Some(Email)];
        assert_eq!(
            trocar_campo(&mapa, 1, Some(Email)),
            vec![Some(Nome), Some(Email), None]
        );
        assert_eq!(trocar_campo(&mapa, 0, None), vec![None, None, Some(Email)]);
        assert_eq!(
            trocar_campo(&mapa, 1, Some(Telefone)),
            vec![Some(Nome), Some(Telefone), Some(Email)]
        );
    }

    #[test]
    fn a_coluna_vai_para_um_campo_fixo_ou_customizado_e_so_um() {
        use CampoPlanilha::*;
        let mapa = vec![Some(Nome), Some(Origem), None];
        let campos = vec![None, None, Some("renda".to_string())];
        // a coluna 1 passa para o campo customizado "canal": sai da origem
        assert_eq!(
            escolher_coluna(&mapa, &campos, 1, "campo:canal"),
            (
                vec![Some(Nome), None, None],
                vec![None, Some("canal".into()), Some("renda".into())]
            )
        );
        // o mesmo campo customizado em outra coluna sai da primeira
        assert_eq!(
            escolher_coluna(&mapa, &campos, 1, "campo:renda"),
            (
                vec![Some(Nome), None, None],
                vec![None, Some("renda".into()), None]
            )
        );
        // a coluna do campo customizado volta para um fixo: o customizado sai
        assert_eq!(
            escolher_coluna(&mapa, &campos, 2, "email"),
            (
                vec![Some(Nome), Some(Origem), Some(Email)],
                vec![None, None, None]
            )
        );
        // ignorar limpa os dois
        assert_eq!(
            escolher_coluna(&mapa, &campos, 2, ""),
            (vec![Some(Nome), Some(Origem), None], vec![None, None, None])
        );
        // campos mais curto que o mapa (resposta antiga) nao quebra
        assert_eq!(
            escolher_coluna(&mapa, &[], 0, "campo:x").1,
            vec![Some("x".to_string()), None, None]
        );
        assert_eq!(opcao_do_campo("renda"), "campo:renda");
    }

    #[test]
    fn a_linha_de_fora_diz_por_que() {
        let cat = Catalogo(BTreeMap::from([(
            "duplicidade.telefone".to_string(),
            "mesmo telefone".to_string(),
        )]));
        let base = LinhaSimulada {
            linha: 3,
            nome: "Ana".into(),
            acao: AcaoLinha::Duplicada,
            motivo: "duplicidade.telefone".into(),
            ficha_id: Some(7),
            ficha_nome: "Ana Souza".into(),
            repete_a_linha: None,
            erros: vec![],
        };
        assert_eq!(
            por_que(&base, &cat),
            "já existe: Ana Souza (mesmo telefone)"
        );
        let repetida = LinhaSimulada {
            ficha_id: None,
            repete_a_linha: Some(2),
            ..base.clone()
        };
        assert_eq!(por_que(&repetida, &cat), "repete a linha 2");
        let erro = LinhaSimulada {
            acao: AcaoLinha::Erro,
            erros: vec![
                ErroCampo {
                    campo: "documento".into(),
                    codigo: "x".into(),
                    mensagem: "CPF inválido.".into(),
                },
                ErroCampo {
                    campo: "nome".into(),
                    codigo: "y".into(),
                    mensagem: "Obrigatório.".into(),
                },
            ],
            ..base
        };
        assert_eq!(por_que(&erro, &cat), "CPF inválido. Obrigatório.");
    }

    #[test]
    fn todo_campo_tem_nome() {
        for c in CampoPlanilha::TODOS {
            assert!(!nome_do_campo(c).starts_with("importar."), "{c:?}");
        }
    }
}
