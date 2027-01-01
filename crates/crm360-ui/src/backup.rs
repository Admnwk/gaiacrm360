// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A tela de backup (so' o administrador): as copias que o servidor guarda, a ultima rodada, fazer um agora e
//! quantas guardar. Restaurar nao tem botao: e' pela console, com o servidor parado (o banco inteiro e' trocado).

use crm360_tipos::acesso::Permissao;
use crm360_tipos::backup::{PoliticaBackup, RodadaBackup, SituacaoBackup};
use dioxus::prelude::*;

use crate::api::{use_api, ErroApi, Metodo};
use crate::entrar::Falha;
use crate::formato::{data, hora};
use crate::textos::t;
use crate::{use_eu, Catalogo, Rota};

/// O tamanho para ler: `512 bytes`, `12 KB`, `1,5 MB`.
pub(crate) fn tamanho(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if bytes < KB {
        format!("{bytes} bytes")
    } else if bytes < MB {
        format!("{} KB", bytes.div_ceil(KB))
    } else {
        // uma casa decimal, com virgula
        let decimos = (bytes * 10 + MB / 2) / MB;
        format!("{},{} MB", decimos / 10, decimos % 10)
    }
}

/// O numero digitado num campo da regra; vazio ou invalido = `None`.
pub(crate) fn numero(texto: &str) -> Option<u32> {
    texto.trim().parse().ok()
}

/// Como foi a rodada, numa frase: o erro, o aviso ou a copia.
pub(crate) fn resumo(r: &RodadaBackup, cat: &Catalogo) -> (bool, String) {
    if let Some(e) = &r.erro {
        return (false, cat.texto(e));
    }
    let mut s = match &r.copia {
        Some(c) => t("backup.rodada_ok")
            .replace("{tabelas}", &c.tabelas.to_string())
            .replace("{linhas}", &c.linhas.to_string())
            .replace("{tamanho}", &tamanho(c.bytes)),
        None => String::new(),
    };
    if r.removidos > 0 {
        s.push(' ');
        s.push_str(&t("backup.removidos").replace("{n}", &r.removidos.to_string()));
    }
    match &r.aviso {
        Some(a) => (false, format!("{s} {}", cat.texto(a))),
        None => (true, s),
    }
}

/// Muda a cada backup feito ou regra gravada: a tela rele.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Recarga(u32);

#[component]
pub(crate) fn Backup() -> Element {
    let api = use_api();
    let eu = use_eu();
    let recarga = use_signal(Recarga::default);
    let situacao = use_resource(move || async move {
        let _ = recarga();
        api.ler::<SituacaoBackup>("/backups").await
    });
    if !eu.perfil.pode(Permissao::BackupGerir) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px",
                p { class: "suave", {t("backup.sem_acesso")} }
            }
        };
    }
    let estado = situacao.read().clone();
    rsx! {
        div { class: "cabeca quebra",
            div {
                h1 { {t("backup.titulo")} }
                p { class: "suave", {t("backup.explica")} }
            }
        }
        match estado {
            None => rsx! { div { class: "cartao suave", {t("geral.carregando")} } },
            Some(Err(e)) => rsx! { div { class: "cartao", Falha { erro: e } } },
            Some(Ok(s)) => rsx! {
                Painel { s, recarga }
            },
        }
    }
}

/// No Hoje de quem cuida do backup: ele parou de sair. A tela de backup ninguem abre todo dia.
#[component]
pub(crate) fn AvisoDoBackup() -> Element {
    let api = use_api();
    let eu = use_eu();
    let gere = eu.perfil.pode(Permissao::BackupGerir);
    let lido = use_resource(move || async move {
        if !gere {
            return None;
        }
        Some(api.ler::<SituacaoBackup>("/backups").await)
    });
    let texto = match lido.read().as_ref().and_then(Option::as_ref) {
        Some(Ok(s)) => s.em_falta.clone(),
        Some(Err(e)) if e.codigo != "backup.sem_pasta" => e.mensagem.clone(),
        _ => String::new(),
    };
    if texto.is_empty() {
        return rsx! {};
    }
    rsx! {
        Link { class: "aviso perigo", id: "aviso-backup", to: Rota::Backup {}, "{texto}" }
    }
}

