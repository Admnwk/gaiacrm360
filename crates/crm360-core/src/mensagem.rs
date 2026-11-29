// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mensagem pelo WhatsApp: modelos de texto e o link `wa.me` que abre a conversa ja' escrita.
//!
//! O sistema nao envia nada: monta o link e quem atende envia do proprio WhatsApp. Regras:
//! * o modelo tem nome unico (sem diferenciar acento nem maiuscula entre os ativos), uma finalidade e o texto com
//!   variaveis de uma lista FECHADA ([`VARIAVEIS`]). Salvar confere o texto; nada se apaga, desativar tira da lista;
//! * o texto sai numa passada so': o valor de uma variavel nunca e' trocado de novo; variavel desconhecida, `{{` sem
//!   `}}` e variavel sem valor (ficha sem responsavel, por exemplo) recusam, com o nome dela: nada sai pela metade;
//! * o numero sai da chave do contato pela regra do pais: contato do tipo WhatsApp (o fixo tambem, a pessoa marcou o
//!   tipo) ou telefone que seja celular. Sem numero, recusa: o link nunca sai sem numero (`wa.me/?text=` abre a lista
//!   de contatos e a mensagem iria para quem o atendente escolher);
//! * a finalidade com base legal "consentimento" (o marketing sempre) so' com o consentimento que vale; as outras nao
//!   pedem. Finalidade desativada deixa o modelo indisponivel. Sem modelo, a mensagem e' de atendimento;
//! * ficha excluida ou anonimizada nao abre conversa;
//! * abrir grava `mensagem.aberta` ANTES de devolver o link (o clique pode nao virar envio: o registro diz "aberta").
//!   O evento leva o modelo, a finalidade e o contato, nunca o texto nem o numero. "Marquei como enviada" grava
//!   `mensagem.enviada`, uma vez por aberta, e so' ela conta como contato real.

use crm360_tipos::consentimento::BaseLegal;
use crm360_tipos::mensagem::{
    AbrirConversa, AlteraModelo, ConversaAberta, Modelo, ModeloDaFicha, Modelos, NovoModelo,
    Numero, Previa, Variavel,
};
use crm360_tipos::pessoa::{TipoContato, TipoPessoa};
use serde_json::json;
use sqlx::SqliteConnection;

use crate::banco::Banco;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::mensagens::{self, Codigo, Idioma};
use crate::{consentimento, tempo, texto};

/// Tipos de evento da mensagem.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// Conversa aberta no WhatsApp com o texto pronto; `dados`: `modelo_id`, `modelo`, `finalidade`, `contato_id`.
    pub const ABERTA: Codigo = "mensagem.aberta";
    /// Quem atendeu marcou que enviou; `dados`: `aberta_id`. Conta como contato real.
    pub const ENVIADA: Codigo = "mensagem.enviada";
    /// Modelo criado ou alterado (trilha); `dados`: `acao`, `nome`, `ativo`. Nunca o texto.
    pub const MODELO_CONFIGURADO: Codigo = "modelo.configurado";
}

/// O maior nome do modelo, em caracteres.
pub const NOME_MAX: usize = 60;

/// O maior texto do modelo, em caracteres.
pub const CORPO_MAX: usize = 1000;

/// O maior texto da mensagem, em caracteres (o link inteiro fica abaixo de 12 mil caracteres, mesmo com acento).
pub const TEXTO_MAX: usize = 1000;

/// As variaveis aceitas, com o codigo do texto que explica cada uma.
pub const VARIAVEIS: &[(&str, Codigo)] = &[
    ("primeiro_nome", "mensagem.var_primeiro_nome"),
    ("nome", "mensagem.var_nome"),
    ("responsavel", "mensagem.var_responsavel"),
    ("atendente", "mensagem.var_atendente"),
];

/// Por que o texto nao saiu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Falha {
    /// Variavel fora da lista.
    Desconhecida(String),
    /// `{{` sem o `}}` que fecha.
    Aberta,
    /// Variavel da lista sem valor para esta ficha.
    Vazia(String),
}

impl Falha {
    /// O codigo do catalogo.
    pub fn codigo(&self) -> Codigo {
        match self {
            Falha::Desconhecida(_) => "mensagem.variavel_desconhecida",
            Falha::Aberta => "mensagem.chave_aberta",
            Falha::Vazia(_) => "mensagem.variavel_vazia",
        }
    }
}

// ------------------------------------------------------------------ regras puras

