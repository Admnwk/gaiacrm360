// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O quadro do funil: uma coluna por etapa, com os negocios abertos.
//!
//! Tres jeitos de mudar um negocio de etapa, para cada um usar o que tem a mao:
//! * arrastar o cartao com o mouse;
//! * no toque, arrastar pela alca do cartao (o resto do cartao rola o quadro, como qualquer lista);
//! * o botao "Mover" do cartao, que abre a lista de etapas (teclado, leitor de tela, quem nao arrasta).
//!
//! Soltar em "Ganhou" fecha com venda (com "Desfazer"); em "Perdeu" pede o motivo. O cartao muda de coluna na hora;
//! se o servidor recusar (outra pessoa mexeu antes), o quadro recarrega e diz por que.

use std::collections::BTreeMap;

use crm360_tipos::acesso::{Perfil, Permissao};
use crm360_tipos::negocio::{
    Cartao, EstadoNegocio, Funil as DadosFunil, Mover as PedidoMover, Negocio, Quadro,
};
use crm360_tipos::pessoa::{Gravado, Revisao};
use dioxus::prelude::*;
use time::Date;

use crate::api::{use_api, ErroApi, Metodo};
use crate::entrar::Falha;
use crate::formato::{classe_da_categoria, dias_na_etapa, iniciais, ler_dia, reais};
use crate::negocio::{FimDaFolha, FolhaNegocio, FolhaPerda, RecargaNegocios};
use crate::plataforma;
use crate::textos::t;
use crate::{use_eu, Rota};

/// "So' os meus" no quadro; `None` = o padrao do perfil (o vendedor ve os dele, os outros veem todos).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct SoMeus(pub(crate) Option<bool>);

/// O funil que o quadro mostra; `None` = o primeiro.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct FunilEscolhido(pub(crate) Option<i64>);

/// As etapas dos OUTROS funis, com o nome do funil na frente (`Pos-venda · Implantacao`), para o "Mover para".
pub(crate) fn etapas_de_outros_funis(funis: &[DadosFunil], atual: i64) -> Vec<(i64, String)> {
    funis
        .iter()
        .filter(|f| f.id != atual)
        .flat_map(|f| {
            f.etapas
                .iter()
                .map(move |e| (e.id, format!("{} · {}", f.nome, e.nome)))
        })
        .collect()
}

/// Onde o cartao foi solto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Alvo {
    Etapa(i64),
    Ganho,
    Perdido,
}

/// O cartao sendo arrastado.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Arraste {
    id: i64,
    pointer: i32,
    x0: f64,
    y0: f64,
    x: f64,
    y: f64,
    /// `false` ate' o mouse andar alguns pixels: antes disso, e' um clique.
    ativo: bool,
    /// O alvo sob o ponteiro, para destacar.
    sobre: Option<Alvo>,
}

/// Pixels que o mouse anda antes de o clique virar arraste.
const LIMIAR: f64 = 6.0;
/// Faixa, nas bordas do quadro, em que arrastar rola o quadro (a coluna de destino pode estar fora da tela).
const BORDA: f64 = 48.0;
/// Pixels rolados a cada movimento dentro da faixa.
const PASSO_DA_BORDA: f64 = 24.0;

/// Quanto rolar o quadro com o ponteiro em `x`: para a esquerda perto da borda esquerda, para a direita perto da
/// direita, nada no meio.
pub(crate) fn rolagem_na_borda(x: f64, esquerda: f64, direita: f64) -> f64 {
    if x < esquerda + BORDA {
        -PASSO_DA_BORDA
    } else if x > direita - BORDA {
        PASSO_DA_BORDA
    } else {
        0.0
    }
}

/// Um aviso no pe' do quadro, com "Desfazer" quando da'.
#[derive(Debug, Clone, PartialEq)]
struct Aviso {
    /// O que falhou (vazio = nada).
    falha: String,
    /// O que deu certo (vazio = nada).
    texto: String,
    /// O negocio de que o aviso fala.
    titulo: String,
    /// (negocio, revisao) para reabrir.
    desfazer: Option<(i64, i64)>,
}

impl Aviso {
    /// O que sobra do aviso quando a pessoa volta a' tela: a falha (com o botao de tentar de novo dela), e nao o ganho de
    /// antes.
    fn de_volta(self) -> Option<Self> {
        if self.falha.is_empty() || self.texto.is_empty() {
            return (!self.falha.is_empty()).then_some(self);
        }
        Some(Self {
            texto: String::new(),
            desfazer: None,
            ..self
        })
    }

    fn tudo(&self) -> String {
        [self.falha.as_str(), self.texto.as_str()]
            .join(" ")
            .trim()
            .to_string()
    }
}

/// Move o cartao para a etapa no quadro local, acertando os numeros das duas colunas. Devolve `false` se o cartao
/// nao esta no quadro, ja' esta na etapa ou a etapa nao e' do quadro.
pub(crate) fn mover_no_quadro(q: &mut Quadro, id: i64, etapa: i64, hoje: Date) -> bool {
    if !q.colunas.iter().any(|c| c.etapa.id == etapa) {
        return false;
    }
    let Some(origem) = q
        .colunas
        .iter()
        .position(|c| c.cartoes.iter().any(|x| x.id == id))
    else {
        return false;
    };
    if q.colunas[origem].etapa.id == etapa {
        return false;
    }
    let Some(mut cartao) = tirar(q, origem, id) else {
        return false;
    };
    // `tirar` desceu os numeros do funil; o negocio continua aberto nele
    q.quantidade += 1;
    q.total_centavos += cartao.valor_centavos;
    cartao.dias_na_etapa = 0;
    cartao.parado = false;
    if let Some(d) = q.colunas.iter_mut().find(|c| c.etapa.id == etapa) {
        // o prazo da etapa nova conta de hoje (a conta do servidor: a entrada mais o limite)
        cartao.mover_ate = if d.etapa.dias_parado > 0 {
            (hoje + time::Duration::days(d.etapa.dias_parado)).to_string()
        } else {
            String::new()
        };
        d.quantidade += 1;
        d.total_centavos += cartao.valor_centavos;
        // entrou agora: e' o mais novo na etapa, vai para o fim
        d.cartoes.push(cartao);
    }
    true
}

/// O tom do cartao: atrasado (tarefa atrasada ou previsao vencida) pesa mais que parado.
pub(crate) fn tom_do_cartao(c: &Cartao) -> &'static str {
    if c.tarefa_atrasada || c.previsao_vencida {
        "atrasado"
    } else if c.parado {
        "parado"
    } else {
        ""
    }
}

