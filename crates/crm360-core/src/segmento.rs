// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Segmentos: uma pergunta salva sobre as pessoas, que se resolve a cada vez que roda.
//!
//! Regras:
//! * guarda-se a PERGUNTA, nunca a lista de pessoas: nada de membro materializado nem lista cortada; a contagem e'
//!   a mesma consulta da lista de pessoas, ao vivo;
//! * a pergunta tem de 1 a [`MAX_CONDICOES`] condicoes, todas ou alguma, cada uma com "nao". Sem condicao, recusa:
//!   a pergunta vazia pegaria todo mundo; valor vazio tambem recusa (nunca vira "todos");
//! * cada condicao usa so' os campos do seu tipo; o que sobra recusa, para a pergunta salva dizer o que faz;
//! * a pergunta e' conferida ao salvar E ao rodar, contra o cadastro de agora: campo desativado ou usuario que sumiu
//!   deixa o segmento orfao, com a condicao apontada; rodar o orfao recusa em vez de ignorar a condicao;
//! * roda com a permissao e a mascara de QUEM RODA: sem dado pessoal, a condicao pelo valor de um campo sensivel nao
//!   roda (a lista diria o que a mascara esconde), nem a contagem sai. Excluida, anonimizada e mesclada nunca entram;
//! * o segmento e' de quem criou: pessoal (so' ele ve) ou para todos (todos veem e rodam, so' ele altera); o
//!   administrador arquiva o compartilhado de outro. Ate' [`MAX_POR_USUARIO`] por usuario, nome unico entre os seus
//!   sem diferenciar acento nem maiuscula. Nada se apaga: arquivar tira da lista e libera o nome;
//! * os prontos vem com o sistema, sao de todos e nao se alteram nem se arquivam;
//! * configurar grava `segmento.configurado` com a acao, o nome e se e' para todos, nunca a pergunta.

use crm360_tipos::pessoa::{Estagio, TipoPessoa};
use crm360_tipos::segmento::{
    AlteraSegmento, Condicao, Definicao, ModoSegmento, NovoSegmento, Segmento, Segmentos,
    TipoCondicao,
};
use serde_json::json;
use sqlx::SqliteConnection;
use time::{Date, Duration, OffsetDateTime, UtcOffset};

use crate::banco::Banco;
use crate::campo::{self, Filtro, NomesFiltro, PedidoFiltro};
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::mensagens::{self, Codigo, Idioma};
use crate::pessoa::Visao;
use crate::{tempo, texto};

/// Tipos de evento do segmento.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Segmento criado, alterado ou arquivado (trilha); `dados`: `acao`, `nome`, `compartilhado`. Nunca a pergunta.
    pub const CONFIGURADO: Codigo = "segmento.configurado";
}

/// Quantos segmentos (nao arquivados) cada usuario pode ter.
pub const MAX_POR_USUARIO: usize = 50;

/// Quantas condicoes cabem numa pergunta.
pub const MAX_CONDICOES: usize = 20;

/// O maior nome, em caracteres.
pub const NOME_MAX: usize = 60;

/// O maior numero de dias de uma condicao (mais que isso e' numero digitado errado).
pub const DIAS_MAX: i64 = 3650;

/// A maior etiqueta, em caracteres (a mesma da ficha).
const ETIQUETA_MAX: usize = 40;

/// Os prontos: o codigo gravado em `padrao` e o nome no catalogo.
const PRONTOS: &[(&str, Codigo)] = &[
    ("minhas", "segmento.pronto_minhas"),
    ("sem_contato_30", "segmento.pronto_sem_contato_30"),
    ("tarefa_atrasada", "segmento.pronto_tarefa_atrasada"),
    ("interessados_semana", "segmento.pronto_interessados_semana"),
    ("sem_responsavel", "segmento.pronto_sem_responsavel"),
];

