// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A edicao completa da ficha: dados, contatos, enderecos, etiquetas e vinculos, numa gravacao so'.
//!
//! O que a pessoa muda mora num rascunho acima das telas, por ficha: sair para outra tela e voltar nao perde nada,
//! e o rascunho so' some ao salvar ou ao descartar. A gravacao leva a revisao que a tela carregou; se outra pessoa
//! gravou no meio, o servidor recusa e a tela oferece recarregar.
//!
//! Para quem ve dado pessoal mascarado, documento, nascimento e o valor dos telefones e e-mails gravados ficam so'
//! para leitura e voltam ao servidor como vieram: o servidor reconhece o mascarado e mantem o gravado.

use std::collections::BTreeMap;

use crm360_tipos::pessoa::{
    Contato, Endereco, Estagio, Etiqueta, Ficha as DadosFicha, Gravado, Pagina, PessoaEntrada,
    PessoaResumo, Responsavel, TipoContato, TipoPessoa, VinculoEntrada,
};
use dioxus::prelude::*;

use crate::api::{esperar, use_api, ErroApi, Metodo};
use crate::entrar::Falha;
use crate::formato::{codificar, nome_da_origem, nome_do_contato, nome_do_estagio, ORIGENS};
use crate::textos::t;
use crate::{use_eu, Catalogo, Rota};
use crm360_tipos::acesso::Permissao;

/// Uma empresa em que a pessoa trabalha, como a tela edita.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinhaVinculo {
    pub(crate) empresa_id: i64,
    pub(crate) nome: String,
    pub(crate) cargo: String,
}

/// A ficha como a tela edita.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Edicao {
    pub(crate) id: i64,
    pub(crate) rev: i64,
    pub(crate) mascarado: bool,
    pub(crate) tipo: TipoPessoa,
    pub(crate) nome: String,
    pub(crate) fantasia: String,
    pub(crate) documento: String,
    pub(crate) nascimento: String,
    pub(crate) estagio: Estagio,
    pub(crate) origem: String,
    pub(crate) responsavel_id: Option<i64>,
    pub(crate) responsavel_nome: String,
    pub(crate) observacao: String,
    pub(crate) contatos: Vec<Contato>,
    pub(crate) enderecos: Vec<Endereco>,
    pub(crate) tags: Vec<String>,
    pub(crate) vinculos: Vec<LinhaVinculo>,
}