/// A cor da barra ate' a previsao: vencida = perigo; a partir de 80% do tempo = atencao.
pub(crate) fn tom_da_barra(pct: i64, vencida: bool) -> &'static str {
    if vencida {
        "perigo"
    } else if pct >= 80 {
        "atencao"
    } else {
        "primaria"
    }
}

/// `AAAA-MM-DD` como `dd/mm`; vazio se nao for data.
pub(crate) fn dia_e_mes(dia: &str) -> String {
    ler_dia(dia)
        .map(|d| format!("{:02}/{:02}", d.day(), u8::from(d.month())))
        .unwrap_or_default()
}

/// Tira o cartao do quadro local (ganho, perdido): os numeros da coluna e do funil descem. Devolve o cartao.
pub(crate) fn tirar_do_quadro(q: &mut Quadro, id: i64) -> Option<Cartao> {
    let origem = q
        .colunas
        .iter()
        .position(|c| c.cartoes.iter().any(|x| x.id == id))?;
    tirar(q, origem, id)
}

fn tirar(q: &mut Quadro, coluna: usize, id: i64) -> Option<Cartao> {
    let c = &mut q.colunas[coluna];
    let i = c.cartoes.iter().position(|x| x.id == id)?;
    let cartao = c.cartoes.remove(i);
    c.quantidade -= 1;
    c.total_centavos -= cartao.valor_centavos;
    if cartao.parado {
        c.parados -= 1;
    }
    q.quantidade -= 1;
    q.total_centavos -= cartao.valor_centavos;
    Some(cartao)
}

/// Acerta a revisao do cartao depois de gravar (o proximo movimento manda a nova).
fn acertar_rev(q: &mut Quadro, id: i64, rev: i64) {
    for c in &mut q.colunas {
        for x in &mut c.cartoes {
            if x.id == id {
                x.rev = rev;
            }
        }
    }
}

/// O que mandar ao servidor sobre um cartao.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Passo {
    Etapa(i64),
    Ganhar,
}

/// Os cartoes com um pedido sem resposta ainda, e o passo que cada um recebeu nesse meio. Mora acima das telas: o que
/// a pessoa ja' viu mudar no quadro chega ao servidor mesmo que ela troque o filtro ou saia da tela. O segundo campo diz
/// como acabou a ultima vez de cada cartao: a revisao que ficou, ou nada se o servidor recusou.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct FilaDoQuadro(BTreeMap<i64, Option<Passo>>, BTreeMap<i64, Option<i64>>);

/// O aviso no pe' do quadro. Acima das telas pelo mesmo motivo: a recusa de quem saiu aparece na volta.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct AvisoDoQuadro(Option<Aviso>);

/// O aviso da falha no negocio `titulo`, sem tirar da tela o "Desfazer" que ja' estava la' (de outro negocio).
fn aviso_da_falha(
    atual: Option<Aviso>,
    titulo: String,
    texto: &str,
    desfazer: Option<(i64, i64)>,
) -> Aviso {
    let falha = format!("{titulo}: {texto}");
    match atual {
        // o botao e' de uma falha anterior: ela continua dita, ao lado dele
        Some(a) if a.desfazer.is_some() && a.texto.is_empty() => Aviso {
            falha: format!("{falha} {}", a.falha),
            ..a
        },
        Some(a) if a.desfazer.is_some() => Aviso { falha, ..a },
        _ => Aviso {
            falha,
            texto: String::new(),
            titulo,
            desfazer,
        },
    }
}

/// O aviso do ganho, sem tirar da tela a falha de outro negocio que ninguem leu ainda.
fn aviso_do_ganho(atual: Option<Aviso>, titulo: String, desfazer: (i64, i64)) -> Aviso {
    Aviso {
        // CALADO-OK: sem aviso na tela nao ha' falha a guardar
        falha: atual.map(|a| a.falha).unwrap_or_default(),
        texto: t("funil.ganho").replace("{titulo}", &titulo),
        titulo,
        desfazer: Some(desfazer),
    }
}

/// O cartao pode mandar o passo agora? Se outro dele ainda nao voltou, fica guardado o mais novo.
fn entrar_na_vez(fila: &mut FilaDoQuadro, id: i64, passo: Passo) -> bool {
    match fila.0.get_mut(&id) {
        Some(proximo) => {
            *proximo = Some(passo);
            false
        }
        None => {
            fila.0.insert(id, None);
            fila.1.remove(&id);
            true
        }
    }
}

/// O servidor recusou: a vez do cartao acaba, e quem espera por ela sabe que foi a deste cartao.
fn passo_recusado(fila: &mut FilaDoQuadro, id: i64) {
    fila.0.remove(&id);
    fila.1.insert(id, None);
}

/// A resposta chegou: o passo que falta mandar, se o cartao recebeu outro no meio; senao, a vez acaba.
fn proximo_passo(fila: &mut FilaDoQuadro, id: i64, feito: Passo) -> Option<Passo> {
    let proximo = fila
        .0
        .get_mut(&id)
        .and_then(Option::take)
        .filter(|p| *p != feito);
    if proximo.is_none() {
        fila.0.remove(&id);
    }
    proximo
}

/// Muda o sinal de uma tela que pode ja' ter saido; `false` = saiu.
pub(crate) fn se_na_tela<T: 'static>(mut s: Signal<T>, muda: impl FnOnce(&mut T)) -> bool {
    match s.try_write() {
        Ok(mut v) => {
            muda(&mut v);
            true
        }
        Err(_) => false,
    }
}

fn cartao_de(q: &Quadro, id: i64) -> Option<Cartao> {
    q.colunas
        .iter()
        .flat_map(|c| c.cartoes.iter())
        .find(|x| x.id == id)
        .cloned()
}

fn nome_da_etapa(q: &Quadro, etapa: i64) -> String {
    q.colunas
        .iter()
        .find(|c| c.etapa.id == etapa)
        .map(|c| c.etapa.nome.clone())
        .unwrap_or_default()
}