/// Quem roda ou mexe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quem {
    /// O usuario (sem ele, so' os prontos e os compartilhados; "minhas pessoas" nao pega ninguem).
    pub usuario_id: Option<i64>,
    /// O que ele ve de dado pessoal.
    pub visao: Visao,
    /// Pode arquivar o segmento compartilhado de outro.
    pub de_todos: bool,
}

impl Quem {
    /// So' le, sem usuario (o que roda e' o que todos veem).
    pub fn leitor(visao: Visao) -> Self {
        Self {
            usuario_id: None,
            visao,
            de_todos: false,
        }
    }
}

// ------------------------------------------------------------------ a pergunta vira consulta

/// O que o tipo usa, alem de `tipo` e `nao`.
#[derive(Clone, Copy)]
struct Usa {
    valor: bool,
    chave: bool,
    faixa: bool,
    vazio: bool,
    dias: bool,
    usuario: bool,
}

const NADA: Usa = Usa {
    valor: false,
    chave: false,
    faixa: false,
    vazio: false,
    dias: false,
    usuario: false,
};

fn usa(t: TipoCondicao) -> Usa {
    use TipoCondicao::*;
    match t {
        Estagio | TipoPessoa | Etiqueta => Usa {
            valor: true,
            ..NADA
        },
        Responsavel => Usa {
            usuario: true,
            ..NADA
        },
        Campo => Usa {
            valor: true,
            chave: true,
            faixa: true,
            vazio: true,
            ..NADA
        },
        SemContato | Criada => Usa { dias: true, ..NADA },
        ResponsavelEu | NegocioAberto | TarefaAtrasada => NADA,
    }
}

/// O que sobra na condicao (campo que o tipo nao usa e veio preenchido).
fn sobras(x: &Condicao, lugar: &str) -> Vec<Problema> {
    let u = usa(x.tipo);
    let cheio = |s: &str| !s.trim().is_empty();
    [
        ("valor", !u.valor && cheio(&x.valor)),
        ("chave", !u.chave && cheio(&x.chave)),
        ("de", !u.faixa && cheio(&x.de)),
        ("ate", !u.faixa && cheio(&x.ate)),
        ("vazio", !u.vazio && x.vazio.is_some()),
        ("dias", !u.dias && x.dias != 0),
        ("usuario_id", !u.usuario && x.usuario_id.is_some()),
    ]
    .into_iter()
    .filter(|(_, sobra)| *sobra)
    .map(|(campo, _)| Problema::novo(format!("{lugar}.{campo}"), "segmento.condicao_invalida"))
    .collect()
}

/// O instante de "agora" que a consulta usa: o dia e a hora no fuso da organizacao.
#[derive(Clone, Copy)]
struct Relogio {
    hoje: Date,
    /// Agora, no fuso.
    hora: OffsetDateTime,
    fuso: UtcOffset,
}

impl Relogio {
    fn de(agora: OffsetDateTime, fuso: UtcOffset) -> Self {
        let local = agora.to_offset(fuso);
        Self {
            hoje: local.date(),
            hora: local,
            fuso,
        }
    }

    /// O comeco do dia que fica `dias - 1` dias antes de hoje: "nos ultimos N dias, hoje incluso" comeca nele.
    fn inicio_dos_ultimos(&self, dias: i64) -> String {
        tempo::inicio_do_dia(self.hoje - Duration::days(dias - 1), self.fuso)
    }

    fn hora_texto(&self) -> String {
        format!(
            "{:02}:{:02}:{:02}",
            self.hora.hour(),
            self.hora.minute(),
            self.hora.second()
        )
    }
}

fn valor_obrigatorio(x: &Condicao, lugar: &str) -> Resultado<String> {
    let v = x.valor.trim();
    if v.is_empty() {
        return Err(Erro::campo(format!("{lugar}.valor"), "geral.obrigatorio"));
    }
    Ok(v.to_string())
}