impl Edicao {
    /// A ficha carregada, pronta para editar. Na empresa, os vinculos da ficha sao as pessoas que trabalham nela
    /// (o outro lado): a empresa nao edita esses, cada pessoa edita o seu.
    pub(crate) fn da_ficha(f: &DadosFicha) -> Self {
        let p = &f.pessoa;
        let vinculos = if p.tipo == TipoPessoa::Fisica {
            f.vinculos
                .iter()
                .map(|v| LinhaVinculo {
                    empresa_id: v.outra_id,
                    nome: v.outra_nome.clone(),
                    cargo: v.cargo.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            id: p.id,
            rev: p.rev,
            mascarado: f.mascarado,
            tipo: p.tipo,
            nome: p.nome.clone(),
            fantasia: p.fantasia.clone(),
            documento: p.documento.clone(),
            nascimento: p.nascimento.clone(),
            estagio: p.estagio,
            origem: p.origem.clone(),
            responsavel_id: p.responsavel_id,
            responsavel_nome: f.responsavel_nome.clone(),
            observacao: p.observacao.clone(),
            contatos: f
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
            enderecos: f.enderecos.clone(),
            tags: f.tags.clone(),
            vinculos,
        }
    }

    /// O pedido para a API. As listas vao inteiras e na ordem da tela, linha vazia inclusive: o servidor aponta o
    /// erro pela posicao (`contatos.2.valor`), e a posicao tem de ser a da linha que a pessoa ve.
    pub(crate) fn entrada(&self, ignorar_parecidas: bool) -> PessoaEntrada {
        let vinculos = if self.tipo == TipoPessoa::Fisica {
            self.vinculos
                .iter()
                .map(|v| VinculoEntrada {
                    empresa_id: v.empresa_id,
                    cargo: v.cargo.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };
        PessoaEntrada {
            tipo: self.tipo,
            nome: self.nome.clone(),
            fantasia: self.fantasia.clone(),
            documento: self.documento.clone(),
            nascimento: self.nascimento.clone(),
            estagio: self.estagio,
            origem: self.origem.clone(),
            responsavel_id: self.responsavel_id,
            observacao: self.observacao.clone(),
            contatos: self.contatos.clone(),
            enderecos: self.enderecos.clone(),
            tags: self.tags.clone(),
            vinculos,
            rev: self.rev,
            ignorar_parecidas,
        }
    }

    /// Pode salvar quando ha' nome.
    pub(crate) fn pode_salvar(&self) -> bool {
        !self.nome.trim().is_empty()
    }

    /// A etiqueta digitada entra minuscula, com espacos simples, sem repetir. `false` = nao entrou.
    pub(crate) fn adicionar_tag(&mut self, texto: &str) -> bool {
        let tag = texto
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if tag.is_empty() || self.tags.contains(&tag) {
            return false;
        }
        self.tags.push(tag);
        true
    }

    /// Marca o contato `i` como o principal do tipo dele (e so' ele).
    pub(crate) fn principal_contato(&mut self, i: usize) {
        let Some(tipo) = self.contatos.get(i).map(|c| c.tipo) else {
            return;
        };
        for (j, c) in self.contatos.iter_mut().enumerate() {
            if c.tipo == tipo {
                c.principal = j == i;
            }
        }
    }

    /// Marca o endereco `i` como o principal.
    pub(crate) fn principal_endereco(&mut self, i: usize) {
        if i >= self.enderecos.len() {
            return;
        }
        for (j, e) in self.enderecos.iter_mut().enumerate() {
            e.principal = j == i;
        }
    }

    /// Um contato novo, vazio. O tipo e' o que ainda falta: sem telefone, telefone; com telefone, e-mail.
    pub(crate) fn novo_contato(&mut self) {
        let tem_fone = self.contatos.iter().any(|c| c.tipo.e_telefone());
        self.contatos.push(Contato {
            id: None,
            tipo: if tem_fone {
                TipoContato::Email
            } else {
                TipoContato::Telefone
            },
            valor: String::new(),
            rotulo: String::new(),
            principal: false,
        });
    }

    /// Vincula a empresa; a propria ficha e empresa ja' vinculada nao entram. `false` = nao entrou.
    pub(crate) fn vincular(&mut self, empresa: &PessoaResumo) -> bool {
        if empresa.id == self.id
            || empresa.tipo != TipoPessoa::Juridica
            || self.vinculos.iter().any(|v| v.empresa_id == empresa.id)
        {
            return false;
        }
        self.vinculos.push(LinhaVinculo {
            empresa_id: empresa.id,
            nome: empresa.nome.clone(),
            cargo: String::new(),
        });
        true
    }

    /// Quantos vinculos saem ao salvar porque a ficha virou empresa.
    pub(crate) fn vinculos_que_saem(&self) -> usize {
        if self.tipo == TipoPessoa::Juridica {
            self.vinculos.len()
        } else {
            0
        }
    }

    /// O valor do contato `i` so' se le: veio mascarado e e' um telefone ou e-mail ja' gravado.
    pub(crate) fn contato_travado(&self, i: usize) -> bool {
        self.mascarado
            && self.contatos.get(i).is_some_and(|c| {
                c.id.is_some() && (c.tipo.e_telefone() || c.tipo == TipoContato::Email)
            })
    }
}

/// O que mudou numa ficha e ainda nao foi salvo.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RascunhoEdicao {
    /// A ficha como estava quando a edicao comecou.
    pub(crate) original: Edicao,
    /// Como esta agora.
    pub(crate) atual: Edicao,
}

impl RascunhoEdicao {
    pub(crate) fn novo(e: Edicao) -> Self {
        Self {
            original: e.clone(),
            atual: e,
        }
    }

    /// Mudou alguma coisa que vai para o servidor.
    pub(crate) fn mudou(&self) -> bool {
        self.atual.entrada(false) != self.original.entrada(false)
    }
}

/// Os rascunhos de edicao, por ficha.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Rascunhos(pub(crate) BTreeMap<i64, RascunhoEdicao>);

/// As etiquetas para sugerir: as em uso que a ficha ainda nao tem, que contem o digitado, no maximo 8.
pub(crate) fn sugestoes(todas: &[Etiqueta], ed: &Edicao, digitado: &str) -> Vec<String> {
    let d = digitado.trim().to_lowercase();
    todas
        .iter()
        .filter(|e| !ed.tags.contains(&e.nome) && e.nome.contains(&d))
        .take(8)
        .map(|e| e.nome.clone())
        .collect()
}

/// As empresas achadas que ainda podem entrar como vinculo.
pub(crate) fn empresas_para_vincular(achadas: &[PessoaResumo], ed: &Edicao) -> Vec<PessoaResumo> {
    achadas
        .iter()
        .filter(|p| {
            p.id != ed.id
                && p.tipo == TipoPessoa::Juridica
                && !ed.vinculos.iter().any(|v| v.empresa_id == p.id)
        })
        .cloned()
        .collect()
}

/// As opcoes do responsavel: os usuarios ativos e, se o gravado saiu, ele tambem (senao a tela trocaria o
/// responsavel sem a pessoa pedir).
pub(crate) fn opcoes_de_responsavel(ativos: &[Responsavel], ed: &Edicao) -> Vec<(i64, String)> {
    let mut v: Vec<(i64, String)> = ativos.iter().map(|r| (r.id, r.nome.clone())).collect();
    if let Some(id) = ed.responsavel_id {
        if !ativos.iter().any(|r| r.id == id) {
            let nome = if ed.responsavel_nome.is_empty() {
                format!("#{id}")
            } else {
                ed.responsavel_nome.clone()
            };
            v.insert(
                0,
                (id, t("edicao.responsavel_inativo").replace("{nome}", &nome)),
            );
        }
    }
    v
}

/// As origens oferecidas: as conhecidas e, se a gravada for outra, ela tambem.
pub(crate) fn opcoes_de_origem(origem: &str) -> Vec<String> {
    let mut v: Vec<String> = ORIGENS.iter().map(|o| o.to_string()).collect();
    if !origem.is_empty() && !ORIGENS.contains(&origem) {
        v.insert(0, origem.to_string());
    }
    v
}

/// Muda o rascunho da ficha `id`; sem rascunho ainda, ele nasce da ficha carregada.
fn mexer(mut rascunhos: Signal<Rascunhos>, base: Signal<Edicao>, f: impl FnOnce(&mut Edicao)) {
    let id = base.peek().id;
    let mut w = rascunhos.write();
    let r =
        w.0.entry(id)
            .or_insert_with(|| RascunhoEdicao::novo(base.peek().clone()));
    f(&mut r.atual);
}

#[component]
pub(crate) fn Editar(id: i64) -> Element {
    // o servidor recusaria a gravacao; a tela nem oferece o formulario a quem nao pode
    if !use_eu().perfil.pode(Permissao::PessoaEscrever) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px", id: "sem-permissao",
                h2 { {t("edicao.sem_permissao")} }
                Link { class: "botao cheio", to: Rota::Ficha { id }, {t("edicao.voltar_ficha")} }
            }
        };
    }
    // como na ficha: so' dentro de uma lista a chave troca o componente
    rsx! {
        for id in [id] {
            EditarDe { key: "{id}", id }
        }
    }
}

