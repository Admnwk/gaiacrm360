// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A lista de pessoas e empresas: busca, estagio e "carregar mais" por cursor.
//!
//! A busca espera a pessoa parar de digitar (300 ms) e a resposta de uma busca antiga nunca aparece por cima da
//! nova: o pedido antigo e' descartado quando o filtro muda, e a pagina seguinte so' entra se o filtro ainda for
//! o mesmo de quando ela foi pedida.

use crm360_tipos::acesso::Permissao;
use crm360_tipos::campo::{CampoDef, Campos, TipoCampo, ValorCampo};
use crm360_tipos::pessoa::{
    BuscaPessoas, ContagemPessoas, Estagio, Etiqueta, FaixaContato, Pagina, PessoaResumo,
    Responsavel, TipoPessoa,
};
use dioxus::prelude::*;

use crate::api::{esperar, use_api, ErroApi};
use crate::entrar::Falha;
use crate::extras::exibir;
use crate::formato::{
    classe_da_categoria, classe_do_estagio, codificar, cor_do_estagio, data_do_dia,
    dias_sem_contato, iniciais, nome_da_origem, nome_do_estagio, tom_dos_dias,
};
use crate::lote::FolhaLote;
use crate::segmentos::{Edicao, Editor, Seletor};
use crate::textos::t;
use crate::{use_eu, FolhaAberta, Rota};
use crm360_tipos::segmento::Segmentos;

/// O filtro da lista.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Filtro {
    pub(crate) texto: String,
    pub(crate) estagio: Option<Estagio>,
    pub(crate) tag: Option<String>,
    /// O filtro por campo customizado (vazio = nenhum).
    pub(crate) campo: FiltroCampo,
    /// So' quem atende este segmento (junta com o resto).
    pub(crate) segmento: Option<i64>,
    /// O recorte que veio de um numero do painel.
    pub(crate) recorte: Recorte,
}

/// O recorte que um numero do painel abre: responsavel, dias de cadastro, origem e faixa de dias sem contato. Cada
/// pedaco aparece como chip e sai sozinho.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Recorte {
    pub(crate) responsavel: Option<i64>,
    pub(crate) criada_de: String,
    pub(crate) criada_ate: String,
    /// `Some("")` = so' as sem origem.
    pub(crate) origem: Option<String>,
    pub(crate) contato: Option<FaixaContato>,
}

/// Um pedaco do recorte (para tirar so' ele).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PecaRecorte {
    Responsavel,
    Cadastro,
    Origem,
    Contato,
}

impl Recorte {
    /// O recorte da busca que o painel montou.
    pub(crate) fn da_busca(b: &BuscaPessoas) -> Self {
        Self {
            responsavel: b.responsavel_id,
            criada_de: b.criada_de.clone(),
            criada_ate: b.criada_ate.clone(),
            origem: b.origem.clone(),
            contato: b.contato,
        }
    }

    /// Algum pedaco ligado.
    pub(crate) fn ligado(&self) -> bool {
        *self != Recorte::default()
    }

    /// Os pedacos na busca (o mesmo que vai na URL).
    pub(crate) fn na_busca(&self, b: &mut BuscaPessoas) {
        b.responsavel_id = self.responsavel;
        b.criada_de = self.criada_de.clone();
        b.criada_ate = self.criada_ate.clone();
        b.origem = self.origem.clone();
        b.contato = self.contato;
    }

    /// Os pedacos como parametros da URL (cada um com `&` na frente).
    pub(crate) fn parametros(&self) -> String {
        let mut c = String::new();
        if let Some(r) = self.responsavel {
            c.push_str(&format!("&responsavel_id={r}"));
        }
        if !self.criada_de.is_empty() {
            c.push_str(&format!("&criada_de={}", codificar(&self.criada_de)));
        }
        if !self.criada_ate.is_empty() {
            c.push_str(&format!("&criada_ate={}", codificar(&self.criada_ate)));
        }
        if let Some(o) = &self.origem {
            c.push_str(&format!("&origem={}", codificar(o)));
        }
        if let Some(f) = self.contato {
            c.push_str(&format!("&contato={}", f.codigo()));
        }
        c
    }

    /// Os chips: o pedaco e o texto dele.
    pub(crate) fn chips(&self, responsaveis: &[Responsavel]) -> Vec<(PecaRecorte, String)> {
        let mut v = Vec::new();
        if let Some(r) = self.responsavel {
            let nome = responsaveis
                .iter()
                .find(|x| x.id == r)
                .map(|x| x.nome.clone())
                .unwrap_or_else(|| format!("#{r}"));
            v.push((
                PecaRecorte::Responsavel,
                t("recorte.responsavel").replace("{nome}", &nome),
            ));
        }
        if !self.criada_de.is_empty() || !self.criada_ate.is_empty() {
            v.push((
                PecaRecorte::Cadastro,
                texto_de_dias("recorte.cadastro", &self.criada_de, &self.criada_ate),
            ));
        }
        if let Some(o) = &self.origem {
            let nome = if o.is_empty() {
                t("painel.sem_origem").to_string()
            } else {
                nome_da_origem(o)
            };
            v.push((
                PecaRecorte::Origem,
                t("recorte.origem").replace("{o}", &nome),
            ));
        }
        if let Some(f) = self.contato {
            v.push((
                PecaRecorte::Contato,
                t("recorte.contato").replace("{f}", nome_da_faixa(f)),
            ));
        }
        v
    }

    /// Tira um pedaco.
    pub(crate) fn tirar(&mut self, p: PecaRecorte) {
        match p {
            PecaRecorte::Responsavel => self.responsavel = None,
            PecaRecorte::Cadastro => {
                self.criada_de.clear();
                self.criada_ate.clear();
            }
            PecaRecorte::Origem => self.origem = None,
            PecaRecorte::Contato => self.contato = None,
        }
    }
}