fn dias_ok(x: &Condicao, lugar: &str) -> Resultado<i64> {
    if (1..=DIAS_MAX).contains(&x.dias) {
        Ok(x.dias)
    } else {
        Err(Erro::campo(
            format!("{lugar}.dias"),
            "segmento.dias_invalido",
        ))
    }
}

/// Uma condicao: o pedaco do `WHERE` (sobre `pessoa p`) e os valores, na ordem dos `?`.
async fn condicao(
    c: &mut SqliteConnection,
    x: &Condicao,
    lugar: &str,
    quem: &Quem,
    r: Relogio,
) -> Resultado<(String, Vec<Filtro>)> {
    let sobra = sobras(x, lugar);
    if !sobra.is_empty() {
        return Err(Erro::Campos(sobra));
    }
    let valor_invalido = || Erro::campo(format!("{lugar}.valor"), "segmento.valor_invalido");
    Ok(match x.tipo {
        TipoCondicao::Estagio => {
            let v = valor_obrigatorio(x, lugar)?;
            let e = Estagio::do_codigo(&v).ok_or_else(valor_invalido)?;
            (
                "p.estagio = ?".into(),
                vec![Filtro::Texto(e.codigo().into())],
            )
        }
        TipoCondicao::TipoPessoa => {
            let v = valor_obrigatorio(x, lugar)?;
            let t = TipoPessoa::do_codigo(&v).ok_or_else(valor_invalido)?;
            ("p.tipo = ?".into(), vec![Filtro::Texto(t.codigo().into())])
        }
        TipoCondicao::Etiqueta => {
            // como a ficha grava: espacos simples, minuscula
            let t = texto::espacos_simples(&x.valor).to_lowercase();
            if t.is_empty() {
                return Err(Erro::campo(format!("{lugar}.valor"), "geral.obrigatorio"));
            }
            if t.chars().count() > ETIQUETA_MAX {
                return Err(Erro::campo(format!("{lugar}.valor"), "geral.muito_longo"));
            }
            (
                "EXISTS (SELECT 1 FROM pessoa_tag t WHERE t.pessoa_id = p.id AND t.tag = ?)".into(),
                vec![Filtro::Texto(t)],
            )
        }
        TipoCondicao::Responsavel => match x.usuario_id {
            None => ("p.responsavel_id IS NULL".into(), Vec::new()),
            Some(u) => {
                let existe: Option<i64> = sqlx::query_scalar("SELECT id FROM usuario WHERE id = ?")
                    .bind(u)
                    .fetch_optional(&mut *c)
                    .await?;
                existe.ok_or_else(|| {
                    Erro::campo(format!("{lugar}.usuario_id"), "segmento.usuario_invalido")
                })?;
                // `IS`: o "nao" deste responsavel inclui a ficha sem responsavel
                ("p.responsavel_id IS ?".into(), vec![Filtro::Inteiro(u)])
            }
        },
        TipoCondicao::ResponsavelEu => match quem.usuario_id {
            Some(u) => ("p.responsavel_id IS ?".into(), vec![Filtro::Inteiro(u)]),
            None => ("0 = 1".into(), Vec::new()),
        },
        TipoCondicao::Campo => {
            if x.chave.trim().is_empty() {
                return Err(Erro::campo(format!("{lugar}.chave"), "geral.obrigatorio"));
            }
            let pedido = PedidoFiltro {
                chave: &x.chave,
                valor: &x.valor,
                de: &x.de,
                ate: &x.ate,
                vazio: x.vazio,
            };
            campo::filtro_por_campo(
                c,
                pedido,
                &NomesFiltro::da_condicao(lugar),
                quem.visao.ver_pii,
            )
            .await?
            .ok_or_else(|| Erro::campo(format!("{lugar}.chave"), "geral.obrigatorio"))?
        }
        TipoCondicao::SemContato => {
            let n = dias_ok(x, lugar)?;
            // sem contato real desde o comeco do dia de N-1 dias atras = N dias ou mais sem contato, contados pela
            // data no fuso como a lista conta; a ficha mais nova que isso ainda nao teve tempo de esfriar
            let desde = r.inicio_dos_ultimos(n);
            let reais = evento::tipo::literais(evento::tipo::CONTATO_REAL);
            (
                format!(
                    "p.criado_em < ? AND NOT EXISTS (SELECT 1 FROM evento e WHERE e.tipo IN ({reais}) AND e.em >= ?
                        AND (e.pessoa_id = p.id
                             OR e.pessoa_id IN (SELECT m.saiu_id FROM mescla m WHERE m.ficou_id = p.id
                                                AND m.desfeita_em IS NULL)))"
                ),
                vec![Filtro::Texto(desde.clone()), Filtro::Texto(desde)],
            )
        }
        TipoCondicao::Criada => {
            let n = dias_ok(x, lugar)?;
            (
                "p.criado_em >= ?".into(),
                vec![Filtro::Texto(r.inicio_dos_ultimos(n))],
            )
        }
        TipoCondicao::NegocioAberto => (
            "EXISTS (SELECT 1 FROM negocio n WHERE n.pessoa_id = p.id AND n.estado = 'aberto'
                     AND n.excluido_em IS NULL)"
                .into(),
            Vec::new(),
        ),
        TipoCondicao::TarefaAtrasada => {
            // a regra de `tarefa::atrasada`: dia que passou, ou hoje depois da hora marcada (na hora, ainda nao)
            let hoje = tempo::data_texto(r.hoje);
            (
                "EXISTS (SELECT 1 FROM tarefa t WHERE t.pessoa_id = p.id AND t.estado = 'aberta'
                         AND t.excluido_em IS NULL
                         AND (t.dia < ? OR (t.dia = ? AND t.hora <> '' AND t.hora || ':00' < ?)))"
                    .into(),
                vec![
                    Filtro::Texto(hoje.clone()),
                    Filtro::Texto(hoje),
                    Filtro::Texto(r.hora_texto()),
                ],
            )
        }
    })
}

