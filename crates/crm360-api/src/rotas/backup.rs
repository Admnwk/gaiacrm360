// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Backup: a lista das copias, fazer um agora e a regra de quantas guardar. So' o administrador. Restaurar nao
//! existe aqui: e' pela console, com o servidor parado.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::backup::{self, Copia, ErroBackup, Item, Politica, Rodada};
use crm360_core::cofre::ErroCofre;
use crm360_core::configuracao;
use crm360_core::erro::Erro;
use crm360_core::mensagens::{texto, Idioma};
use crm360_core::tempo;
use crm360_tipos::acesso::Permissao;
use crm360_tipos::backup::{CopiaFeita, ItemBackup, PoliticaBackup, RodadaBackup, SituacaoBackup};
use crm360_tipos::erro::Envelope;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::erro::{CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(situacao_do_backup, fazer_backup))
        .routes(routes!(mudar_politica_do_backup))
}

fn erro(e: ErroBackup) -> Erro {
    match e {
        ErroBackup::EmAndamento => Erro::Conflito("backup.em_andamento"),
        // o que a pessoa conserta (o disco, a pasta) aparece com o conserto; o resto e' erro nosso
        ErroBackup::DiscoCheio => Erro::Conflito("backup.disco_cheio"),
        ErroBackup::SemResposta => Erro::Conflito("backup.sem_resposta"),
        ErroBackup::Cofre(ErroCofre::Danificado(d)) => Erro::Danificado(d),
        outro => Erro::Interno(outro.to_string()),
    }
}

fn copia(c: &Copia) -> CopiaFeita {
    CopiaFeita {
        nome: c.nome.clone(),
        bytes: c.bytes,
        tabelas: c.tabelas,
        linhas: c.linhas,
    }
}

fn rodada(r: &Rodada) -> RodadaBackup {
    RodadaBackup {
        em: tempo::texto(r.em),
        copia: r.copia.as_ref().map(copia),
        erro: r.erro.map(str::to_string),
        aviso: r.aviso.map(str::to_string),
        removidos: r.removidos,
    }
}

fn item(i: &Item) -> ItemBackup {
    ItemBackup {
        nome: i.nome.clone(),
        em: tempo::texto(i.em),
        bytes: i.bytes,
        com_cofre: i.com_cofre,
    }
}

/// As copias da pasta do servidor (so' o nome do arquivo), a ultima rodada e a regra de rotacao.
#[utoipa::path(get, path = "/backups", tag = "backup",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = SituacaoBackup), (status = 409, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn situacao_do_backup(
    State(e): State<Estado>,
    Logado(s): Logado,
) -> Res<Json<SituacaoBackup>> {
    s.exigir(Permissao::BackupGerir)?;
    let agenda = e
        .backup
        .as_ref()
        .ok_or(Erro::Conflito("backup.sem_pasta"))?;
    let (p, rev, politica_ilegivel) = match backup::politica_com_rev(&e.banco).await {
        Ok((p, rev)) => (p, rev, false),
        Err(Erro::Conflito(configuracao::ILEGIVEL)) => (Politica::default(), 0, true),
        Err(outro) => return Err(outro.into()),
    };
    let ultima = agenda.ultima();
    let intervalo = time::Duration::hours(i64::from(e.intervalo_backup_horas));
    let em_falta = if e.intervalo_backup_horas == 0 {
        None
    } else {
        agenda.em_falta(&e.banco, tempo::agora(), intervalo).await
    };
    Ok(Json(SituacaoBackup {
        itens: agenda
            .listar()
            .await
            .map_err(erro)?
            .iter()
            .map(item)
            .collect(),
        ultima: ultima.as_ref().map(rodada),
        espelho: agenda.tem_espelho(),
        intervalo_horas: e.intervalo_backup_horas,
        politica: PoliticaBackup {
            diarios: p.diarios,
            semanais: p.semanais,
            mensais: p.mensais,
            rev,
        },
        politica_ilegivel,
        em_falta: em_falta.map_or_else(String::new, |c| texto(c, Idioma::PtBr).to_string()),
    }))
}

/// Faz um backup agora: copia conferida, espelho e rotacao. Outro backup em andamento = 409. O backup vai ate' o fim
/// mesmo que quem pediu feche a tela.
#[utoipa::path(post, path = "/backups", tag = "backup",
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = RodadaBackup), (status = 409, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn fazer_backup(
    State(e): State<Estado>,
    Logado(s): Logado,
) -> Res<(StatusCode, Json<RodadaBackup>)> {
    s.exigir(Permissao::BackupGerir)?;
    let agenda = e.backup.clone().ok_or(Erro::Conflito("backup.sem_pasta"))?;
    // numa tarefa propria: o servidor larga o pedido quando a conexao fecha, e o backup pararia no meio
    let (banco, autor) = (e.banco.clone(), s.autor());
    let r = tokio::spawn(async move { agenda.rodar(&banco, tempo::agora(), &autor).await })
        .await
        .map_err(|e| Erro::Interno(format!("backup: {e}")))?
        .map_err(erro)?;
    Ok((StatusCode::CREATED, Json(rodada(&r))))
}

/// Muda quantos backups guardar (dias 0-90, semanas 0-52, meses 0-120, pelo menos um). `rev` velha = 409.
#[utoipa::path(put, path = "/backups/politica", tag = "backup", request_body = PoliticaBackup,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = PoliticaBackup), (status = 409, body = Envelope), (status = 422, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn mudar_politica_do_backup(
    State(e): State<Estado>,
    Logado(s): Logado,
    CorpoInteiro(mut nova): CorpoInteiro<PoliticaBackup>,
) -> Res<Json<PoliticaBackup>> {
    s.exigir(Permissao::BackupGerir)?;
    let p = Politica {
        diarios: nova.diarios,
        semanais: nova.semanais,
        mensais: nova.mensais,
    };
    nova.rev = backup::salvar_politica(&e.banco, &p, nova.rev, s.eu.id).await?;
    Ok(Json(nova))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_que_a_pessoa_conserta_aparece_com_o_conserto() {
        for (e, codigo) in [
            (ErroBackup::DiscoCheio, "backup.disco_cheio"),
            (ErroBackup::SemResposta, "backup.sem_resposta"),
            (
                ErroBackup::Cofre(ErroCofre::Danificado("x".into())),
                "geral.banco_danificado",
            ),
            (ErroBackup::Disco("x".into()), "geral.interno"),
        ] {
            assert_eq!(erro(e).codigo(), codigo);
        }
    }
}