/// Os dias de um filtro "de/ate" no texto da chave (`{d}`): um dia so', de-a, desde ou ate'.
pub(crate) fn texto_de_dias(chave: &str, de: &str, ate: &str) -> String {
    let dias = match (de.is_empty(), ate.is_empty()) {
        (false, false) if de == ate => t("recorte.no_dia").replace("{de}", &data_do_dia(de)),
        (false, false) => t("recorte.de_a")
            .replace("{de}", &data_do_dia(de))
            .replace("{ate}", &data_do_dia(ate)),
        (false, true) => t("recorte.desde").replace("{de}", &data_do_dia(de)),
        _ => t("recorte.ate").replace("{ate}", &data_do_dia(ate)),
    };
    t(chave).replace("{d}", &dias)
}

/// O nome da faixa de dias sem contato (o mesmo do painel).
pub(crate) fn nome_da_faixa(f: FaixaContato) -> &'static str {
    match f {
        FaixaContato::Ate7 => t("painel.ate_7"),
        FaixaContato::De8a30 => t("painel.de_8_a_30"),
        FaixaContato::De31a90 => t("painel.de_31_a_90"),
        FaixaContato::MaisDe90 => t("painel.mais_de_90"),
        FaixaContato::Nunca => t("painel.nunca"),
    }
}

/// Quantas pessoas o filtro pega, por extenso.
pub(crate) fn texto_da_contagem(n: i64) -> String {
    match n {
        0 => t("pessoas.contagem_0").to_string(),
        1 => t("pessoas.contagem_1").to_string(),
        n => t("pessoas.contagem").replace("{n}", &n.to_string()),
    }
}

/// O filtro por um campo customizado: a chave e a condicao.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct FiltroCampo {
    pub(crate) chave: String,
    /// `v:<valor>` (opcao, sim/nao), `faixa`, `com` ou `sem`.
    pub(crate) condicao: String,
    pub(crate) de: String,
    pub(crate) ate: String,
}

impl Filtro {
    /// Algum filtro ligado (para o vazio dizer "ninguem com este filtro" e oferecer limpar).
    pub(crate) fn filtrando(&self) -> bool {
        !self.texto.trim().is_empty()
            || self.estagio.is_some()
            || self.tag.is_some()
            || !self.campo.chave.is_empty()
            || self.segmento.is_some()
            || self.recorte.ligado()
    }
}

/// Quantos campos cabem como coluna (o mesmo teto do servidor).
pub(crate) const MAX_COLUNAS: usize = 3;
/// Onde o navegador guarda as colunas escolhidas.
pub(crate) const CHAVE_COLUNAS: &str = "crm360_pessoas_colunas";

/// As condicoes do filtro pelo tipo do campo: `(valor do seletor, texto)`. Sem dado pessoal (`ver_pii` falso), o
/// campo sensivel so' filtra por ter ou nao ter valor (o servidor recusa o resto).
pub(crate) fn condicoes(d: &CampoDef, ver_pii: bool) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = match d.tipo {
        _ if d.sensivel && !ver_pii => Vec::new(),
        TipoCampo::Opcao => d
            .opcoes
            .iter()
            .filter(|o| o.ativa)
            .map(|o| (format!("v:{}", o.chave), o.rotulo.clone()))
            .collect(),
        TipoCampo::SimNao => vec![
            ("v:sim".into(), t("extra.sim").into()),
            ("v:nao".into(), t("extra.nao").into()),
        ],
        TipoCampo::Numero | TipoCampo::Moeda | TipoCampo::Data => {
            vec![("faixa".into(), t("pessoas.campo_faixa").into())]
        }
        TipoCampo::Texto => Vec::new(),
    };
    v.push(("com".into(), t("pessoas.campo_com").into()));
    v.push(("sem".into(), t("pessoas.campo_sem").into()));
    v
}

/// O filtro com o campo escolhido: a primeira condicao dele ja' vale (a faixa espera os limites).
pub(crate) fn com_campo(campos: &[CampoDef], chave: &str, ver_pii: bool) -> FiltroCampo {
    let condicao = campos
        .iter()
        .find(|d| d.chave == chave)
        .and_then(|d| condicoes(d, ver_pii).into_iter().next())
        .map(|c| c.0)
        .unwrap_or_default();
    FiltroCampo {
        chave: chave.to_string(),
        condicao,
        ..Default::default()
    }
}

/// Os parametros do filtro por campo na URL; faixa sem nenhum limite ainda nao filtra.
fn parametros_do_campo(f: &FiltroCampo) -> String {
    if f.chave.is_empty() {
        return String::new();
    }
    let campo = format!("&campo={}", codificar(&f.chave));
    match f.condicao.as_str() {
        "com" => format!("{campo}&campo_vazio=false"),
        "sem" => format!("{campo}&campo_vazio=true"),
        "faixa" => {
            let mut s = String::new();
            for (nome, v) in [("campo_de", &f.de), ("campo_ate", &f.ate)] {
                if !v.trim().is_empty() {
                    s.push_str(&format!("&{nome}={}", codificar(v.trim())));
                }
            }
            if s.is_empty() {
                s
            } else {
                format!("{campo}{s}")
            }
        }
        c => match c.strip_prefix("v:") {
            Some(v) => format!("{campo}&campo_valor={}", codificar(v)),
            None => String::new(),
        },
    }
}

/// As colunas guardadas que ainda existem (campo apagado ou desativado sai), na ordem guardada.
pub(crate) fn colunas_validas(guardadas: &[String], campos: &[CampoDef]) -> Vec<String> {
    guardadas
        .iter()
        .filter(|k| campos.iter().any(|d| &d.chave == *k))
        .take(MAX_COLUNAS)
        .cloned()
        .collect()
}