/// Troca `{{ variavel }}` pelo valor, numa passada so'.
pub fn renderizar(corpo: &str, vars: &[(&str, &str)]) -> Result<String, Falha> {
    let mut saida = String::with_capacity(corpo.len());
    let mut resto = corpo;
    while let Some(i) = resto.find("{{") {
        saida.push_str(&resto[..i]);
        let depois = &resto[i + 2..];
        let j = depois.find("}}").ok_or(Falha::Aberta)?;
        let nome = depois[..j].trim();
        let valor = vars
            .iter()
            .find(|(k, _)| *k == nome)
            .map(|(_, v)| v.trim())
            .ok_or_else(|| Falha::Desconhecida(nome.to_string()))?;
        if valor.is_empty() {
            return Err(Falha::Vazia(nome.to_string()));
        }
        saida.push_str(valor);
        resto = &depois[j + 2..];
    }
    saida.push_str(resto);
    Ok(saida)
}

/// Confere o texto do modelo contra a lista fechada (o valor nao importa aqui).
fn conferir_corpo(corpo: &str) -> Result<(), Falha> {
    let vars: Vec<(&str, &str)> = VARIAVEIS.iter().map(|(k, _)| (*k, "x")).collect();
    renderizar(corpo, &vars).map(|_| ())
}

/// Por cento da RFC 3986, byte a byte do UTF-8: so' letra, digito e `-._~` ficam.
pub fn codificar(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len() * 3);
    for b in texto.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            saida.push(char::from(b));
        } else {
            saida.push_str(&format!("%{b:02X}"));
        }
    }
    saida
}

/// O link que abre a conversa com o texto.
pub fn link(numero: &str, texto: &str) -> String {
    format!("https://wa.me/{numero}?text={}", codificar(texto))
}

/// O primeiro nome: a primeira palavra na pessoa fisica; na empresa, a fantasia (senao o nome inteiro).
fn primeiro_nome(tipo: TipoPessoa, nome: &str, fantasia: &str) -> String {
    match tipo {
        TipoPessoa::Fisica => nome.split_whitespace().next().unwrap_or("").to_string(),
        TipoPessoa::Juridica if !fantasia.trim().is_empty() => fantasia.trim().to_string(),
        TipoPessoa::Juridica => nome.trim().to_string(),
    }
}

fn texto_ok(problemas: &mut Vec<Problema>, campo: &str, bruto: &str, max: usize) -> String {
    let t = bruto.trim().to_string();
    if t.is_empty() {
        problemas.push(Problema::novo(campo, "geral.obrigatorio"));
    } else if t.chars().count() > max {
        problemas.push(Problema::novo(campo, "geral.muito_longo"));
    }
    t
}

fn falhar_se(problemas: Vec<Problema>) -> Resultado<()> {
    if problemas.is_empty() {
        Ok(())
    } else {
        Err(Erro::Campos(problemas))
    }
}

// ------------------------------------------------------------------ modelos

#[derive(sqlx::FromRow)]
struct LinhaModelo {
    id: i64,
    nome: String,
    finalidade_id: i64,
    finalidade_nome: String,
    corpo: String,
    ativo: bool,
    finalidade_ativa: bool,
    base_legal: String,
    rev: i64,
}

impl LinhaModelo {
    fn modelo(self) -> Modelo {
        Modelo {
            id: self.id,
            nome: self.nome,
            finalidade_id: self.finalidade_id,
            finalidade_nome: self.finalidade_nome,
            corpo: self.corpo,
            ativo: self.ativo,
            finalidade_ativa: self.finalidade_ativa,
            rev: self.rev,
        }
    }

    fn pede_consentimento(&self) -> bool {
        BaseLegal::do_codigo(&self.base_legal) == Some(BaseLegal::Consentimento)
    }
}

const SELECT_MODELO: &str =
    "SELECT m.id, m.nome, m.finalidade_id, f.nome AS finalidade_nome, m.corpo,
        m.ativo = 1 AS ativo, f.ativo = 1 AS finalidade_ativa, f.base_legal, m.rev
     FROM modelo_mensagem m JOIN finalidade f ON f.id = m.finalidade_id";

async fn linhas_modelo(c: &mut SqliteConnection, so_ativos: bool) -> Resultado<Vec<LinhaModelo>> {
    let filtro = if so_ativos {
        " WHERE m.ativo = 1 AND f.ativo = 1"
    } else {
        ""
    };
    let sql = format!("{SELECT_MODELO}{filtro} ORDER BY m.nome COLLATE NOCASE, m.id");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(c)
        .await?)
}

async fn linha_modelo(c: &mut SqliteConnection, id: i64) -> Resultado<Option<LinhaModelo>> {
    let sql = format!("{SELECT_MODELO} WHERE m.id = ?");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?)
}

