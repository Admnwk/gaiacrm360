// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A linha do tempo e a trilha de auditoria: a mesma tabela, so' de insercao.
//!
//! Todo modulo grava aqui, DENTRO da transacao da propria mudanca: se o evento falha, a mudanca nao fica, e o
//! autor vai junto na mesma linha (nada de carimbar o autor depois). O banco recusa alterar ou apagar um evento
//! (trigger `evento_nao_se_altera`); a unica alteracao aceita e' a anonimizacao, que esvazia `dados`.
//!
//! `dados` leva os valores do evento sem repetir dado pessoal que ja' esta na ficha: a alteracao registra o NOME
//! dos campos que mudaram, nao o valor antigo nem o novo.

use crm360_tipos::pessoa::Evento;
use serde_json::Value;
use sqlx::{SqliteConnection, SqlitePool};

use crate::acaso;
use crate::erro::{Erro, Resultado};
use crate::mensagens::Codigo;

/// Quem fez.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Autor {
    /// O usuario, quando foi uma pessoa logada.
    pub usuario_id: Option<i64>,
    /// Por onde veio.
    pub origem: Origem,
}

impl Autor {
    /// O proprio sistema (rotina, migracao, dados de exemplo).
    pub fn sistema() -> Self {
        Self {
            usuario_id: None,
            origem: Origem::Sistema,
        }
    }

    /// Um usuario pela interface.
    pub fn usuario(id: i64) -> Self {
        Self {
            usuario_id: Some(id),
            origem: Origem::Humano,
        }
    }
}

/// Por onde a mudanca veio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origem {
    /// Uma pessoa, pela interface.
    Humano,
    /// O proprio sistema.
    Sistema,
    /// Importacao de planilha.
    Importacao,
    /// Outro programa, pela API.
    Api,
}

impl Origem {
    /// O codigo gravado.
    pub fn codigo(self) -> &'static str {
        match self {
            Origem::Humano => "humano",
            Origem::Sistema => "sistema",
            Origem::Importacao => "importacao",
            Origem::Api => "api",
        }
    }
}

