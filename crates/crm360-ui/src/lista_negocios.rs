// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A lista de negocios (abertos e fechados): o que um numero do painel abre, com o mesmo numero e o mesmo valor no
//! topo. O filtro mora acima das telas (o painel o monta e navega para ca'); cada pedaco aparece como chip e sai
//! sozinho. A pagina seguinte so' entra se o filtro ainda for o de quando ela foi pedida.

use crm360_tipos::negocio::{
    BuscaNegocios, EstadoNegocio, Funil, ListaNegocios, MotivoPerda, NegocioLinha,
};
use crm360_tipos::pessoa::Responsavel;
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi};
use crate::entrar::Falha;
use crate::formato::{codificar, data, dias_na_etapa, reais};
use crate::negocio::{classe_do_estado, nome_do_estado};
use crate::pessoas::texto_de_dias;
use crate::textos::t;
use crate::{use_eu, Rota};

/// Quantas linhas por pedido.
const POR_PAGINA: i64 = 30;

/// O caminho da API para o filtro e o cursor.
pub(crate) fn caminho(b: &BuscaNegocios, antes_de: Option<i64>) -> String {
    let mut c = format!("/negocios?limite={POR_PAGINA}");
    if let Some(e) = b.estado {
        c.push_str(&format!("&estado={}", e.codigo()));
    }
    for (nome, id) in [
        ("funil_id", b.funil_id),
        ("etapa_id", b.etapa_id),
        ("motivo_perda_id", b.motivo_perda_id),
        ("responsavel_id", b.responsavel_id),
        ("saiu_etapa_id", b.saiu_etapa_id),
    ] {
        if let Some(id) = id {
            c.push_str(&format!("&{nome}={id}"));
        }
    }
    if b.sem_responsavel {
        c.push_str("&sem_responsavel=true");
    }
    for (nome, valor) in [
        ("fechado_de", &b.fechado_de),
        ("fechado_ate", &b.fechado_ate),
        ("criado_de", &b.criado_de),
        ("criado_ate", &b.criado_ate),
        ("saiu_de", &b.saiu_de),
        ("saiu_ate", &b.saiu_ate),
    ] {
        if !valor.is_empty() {
            c.push_str(&format!("&{nome}={}", codificar(valor)));
        }
    }
    if b.parado {
        c.push_str("&parado=true");
    }
    if let Some(a) = antes_de {
        c.push_str(&format!("&antes_de={a}"));
    }
    c
}

/// Um pedaco do filtro (fora o estado, que tem as abas), para tirar so' ele.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Peca {
    Fechado,
    Criado,
    Motivo,
    Funil,
    Etapa,
    Responsavel,
    Parado,
    Saiu,
}

/// Os nomes que os chips mostram no lugar dos ids.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Nomes {
    pub(crate) funis: Vec<Funil>,
    pub(crate) motivos: Vec<MotivoPerda>,
    pub(crate) responsaveis: Vec<Responsavel>,
}

impl Nomes {
    fn etapa(&self, id: i64) -> Option<String> {
        self.funis
            .iter()
            .flat_map(|f| f.etapas.iter())
            .find(|e| e.id == id)
            .map(|e| e.nome.clone())
    }
}