#[component]
fn Painel(s: SituacaoBackup, recarga: Signal<Recarga>) -> Element {
    let api = use_api();
    let eu = use_eu();
    let catalogo = use_context::<Signal<Catalogo>>();
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    let fazer = move |_| async move {
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        match api
            .enviar::<RodadaBackup, _>(Metodo::Post, "/backups", &serde_json::json!({}))
            .await
        {
            Ok(_) => recarga.write().0 += 1,
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };
    let cat = catalogo.read().clone();
    let quando = |iso: &str| {
        format!(
            "{} {}",
            data(iso, eu.fuso_minutos),
            hora(iso, eu.fuso_minutos)
        )
    };
    let automatico = if s.intervalo_horas == 0 {
        t("backup.automatico_desligado").to_string()
    } else {
        t("backup.automatico").replace("{n}", &s.intervalo_horas.to_string())
    };
    rsx! {
        div { class: "cartao", id: "backup-agora", style: "margin-bottom:12px",
            div { class: "secao",
                div { class: "meio",
                    b { {automatico} }
                    div { class: "legenda", id: "backup-espelho",
                        if s.espelho { {t("backup.com_espelho")} } else { {t("backup.sem_espelho")} }
                    }
                }
                button {
                    class: "botao cheio",
                    id: "fazer-backup",
                    disabled: enviando(),
                    onclick: fazer,
                    if enviando() { {t("backup.fazendo")} } else { {t("backup.fazer")} }
                }
            }
            if let Some(r) = &s.ultima {
                {
                    let (ok, texto) = resumo(r, &cat);
                    rsx! {
                        div { class: if ok { "aviso ok" } else { "aviso" }, id: "ultima-rodada", role: "status",
                            b { {t("backup.ultima").replace("{quando}", &quando(&r.em))} }
                            " "
                            span { "{texto}" }
                        }
                    }
                }
            }
            if let Some(e) = erro() { Falha { erro: e } }
        }
        div { class: "cartao", style: "margin-bottom:12px",
            h2 { {t("backup.copias")} }
            if s.itens.is_empty() {
                p { class: "suave", id: "sem-backups", {t("backup.nenhum")} }
            }
            div { id: "backups",
                for i in s.itens.iter() {
                    div { class: "item lote", key: "{i.nome}", "data-backup": "{i.nome}",
                        div { class: "secao",
                            div { class: "meio",
                                b { {quando(&i.em)} }
                                div { class: "legenda", "{i.nome} · " {tamanho(i.bytes)} }
                            }
                            if !i.com_cofre {
                                span { class: "pilula p-ina", {t("backup.sem_cofre")} }
                            }
                        }
                    }
                }
            }
            p { class: "legenda", {t("backup.restaurar")} }
        }
        Regra { p: s.politica, ilegivel: s.politica_ilegivel, recarga }
    }
}

#[component]
fn Regra(p: PoliticaBackup, ilegivel: bool, recarga: Signal<Recarga>) -> Element {
    let api = use_api();
    let mut dias = use_signal(|| p.diarios.to_string());
    let mut semanas = use_signal(|| p.semanais.to_string());
    let mut meses = use_signal(|| p.mensais.to_string());
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut gravado = use_signal(|| false);
    let mut enviando = use_signal(|| false);
    // a regra que as caixas mostram, com a revisao dela: a que chega depois (alguem mudou e a tela releu) so' entra se
    // ninguem mexeu nas caixas. Senao, salvar acusa o conflito em vez de apagar a mudanca do outro
    let mut lida = use_signal(|| p);
    let mut mostrar = move |n: PoliticaBackup| {
        lida.set(n);
        dias.set(n.diarios.to_string());
        semanas.set(n.semanais.to_string());
        meses.set(n.mensais.to_string());
    };
    let lidos = move || match (numero(&dias()), numero(&semanas()), numero(&meses())) {
        (Some(d), Some(s), Some(m)) => Some(PoliticaBackup {
            diarios: d,
            semanais: s,
            mensais: m,
            rev: lida().rev,
        }),
        _ => None,
    };
    use_effect(use_reactive!(|(p,)| {
        let agora = *lida.peek();
        let intocadas = *dias.peek() == agora.diarios.to_string()
            && *semanas.peek() == agora.semanais.to_string()
            && *meses.peek() == agora.mensais.to_string();
        if intocadas && agora != p {
            mostrar(p);
        }
    }));
    let salvar = move |_| async move {
        let Some(nova) = lidos() else {
            return;
        };
        if enviando() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        gravado.set(false);
        match api
            .enviar::<PoliticaBackup, _>(Metodo::Put, "/backups/politica", &nova)
            .await
        {
            Ok(g) => {
                // o que se digitou enquanto gravava fica nas caixas
                lida.set(g);
                gravado.set(true);
                recarga.write().0 += 1;
            }
            Err(e) => {
                // outra pessoa mudou: as caixas passam ao que a tela tem, e a recarga traz o mais novo
                if e.status == 409 {
                    mostrar(p);
                    recarga.write().0 += 1;
                }
                erro.set(Some(e));
            }
        }
        enviando.set(false);
    };
    let e = erro();
    let do_campo = e
        .as_ref()
        .and_then(|x| x.do_campo("politica").map(str::to_string));
    let mudou = ilegivel || lidos() != Some(lida());
    rsx! {
        div { class: "cartao", id: "regra-backup",
            h2 { {t("backup.regra")} }
            p { class: "legenda", {t("backup.regra_explica")} }
            if ilegivel { div { class: "aviso", id: "regra-ilegivel", role: "alert", {t("backup.regra_ilegivel")} } }
            div { class: "linha-campo",
                label { class: "campo",
                    span { {t("backup.dias")} }
                    input { id: "regra-dias", inputmode: "numeric", value: "{dias}", oninput: move |ev| dias.set(ev.value()) }
                }
                label { class: "campo",
                    span { {t("backup.semanas")} }
                    input { id: "regra-semanas", inputmode: "numeric", value: "{semanas}", oninput: move |ev| semanas.set(ev.value()) }
                }
                label { class: "campo",
                    span { {t("backup.meses")} }
                    input { id: "regra-meses", inputmode: "numeric", value: "{meses}", oninput: move |ev| meses.set(ev.value()) }
                }
            }
            if lidos().is_none() {
                small { class: "erro-campo", id: "regra-numero", {t("backup.so_numero")} }
            }
            if let Some(m) = do_campo { small { class: "erro-campo", id: "regra-erro", "{m}" } }
            if let Some(x) = e.and_then(|x| x.sem_caixa(&["politica"])) { Falha { erro: x } }
            div { class: "acoes",
                button {
                    class: "botao cheio",
                    id: "salvar-regra",
                    disabled: enviando() || lidos().is_none() || !mudou,
                    onclick: salvar,
                    {t("backup.salvar_regra")}
                }
                if gravado() && !mudou { span { class: "legenda", id: "regra-gravada", role: "status", {t("backup.regra_gravada")} } }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::backup::CopiaFeita;
    use std::collections::BTreeMap;

    #[test]
    fn tamanho_para_ler() {
        assert_eq!(tamanho(0), "0 bytes");
        assert_eq!(tamanho(1023), "1023 bytes");
        assert_eq!(tamanho(1024), "1 KB");
        assert_eq!(tamanho(1025), "2 KB");
        assert_eq!(tamanho(1024 * 1024), "1,0 MB");
        assert_eq!(tamanho(1024 * 1024 * 3 / 2), "1,5 MB");
    }

    #[test]
    fn numero_da_regra() {
        assert_eq!(numero(" 7 "), Some(7));
        assert_eq!(numero(""), None);
        assert_eq!(numero("-1"), None);
        assert_eq!(numero("sete"), None);
    }

    fn cat() -> Catalogo {
        Catalogo(BTreeMap::from([
            (
                "backup.invalido".to_string(),
                "A copia nao passou.".to_string(),
            ),
            (
                "backup.espelho_falhou".to_string(),
                "Espelho falhou.".to_string(),
            ),
        ]))
    }

    fn rodada() -> RodadaBackup {
        RodadaBackup {
            em: "2026-11-27T15:00:00Z".into(),
            copia: Some(CopiaFeita {
                nome: "gaiacrm360_20261127-150000Z.db".into(),
                bytes: 2048,
                tabelas: 19,
                linhas: 120,
            }),
            erro: None,
            aviso: None,
            removidos: 0,
        }
    }

    #[test]
    fn resumo_da_rodada_certa_com_tamanho_e_conferencia() {
        let (ok, s) = resumo(&rodada(), &cat());
        assert!(ok);
        assert!(
            s.contains("19") && s.contains("120") && s.contains("2 KB"),
            "{s}"
        );
        assert!(!s.contains("apagad"), "{s}");
    }

    #[test]
    fn resumo_conta_os_apagados_e_mostra_o_aviso() {
        let mut r = rodada();
        r.removidos = 3;
        r.aviso = Some("backup.espelho_falhou".into());
        let (ok, s) = resumo(&r, &cat());
        assert!(!ok);
        assert!(s.contains('3') && s.contains("Espelho falhou."), "{s}");
    }

    #[test]
    fn resumo_da_rodada_que_falhou_e_o_texto_do_erro() {
        let mut r = rodada();
        r.copia = None;
        r.erro = Some("backup.invalido".into());
        assert_eq!(
            resumo(&r, &cat()),
            (false, "A copia nao passou.".to_string())
        );
    }
}