/// Os modelos. `todos` = os desativados tambem (para quem gere); senao, so' os que se usam.
pub async fn modelos(b: &Banco, todos: bool) -> Resultado<Modelos> {
    let mut c = b.pool().acquire().await?;
    let itens = linhas_modelo(&mut c, !todos)
        .await?
        .into_iter()
        .map(LinhaModelo::modelo)
        .collect();
    Ok(Modelos {
        itens,
        variaveis: VARIAVEIS
            .iter()
            .map(|(k, d)| Variavel {
                chave: (*k).to_string(),
                descricao: mensagens::texto(d, Idioma::PtBr).to_string(),
            })
            .collect(),
        corpo_max: CORPO_MAX as i64,
    })
}

/// Confere nome, finalidade e texto; devolve o nome e o texto limpos.
async fn conferir_modelo(
    c: &mut SqliteConnection,
    id: i64,
    nome: &str,
    finalidade_id: i64,
    corpo: &str,
    ativo: bool,
) -> Resultado<(String, String)> {
    let mut problemas = Vec::new();
    let nome = texto::espacos_simples(nome);
    if nome.is_empty() {
        problemas.push(Problema::novo("nome", "geral.obrigatorio"));
    } else if nome.chars().count() > NOME_MAX {
        problemas.push(Problema::novo("nome", "geral.muito_longo"));
    } else if ativo {
        let nomes: Vec<String> =
            sqlx::query_scalar("SELECT nome FROM modelo_mensagem WHERE ativo = 1 AND id <> ?")
                .bind(id)
                .fetch_all(&mut *c)
                .await?;
        let k = texto::comparavel(&nome);
        if nomes.iter().any(|n| texto::comparavel(n) == k) {
            problemas.push(Problema::novo("nome", "mensagem.nome_repetido"));
        }
    }
    let existe: Option<i64> = sqlx::query_scalar("SELECT id FROM finalidade WHERE id = ?")
        .bind(finalidade_id)
        .fetch_optional(&mut *c)
        .await?;
    if existe.is_none() {
        problemas.push(Problema::novo(
            "finalidade_id",
            "mensagem.finalidade_invalida",
        ));
    }
    let corpo = texto_ok(&mut problemas, "corpo", corpo, CORPO_MAX);
    if !corpo.is_empty() && corpo.chars().count() <= CORPO_MAX {
        if let Err(f) = conferir_corpo(&corpo) {
            problemas.push(Problema::novo("corpo", f.codigo()));
        }
    }
    falhar_se(problemas)?;
    Ok((nome, corpo))
}

/// Cria um modelo. Devolve o id.
pub async fn criar_modelo(b: &Banco, n: &NovoModelo, autor: &Autor) -> Resultado<i64> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let (nome, corpo) =
        conferir_modelo(&mut tx, 0, &n.nome, n.finalidade_id, &n.corpo, true).await?;
    let id = sqlx::query(
        "INSERT INTO modelo_mensagem (nome, finalidade_id, corpo, criado_em, criado_por, atualizado_em,
                                      atualizado_por)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&nome)
    .bind(n.finalidade_id)
    .bind(&corpo)
    .bind(&em)
    .bind(autor.usuario_id)
    .bind(&em)
    .bind(autor.usuario_id)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    configurado(&mut tx, autor, &em, id, "criado", &nome, true).await?;
    tx.commit().await?;
    Ok(id)
}

/// Altera o modelo inteiro, conferindo a versao lida.
pub async fn alterar_modelo(b: &Banco, id: i64, a: &AlteraModelo, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual = linha_modelo(&mut tx, id)
        .await?
        .ok_or(Erro::NaoEncontrado)?;
    if atual.rev != a.rev {
        return Err(Erro::Conflito("geral.conflito"));
    }
    let (nome, corpo) =
        conferir_modelo(&mut tx, id, &a.nome, a.finalidade_id, &a.corpo, a.ativo).await?;
    sqlx::query(
        "UPDATE modelo_mensagem SET nome = ?, finalidade_id = ?, corpo = ?, ativo = ?, rev = rev + 1,
                atualizado_em = ?, atualizado_por = ?
         WHERE id = ? AND rev = ?",
    )
    .bind(&nome)
    .bind(a.finalidade_id)
    .bind(&corpo)
    .bind(a.ativo)
    .bind(&em)
    .bind(autor.usuario_id)
    .bind(id)
    .bind(a.rev)
    .execute(&mut *tx)
    .await?;
    configurado(&mut tx, autor, &em, id, "alterado", &nome, a.ativo).await?;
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
    ativo: bool,
) -> Resultado<()> {
    evento::registrar(
        c,
        autor,
        em,
        Novo {
            tipo: tipo::MODELO_CONFIGURADO,
            pessoa_id: None,
            alvo: "modelo_mensagem",
            alvo_id: Some(id),
            dados: json!({ "acao": acao, "nome": nome, "ativo": ativo }),
        },
    )
    .await?;
    Ok(())
}