/// A pergunta inteira: o pedaco do `WHERE` (sobre `pessoa p`) e os valores. Todos os problemas de uma vez, cada
/// um no lugar da condicao (`condicoes.2.valor`).
async fn montar(
    c: &mut SqliteConnection,
    d: &Definicao,
    quem: &Quem,
    r: Relogio,
) -> Resultado<(String, Vec<Filtro>)> {
    if d.condicoes.is_empty() {
        return Err(Erro::campo("condicoes", "segmento.sem_condicao"));
    }
    if d.condicoes.len() > MAX_CONDICOES {
        return Err(Erro::campo("condicoes", "segmento.condicoes_demais"));
    }
    let mut problemas = Vec::new();
    let mut partes = Vec::with_capacity(d.condicoes.len());
    let mut binds = Vec::new();
    for (i, x) in d.condicoes.iter().enumerate() {
        match condicao(c, x, &format!("condicoes.{i}"), quem, r).await {
            Ok((sql, v)) => {
                let nao = if x.nao { "NOT " } else { "" };
                partes.push(format!("{nao}({sql})"));
                binds.extend(v);
            }
            Err(Erro::Campos(p)) => problemas.extend(p),
            Err(e) => return Err(e),
        }
    }
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let junta = match d.modo {
        ModoSegmento::Todos => " AND ",
        ModoSegmento::Algum => " OR ",
    };
    Ok((format!("({})", partes.join(junta)), binds))
}

/// O problema que impede rodar a pergunta salva: o codigo e o lugar. Pedir dado que quem roda nao ve vem antes.
fn problema_ao_rodar(p: &[Problema]) -> (Codigo, String) {
    match p.iter().find(|x| x.codigo == "campo.filtro_oculto") {
        Some(x) => ("segmento.oculto", x.campo.clone()),
        None => (
            "segmento.orfao",
            p.first().map(|x| x.campo.clone()).unwrap_or_default(),
        ),
    }
}