#[component]
pub(crate) fn Funil() -> Element {
    let api = use_api();
    let eu = use_eu();
    let so_meus = use_context::<Signal<SoMeus>>();
    let recarga_negocios = use_context::<Signal<RecargaNegocios>>();
    let escolhido = use_context::<Signal<FunilEscolhido>>();
    let padrao_meus = eu.perfil == Perfil::Vendedor;
    let eu_id = eu.id;

    // o aviso e o anuncio moram fora da vista: a vista e' refeita a cada quadro que chega
    let mut aviso = use_context::<Signal<AvisoDoQuadro>>();
    // de volta a' tela: a recusa ainda interessa, o "Desfazer" de antes nao
    use_hook(move || {
        let antes = aviso.peek().0.clone();
        let agora = antes.clone().and_then(Aviso::de_volta);
        if agora != antes {
            aviso.set(AvisoDoQuadro(agora));
        }
    });
    let anuncio = use_signal(String::new);
    let perda = use_signal(|| None::<Cartao>);
    let mut geracao = use_signal(|| 0_u64);

    let funis = use_resource(move || async move { api.ler::<Vec<DadosFunil>>("/funis").await });
    let quadro = use_resource(move || async move {
        let _ = recarga_negocios();
        let meus = so_meus().0.unwrap_or(padrao_meus);
        let quero = escolhido().0;
        let fid = match &*funis.read() {
            Some(Ok(f)) => f
                .iter()
                .find(|x| Some(x.id) == quero)
                .or(f.first())
                .map(|f| f.id),
            _ => None,
        }?;
        let filtro = if meus {
            format!("?responsavel_id={eu_id}")
        } else {
            String::new()
        };
        let r = api
            .ler::<Quadro>(&format!("/funis/{fid}/quadro{filtro}"))
            .await;
        let g = *geracao.peek() + 1;
        geracao.set(g);
        Some((g, r))
    });

    let estado_funis = funis.read().clone();
    let estado = quadro.read().clone();
    match (estado_funis, estado) {
        (Some(Err(e)), _) | (_, Some(Some((_, Err(e))))) => rsx! {
            div { class: "cartao", style: "margin-top:8px", Falha { erro: e } }
        },
        (Some(Ok(fs)), Some(Some((g, Ok(q))))) => {
            let nomes: Vec<(i64, String)> = fs.iter().map(|f| (f.id, f.nome.clone())).collect();
            let outras = etapas_de_outros_funis(&fs, q.funil_id);
            rsx! {
                // a vista local nasce de cada quadro que chega (chave = geracao): recarregar troca a vista inteira
                for (g, q) in [(g, q)] {
                    Vista { key: "{g}", q, padrao_meus, aviso, anuncio, perda, funis: nomes.clone(), outras: outras.clone() }
                }
            }
        }
        (Some(Ok(f)), _) if f.is_empty() => rsx! {
            div { class: "cartao vazio", style: "margin-top:8px", p { {t("funil.sem_funil")} } }
        },
        _ => {
            rsx! { div { class: "cartao suave", style: "margin-top:8px", {t("geral.carregando")} } }
        }
    }
}

