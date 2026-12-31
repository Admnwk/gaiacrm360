// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Os avisos por e-mail para a equipe: entradas novas na fila e o resumo da manha. O nucleo decide quem recebe, quando
//! e o que o e-mail diz; a borda (`crm360-saida`) so' envia.
//!
//! Regras:
//! * so' sai com o servidor de e-mail ligado, para usuario ativo, com e-mail no cadastro e com o aviso ligado na
//!   preferencia dele (padrao: ligado para quem pode triar a fila; o de entradas so' existe para quem tria);
//! * o texto NUNCA e' guardado: e' montado no envio, com os numeros de agora, e nunca leva dado de cliente (nome,
//!   contato, mensagem): so' contagens e o link para o sistema;
//! * entradas novas: no maximo um e-mail a cada [`RAJADA`] por usuario; o aviso pendente absorve as que chegam ate' o
//!   envio; se no envio nao ha' mais nenhuma nova (alguem triou), ele e' cancelado;
//! * resumo da manha: um por dia por usuario (chave = o dia local), so' dentro de `[hora, hora + 4 h)` no fuso da
//!   instalacao; fora disso, nem nasce nem sai; sem nada a dizer, nao sai;
//! * a rodada reserva cada aviso com prazo ([`RESERVA`]) por comparacao e troca: duas rodadas nao mandam o mesmo
//!   aviso; a que morreu no meio (ou enviou e nao gravou) solta o aviso quando o prazo vence, e a volta gasta uma
//!   tentativa (o e-mail pode ter saido); so' a dona da reserva grava o resultado (o prazo da reserva e' a marca);
//! * falha espera 1, 5, 30 e 120 minutos e desiste na 5a tentativa; erro de configuracao (login, cifra, nome) nao
//!   gasta tentativa e volta em 5 minutos;
//! * o que encerrou ha' mais de [`GUARDA_DIAS`] dias e' apagado.

use crm360_tipos::acesso::{Perfil, Permissao};
use crm360_tipos::email::{
    AvisoEmail, EstadoAviso, PreferenciaAvisos, SalvaPreferenciaAvisos, TipoAviso,
};
use sqlx::SqliteConnection;
use time::{Duration, OffsetDateTime, PrimitiveDateTime, Time};

use crate::banco::Banco;
use crate::email::{self, codigo as cod_email, Destino, Mensagem};
use crate::erro::{Erro, Problema, Resultado as R};
use crate::mensagens::{self, Codigo, Idioma};
use crate::{entrada, tarefa, tempo};

/// Os codigos dos avisos.
pub mod codigo {
    use crate::mensagens::Codigo;

    /// Nada a dizer (nenhuma entrada nova, nenhuma tarefa nem fila no resumo).
    pub const VAZIO: Codigo = "email.vazio";
    /// O resumo da manha chegou a vez depois da janela.
    pub const FORA_DA_JANELA: Codigo = "email.fora_da_janela";
    /// O usuario saiu, ficou sem e-mail ou desligou o aviso.
    pub const SEM_DESTINO: Codigo = "email.sem_destino";
    /// O servidor de e-mail foi desligado.
    pub const DESLIGADO: Codigo = "email.desligado";
    /// O aviso de entradas e' so' para quem tria a fila.
    pub const LEAD_SEM_TRIAGEM: Codigo = "email.lead_sem_triagem";
    /// A reserva venceu sem resultado gravado em todas as tentativas (a rodada caiu ou nao gravou).
    pub const SEM_RESULTADO: Codigo = "email.sem_resultado";
}

/// No maximo um aviso de entradas por usuario a cada tanto.
pub const RAJADA: Duration = Duration::minutes(10);
/// Quanto dura a janela do resumo da manha.
pub const JANELA_RESUMO: Duration = Duration::hours(4);
/// O prazo da reserva de uma rodada. Cobre a rodada inteira (cada envio com o tempo maximo da borda, um depois do
/// outro): reserva que vence no meio da rodada deixa outra rodada mandar o mesmo aviso.
pub const RESERVA: Duration = Duration::minutes(5);
/// As esperas depois de cada falha (a quinta falha encerra).
pub const ESPERAS: [Duration; 4] = [
    Duration::minutes(1),
    Duration::minutes(5),
    Duration::minutes(30),
    Duration::minutes(120),
];
/// A maior das esperas.
const ESPERA_MAXIMA: Duration = Duration::minutes(120);
/// Tentativas ate' desistir.
pub const TENTATIVAS: i64 = 5;
/// A espera depois de erro de configuracao (sem gastar tentativa).
pub const ESPERA_DE_CONFIGURACAO: Duration = Duration::minutes(5);
/// Dias que o aviso encerrado fica na lista.
pub const GUARDA_DIAS: i64 = 90;