#[component]
fn EditarDe(id: i64) -> Element {
    let api = use_api();
    let mut ficha =
        use_resource(move || async move { api.ler::<DadosFicha>(&format!("/pessoas/{id}")).await });
    let recarregar = move |_: ()| ficha.restart();
    let estado = ficha.read().clone();
    match estado {
        None => {
            rsx! { div { class: "cartao suave", style: "margin-top:8px", {t("geral.carregando")} } }
        }
        Some(Err(e)) if e.status == 404 => rsx! {
            div { class: "cartao estreito", style: "margin-top:24px", id: "ficha-nao-existe",
                h2 { {t("ficha.nao_existe")} }
                Link { class: "botao cheio", to: Rota::Pessoas {}, {t("casca.pessoas")} }
            }
        },
        Some(Err(e)) => rsx! {
            div { class: "cartao", style: "margin-top:8px",
                Falha { erro: e }
                button { class: "botao", onclick: move |_| ficha.restart(), {t("geral.tentar_de_novo")} }
            }
        },
        // a revisao na chave: recarregar depois de um conflito monta o formulario de novo sobre a ficha nova
        Some(Ok(f)) => rsx! {
            for f in [f] {
                Formulario { key: "{f.pessoa.rev}", f, recarregar }
            }
        },
    }
}