async fn contar_em(c: &mut SqliteConnection, sql: &str, binds: Vec<Filtro>) -> Resultado<i64> {
    let sql = format!("SELECT COUNT(*) FROM pessoa p WHERE p.excluido_em IS NULL AND {sql}");
    let mut q = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql));
    for v in binds {
        q = match v {
            Filtro::Texto(s) => q.bind(s),
            Filtro::Inteiro(i) => q.bind(i),
            Filtro::Numero(n) => q.bind(n),
        };
    }
    Ok(q.fetch_one(c).await?)
}

// ------------------------------------------------------------------ as linhas

#[derive(sqlx::FromRow)]
struct Linha {
    id: i64,
    nome: String,
    usuario_id: Option<i64>,
    compartilhado: bool,
    padrao: Option<String>,
    definicao: String,
    rev: i64,
    autor: String,
}

impl Linha {
    fn pronto(&self) -> bool {
        self.padrao.is_some()
    }

    fn de(&self, quem: &Quem) -> bool {
        self.usuario_id.is_some() && self.usuario_id == quem.usuario_id
    }

    fn visivel(&self, quem: &Quem) -> bool {
        self.pronto() || self.compartilhado || self.de(quem)
    }

    fn nome(&self) -> String {
        self.padrao
            .as_deref()
            .and_then(|p| PRONTOS.iter().find(|(k, _)| *k == p))
            .map_or_else(
                || self.nome.clone(),
                |(_, c)| mensagens::texto(c, Idioma::PtBr).to_string(),
            )
    }

    fn definicao(&self) -> Resultado<Definicao> {
        Ok(serde_json::from_str(&self.definicao)?)
    }
}

const SELECT: &str =
    "SELECT s.id, s.nome, s.usuario_id, s.compartilhado = 1 AS compartilhado, s.padrao, s.definicao, s.rev,
        COALESCE(u.nome, '') AS autor
     FROM segmento s LEFT JOIN usuario u ON u.id = s.usuario_id
     WHERE s.arquivado_em IS NULL";

/// O segmento nao arquivado que quem pede ve.
async fn linha(c: &mut SqliteConnection, id: i64, quem: &Quem) -> Resultado<Linha> {
    let sql = format!("{SELECT} AND s.id = ?");
    let l: Option<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?;
    l.filter(|l| l.visivel(quem)).ok_or(Erro::NaoEncontrado)
}

// ------------------------------------------------------------------ ler e rodar

/// Os segmentos que quem pede ve, cada um com quantas pessoas atendem agora (ou por que nao roda): os prontos, os
/// seus e os compartilhados pelos outros.
pub async fn listar(b: &Banco, quem: &Quem, agora: OffsetDateTime) -> Resultado<Segmentos> {
    let mut c = b.pool().acquire().await?;
    let sql = format!(
        "{SELECT} AND (s.padrao IS NOT NULL OR s.compartilhado = 1 OR s.usuario_id IS ?) ORDER BY s.id"
    );
    let linhas: Vec<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(quem.usuario_id)
        .fetch_all(&mut *c)
        .await?;
    let r = Relogio::de(agora, b.fuso());
    let mut itens = Vec::with_capacity(linhas.len());
    for l in linhas {
        let definicao = l.definicao()?;
        let (pessoas, problema, problema_em) = match montar(&mut c, &definicao, quem, r).await {
            Ok((sql, binds)) => (
                Some(contar_em(&mut c, &sql, binds).await?),
                "",
                String::new(),
            ),
            Err(Erro::Campos(p)) => {
                let (codigo, lugar) = problema_ao_rodar(&p);
                (None, codigo, lugar)
            }
            Err(e) => return Err(e),
        };
        itens.push(Segmento {
            id: l.id,
            nome: l.nome(),
            pronto: l.pronto(),
            meu: l.de(quem),
            compartilhado: l.compartilhado,
            autor: l.autor.clone(),
            definicao,
            pessoas,
            problema: problema.to_string(),
            motivo: if problema.is_empty() {
                String::new()
            } else {
                mensagens::texto(problema, Idioma::PtBr).to_string()
            },
            problema_em,
            rev: l.rev,
        });
    }
    // os prontos na ordem de sempre; depois os seus e os dos outros, pelo nome
    itens.sort_by_key(|s| {
        let grupo = if s.pronto {
            0
        } else if s.meu {
            1
        } else {
            2
        };
        let nome = if s.pronto {
            String::new()
        } else {
            texto::comparavel(&s.nome)
        };
        (grupo, nome, s.id)
    });
    Ok(Segmentos {
        itens,
        max_por_usuario: MAX_POR_USUARIO as i64,
        max_condicoes: MAX_CONDICOES as i64,
    })
}