/// O erro e' da configuracao do servidor (nao adianta tentar de novo logo, e nao e' culpa do aviso).
pub fn de_configuracao(c: &str) -> bool {
    [
        cod_email::AUTH,
        cod_email::AUTH_SEM_METODO,
        cod_email::TLS,
        cod_email::SEM_STARTTLS,
        cod_email::NOME_NAO_RESOLVE,
        cod_email::REDE_PROIBIDA,
        cod_email::SEM_SERVIDOR,
    ]
    .contains(&c)
}

/// O servidor recusou de vez (resposta 5xx): tentar de novo da' a mesma resposta, entao o aviso desiste na hora.
pub fn definitivo(c: &str) -> bool {
    c == cod_email::RECUSADO
}

// ------------------------------------------------------------------ quem recebe

/// Um usuario como os avisos olham.
#[derive(sqlx::FromRow)]
struct Membro {
    id: i64,
    nome: String,
    perfil: String,
    ativo: i64,
    email: Option<String>,
    aviso_lead: Option<i64>,
    aviso_resumo: Option<i64>,
}

impl Membro {
    fn pode_lead(&self) -> bool {
        Perfil::do_codigo(&self.perfil).is_some_and(|p| p.pode(Permissao::EntradaTriar))
    }

    fn lead(&self) -> bool {
        self.pode_lead() && self.aviso_lead.is_none_or(|v| v == 1)
    }

    fn resumo(&self) -> bool {
        self.aviso_resumo.map_or(self.pode_lead(), |v| v == 1)
    }

    fn com_destino(&self) -> bool {
        self.ativo == 1 && self.email.as_deref().is_some_and(|e| !e.is_empty())
    }

    fn quer(&self, tipo: TipoAviso) -> bool {
        self.com_destino()
            && match tipo {
                TipoAviso::Lead => self.lead(),
                TipoAviso::Resumo => self.resumo(),
            }
    }
}

const COLUNAS: &str = "id, nome, perfil, ativo, email, aviso_lead, aviso_resumo";

async fn membro(b: &Banco, id: i64) -> R<Membro> {
    let sql = format!("SELECT {COLUNAS} FROM usuario WHERE id = ?");
    sqlx::query_as::<_, Membro>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(b.pool())
        .await?
        .ok_or(Erro::NaoEncontrado)
}

/// O servidor esta ligado e preenchido.
async fn servidor_ligado(b: &Banco) -> R<bool> {
    let s = email::servidor(b).await?;
    Ok(s.ligado && !s.servidor.is_empty() && !s.remetente.is_empty())
}

/// Os avisos de quem esta logado.
pub async fn preferencia(b: &Banco, usuario_id: i64) -> R<PreferenciaAvisos> {
    let m = membro(b, usuario_id).await?;
    let cfg = email::config(b).await?;
    Ok(PreferenciaAvisos {
        lead: m.lead(),
        resumo: m.resumo(),
        pode_lead: m.pode_lead(),
        email: m.email.clone().filter(|e| !e.is_empty()),
        servidor_ligado: servidor_ligado(b).await?,
        hora_resumo: cfg.hora_resumo,
    })
}

/// Grava os avisos de quem esta logado. O de entradas so' liga para quem tria.
pub async fn salvar_preferencia(
    b: &Banco,
    usuario_id: i64,
    p: &SalvaPreferenciaAvisos,
) -> R<PreferenciaAvisos> {
    let m = membro(b, usuario_id).await?;
    if p.lead && !m.pode_lead() {
        return Err(Erro::Campos(vec![Problema::novo(
            "lead",
            codigo::LEAD_SEM_TRIAGEM,
        )]));
    }
    sqlx::query("UPDATE usuario SET aviso_lead = ?, aviso_resumo = ? WHERE id = ?")
        .bind(i64::from(p.lead))
        .bind(i64::from(p.resumo))
        .bind(usuario_id)
        .execute(b.pool())
        .await?;
    preferencia(b, usuario_id).await
}