/// Os chips do filtro: o pedaco e o texto dele. Id sem nome conhecido aparece como `#id`.
pub(crate) fn chips(b: &BuscaNegocios, n: &Nomes) -> Vec<(Peca, String)> {
    let mut v = Vec::new();
    if !b.fechado_de.is_empty() || !b.fechado_ate.is_empty() {
        v.push((
            Peca::Fechado,
            texto_de_dias("lista_negocios.fechados", &b.fechado_de, &b.fechado_ate),
        ));
    }
    if !b.criado_de.is_empty() || !b.criado_ate.is_empty() {
        v.push((
            Peca::Criado,
            texto_de_dias("lista_negocios.abertos_em", &b.criado_de, &b.criado_ate),
        ));
    }
    let ou_id = |nome: Option<String>, id: i64| nome.unwrap_or_else(|| format!("#{id}"));
    if let Some(id) = b.motivo_perda_id {
        let nome = n
            .motivos
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.nome.clone());
        v.push((
            Peca::Motivo,
            t("lista_negocios.motivo").replace("{m}", &ou_id(nome, id)),
        ));
    }
    if let Some(id) = b.funil_id {
        let nome = n.funis.iter().find(|f| f.id == id).map(|f| f.nome.clone());
        v.push((
            Peca::Funil,
            t("lista_negocios.funil").replace("{f}", &ou_id(nome, id)),
        ));
    }
    if let Some(id) = b.etapa_id {
        v.push((
            Peca::Etapa,
            t("lista_negocios.etapa").replace("{e}", &ou_id(n.etapa(id), id)),
        ));
    }
    if let Some(id) = b.responsavel_id {
        let nome = n
            .responsaveis
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.nome.clone());
        v.push((
            Peca::Responsavel,
            t("recorte.responsavel").replace("{nome}", &ou_id(nome, id)),
        ));
    } else if b.sem_responsavel {
        v.push((Peca::Responsavel, t("painel.sem_responsavel").to_string()));
    }
    if b.parado {
        v.push((Peca::Parado, t("lista_negocios.parados").to_string()));
    }
    if b.saiu_etapa_id.is_some() || !b.saiu_de.is_empty() || !b.saiu_ate.is_empty() {
        let etapa = match b.saiu_etapa_id {
            Some(id) => ou_id(n.etapa(id), id),
            None => t("lista_negocios.qualquer_etapa").to_string(),
        };
        v.push((
            Peca::Saiu,
            if b.saiu_de.is_empty() && b.saiu_ate.is_empty() {
                t("lista_negocios.saiu").replace(" {d}", "")
            } else {
                texto_de_dias("lista_negocios.saiu", &b.saiu_de, &b.saiu_ate)
            }
            .replace("{e}", &etapa),
        ));
    }
    v
}

/// Tira um pedaco do filtro.
pub(crate) fn tirar(b: &mut BuscaNegocios, p: Peca) {
    match p {
        Peca::Fechado => {
            b.fechado_de.clear();
            b.fechado_ate.clear();
        }
        Peca::Criado => {
            b.criado_de.clear();
            b.criado_ate.clear();
        }
        Peca::Motivo => b.motivo_perda_id = None,
        Peca::Funil => b.funil_id = None,
        Peca::Etapa => b.etapa_id = None,
        Peca::Responsavel => {
            b.responsavel_id = None;
            b.sem_responsavel = false;
        }
        Peca::Parado => b.parado = false,
        Peca::Saiu => {
            b.saiu_etapa_id = None;
            b.saiu_de.clear();
            b.saiu_ate.clear();
        }
    }
}

/// "N negocios · R$ X" do filtro inteiro.
pub(crate) fn resumo(l: &ListaNegocios) -> String {
    let chave = match l.quantidade {
        0 => "lista_negocios.resumo_0",
        1 => "lista_negocios.resumo_1",
        _ => "lista_negocios.resumo",
    };
    t(chave)
        .replace("{n}", &l.quantidade.to_string())
        .replace("{v}", &reais(l.total_centavos))
}

/// O que a linha diz do lado: quando fechou, ou ha' quantos dias esta na etapa.
pub(crate) fn quando(n: &NegocioLinha, fuso_minutos: i32) -> String {
    match &n.fechado_em {
        Some(em) => t("lista_negocios.fechado_em").replace("{d}", &data(em, fuso_minutos)),
        None => dias_na_etapa(n.dias_na_etapa),
    }
}