/// Quantas pessoas atendem a pergunta (a que esta sendo editada, sem salvar).
pub async fn contar(
    b: &Banco,
    d: &Definicao,
    quem: &Quem,
    agora: OffsetDateTime,
) -> Resultado<i64> {
    let mut c = b.pool().acquire().await?;
    let (sql, binds) = montar(&mut c, d, quem, Relogio::de(agora, b.fuso())).await?;
    contar_em(&mut c, &sql, binds).await
}

/// O pedaco do `WHERE` da lista de pessoas para o segmento `id`, com a permissao de quem roda. Arquivado ou pessoal
/// de outro = nao encontrado; orfao ou pedindo dado que quem roda nao ve = conflito.
pub(crate) async fn filtro(
    c: &mut SqliteConnection,
    fuso: UtcOffset,
    id: i64,
    quem: &Quem,
    agora: OffsetDateTime,
) -> Resultado<(String, Vec<Filtro>)> {
    let l = linha(&mut *c, id, quem).await?;
    let d = l.definicao()?;
    montar(c, &d, quem, Relogio::de(agora, fuso))
        .await
        .map_err(|e| match e {
            Erro::Campos(p) => Erro::Conflito(problema_ao_rodar(&p).0),
            outro => outro,
        })
}

// ------------------------------------------------------------------ configurar

/// Confere o nome (unico entre os do usuario) e a pergunta; devolve o nome limpo. Todos os problemas de uma vez.
async fn conferir(
    c: &mut SqliteConnection,
    fuso: UtcOffset,
    id: i64,
    usuario: i64,
    nome: &str,
    d: &Definicao,
    quem: &Quem,
) -> Resultado<String> {
    let mut problemas = Vec::new();
    let nome = texto::espacos_simples(nome);
    if nome.is_empty() {
        problemas.push(Problema::novo("nome", "geral.obrigatorio"));
    } else if nome.chars().count() > NOME_MAX {
        problemas.push(Problema::novo("nome", "geral.muito_longo"));
    } else {
        let repetido: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM segmento WHERE usuario_id = ? AND nome_chave = ? AND arquivado_em IS NULL
             AND id <> ?",
        )
        .bind(usuario)
        .bind(texto::comparavel(&nome))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?;
        if repetido.is_some() {
            problemas.push(Problema::novo("nome", "segmento.nome_repetido"));
        }
    }
    match montar(c, d, quem, Relogio::de(tempo::agora(), fuso)).await {
        Ok(_) => {}
        Err(Erro::Campos(p)) => problemas.extend(p),
        Err(e) => return Err(e),
    }
    if problemas.is_empty() {
        Ok(nome)
    } else {
        Err(Erro::Campos(problemas))
    }
}