/// Tipos de evento de pessoa. O texto de cada um esta no catalogo, com o prefixo `evento.`.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Ficha criada.
    pub const PESSOA_CADASTRADA: Codigo = "pessoa.cadastrada";
    /// Ficha alterada; `dados.campos` = nomes dos campos.
    pub const PESSOA_ALTERADA: Codigo = "pessoa.alterada";
    /// Estagio mudou; `dados.de` e `dados.para`.
    pub const PESSOA_ESTAGIO: Codigo = "pessoa.estagio";
    /// Ficha excluida (exclusao logica).
    pub const PESSOA_EXCLUIDA: Codigo = "pessoa.excluida";
    /// Nota; `dados.texto`.
    pub const PESSOA_NOTA: Codigo = "pessoa.nota";

    /// Negocio aberto; `dados`: `titulo`, `valor_centavos`, `etapa_id`, `etapa`, `funil`.
    pub const NEGOCIO_ABERTO: Codigo = "negocio.aberto";
    /// Mudou de etapa; `dados`: `titulo`, `de_id`, `de`, `para_id`, `para` e, entre funis, `funil_de`/`funil_para`.
    pub const NEGOCIO_ETAPA: Codigo = "negocio.etapa";
    /// Ganho; `dados`: `titulo`, `valor_centavos`.
    pub const NEGOCIO_GANHO: Codigo = "negocio.ganho";
    /// Perdido; `dados`: `titulo`, `motivo_id`, `motivo`, `texto`.
    pub const NEGOCIO_PERDIDO: Codigo = "negocio.perdido";
    /// Reaberto; `dados`: `titulo`, `de` (ganho ou perdido), `etapa`.
    pub const NEGOCIO_REABERTO: Codigo = "negocio.reaberto";
    /// Dados alterados; `dados`: `titulo`, `campos`.
    pub const NEGOCIO_ALTERADO: Codigo = "negocio.alterado";
    /// Excluido (exclusao logica); `dados`: `titulo`.
    pub const NEGOCIO_EXCLUIDO: Codigo = "negocio.excluido";
    /// Configuracao do funil, das etapas ou dos motivos; `dados.acao` diz o que foi feito.
    pub const FUNIL_CONFIGURADO: Codigo = "funil.configurado";

    /// Tarefa agendada; `dados`: `titulo`, `tipo`, `dia`, `hora`, `responsavel_id`.
    pub const TAREFA_CRIADA: Codigo = "tarefa.criada";
    /// Tarefa alterada; `dados`: `titulo`, `campos`.
    pub const TAREFA_ALTERADA: Codigo = "tarefa.alterada";
    /// Tarefa levada para outro dia; `dados`: `titulo`, `de`, `para`.
    pub const TAREFA_REPROGRAMADA: Codigo = "tarefa.reprogramada";
    /// Tarefa de conversa (ligacao, mensagem, reuniao, visita) feita; `dados`: `titulo`, `tipo`, `resultado`.
    pub const TAREFA_FEITA: Codigo = "tarefa.feita";
    /// Tarefa interna ("outra") feita; `dados` como em [`TAREFA_FEITA`]. Nao conta como contato.
    pub const TAREFA_CONCLUIDA: Codigo = "tarefa.concluida";
    /// Conclusao desfeita; `dados`: `titulo`.
    pub const TAREFA_REABERTA: Codigo = "tarefa.reaberta";
    /// Tarefa excluida (exclusao logica); `dados`: `titulo`.
    pub const TAREFA_EXCLUIDA: Codigo = "tarefa.excluida";

    /// A ficha nasceu de uma entrada aceita; `dados`: `entrada_id`, `origem`, `mensagem`, `empresa`, campanha
    /// (`utm_*`), `pagina`, `referencia` e, se aceitou marketing, `marketing` e `versao_termo`.
    pub const ENTRADA_ACEITA: Codigo = "entrada.aceita";
    /// Uma entrada foi juntada a ficha; `dados` como em [`ENTRADA_ACEITA`].
    pub const ENTRADA_JUNTADA: Codigo = "entrada.juntada";
    /// Entrada descartada (trilha); `dados`: `origem`, `motivo`, `texto`.
    pub const ENTRADA_DESCARTADA: Codigo = "entrada.descartada";
    /// Entrada reaberta (trilha); `dados`: `origem`, `motivo` (o do descarte).
    pub const ENTRADA_REABERTA: Codigo = "entrada.reaberta";
    /// Canal de entrada criado ou alterado, ou segredo girado (trilha); `dados.acao` diz o que foi feito.
    pub const ENTRADA_CANAL: Codigo = "entrada.canal";

    /// Outra ficha foi mesclada nesta; `dados`: `saiu_id`, `saiu_nome`, `campos` (os que vieram da outra).
    pub const PESSOA_MESCLADA: Codigo = "pessoa.mesclada";
    /// Esta ficha foi mesclada noutra (e excluida); `dados`: `ficou_id`, `ficou_nome`.
    pub const PESSOA_ABSORVIDA: Codigo = "pessoa.absorvida";
    /// Mescla desfeita (nas duas fichas); `dados`: `mescla_id`, `ficou_id`, `saiu_id`.
    pub const MESCLA_DESFEITA: Codigo = "mescla.desfeita";
    /// Planilha importada (trilha); `dados`: `arquivo`, `criadas`, `duplicadas`, `erros`.
    pub const IMPORTACAO_FEITA: Codigo = "importacao.feita";
    /// Importacao desfeita (trilha); `dados`: `arquivo`, `excluidas`, `mantidas`.
    pub const IMPORTACAO_DESFEITA: Codigo = "importacao.desfeita";
    /// Pessoas exportadas em planilha (trilha); `dados.linhas`.
    pub const PESSOAS_EXPORTADAS: Codigo = "pessoas.exportadas";

    /// Os tipos que contam como contato real com a pessoa (para "dias sem contato"). Cadastro, alteracao e mudanca
    /// de estagio nao contam: nao sao conversa com ela. Mexer no negocio tambem nao: e' trabalho interno. Agendar
    /// tarefa nao e' contato; a tarefa de conversa FEITA e'.
    pub const CONTATO_REAL: &[Codigo] =
        &[PESSOA_NOTA, TAREFA_FEITA, crate::mensagem::tipo::ENVIADA];

    /// O que tira dado pessoal do sistema ou o troca inteiro (o filtro `sensivel` da trilha): exportar a planilha ou
    /// o titular, anonimizar, reaplicar a anonimizacao, apagar os envios velhos, fazer e restaurar backup.
    pub const SENSIVEIS: &[Codigo] = &[
        PESSOAS_EXPORTADAS,
        crate::titular::tipo::EXPORTADO,
        crate::titular::tipo::ANONIMIZADA,
        crate::titular::tipo::REAPLICADA,
        crate::titular::tipo::EXPURGO,
        crate::backup::tipo::FEITO,
        crate::backup::tipo::RESTAURADO,
    ];

    /// O grupo "notas" da linha do tempo: a conversa com a pessoa (as mensagens pelo WhatsApp entram aqui).
    pub const NOTAS: &[Codigo] = &[
        PESSOA_NOTA,
        crate::mensagem::tipo::ABERTA,
        crate::mensagem::tipo::ENVIADA,
    ];

    /// O grupo "mudancas" da linha do tempo: o que mudou na ficha (e de onde ela veio).
    pub const MUDANCAS: &[Codigo] = &[
        PESSOA_CADASTRADA,
        PESSOA_ALTERADA,
        PESSOA_ESTAGIO,
        PESSOA_EXCLUIDA,
        ENTRADA_ACEITA,
        ENTRADA_JUNTADA,
        PESSOA_MESCLADA,
        PESSOA_ABSORVIDA,
        MESCLA_DESFEITA,
        crate::anexo::tipo::ADICIONADO,
        crate::anexo::tipo::REMOVIDO,
        crate::consentimento::tipo::CONCEDIDO,
        crate::consentimento::tipo::REVOGADO,
        crate::titular::tipo::FICHA_DO_ENVIO,
        crate::titular::tipo::PEDIDO_ABERTO,
        crate::titular::tipo::PEDIDO_ATENDIDO,
        crate::titular::tipo::PEDIDO_RECUSADO,
        crate::titular::tipo::EXPORTADO,
        crate::titular::tipo::ANONIMIZADA,
        crate::titular::tipo::REAPLICADA,
    ];

    /// O grupo "negocios" da linha do tempo.
    pub const NEGOCIOS: &[Codigo] = &[
        NEGOCIO_ABERTO,
        NEGOCIO_ETAPA,
        NEGOCIO_GANHO,
        NEGOCIO_PERDIDO,
        NEGOCIO_REABERTO,
        NEGOCIO_ALTERADO,
        NEGOCIO_EXCLUIDO,
    ];

    /// O grupo "tarefas" da linha do tempo.
    pub const TAREFAS: &[Codigo] = &[
        TAREFA_CRIADA,
        TAREFA_ALTERADA,
        TAREFA_REPROGRAMADA,
        TAREFA_FEITA,
        TAREFA_CONCLUIDA,
        TAREFA_REABERTA,
        TAREFA_EXCLUIDA,
    ];

    /// Os tipos de um grupo da linha do tempo.
    pub fn do_grupo(g: crm360_tipos::pessoa::GrupoEvento) -> &'static [Codigo] {
        match g {
            crm360_tipos::pessoa::GrupoEvento::Notas => NOTAS,
            crm360_tipos::pessoa::GrupoEvento::Mudancas => MUDANCAS,
            crm360_tipos::pessoa::GrupoEvento::Negocios => NEGOCIOS,
            crm360_tipos::pessoa::GrupoEvento::Tarefas => TAREFAS,
        }
    }

    /// Os tipos como lista de literais SQL (`'a', 'b'`). So' para constantes do codigo, nunca texto de quem pede.
    pub(crate) fn literais(tipos: &[Codigo]) -> String {
        tipos
            .iter()
            .map(|t| format!("'{t}'"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Todos os tipos (o teste do catalogo confere o texto de cada um).
    pub const TODOS: &[Codigo] = &[
        PESSOA_CADASTRADA,
        PESSOA_ALTERADA,
        PESSOA_ESTAGIO,
        PESSOA_EXCLUIDA,
        PESSOA_NOTA,
        NEGOCIO_ABERTO,
        NEGOCIO_ETAPA,
        NEGOCIO_GANHO,
        NEGOCIO_PERDIDO,
        NEGOCIO_REABERTO,
        NEGOCIO_ALTERADO,
        NEGOCIO_EXCLUIDO,
        FUNIL_CONFIGURADO,
        TAREFA_CRIADA,
        TAREFA_ALTERADA,
        TAREFA_REPROGRAMADA,
        TAREFA_FEITA,
        TAREFA_CONCLUIDA,
        TAREFA_REABERTA,
        TAREFA_EXCLUIDA,
        ENTRADA_ACEITA,
        ENTRADA_JUNTADA,
        ENTRADA_DESCARTADA,
        ENTRADA_REABERTA,
        ENTRADA_CANAL,
        IMPORTACAO_FEITA,
        IMPORTACAO_DESFEITA,
        PESSOAS_EXPORTADAS,
        PESSOA_MESCLADA,
        PESSOA_ABSORVIDA,
        MESCLA_DESFEITA,
        crate::anexo::tipo::ADICIONADO,
        crate::anexo::tipo::REMOVIDO,
        crate::consentimento::tipo::CONCEDIDO,
        crate::consentimento::tipo::REVOGADO,
        crate::consentimento::tipo::FINALIDADE,
        crate::titular::tipo::PEDIDO_ABERTO,
        crate::titular::tipo::PEDIDO_ATENDIDO,
        crate::titular::tipo::PEDIDO_RECUSADO,
        crate::titular::tipo::EXPORTADO,
        crate::titular::tipo::ANONIMIZADA,
        crate::titular::tipo::REAPLICADA,
        crate::titular::tipo::SUPRESSAO_ILEGIVEL,
        crate::titular::tipo::PRAZO,
        crate::titular::tipo::FICHA_DO_ENVIO,
        crate::titular::tipo::GUARDA,
        crate::titular::tipo::EXPURGO,
        crate::incidente::tipo::REGISTRADO,
        crate::incidente::tipo::PASSO,
        crate::incidente::tipo::CONFIGURADO,
        crate::incidente::tipo::DEVOLVIDO,
        crate::incidente::tipo::ILEGIVEL,
        crate::saida::tipo::DESTINO,
        crate::saida::tipo::DESLIGADO,
        crate::consulta::tipo::CONFIGURADA,
        crate::email::tipo::CONFIGURADO,
        crate::rede::tipo::CONFIGURADA,
        crate::fuso::tipo::MUDOU,
        crate::campo::tipo::CONFIGURADO,
        crate::mensagem::tipo::ABERTA,
        crate::mensagem::tipo::ENVIADA,
        crate::mensagem::tipo::MODELO_CONFIGURADO,
        crate::segmento::tipo::CONFIGURADO,
        crate::lote::tipo::APLICADO,
        crate::exemplo::tipo::CARREGADOS,
        crate::exemplo::tipo::REMOVIDOS,
        crate::backup::tipo::FEITO,
        crate::backup::tipo::RESTAURADO,
        crate::backup::tipo::POLITICA,
        crate::sessao::tipo::ENTRADA,
        crate::sessao::tipo::FALHA,
        crate::sessao::tipo::SAIDA,
        crate::usuario::tipo::CRIADO,
        crate::usuario::tipo::ALTERADO,
        crate::usuario::tipo::SENHA_TROCADA,
        crate::usuario::tipo::SENHA_REDEFINIDA,
        crate::usuario::tipo::DESBLOQUEADO,
    ];
}

/// Um evento a gravar.
#[derive(Debug, Clone)]
pub struct Novo<'a> {
    /// O tipo.
    pub tipo: Codigo,
    /// A pessoa, se for de uma pessoa.
    pub pessoa_id: Option<i64>,
    /// A tabela do registro alvo, quando nao e' a propria pessoa.
    pub alvo: &'a str,
    /// O id do registro alvo.
    pub alvo_id: Option<i64>,
    /// Os valores.
    pub dados: Value,
}

impl<'a> Novo<'a> {
    /// Evento de uma pessoa.
    pub fn de_pessoa(tipo: Codigo, pessoa_id: i64, dados: Value) -> Self {
        Self {
            tipo,
            pessoa_id: Some(pessoa_id),
            alvo: "",
            alvo_id: None,
            dados,
        }
    }
}

/// Grava o evento na conexao (ou transacao) de quem chama e devolve o id.
pub async fn registrar(
    conexao: &mut SqliteConnection,
    autor: &Autor,
    em: &str,
    novo: Novo<'_>,
) -> Resultado<i64> {
    Ok(sqlx::query(
        "INSERT INTO evento (em, tipo, pessoa_id, usuario_id, alvo, alvo_id, dados, origem)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(em)
    .bind(novo.tipo)
    .bind(novo.pessoa_id)
    .bind(autor.usuario_id)
    .bind(novo.alvo)
    .bind(novo.alvo_id)
    .bind(novo.dados.to_string())
    .bind(autor.origem.codigo())
    .execute(conexao)
    .await?
    .last_insert_rowid())
}

#[derive(sqlx::FromRow)]
pub(crate) struct Linha {
    id: i64,
    em: String,
    tipo: String,
    pessoa_id: Option<i64>,
    usuario_id: Option<i64>,
    dados: String,
    origem: String,
    anonimizado: i64,
    autor: String,
}

/// As colunas de [`Linha`], para `SELECT ... FROM evento`.
pub(crate) const COLUNAS: &str = "id, em, tipo, pessoa_id, usuario_id, dados, origem, anonimizado,
    COALESCE((SELECT u.nome FROM usuario u WHERE u.id = evento.usuario_id), '') AS autor";

impl Linha {
    pub(crate) fn evento(self) -> Evento {
        Evento {
            id: self.id,
            em: self.em,
            tipo: self.tipo,
            pessoa_id: self.pessoa_id,
            usuario_id: self.usuario_id,
            autor: self.autor,
            dados: serde_json::from_str(&self.dados).unwrap_or(Value::Null),
            origem: self.origem,
            anonimizado: self.anonimizado == 1,
            oculto: false,
        }
    }
}

/// A trilha de auditoria: todos os eventos, do mais novo para o mais antigo, com filtro e cursor.
pub async fn trilha(
    b: &crate::banco::Banco,
    busca: &crm360_tipos::acesso::BuscaTrilha,
) -> Resultado<crm360_tipos::pessoa::Pagina<Evento>> {
    let limite = if busca.limite <= 0 {
        50
    } else {
        busca.limite.min(200)
    };
    let sensiveis = format!("AND tipo IN ({})", tipo::literais(tipo::SENSIVEIS));
    let alvo = match busca.alvo.as_deref() {
        None | Some("") => "",
        Some("usuario") => "AND alvo = 'usuario'",
        Some("pessoa") => "AND pessoa_id IS NOT NULL",
        Some("sensivel") => sensiveis.as_str(),
        Some(_) => {
            return Err(crate::erro::Erro::campo(
                "alvo",
                "geral.requisicao_invalida",
            ))
        }
    };
    let sql = format!(
        "SELECT {COLUNAS} FROM evento WHERE (?1 IS NULL OR usuario_id = ?1) AND (?2 IS NULL OR id < ?2) {alvo}
         ORDER BY id DESC LIMIT ?3"
    );
    let mut linhas: Vec<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(busca.usuario_id)
        .bind(busca.antes_de)
        .bind(limite + 1)
        .fetch_all(b.pool())
        .await?;
    let mais = linhas.len() as i64 > limite;
    linhas.truncate(limite as usize);
    let itens: Vec<Evento> = linhas.into_iter().map(Linha::evento).collect();
    let proxima = if mais {
        itens.last().map(|e| e.id)
    } else {
        None
    };
    Ok(crm360_tipos::pessoa::Pagina { itens, proxima })
}

/// Os eventos de um registro (`alvo` e `alvo_id`), do mais novo para o mais antigo, com cursor.
pub async fn do_alvo(
    b: &crate::banco::Banco,
    alvo: &str,
    alvo_id: i64,
    antes_de: Option<i64>,
    limite: i64,
) -> Resultado<crm360_tipos::pessoa::Pagina<Evento>> {
    let limite = limite.clamp(1, 200);
    let sql = format!(
        "SELECT {COLUNAS} FROM evento WHERE alvo = ?1 AND alvo_id = ?2 AND (?3 IS NULL OR id < ?3)
         ORDER BY id DESC LIMIT ?4"
    );
    let mut linhas: Vec<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(alvo)
        .bind(alvo_id)
        .bind(antes_de)
        .bind(limite + 1)
        .fetch_all(b.pool())
        .await?;
    let mais = linhas.len() as i64 > limite;
    linhas.truncate(limite as usize);
    let itens: Vec<Evento> = linhas.into_iter().map(Linha::evento).collect();
    let proxima = if mais {
        itens.last().map(|e| e.id)
    } else {
        None
    };
    Ok(crm360_tipos::pessoa::Pagina { itens, proxima })
}

/// O texto de catalogo de um tipo de evento.
pub fn codigo_do_texto(tipo: &str) -> String {
    format!("evento.{tipo}")
}

// ------------------------------------------------------------------ o mesmo pedido de criar, de novo

/// Tamanho maximo da chave do pedido.
const CHAVE_PEDIDO_MAX: usize = 64;

/// O indice da busca pela chave. Fora das migracoes: e' so' velocidade, e a versao anterior continua abrindo o banco.
pub(crate) async fn preparar(pool: &SqlitePool) -> Resultado<()> {
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS evento_chave_pedido ON evento (json_extract(dados, '$.chave_pedido'))
         WHERE json_extract(dados, '$.chave_pedido') IS NOT NULL",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Um pedido de criar que pode vir repetido: a chave que a tela sorteou e a marca do que ele pede.
pub(crate) struct Pedido<'a> {
    chave: &'a str,
    marca: String,
}

/// O pedido, com a chave conferida. Vazia = quem pede nao se protege da repeticao. `conteudo` = tudo o que ele pede.
pub(crate) fn pedido<'a>(
    chave: &'a str,
    conteudo: &impl serde::Serialize,
) -> Resultado<Pedido<'a>> {
    let chave = chave.trim();
    if chave.len() > CHAVE_PEDIDO_MAX {
        return Err(Erro::campo("chave_pedido", "geral.muito_longo"));
    }
    let mut marca = acaso::hash_do_token(&serde_json::to_string(conteudo)?);
    marca.truncate(16);
    Ok(Pedido { chave, marca })
}