// ------------------------------------------------------------------ enfileirar

/// O inicio da janela do resumo do dia local `dia`.
fn inicio_da_janela(dia: time::Date, hora: u8, b: &Banco) -> OffsetDateTime {
    let h = Time::from_hms(hora.min(23), 0, 0).unwrap_or(Time::MIDNIGHT);
    PrimitiveDateTime::new(dia, h).assume_offset(b.fuso())
}

/// O dia cuja janela do resumo contem `agora` (a de hoje ou, perto da meia-noite, a de ontem).
fn dia_da_janela(agora: OffsetDateTime, hora: u8, b: &Banco) -> Option<time::Date> {
    let hoje = tempo::data_local(agora, b.fuso());
    [hoje, hoje - Duration::days(1)].into_iter().find(|d| {
        let i = inicio_da_janela(*d, hora, b);
        i <= agora && agora < i + JANELA_RESUMO
    })
}

/// Onde comeca a contagem de um aviso de entradas.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Janela {
    /// O horario (o primeiro aviso, e os de antes do numero): conta as recebidas a partir dele.
    desde: Option<String>,
    /// O numero da ultima entrada que o aviso anterior viu: conta as que vieram depois dela. Tem a vez sobre o horario.
    desde_id: Option<i64>,
}

/// Quantas entradas novas a janela tem e o numero da ultima entrada agora, na mesma leitura (a que chegar depois
/// tem numero maior e cai no aviso seguinte). Pelo numero, a entrada do mesmo segundo do envio anterior nem some
/// nem conta duas vezes; pelo horario (janela sem numero), o segundo de `desde` entra.
async fn contar(c: &mut SqliteConnection, j: &Janela) -> R<(i64, i64)> {
    if j.desde.is_none() && j.desde_id.is_none() {
        // sem comeco nao ha' o que contar: contar tudo mandaria "N novas" com o total da fila
        return Err(Erro::NaoEncontrado);
    }
    Ok(sqlx::query_as(
        "SELECT (SELECT count(*) FROM entrada
                 WHERE estado = 'nova' AND (CASE WHEN ?2 IS NULL THEN recebida_em >= ?1 ELSE id > ?2 END)),
                (SELECT coalesce(max(id), 0) FROM entrada)",
    )
    .bind(&j.desde)
    .bind(j.desde_id)
    .fetch_one(&mut *c)
    .await?)
}

async fn inserir(
    c: &mut SqliteConnection,
    tipo: TipoAviso,
    usuario_id: i64,
    chave: &str,
    janela: Option<&Janela>,
    em: &str,
) -> R<bool> {
    let r = sqlx::query(
        "INSERT OR IGNORE INTO aviso_email (tipo, usuario_id, chave, desde, desde_id, proxima_em, criado_em,
                                            atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?6)",
    )
    .bind(tipo.codigo())
    .bind(usuario_id)
    .bind(chave)
    .bind(janela.and_then(|j| j.desde.as_deref()))
    .bind(janela.and_then(|j| j.desde_id))
    .bind(em)
    .execute(&mut *c)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// A janela do proximo aviso de entradas do usuario, a partir do ultimo; `None` = ainda nao (ha' um pendente, ou a