/// Cria um segmento de quem pede. Devolve o id.
pub async fn criar(b: &Banco, n: &NovoSegmento, quem: &Quem, autor: &Autor) -> Resultado<i64> {
    let usuario = quem.usuario_id.ok_or(Erro::SemPermissao)?;
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let nome = conferir(&mut tx, b.fuso(), 0, usuario, &n.nome, &n.definicao, quem).await?;
    let tem: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM segmento WHERE usuario_id = ? AND arquivado_em IS NULL",
    )
    .bind(usuario)
    .fetch_one(&mut *tx)
    .await?;
    if tem >= MAX_POR_USUARIO as i64 {
        return Err(Erro::Conflito("segmento.limite"));
    }
    let id = sqlx::query(
        "INSERT INTO segmento (nome, nome_chave, usuario_id, compartilhado, definicao, criado_em, atualizado_em)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&nome)
    .bind(texto::comparavel(&nome))
    .bind(usuario)
    .bind(n.compartilhado)
    .bind(serde_json::to_string(&n.definicao)?)
    .bind(&em)
    .bind(&em)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    configurado(&mut tx, autor, &em, id, "criado", &nome, n.compartilhado).await?;
    tx.commit().await?;
    Ok(id)
}

/// Altera o segmento inteiro (so' quem criou), conferindo a versao lida.
pub async fn alterar(
    b: &Banco,
    id: i64,
    a: &AlteraSegmento,
    quem: &Quem,
    autor: &Autor,
) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let l = linha(&mut tx, id, quem).await?;
    if l.pronto() {
        return Err(Erro::Conflito("segmento.pronto"));
    }
    if !l.de(quem) {
        return Err(Erro::SemPermissao);
    }
    if l.rev != a.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let usuario = l.usuario_id.unwrap_or_default();
    let nome = conferir(&mut tx, b.fuso(), id, usuario, &a.nome, &a.definicao, quem).await?;
    sqlx::query(
        "UPDATE segmento SET nome = ?, nome_chave = ?, compartilhado = ?, definicao = ?, rev = rev + 1,
                atualizado_em = ?
         WHERE id = ? AND rev = ?",
    )
    .bind(&nome)
    .bind(texto::comparavel(&nome))
    .bind(a.compartilhado)
    .bind(serde_json::to_string(&a.definicao)?)
    .bind(&em)
    .bind(id)
    .bind(a.rev)
    .execute(&mut *tx)
    .await?;
    configurado(&mut tx, autor, &em, id, "alterado", &nome, a.compartilhado).await?;
    tx.commit().await?;
    Ok(())
}

/// Arquiva o segmento: quem criou, ou o administrador no compartilhado de outro.
pub async fn arquivar(b: &Banco, id: i64, rev: i64, quem: &Quem, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let l = linha(&mut tx, id, quem).await?;
    if l.pronto() {
        return Err(Erro::Conflito("segmento.pronto"));
    }
    if !l.de(quem) && !(quem.de_todos && l.compartilhado) {
        return Err(Erro::SemPermissao);
    }
    if l.rev != rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    sqlx::query(
        "UPDATE segmento SET arquivado_em = ?, rev = rev + 1, atualizado_em = ? WHERE id = ? AND rev = ?",
    )
    .bind(&em)
    .bind(&em)
    .bind(id)
    .bind(rev)
    .execute(&mut *tx)
    .await?;
    configurado(
        &mut tx,
        autor,
        &em,
        id,
        "arquivado",
        &l.nome,
        l.compartilhado,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn configurado(
    c: &mut SqliteConnection,
    autor: &Autor,
    em: &str,
    id: i64,
    acao: &str,
    nome: &str,
    compartilhado: bool,
) -> Resultado<()> {
    evento::registrar(
        c,
        autor,
        em,
        Novo {
            tipo: tipo::CONFIGURADO,
            pessoa_id: None,
            alvo: "segmento",
            alvo_id: Some(id),
            dados: json!({ "acao": acao, "nome": nome, "compartilhado": compartilhado }),
        },
    )
    .await?;
    Ok(())
}