/// As paginas depois da primeira, por geracao do filtro.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Seguintes {
    pub(crate) geracao: u32,
    pub(crate) itens: Vec<NegocioLinha>,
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
    pub(crate) fn juntar(&mut self, geracao: u32, l: ListaNegocios) {
        if geracao != self.geracao {
            return;
        }
        self.itens.extend(l.itens);
        self.proxima = Some(l.proxima);
    }

    /// As linhas e o cursor, a partir da primeira pagina.
    pub(crate) fn com_a_primeira(
        &self,
        primeira: &ListaNegocios,
    ) -> (Vec<NegocioLinha>, Option<i64>) {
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
pub(crate) fn Negocios() -> Element {
    let api = use_api();
    let eu = use_eu();
    let mut filtro = use_context::<Signal<BuscaNegocios>>();
    let mut seguintes = use_signal(Seguintes::default);
    let mut carregando_mais = use_signal(|| false);
    let mut erro_mais = use_signal(|| None::<ErroApi>);
    let nomes = use_resource(move || async move {
        Nomes {
            funis: api
                .ler::<Vec<Funil>>("/funis")
                .await
                .map_err(|e| api.faltou(e))
                // CALADO-OK: a casca avisa que uma parte da tela nao carregou
                .unwrap_or_default(),
            motivos: api
                .ler::<Vec<MotivoPerda>>("/motivos-perda")
                .await
                .map_err(|e| api.faltou(e))
                // CALADO-OK: a casca avisa que uma parte da tela nao carregou
                .unwrap_or_default(),
            responsaveis: api
                .ler::<Vec<Responsavel>>("/responsaveis")
                .await
                .map_err(|e| api.faltou(e))
                // CALADO-OK: a casca avisa que uma parte da tela nao carregou
                .unwrap_or_default(),
        }
    });
    let mut primeira = use_resource(move || async move {
        let b = filtro();
        api.ler::<ListaNegocios>(&caminho(&b, None)).await
    });
    let carregar_mais = move |cursor: i64| async move {
        if carregando_mais() {
            return;
        }
        carregando_mais.set(true);
        erro_mais.set(None);
        let geracao = seguintes.peek().geracao;
        match api
            .ler::<ListaNegocios>(&caminho(&filtro.peek(), Some(cursor)))
            .await
        {
            Ok(l) => seguintes.write().juntar(geracao, l),
            Err(e) => erro_mais.set(Some(e)),
        }
        carregando_mais.set(false);
    };
    let b = filtro();
    let abas: [(Option<EstadoNegocio>, &str); 4] = [
        (None, t("lista_negocios.todos")),
        (Some(EstadoNegocio::Aberto), t("lista_negocios.abertos")),
        (Some(EstadoNegocio::Ganho), t("lista_negocios.ganhos")),
        (Some(EstadoNegocio::Perdido), t("lista_negocios.perdidos")),
    ];
    let pecas = chips(&b, &nomes.read().clone().unwrap_or_default());
    let filtrando = b != BuscaNegocios::default();

    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("lista_negocios.titulo")} }
                div { class: "suave", {t("lista_negocios.explica")} }
            }
            div { class: "acoes",
                Link { class: "botao contorno pequeno", id: "ver-quadro", to: Rota::Funil {}, {t("lista_negocios.ver_quadro")} }
            }
        }
        div { class: "chips", role: "group", id: "abas-estado", "aria-label": t("lista_negocios.estado"),
            for (estado, nome) in abas {
                button {
                    class: if b.estado == estado { "chip ativo" } else { "chip" },
                    "aria-pressed": if b.estado == estado { "true" } else { "false" },
                    onclick: move |_| {
                        filtro.write().estado = estado;
                        seguintes.write().recomecar();
                    },
                    "{nome}"
                }
            }
        }
        if !pecas.is_empty() {
            div { class: "chips", role: "group", id: "recorte-negocios", "aria-label": t("recorte.titulo"),
                for (peca, texto) in pecas {
                    button {
                        class: "chip ativo",
                        title: t("recorte.tirar"),
                        onclick: move |_| {
                            tirar(&mut filtro.write(), peca);
                            seguintes.write().recomecar();
                        },
                        "{texto} "
                        span { "aria-hidden": "true", "\u{d7}" }
                    }
                }
            }
        }
        match &*primeira.read() {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! {
                div { class: "cartao",
                    Falha { erro: e.clone() }
                    button { class: "botao", onclick: move |_| primeira.restart(), {t("geral.tentar_de_novo")} }
                }
            },
            Some(Ok(l)) => {
                let (linhas, proxima) = seguintes.read().com_a_primeira(l);
                let texto_resumo = resumo(l);
                rsx! {
                    div { class: "acoes",
                        span { class: "suave", id: "resumo-negocios", "{texto_resumo}" }
                        if filtrando {
                            button { class: "link", id: "limpar-negocios",
                                onclick: move |_| {
                                    filtro.set(BuscaNegocios::default());
                                    seguintes.write().recomecar();
                                },
                                {t("pessoas.limpar_filtros")}
                            }
                        }
                    }
                    if linhas.is_empty() {
                        div { class: "cartao vazio", id: "vazio-negocios",
                            p { {t("lista_negocios.vazio")} }
                        }
                    } else {
                        div { class: "cartao lista", id: "lista-negocios",
                            for n in linhas {
                                LinhaNegocio { key: "{n.id}", n, fuso: eu.fuso_minutos }
                            }
                        }
                        if let Some(cursor) = proxima {
                            div { class: "acoes centro-h",
                                button { class: "botao", id: "mais-negocios", disabled: carregando_mais(),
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

#[component]
fn LinhaNegocio(n: NegocioLinha, fuso: i32) -> Element {
    let mut partes = vec![
        n.pessoa_nome.clone(),
        format!("{} \u{b7} {}", n.funil_nome, n.etapa_nome),
    ];
    if !n.responsavel_nome.is_empty() {
        partes.push(n.responsavel_nome.clone());
    }
    if !n.motivo_perda.is_empty() {
        partes.push(n.motivo_perda.clone());
    }
    let legenda = partes.join(" \u{b7} ");
    let lado = quando(&n, fuso);
    rsx! {
        Link { class: "linha", to: Rota::Negocio { id: n.id },
            div { class: "meio",
                div { b { "{n.titulo}" } }
                div { class: "legenda",
                    if n.exemplo { crate::exemplos::SeloExemplo {} " " }
                    "{legenda}"
                }
            }
            div { class: "lado",
                span { class: "pilula {classe_do_estado(n.estado)}", {nome_do_estado(n.estado)} }
                div { b { {reais(n.valor_centavos)} } }
                div { class: if n.parado { "legenda t-atencao" } else { "legenda" }, "{lado}" }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::negocio::Etapa;

    #[test]
    fn caminho_leva_so_o_que_esta_ligado() {
        assert_eq!(
            caminho(&BuscaNegocios::default(), None),
            "/negocios?limite=30"
        );
        let b = BuscaNegocios {
            estado: Some(EstadoNegocio::Perdido),
            funil_id: Some(1),
            etapa_id: Some(2),
            motivo_perda_id: Some(3),
            responsavel_id: Some(4),
            fechado_de: "2026-11-01".into(),
            fechado_ate: "2026-11-30".into(),
            criado_de: "2026-10-01".into(),
            criado_ate: "2026-10-31".into(),
            parado: true,
            ..Default::default()
        };
        assert_eq!(
            caminho(&b, Some(9)),
            "/negocios?limite=30&estado=perdido&funil_id=1&etapa_id=2&motivo_perda_id=3&responsavel_id=4\
             &fechado_de=2026-11-01&fechado_ate=2026-11-30&criado_de=2026-10-01&criado_ate=2026-10-31&parado=true\
             &antes_de=9"
        );
        let sem = BuscaNegocios {
            sem_responsavel: true,
            ..Default::default()
        };
        assert_eq!(
            caminho(&sem, None),
            "/negocios?limite=30&sem_responsavel=true"
        );
    }

    fn nomes() -> Nomes {
        Nomes {
            funis: vec![Funil {
                id: 1,
                nome: "Vendas".into(),
                posicao: 0,
                arquivado: false,
                rev: 1,
                etapas: vec![Etapa {
                    id: 2,
                    funil_id: 1,
                    nome: "Proposta".into(),
                    posicao: 0,
                    dias_parado: 0,
                    arquivada: false,
                    rev: 1,
                }],
            }],
            motivos: Vec::new(),
            responsaveis: vec![Responsavel {
                id: 4,
                nome: "Vera".into(),
            }],
        }
    }

    #[test]
    fn chips_com_nome_e_cada_um_sai_sozinho() {
        let mut b = BuscaNegocios {
            fechado_de: "2026-11-01".into(),
            fechado_ate: "2026-11-30".into(),
            etapa_id: Some(2),
            motivo_perda_id: Some(77),
            responsavel_id: Some(4),
            parado: true,
            ..Default::default()
        };
        let c = chips(&b, &nomes());
        let textos: Vec<&str> = c.iter().map(|x| x.1.as_str()).collect();
        assert_eq!(c.len(), 5);
        assert!(
            textos[0].contains("01/11/2026") && textos[0].contains("30/11/2026"),
            "{textos:?}"
        );
        assert!(textos[1].contains("#77"), "{textos:?}");
        assert!(textos[2].contains("Proposta"), "{textos:?}");
        assert!(textos[3].contains("Vera"), "{textos:?}");
        for (peca, _) in c {
            tirar(&mut b, peca);
        }
        assert_eq!(b, BuscaNegocios::default());
    }

    #[test]
    fn saiu_da_etapa_vai_no_caminho_vira_chip_e_sai() {
        let mut b = BuscaNegocios {
            saiu_etapa_id: Some(2),
            saiu_de: "2026-11-01".into(),
            saiu_ate: "2026-11-30".into(),
            ..Default::default()
        };
        assert_eq!(
            caminho(&b, None),
            "/negocios?limite=30&saiu_etapa_id=2&saiu_de=2026-11-01&saiu_ate=2026-11-30"
        );
        let c = chips(&b, &nomes());
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].0, Peca::Saiu);
        assert!(
            c[0].1.contains("Proposta")
                && c[0].1.contains("01/11/2026")
                && c[0].1.contains("30/11/2026"),
            "{c:?}"
        );
        tirar(&mut b, Peca::Saiu);
        assert_eq!(b, BuscaNegocios::default());
        // so' a etapa: sem texto de dias; etapa que nao se conhece: #id
        let so = BuscaNegocios {
            saiu_etapa_id: Some(9),
            ..Default::default()
        };
        assert_eq!(chips(&so, &nomes())[0].1, "Saíram de #9");
        // so' os dias: qualquer etapa
        let dias = BuscaNegocios {
            saiu_de: "2026-11-01".into(),
            ..Default::default()
        };
        assert!(chips(&dias, &nomes())[0]
            .1
            .starts_with("Saíram de uma etapa"));
    }

    #[test]
    fn sem_responsavel_vira_chip_e_sai() {
        let mut b = BuscaNegocios {
            sem_responsavel: true,
            ..Default::default()
        };
        let c = chips(&b, &Nomes::default());
        assert_eq!(
            c,
            vec![(Peca::Responsavel, t("painel.sem_responsavel").to_string())]
        );
        tirar(&mut b, Peca::Responsavel);
        assert!(!b.sem_responsavel);
    }

    #[test]
    fn resumo_conta_o_filtro_inteiro() {
        let l = |n, v| ListaNegocios {
            quantidade: n,
            total_centavos: v,
            ..Default::default()
        };
        assert_eq!(resumo(&l(0, 0)), t("lista_negocios.resumo_0"));
        assert!(resumo(&l(1, 150000)).contains("1.500,00"));
        let tres = resumo(&l(3, 7000));
        assert!(tres.contains('3') && tres.contains("70,00"), "{tres}");
    }

    #[test]
    fn pagina_de_outra_geracao_e_descartada() {
        let mut s = Seguintes::default();
        let velha = s.geracao;
        s.recomecar();
        s.juntar(
            velha,
            ListaNegocios {
                proxima: Some(1),
                ..Default::default()
            },
        );
        assert_eq!(s.proxima, None);
        let primeira = ListaNegocios {
            proxima: Some(5),
            ..Default::default()
        };
        assert_eq!(s.com_a_primeira(&primeira).1, Some(5));
        let g = s.geracao;
        s.juntar(g, ListaNegocios::default());
        assert_eq!(s.com_a_primeira(&primeira).1, None);
    }
}