// ------------------------------------------------------------------ a ficha

struct Ficha {
    vars: Vec<(&'static str, String)>,
    numeros: Vec<(Numero, String)>,
}

impl Ficha {
    fn vars(&self) -> Vec<(&str, &str)> {
        self.vars.iter().map(|(k, v)| (*k, v.as_str())).collect()
    }
}

/// A ficha viva (nem excluida nem anonimizada): as variaveis e os numeros que abrem conversa, na ordem.
async fn ficha(
    b: &Banco,
    c: &mut SqliteConnection,
    pessoa_id: i64,
    autor: &Autor,
) -> Resultado<Ficha> {
    let achou: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT p.tipo, p.nome, p.fantasia, COALESCE(u.nome, '')
         FROM pessoa p LEFT JOIN usuario u ON u.id = p.responsavel_id
         WHERE p.id = ? AND p.excluido_em IS NULL AND p.anonimizada_em IS NULL",
    )
    .bind(pessoa_id)
    .fetch_optional(&mut *c)
    .await?;
    let (t, nome, fantasia, responsavel) = achou.ok_or(Erro::NaoEncontrado)?;
    let tipo_pessoa = TipoPessoa::do_codigo(&t).unwrap_or(TipoPessoa::Fisica);
    let atendente: String = match autor.usuario_id {
        Some(u) => sqlx::query_scalar("SELECT nome FROM usuario WHERE id = ?")
            .bind(u)
            .fetch_optional(&mut *c)
            .await?
            .unwrap_or_default(),
        None => String::new(),
    };
    let contatos: Vec<(i64, String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id, tipo, valor, chave, rotulo, principal = 1 FROM pessoa_contato
         WHERE pessoa_id = ? AND tipo IN ('whatsapp', 'telefone')
         ORDER BY tipo = 'whatsapp' DESC, principal DESC, id",
    )
    .bind(pessoa_id)
    .fetch_all(&mut *c)
    .await?;
    let pais = b.pais();
    let numeros = contatos
        .into_iter()
        .filter_map(|(id, t, valor, chave, rotulo, _)| {
            let whatsapp = t == TipoContato::Whatsapp.codigo();
            let numero = pais.whatsapp(&chave, !whatsapp)?;
            Some((
                Numero {
                    contato_id: id,
                    valor,
                    rotulo,
                    whatsapp,
                },
                numero,
            ))
        })
        .collect();
    Ok(Ficha {
        vars: vec![
            (
                "primeiro_nome",
                primeiro_nome(tipo_pessoa, &nome, &fantasia),
            ),
            ("nome", nome),
            ("responsavel", responsavel),
            ("atendente", atendente),
        ],
        numeros,
    })
}

/// O motivo que impede o modelo nesta ficha, ou `None`.
async fn bloqueio(
    b: &Banco,
    m: &LinhaModelo,
    pessoa_id: i64,
    f: &Ficha,
) -> Resultado<Option<Codigo>> {
    if m.pede_consentimento()
        && !consentimento::estado(b, pessoa_id, m.finalidade_id)
            .await?
            .autoriza()
    {
        return Ok(Some("mensagem.sem_consentimento"));
    }
    Ok(renderizar(&m.corpo, &f.vars()).err().map(|e| e.codigo()))
}

/// O que a tela mostra antes de abrir a conversa: os numeros, os modelos com o bloqueio de cada um e o texto do
/// modelo escolhido.
pub async fn previa(
    b: &Banco,
    pessoa_id: i64,
    modelo_id: Option<i64>,
    autor: &Autor,
) -> Resultado<Previa> {
    let mut c = b.pool().acquire().await?;
    let f = ficha(b, &mut c, pessoa_id, autor).await?;
    let linhas = linhas_modelo(&mut c, true).await?;
    drop(c);
    let mut modelos = Vec::with_capacity(linhas.len());
    let mut texto = String::new();
    for m in &linhas {
        let bloq = bloqueio(b, m, pessoa_id, &f).await?;
        if modelo_id == Some(m.id) && bloq.is_none() {
            texto = renderizar(&m.corpo, &f.vars()).unwrap_or_default();
        }
        modelos.push(ModeloDaFicha {
            id: m.id,
            nome: m.nome.clone(),
            finalidade_nome: m.finalidade_nome.clone(),
            bloqueio: bloq.unwrap_or("").to_string(),
            motivo: bloq
                .map(|k| mensagens::texto(k, Idioma::PtBr).to_string())
                .unwrap_or_default(),
        });
    }
    Ok(Previa {
        numeros: f.numeros.into_iter().map(|(n, _)| n).collect(),
        modelos,
        modelo_id: modelo_id.filter(|id| linhas.iter().any(|m| m.id == *id)),
        texto,
        texto_max: TEXTO_MAX as i64,
    })
}