/// rajada nao passou).
async fn lead_de(
    c: &mut SqliteConnection,
    usuario_id: i64,
    agora: OffsetDateTime,
) -> R<Option<Janela>> {
    type Ultimo = (
        String,
        Option<String>,
        Option<i64>,
        Option<i64>,
        String,
        String,
    );
    let ultimo: Option<Ultimo> = sqlx::query_as(
        "SELECT estado, desde, desde_id, ate_entrada, criado_em, atualizado_em FROM aviso_email
         WHERE tipo = 'lead' AND usuario_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(usuario_id)
    .fetch_optional(&mut *c)
    .await?;
    let Some((estado, desde, desde_id, ate_entrada, criado_em, atualizado_em)) = ultimo else {
        return Ok(Some(Janela {
            desde: Some(tempo::texto(agora - RAJADA)),
            desde_id: None,
        }));
    };
    // um pendente absorve as que chegarem ate' o envio
    if estado == "pendente" || estado == "enviando" {
        return Ok(None);
    }
    // a distancia para os dois lados: o aviso com data la' na frente (relogio que esteve adiantado) nao segura os novos
    if tempo::ler(&criado_em).is_some_and(|c| (agora - c).abs() < RAJADA) {
        return Ok(None);
    }
    // a data la' na frente nao serve de comeco: a contagem daria zero ate' aquele dia
    let comeco = |t: String| {
        if t > tempo::texto(agora) {
            tempo::texto(agora - RAJADA)
        } else {
            t
        }
    };
    // o que saiu (ou foi cancelado vazio) cobriu ate' a ultima entrada que contou (o de antes do numero: ate' o
    // envio); o que falhou cobre de novo a mesma janela
    Ok(Some(if estado == "falhou" {
        Janela {
            desde: Some(comeco(desde.unwrap_or(criado_em))),
            desde_id,
        }
    } else {
        Janela {
            desde: Some(comeco(atualizado_em)),
            desde_id: ate_entrada,
        }
    }))
}

/// Cria os avisos que chegaram a vez. Devolve quantos criou.
pub async fn enfileirar(b: &Banco, agora: OffsetDateTime) -> R<u64> {
    if !servidor_ligado(b).await? {
        return Ok(0);
    }
    let cfg = email::config(b).await?;
    let em = tempo::texto(agora);
    let sql =
        format!("SELECT {COLUNAS} FROM usuario WHERE ativo = 1 AND email IS NOT NULL ORDER BY id");
    let equipe: Vec<Membro> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(b.pool())
        .await?;
    let janela = dia_da_janela(agora, cfg.hora_resumo, b);
    let mut n = 0;
    for m in &equipe {
        if m.quer(TipoAviso::Lead) {
            // olhar o ultimo e criar o novo na mesma transacao: duas rodadas juntas (dois processos no mesmo banco)
            // nao criam dois avisos com chaves (instantes) diferentes
            let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
            if let Some(janela) = lead_de(&mut tx, m.id, agora).await? {
                if contar(&mut tx, &janela).await?.0 > 0
                    && inserir(&mut tx, TipoAviso::Lead, m.id, &em, Some(&janela), &em).await?
                {
                    n += 1;
                }
            }
            tx.commit().await?;
        }
        if let Some(dia) = janela.filter(|_| m.quer(TipoAviso::Resumo)) {
            if inserir(
                &mut *b.pool().acquire().await?,
                TipoAviso::Resumo,
                m.id,
                &tempo::data_texto(dia),
                None,
                &em,
            )
            .await?
            {
                n += 1;
            }
        }
    }
    Ok(n)
}

// ------------------------------------------------------------------ reservar e montar

/// Um aviso reservado por uma rodada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reserva {
    /// Id.
    pub id: i64,
    /// O tipo.
    pub tipo: TipoAviso,
    /// Para quem.
    pub usuario_id: i64,
    /// O dia (resumo) ou o instante de criacao (entradas).
    pub chave: String,
    /// Entradas: conta as recebidas a partir disto (quando nao ha' [`Reserva::desde_id`]).
    pub desde: Option<String>,
    /// Entradas: conta as que vieram depois desta entrada (o numero; tem a vez sobre o horario).
    pub desde_id: Option<i64>,
    /// O prazo desta reserva: a marca de quem reservou. So' quem tem a marca grava o resultado ou cancela (a rodada
    /// que demorou alem do prazo perdeu o aviso para a seguinte).
    pub reservado_ate: String,
}