/// O registro que este mesmo pedido (a mesma chave, do mesmo autor) ja' criou. A resposta que se perdeu no caminho
/// faz a pessoa tentar de novo: sem isto, o que ela pediu uma vez nasceria duas. A mesma chave pedindo outra coisa e'
/// conflito: devolver o antigo diria que o novo foi gravado. Dentro da transacao de quem cria.
pub(crate) async fn ja_criado(
    c: &mut SqliteConnection,
    tipo: Codigo,
    autor: &Autor,
    p: &Pedido<'_>,
) -> Resultado<Option<i64>> {
    if p.chave.is_empty() {
        return Ok(None);
    }
    let achado: Option<(i64, Option<String>)> = sqlx::query_as(
        "SELECT CASE WHEN alvo_id IS NULL THEN id ELSE alvo_id END, json_extract(dados, '$.pedido') FROM evento
         WHERE json_extract(dados, '$.chave_pedido') = ? AND tipo = ? AND usuario_id IS ?
         ORDER BY id DESC LIMIT 1",
    )
    .bind(p.chave)
    .bind(tipo)
    .bind(autor.usuario_id)
    .fetch_optional(c)
    .await?;
    match achado {
        Some((_, marca)) if marca.as_deref() != Some(p.marca.as_str()) => {
            Err(Erro::Conflito("geral.chave_repetida"))
        }
        Some((id, _)) => Ok(Some(id)),
        None => Ok(None),
    }
}

/// Os dados do evento de criacao, com o pedido quando ele tem chave.
pub(crate) fn com_chave(mut dados: Value, p: &Pedido<'_>) -> Value {
    if !p.chave.is_empty() {
        dados["chave_pedido"] = Value::from(p.chave);
        dados["pedido"] = Value::from(p.marca.as_str());
    }
    dados
}
