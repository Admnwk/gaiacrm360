// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Backup do banco: a lista das copias, a ultima rodada e a regra de quantas guardar. Restaurar e' pela console,
//! com o servidor parado; a tela so' faz e mostra.

use serde::{Deserialize, Serialize};

/// Quantos backups guardar: o mais novo de cada um dos ultimos N dias, N semanas e N meses em que houve backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PoliticaBackup {
    /// Dias (0 a 90).
    pub diarios: u32,
    /// Semanas (0 a 52).
    pub semanais: u32,
    /// Meses (0 a 120).
    pub mensais: u32,
    /// A revisao que a tela carregou (de `GET`). Se outra pessoa salvou no meio, a gravacao e' recusada (409).
    pub rev: i64,
}

/// Um backup na pasta do servidor. So' o nome do arquivo: a pasta nao sai do servidor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ItemBackup {
    /// O nome do arquivo.
    pub nome: String,
    /// Quando foi feito (UTC, ISO-8601).
    pub em: String,
    /// Tamanho em bytes.
    pub bytes: u64,
    /// O cofre da chave esta ao lado (sem ele a copia nao abre).
    pub com_cofre: bool,
}

/// Uma copia feita e conferida.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CopiaFeita {
    /// O nome do arquivo.
    pub nome: String,
    /// Tamanho em bytes.
    pub bytes: u64,
    /// Tabelas conferidas.
    pub tabelas: usize,
    /// Linhas conferidas, somadas.
    pub linhas: i64,
}

/// A ultima rodada de backup desde que o servidor subiu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RodadaBackup {
    /// Quando (UTC, ISO-8601).
    pub em: String,
    /// A copia; vazio = o backup falhou.
    pub copia: Option<CopiaFeita>,
    /// O codigo do erro, quando falhou.
    pub erro: Option<String>,
    /// O codigo do aviso, quando o backup saiu mas o espelho ou a rotacao falhou.
    pub aviso: Option<String>,
    /// Backups antigos apagados pela regra.
    pub removidos: usize,
}

/// A tela de backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SituacaoBackup {
    /// As copias, da mais nova a mais velha.
    pub itens: Vec<ItemBackup>,
    /// A ultima rodada (automatica ou pedida) desde que o servidor subiu.
    pub ultima: Option<RodadaBackup>,
    /// O servidor copia cada backup tambem para uma segunda pasta (outro disco, pasta de rede).
    pub espelho: bool,
    /// De quantas em quantas horas sai o backup automatico.
    pub intervalo_horas: u32,
    /// A regra de rotacao.
    pub politica: PoliticaBackup,
    /// A regra gravada nao se le: `politica` e' a padrao, so' para a tela, e nenhuma copia e' apagada ate' alguem
    /// salvar a regra de novo.
    #[serde(default)]
    pub politica_ilegivel: bool,
    /// O que esta' errado com o backup automatico, em palavras: nao ha' copia nova na pasta, ou no espelho, ha' mais de dois
    /// intervalos. Vazio = em dia (ou o automatico esta' desligado).
    #[serde(default)]
    pub em_falta: String,
}
