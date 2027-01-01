// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O fuso horario da organizacao, parametro do administrador. Define "hoje" em todo o sistema: a tarefa atrasada, o negocio
//! parado, os dias sem contato, a hora do resumo por e-mail, o rodizio dos backups e a hora que a tela mostra.
//!
//! O que se grava continua em UTC: trocar o fuso muda como se le, nao o que esta' gravado. Vale na hora, sem reiniciar.

use crm360_tipos::fuso::{FusoDaOrganizacao, FUSOS, FUSO_PADRAO_MINUTOS};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqlitePool;
use time::UtcOffset;

use crate::banco::Banco;
use crate::configuracao;
use crate::erro::{Erro, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::tempo;

/// Tipos de evento.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// O fuso da organizacao mudou (trilha); `dados`: `minutos`.
    pub const MUDOU: Codigo = "fuso.mudou";
}

const CHAVE: &str = "fuso";

#[derive(Serialize, Deserialize)]
struct Gravado {
    minutos: i32,
}

fn valido(g: &Gravado) -> bool {
    FUSOS.contains(&g.minutos)
}

fn de_minutos(minutos: i32) -> Option<UtcOffset> {
    UtcOffset::from_whole_seconds(minutos.checked_mul(60)?).ok()
}

/// O fuso gravado, ao abrir o banco. O que nao se le nao impede de abrir (e' pela tela que se conserta): vale o de Brasilia,
/// com o registro do servidor, e a tela do fuso diz que o gravado nao se le.
pub(crate) async fn ao_abrir(pool: &SqlitePool) -> Resultado<UtcOffset> {
    let mut c = pool.acquire().await?;
    let gravado = match configuracao::ler::<Gravado>(&mut c, CHAVE).await {
        Ok(None) => None,
        Ok(Some(g)) if valido(&g) => de_minutos(g.minutos),
        Ok(Some(_)) => {
            configuracao::ilegivel(CHAVE, "fora da lista");
            None
        }
        Err(Erro::Conflito(configuracao::ILEGIVEL)) => None,
        Err(e) => return Err(e),
    };
    // CALADO-OK: nunca gravado, ou ilegivel ja' registrado acima
    Ok(gravado.unwrap_or(crate::banco::FUSO_PADRAO))
}

/// O fuso gravado (o de Brasilia, se ninguem mudou). O que nao se le e' erro.
pub async fn ler(b: &Banco) -> Resultado<FusoDaOrganizacao> {
    let mut c = b.pool().acquire().await?;
    let (gravado, rev) = configuracao::ler_com_rev::<Gravado>(b, &mut c, CHAVE).await?;
    let minutos = match gravado {
        None => FUSO_PADRAO_MINUTOS,
        Some(g) if valido(&g) => g.minutos,
        Some(_) => return Err(configuracao::ilegivel(CHAVE, "fora da lista")),
    };
    Ok(FusoDaOrganizacao { minutos, rev })
}

/// Muda o fuso, com o registro na trilha. Vale na hora para todos. `rev` velha = conflito. Devolve o gravado, com a revisao
/// nova.
pub async fn salvar(
    b: &Banco,
    f: FusoDaOrganizacao,
    autor: &Autor,
) -> Resultado<FusoDaOrganizacao> {
    let novo = Gravado { minutos: f.minutos };
    let Some(fuso) = de_minutos(f.minutos).filter(|_| valido(&novo)) else {
        return Err(Erro::campo("minutos", "fuso.invalido"));
    };
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    configuracao::conferir_rev::<Gravado>(b, &mut tx, CHAVE, f.rev, valido).await?;
    let rev = configuracao::gravar(b, &mut tx, CHAVE, &novo, &em, autor.usuario_id).await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::MUDOU,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({ "minutos": f.minutos }),
        },
    )
    .await?;
    // ainda com a trava da gravacao: dois ao mesmo tempo trocam na ordem em que gravam
    let antes = b.trocar_fuso(fuso);
    if let Err(e) = tx.commit().await {
        b.trocar_fuso(antes);
        return Err(e.into());
    }
    Ok(FusoDaOrganizacao {
        minutos: f.minutos,
        rev,
    })
}