#[component]
fn Vista(
    q: Quadro,
    padrao_meus: bool,
    aviso: Signal<AvisoDoQuadro>,
    anuncio: Signal<String>,
    perda: Signal<Option<Cartao>>,
    funis: Vec<(i64, String)>,
    outras: Vec<(i64, String)>,
) -> Element {
    let api = use_api();
    let mut escolhido = use_context::<Signal<FunilEscolhido>>();
    let pode_configurar = use_eu().perfil.pode(Permissao::FunilConfigurar);
    // em sinal: o "mover" e' chamado de varios lugares e precisa ser copiavel
    let lista_outras = use_signal(|| outras.clone());
    let eu = use_eu();
    let navegador = use_navigator();
    let mut so_meus = use_context::<Signal<SoMeus>>();
    let mut recarga = use_context::<Signal<RecargaNegocios>>();
    let mut folha_negocio = use_context::<Signal<FolhaNegocio>>();
    let mut filtro_lista = use_context::<Signal<crm360_tipos::negocio::BuscaNegocios>>();
    let pode = eu.perfil.pode(Permissao::NegocioEscrever);
    let mut vista = use_signal(|| q.clone());
    let mut arraste = use_signal(|| None::<Arraste>);
    let mut ignorar_clique = use_signal(|| false);
    let mut aviso = aviso;
    let mut anuncio = anuncio;
    let mut menu = use_signal(|| None::<i64>);
    let mut perda = perda;
    let mut fila = use_context::<Signal<FilaDoQuadro>>();
    let meus = so_meus().0.unwrap_or(padrao_meus);

    // o servidor recusou: o quadro volta ao que ele diz e a pessoa le o porque
    let mut recusado = move |titulo: String, e: ErroApi| {
        let atual = aviso.peek().0.clone();
        let falha = aviso_da_falha(atual, titulo, &e.mensagem, None);
        aviso.set(AvisoDoQuadro(Some(falha)));
        recarga.write().0 += 1;
    };

    // um pedido por cartao de cada vez: o passo novo segue com a revisao que a resposta trouxer. Roda fora da vista
    // (que e' refeita a cada quadro que chega), entao aqui so' se toca nela por `se_na_tela`
    let mandar = move |c: Cartao, primeiro: Passo| {
        let id = c.id;
        if !entrar_na_vez(&mut fila.write(), id, primeiro) {
            return;
        }
        dioxus::core::spawn_forever(async move {
            let (mut passo, mut rev) = (primeiro, c.rev);
            loop {
                let r = match passo {
                    Passo::Etapa(etapa_id) => {
                        let caminho = format!("/negocios/{id}/mover");
                        let p = PedidoMover { etapa_id, rev };
                        api.enviar::<Gravado, _>(Metodo::Post, &caminho, &p).await
                    }
                    Passo::Ganhar => {
                        let caminho = format!("/negocios/{id}/ganhar");
                        api.enviar::<Gravado, _>(Metodo::Post, &caminho, &Revisao { rev })
                            .await
                    }
                };
                // entrou outro usuario no meio: a fila foi zerada, e o que aconteceu nao e' da conta dele
                if !fila.peek().0.contains_key(&id) {
                    return;
                }
                match r {
                    Ok(g) => rev = g.rev,
                    Err(e) => {
                        passo_recusado(&mut fila.write(), id);
                        recusado(c.titulo.clone(), e);
                        return;
                    }
                }
                if passo == Passo::Ganhar {
                    let atual = aviso.peek().0.clone();
                    let ganho = aviso_do_ganho(atual, c.titulo.clone(), (id, rev));
                    se_na_tela(anuncio, |a| a.clone_from(&ganho.texto));
                    aviso.set(AvisoDoQuadro(Some(ganho)));
                }
                let mesma_vista = se_na_tela(vista, |q| acertar_rev(q, id, rev));
                let proximo = proximo_passo(&mut fila.write(), id, passo);
                match proximo {
                    Some(p) => passo = p,
                    None => {
                        fila.write().1.insert(id, Some(rev));
                        // o quadro que chegou no meio pode ser de antes deste passo
                        if !mesma_vista {
                            recarga.write().0 += 1;
                        }
                        return;
                    }
                }
            }
        });
    };

    let mut mandar_etapa = mandar;
    let mut mover = move |id: i64, etapa: i64| {
        let Some(c) = cartao_de(&vista.peek(), id) else {
            return;
        };
        let no_quadro = vista.peek().colunas.iter().any(|x| x.etapa.id == etapa);
        let para = if no_quadro {
            nome_da_etapa(&vista.peek(), etapa)
        } else {
            // etapa de outro funil: o cartao sai deste quadro
            lista_outras
                .peek()
                .iter()
                .find(|(x, _)| *x == etapa)
                .map(|(_, n)| n.clone())
                .unwrap_or_default()
        };
        if no_quadro {
            if !mover_no_quadro(
                &mut vista.write(),
                id,
                etapa,
                crate::hoje_no_fuso(eu.fuso_minutos),
            ) {
                return;
            }
        } else if tirar_do_quadro(&mut vista.write(), id).is_none() {
            return;
        }
        anuncio.set(
            t("funil.movido")
                .replace("{titulo}", &c.titulo)
                .replace("{etapa}", &para),
        );
        mandar_etapa(c, Passo::Etapa(etapa));
    };

    let mut mandar_ganho = mandar;
    let mut ganhar = move |id: i64| {
        let tirado = tirar_do_quadro(&mut vista.write(), id);
        if let Some(c) = tirado {
            mandar_ganho(c, Passo::Ganhar);
        }
    };

    // a folha da perda manda a revisao do cartao: espera o movimento que ainda nao voltou (o pedido tem prazo). Fora da
    // vista, que pode ser refeita no meio
    let perder = move |id: i64| {
        let Some(c) = cartao_de(&vista.peek(), id) else {
            return;
        };
        // recusa de antes nao conta: a pessoa ja' leu e soltou de novo
        if !fila.peek().0.contains_key(&id) {
            let mut perda = perda;
            perda.set(Some(c));
            return;
        }
        dioxus::core::spawn_forever(async move {
            while fila.peek().0.contains_key(&id) {
                crate::api::esperar(100).await;
            }
            // com a revisao que o movimento deixou, e nao a do quadro na hora de confirmar: a mudanca de outra pessoa no
            // meio da' conflito. Movimento recusado: a pessoa le o porque e decide de novo
            let acabou = fila.peek().1.get(&id).copied();
            if let Some(Some(rev)) = acabou {
                se_na_tela(perda, |p| *p = Some(Cartao { rev, ..c }));
            }
        });
    };

    // fora da vista, que e' refeita a cada quadro que chega: a resposta tem de ser dita mesmo assim
    let mut desfazer = move |id: i64, rev: i64| {
        let Some(Aviso { titulo, .. }) = aviso.peek().0.clone() else {
            return;
        };
        aviso.set(AvisoDoQuadro(None));
        dioxus::core::spawn_forever(async move {
            let r = api
                .enviar::<Gravado, _>(
                    Metodo::Post,
                    &format!("/negocios/{id}/reabrir"),
                    &Revisao { rev },
                )
                .await;
            if !api.e_de(eu.id) {
                return;
            }
            match r {
                Ok(_) => recarga.write().0 += 1,
                Err(e) if e.incerto() => {
                    // ficou sem resposta: pode ter reaberto
                    let agora = api.ler::<Negocio>(&format!("/negocios/{id}")).await;
                    if !api.e_de(eu.id) {
                        return;
                    }
                    let desfazer = match &agora {
                        Ok(n) if n.estado == EstadoNegocio::Aberto => {
                            recarga.write().0 += 1;
                            return;
                        }
                        // outra pessoa mexeu no meio: desfazer passaria por cima do que ela fez
                        Ok(n) if n.rev != rev => None,
                        Ok(_) | Err(_) => Some((id, rev)),
                    };
                    let atual = aviso.peek().0.clone();
                    let texto = if desfazer.is_some() {
                        e.mensagem
                    } else {
                        t("funil.mudou_no_meio").into()
                    };
                    let falha = aviso_da_falha(atual, titulo, &texto, desfazer);
                    aviso.set(AvisoDoQuadro(Some(falha)));
                    if desfazer.is_none() {
                        recarga.write().0 += 1;
                    }
                }
                Err(e) => recusado(titulo, e),
            }
        });
    };

    let mut soltar = move |id: i64, alvo: Alvo| {
        aviso.set(AvisoDoQuadro(None));
        match alvo {
            Alvo::Etapa(etapa) => mover(id, etapa),
            Alvo::Ganho => ganhar(id),
            // o cartao fica onde esta ate' a pessoa dizer o motivo (ou desistir)
            Alvo::Perdido => perder(id),
        }
    };

    let v = vista();
    let a = arraste();
    let arrastando = a.filter(|a| a.ativo);
    let etapas: Vec<(i64, String)> = v
        .colunas
        .iter()
        .map(|c| (c.etapa.id, c.etapa.nome.clone()))
        .collect();

    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { "{v.funil_nome}" }
                span { class: "suave", id: "resumo-funil",
                    {t("funil.resumo").replace("{n}", &v.quantidade.to_string()).replace("{valor}", &reais(v.total_centavos))}
                }
            }
            div { class: "acoes",
                button {
                    class: "botao contorno",
                    id: "ver-lista",
                    onclick: {
                        let funil_id = v.funil_id;
                        move |_| {
                            filtro_lista.set(crm360_tipos::negocio::BuscaNegocios {
                                funil_id: Some(funil_id),
                                ..Default::default()
                            });
                            navegador.push(Rota::Negocios {});
                        }
                    },
                    {t("funil.ver_lista")}
                }
                if pode_configurar {
                    Link { class: "botao", id: "configurar", to: Rota::Configurar {}, {t("funil.configurar")} }
                }
                if pode {
                    button {
                        class: "botao cheio",
                        id: "novo-negocio",
                        onclick: move |_| folha_negocio.set(FolhaNegocio(true)),
                        {t("funil.novo")}
                    }
                }
            }
        }
        if funis.len() > 1 {
            div { class: "chips", role: "tablist", id: "trocar-funil", "aria-label": t("funil.trocar"),
                for (fid, fnome) in funis.iter().cloned() {
                    button {
                        class: if fid == v.funil_id { "chip ativo" } else { "chip" },
                        role: "tab",
                        "aria-selected": if fid == v.funil_id { "true" } else { "false" },
                        "data-funil": "{fid}",
                        onclick: move |_| escolhido.set(FunilEscolhido(Some(fid))),
                        "{fnome}"
                    }
                }
            }
        }
        div { class: "chips", role: "group", "aria-label": t("funil.filtro"),
            for (valor, nome) in [(true, t("funil.meus")), (false, t("funil.todos"))] {
                button {
                    class: if meus == valor { "chip ativo" } else { "chip" },
                    id: if valor { "filtro-meus" } else { "filtro-todos" },
                    "aria-pressed": if meus == valor { "true" } else { "false" },
                    onclick: move |_| so_meus.set(SoMeus(Some(valor))),
                    "{nome}"
                }
            }
        }
        if let Some(av) = aviso().0 {
            div { class: if !av.falha.is_empty() { "falha" } else { "aviso" }, id: "aviso-quadro", role: "status",
                span { {av.tudo()} }
                if let Some((id, rev)) = av.desfazer {
                    button { class: "link", id: "desfazer", onclick: move |_| desfazer(id, rev), {t("funil.desfazer")} }
                }
            }
        }
        div { class: "so-leitor", "aria-live": "polite", id: "anuncio", "{anuncio}" }
        div {
            class: if arrastando.is_some() { "quadro arrastando" } else { "quadro" },
            id: "quadro",
            onpointermove: move |e: PointerEvent| {
                let Some(mut x) = arraste() else { return };
                let p = e.client_coordinates();
                x.x = p.x;
                x.y = p.y;
                if !x.ativo {
                    let andou = ((x.x - x.x0).powi(2) + (x.y - x.y0).powi(2)).sqrt();
                    if andou < LIMIAR {
                        return;
                    }
                    x.ativo = true;
                    capturar(x.id, x.pointer);
                }
                plataforma::rolar_na_borda("quadro", p.x, rolagem_na_borda);
                arraste.set(Some(x));
                // no aplicativo a resposta chega depois: vale se ainda e' o mesmo arraste
                plataforma::sob_o_ponto(p.x, p.y, move |achado| {
                    let mut arraste = arraste;
                    let atual = *arraste.peek();
                    if let Some(mut atual) = atual.filter(|a| a.id == x.id && a.pointer == x.pointer) {
                        atual.sobre = alvo_do_atributo(achado);
                        arraste.set(Some(atual));
                    }
                });
            },
            onpointerup: move |e: PointerEvent| {
                let Some(x) = arraste() else { return };
                arraste.set(None);
                if !x.ativo {
                    return;
                }
                ignorar_clique.set(true);
                let p = e.client_coordinates();
                plataforma::sob_o_ponto(p.x, p.y, move |achado| {
                    if let Some(alvo) = alvo_do_atributo(achado) {
                        let mut soltar = soltar;
                        soltar(x.id, alvo);
                    }
                });
            },
            onpointercancel: move |_| arraste.set(None),
            for (i, c) in v.colunas.iter().cloned().enumerate() {
                div {
                    key: "{c.etapa.id}",
                    // a cor da etapa vem da posicao dela no funil
                    class: if arrastando.is_some_and(|a| a.sobre == Some(Alvo::Etapa(c.etapa.id))) { "coluna sobre {classe_da_categoria(i as i64)}" } else { "coluna {classe_da_categoria(i as i64)}" },
                    "data-etapa": "{c.etapa.id}",
                    "aria-label": "{c.etapa.nome}",
                    div { class: "cabeca-coluna",
                        div { class: "secao",
                            h2 { class: "nome-coluna", "{c.etapa.nome}" }
                            span { class: "legenda", "{c.quantidade}" }
                        }
                        div { class: "secao",
                            span { class: "rotulo", {reais(c.total_centavos)} }
                            if c.parados > 0 {
                                span { class: "pilula p-parado",
                                    {t("funil.parados").replace("{n}", &c.parados.to_string())}
                                }
                            }
                        }
                        if c.quantidade > c.cartoes.len() as i64 {
                            div { class: "legenda mais-na-coluna",
                                {t("funil.mostrando").replace("{n}", &c.cartoes.len().to_string()).replace("{total}", &c.quantidade.to_string())}
                            }
                        }
                    }
                    if c.cartoes.is_empty() {
                        p { class: "legenda vazio-coluna", {t("funil.coluna_vazia")} }
                    }
                    for n in c.cartoes.iter().cloned() {
                        div {
                            key: "{n.id}",
                            class: format!(
                                "negocio {} {}",
                                tom_do_cartao(&n),
                                if a.is_some_and(|a| a.ativo && a.id == n.id) { "saindo" } else { "" }
                            ),
                            "data-negocio": "{n.id}",
                            onpointerdown: move |e: PointerEvent| {
                                ignorar_clique.set(false);
                                // so' o mouse arrasta pelo cartao inteiro; no toque, arrastar o cartao rola o quadro
                                if !pode || e.pointer_type() != "mouse" {
                                    return;
                                }
                                let p = e.client_coordinates();
                                arraste.set(Some(Arraste { id: n.id, pointer: e.pointer_id(), x0: p.x, y0: p.y, x: p.x, y: p.y, ativo: false, sobre: None }));
                            },
                            div { class: "topo-cartao",
                                button {
                                    class: "titulo-cartao",
                                    onclick: move |_| {
                                        if ignorar_clique() {
                                            ignorar_clique.set(false);
                                            return;
                                        }
                                        navegador.push(Rota::Negocio { id: n.id });
                                    },
                                    "{n.titulo}"
                                }
                                if pode {
                                    button {
                                        class: "alca",
                                        title: t("funil.arrastar"),
                                        "aria-hidden": "true",
                                        tabindex: "-1",
                                        onpointerdown: move |e: PointerEvent| {
                                            e.stop_propagation();
                                            ignorar_clique.set(false);
                                            let p = e.client_coordinates();
                                            capturar(n.id, e.pointer_id());
                                            arraste.set(Some(Arraste { id: n.id, pointer: e.pointer_id(), x0: p.x, y0: p.y, x: p.x, y: p.y, ativo: true, sobre: None }));
                                        },
                                        span { class: "pontos" }
                                    }
                                }
                            }
                            div { class: "legenda", "{n.pessoa_nome}" if n.exemplo { " " crate::exemplos::SeloExemplo {} } }
                            if n.tarefa_atrasada || n.previsao_vencida {
                                div { class: "atrasos-cartao",
                                    if n.tarefa_atrasada {
                                        span { class: "pilula p-perigo", "data-atraso": "tarefa", {t("funil.tarefa_atrasada")} }
                                    }
                                    if n.previsao_vencida {
                                        span { class: "pilula p-perigo", "data-atraso": "previsao", {t("funil.previsao_vencida")} }
                                    }
                                }
                            }
                            if n.sem_tarefa {
                                div { class: "sem-tarefa", title: t("funil.sem_tarefa_explica"), {t("funil.sem_tarefa")} }
                            }
                            div { class: "pe-cartao",
                                span { class: "rotulo", {reais(n.valor_centavos)} }
                                if n.parado {
                                    span { class: "pilula p-parado", title: t("funil.parado_explica"),
                                        {t("funil.parado_ha").replace("{dias}", &dias_na_etapa(n.dias_na_etapa))}
                                    }
                                } else if !n.mover_ate.is_empty() {
                                    span { class: "legenda", "data-mover-ate": "{n.mover_ate}", title: t("funil.mover_ate_explica"),
                                        {dias_na_etapa(n.dias_na_etapa)} " · " {t("funil.mover_ate").replace("{dia}", &dia_e_mes(&n.mover_ate))}
                                    }
                                } else {
                                    span { class: "legenda", {dias_na_etapa(n.dias_na_etapa)} }
                                }
                                if !meus && !n.responsavel_nome.is_empty() {
                                    span { class: "avatar p", title: "{n.responsavel_nome}", {iniciais(&n.responsavel_nome)} }
                                }
                            }
                            if let Some(pct) = n.previsao_pct {
                                div { class: "previsao-cartao",
                                    div {
                                        class: "barra-previsao",
                                        role: "progressbar",
                                        "aria-valuemin": "0",
                                        "aria-valuemax": "100",
                                        "aria-valuenow": "{pct}",
                                        "aria-label": t("funil.ate_a_previsao"),
                                        div { class: "barra-feita tom-{tom_da_barra(pct, n.previsao_vencida)}", style: "width:{pct}%" }
                                    }
                                    span { class: "legenda", {t("funil.previsao_dia").replace("{dia}", &dia_e_mes(&n.previsao))} }
                                }
                            }
                            if pode {
                                button {
                                    class: "botao contorno pequeno mover",
                                    "aria-label": t("funil.mover_rotulo").replace("{titulo}", &n.titulo),
                                    onpointerdown: move |e: PointerEvent| e.stop_propagation(),
                                    onclick: move |_| menu.set(Some(n.id)),
                                    {t("funil.mover")}
                                }
                            }
                        }
                    }
                }
            }
        }
        if v.quantidade == 0 {
            div { class: "cartao vazio", id: "quadro-vazio",
                p { if meus { {t("funil.vazio_meus")} } else { {t("funil.vazio")} } }
            }
        }
        if let Some(x) = arrastando {
            if let Some(n) = cartao_de(&v, x.id) {
                div { class: "fantasma", style: "left:{x.x}px;top:{x.y}px",
                    b { "{n.titulo}" }
                    div { class: "legenda", "{n.pessoa_nome}" }
                }
            }
            div { class: "zona-fechar",
                div { class: if x.sobre == Some(Alvo::Ganho) { "alvo ganho sobre" } else { "alvo ganho" }, "data-fechar": "ganho", {t("funil.ganhou")} }
                div { class: if x.sobre == Some(Alvo::Perdido) { "alvo perdido sobre" } else { "alvo perdido" }, "data-fechar": "perdido", {t("funil.perdeu")} }
            }
        }
        if let Some(id) = menu() {
            if let Some(n) = cartao_de(&v, id) {
                MenuMover {
                    titulo: n.titulo.clone(),
                    etapas: etapas.clone(),
                    outras: outras.clone(),
                    atual: v.colunas.iter().find(|c| c.cartoes.iter().any(|x| x.id == id)).map(|c| c.etapa.id),
                    ao_escolher: move |alvo: Option<Alvo>| {
                        menu.set(None);
                        if let Some(alvo) = alvo {
                            soltar(id, alvo);
                        }
                    },
                }
            }
        }
        if let Some(n) = perda() {
            FolhaPerda {
                id: n.id,
                rev: n.rev,
                titulo: n.titulo.clone(),
                ao_terminar: move |fim: FimDaFolha| {
                    perda.set(None);
                    if fim.rele() {
                        if fim == FimDaFolha::Gravou && tirar_do_quadro(&mut vista.write(), n.id).is_some() {
                            anuncio.set(t("funil.perdido").replace("{titulo}", &n.titulo));
                        }
                        recarga.write().0 += 1;
                    }
                },
            }
        }
    }
}