/// Liga ou desliga a coluna; cheia, a nova nao entra.
pub(crate) fn alternar_coluna(colunas: &[String], chave: &str) -> Vec<String> {
    if colunas.iter().any(|k| k == chave) {
        colunas.iter().filter(|k| *k != chave).cloned().collect()
    } else if colunas.len() < MAX_COLUNAS {
        let mut v = colunas.to_vec();
        v.push(chave.to_string());
        v
    } else {
        colunas.to_vec()
    }
}

/// As colunas da linha: `Rotulo: valor`, o oculto dito, o vazio de fora.
pub(crate) fn resumo_das_colunas(campos: &[ValorCampo]) -> String {
    campos
        .iter()
        .filter_map(|c| {
            let v = if c.oculto {
                t("pessoas.coluna_oculta").to_string()
            } else {
                exibir(c)
            };
            (!v.is_empty()).then(|| format!("{}: {v}", c.rotulo))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Quantas etiquetas aparecem como atalho de filtro.
const ETIQUETAS_NA_LISTA: usize = 12;

/// As etiquetas oferecidas como filtro: as mais usadas e, se a escolhida nao estiver entre elas, ela tambem
/// (escolhida pela ficha, ela pode ser pouco usada).
pub(crate) fn etiquetas_do_filtro(todas: &[Etiqueta], escolhida: Option<&str>) -> Vec<String> {
    let mut v: Vec<String> = todas
        .iter()
        .take(ETIQUETAS_NA_LISTA)
        .map(|e| e.nome.clone())
        .collect();
    if let Some(e) = escolhida {
        if !v.iter().any(|x| x == e) {
            v.insert(0, e.to_string());
        }
    }
    v
}

/// O erro e' do segmento escolhido (orfao, oculto, arquivado): tentar de novo da' o mesmo.
pub(crate) fn nao_roda(e: &ErroApi) -> bool {
    e.codigo.starts_with("segmento.") || e.status == 404
}

/// Quantas linhas por pedido.
const POR_PAGINA: i64 = 30;

/// O caminho da API para o filtro, as colunas e o cursor.
pub(crate) fn caminho(f: &Filtro, colunas: &[String], antes_de: Option<i64>) -> String {
    let mut c = format!("/pessoas?limite={POR_PAGINA}");
    let texto = f.texto.trim();
    if !texto.is_empty() {
        c.push_str(&format!("&texto={}", codificar(texto)));
    }
    if let Some(e) = f.estagio {
        c.push_str(&format!("&estagio={}", e.codigo()));
    }
    if let Some(tag) = &f.tag {
        c.push_str(&format!("&tag={}", codificar(tag)));
    }
    c.push_str(&parametros_do_campo(&f.campo));
    if let Some(s) = f.segmento {
        c.push_str(&format!("&segmento_id={s}"));
    }
    c.push_str(&f.recorte.parametros());
    if !colunas.is_empty() {
        c.push_str(&format!("&colunas={}", codificar(&colunas.join(","))));
    }
    if let Some(a) = antes_de {
        c.push_str(&format!("&antes_de={a}"));
    }
    c
}

/// O caminho da contagem do filtro (sem colunas nem cursor).
pub(crate) fn caminho_da_contagem(f: &Filtro) -> String {
    caminho(f, &[], None).replacen(
        &format!("/pessoas?limite={POR_PAGINA}&"),
        "/pessoas/contagem?",
        1,
    )
}

/// As paginas que vieram depois da primeira.
///
/// Cada troca de filtro abre uma geracao nova; a pagina pedida numa geracao anterior e' descartada quando chega.
/// Comparar o filtro nao bastaria: "a" -> "ab" -> "a" volta ao mesmo filtro, e a pagina 3 pedida antes entraria
/// sem a pagina 2.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Seguintes {
    pub(crate) geracao: u32,
    pub(crate) itens: Vec<PessoaResumo>,
    pub(crate) proxima: Option<Option<i64>>,
}

impl Seguintes {
    /// O filtro mudou: esquece as paginas e abre uma geracao nova.
    pub(crate) fn recomecar(&mut self) {
        *self = Seguintes {
            geracao: self.geracao.wrapping_add(1),
            ..Default::default()
        };
    }

    /// Junta a pagina pedida na geracao `geracao`; de outra geracao, ela e' descartada.
    pub(crate) fn juntar(&mut self, geracao: u32, p: Pagina<PessoaResumo>) {
        if geracao != self.geracao {
            return;
        }
        self.itens.extend(p.itens);
        self.proxima = Some(p.proxima);
    }

    /// As linhas e o cursor, a partir da primeira pagina.
    pub(crate) fn com_a_primeira(
        &self,
        primeira: &Pagina<PessoaResumo>,
    ) -> (Vec<PessoaResumo>, Option<i64>) {
        let mut linhas = primeira.itens.clone();
        match self.proxima {
            Some(cursor) => {
                linhas.extend(self.itens.iter().cloned());
                (linhas, cursor)
            }
            None => (linhas, primeira.proxima),
        }
    }
}

#[component]
pub(crate) fn Pessoas() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut folha = use_context::<Signal<FolhaAberta>>();
    let mut filtro = use_context::<Signal<Filtro>>();
    let mut seguintes = use_signal(Seguintes::default);
    let mut etiquetas = use_resource(move || async move {
        api.ler::<Vec<Etiqueta>>("/etiquetas")
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });
    let mut limpar = move || {
        filtro.set(Filtro::default());
        seguintes.write().recomecar();
    };
    let mut carregando_mais = use_signal(|| false);
    let mut erro_mais = use_signal(|| None::<ErroApi>);
    // os campos customizados ativos da ficha (para o filtro e as colunas); sem eles, nada aparece
    let definidos = use_resource(move || async move {
        api.ler::<Campos>("/campos?alvo=pessoa")
            .await
            .map(|c| c.itens.into_iter().filter(|d| d.ativo).collect::<Vec<_>>())
            .map_err(|e| api.faltou(e))
            .ok()
    });
    let mut guardadas = use_signal(|| {
        crate::plataforma::guardado(CHAVE_COLUNAS)
            .map(|v| {
                v.split(',')
                    .filter(|k| !k.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    });
    // so' vai a coluna que ainda existe; ate' os campos chegarem, nenhuma
    let colunas = use_memo(move || match &*definidos.read() {
        Some(Some(d)) => colunas_validas(&guardadas(), d),
        _ => Vec::new(),
    });

    // os segmentos com a contagem de agora; salvar ou arquivar pede de novo
    let mut recarga = use_signal(|| 0_u32);
    let segmentos = use_resource(move || async move {
        let _ = recarga();
        api.ler::<Segmentos>("/segmentos")
            .await
            .map_err(|e| api.faltou(e))
            .ok()
    });
    let mut edicao = use_signal(|| None::<Edicao>);
    let mut lote_aberto = use_signal(|| false);

    let mut primeira = use_resource(move || async move {
        let f = filtro();
        let colunas = colunas();
        if !f.texto.trim().is_empty() {
            esperar(300).await;
        }
        api.ler::<Pagina<PessoaResumo>>(&caminho(&f, &colunas, None))
            .await
    });

    // quantas pessoas o filtro pega: o numero do cartao do painel que abriu a lista
    let contagem = use_resource(move || async move {
        let f = filtro();
        if !f.filtrando() {
            return None;
        }
        if !f.texto.trim().is_empty() {
            esperar(300).await;
        }
        api.ler::<ContagemPessoas>(&caminho_da_contagem(&f))
            .await
            .map_err(|e| api.faltou(e))
            .ok()
            .map(|c| c.pessoas)
    });
    let responsaveis = use_resource(move || async move {
        api.ler::<Vec<Responsavel>>("/responsaveis")
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });

    let carregar_mais = move |cursor: i64| async move {
        if carregando_mais() {
            return;
        }
        carregando_mais.set(true);
        erro_mais.set(None);
        let geracao = seguintes.peek().geracao;
        match api
            .ler::<Pagina<PessoaResumo>>(&caminho(&filtro.peek(), &colunas.peek(), Some(cursor)))
            .await
        {
            Ok(p) => seguintes.write().juntar(geracao, p),
            Err(e) => erro_mais.set(Some(e)),
        }
        carregando_mais.set(false);
    };

    let f = filtro();
    let chips: [(Option<Estagio>, &str); 5] = [
        (None, t("pessoas.todas")),
        (Some(Estagio::Interessado), t("estagio.interessados")),
        (Some(Estagio::EmNegociacao), t("estagio.em_negociacao")),
        (Some(Estagio::Cliente), t("estagio.clientes")),
        (Some(Estagio::Inativo), t("estagio.inativos")),
    ];
    let pode_criar = eu.perfil.pode(Permissao::PessoaEscrever);
    let etiquetas_da_lista = etiquetas_do_filtro(
        &etiquetas.read().clone().unwrap_or_default(),
        f.tag.as_deref(),
    );

    rsx! {
        div { class: "cabeca quebra",
            h1 { {t("pessoas.titulo")} }
            div { class: "acoes",
                if pode_criar {
                    button { class: "botao contorno pequeno", id: "abrir-lote", onclick: move |_| lote_aberto.set(true), {t("lote.abrir")} }
                }
                if eu.perfil.pode(Permissao::CampoConfigurar) {
                    Link { class: "botao contorno pequeno", id: "ir-campos", to: Rota::ConfigurarCampos {}, {t("extra.config_link")} }
                }
                if eu.perfil.pode(Permissao::PessoaImportar) {
                    Link { class: "botao contorno pequeno", id: "ir-importar", to: Rota::Importar {}, {t("pessoas.importar")} }
                }
                if eu.perfil.pode(Permissao::PessoaExportar) && eu.perfil.pode(Permissao::DadoPessoalVer) {
                    crate::arquivo::LinkDeArquivo { class: "botao contorno pequeno", id: "exportar", caminho: "/api/v1/pessoas/exportar", nome: "pessoas.csv", {t("pessoas.exportar")} }
                }
            }
        }
        Seletor {
            lista: segmentos.read().clone().flatten(),
            escolhido: f.segmento,
            filtro: f.clone(),
            escolher: move |s: Option<i64>| {
                filtro.write().segmento = s;
                edicao.set(None);
                seguintes.write().recomecar();
            },
            editar: move |e: Edicao| edicao.set(Some(e)),
        }
        if lote_aberto() {
            FolhaLote {
                filtro: f.clone(),
                feito: move |_| {
                    seguintes.write().recomecar();
                    primeira.restart();
                    etiquetas.restart();
                    recarga += 1;
                },
                fechar: move |_| lote_aberto.set(false),
            }
        }
        if let Some(e) = edicao() {
            Editor {
                key: "{e.alterar.map_or(0, |a| a.0)}-{e.alterar.map_or(0, |a| a.1)}",
                edicao: e,
                campos: match definidos.read().clone() { Some(Some(d)) => d, _ => Vec::new() },
                ver_pii: eu.perfil.pode(Permissao::DadoPessoalVer),
                texto_na_busca: !f.texto.trim().is_empty(),
                salvo: move |id: Option<i64>| {
                    edicao.set(None);
                    recarga += 1;
                    filtro.write().segmento = id;
                    seguintes.write().recomecar();
                },
                fechar: move |_| edicao.set(None),
            }
        }
        label { class: "campo busca-lista",
            span { class: "so-leitor", {t("pessoas.buscar")} }
            input {
                id: "buscar",
                r#type: "search",
                placeholder: t("pessoas.buscar_dica"),
                autocomplete: "off",
                value: "{f.texto}",
                oninput: move |e| {
                    filtro.write().texto = e.value();
                    seguintes.write().recomecar();
                },
            }
        }
        div { class: "chips", role: "group",
            for (estagio, nome) in chips {
                button {
                    class: if f.estagio == estagio { "chip ativo" } else { "chip" },
                    "aria-pressed": if f.estagio == estagio { "true" } else { "false" },
                    onclick: move |_| {
                        filtro.write().estagio = estagio;
                        seguintes.write().recomecar();
                    },
                    "{nome}"
                }
            }
        }
        if !etiquetas_da_lista.is_empty() {
            div { class: "chips", role: "group", id: "filtro-etiquetas",
                for tag in etiquetas_da_lista {
                    button {
                        class: if f.tag.as_deref() == Some(tag.as_str()) { "chip etiqueta ativo" } else { "chip etiqueta" },
                        "aria-pressed": if f.tag.as_deref() == Some(tag.as_str()) { "true" } else { "false" },
                        onclick: move |_| {
                            let mut w = filtro.write();
                            // a mesma etiqueta de novo desliga o filtro
                            w.tag = if w.tag.as_deref() == Some(tag.as_str()) { None } else { Some(tag.clone()) };
                            drop(w);
                            seguintes.write().recomecar();
                        },
                        "{tag}"
                    }
                }
            }
        }
        if let Some(Some(defs)) = definidos.read().clone() {
            if !defs.is_empty() {
                PorCampo {
                    defs,
                    atual: f.campo.clone(),
                    colunas: colunas(),
                    mudar: move |c: FiltroCampo| {
                        filtro.write().campo = c;
                        seguintes.write().recomecar();
                    },
                    alternar: move |chave: String| {
                        let nova = alternar_coluna(&colunas.peek(), &chave);
                        crate::plataforma::guardar(CHAVE_COLUNAS, &nova.join(","));
                        guardadas.set(nova);
                        seguintes.write().recomecar();
                    },
                    ver_pii: eu.perfil.pode(Permissao::DadoPessoalVer),
                }
            }
        }
        if f.recorte.ligado() {
            div { class: "chips", role: "group", id: "recorte", "aria-label": t("recorte.titulo"),
                for (peca, texto) in f.recorte.chips(&responsaveis.read().clone().unwrap_or_default()) {
                    button {
                        class: "chip ativo",
                        title: t("recorte.tirar"),
                        onclick: move |_| {
                            filtro.write().recorte.tirar(peca);
                            seguintes.write().recomecar();
                        },
                        "{texto} "
                        span { "aria-hidden": "true", "\u{d7}" }
                    }
                }
            }
        }
        if f.filtrando() {
            div { class: "acoes",
                if let Some(Some(n)) = contagem() {
                    span { class: "suave", id: "contagem", {texto_da_contagem(n)} }
                }
                button { class: "link", id: "limpar-filtros", onclick: move |_| limpar(), {t("pessoas.limpar_filtros")} }
            }
        }
        match &*primeira.read() {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! {
                div { class: "cartao",
                    Falha { erro: e.clone() }
                    // o segmento que nao roda nao melhora tentando de novo: o caminho e' editar ou trocar
                    if !nao_roda(e) {
                        button { class: "botao", onclick: move |_| primeira.restart(), {t("geral.tentar_de_novo")} }
                    }
                }
            },
            Some(Ok(p)) => {
                let (linhas, proxima) = seguintes.read().com_a_primeira(p);
                let filtrando = f.filtrando();
                rsx! {
                    if linhas.is_empty() {
                        div { class: "cartao vazio", id: "vazio",
                            if filtrando {
                                p { {t("pessoas.nada_encontrado")} }
                                button { class: "botao", id: "vazio-limpar", onclick: move |_| limpar(), {t("pessoas.limpar_filtros")} }
                            } else {
                                h2 { {t("pessoas.vazia")} }
                                p { class: "suave", {t("pessoas.vazia_detalhe")} }
                                if pode_criar {
                                    button {
                                        class: "botao cheio",
                                        onclick: move |_| folha.set(FolhaAberta(true)),
                                        {t("pessoas.cadastrar_primeira")}
                                    }
                                }
                            }
                        }
                    } else {
                        div { class: "cartao lista", id: "lista",
                            for p in linhas {
                                Linha { key: "{p.id}", p }
                            }
                        }
                        if let Some(cursor) = proxima {
                            div { class: "acoes centro-h",
                                button {
                                    class: "botao",
                                    id: "mais",
                                    disabled: carregando_mais(),
                                    onclick: move |_| carregar_mais(cursor),
                                    {t("pessoas.carregar_mais")}
                                }
                            }
                        }
                        if let Some(e) = erro_mais() {
                            Falha { erro: e }
                        }
                    }
                }
            }
        }
    }
}

/// Um limite da faixa ("de" ou "ate"). O que a pessoa digita fica no rascunho e so' vira filtro no Enter ou ao sair
/// do campo. Preso so' ao filtro aplicado, o campo voltava vazio quando a lista chegava no meio da digitacao (o
/// redesenho regrava o valor).
#[component]
fn LimiteDaFaixa(
    id: &'static str,
    nome: String,
    data: bool,
    aplicado: String,
    aplicar: Callback<String>,
) -> Element {
    let mut rascunho = use_signal(move || aplicado);
    let (meia, ver) = crate::datas::use_meia_data(id);
    rsx! {
        label { class: "campo",
            span { "{nome}" }
            input {
                id: "{id}",
                r#type: if data { "date" } else { "text" },
                inputmode: if data { "" } else { "decimal" },
                value: "{rascunho}",
                oninput: move |ev: FormEvent| rascunho.set(ev.value()),
                onchange: move |ev: FormEvent| aplicar.call(ev.value()),
                onblur: move |_| ver.call(()),
            }
            if meia() { small { class: "erro-campo", {t("data.filtro_pela_metade")} } }
        }
    }
}

/// "Campos customizados": filtrar por um campo e escolher ate' 3 como coluna da lista.
#[component]
fn PorCampo(
    defs: Vec<CampoDef>,
    atual: FiltroCampo,
    colunas: Vec<String>,
    mudar: Callback<FiltroCampo>,
    alternar: Callback<String>,
    ver_pii: bool,
) -> Element {
    let escolhido = defs.iter().find(|d| d.chave == atual.chave).cloned();
    // aberto ou fechado e' da pessoa: nasce aberto se ja' ha' filtro ou coluna e nao muda sozinho a cada resposta
    let inicial = !atual.chave.is_empty() || !colunas.is_empty();
    let mut aberto = use_signal(move || inicial);
    let cheio = colunas.len() >= MAX_COLUNAS;
    let defs_escolha = defs.clone();
    rsx! {
        details { class: "cartao suave por-campo", id: "por-campo", open: aberto(),
            summary {
                onclick: move |ev: MouseEvent| {
                    ev.prevent_default();
                    aberto.toggle();
                },
                {t("pessoas.por_campo")}
            }
            div { class: "linha-campo",
                label { class: "campo",
                    span { {t("pessoas.filtrar_por")} }
                    select {
                        id: "filtro-campo",
                        onchange: move |ev: FormEvent| mudar.call(com_campo(&defs_escolha, &ev.value(), ver_pii)),
                        option { value: "", selected: atual.chave.is_empty(), {t("pessoas.nenhum_campo")} }
                        for d in defs.iter() {
                            option { value: "{d.chave}", selected: atual.chave == d.chave, "{d.rotulo}" }
                        }
                    }
                }
                if let Some(d) = escolhido.clone() {
                    label { class: "campo",
                        span { {t("pessoas.condicao")} }
                        select {
                            id: "filtro-condicao",
                            onchange: {
                                let atual = atual.clone();
                                move |ev: FormEvent| mudar.call(FiltroCampo { condicao: ev.value(), de: String::new(), ate: String::new(), ..atual.clone() })
                            },
                            for (v, nome) in condicoes(&d, ver_pii) {
                                option { value: "{v}", selected: atual.condicao == v, "{nome}" }
                            }
                        }
                    }
                }
            }
            if let (Some(d), true) = (escolhido, atual.condicao == "faixa") {
                div { class: "lado-a-lado",
                    for (nome, id, valor) in [(t("pessoas.campo_de"), "filtro-de", atual.de.clone()), (t("pessoas.campo_ate"), "filtro-ate", atual.ate.clone())] {
                        LimiteDaFaixa {
                            // outro campo = limite novo, com o rascunho vazio
                            key: "{atual.chave}-{id}",
                            id,
                            nome,
                            data: d.tipo == TipoCampo::Data,
                            aplicado: valor,
                            aplicar: {
                                let atual = atual.clone();
                                move |v: String| {
                                    let mut n = atual.clone();
                                    if id == "filtro-de" { n.de = v } else { n.ate = v }
                                    mudar.call(n);
                                }
                            },
                        }
                    }
                }
            }
            p { class: "legenda", {t("pessoas.colunas_dica")} }
            div { class: "chips", role: "group", id: "colunas-campo",
                for d in defs.iter() {
                    {
                        let ligada = colunas.contains(&d.chave);
                        let chave = d.chave.clone();
                        rsx! {
                            button {
                                class: if ligada { "chip ativo" } else { "chip" },
                                "aria-pressed": if ligada { "true" } else { "false" },
                                "data-coluna": "{d.chave}",
                                disabled: cheio && !ligada,
                                onclick: move |_| alternar.call(chave.clone()),
                                "{d.rotulo}"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Linha(p: PessoaResumo) -> Element {
    let colunas = resumo_das_colunas(&p.campos);
    let legenda = {
        let mut partes: Vec<String> = Vec::new();
        if !p.fantasia.is_empty() {
            partes.push(p.fantasia.clone());
        } else if p.tipo == TipoPessoa::Juridica {
            partes.push(t("pessoas.empresa").into());
        }
        if !p.telefone.is_empty() {
            partes.push(p.telefone.clone());
        } else if !p.email.is_empty() {
            partes.push(p.email.clone());
        }
        partes.join(" · ")
    };
    rsx! {
        Link { class: "linha {cor_do_estagio(p.estagio)}", to: Rota::Ficha { id: p.id },
            div { class: "avatar {classe_da_categoria(p.id)}", "aria-hidden": "true", {iniciais(&p.nome)} }
            div { class: "meio",
                div { b { "{p.nome}" } }
                div { class: "legenda",
                    if p.exemplo { crate::exemplos::SeloExemplo {} " " }
                    "{legenda}"
                }
                if !colunas.is_empty() {
                    div { class: "legenda colunas-da-linha", "{colunas}" }
                }
            }
            div { class: "lado",
                span { class: "pilula estagio {classe_do_estagio(p.estagio)} {cor_do_estagio(p.estagio)}", {nome_do_estagio(p.estagio)} }
                div { class: "legenda {tom_dos_dias(p.dias_sem_contato)}", {dias_sem_contato(p.dias_sem_contato)} }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pessoa(id: i64) -> PessoaResumo {
        PessoaResumo {
            id,
            tipo: TipoPessoa::Fisica,
            nome: format!("P{id}"),
            fantasia: String::new(),
            estagio: Estagio::Interessado,
            telefone: String::new(),
            email: String::new(),
            tags: vec![],
            responsavel_id: None,
            atualizado_em: String::new(),
            ultimo_contato: None,
            dias_sem_contato: None,
            campos: vec![],
            exemplo: false,
        }
    }

    fn pagina(ids: &[i64], proxima: Option<i64>) -> Pagina<PessoaResumo> {
        Pagina {
            itens: ids.iter().map(|i| pessoa(*i)).collect(),
            proxima,
        }
    }

    fn ids(linhas: &[PessoaResumo]) -> Vec<i64> {
        linhas.iter().map(|p| p.id).collect()
    }

    #[test]
    fn o_caminho_leva_so_o_que_foi_filtrado() {
        assert_eq!(caminho(&Filtro::default(), &[], None), "/pessoas?limite=30");
        let f = Filtro {
            texto: "  são paulo ".into(),
            estagio: Some(Estagio::EmNegociacao),
            tag: Some("cliente antigo".into()),
            campo: FiltroCampo::default(),
            segmento: Some(5),
            recorte: Recorte::default(),
        };
        assert_eq!(
            caminho(&f, &[], Some(41)),
            "/pessoas?limite=30&texto=s%C3%A3o%20paulo&estagio=em_negociacao&tag=cliente%20antigo&segmento_id=5&antes_de=41"
        );
    }

    fn com(chave: &str, condicao: &str, de: &str, ate: &str) -> Filtro {
        Filtro {
            campo: FiltroCampo {
                chave: chave.into(),
                condicao: condicao.into(),
                de: de.into(),
                ate: ate.into(),
            },
            ..Default::default()
        }
    }

    #[test]
    fn o_filtro_por_campo_e_as_colunas_vao_na_url() {
        let base = "/pessoas?limite=30";
        assert_eq!(
            caminho(&com("plano", "v:ouro", "", ""), &[], None),
            format!("{base}&campo=plano&campo_valor=ouro")
        );
        assert_eq!(
            caminho(&com("plano", "sem", "", ""), &[], None),
            format!("{base}&campo=plano&campo_vazio=true")
        );
        assert_eq!(
            caminho(&com("plano", "com", "", ""), &[], None),
            format!("{base}&campo=plano&campo_vazio=false")
        );
        assert_eq!(
            caminho(&com("renda", "faixa", " 2.800 ", ""), &[], None),
            format!("{base}&campo=renda&campo_de=2.800")
        );
        assert_eq!(
            caminho(&com("renda", "faixa", "1", "2,5"), &[], None),
            format!("{base}&campo=renda&campo_de=1&campo_ate=2%2C5")
        );
        assert_eq!(
            caminho(&com("renda", "faixa", " ", ""), &[], None),
            base,
            "faixa sem limite ainda nao filtra"
        );
        assert_eq!(
            caminho(
                &Filtro::default(),
                &["renda".into(), "plano".into()],
                Some(9)
            ),
            format!("{base}&colunas=renda%2Cplano&antes_de=9")
        );
        assert!(
            com("x", "", "", "").filtrando(),
            "campo escolhido conta como filtro"
        );
    }

    fn def(chave: &str, tipo: TipoCampo) -> CampoDef {
        CampoDef {
            chave: chave.into(),
            rotulo: chave.to_uppercase(),
            tipo,
            ativo: true,
            opcoes: vec![
                crm360_tipos::campo::OpcaoCampo {
                    chave: "ouro".into(),
                    rotulo: "Ouro".into(),
                    ativa: true,
                },
                crm360_tipos::campo::OpcaoCampo {
                    chave: "velha".into(),
                    rotulo: "Velha".into(),
                    ativa: false,
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn as_condicoes_seguem_o_tipo_e_a_primeira_ja_vale() {
        let valores = |d: &CampoDef| {
            condicoes(d, true)
                .into_iter()
                .map(|c| c.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            valores(&def("p", TipoCampo::Opcao)),
            ["v:ouro", "com", "sem"],
            "arquivada fora"
        );
        assert_eq!(
            valores(&def("v", TipoCampo::SimNao)),
            ["v:sim", "v:nao", "com", "sem"]
        );
        for tipo in [TipoCampo::Numero, TipoCampo::Moeda, TipoCampo::Data] {
            assert_eq!(valores(&def("n", tipo)), ["faixa", "com", "sem"]);
        }
        assert_eq!(
            valores(&def("t", TipoCampo::Texto)),
            ["com", "sem"],
            "texto nao filtra pelo valor"
        );
        let mut sensivel = def("s", TipoCampo::Opcao);
        sensivel.sensivel = true;
        assert_eq!(
            condicoes(&sensivel, true).len(),
            3,
            "quem ve, filtra pelo valor"
        );
        assert_eq!(
            condicoes(&sensivel, false)
                .into_iter()
                .map(|c| c.0)
                .collect::<Vec<_>>(),
            ["com", "sem"],
            "sem dado pessoal, o sensivel so' por ter ou nao ter"
        );
        let defs = vec![
            def("p", TipoCampo::Opcao),
            def("t", TipoCampo::Texto),
            sensivel,
        ];
        assert_eq!(com_campo(&defs, "s", false).condicao, "com");
        assert_eq!(com_campo(&defs, "p", true).condicao, "v:ouro");
        assert_eq!(com_campo(&defs, "t", true).condicao, "com");
        assert_eq!(
            com_campo(&defs, "", true).condicao,
            "",
            "nenhum campo, nenhuma condicao"
        );
    }

    #[test]
    fn colunas_ate_3_e_so_as_que_existem() {
        let defs = vec![
            def("a", TipoCampo::Texto),
            def("b", TipoCampo::Texto),
            def("c", TipoCampo::Texto),
            def("d", TipoCampo::Texto),
        ];
        let g = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            colunas_validas(&g(&["x", "b", "a"]), &defs),
            g(&["b", "a"]),
            "apagado sai"
        );
        assert_eq!(colunas_validas(&g(&["a", "b", "c", "d"]), &defs).len(), 3);
        assert_eq!(alternar_coluna(&g(&["a"]), "b"), g(&["a", "b"]));
        assert_eq!(alternar_coluna(&g(&["a", "b"]), "a"), g(&["b"]));
        assert_eq!(
            alternar_coluna(&g(&["a", "b", "c"]), "d"),
            g(&["a", "b", "c"]),
            "cheia nao entra"
        );
        assert_eq!(
            alternar_coluna(&g(&["a", "b", "c"]), "c"),
            g(&["a", "b"]),
            "cheia ainda tira"
        );
    }

    #[test]
    fn a_linha_mostra_as_colunas_com_valor_e_o_oculto() {
        let v = |rotulo: &str, tipo, valor: &str, oculto| ValorCampo {
            rotulo: rotulo.into(),
            tipo,
            valor: valor.into(),
            oculto,
            ..Default::default()
        };
        assert_eq!(
            resumo_das_colunas(&[
                v("Renda", TipoCampo::Moeda, "2.800,00", false),
                v("Plano", TipoCampo::Opcao, "", true),
                v("Vazio", TipoCampo::Texto, "", false),
            ]),
            "Renda: R$ 2.800,00 · Plano: oculto"
        );
        assert_eq!(resumo_das_colunas(&[]), "");
    }

    #[test]
    fn o_segmento_que_nao_roda_nao_oferece_tentar_de_novo() {
        let e = |status, codigo: &str| ErroApi {
            status,
            codigo: codigo.into(),
            ..Default::default()
        };
        assert!(nao_roda(&e(409, "segmento.oculto")));
        assert!(nao_roda(&e(409, "segmento.orfao")));
        assert!(nao_roda(&e(404, "geral.nao_encontrado")));
        assert!(!nao_roda(&ErroApi::rede()));
        assert!(!nao_roda(&e(500, "geral.interno")));
    }

    #[test]
    fn qualquer_filtro_ligado_conta_como_filtrando() {
        assert!(!Filtro::default().filtrando());
        assert!(!Filtro {
            texto: "   ".into(),
            ..Default::default()
        }
        .filtrando());
        assert!(Filtro {
            texto: "a".into(),
            ..Default::default()
        }
        .filtrando());
        assert!(Filtro {
            estagio: Some(Estagio::Cliente),
            ..Default::default()
        }
        .filtrando());
        assert!(Filtro {
            tag: Some("vip".into()),
            ..Default::default()
        }
        .filtrando());
        assert!(Filtro {
            segmento: Some(1),
            ..Default::default()
        }
        .filtrando());
        // so' o recorte do painel: filtra (mostra a contagem e o "Limpar filtros")
        assert!(Filtro {
            recorte: Recorte {
                contato: Some(FaixaContato::Nunca),
                ..Default::default()
            },
            ..Default::default()
        }
        .filtrando());
    }

    #[test]
    fn as_etiquetas_do_filtro_sao_as_mais_usadas_e_a_escolhida() {
        let todas: Vec<Etiqueta> = (0..20)
            .map(|i| Etiqueta {
                nome: format!("t{i}"),
                pessoas: 20 - i,
            })
            .collect();
        let v = etiquetas_do_filtro(&todas, None);
        assert_eq!(v.len(), 12);
        assert_eq!(v[0], "t0");
        let v = etiquetas_do_filtro(&todas, Some("t3"));
        assert_eq!(v.len(), 12, "ja' esta entre as mais usadas");
        let v = etiquetas_do_filtro(&todas, Some("rara"));
        assert_eq!(v.len(), 13);
        assert_eq!(v[0], "rara");
        assert!(etiquetas_do_filtro(&[], None).is_empty());
    }

    #[test]
    fn a_pagina_seguinte_entra_depois_da_primeira() {
        let mut s = Seguintes::default();
        let primeira = pagina(&[9, 8], Some(8));
        let (linhas, proxima) = s.com_a_primeira(&primeira);
        assert_eq!(ids(&linhas), [9, 8]);
        assert_eq!(proxima, Some(8), "sem seguintes, vale o cursor da primeira");
        let g = s.geracao;
        s.juntar(g, pagina(&[7, 6], Some(6)));
        let (linhas, proxima) = s.com_a_primeira(&primeira);
        assert_eq!(ids(&linhas), [9, 8, 7, 6]);
        assert_eq!(proxima, Some(6));
        s.juntar(g, pagina(&[5], None));
        let (linhas, proxima) = s.com_a_primeira(&primeira);
        assert_eq!(linhas.len(), 5);
        assert_eq!(proxima, None, "a ultima pagina encerra o cursor");
    }

    #[test]
    fn pagina_pedida_antes_de_trocar_o_filtro_nao_entra() {
        let mut s = Seguintes::default();
        // pediu "mais" com o filtro "a"; antes da resposta, digitou "ab"
        let pedida_em = s.geracao;
        s.recomecar();
        s.juntar(pedida_em, pagina(&[3, 2], Some(2)));
        let (linhas, proxima) = s.com_a_primeira(&pagina(&[9], Some(9)));
        assert_eq!(ids(&linhas), [9]);
        assert_eq!(proxima, Some(9));
    }

    #[test]
    fn voltar_ao_mesmo_filtro_nao_aceita_a_pagina_atrasada() {
        // "a" -> "ab" -> "a": o filtro e' o mesmo de quando a pagina foi pedida, mas a primeira pagina foi
        // pedida de novo; a pagina atrasada entraria sem a anterior a ela
        let mut s = Seguintes::default();
        let pedida_em = s.geracao;
        s.recomecar();
        s.recomecar();
        s.juntar(pedida_em, pagina(&[3], None));
        assert!(s.itens.is_empty());
        assert_eq!(s.proxima, None);
    }

    #[test]
    fn recomecar_esquece_as_paginas_ja_juntadas() {
        let mut s = Seguintes::default();
        let g = s.geracao;
        s.juntar(g, pagina(&[3], None));
        s.recomecar();
        let (linhas, proxima) = s.com_a_primeira(&pagina(&[10, 9], Some(9)));
        assert_eq!(ids(&linhas), [10, 9]);
        assert_eq!(proxima, Some(9));
        let g = s.geracao;
        s.juntar(g, pagina(&[8], None));
        assert_eq!(ids(&s.itens), [8]);
    }
}