/// Reserva ate' `limite` avisos que chegaram a vez (ou cuja reserva venceu). Cada um so' por comparacao e troca: a
/// rodada que perdeu a corrida nao leva o aviso. A reserva vencida volta gastando uma tentativa (a rodada caiu ou
/// enviou e nao gravou); na ultima, o aviso desiste com [`codigo::SEM_RESULTADO`] em vez de reenviar sem fim.
pub async fn reservar(b: &Banco, agora: OffsetDateTime, limite: i64) -> R<Vec<Reserva>> {
    let em = tempo::texto(agora);
    let teto = tempo::teto_da_espera(agora, ESPERA_MAXIMA);
    let teto_da_reserva = tempo::teto_da_espera(agora, RESERVA);
    sqlx::query(
        "UPDATE aviso_email SET estado = 'falhou', tentativas = tentativas + 1, reservado_ate = NULL, codigo = ?1,
             atualizado_em = ?2
         WHERE estado = 'enviando' AND (reservado_ate <= ?2 OR reservado_ate > ?4) AND tentativas + 1 >= ?3",
    )
    .bind(codigo::SEM_RESULTADO)
    .bind(&em)
    .bind(TENTATIVAS)
    .bind(&teto_da_reserva)
    .execute(b.pool())
    .await?;
    let candidatos: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM aviso_email
         WHERE (estado = 'pendente' AND (proxima_em <= ?1 OR proxima_em > ?3))
            OR (estado = 'enviando' AND (reservado_ate <= ?1 OR reservado_ate > ?4))
         ORDER BY proxima_em, id LIMIT ?2",
    )
    .bind(&em)
    .bind(limite)
    .bind(&teto)
    .bind(&teto_da_reserva)
    .fetch_all(b.pool())
    .await?;
    let ate = tempo::texto(agora + RESERVA);
    // tipo, usuario, chave, desde, desde_id
    type Reservado = (String, i64, String, Option<String>, Option<i64>);
    let mut v = Vec::new();
    for id in candidatos {
        let r: Option<Reservado> = sqlx::query_as(
            "UPDATE aviso_email SET tentativas = tentativas + (estado = 'enviando'), estado = 'enviando',
                 reservado_ate = ?1, atualizado_em = ?2
             WHERE id = ?3
               AND ((estado = 'pendente' AND (proxima_em <= ?2 OR proxima_em > ?4))
                 OR (estado = 'enviando' AND (reservado_ate <= ?2 OR reservado_ate > ?5)))
             RETURNING tipo, usuario_id, chave, desde, desde_id",
        )
        .bind(&ate)
        .bind(&em)
        .bind(id)
        .bind(&teto)
        .bind(&teto_da_reserva)
        .fetch_optional(b.pool())
        .await?;
        if let Some((tipo, usuario_id, chave, desde, desde_id)) = r {
            v.push(Reserva {
                id,
                tipo: TipoAviso::do_codigo(&tipo).unwrap_or(TipoAviso::Lead),
                usuario_id,
                chave,
                desde,
                desde_id,
                reservado_ate: ate.clone(),
            });
        }
    }
    Ok(v)
}

/// O que fazer com um aviso reservado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Montagem {
    /// Mandar este e-mail.
    Enviar {
        /// Para quem.
        para: Destino,
        /// O texto.
        mensagem: Mensagem,
        /// O Message-ID (guardado quando o servidor aceita).
        message_id: String,
    },
    /// Nao sai, por este motivo.
    Cancelar(Codigo),
}

fn texto(c: Codigo) -> &'static str {
    mensagens::texto(c, Idioma::PtBr)
}

/// O link do sistema (`<endereco><caminho>`), ou o texto de quando nao ha' endereco.
fn link(endereco: &str, caminho: &str) -> String {
    if endereco.is_empty() {
        texto("email.sem_link").to_string()
    } else {
        texto("email.link").replace("{link}", &format!("{endereco}{caminho}"))
    }
}