/// A lista de destinos de um cartao: as etapas do funil, "Ganhou" e "Perdeu".
#[component]
pub(crate) fn MenuMover(
    titulo: String,
    etapas: Vec<(i64, String)>,
    atual: Option<i64>,
    outras: Vec<(i64, String)>,
    ao_escolher: EventHandler<Option<Alvo>>,
) -> Element {
    rsx! {
        crate::folha::Veu {
            fechar: move |_| ao_escolher.call(None),
            div {
                class: "folha",
                id: "menu-mover",
                role: "dialog",
                "aria-label": t("funil.mover_rotulo").replace("{titulo}", &titulo),
                onclick: move |e| e.stop_propagation(),
                div { class: "pega" }
                h2 { class: "titulo-folha", {t("funil.mover_para")} }
                p { class: "suave", "{titulo}" }
                div { class: "grade",
                    for (id, nome) in etapas {
                        button {
                            class: if Some(id) == atual { "botao largo contorno" } else { "botao largo" },
                            disabled: Some(id) == atual,
                            "data-destino": "{id}",
                            onclick: move |_| ao_escolher.call(Some(Alvo::Etapa(id))),
                            if Some(id) == atual { {t("funil.etapa_atual").replace("{etapa}", &nome)} } else { "{nome}" }
                        }
                    }
                    if !outras.is_empty() {
                        div { class: "rotulo", style: "margin-top:8px", {t("funil.outro_funil")} }
                        for (id, nome) in outras {
                            button {
                                class: "botao largo contorno",
                                "data-destino": "{id}",
                                onclick: move |_| ao_escolher.call(Some(Alvo::Etapa(id))),
                                "{nome}"
                            }
                        }
                    }
                    button { class: "botao largo ganhar", id: "menu-ganhou", onclick: move |_| ao_escolher.call(Some(Alvo::Ganho)), {t("funil.ganhou")} }
                    button { class: "botao largo perder", id: "menu-perdeu", onclick: move |_| ao_escolher.call(Some(Alvo::Perdido)), {t("funil.perdeu")} }
                }
                div { class: "acoes fim", style: "margin-top:12px",
                    button { class: "botao", onclick: move |_| ao_escolher.call(None), {t("geral.cancelar")} }
                }
            }
        }
    }
}