#[component]
fn Formulario(f: DadosFicha, recarregar: Callback<()>) -> Element {
    let api = use_api();
    let navegador = use_navigator();
    let catalogo = use_context::<Signal<Catalogo>>();
    let rascunhos = use_context::<Signal<Rascunhos>>();
    let base = use_signal(|| Edicao::da_ficha(&f));
    let id = f.pessoa.id;
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut descartando = use_signal(|| false);
    // o rascunho que ja' existia quando a tela abriu (a pessoa saiu no meio e voltou)
    let veio_de_antes = use_hook(|| {
        rascunhos
            .peek()
            .0
            .get(&id)
            .is_some_and(RascunhoEdicao::mudou)
    });

    let responsaveis = use_resource(move || async move {
        api.ler::<Vec<Responsavel>>("/responsaveis")
            .await
            .unwrap_or_default()
    });
    let etiquetas = use_resource(move || async move {
        api.ler::<Vec<Etiqueta>>("/etiquetas")
            .await
            .unwrap_or_default()
    });

    let r = rascunhos
        .read()
        .0
        .get(&id)
        .cloned()
        .unwrap_or_else(|| RascunhoEdicao::novo(base()));
    let ed = r.atual.clone();
    // a ficha mudou no servidor depois que o rascunho comecou: salvar daria conflito
    let desatualizado = r.original.rev != f.pessoa.rev;

    let sair = move || {
        let mut w = rascunhos;
        w.write().0.remove(&id);
        navegador.replace(Rota::Ficha { id });
    };

    let salvar = move |ignorar: bool| async move {
        if enviando() {
            return;
        }
        let Some(r) = rascunhos.peek().0.get(&id).cloned() else {
            navegador.replace(Rota::Ficha { id });
            return;
        };
        if !r.atual.pode_salvar() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .enviar::<Gravado, _>(
                Metodo::Put,
                &format!("/pessoas/{id}"),
                &r.atual.entrada(ignorar),
            )
            .await
        {
            Ok(_) => {
                let mut w = rascunhos;
                w.write().0.remove(&id);
                navegador.replace(Rota::Ficha { id });
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };

    let e = erro();
    let do_campo = |campo: &str| -> Option<String> {
        e.as_ref()
            .and_then(|e| e.do_campo(campo))
            .map(str::to_string)
    };
    let conflito = e.as_ref().is_some_and(|e| e.codigo == "geral.conflito");
    let duplicidade = e.as_ref().filter(|e| !e.parecidas.is_empty()).cloned();
    let geral = e
        .clone()
        .filter(|e| e.codigo != "geral.conflito" && e.parecidas.is_empty());
    let pj = ed.tipo == TipoPessoa::Juridica;
    let opcoes_resp = opcoes_de_responsavel(&responsaveis.read().clone().unwrap_or_default(), &ed);
    let todas_etiquetas = etiquetas.read().clone().unwrap_or_default();
    let mudou = r.mudou();
    let cat = catalogo();

    rsx! {
        div { class: "cabeca",
            h1 { {t("edicao.titulo")} }
        }
        if veio_de_antes {
            div { class: "aviso", id: "rascunho-restaurado",
                span { {t("edicao.continuando")} }
            }
        }
        if desatualizado {
            div { class: "aviso", id: "rascunho-velho",
                span { {t("edicao.desatualizado")} " "
                    button { r#type: "button", class: "link", onclick: move |_| sair(), {t("edicao.descartar")} }
                }
            }
        }
        form {
            id: "edicao",
            class: "grade g2",
            onsubmit: move |ev: FormEvent| async move {
                ev.prevent_default();
                salvar(false).await;
            },
            div { class: "grade",
                // ---------------------------------------------------------------- dados
                div { class: "cartao", id: "ed-dados",
                    h2 { {t("edicao.dados")} }
                    div { class: "segmento", role: "group",
                        for (tipo, nome) in [(TipoPessoa::Fisica, t("novo.pessoa")), (TipoPessoa::Juridica, t("novo.empresa"))] {
                            button {
                                r#type: "button",
                                class: if ed.tipo == tipo { "ativo" } else { "" },
                                "aria-pressed": if ed.tipo == tipo { "true" } else { "false" },
                                onclick: move |_| mexer(rascunhos, base, |e| e.tipo = tipo),
                                "{nome}"
                            }
                        }
                    }
                    if ed.vinculos_que_saem() > 0 {
                        div { class: "aviso", id: "vinculos-saem",
                            span { {t("edicao.vinculos_saem").replace("{n}", &ed.vinculos_que_saem().to_string())} }
                        }
                    }
                    Campo { rotulo: if pj { t("edicao.razao_social") } else { t("novo.nome") }, erro: do_campo("nome"),
                        input { id: "ed-nome", autocomplete: "off", value: "{ed.nome}",
                            oninput: move |v| mexer(rascunhos, base, |e| e.nome = v.value()) }
                    }
                    Campo { rotulo: if pj { t("edicao.fantasia") } else { t("edicao.apelido") }, erro: do_campo("fantasia"),
                        input { id: "ed-fantasia", autocomplete: "off", value: "{ed.fantasia}",
                            oninput: move |v| mexer(rascunhos, base, |e| e.fantasia = v.value()) }
                    }
                    div { class: "lado-a-lado",
                        Campo { rotulo: if pj { t("ficha.cnpj") } else { t("ficha.cpf") }, erro: do_campo("documento"),
                            input { id: "ed-documento", autocomplete: "off", inputmode: if pj { "text" } else { "numeric" },
                                readonly: ed.mascarado, value: "{ed.documento}",
                                oninput: move |v| mexer(rascunhos, base, |e| e.documento = v.value()) }
                        }
                        Campo { rotulo: if pj { t("ficha.fundacao") } else { t("ficha.nascimento") }, erro: do_campo("nascimento"),
                            input { id: "ed-nascimento", r#type: if ed.mascarado { "text" } else { "date" },
                                readonly: ed.mascarado, value: "{ed.nascimento}",
                                oninput: move |v| mexer(rascunhos, base, |e| e.nascimento = v.value()) }
                        }
                    }
                    if ed.mascarado {
                        p { class: "legenda", id: "ed-mascarado", {t("edicao.mascarado")} }
                    }
                    div { class: "lado-a-lado",
                        Campo { rotulo: t("campo.estagio"), erro: do_campo("estagio"),
                            select { id: "ed-estagio",
                                onchange: move |v| {
                                    if let Some(es) = Estagio::do_codigo(&v.value()) {
                                        mexer(rascunhos, base, |e| e.estagio = es);
                                    }
                                },
                                for es in Estagio::TODOS {
                                    option { value: es.codigo(), selected: ed.estagio == es, {nome_do_estagio(es)} }
                                }
                            }
                        }
                        Campo { rotulo: t("novo.origem"), erro: do_campo("origem"),
                            select { id: "ed-origem",
                                onchange: move |v| mexer(rascunhos, base, |e| e.origem = v.value()),
                                option { value: "", selected: ed.origem.is_empty(), {t("novo.origem_nao_sei")} }
                                for o in opcoes_de_origem(&ed.origem) {
                                    option { value: "{o}", selected: ed.origem == o, {nome_da_origem(&o)} }
                                }
                            }
                        }
                    }
                    Campo { rotulo: t("campo.responsavel_id"), erro: do_campo("responsavel_id"),
                        select { id: "ed-responsavel",
                            onchange: move |v| {
                                let id = v.value().parse::<i64>().ok();
                                mexer(rascunhos, base, |e| e.responsavel_id = id);
                            },
                            option { value: "", selected: ed.responsavel_id.is_none(), {t("edicao.sem_responsavel")} }
                            for (uid, nome) in opcoes_resp {
                                option { value: "{uid}", selected: ed.responsavel_id == Some(uid), "{nome}" }
                            }
                        }
                    }
                    Campo { rotulo: t("ficha.observacao"), erro: do_campo("observacao"),
                        textarea { id: "ed-observacao", rows: "3", value: "{ed.observacao}",
                            oninput: move |v| mexer(rascunhos, base, |e| e.observacao = v.value()) }
                    }
                }
                // ---------------------------------------------------------------- etiquetas
                Etiquetas { ed: ed.clone(), todas: todas_etiquetas, rascunhos, base, erro: do_campo("tags") }
            }
            div { class: "grade",
                // ---------------------------------------------------------------- contatos
                div { class: "cartao", id: "ed-contatos",
                    h2 { {t("ficha.contatos")} }
                    if ed.contatos.is_empty() {
                        p { class: "suave", {t("ficha.sem_contatos")} }
                    }
                    for (i, c) in ed.contatos.iter().cloned().enumerate() {
                        LinhaContato { key: "{i}", i, c, travado: ed.contato_travado(i), rascunhos, base,
                            erro: do_campo(&format!("contatos.{i}.valor")).or(do_campo(&format!("contatos.{i}.rotulo"))) }
                    }
                    button { r#type: "button", class: "botao contorno", id: "ed-mais-contato",
                        onclick: move |_| mexer(rascunhos, base, Edicao::novo_contato),
                        {t("edicao.mais_contato")}
                    }
                }
                // ---------------------------------------------------------------- enderecos
                div { class: "cartao", id: "ed-enderecos",
                    h2 { {t("ficha.enderecos")} }
                    if ed.enderecos.is_empty() {
                        p { class: "suave", {t("edicao.sem_enderecos")} }
                    }
                    for (i, en) in ed.enderecos.iter().cloned().enumerate() {
                        LinhaEndereco { key: "{i}", i, en, rascunhos, base,
                            erro_cep: do_campo(&format!("enderecos.{i}.cep")),
                            erro_uf: do_campo(&format!("enderecos.{i}.uf")) }
                    }
                    button { r#type: "button", class: "botao contorno", id: "ed-mais-endereco",
                        onclick: move |_| mexer(rascunhos, base, |e| e.enderecos.push(Endereco::default())),
                        {t("edicao.mais_endereco")}
                    }
                }
                // ---------------------------------------------------------------- vinculos
                div { class: "cartao", id: "ed-vinculos",
                    h2 { if pj { {t("ficha.pessoas_da_empresa")} } else { {t("ficha.empresas")} } }
                    if pj {
                        p { class: "suave", {t("edicao.empresa_sem_vinculo")} }
                    } else {
                        for (i, v) in ed.vinculos.iter().cloned().enumerate() {
                            div { class: "linha-ed", key: "{v.empresa_id}",
                                div { class: "rotulo", "{v.nome}" }
                                Campo { rotulo: t("edicao.cargo"), erro: do_campo(&format!("vinculos.{i}.cargo")).or(do_campo(&format!("vinculos.{i}.empresa_id"))),
                                    input { class: "ed-cargo", autocomplete: "off", value: "{v.cargo}",
                                        oninput: move |x| mexer(rascunhos, base, |e| {
                                            if let Some(v) = e.vinculos.get_mut(i) { v.cargo = x.value(); }
                                        }) }
                                }
                                button { r#type: "button", class: "botao contorno ed-desvincular",
                                    onclick: move |_| mexer(rascunhos, base, |e| { if i < e.vinculos.len() { e.vinculos.remove(i); } }),
                                    {t("edicao.desvincular")}
                                }
                            }
                        }
                        BuscaEmpresa { ed: ed.clone(), rascunhos, base }
                    }
                }
            }
        }
        if conflito {
            div { class: "falha", id: "conflito", role: "alert",
                span { {t("edicao.conflito")} }
                button { r#type: "button", class: "botao", id: "recarregar",
                    onclick: move |_| {
                        let mut w = rascunhos;
                        w.write().0.remove(&id);
                        recarregar.call(());
                    },
                    {t("edicao.recarregar")}
                }
            }
        }
        if let Some(d) = duplicidade {
            div { class: "falha", id: "duplicidade", role: "alert",
                span { "{d.mensagem}" }
                for p in d.parecidas.clone() {
                    span { class: "legenda", "{p.nome} ({cat.texto(&p.motivo)})" }
                }
                button { r#type: "button", class: "botao", id: "salvar-mesmo-assim", disabled: enviando(),
                    onclick: move |_| salvar(true), {t("novo.outra_pessoa")} }
            }
        }
        if let Some(e) = geral {
            Falha { erro: e }
        }
        div { class: "barra-salvar",
            if descartando() {
                span { class: "rotulo", {t("edicao.descartar_pergunta")} }
                button { r#type: "button", class: "botao", onclick: move |_| descartando.set(false), {t("edicao.continuar")} }
                button { r#type: "button", class: "botao perigo", id: "confirmar-descartar", onclick: move |_| sair(), {t("edicao.descartar")} }
            } else {
                button { r#type: "button", class: "botao", id: "ed-cancelar",
                    onclick: move |_| if mudou { descartando.set(true) } else { sair() },
                    {t("geral.cancelar")}
                }
                // a barra fica fora do formulario (presa ao pe' da tela): o botao chama o salvar direto
                button { r#type: "button", class: "botao cheio", id: "ed-salvar",
                    disabled: enviando() || !mudou || !ed.pode_salvar(),
                    onclick: move |_| salvar(false),
                    {t("edicao.salvar")}
                }
            }
        }
    }
}

#[component]
fn Campo(#[props(into)] rotulo: String, erro: Option<String>, children: Element) -> Element {
    rsx! {
        label { class: "campo",
            span { "{rotulo}" }
            {children}
            if let Some(m) = erro { small { class: "erro-campo", "{m}" } }
        }
    }
}

#[component]
fn LinhaContato(
    i: usize,
    c: Contato,
    travado: bool,
    rascunhos: Signal<Rascunhos>,
    base: Signal<Edicao>,
    erro: Option<String>,
) -> Element {
    let tipo_entrada = match c.tipo {
        TipoContato::Email => "email",
        TipoContato::Telefone | TipoContato::Whatsapp => "tel",
        TipoContato::Site | TipoContato::Rede => "url",
    };
    rsx! {
        div { class: "linha-ed ed-contato",
            div { class: "lado-a-lado",
                label { class: "campo",
                    span { {t("edicao.tipo")} }
                    select { class: "ed-contato-tipo", disabled: travado,
                        onchange: move |v| {
                            if let Some(tp) = TipoContato::do_codigo(&v.value()) {
                                mexer(rascunhos, base, |e| if let Some(c) = e.contatos.get_mut(i) { c.tipo = tp; });
                            }
                        },
                        for tp in TipoContato::TODOS {
                            option { value: tp.codigo(), selected: c.tipo == tp, {nome_do_contato(tp)} }
                        }
                    }
                }
                label { class: "campo",
                    span { {t("edicao.rotulo")} }
                    input { class: "ed-contato-rotulo", autocomplete: "off", placeholder: t("edicao.rotulo_dica"),
                        value: "{c.rotulo}",
                        oninput: move |v| mexer(rascunhos, base, |e| if let Some(c) = e.contatos.get_mut(i) { c.rotulo = v.value(); }) }
                }
            }
            label { class: "campo",
                span { class: "so-leitor", {nome_do_contato(c.tipo)} }
                input { class: "ed-contato-valor", r#type: if travado { "text" } else { tipo_entrada },
                    autocomplete: "off", readonly: travado, value: "{c.valor}",
                    oninput: move |v| mexer(rascunhos, base, |e| if let Some(c) = e.contatos.get_mut(i) { c.valor = v.value(); }) }
                if let Some(m) = erro { small { class: "erro-campo", "{m}" } }
            }
            div { class: "acoes",
                button { r#type: "button", class: if c.principal { "chip ativo" } else { "chip" },
                    "aria-pressed": if c.principal { "true" } else { "false" },
                    onclick: move |_| mexer(rascunhos, base, |e| e.principal_contato(i)),
                    {t("edicao.principal")}
                }
                button { r#type: "button", class: "botao contorno ed-remover-contato",
                    onclick: move |_| mexer(rascunhos, base, |e| { if i < e.contatos.len() { e.contatos.remove(i); } }),
                    {t("edicao.remover")}
                }
            }
        }
    }
}

#[component]
fn LinhaEndereco(
    i: usize,
    en: Endereco,
    rascunhos: Signal<Rascunhos>,
    base: Signal<Edicao>,
    erro_cep: Option<String>,
    erro_uf: Option<String>,
) -> Element {
    // cada campo do endereco escreve no proprio pedaco da linha `i`
    let campo =
        move |nome: &'static str, valor: String, rotulo: &'static str, classe: &'static str| {
            rsx! {
                label { class: "campo {classe}",
                    span { {t(rotulo)} }
                    input { class: "ed-end-{nome}", autocomplete: "off", value: "{valor}",
                        oninput: move |v| mexer(rascunhos, base, |e| {
                            if let Some(en) = e.enderecos.get_mut(i) {
                                let alvo = match nome {
                                    "cep" => &mut en.cep,
                                    "logradouro" => &mut en.logradouro,
                                    "numero" => &mut en.numero,
                                    "complemento" => &mut en.complemento,
                                    "bairro" => &mut en.bairro,
                                    "cidade" => &mut en.cidade,
                                    "uf" => &mut en.uf,
                                    _ => &mut en.rotulo,
                                };
                                *alvo = v.value();
                            }
                        }) }
                }
            }
        };
    rsx! {
        div { class: "linha-ed ed-endereco",
            div { class: "lado-a-lado",
                {campo("cep", en.cep.clone(), "edicao.cep", "")}
                {campo("rotulo", en.rotulo.clone(), "edicao.rotulo", "")}
            }
            if let Some(m) = erro_cep { small { class: "erro-campo", "{m}" } }
            {campo("logradouro", en.logradouro.clone(), "edicao.logradouro", "")}
            div { class: "lado-a-lado",
                {campo("numero", en.numero.clone(), "edicao.numero", "")}
                {campo("complemento", en.complemento.clone(), "edicao.complemento", "")}
            }
            {campo("bairro", en.bairro.clone(), "edicao.bairro", "")}
            div { class: "lado-a-lado cidade-uf",
                {campo("cidade", en.cidade.clone(), "edicao.cidade", "")}
                {campo("uf", en.uf.clone(), "edicao.uf", "uf")}
            }
            if let Some(m) = erro_uf { small { class: "erro-campo", "{m}" } }
            div { class: "acoes",
                button { r#type: "button", class: if en.principal { "chip ativo" } else { "chip" },
                    "aria-pressed": if en.principal { "true" } else { "false" },
                    onclick: move |_| mexer(rascunhos, base, |e| e.principal_endereco(i)),
                    {t("edicao.principal")}
                }
                button { r#type: "button", class: "botao contorno ed-remover-endereco",
                    onclick: move |_| mexer(rascunhos, base, |e| { if i < e.enderecos.len() { e.enderecos.remove(i); } }),
                    {t("edicao.remover")}
                }
            }
        }
    }
}

#[component]
fn Etiquetas(
    ed: Edicao,
    todas: Vec<Etiqueta>,
    rascunhos: Signal<Rascunhos>,
    base: Signal<Edicao>,
    erro: Option<String>,
) -> Element {
    let mut digitado = use_signal(String::new);
    let mut adicionar = move |texto: String| {
        mexer(rascunhos, base, |e| {
            e.adicionar_tag(&texto);
        });
        digitado.set(String::new());
    };
    let sugeridas = sugestoes(&todas, &ed, &digitado());
    rsx! {
        div { class: "cartao", id: "ed-etiquetas",
            h2 { {t("campo.tags")} }
            div { class: "pilulas",
                for tag in ed.tags.iter().cloned() {
                    button { r#type: "button", class: "pilula p-tag tira", key: "{tag}",
                        title: t("edicao.tirar_etiqueta"),
                        onclick: move |_| {
                            let tag = tag.clone();
                            mexer(rascunhos, base, move |e| e.tags.retain(|x| *x != tag));
                        },
                        "{tag} ×"
                    }
                }
            }
            div { class: "lado-a-lado", style: "margin-top:12px",
                label { class: "campo",
                    span { class: "so-leitor", {t("edicao.nova_etiqueta")} }
                    input { id: "ed-etiqueta", autocomplete: "off", placeholder: t("edicao.nova_etiqueta"),
                        value: "{digitado}",
                        oninput: move |v| digitado.set(v.value()),
                        onkeydown: move |e: KeyboardEvent| {
                            if e.key() == Key::Enter {
                                e.prevent_default();
                                adicionar(digitado());
                            }
                        },
                    }
                }
                button { r#type: "button", class: "botao", id: "ed-adicionar-etiqueta",
                    onclick: move |_| adicionar(digitado()), {t("edicao.adicionar")} }
            }
            if let Some(m) = erro { small { class: "erro-campo", "{m}" } }
            if !sugeridas.is_empty() {
                div { class: "pilulas", id: "ed-sugestoes",
                    for s in sugeridas {
                        button { r#type: "button", class: "chip", key: "{s}",
                            onclick: move |_| adicionar(s.clone()), "+ {s}" }
                    }
                }
            }
        }
    }
}

#[component]
fn BuscaEmpresa(ed: Edicao, rascunhos: Signal<Rascunhos>, base: Signal<Edicao>) -> Element {
    let api = use_api();
    let mut texto = use_signal(String::new);
    // o use_resource abandona o pedido anterior quando o texto muda: resposta velha nunca aparece por cima
    let achadas = use_resource(move || async move {
        let t = texto();
        let t = t.trim();
        if t.chars().count() < 2 {
            return Ok(Vec::new());
        }
        esperar(250).await;
        api.ler::<Pagina<PessoaResumo>>(&format!(
            "/pessoas?tipo=pj&limite=8&texto={}",
            codificar(t)
        ))
        .await
        .map(|p| p.itens)
    });
    let estado = achadas.read().clone();
    let digitou = texto().trim().chars().count() >= 2;
    rsx! {
        label { class: "campo", style: "margin-top:12px",
            span { {t("edicao.vincular")} }
            input { id: "ed-busca-empresa", r#type: "search", autocomplete: "off",
                placeholder: t("edicao.vincular_dica"), value: "{texto}",
                oninput: move |v| texto.set(v.value()) }
        }
        match estado {
            Some(Ok(lista)) if digitou => {
                let possiveis = empresas_para_vincular(&lista, &ed);
                rsx! {
                    if possiveis.is_empty() {
                        p { class: "legenda", id: "ed-sem-empresa", {t("edicao.nenhuma_empresa")} }
                    }
                    div { class: "pilulas", id: "ed-empresas",
                        for p in possiveis {
                            button { r#type: "button", class: "chip", key: "{p.id}",
                                onclick: move |_| {
                                    let p = p.clone();
                                    mexer(rascunhos, base, move |e| { e.vincular(&p); });
                                    texto.set(String::new());
                                },
                                "+ {p.nome}"
                            }
                        }
                    }
                }
            }
            Some(Err(e)) => rsx! { Falha { erro: e } },
            _ => rsx! {},
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::pessoa::{ContatoGravado, Pessoa, Resumo360, Vinculo};

    fn ficha(tipo: TipoPessoa) -> DadosFicha {
        DadosFicha {
            pessoa: Pessoa {
                id: 7,
                tipo,
                nome: "Helena Prado".into(),
                fantasia: String::new(),
                documento: "52998224725".into(),
                nascimento: "1990-05-01".into(),
                estagio: Estagio::Interessado,
                origem: "feira de maio".into(),
                responsavel_id: Some(3),
                observacao: String::new(),
                rev: 4,
                criado_em: String::new(),
                atualizado_em: String::new(),
            },
            responsavel_nome: "Marina Souza".into(),
            contatos: vec![
                ContatoGravado {
                    id: 11,
                    tipo: TipoContato::Telefone,
                    valor: "(34) 99999-0000".into(),
                    rotulo: "casa".into(),
                    principal: true,
                },
                ContatoGravado {
                    id: 12,
                    tipo: TipoContato::Site,
                    valor: "exemplo.com.br".into(),
                    rotulo: String::new(),
                    principal: true,
                },
            ],
            enderecos: vec![],
            tags: vec!["vip".into()],
            vinculos: vec![Vinculo {
                outra_id: 20,
                outra_nome: "Padaria Aurora".into(),
                cargo: "Compras".into(),
            }],
            resumo: Resumo360::default(),
            eventos: vec![],
            eventos_proxima: None,
            mascarado: false,
        }
    }

    fn empresa(id: i64, nome: &str) -> PessoaResumo {
        PessoaResumo {
            id,
            tipo: TipoPessoa::Juridica,
            nome: nome.into(),
            fantasia: String::new(),
            estagio: Estagio::Interessado,
            telefone: String::new(),
            email: String::new(),
            tags: vec![],
            responsavel_id: None,
            atualizado_em: String::new(),
            ultimo_contato: None,
            dias_sem_contato: None,
        }
    }

    #[test]
    fn sem_mexer_nada_muda_e_o_pedido_e_a_ficha_como_veio() {
        let r = RascunhoEdicao::novo(Edicao::da_ficha(&ficha(TipoPessoa::Fisica)));
        assert!(!r.mudou());
        let e = r.atual.entrada(false);
        assert_eq!(e.rev, 4, "a revisao carregada vai junto");
        assert_eq!(e.nome, "Helena Prado");
        assert_eq!(e.origem, "feira de maio");
        assert_eq!(e.responsavel_id, Some(3));
        assert_eq!(e.contatos[0].id, Some(11), "o contato vai com o id gravado");
        assert_eq!(e.tags, ["vip"]);
        assert_eq!(e.vinculos.len(), 1);
        assert_eq!(
            (e.vinculos[0].empresa_id, e.vinculos[0].cargo.as_str()),
            (20, "Compras")
        );
        assert!(!e.ignorar_parecidas);
        assert!(r.atual.entrada(true).ignorar_parecidas);
    }

    #[test]
    fn qualquer_mudanca_que_vai_ao_servidor_conta() {
        let mut r = RascunhoEdicao::novo(Edicao::da_ficha(&ficha(TipoPessoa::Fisica)));
        r.atual.contatos[0].rotulo = "trabalho".into();
        assert!(r.mudou());
        r.atual.contatos[0].rotulo = "casa".into();
        assert!(!r.mudou(), "voltar ao valor de antes nao e' mudanca");
        r.atual.vinculos[0].cargo = "Gerente".into();
        assert!(r.mudou());
    }

    #[test]
    fn na_empresa_os_vinculos_da_ficha_sao_o_outro_lado_e_nao_vao_no_pedido() {
        let ed = Edicao::da_ficha(&ficha(TipoPessoa::Juridica));
        assert!(ed.vinculos.is_empty());
        assert!(ed.entrada(false).vinculos.is_empty());
        assert_eq!(ed.vinculos_que_saem(), 0);
    }

    #[test]
    fn virar_empresa_tira_os_vinculos_do_pedido_e_avisa_quantos() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        assert_eq!(ed.vinculos_que_saem(), 0);
        ed.tipo = TipoPessoa::Juridica;
        assert_eq!(ed.vinculos_que_saem(), 1);
        assert!(ed.entrada(false).vinculos.is_empty());
        ed.tipo = TipoPessoa::Fisica;
        assert_eq!(
            ed.entrada(false).vinculos.len(),
            1,
            "voltar a pessoa devolve"
        );
    }

    #[test]
    fn a_linha_vazia_vai_no_pedido_para_o_erro_apontar_a_linha_certa() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        ed.novo_contato();
        ed.novo_contato();
        ed.contatos[3].valor = "helena@".into();
        let e = ed.entrada(false);
        assert_eq!(e.contatos.len(), 4);
        assert_eq!(e.contatos[2].valor, "");
        assert_eq!(
            e.contatos[3].valor, "helena@",
            "o servidor diz contatos.3: e' esta linha"
        );
        ed.enderecos.push(Endereco::default());
        ed.enderecos.push(Endereco {
            cep: "1".into(),
            ..Default::default()
        });
        assert_eq!(ed.entrada(false).enderecos[1].cep, "1");
    }

    #[test]
    fn o_contato_novo_e_o_tipo_que_falta() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        ed.novo_contato();
        assert_eq!(ed.contatos[2].tipo, TipoContato::Email, "ja' tem telefone");
        assert_eq!(ed.contatos[2].id, None);
        assert!(!ed.contatos[2].principal);
        ed.contatos.clear();
        ed.novo_contato();
        assert_eq!(ed.contatos[0].tipo, TipoContato::Telefone);
    }

    #[test]
    fn principal_e_um_por_tipo() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        ed.contatos.push(Contato {
            id: None,
            tipo: TipoContato::Telefone,
            valor: "(34) 3333-0000".into(),
            rotulo: String::new(),
            principal: false,
        });
        ed.principal_contato(2);
        let p: Vec<bool> = ed.contatos.iter().map(|c| c.principal).collect();
        assert_eq!(
            p,
            [false, true, true],
            "o site continua principal do tipo dele"
        );
        ed.principal_contato(99);
        assert_eq!(ed.contatos.iter().filter(|c| c.principal).count(), 2);

        ed.enderecos = vec![
            Endereco::default(),
            Endereco::default(),
            Endereco::default(),
        ];
        ed.enderecos[0].principal = true;
        ed.principal_endereco(2);
        let p: Vec<bool> = ed.enderecos.iter().map(|e| e.principal).collect();
        assert_eq!(p, [false, false, true]);
        // o do meio: os de antes E os de depois deixam de ser principal
        ed.principal_endereco(1);
        let p: Vec<bool> = ed.enderecos.iter().map(|e| e.principal).collect();
        assert_eq!(p, [false, true, false]);
        ed.principal_endereco(5);
        assert_eq!(ed.enderecos.iter().filter(|e| e.principal).count(), 1);
    }

    #[test]
    fn etiqueta_entra_minuscula_sem_espaco_sobrando_e_sem_repetir() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        assert!(ed.adicionar_tag("  Cliente   Antigo "));
        assert!(!ed.adicionar_tag("cliente antigo"));
        assert!(!ed.adicionar_tag("VIP"));
        assert!(!ed.adicionar_tag("   "));
        assert_eq!(ed.tags, ["vip", "cliente antigo"]);
    }

    #[test]
    fn a_sugestao_tira_as_que_a_ficha_tem_e_filtra_pelo_digitado() {
        let ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        let todas: Vec<Etiqueta> = ["vip", "atacado", "varejo", "bairro"]
            .iter()
            .map(|n| Etiqueta {
                nome: n.to_string(),
                pessoas: 1,
            })
            .collect();
        assert_eq!(sugestoes(&todas, &ed, ""), ["atacado", "varejo", "bairro"]);
        assert_eq!(sugestoes(&todas, &ed, " VA "), ["varejo"]);
        let muitas: Vec<Etiqueta> = (0..20)
            .map(|i| Etiqueta {
                nome: format!("t{i}"),
                pessoas: 1,
            })
            .collect();
        assert_eq!(sugestoes(&muitas, &ed, "").len(), 8);
    }

    #[test]
    fn vinculo_nao_aceita_a_propria_ficha_pessoa_fisica_nem_repeticao() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        assert!(
            !ed.vincular(&empresa(20, "Padaria Aurora")),
            "ja' vinculada"
        );
        assert!(!ed.vincular(&empresa(7, "A propria")));
        let mut pf = empresa(30, "Ana Lima");
        pf.tipo = TipoPessoa::Fisica;
        assert!(!ed.vincular(&pf));
        assert!(ed.vincular(&empresa(31, "Lima Ltda")));
        assert_eq!(ed.vinculos[1].nome, "Lima Ltda");
        assert_eq!(ed.vinculos[1].cargo, "");
        let achadas = [
            empresa(20, "Padaria Aurora"),
            empresa(7, "A propria"),
            empresa(32, "Nova"),
        ];
        let ids: Vec<i64> = empresas_para_vincular(&achadas, &ed)
            .iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(ids, [32]);
    }

    #[test]
    fn mascarado_trava_so_telefone_e_email_gravados_e_devolve_como_veio() {
        let mut f = ficha(TipoPessoa::Fisica);
        f.mascarado = true;
        f.pessoa.documento = "529*****725".into();
        f.contatos[0].valor = "(34) 9****-**00".into();
        let mut ed = Edicao::da_ficha(&f);
        ed.novo_contato();
        assert!(ed.contato_travado(0), "telefone gravado");
        assert!(!ed.contato_travado(1), "site nao e' dado pessoal mascarado");
        assert!(!ed.contato_travado(2), "contato novo se digita");
        assert!(!ed.contato_travado(9));
        let e = ed.entrada(false);
        assert_eq!(
            e.documento, "529*****725",
            "o servidor reconhece o mascarado e mantem o gravado"
        );
        assert_eq!(
            (e.contatos[0].id, e.contatos[0].valor.as_str()),
            (Some(11), "(34) 9****-**00")
        );
        let sem = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        assert!(!sem.contato_travado(0));
    }

    #[test]
    fn o_responsavel_que_saiu_continua_na_lista_com_aviso() {
        let ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        let ativos = vec![Responsavel {
            id: 5,
            nome: "Zeca".into(),
        }];
        let v = opcoes_de_responsavel(&ativos, &ed);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0, 3);
        assert!(v[0].1.contains("Marina Souza"), "{}", v[0].1);
        assert_ne!(v[0].1, "Marina Souza", "marcado como inativo");
        let com = vec![Responsavel {
            id: 3,
            nome: "Marina Souza".into(),
        }];
        assert_eq!(
            opcoes_de_responsavel(&com, &ed),
            [(3, "Marina Souza".to_string())]
        );
        let mut sem = ed.clone();
        sem.responsavel_id = None;
        assert_eq!(opcoes_de_responsavel(&ativos, &sem).len(), 1);
    }

    #[test]
    fn origem_fora_da_lista_continua_oferecida() {
        assert_eq!(opcoes_de_origem("").len(), ORIGENS.len());
        assert_eq!(opcoes_de_origem("site").len(), ORIGENS.len());
        let v = opcoes_de_origem("feira de maio");
        assert_eq!(v.len(), ORIGENS.len() + 1);
        assert_eq!(v[0], "feira de maio");
    }

    #[test]
    fn so_salva_com_nome() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        assert!(ed.pode_salvar());
        ed.nome = "   ".into();
        assert!(!ed.pode_salvar());
    }
}