/// Monta o e-mail com os numeros de agora (ou diz por que nao sai).
pub async fn montar(b: &Banco, r: &Reserva, agora: OffsetDateTime) -> R<Montagem> {
    let cfg = email::config(b).await?;
    if !servidor_ligado(b).await? {
        return Ok(Montagem::Cancelar(codigo::DESLIGADO));
    }
    let m = membro(b, r.usuario_id).await?;
    if !m.quer(r.tipo) {
        return Ok(Montagem::Cancelar(codigo::SEM_DESTINO));
    }
    let primeiro_nome = m.nome.split_whitespace().next().unwrap_or("").to_string();
    let mensagem = match r.tipo {
        TipoAviso::Lead => {
            let janela = Janela {
                desde: r.desde.clone(),
                desde_id: r.desde_id,
            };
            let mut c = b.pool().acquire().await?;
            let (n, ultima) = contar(&mut c, &janela).await?;
            // a ultima entrada que esta contagem viu: o aviso seguinte comeca depois dela (so' na reserva de quem monta)
            sqlx::query(
                "UPDATE aviso_email SET ate_entrada = ? WHERE id = ? AND estado = 'enviando' AND reservado_ate = ?",
            )
            .bind(ultima)
            .bind(r.id)
            .bind(&r.reservado_ate)
            .execute(&mut *c)
            .await?;
            drop(c);
            if n == 0 {
                return Ok(Montagem::Cancelar(codigo::VAZIO));
            }
            let total = entrada::contagem(b).await?.novas;
            Mensagem {
                assunto: email::linha(
                    &texto("email.lead_assunto").replace("{n}", &n.to_string()),
                    email::ASSUNTO_MAX,
                ),
                texto: texto("email.lead_texto")
                    .replace("{nome}", &primeiro_nome)
                    .replace("{n}", &n.to_string())
                    .replace("{total}", &total.to_string())
                    .replace("{link}", &link(&cfg.endereco, "/entradas")),
            }
        }
        TipoAviso::Resumo => {
            let dia = tempo::ler_data(&r.chave).ok_or(Erro::NaoEncontrado)?;
            if agora >= inicio_da_janela(dia, cfg.hora_resumo, b) + JANELA_RESUMO {
                return Ok(Montagem::Cancelar(codigo::FORA_DA_JANELA));
            }
            let t = tarefa::contagem(b, r.usuario_id, agora).await?;
            let fila = if m.pode_lead() {
                entrada::contagem(b).await?.novas
            } else {
                0
            };
            if t.atrasadas == 0 && t.hoje == 0 && fila == 0 {
                return Ok(Montagem::Cancelar(codigo::VAZIO));
            }
            let linha_da_fila = if m.pode_lead() {
                texto("email.resumo_fila").replace("{n}", &fila.to_string())
            } else {
                String::new()
            };
            Mensagem {
                assunto: email::linha(texto("email.resumo_assunto"), email::ASSUNTO_MAX),
                texto: texto("email.resumo_texto")
                    .replace("{nome}", &primeiro_nome)
                    .replace("{atrasadas}", &t.atrasadas.to_string())
                    .replace("{hoje}", &t.hoje.to_string())
                    .replace("{fila}", &linha_da_fila)
                    .replace("{link}", &link(&cfg.endereco, "/hoje")),
            }
        }
    };
    Ok(Montagem::Enviar {
        para: Destino {
            email: m.email.unwrap_or_default(),
            nome: m.nome,
        },
        mensagem,
        message_id: email::message_id(&cfg.remetente)?,
    })
}

// ------------------------------------------------------------------ resultado

/// O que a borda devolve de um envio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resultado {
    /// O servidor aceitou.
    pub ok: bool,
    /// O codigo do resultado (`email.enviado`, `email.auth`...).
    pub codigo: Codigo,
    /// O numero da resposta de recusa.
    pub resposta: Option<u16>,
    /// O Message-ID que saiu.
    pub message_id: String,
}