/// O alvo que o atributo achado sob o ponto diz: a coluna (`data-etapa`) ou a zona de fechar (`data-fechar`).
fn alvo_do_atributo(achado: Option<(String, String)>) -> Option<Alvo> {
    let (nome, valor) = achado?;
    match (nome.as_str(), valor.as_str()) {
        ("etapa", e) => e.parse().ok().map(Alvo::Etapa),
        ("fechar", "ganho") => Some(Alvo::Ganho),
        ("fechar", "perdido") => Some(Alvo::Perdido),
        _ => None,
    }
}

/// Prende o ponteiro no cartao: soltar fora do quadro (ou fora da janela) ainda chega aqui.
fn capturar(negocio: i64, pointer: i32) {
    plataforma::prender_ponteiro(&format!("[data-negocio=\"{negocio}\"]"), pointer);
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_falha_nao_tira_o_desfazer_de_outro_negocio() {
        let ganho = |atual| aviso_do_ganho(atual, "B".into(), (2, 5));
        let falha = |atual| aviso_da_falha(atual, "A".into(), "Sem resposta.", Some((1, 3)));
        let a = falha(Some(ganho(None)));
        assert_eq!(
            (a.tudo().as_str(), a.titulo.as_str(), a.desfazer),
            ("A: Sem resposta. B: ganho.", "B", Some((2, 5)))
        );
        let a = falha(None);
        assert_eq!(
            (a.tudo().as_str(), a.desfazer),
            ("A: Sem resposta.", Some((1, 3)))
        );
        // na outra ordem: o ganho que chega depois nao apaga o motivo da falha
        let a = ganho(Some(a));
        assert_eq!(
            (a.tudo().as_str(), a.desfazer),
            ("A: Sem resposta. B: ganho.", Some((2, 5)))
        );
        // de volta a' tela, fica a falha; o ganho de antes e o botao dele, nao
        let volta = a.clone().de_volta().unwrap();
        assert_eq!(
            (volta.tudo().as_str(), volta.desfazer),
            ("A: Sem resposta.", None)
        );
        assert_eq!(ganho(None).de_volta(), None);
        assert_eq!(
            falha(None).de_volta().and_then(|a| a.desfazer),
            Some((1, 3))
        );
        // e a falha seguinte toma o lugar da anterior, sem empilhar
        assert_eq!(falha(Some(a)).tudo(), "A: Sem resposta. B: ganho.");
    }

    #[test]
    fn o_cartao_solto_de_novo_antes_da_resposta_segue_para_o_ultimo_lugar() {
        use Passo::{Etapa, Ganhar};
        let mut a = FilaDoQuadro::default();
        assert!(entrar_na_vez(&mut a, 7, Etapa(1)));
        assert!(!entrar_na_vez(&mut a, 7, Etapa(2)));
        assert!(!entrar_na_vez(&mut a, 7, Etapa(3)));
        assert!(
            entrar_na_vez(&mut a, 8, Etapa(1)),
            "outro cartao nao espera"
        );
        assert_eq!(proximo_passo(&mut a, 7, Etapa(1)), Some(Etapa(3)));
        // ganhar com o movimento no ar tambem entra na fila
        assert!(!entrar_na_vez(&mut a, 7, Ganhar));
        assert_eq!(proximo_passo(&mut a, 7, Etapa(3)), Some(Ganhar));
        assert_eq!(proximo_passo(&mut a, 7, Ganhar), None);
        assert!(
            entrar_na_vez(&mut a, 7, Etapa(1)),
            "acabou: a vez abre de novo"
        );
        // solto noutro lugar e devolvido ao que ja' gravou: nada a mandar
        assert!(!entrar_na_vez(&mut a, 7, Etapa(2)));
        assert!(!entrar_na_vez(&mut a, 7, Etapa(1)));
        assert_eq!(proximo_passo(&mut a, 7, Etapa(1)), None);
        // a recusa de um cartao nao vale para outro, e some quando ele anda de novo
        assert!(entrar_na_vez(&mut a, 9, Etapa(1)));
        passo_recusado(&mut a, 8);
        assert_eq!((a.1.get(&8), a.1.get(&9)), (Some(&None), None));
        assert!(!a.0.contains_key(&8));
        assert!(entrar_na_vez(&mut a, 8, Etapa(2)));
        assert!(!a.1.contains_key(&8));
        // entrou outro usuario no meio: a fila zerada encerra a vez de quem saiu
        assert_eq!(
            proximo_passo(&mut FilaDoQuadro::default(), 8, Etapa(1)),
            None
        );
    }

    #[test]
    fn o_atributo_sob_o_ponto_vira_o_alvo() {
        let a = |n: &str, v: &str| alvo_do_atributo(Some((n.into(), v.into())));
        assert_eq!(a("etapa", "7"), Some(Alvo::Etapa(7)));
        assert_eq!(a("fechar", "ganho"), Some(Alvo::Ganho));
        assert_eq!(a("fechar", "perdido"), Some(Alvo::Perdido));
        assert_eq!(a("etapa", "x"), None);
        assert_eq!(a("fechar", "outro"), None);
        assert_eq!(a("ganho", "ganho"), None);
        assert_eq!(alvo_do_atributo(None), None);
    }
    use crm360_tipos::negocio::{Coluna, Etapa};

    fn cartao(id: i64, valor: i64, parado: bool) -> Cartao {
        Cartao {
            id,
            titulo: format!("N{id}"),
            pessoa_id: 1,
            pessoa_nome: "Helena".into(),
            valor_centavos: valor,
            previsao: String::new(),
            responsavel_id: None,
            responsavel_nome: String::new(),
            dias_na_etapa: if parado { 9 } else { 1 },
            parado,
            sem_tarefa: false,
            tarefa_atrasada: false,
            previsao_vencida: false,
            mover_ate: String::new(),
            previsao_pct: None,
            rev: 1,
            exemplo: false,
        }
    }

    const HOJE: Date = time::macros::date!(2026 - 12 - 13);

    fn coluna(etapa: i64, cartoes: Vec<Cartao>) -> Coluna {
        Coluna {
            etapa: Etapa {
                id: etapa,
                funil_id: 1,
                nome: format!("E{etapa}"),
                posicao: etapa,
                dias_parado: 3,
                arquivada: false,
                rev: 1,
            },
            quantidade: cartoes.len() as i64,
            total_centavos: cartoes.iter().map(|c| c.valor_centavos).sum(),
            parados: cartoes.iter().filter(|c| c.parado).count() as i64,
            cartoes,
        }
    }

    fn quadro() -> Quadro {
        let colunas = vec![
            coluna(10, vec![cartao(1, 100, true), cartao(2, 200, false)]),
            coluna(20, vec![cartao(3, 300, false)]),
        ];
        Quadro {
            funil_id: 1,
            funil_nome: "Vendas".into(),
            quantidade: 3,
            total_centavos: 600,
            colunas,
        }
    }

    #[test]
    fn mover_leva_o_cartao_e_os_numeros_para_a_outra_coluna() {
        let mut q = quadro();
        assert!(mover_no_quadro(&mut q, 1, 20, HOJE));
        let (a, b) = (&q.colunas[0], &q.colunas[1]);
        assert_eq!((a.quantidade, a.total_centavos, a.parados), (1, 200, 0));
        assert_eq!((b.quantidade, b.total_centavos, b.parados), (2, 400, 0));
        let movido = b.cartoes.last().unwrap();
        assert_eq!(
            (
                movido.id,
                movido.dias_na_etapa,
                movido.parado,
                movido.mover_ate.as_str()
            ),
            (1, 0, false, "2026-12-16")
        );
        // o funil continua com os mesmos negocios abertos
        assert_eq!((q.quantidade, q.total_centavos), (3, 600));
    }

    #[test]
    fn mover_para_etapa_sem_limite_tira_o_prazo() {
        let mut q = quadro();
        q.colunas[1].etapa.dias_parado = 0;
        q.colunas[0].cartoes[0].mover_ate = "2026-12-01".into();
        assert!(mover_no_quadro(&mut q, 1, 20, HOJE));
        assert_eq!(q.colunas[1].cartoes.last().unwrap().mover_ate, "");
    }

    #[test]
    fn o_atraso_pesa_mais_que_o_parado() {
        let mut c = cartao(1, 100, true);
        assert_eq!(tom_do_cartao(&c), "parado");
        c.tarefa_atrasada = true;
        assert_eq!(tom_do_cartao(&c), "atrasado");
        c.tarefa_atrasada = false;
        c.previsao_vencida = true;
        assert_eq!(tom_do_cartao(&c), "atrasado");
        assert_eq!(tom_do_cartao(&cartao(2, 100, false)), "");
    }

    #[test]
    fn a_barra_esquenta_perto_da_previsao() {
        assert_eq!(tom_da_barra(79, false), "primaria");
        assert_eq!(tom_da_barra(80, false), "atencao");
        assert_eq!(tom_da_barra(100, true), "perigo");
        assert_eq!(dia_e_mes("2026-12-06"), "06/12");
        assert_eq!(dia_e_mes(""), "");
    }

    #[test]
    fn mover_para_a_mesma_coluna_ou_para_fora_do_quadro_nao_muda_nada() {
        let mut q = quadro();
        let antes = q.clone();
        assert!(!mover_no_quadro(&mut q, 1, 10, HOJE));
        assert!(!mover_no_quadro(&mut q, 1, 99, HOJE));
        assert!(!mover_no_quadro(&mut q, 42, 20, HOJE));
        assert_eq!(q, antes);
    }

    #[test]
    fn ganhar_ou_perder_tira_o_cartao_e_desce_os_numeros() {
        let mut q = quadro();
        let c = tirar_do_quadro(&mut q, 1).unwrap();
        assert_eq!(c.id, 1);
        assert_eq!(
            (
                q.colunas[0].quantidade,
                q.colunas[0].total_centavos,
                q.colunas[0].parados
            ),
            (1, 200, 0)
        );
        assert_eq!((q.quantidade, q.total_centavos), (2, 500));
        assert!(tirar_do_quadro(&mut q, 1).is_none());
    }

    #[test]
    fn arrastar_na_borda_rola_o_quadro_para_aquele_lado() {
        assert!(rolagem_na_borda(10.0, 0.0, 390.0) < 0.0);
        assert!(rolagem_na_borda(380.0, 0.0, 390.0) > 0.0);
        assert_eq!(rolagem_na_borda(195.0, 0.0, 390.0), 0.0);
        // o quadro nao comeca no zero da janela (trilho lateral na mesa)
        assert_eq!(rolagem_na_borda(130.0, 108.0, 1366.0), -PASSO_DA_BORDA);
        assert_eq!(rolagem_na_borda(160.0, 108.0, 1366.0), 0.0);
    }

    #[test]
    fn o_mover_para_oferece_as_etapas_dos_outros_funis_com_o_nome_do_funil() {
        let funil = |id: i64, nome: &str, etapas: &[(i64, &str)]| DadosFunil {
            id,
            nome: nome.into(),
            posicao: id,
            arquivado: false,
            rev: 1,
            etapas: etapas
                .iter()
                .map(|(e, n)| Etapa {
                    id: *e,
                    funil_id: id,
                    nome: (*n).into(),
                    posicao: 0,
                    dias_parado: 0,
                    arquivada: false,
                    rev: 1,
                })
                .collect(),
        };
        let fs = [
            funil(1, "Vendas", &[(10, "Novo")]),
            funil(
                2,
                "Pós-venda",
                &[(20, "Implantação"), (21, "Acompanhamento")],
            ),
        ];
        assert_eq!(
            etapas_de_outros_funis(&fs, 1),
            [
                (20, "Pós-venda · Implantação".to_string()),
                (21, "Pós-venda · Acompanhamento".to_string())
            ]
        );
        assert_eq!(
            etapas_de_outros_funis(&fs, 2),
            [(10, "Vendas · Novo".to_string())]
        );
        assert!(etapas_de_outros_funis(&fs[..1], 1).is_empty());
    }

    #[test]
    fn a_revisao_gravada_vai_para_o_cartao() {
        let mut q = quadro();
        acertar_rev(&mut q, 3, 7);
        assert_eq!(cartao_de(&q, 3).unwrap().rev, 7);
        assert_eq!(cartao_de(&q, 1).unwrap().rev, 1);
    }
}