/// Abre a conversa: confere tudo de novo, grava `mensagem.aberta` e so' entao devolve o link.
pub async fn abrir(
    b: &Banco,
    pessoa_id: i64,
    pedido: &AbrirConversa,
    autor: &Autor,
) -> Resultado<ConversaAberta> {
    let mut c = b.pool().acquire().await?;
    let f = ficha(b, &mut c, pessoa_id, autor).await?;
    let mut problemas = Vec::new();
    let numero = f
        .numeros
        .iter()
        .find(|(n, _)| n.contato_id == pedido.contato_id)
        .map(|(_, numero)| numero.clone());
    if numero.is_none() {
        problemas.push(Problema::novo("contato_id", "mensagem.sem_numero"));
    }
    let texto = texto_ok(&mut problemas, "texto", &pedido.texto, TEXTO_MAX);
    let modelo = match pedido.modelo_id {
        None => None,
        Some(id) => match linha_modelo(&mut c, id).await? {
            Some(m) if m.ativo && m.finalidade_ativa => Some(m),
            _ => {
                problemas.push(Problema::novo("modelo_id", "mensagem.modelo_indisponivel"));
                None
            }
        },
    };
    drop(c);
    falhar_se(problemas)?;
    let numero = numero.unwrap_or_default();
    let (modelo_id, modelo_nome, finalidade) = match &modelo {
        Some(m) => {
            if m.pede_consentimento()
                && !consentimento::estado(b, pessoa_id, m.finalidade_id)
                    .await?
                    .autoriza()
            {
                return Err(Erro::Conflito("mensagem.sem_consentimento"));
            }
            (Some(m.id), m.nome.clone(), m.finalidade_nome.clone())
        }
        None => {
            let at = consentimento::da_instalacao(b, "atendimento").await?;
            let nome = consentimento::finalidade(b, at).await?.nome;
            (None, String::new(), nome)
        }
    };
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    // a ficha pode ter sido excluida entre a conferencia e a gravacao
    let viva: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM pessoa WHERE id = ? AND excluido_em IS NULL AND anonimizada_em IS NULL",
    )
    .bind(pessoa_id)
    .fetch_optional(&mut *tx)
    .await?;
    viva.ok_or(Erro::NaoEncontrado)?;
    let evento_id = evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::ABERTA,
            pessoa_id: Some(pessoa_id),
            alvo: "pessoa_contato",
            alvo_id: Some(pedido.contato_id),
            dados: json!({
                "modelo_id": modelo_id,
                "modelo": modelo_nome,
                "finalidade": finalidade,
                "contato_id": pedido.contato_id,
            }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(ConversaAberta {
        url: link(&numero, &texto),
        evento_id,
    })
}

/// Marca que a mensagem da conversa aberta `aberta_id` foi enviada: conta como contato real, uma vez.
pub async fn marcar_enviada(
    b: &Banco,
    pessoa_id: i64,
    aberta_id: i64,
    autor: &Autor,
) -> Resultado<i64> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let achou: Option<i64> = sqlx::query_scalar(
        "SELECT e.id FROM evento e JOIN pessoa p ON p.id = e.pessoa_id
         WHERE e.id = ? AND e.tipo = ? AND e.pessoa_id = ? AND p.excluido_em IS NULL
               AND p.anonimizada_em IS NULL",
    )
    .bind(aberta_id)
    .bind(tipo::ABERTA)
    .bind(pessoa_id)
    .fetch_optional(&mut *tx)
    .await?;
    achou.ok_or(Erro::NaoEncontrado)?;
    let ja: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM evento WHERE tipo = ? AND alvo = 'evento' AND alvo_id = ?)",
    )
    .bind(tipo::ENVIADA)
    .bind(aberta_id)
    .fetch_one(&mut *tx)
    .await?;
    if ja {
        return Err(Erro::Conflito("mensagem.ja_enviada"));
    }
    let id = evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::ENVIADA,
            pessoa_id: Some(pessoa_id),
            alvo: "evento",
            alvo_id: Some(aberta_id),
            dados: json!({ "aberta_id": aberta_id }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}