/// Registra o resultado do envio de um aviso reservado e diz onde ele ficou. Aviso que nao esta mais nesta reserva
/// (outra rodada ja' registrou, ou a reserva venceu e outra rodada o pegou) e' conflito e nada muda.
pub async fn registrar(
    b: &Banco,
    reserva: &Reserva,
    r: &Resultado,
    agora: OffsetDateTime,
) -> R<EstadoAviso> {
    let em = tempo::texto(agora);
    let id = reserva.id;
    let tentativas: Option<i64> = sqlx::query_scalar(
        "SELECT tentativas FROM aviso_email WHERE id = ? AND estado = 'enviando' AND reservado_ate = ?",
    )
    .bind(id)
    .bind(&reserva.reservado_ate)
    .fetch_optional(b.pool())
    .await?;
    let tentativas = tentativas.ok_or(Erro::Conflito("geral.conflito"))?;
    let (estado, tentativas, proxima) = if r.ok {
        (EstadoAviso::Enviado, tentativas + 1, em.clone())
    } else if de_configuracao(r.codigo) {
        (
            EstadoAviso::Pendente,
            tentativas,
            tempo::texto(agora + ESPERA_DE_CONFIGURACAO),
        )
    } else if definitivo(r.codigo) {
        (EstadoAviso::Falhou, tentativas + 1, em.clone())
    } else {
        let t = tentativas + 1;
        match usize::try_from(t - 1).ok().and_then(|i| ESPERAS.get(i)) {
            Some(espera) if t < TENTATIVAS => {
                (EstadoAviso::Pendente, t, tempo::texto(agora + *espera))
            }
            _ => (EstadoAviso::Falhou, t, em.clone()),
        }
    };
    let n = sqlx::query(
        "UPDATE aviso_email SET estado = ?1, tentativas = ?2, proxima_em = ?3, reservado_ate = NULL,
             codigo = ?4, resposta = ?5, message_id = COALESCE(?6, message_id), atualizado_em = ?7
         WHERE id = ?8 AND estado = 'enviando' AND reservado_ate = ?9",
    )
    .bind(estado.codigo())
    .bind(tentativas)
    .bind(&proxima)
    .bind(r.codigo)
    .bind(r.resposta.map(i64::from))
    .bind(r.ok.then_some(r.message_id.as_str()))
    .bind(&em)
    .bind(id)
    .bind(&reserva.reservado_ate)
    .execute(b.pool())
    .await?
    .rows_affected();
    if n == 0 {
        return Err(Erro::Conflito("geral.conflito"));
    }
    Ok(estado)
}

/// O aviso reservado nao sai (com o motivo). So' na reserva de quem cancela.
pub async fn cancelar(
    b: &Banco,
    reserva: &Reserva,
    motivo: Codigo,
    agora: OffsetDateTime,
) -> R<()> {
    sqlx::query(
        "UPDATE aviso_email SET estado = 'cancelado', reservado_ate = NULL, codigo = ?, atualizado_em = ?
         WHERE id = ? AND estado = 'enviando' AND reservado_ate = ?",
    )
    .bind(motivo)
    .bind(tempo::texto(agora))
    .bind(reserva.id)
    .bind(&reserva.reservado_ate)
    .execute(b.pool())
    .await?;
    Ok(())
}

/// Apaga o que encerrou ha' mais de [`GUARDA_DIAS`] dias. Devolve quantos.
pub async fn expurgar(b: &Banco, agora: OffsetDateTime) -> R<u64> {
    let antes = tempo::texto(agora - Duration::days(GUARDA_DIAS));
    Ok(sqlx::query(
        "DELETE FROM aviso_email WHERE estado IN ('enviado', 'falhou', 'cancelado') AND atualizado_em < ?",
    )
    .bind(antes)
    .execute(b.pool())
    .await?
    .rows_affected())
}

/// Uma linha da lista do administrador.
#[derive(sqlx::FromRow)]
struct Linha {
    id: i64,
    tipo: String,
    usuario: String,
    estado: String,
    tentativas: i64,
    criado_em: String,
    proxima_em: String,
    codigo: String,
    resposta: Option<i64>,
}

/// Os ultimos avisos, do mais novo para o mais antigo.
pub async fn listar(b: &Banco, limite: i64) -> R<Vec<AvisoEmail>> {
    let l: Vec<Linha> = sqlx::query_as(
        "SELECT a.id, a.tipo, u.nome AS usuario, a.estado, a.tentativas, a.criado_em, a.proxima_em, a.codigo,
             a.resposta
         FROM aviso_email a JOIN usuario u ON u.id = a.usuario_id ORDER BY a.id DESC LIMIT ?",
    )
    .bind(limite)
    .fetch_all(b.pool())
    .await?;
    Ok(l.into_iter()
        .map(|x| AvisoEmail {
            id: x.id,
            tipo: TipoAviso::do_codigo(&x.tipo).unwrap_or(TipoAviso::Lead),
            usuario: x.usuario,
            estado: EstadoAviso::do_codigo(&x.estado).unwrap_or(EstadoAviso::Pendente),
            tentativas: x.tentativas,
            criado_em: x.criado_em,
            proxima_em: x.proxima_em,
            codigo: x.codigo,
            resposta: x.resposta.and_then(|r| u16::try_from(r).ok()),
        })
        .collect())
}
