// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pessoa (fisica ou juridica): cadastro, duplicidade, ficha 360, lista e linha do tempo.
//!
//! Uma pessoa e' uma ficha so' desde o primeiro contato; interessado e cliente sao estagios da mesma ficha.
//!
//! Regras que valem para toda gravacao:
//! * a lista de contatos, enderecos, etiquetas e vinculos que chega e' a lista que fica;
//! * todos os erros de preenchimento voltam juntos, cada um com o caminho do campo;
//! * documento repetido entre fichas vivas e' erro; telefone ou e-mail repetido pede confirmacao
//!   ([`Erro::Duplicidade`]), porque familia e empresa dividem numero; nome sozinho nunca e' duplicidade;
//! * edicao concorrente e' conflito: a gravacao leva a revisao que a tela carregou e nada e' gravado se outra
//!   pessoa gravou antes;
//! * quem nao pode ver dado pessoal recebe documento e contatos mascarados; devolver o valor mascarado sem mexer
//!   mantem o gravado (o contato e' achado pelo id, nunca pela mascara);
//! * toda mudanca grava o seu evento na mesma transacao.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crm360_tipos::pessoa::{
    BuscaPessoas, ContagemRegistro, Contato, ContatoGravado, Endereco, Estagio, Etiqueta, Evento,
    Ficha, Gravado, GrupoEvento, Pagina, Parecida, Pessoa, PessoaEntrada, PessoaResumo, Resumo360,
    TipoContato, TipoPessoa, TipoRegistro, Vinculo,
};
use serde_json::{json, Value};
use sqlx::{Row, SqliteConnection, SqlitePool};
use time::{Date, Duration, OffsetDateTime, UtcOffset};
use unicode_normalization::UnicodeNormalization;

use crate::banco::Banco;
use crate::campo::{self, Obrigatorio};
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, tipo, Autor, Novo};
use crate::{documento, mascara, mescla, segmento, tempo, texto};
use crm360_tipos::campo::AlvoCampo;

/// O que quem pede pode ver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Visao {
    /// `false` = documento, nascimento e contatos saem mascarados.
    pub ver_pii: bool,
}

/// Tamanhos maximos, em caracteres.
mod limite {
    pub(super) const NOME: usize = 200;
    pub(super) const CURTO: usize = 100;
    pub(super) const ROTULO: usize = 60;
    pub(super) const TAG: usize = 40;
    pub(super) const CONTATO: usize = 200;
    pub(super) const ENDERECO: usize = 200;
    pub(super) const OBSERVACAO: usize = 4000;
    pub(super) const NOTA: usize = 10_000;
}

/// O tamanho maximo de uma etiqueta.
pub(crate) const TAG_MAX: usize = limite::TAG;

/// A etiqueta como se grava: espacos simples, minuscula e com o acento junto da letra, NFC (vazia = nenhuma).
pub(crate) fn etiqueta_limpa(t: &str) -> String {
    texto::espacos_simples(t).to_lowercase().nfc().collect()
}

/// Regrava em NFC as etiquetas que uma versao anterior gravou com o acento separado da letra (NFD). A
/// ficha que tinha as duas formas fica com uma. Roda ao abrir o banco; devolve quantas etiquetas acertou.
pub async fn juntar_etiquetas(b: &Banco) -> Resultado<u64> {
    juntar_etiquetas_pool(b.pool()).await
}

pub(crate) async fn juntar_etiquetas_pool(pool: &SqlitePool) -> Resultado<u64> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let velhas: Vec<String> = sqlx::query_scalar("SELECT DISTINCT tag FROM pessoa_tag")
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .filter(|t: &String| etiqueta_limpa(t) != *t)
        .collect();
    if velhas.is_empty() {
        return Ok(0);
    }
    juntar_no_registro_das_mesclas(&mut tx).await?;
    for velha in &velhas {
        sqlx::query(
            "INSERT OR IGNORE INTO pessoa_tag (pessoa_id, tag)
             SELECT pessoa_id, ? FROM pessoa_tag WHERE tag = ?",
        )
        .bind(etiqueta_limpa(velha))
        .bind(velha)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM pessoa_tag WHERE tag = ?")
            .bind(velha)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(velhas.len() as u64)
}

/// Desfazer uma mescla tira da ficha que ficou as etiquetas do registro, pelo texto: ele passa para a forma limpa junto
/// com elas. A etiqueta que a ficha tem e nenhum registro cita e' dela, e nao sai com mescla nenhuma; a que veio em
/// duas mesclas fica no registro da primeira, como em qualquer mescla. Roda antes de as etiquetas mudarem.
async fn juntar_no_registro_das_mesclas(c: &mut SqliteConnection) -> Resultado<()> {
    let linhas: Vec<(i64, i64, String)> = sqlx::query_as(
        "SELECT id, ficou_id, registro FROM mescla WHERE desfeita_em IS NULL ORDER BY id",
    )
    .fetch_all(&mut *c)
    .await?;
    // por ficha que ficou: (mescla, registro, etiquetas que passaram)
    let mut por_ficha: BTreeMap<i64, Vec<(i64, Value, BTreeSet<String>)>> = BTreeMap::new();
    for (id, ficou, registro) in linhas {
        // o registro sem lista (ficha anonimizada) ou que nao se le fica como esta': desfazer essa mescla ja' para e
        // avisa, e o banco tem de abrir
        let Ok(registro) = serde_json::from_str::<Value>(&registro) else {
            continue;
        };
        let passadas = registro
            .get("tags")
            .and_then(Value::as_array)
            .and_then(|l| {
                l.iter()
                    .map(|t| t.as_str().map(String::from))
                    .collect::<Option<BTreeSet<String>>>()
            });
        if let Some(passadas) = passadas {
            por_ficha
                .entry(ficou)
                .or_default()
                .push((id, registro, passadas));
        }
    }
    for (ficou, mesclas) in por_ficha {
        let na_ficha: BTreeSet<String> = tags_de(&mut *c, ficou).await?.into_iter().collect();
        // as formas que a ficha tem por conta propria e, a cada volta, as que vieram nas mesclas anteriores
        let mut outras: BTreeSet<String> = na_ficha
            .iter()
            .filter(|t| !mesclas.iter().any(|m| m.2.contains(*t)))
            .cloned()
            .collect();
        for (id, mut registro, passadas) in mesclas {
            // sai do registro a etiqueta que a ficha tem tambem por outro caminho, com outra grafia, e a que a ficha ja'
            // nao tem naquela grafia: desfazer nao tirava nada, e pelo nome novo tiraria a que veio depois
            let ficam: BTreeSet<String> = passadas
                .iter()
                .filter(|t| na_ficha.contains(*t))
                .map(|t| etiqueta_limpa(t))
                .filter(|limpa| {
                    !outras
                        .iter()
                        .any(|o| !passadas.contains(o) && etiqueta_limpa(o) == *limpa)
                })
                .collect();
            outras.extend(passadas.intersection(&na_ficha).cloned());
            if ficam == passadas {
                continue;
            }
            registro["tags"] = json!(ficam);
            sqlx::query("UPDATE mescla SET registro = ? WHERE id = ?")
                .bind(registro.to_string())
                .bind(id)
                .execute(&mut *c)
                .await?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ estado gravado

#[derive(sqlx::FromRow)]
struct LinhaPessoa {
    id: i64,
    tipo: String,
    nome: String,
    fantasia: String,
    documento: String,
    nascimento: String,
    estagio: String,
    origem: String,
    responsavel_id: Option<i64>,
    observacao: String,
    rev: i64,
    criado_em: String,
    atualizado_em: String,
    exemplo: i64,
}

const COLUNAS_PESSOA: &str =
    "id, tipo, nome, fantasia, documento, nascimento, estagio, origem, responsavel_id, \
                              observacao, rev, criado_em, atualizado_em, exemplo";

impl LinhaPessoa {
    fn pessoa(self) -> Pessoa {
        Pessoa {
            id: self.id,
            tipo: TipoPessoa::do_codigo(&self.tipo).unwrap_or_default(),
            nome: self.nome,
            fantasia: self.fantasia,
            documento: self.documento,
            nascimento: self.nascimento,
            estagio: Estagio::do_codigo(&self.estagio).unwrap_or_default(),
            origem: self.origem,
            responsavel_id: self.responsavel_id,
            observacao: self.observacao,
            rev: self.rev,
            criado_em: self.criado_em,
            atualizado_em: self.atualizado_em,
            exemplo: self.exemplo != 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
struct LinhaContato {
    id: i64,
    tipo: String,
    valor: String,
    chave: String,
    rotulo: String,
    principal: i64,
}

async fn pessoa_viva(c: &mut SqliteConnection, id: i64) -> Resultado<Option<LinhaPessoa>> {
    let sql = format!("SELECT {COLUNAS_PESSOA} FROM pessoa WHERE id = ? AND excluido_em IS NULL");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(c)
        .await?)
}

async fn contatos_de(c: &mut SqliteConnection, id: i64) -> Resultado<Vec<LinhaContato>> {
    Ok(sqlx::query_as(
        "SELECT id, tipo, valor, chave, rotulo, principal FROM pessoa_contato WHERE pessoa_id = ?
         ORDER BY principal DESC, id",
    )
    .bind(id)
    .fetch_all(c)
    .await?)
}

async fn enderecos_de(c: &mut SqliteConnection, id: i64) -> Resultado<Vec<Endereco>> {
    let linhas = sqlx::query(
        "SELECT id, rotulo, cep, logradouro, numero, complemento, bairro, cidade, uf, principal FROM pessoa_endereco
         WHERE pessoa_id = ? ORDER BY principal DESC, id",
    )
    .bind(id)
    .fetch_all(c)
    .await?;
    Ok(linhas
        .into_iter()
        .map(|r| Endereco {
            id: Some(r.get(0)),
            rotulo: r.get(1),
            cep: r.get(2),
            logradouro: r.get(3),
            numero: r.get(4),
            complemento: r.get(5),
            bairro: r.get(6),
            cidade: r.get(7),
            uf: r.get(8),
            principal: r.get::<i64, _>(9) == 1,
        })
        .collect())
}

/// O id do proximo contato, e o do proximo endereco, para o INSERT. O banco daria de novo o maior id apagado, e a tela
/// aberta, que reconhece a linha pelo id, mexeria na de outro: [`guardar_ids`] lembra dos que sairam.
pub(crate) const ID_DO_CONTATO: &str = "(SELECT 1 + max(
    COALESCE((SELECT max(id) FROM pessoa_contato), 0),
    COALESCE((SELECT json_extract(valor, '$.contato') FROM configuracao WHERE chave = 'pessoa.ids'), 0)))";
const ID_DO_ENDERECO: &str = "(SELECT 1 + max(
    COALESCE((SELECT max(id) FROM pessoa_endereco), 0),
    COALESCE((SELECT json_extract(valor, '$.endereco') FROM configuracao WHERE chave = 'pessoa.ids'), 0)))";

/// Lembra o maior id que o contato e o endereco ja' tiveram. Antes de apagar, na transacao de quem apaga.
async fn guardar_ids(c: &mut SqliteConnection) -> Resultado<()> {
    let sql = format!(
        "INSERT INTO configuracao (chave, valor, atualizado_em)
         VALUES ('pessoa.ids', json_object('contato', {ID_DO_CONTATO} - 1, 'endereco', {ID_DO_ENDERECO} - 1), ?)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor, atualizado_em = excluded.atualizado_em"
    );
    // GRAVA-OK: na transacao de quem chama, que ja' tem a trava de escrita (BEGIN IMMEDIATE)
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(tempo::agora_texto())
        .execute(c)
        .await?;
    Ok(())
}

async fn tags_de(c: &mut SqliteConnection, id: i64) -> Resultado<Vec<String>> {
    Ok(
        sqlx::query_scalar("SELECT tag FROM pessoa_tag WHERE pessoa_id = ? ORDER BY tag")
            .bind(id)
            .fetch_all(c)
            .await?,
    )
}

/// (empresa_id, cargo) dos vinculos gravados de uma pessoa fisica.
async fn vinculos_gravados(c: &mut SqliteConnection, id: i64) -> Resultado<Vec<(i64, String)>> {
    Ok(sqlx::query_as(
        "SELECT empresa_id, cargo FROM vinculo WHERE pessoa_id = ? ORDER BY empresa_id",
    )
    .bind(id)
    .fetch_all(c)
    .await?)
}

// ------------------------------------------------------------------ entrada limpa

/// A entrada depois de normalizada: o que vai para o banco.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Limpa {
    tipo: TipoPessoa,
    nome: String,
    fantasia: String,
    documento: String,
    nascimento: String,
    estagio: Estagio,
    origem: String,
    responsavel_id: Option<i64>,
    observacao: String,
    contatos: Vec<ContatoLimpo>,
    enderecos: Vec<Endereco>,
    tags: Vec<String>,
    vinculos: Vec<(i64, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ContatoLimpo {
    id: Option<i64>,
    tipo: TipoContato,
    valor: String,
    chave: String,
    rotulo: String,
    principal: bool,
}

fn maximo(problemas: &mut Vec<Problema>, campo: &str, valor: &str, max: usize) {
    if valor.chars().count() > max {
        problemas.push(Problema::novo(campo, "geral.muito_longo"));
    }
}

/// Normaliza e confere o que nao depende do banco. `atuais` = contatos gravados (para restaurar o mascarado);
/// `gravados` = enderecos gravados. O id que nao e' desta ficha nao vale, e o repetido fica com a primeira linha: a outra
/// e' nova.
fn limpar(
    b: &Banco,
    e: PessoaEntrada,
    atual: Option<&LinhaPessoa>,
    atuais: &[LinhaContato],
    gravados: &[Endereco],
    hoje: time::Date,
    problemas: &mut Vec<Problema>,
) -> Limpa {
    let pais = b.pais();
    let nome = texto::espacos_simples(&e.nome);
    if nome.is_empty() {
        problemas.push(Problema::novo("nome", "geral.obrigatorio"));
    }
    maximo(problemas, "nome", &nome, limite::NOME);
    let fantasia = texto::espacos_simples(&e.fantasia);
    maximo(problemas, "fantasia", &fantasia, limite::NOME);
    let origem = texto::espacos_simples(&e.origem);
    maximo(problemas, "origem", &origem, limite::CURTO);
    let observacao = e.observacao.trim().to_string();
    maximo(problemas, "observacao", &observacao, limite::OBSERVACAO);

    // valor mascarado devolvido sem mexer = o gravado (a mascara e' a mesma que a ficha mostrou)
    let restaurar = |vindo: &str, gravado: &str, mascara: fn(&str) -> String| -> Option<String> {
        (!gravado.is_empty() && vindo == mascara(gravado)).then(|| gravado.to_string())
    };
    let documento =
        match atual.and_then(|a| restaurar(e.documento.trim(), &a.documento, mascara::documento)) {
            Some(d) => d,
            None => match pais.documento_normalizado(e.tipo, &e.documento) {
                Ok(d) => d,
                Err(codigo) => {
                    problemas.push(Problema::novo("documento", codigo));
                    String::new()
                }
            },
        };
    let nascimento = match atual
        .and_then(|a| restaurar(e.nascimento.trim(), &a.nascimento, mascara::nascimento))
    {
        Some(n) => n,
        None => {
            let n = e.nascimento.trim().to_string();
            if !n.is_empty() && tempo::data_digitada(&n).is_none_or(|d| d > hoje) {
                problemas.push(Problema::novo("nascimento", "pessoa.nascimento_invalido"));
            }
            n
        }
    };

    let mut contatos: Vec<ContatoLimpo> = Vec::new();
    for (i, c) in e.contatos.into_iter().enumerate() {
        let campo = format!("contatos.{i}.valor");
        let mut valor = c.valor.trim().to_string();
        if valor.is_empty() {
            continue;
        }
        if let Some(id) = c.id {
            if let Some(orig) = atuais
                .iter()
                .find(|o| o.id == id && o.tipo == c.tipo.codigo())
            {
                if !orig.valor.is_empty() && valor == mascara::contato(c.tipo, &orig.valor) {
                    valor = orig.valor.clone();
                }
            }
        }
        maximo(problemas, &campo, &valor, limite::CONTATO);
        maximo(
            problemas,
            &format!("contatos.{i}.rotulo"),
            c.rotulo.trim(),
            limite::ROTULO,
        );
        let chave = match c.tipo {
            TipoContato::Telefone | TipoContato::Whatsapp => {
                pais.telefone_chave(&valor).unwrap_or_else(|| {
                    problemas.push(Problema::novo(campo.clone(), "pessoa.telefone_invalido"));
                    String::new()
                })
            }
            TipoContato::Email => pais.email_chave(&valor).unwrap_or_else(|| {
                problemas.push(Problema::novo(campo.clone(), "pessoa.email_invalido"));
                String::new()
            }),
            TipoContato::Site | TipoContato::Rede => String::new(),
        };
        let id = c.id.filter(|id| {
            atuais.iter().any(|o| o.id == *id) && !contatos.iter().any(|x| x.id == Some(*id))
        });
        contatos.push(ContatoLimpo {
            id,
            tipo: c.tipo,
            valor,
            chave,
            rotulo: texto::espacos_simples(&c.rotulo),
            principal: c.principal,
        });
    }
    // um principal por tipo; sem nenhum marcado, o primeiro do tipo
    for t in TipoContato::TODOS {
        let do_tipo: Vec<usize> = (0..contatos.len())
            .filter(|i| contatos[*i].tipo == t)
            .collect();
        let escolhido = do_tipo
            .iter()
            .copied()
            .find(|i| contatos[*i].principal)
            .or(do_tipo.first().copied());
        for i in do_tipo {
            contatos[i].principal = Some(i) == escolhido;
        }
    }

    let mut enderecos: Vec<Endereco> = Vec::new();
    for (i, en) in e.enderecos.into_iter().enumerate() {
        let mut en = Endereco {
            id: en.id.filter(|_| {
                gravados.iter().any(|g| g.id == en.id) && !enderecos.iter().any(|x| x.id == en.id)
            }),
            rotulo: texto::espacos_simples(&en.rotulo),
            cep: en.cep.trim().to_string(),
            logradouro: texto::espacos_simples(&en.logradouro),
            numero: texto::espacos_simples(&en.numero),
            complemento: texto::espacos_simples(&en.complemento),
            bairro: texto::espacos_simples(&en.bairro),
            cidade: texto::espacos_simples(&en.cidade),
            uf: en.uf.trim().to_string(),
            principal: en.principal,
        };
        let vazio = [
            &en.cep,
            &en.logradouro,
            &en.numero,
            &en.complemento,
            &en.bairro,
            &en.cidade,
            &en.uf,
        ]
        .iter()
        .all(|s| s.is_empty());
        if vazio {
            continue;
        }
        if !en.cep.is_empty() {
            match pais.cep_normalizado(&en.cep) {
                Some(c) => en.cep = c,
                None => problemas.push(Problema::novo(
                    format!("enderecos.{i}.cep"),
                    "pessoa.cep_invalido",
                )),
            }
        }
        if !en.uf.is_empty() {
            match pais.uf_normalizada(&en.uf) {
                Some(u) => en.uf = u,
                None => problemas.push(Problema::novo(
                    format!("enderecos.{i}.uf"),
                    "pessoa.uf_invalida",
                )),
            }
        }
        for (nome_campo, v) in [
            ("logradouro", &en.logradouro),
            ("complemento", &en.complemento),
            ("bairro", &en.bairro),
            ("cidade", &en.cidade),
        ] {
            maximo(
                problemas,
                &format!("enderecos.{i}.{nome_campo}"),
                v,
                limite::ENDERECO,
            );
        }
        maximo(
            problemas,
            &format!("enderecos.{i}.numero"),
            &en.numero,
            limite::ROTULO,
        );
        enderecos.push(en);
    }
    let principal = enderecos.iter().position(|en| en.principal).unwrap_or(0);
    for (i, en) in enderecos.iter_mut().enumerate() {
        en.principal = i == principal;
    }

    let mut tags: Vec<String> = e
        .tags
        .iter()
        .map(|t| etiqueta_limpa(t))
        .filter(|t| !t.is_empty())
        .collect();
    tags.sort();
    tags.dedup();
    for t in &tags {
        maximo(problemas, "tags", t, limite::TAG);
    }

    let mut vinculos: Vec<(i64, String)> = Vec::new();
    if e.tipo == TipoPessoa::Juridica && !e.vinculos.is_empty() {
        problemas.push(Problema::novo("vinculos", "pessoa.vinculo_so_pf"));
    } else {
        for (i, v) in e.vinculos.into_iter().enumerate() {
            let cargo = texto::espacos_simples(&v.cargo);
            maximo(
                problemas,
                &format!("vinculos.{i}.cargo"),
                &cargo,
                limite::CURTO,
            );
            if !vinculos.iter().any(|(id, _)| *id == v.empresa_id) {
                vinculos.push((v.empresa_id, cargo));
            }
        }
        vinculos.sort();
    }

    Limpa {
        tipo: e.tipo,
        nome,
        fantasia,
        documento,
        nascimento,
        estagio: e.estagio,
        origem,
        responsavel_id: e.responsavel_id,
        observacao,
        contatos,
        enderecos,
        tags,
        vinculos,
    }
}

/// O que depende do banco: responsavel, empresas dos vinculos e documento repetido. O responsavel so' e' conferido
/// quando muda: o usuario que saiu continua nas fichas dele ate' alguem trocar, sem travar a edicao do resto.
async fn conferir_no_banco(
    c: &mut SqliteConnection,
    id: Option<i64>,
    responsavel_gravado: Option<i64>,
    l: &Limpa,
    problemas: &mut Vec<Problema>,
) -> Resultado<()> {
    if let Some(u) = l.responsavel_id.filter(|u| Some(*u) != responsavel_gravado) {
        let ativo: Option<i64> = sqlx::query_scalar("SELECT ativo FROM usuario WHERE id = ?")
            .bind(u)
            .fetch_optional(&mut *c)
            .await?;
        if ativo != Some(1) {
            problemas.push(Problema::novo(
                "responsavel_id",
                "pessoa.responsavel_invalido",
            ));
        }
    }
    for (i, (empresa, _)) in l.vinculos.iter().enumerate() {
        let ok: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM pessoa WHERE id = ? AND tipo = 'pj' AND excluido_em IS NULL",
        )
        .bind(empresa)
        .fetch_optional(&mut *c)
        .await?;
        if ok.is_none() || Some(*empresa) == id {
            problemas.push(Problema::novo(
                format!("vinculos.{i}.empresa_id"),
                "pessoa.empresa_invalida",
            ));
        }
    }
    if !l.documento.is_empty() {
        let outro: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM pessoa WHERE documento = ? AND documento <> '' AND id <> ? AND excluido_em IS NULL",
        )
        .bind(&l.documento)
        .bind(id.unwrap_or(0))
        .fetch_optional(&mut *c)
        .await?;
        if outro.is_some() {
            problemas.push(Problema::novo("documento", "pessoa.documento_duplicado"));
        }
    }
    Ok(())
}

/// Fichas vivas com uma das chaves de contato (telefone/WhatsApp ou e-mail), fora `excluir`.
async fn com_chaves(
    c: &mut SqliteConnection,
    chaves: &[(String, TipoContato)],
    excluir: Option<i64>,
    achou: &mut BTreeMap<i64, Parecida>,
) -> Resultado<()> {
    for (chave, t) in chaves {
        let linhas: Vec<(i64, String)> = sqlx::query_as(
            "SELECT DISTINCT p.id, p.nome FROM pessoa_contato c JOIN pessoa p ON p.id = c.pessoa_id
             WHERE c.chave = ? AND c.chave <> '' AND p.excluido_em IS NULL AND p.id <> ? ORDER BY p.id",
        )
        .bind(chave)
        .bind(excluir.unwrap_or(0))
        .fetch_all(&mut *c)
        .await?;
        let motivo = if *t == TipoContato::Email {
            "duplicidade.email"
        } else {
            "duplicidade.telefone"
        };
        for (id, nome) in linhas {
            achou.entry(id).or_insert(Parecida {
                id,
                nome,
                motivo: motivo.into(),
            });
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ gravar

/// Os nomes dos campos que mudaram, na ordem da ficha.
fn campos_alterados(antes: &Limpa, depois: &Limpa) -> Vec<&'static str> {
    let mut v = Vec::new();
    let mut se = |mudou: bool, nome: &'static str| {
        if mudou {
            v.push(nome);
        }
    };
    se(antes.tipo != depois.tipo, "tipo");
    se(antes.nome != depois.nome, "nome");
    se(antes.fantasia != depois.fantasia, "fantasia");
    se(antes.documento != depois.documento, "documento");
    se(antes.nascimento != depois.nascimento, "nascimento");
    se(antes.estagio != depois.estagio, "estagio");
    se(antes.origem != depois.origem, "origem");
    se(
        antes.responsavel_id != depois.responsavel_id,
        "responsavel_id",
    );
    se(antes.observacao != depois.observacao, "observacao");
    let contatos = |l: &Limpa| -> Vec<(TipoContato, String, String, bool)> {
        l.contatos
            .iter()
            .map(|c| (c.tipo, c.valor.clone(), c.rotulo.clone(), c.principal))
            .collect()
    };
    se(contatos(antes) != contatos(depois), "contatos");
    // como no contato, o id nao conta: quem chama pode nao mandar
    let enderecos = |l: &Limpa| -> Vec<Endereco> {
        (l.enderecos.iter().cloned())
            .map(|e| Endereco { id: None, ..e })
            .collect()
    };
    se(enderecos(antes) != enderecos(depois), "enderecos");
    se(antes.tags != depois.tags, "tags");
    se(antes.vinculos != depois.vinculos, "vinculos");
    v
}

/// O estado gravado no formato de [`Limpa`], para comparar.
async fn gravado(
    c: &mut SqliteConnection,
    p: &LinhaPessoa,
    atuais: &[LinhaContato],
) -> Resultado<Limpa> {
    Ok(Limpa {
        tipo: TipoPessoa::do_codigo(&p.tipo).unwrap_or_default(),
        nome: p.nome.clone(),
        fantasia: p.fantasia.clone(),
        documento: p.documento.clone(),
        nascimento: p.nascimento.clone(),
        estagio: Estagio::do_codigo(&p.estagio).unwrap_or_default(),
        origem: p.origem.clone(),
        responsavel_id: p.responsavel_id,
        observacao: p.observacao.clone(),
        contatos: atuais
            .iter()
            .map(|c| ContatoLimpo {
                id: Some(c.id),
                tipo: TipoContato::do_codigo(&c.tipo).unwrap_or(TipoContato::Telefone),
                valor: c.valor.clone(),
                chave: c.chave.clone(),
                rotulo: c.rotulo.clone(),
                principal: c.principal == 1,
            })
            .collect(),
        enderecos: enderecos_de(&mut *c, p.id).await?,
        tags: tags_de(&mut *c, p.id).await?,
        vinculos: vinculos_gravados(&mut *c, p.id).await?,
    })
}

/// Grava uma ficha nova (`id` vazio) ou edita a ficha `id`.
///
/// Erros: [`Erro::Campos`] (todos de uma vez), [`Erro::NaoEncontrado`], [`Erro::Conflito`] (revisao velha) e
/// [`Erro::Duplicidade`] (telefone ou e-mail de outra ficha, sem `ignorar_parecidas`). Gravar sem mudar nada nao
/// cria evento nem revisao.
pub async fn salvar(
    b: &Banco,
    id: Option<i64>,
    e: PessoaEntrada,
    autor: &Autor,
) -> Resultado<Gravado> {
    // le e depois escreve: a trava ja' no inicio, para outra gravacao no meio esperar em vez de falhar
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let g = salvar_em(&mut tx, b, id, e, Obrigatorio::Exigir, autor).await?;
    tx.commit().await?;
    Ok(g)
}

/// A ficha limpa e conferida, com os campos customizados que mudam: tudo o que se faz antes de gravar.
async fn preparar(
    c: &mut SqliteConnection,
    b: &Banco,
    atual: Option<&LinhaPessoa>,
    atuais: &[LinhaContato],
    mut e: PessoaEntrada,
    regra: Obrigatorio,
    hoje: time::Date,
) -> Resultado<(Limpa, Vec<campo::Mudanca>)> {
    let id = atual.map(|a| a.id);
    let ignorar_parecidas = e.ignorar_parecidas;
    let mut problemas = Vec::new();
    let enviados = std::mem::take(&mut e.campos);
    let extras = campo::conferir(
        &mut *c,
        AlvoCampo::Pessoa,
        id,
        &enviados,
        regra,
        &mut problemas,
    )
    .await?;
    let gravados = match id {
        Some(id) => enderecos_de(&mut *c, id).await?,
        None => Vec::new(),
    };
    let nova = limpar(b, e, atual, atuais, &gravados, hoje, &mut problemas);
    let responsavel_gravado = atual.and_then(|a| a.responsavel_id);
    conferir_no_banco(&mut *c, id, responsavel_gravado, &nova, &mut problemas).await?;
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }

    // telefone ou e-mail que esta ficha ainda nao tinha e outra ja' tem
    if !ignorar_parecidas {
        let ja_tinha: HashSet<&str> = atuais.iter().map(|c| c.chave.as_str()).collect();
        let novas: Vec<(String, TipoContato)> = nova
            .contatos
            .iter()
            .filter(|c| !c.chave.is_empty() && !ja_tinha.contains(c.chave.as_str()))
            .map(|c| (c.chave.clone(), c.tipo))
            .collect();
        let mut achou = BTreeMap::new();
        com_chaves(&mut *c, &novas, id, &mut achou).await?;
        if !achou.is_empty() {
            return Err(Erro::Duplicidade(achou.into_values().collect()));
        }
    }
    Ok((nova, extras))
}

/// A ficha nova passaria em [`salvar_em`]? As mesmas conferencias, sem gravar nada.
pub(crate) async fn conferir_nova(
    c: &mut SqliteConnection,
    b: &Banco,
    e: PessoaEntrada,
    regra: Obrigatorio,
) -> Resultado<()> {
    let hoje = tempo::data_local(tempo::agora(), b.fuso());
    preparar(c, b, None, &[], e, regra, hoje).await.map(|_| ())
}

/// O mesmo que [`salvar`], dentro da transacao de quem chama (que ja' tem a trava de escrita). `regra` diz se o campo
/// customizado obrigatorio barra a ficha nova.
pub(crate) async fn salvar_em(
    tx: &mut SqliteConnection,
    b: &Banco,
    id: Option<i64>,
    mut e: PessoaEntrada,
    regra: Obrigatorio,
    autor: &Autor,
) -> Resultado<Gravado> {
    let agora = tempo::agora();
    let em = tempo::texto(agora);
    let hoje = tempo::data_local(agora, b.fuso());
    let rev_carregada = e.rev;
    let chave = std::mem::take(&mut e.chave_pedido);
    let pedido = evento::pedido(if id.is_none() { &chave } else { "" }, &e)?;
    // o evento da ficha nova nao tem alvo: quem volta e' ele
    if let Some(evento_id) =
        evento::ja_criado(&mut *tx, tipo::PESSOA_CADASTRADA, autor, &pedido).await?
    {
        let (id, rev) = sqlx::query_as(
            "SELECT p.id, p.rev FROM evento e JOIN pessoa p ON p.id = e.pessoa_id WHERE e.id = ?",
        )
        .bind(evento_id)
        .fetch_one(&mut *tx)
        .await?;
        return Ok(Gravado { id, rev });
    }

    let atual = match id {
        Some(id) => Some(
            pessoa_viva(&mut *tx, id)
                .await?
                .ok_or(Erro::NaoEncontrado)?,
        ),
        None => None,
    };
    if let Some(a) = &atual {
        if a.rev != rev_carregada {
            return Err(Erro::Conflito("geral.conflito"));
        }
    }
    let atuais = match &atual {
        Some(a) => contatos_de(&mut *tx, a.id).await?,
        None => Vec::new(),
    };

    let (nova, extras) = preparar(&mut *tx, b, atual.as_ref(), &atuais, e, regra, hoje).await?;

    let (id, rev) = match atual {
        None => {
            let id = inserir(&mut *tx, &nova, &em, autor).await?;
            gravar_filhas(&mut *tx, id, &nova, &[]).await?;
            campo::gravar(&mut *tx, AlvoCampo::Pessoa, id, &extras).await?;
            let mut dados = json!({ "tipo": nova.tipo.codigo() });
            if !nova.origem.is_empty() {
                dados["origem"] = Value::from(nova.origem.clone());
            }
            evento::registrar(
                &mut *tx,
                autor,
                &em,
                Novo::de_pessoa(
                    tipo::PESSOA_CADASTRADA,
                    id,
                    evento::com_chave(dados, &pedido),
                ),
            )
            .await?;
            (id, 1)
        }
        Some(a) => {
            let antes = gravado(&mut *tx, &a, &atuais).await?;
            let mut campos: Vec<String> = campos_alterados(&antes, &nova)
                .into_iter()
                .map(String::from)
                .collect();
            campos.extend(extras.iter().map(|m| format!("campo:{}", m.chave)));
            if campos.is_empty() {
                return Ok(Gravado {
                    id: a.id,
                    rev: a.rev,
                });
            }
            atualizar(&mut *tx, a.id, &nova, &em).await?;
            gravar_filhas(&mut *tx, a.id, &nova, &atuais).await?;
            campo::gravar(&mut *tx, AlvoCampo::Pessoa, a.id, &extras).await?;
            evento::registrar(
                &mut *tx,
                autor,
                &em,
                Novo::de_pessoa(tipo::PESSOA_ALTERADA, a.id, json!({ "campos": campos })),
            )
            .await?;
            if antes.estagio != nova.estagio {
                let dados = json!({ "de": antes.estagio.codigo(), "para": nova.estagio.codigo() });
                evento::registrar(
                    &mut *tx,
                    autor,
                    &em,
                    Novo::de_pessoa(tipo::PESSOA_ESTAGIO, a.id, dados),
                )
                .await?;
            }
            (a.id, a.rev + 1)
        }
    };
    Ok(Gravado { id, rev })
}

fn nome_busca(l: &Limpa) -> String {
    texto::comparavel(&format!("{} {}", l.nome, l.fantasia))
}

async fn inserir(c: &mut SqliteConnection, l: &Limpa, em: &str, autor: &Autor) -> Resultado<i64> {
    Ok(sqlx::query(
        "INSERT INTO pessoa (tipo, nome, nome_busca, fantasia, documento, nascimento, estagio, origem,
                             responsavel_id, observacao, rev, criado_em, criado_por, atualizado_em)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?)",
    )
    .bind(l.tipo.codigo())
    .bind(&l.nome)
    .bind(nome_busca(l))
    .bind(&l.fantasia)
    .bind(&l.documento)
    .bind(&l.nascimento)
    .bind(l.estagio.codigo())
    .bind(&l.origem)
    .bind(l.responsavel_id)
    .bind(&l.observacao)
    .bind(em)
    .bind(autor.usuario_id)
    .bind(em)
    .execute(c)
    .await?
    .last_insert_rowid())
}

async fn atualizar(c: &mut SqliteConnection, id: i64, l: &Limpa, em: &str) -> Resultado<()> {
    sqlx::query(
        "UPDATE pessoa SET tipo = ?, nome = ?, nome_busca = ?, fantasia = ?, documento = ?, nascimento = ?,
                estagio = ?, origem = ?, responsavel_id = ?, observacao = ?, rev = rev + 1, atualizado_em = ?
         WHERE id = ?",
    )
    .bind(l.tipo.codigo())
    .bind(&l.nome)
    .bind(nome_busca(l))
    .bind(&l.fantasia)
    .bind(&l.documento)
    .bind(&l.nascimento)
    .bind(l.estagio.codigo())
    .bind(&l.origem)
    .bind(l.responsavel_id)
    .bind(&l.observacao)
    .bind(em)
    .bind(id)
    .execute(c)
    .await?;
    Ok(())
}

/// O que ja' estava na ficha mantem o id: a tela o guarda para devolver o contato mascarado, e a mescla para devolver a
/// linha a quem era dela. O que sai da ficha sai tambem do registro das mesclas.
async fn gravar_filhas(
    c: &mut SqliteConnection,
    id: i64,
    l: &Limpa,
    atuais: &[LinhaContato],
) -> Resultado<()> {
    let ficam: HashSet<i64> = l.contatos.iter().filter_map(|x| x.id).collect();
    if atuais.iter().any(|x| !ficam.contains(&x.id)) {
        guardar_ids(&mut *c).await?;
    }
    for velho in atuais.iter().filter(|x| !ficam.contains(&x.id)) {
        sqlx::query("DELETE FROM pessoa_contato WHERE id = ?")
            .bind(velho.id)
            .execute(&mut *c)
            .await?;
        mescla::esquecer(&mut *c, id, "contatos", velho.id).await?;
    }
    for x in &l.contatos {
        match x.id {
            Some(cid) => {
                sqlx::query(
                    "UPDATE pessoa_contato SET tipo = ?, valor = ?, chave = ?, rotulo = ?, principal = ?
                     WHERE id = ? AND pessoa_id = ?",
                )
                .bind(x.tipo.codigo())
                .bind(&x.valor)
                .bind(&x.chave)
                .bind(&x.rotulo)
                .bind(i64::from(x.principal))
                .bind(cid)
                .bind(id)
                .execute(&mut *c)
                .await?;
            }
            None => {
                let sql = format!(
                    "INSERT INTO pessoa_contato (id, pessoa_id, tipo, valor, chave, rotulo, principal)
                     VALUES ({ID_DO_CONTATO}, ?, ?, ?, ?, ?, ?)"
                );
                sqlx::query(sqlx::AssertSqlSafe(sql))
                    .bind(id)
                    .bind(x.tipo.codigo())
                    .bind(&x.valor)
                    .bind(&x.chave)
                    .bind(&x.rotulo)
                    .bind(i64::from(x.principal))
                    .execute(&mut *c)
                    .await?;
            }
        }
    }
    gravar_enderecos(&mut *c, id, &l.enderecos).await?;
    for t in tags_de(&mut *c, id).await? {
        if l.tags.contains(&t) {
            continue;
        }
        sqlx::query("DELETE FROM pessoa_tag WHERE pessoa_id = ? AND tag = ?")
            .bind(id)
            .bind(&t)
            .execute(&mut *c)
            .await?;
        mescla::esquecer_etiqueta(&mut *c, id, &t).await?;
    }
    for t in &l.tags {
        sqlx::query("INSERT OR IGNORE INTO pessoa_tag (pessoa_id, tag) VALUES (?, ?)")
            .bind(id)
            .bind(t)
            .execute(&mut *c)
            .await?;
    }
    let vinculos: Vec<(i64, i64)> =
        sqlx::query_as("SELECT id, empresa_id FROM vinculo WHERE pessoa_id = ? ORDER BY id")
            .bind(id)
            .fetch_all(&mut *c)
            .await?;
    for (vinculo, empresa) in vinculos {
        if l.vinculos.iter().any(|(e, _)| *e == empresa) {
            continue;
        }
        sqlx::query("DELETE FROM vinculo WHERE id = ?")
            .bind(vinculo)
            .execute(&mut *c)
            .await?;
        // o vinculo pode ter vindo pela mescla da pessoa ou pela da empresa
        mescla::esquecer(&mut *c, id, "vinculos_pessoa", vinculo).await?;
        mescla::esquecer(&mut *c, empresa, "vinculos_empresa", vinculo).await?;
    }
    for (empresa, cargo) in &l.vinculos {
        sqlx::query(
            "INSERT INTO vinculo (pessoa_id, empresa_id, cargo) VALUES (?, ?, ?)
             ON CONFLICT (pessoa_id, empresa_id) DO UPDATE SET cargo = excluded.cargo",
        )
        .bind(id)
        .bind(empresa)
        .bind(cargo)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

/// O quanto o endereco gravado e' o que a tela mandou: 0 = o mesmo; 1 = o mesmo lugar, com algum dado corrigido (a rua e
/// o numero, ou o CEP e o numero); `None` = outro. Outro complemento e' outro lugar (o apartamento 101 e o 202), e o CEP
/// sem numero nao diz a casa.
fn distancia(gravado: &Endereco, novo: &Endereco) -> Option<u8> {
    let igual = |f: fn(&Endereco) -> &str| f(gravado) == f(novo);
    let mesmo = |f: fn(&Endereco) -> &str| {
        !f(novo).is_empty() && texto::comparavel(f(gravado)) == texto::comparavel(f(novo))
    };
    if igual(|e| &e.cep)
        && igual(|e| &e.logradouro)
        && igual(|e| &e.numero)
        && igual(|e| &e.complemento)
        && igual(|e| &e.bairro)
        && igual(|e| &e.cidade)
        && igual(|e| &e.uf)
    {
        return Some(0);
    }
    let complemento_serve =
        gravado.complemento.is_empty() || novo.complemento.is_empty() || mesmo(|e| &e.complemento);
    let lugar = mesmo(|e| &e.logradouro) || (mesmo(|e| &e.cep) && !novo.numero.is_empty());
    (igual(|e| &e.numero) && complemento_serve && lugar).then_some(1)
}

/// O endereco que veio com o id e' o mesmo, diga o que disser agora. O que veio sem ele se acha pelo que diz, e so' o que
/// mudou de lugar vira linha nova.
async fn gravar_enderecos(
    c: &mut SqliteConnection,
    id: i64,
    enderecos: &[Endereco],
) -> Resultado<()> {
    let mut sobram = enderecos_de(&mut *c, id).await?;
    sobram.retain(|g| !enderecos.iter().any(|novo| novo.id == g.id));
    let mut fica: Vec<Option<i64>> = enderecos.iter().map(|novo| novo.id).collect();
    for aceita in [0, 1] {
        for (i, novo) in enderecos.iter().enumerate() {
            if fica[i].is_some() {
                continue;
            }
            let achou = sobram
                .iter()
                .position(|g| distancia(g, novo).is_some_and(|d| d <= aceita));
            fica[i] = achou.and_then(|k| sobram.remove(k).id);
        }
    }
    if !sobram.is_empty() {
        guardar_ids(&mut *c).await?;
    }
    for velho in sobram.iter().filter_map(|g| g.id) {
        // GRAVA-OK: na transacao de quem chama, que ja' tem a trava de escrita (BEGIN IMMEDIATE)
        sqlx::query("DELETE FROM pessoa_endereco WHERE id = ?")
            .bind(velho)
            .execute(&mut *c)
            .await?;
        mescla::esquecer(&mut *c, id, "enderecos", velho).await?;
    }
    for (en, linha) in enderecos.iter().zip(fica) {
        // `linha` vazia = um id que ninguem teve
        let sql = format!(
            "INSERT INTO pessoa_endereco (id, pessoa_id, rotulo, cep, logradouro, numero, complemento, bairro,
                                          cidade, uf, principal)
             VALUES (COALESCE(?, {ID_DO_ENDERECO}), ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET rotulo = excluded.rotulo, cep = excluded.cep,
                 logradouro = excluded.logradouro, numero = excluded.numero, complemento = excluded.complemento,
                 bairro = excluded.bairro, cidade = excluded.cidade, uf = excluded.uf,
                 principal = excluded.principal"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(linha)
            .bind(id)
            .bind(&en.rotulo)
            .bind(&en.cep)
            .bind(&en.logradouro)
            .bind(&en.numero)
            .bind(&en.complemento)
            .bind(&en.bairro)
            .bind(&en.cidade)
            .bind(&en.uf)
            .bind(i64::from(en.principal))
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}

/// Exclusao logica: a ficha some da lista e da busca, a historia fica, e o documento fica livre para um
/// cadastro novo. `rev` e' a revisao que a tela carregou.
pub async fn excluir(b: &Banco, id: i64, rev: i64, autor: &Autor) -> Resultado<()> {
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let atual: Option<i64> =
        sqlx::query_scalar("SELECT rev FROM pessoa WHERE id = ? AND excluido_em IS NULL")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    match atual {
        None => return Err(Erro::NaoEncontrado),
        Some(r) if r != rev => return Err(Erro::Conflito("geral.conflito")),
        Some(_) => {}
    }
    sqlx::query("UPDATE pessoa SET excluido_em = ?, rev = rev + 1, atualizado_em = ? WHERE id = ?")
        .bind(&em)
        .bind(&em)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo::de_pessoa(tipo::PESSOA_EXCLUIDA, id, json!({})),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Nota na linha do tempo. Devolve o id do evento.
pub async fn nota(b: &Banco, pessoa_id: i64, texto_nota: &str, autor: &Autor) -> Resultado<i64> {
    registro(b, pessoa_id, texto_nota, TipoRegistro::Nota, "", autor).await
}

/// Registro na linha do tempo com o meio (ligacao, visita...). E' um evento `pessoa.nota`, e tudo que vale para a
/// nota vale para ele: conta como contato, sai na exportacao do titular, a anonimizacao o apaga. O meio vai em
/// `dados.tipo` so' quando nao e' nota: a nota fica como sempre foi. O pedido repetido (mesma `chave_pedido`) devolve o
/// registro que ja' fez. Devolve o id do evento.
pub async fn registro(
    b: &Banco,
    pessoa_id: i64,
    texto_nota: &str,
    meio: TipoRegistro,
    chave_pedido: &str,
    autor: &Autor,
) -> Resultado<i64> {
    let t = texto_nota.trim();
    if t.is_empty() {
        return Err(Erro::campo("texto", "pessoa.nota_vazia"));
    }
    if t.chars().count() > limite::NOTA {
        return Err(Erro::campo("texto", "geral.muito_longo"));
    }
    let pedido = evento::pedido(chave_pedido, &(pessoa_id, t, meio))?;
    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    pessoa_viva(&mut tx, pessoa_id)
        .await?
        .ok_or(Erro::NaoEncontrado)?;
    if let Some(id) = evento::ja_criado(&mut tx, tipo::PESSOA_NOTA, autor, &pedido).await? {
        return Ok(id);
    }
    let dados = evento::com_chave(dados_do_registro(t, meio), &pedido);
    let id = evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo::de_pessoa(tipo::PESSOA_NOTA, pessoa_id, dados),
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

fn dados_do_registro(texto: &str, meio: TipoRegistro) -> serde_json::Value {
    match meio {
        TipoRegistro::Nota => json!({ "texto": texto }),
        m => json!({ "texto": texto, "tipo": m.codigo() }),
    }
}

/// O meio de um evento `pessoa.nota` em SQL: sem `dados.tipo` (a nota, a antiga, a anonimizada) e' `nota`.
const MEIO_SQL: &str = "COALESCE(json_extract(dados, '$.tipo'), 'nota')";

// ------------------------------------------------------------------ duplicidade

/// Fichas vivas com o mesmo documento, telefone/WhatsApp (em qualquer grafia) ou e-mail; `excluir` = a propria
/// ficha, na edicao. Nome sozinho nunca entra: homonimo nao e' a mesma pessoa.
pub async fn parecidas(
    b: &Banco,
    documento_texto: &str,
    contatos: &[Contato],
    excluir: Option<i64>,
) -> Resultado<Vec<Parecida>> {
    let mut c = b.pool().acquire().await?;
    let doc = documento::normalizar(documento_texto);
    let pais = b.pais();
    let chaves: Vec<(String, TipoContato)> = contatos
        .iter()
        .filter_map(|x| {
            let k = match x.tipo {
                TipoContato::Telefone | TipoContato::Whatsapp => pais.telefone_chave(&x.valor),
                TipoContato::Email => pais.email_chave(&x.valor),
                TipoContato::Site | TipoContato::Rede => None,
            };
            k.map(|k| (k, x.tipo))
        })
        .collect();
    parecidas_em(&mut c, &doc, &chaves, excluir).await
}

/// As fichas vivas com o documento `doc` (ja' normalizado; vazio = nao procura) ou com uma das chaves de contato.
pub(crate) async fn parecidas_em(
    c: &mut SqliteConnection,
    doc: &str,
    chaves: &[(String, TipoContato)],
    excluir: Option<i64>,
) -> Resultado<Vec<Parecida>> {
    let mut achou = BTreeMap::new();
    if !doc.is_empty() {
        let linhas: Vec<(i64, String)> = sqlx::query_as(
            "SELECT id, nome FROM pessoa WHERE documento = ? AND documento <> '' AND id <> ? AND excluido_em IS NULL ORDER BY id",
        )
        .bind(doc)
        .bind(excluir.unwrap_or(0))
        .fetch_all(&mut *c)
        .await?;
        for (id, nome) in linhas {
            achou.insert(
                id,
                Parecida {
                    id,
                    nome,
                    motivo: "duplicidade.documento".into(),
                },
            );
        }
    }
    com_chaves(c, chaves, excluir, &mut achou).await?;
    Ok(achou.into_values().collect())
}

// ------------------------------------------------------------------ leitura

/// A ficha 360 numa ida. `agora` define o "hoje" de "dias sem contato" (no fuso da organizacao).
pub async fn ficha(b: &Banco, id: i64, visao: Visao, agora: OffsetDateTime) -> Resultado<Ficha> {
    let mut c = b.pool().acquire().await?;
    let p = pessoa_viva(&mut c, id).await?.ok_or(Erro::NaoEncontrado)?;
    let tipo_pessoa = p.tipo.clone();
    let contatos = contatos_de(&mut c, id)
        .await?
        .into_iter()
        .map(|x| ContatoGravado {
            id: x.id,
            tipo: TipoContato::do_codigo(&x.tipo).unwrap_or(TipoContato::Telefone),
            valor: x.valor,
            rotulo: x.rotulo,
            principal: x.principal == 1,
        })
        .collect();
    let vinculos_sql = if tipo_pessoa == "pj" {
        "SELECT v.pessoa_id, p.nome, v.cargo FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
         WHERE v.empresa_id = ? AND p.excluido_em IS NULL ORDER BY p.nome_busca, p.id"
    } else {
        "SELECT v.empresa_id, p.nome, v.cargo FROM vinculo v JOIN pessoa p ON p.id = v.empresa_id
         WHERE v.pessoa_id = ? AND p.excluido_em IS NULL ORDER BY p.nome_busca, p.id"
    };
    let vinculos = sqlx::query_as::<_, (i64, String, String)>(vinculos_sql)
        .bind(id)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(|(outra_id, outra_nome, cargo)| Vinculo {
            outra_id,
            outra_nome,
            cargo,
        })
        .collect();
    let responsavel_nome: String = match p.responsavel_id {
        Some(r) => sqlx::query_scalar("SELECT nome FROM usuario WHERE id = ?")
            .bind(r)
            .fetch_optional(&mut *c)
            .await?
            .unwrap_or_default(),
        None => String::new(),
    };
    let eventos = pagina_de_eventos(&mut c, id, None, None, None, 20).await?;
    let mut f = Ficha {
        contatos,
        enderecos: enderecos_de(&mut c, id).await?,
        tags: tags_de(&mut c, id).await?,
        vinculos,
        resumo: resumo(&mut c, id, b.fuso(), agora).await?,
        eventos: eventos.itens,
        eventos_proxima: eventos.proxima,
        campos: campo::da_ficha(&mut c, id, visao.ver_pii).await?,
        mascarado: false,
        responsavel_nome,
        pessoa: p.pessoa(),
    };
    if !visao.ver_pii {
        mascarar_ficha(&mut f);
    }
    Ok(f)
}

fn mascarar_ficha(f: &mut Ficha) {
    f.pessoa.documento = mascara::documento(&f.pessoa.documento);
    f.pessoa.nascimento = mascara::nascimento(&f.pessoa.nascimento);
    f.pessoa.observacao.clear();
    for c in &mut f.contatos {
        c.valor = mascara::contato(c.tipo, &c.valor);
    }
    for e in &mut f.enderecos {
        mascara::endereco(e);
    }
    for e in &mut f.eventos {
        mascara::evento(e);
    }
    if let Some(t) = &mut f.resumo.proxima_tarefa {
        mascara::tarefa(t);
    }
    f.mascarado = true;
}

/// Os ids cujos eventos sao da ficha `?1`: ela e as fichas que ela absorveu numa mescla valendo (em cadeia). O evento
/// nao muda de ficha (e' imutavel): quem junta a historia e' a leitura.
pub(crate) const IDS_DA_FICHA: &str = "(WITH RECURSIVE f(id) AS (SELECT ?1 UNION \
     SELECT m.saiu_id FROM mescla m JOIN f ON m.ficou_id = f.id WHERE m.desfeita_em IS NULL) SELECT id FROM f)";

async fn resumo(
    c: &mut SqliteConnection,
    id: i64,
    fuso: time::UtcOffset,
    agora: OffsetDateTime,
) -> Resultado<Resumo360> {
    // os tipos sao constantes do codigo: entram como literais, e o unico marcador e' o id
    let f = IDS_DA_FICHA;
    let sql = format!(
        "SELECT (SELECT COUNT(*) FROM evento WHERE pessoa_id IN {f}),
                (SELECT MAX(em) FROM evento WHERE pessoa_id IN {f} AND tipo IN ({})),
                (SELECT COUNT(*) FROM evento WHERE pessoa_id IN {f} AND tipo IN ({})),
                (SELECT COUNT(*) FROM evento WHERE pessoa_id IN {f} AND tipo IN ({})),
                (SELECT COUNT(*) FROM evento WHERE pessoa_id IN {f} AND tipo IN ({})),
                (SELECT COUNT(*) FROM evento WHERE pessoa_id IN {f} AND tipo IN ({}))",
        tipo::literais(tipo::CONTATO_REAL),
        tipo::literais(tipo::NOTAS),
        tipo::literais(tipo::MUDANCAS),
        tipo::literais(tipo::NEGOCIOS),
        tipo::literais(tipo::TAREFAS),
    );
    let r = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(&mut *c)
        .await?;
    let ultimo: Option<String> = r.get(1);
    let dias = ultimo
        .as_deref()
        .and_then(tempo::ler)
        .map(|u| (tempo::data_local(agora, fuso) - tempo::data_local(u, fuso)).whole_days());
    Ok(Resumo360 {
        eventos: r.get(0),
        ultimo_contato: ultimo,
        dias_sem_contato: dias,
        notas: r.get(2),
        mudancas: r.get(3),
        negocios: r.get(4),
        tarefas: r.get(5),
        proxima_tarefa: crate::tarefa::proxima_da_pessoa(c, id, agora, fuso).await?,
        registros: contagem_de_registros(c, id).await?,
    })
}

async fn contagem_de_registros(
    c: &mut SqliteConnection,
    id: i64,
) -> Resultado<Vec<ContagemRegistro>> {
    let sql = format!(
        "SELECT {MEIO_SQL}, COUNT(*) FROM evento WHERE pessoa_id IN {IDS_DA_FICHA} AND tipo = '{}' GROUP BY 1",
        tipo::PESSOA_NOTA
    );
    let linhas: Vec<(String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_all(c)
        .await?;
    // na ordem da tela; meio que o codigo nao conhece (gravado por versao futura) nao entra
    Ok(TipoRegistro::TODOS
        .into_iter()
        .filter_map(|m| {
            linhas
                .iter()
                .find(|(codigo, _)| codigo == m.codigo())
                .map(|(_, quantos)| ContagemRegistro {
                    tipo: m,
                    quantos: *quantos,
                })
        })
        .collect())
}

async fn pagina_de_eventos(
    c: &mut SqliteConnection,
    pessoa_id: i64,
    grupo: Option<GrupoEvento>,
    registro: Option<TipoRegistro>,
    antes_de: Option<i64>,
    limite: i64,
) -> Resultado<Pagina<Evento>> {
    let limite = limite.clamp(1, 200);
    let mut do_grupo = match grupo {
        Some(g) => format!("AND tipo IN ({})", tipo::literais(tipo::do_grupo(g))),
        None => String::new(),
    };
    // o meio e' constante do codigo (enum): entra como literal, como os tipos
    if let Some(m) = registro {
        do_grupo.push_str(&format!(
            " AND tipo = '{}' AND {MEIO_SQL} = '{}'",
            tipo::PESSOA_NOTA,
            m.codigo()
        ));
    }
    // marcadores todos numerados: misturar `?1` com `?` faz o filtro nao casar, sem erro
    let sql = format!(
        "SELECT {} FROM evento WHERE pessoa_id IN {IDS_DA_FICHA} AND (?2 IS NULL OR id < ?2) {do_grupo}
         ORDER BY id DESC LIMIT ?3",
        evento::COLUNAS
    );
    let mut linhas: Vec<evento::Linha> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(pessoa_id)
        .bind(antes_de)
        .bind(limite + 1)
        .fetch_all(c)
        .await?;
    let mais = linhas.len() as i64 > limite;
    linhas.truncate(limite as usize);
    let itens: Vec<Evento> = linhas.into_iter().map(evento::Linha::evento).collect();
    let proxima = if mais {
        itens.last().map(|e| e.id)
    } else {
        None
    };
    Ok(Pagina { itens, proxima })
}

/// A linha do tempo da pessoa, do mais novo para o mais antigo. `antes_de` = o cursor da pagina anterior. Vale
/// tambem para ficha excluida (a historia fica).
pub async fn eventos(
    b: &Banco,
    pessoa_id: i64,
    antes_de: Option<i64>,
    limite: i64,
) -> Resultado<Pagina<Evento>> {
    eventos_do_grupo(
        b,
        pessoa_id,
        None,
        antes_de,
        limite,
        Visao { ver_pii: true },
    )
    .await
}

/// Como [`eventos`], so' com os tipos do `grupo` (vazio = tudo), para quem pede: sem ver dado pessoal, o texto livre
/// dos eventos fica de fora ([`mascara::evento`]). O cursor anda dentro do grupo.
pub async fn eventos_do_grupo(
    b: &Banco,
    pessoa_id: i64,
    grupo: Option<GrupoEvento>,
    antes_de: Option<i64>,
    limite: i64,
    visao: Visao,
) -> Resultado<Pagina<Evento>> {
    eventos_filtrados(b, pessoa_id, grupo, None, antes_de, limite, visao).await
}

/// Como [`eventos_do_grupo`], e tambem so' os registros de um meio (`nota` = os sem meio). Meio com grupo sem notas
/// nao traz nada.
pub async fn eventos_filtrados(
    b: &Banco,
    pessoa_id: i64,
    grupo: Option<GrupoEvento>,
    registro: Option<TipoRegistro>,
    antes_de: Option<i64>,
    limite: i64,
    visao: Visao,
) -> Resultado<Pagina<Evento>> {
    let mut c = b.pool().acquire().await?;
    let mut p = pagina_de_eventos(&mut c, pessoa_id, grupo, registro, antes_de, limite).await?;
    if !visao.ver_pii {
        p.itens.iter_mut().for_each(mascara::evento);
    }
    Ok(p)
}

/// As etiquetas das fichas vivas, da mais usada para a menos (empate em ordem alfabetica), para o filtro da
/// lista e a sugestao da edicao.
pub async fn etiquetas(b: &Banco) -> Resultado<Vec<Etiqueta>> {
    let linhas: Vec<(String, i64)> = sqlx::query_as(
        "SELECT t.tag, COUNT(*) FROM pessoa_tag t JOIN pessoa p ON p.id = t.pessoa_id
         WHERE p.excluido_em IS NULL GROUP BY t.tag ORDER BY COUNT(*) DESC, t.tag",
    )
    .fetch_all(b.pool())
    .await?;
    Ok(linhas
        .into_iter()
        .map(|(nome, pessoas)| Etiqueta { nome, pessoas })
        .collect())
}

/// A lista de pessoas vivas, das mais novas para as mais antigas, com filtro e cursor. `agora` define o "hoje" de
/// "dias sem contato" (no fuso da organizacao), como na ficha. Sem usuario: o segmento pessoal nao se encontra e
/// "minhas pessoas" nao pega ninguem (ver [`listar_de`]).
pub async fn listar(
    b: &Banco,
    busca: &BuscaPessoas,
    visao: Visao,
    agora: OffsetDateTime,
) -> Resultado<Pagina<PessoaResumo>> {
    listar_de(b, busca, &segmento::Quem::leitor(visao), agora).await
}

/// A lista de [`listar`] para quem pede: o segmento (`segmento_id`) roda com a permissao e a mascara dele.
pub async fn listar_de(
    b: &Banco,
    busca: &BuscaPessoas,
    quem: &segmento::Quem,
    agora: OffsetDateTime,
) -> Resultado<Pagina<PessoaResumo>> {
    let visao = quem.visao;
    let limite = if busca.limite <= 0 {
        50
    } else {
        busca.limite.min(200)
    };
    let mut c = b.pool().acquire().await?;
    let (mut onde, mut binds) = onde_da_lista(&mut c, b, busca, quem, agora).await?;
    let colunas = campo::colunas_da_lista(&mut c, &busca.colunas).await?;
    if let Some(a) = busca.antes_de {
        onde.push("p.id < ?".into());
        binds.push(Valor::Inteiro(a));
    }
    let ultimo_contato = sql_ultimo_contato();
    let sql = format!(
        "SELECT p.id, p.tipo, p.nome, p.fantasia, p.estagio, p.responsavel_id, p.atualizado_em,
            COALESCE((SELECT c.valor FROM pessoa_contato c WHERE c.pessoa_id = p.id
                      AND c.tipo IN ('telefone', 'whatsapp') ORDER BY c.principal DESC, c.id LIMIT 1), ''),
            COALESCE((SELECT c.valor FROM pessoa_contato c WHERE c.pessoa_id = p.id AND c.tipo = 'email'
                      ORDER BY c.principal DESC, c.id LIMIT 1), ''),
            COALESCE((SELECT group_concat(t.tag, char(31)) FROM pessoa_tag t WHERE t.pessoa_id = p.id), ''),
            {ultimo_contato}, p.exemplo
         FROM pessoa p WHERE {} ORDER BY p.id DESC LIMIT ?",
        onde.join(" AND ")
    );
    let hoje = tempo::data_local(agora, b.fuso());
    let linhas = com_binds(sqlx::query(sqlx::AssertSqlSafe(sql)), binds)
        .bind(limite + 1)
        .fetch_all(&mut *c)
        .await?;
    let mais = linhas.len() as i64 > limite;
    let mut itens: Vec<PessoaResumo> = linhas
        .into_iter()
        .take(limite as usize)
        .map(|r| {
            let tags_txt: String = r.get(9);
            let mut tags: Vec<String> = tags_txt
                .split('\u{1f}')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            tags.sort();
            let ultimo_contato: Option<String> = r.get(10);
            let dias_sem_contato = dias_sem_contato(ultimo_contato.as_deref(), hoje, b.fuso());
            PessoaResumo {
                ultimo_contato,
                dias_sem_contato,
                id: r.get(0),
                tipo: TipoPessoa::do_codigo(&r.get::<String, _>(1)).unwrap_or_default(),
                nome: r.get(2),
                fantasia: r.get(3),
                estagio: Estagio::do_codigo(&r.get::<String, _>(4)).unwrap_or_default(),
                responsavel_id: r.get(5),
                atualizado_em: r.get(6),
                telefone: r.get(7),
                email: r.get(8),
                tags,
                campos: Vec::new(),
                exemplo: r.get::<i64, _>(11) != 0,
            }
        })
        .collect();
    let ids: Vec<i64> = itens.iter().map(|p| p.id).collect();
    let mut valores = campo::das_pessoas(&mut c, &colunas, &ids, visao.ver_pii).await?;
    for p in &mut itens {
        p.campos = valores.remove(&p.id).unwrap_or_default();
    }
    if !visao.ver_pii {
        for p in &mut itens {
            p.telefone = mascara::telefone(&p.telefone);
            p.email = mascara::email(&p.email);
        }
    }
    let proxima = if mais {
        itens.last().map(|p| p.id)
    } else {
        None
    };
    Ok(Pagina { itens, proxima })
}

/// O ultimo contato real da ficha `p` (com o das fichas que se juntaram a ela, em cadeia), como subconsulta: a mesma
/// conta de [`IDS_DA_FICHA`], sem marcador (nao se mistura com os `?` de quem usa). Os tipos de contato real sao
/// constantes do codigo, nunca texto de quem pede: entram como literais.
pub(crate) fn sql_ultimo_contato() -> String {
    let contato_real = tipo::literais(tipo::CONTATO_REAL);
    format!(
        "(SELECT MAX(e.em) FROM evento e WHERE e.tipo IN ({contato_real}) AND e.pessoa_id IN
            (WITH RECURSIVE f(id) AS (SELECT p.id UNION
                SELECT m.saiu_id FROM mescla m JOIN f ON m.ficou_id = f.id WHERE m.desfeita_em IS NULL)
             SELECT id FROM f))"
    )
}

/// Dias desde o ultimo contato real, nas datas do fuso; `None` = nunca houve.
pub(crate) fn dias_sem_contato(ultimo: Option<&str>, hoje: Date, fuso: UtcOffset) -> Option<i64> {
    ultimo
        .and_then(tempo::ler)
        .map(|u| (hoje - tempo::data_local(u, fuso)).whole_days())
}

/// Quantas pessoas vivas o filtro da lista pega (sem cursor nem limite), como [`listar`] as filtraria.
pub async fn contar(
    b: &Banco,
    busca: &BuscaPessoas,
    visao: Visao,
    agora: OffsetDateTime,
) -> Resultado<i64> {
    contar_de(b, busca, &segmento::Quem::leitor(visao), agora).await
}

/// A contagem de [`contar`] para quem pede (o segmento roda com a permissao e a mascara dele).
pub async fn contar_de(
    b: &Banco,
    busca: &BuscaPessoas,
    quem: &segmento::Quem,
    agora: OffsetDateTime,
) -> Resultado<i64> {
    let mut c = b.pool().acquire().await?;
    contar_da_lista(&mut c, b, busca, quem, agora).await
}

/// As fichas que o filtro da lista pega (sem cursor nem limite), da mais nova para a mais antiga, ate' `maximo`
/// (`maximo + 1` linhas dizem que passou). E' a selecao do lote: o MESMO filtro da lista, na conexao de quem chama.
pub(crate) async fn ids_da_lista(
    c: &mut SqliteConnection,
    b: &Banco,
    busca: &BuscaPessoas,
    quem: &segmento::Quem,
    agora: OffsetDateTime,
    maximo: i64,
) -> Resultado<Vec<i64>> {
    let (onde, binds) = onde_da_lista(&mut *c, b, busca, quem, agora).await?;
    let sql = format!(
        "SELECT p.id FROM pessoa p WHERE {} ORDER BY p.id DESC LIMIT ?",
        onde.join(" AND ")
    );
    let linhas = com_binds(sqlx::query(sqlx::AssertSqlSafe(sql)), binds)
        .bind(maximo + 1)
        .fetch_all(&mut *c)
        .await?;
    Ok(linhas.into_iter().map(|r| r.get(0)).collect())
}

/// Quantas fichas o filtro da lista pega (sem cursor nem limite).
pub(crate) async fn contar_da_lista(
    c: &mut SqliteConnection,
    b: &Banco,
    busca: &BuscaPessoas,
    quem: &segmento::Quem,
    agora: OffsetDateTime,
) -> Resultado<i64> {
    let (onde, binds) = onde_da_lista(&mut *c, b, busca, quem, agora).await?;
    let sql = format!("SELECT COUNT(*) FROM pessoa p WHERE {}", onde.join(" AND "));
    Ok(com_binds(sqlx::query(sqlx::AssertSqlSafe(sql)), binds)
        .fetch_one(&mut *c)
        .await?
        .get(0))
}

fn com_binds<'q>(
    mut q: sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments>,
    binds: Vec<Valor>,
) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments> {
    for v in binds {
        q = match v {
            Valor::Texto(s) => q.bind(s),
            Valor::Inteiro(i) => q.bind(i),
            Valor::Real(n) => q.bind(n),
        };
    }
    q
}

/// O telefone, e-mail ou documento inteiro que o texto da busca e', se for um: a busca por ele diz de quem e' o numero, ate'
/// para quem ve os contatos mascarados. Sai na forma de comparar: o mesmo numero em outra grafia e' o mesmo valor. So' o
/// documento que confere os digitos conta: outro nenhuma ficha tem, e um nome comprido nao e' documento. O documento vem antes
/// do telefone: dois CPFs diferentes podem lembrar o mesmo telefone, e seriam contados como um.
pub fn dado_inteiro(b: &Banco, texto: &str) -> Option<String> {
    let t = texto.trim();
    let pais = b.pais();
    Some(documento::normalizar(t))
        .filter(|d| documento::classificar(d).is_some())
        .or_else(|| pais.telefone_chave(t))
        .or_else(|| pais.email_chave(t))
}

/// O WHERE da lista (texto, estagio, etiqueta, tipo, responsavel, campo e segmento), sem o cursor.
async fn onde_da_lista(
    c: &mut SqliteConnection,
    b: &Banco,
    busca: &BuscaPessoas,
    quem: &segmento::Quem,
    agora: OffsetDateTime,
) -> Resultado<(Vec<String>, Vec<Valor>)> {
    let visao = quem.visao;
    let mut onde = vec!["p.excluido_em IS NULL".to_string()];
    let mut binds: Vec<Valor> = Vec::new();
    let t = busca.texto.trim();
    if !t.is_empty() {
        // palavra por palavra, como a busca do topo: quem nao acha "maria silva" aqui cadastra a Maria da Silva de novo
        let palavras = texto::palavras_do_like(t);
        let nome = vec!["p.nome_busca LIKE ? ESCAPE char(92)"; palavras.len()].join(" AND ");
        let mut ou = vec![format!("({nome})")];
        binds.extend(palavras.iter().map(|p| Valor::Texto(format!("%{p}%"))));
        let doc = documento::normalizar(t);
        if doc.len() >= 11 {
            ou.push("p.documento = ?".into());
            binds.push(Valor::Texto(doc));
        }
        let pais = b.pais();
        for chave in [pais.telefone_chave(t), pais.email_chave(t)]
            .into_iter()
            .flatten()
        {
            ou.push(
                "EXISTS (SELECT 1 FROM pessoa_contato c WHERE c.pessoa_id = p.id AND c.chave = ?)"
                    .into(),
            );
            binds.push(Valor::Texto(chave));
        }
        onde.push(format!("({})", ou.join(" OR ")));
    }
    if let Some(e) = busca.estagio {
        onde.push("p.estagio = ?".into());
        binds.push(Valor::Texto(e.codigo().into()));
    }
    if let Some(tag) = &busca.tag {
        onde.push(
            "EXISTS (SELECT 1 FROM pessoa_tag t WHERE t.pessoa_id = p.id AND t.tag = ?)".into(),
        );
        binds.push(Valor::Texto(etiqueta_limpa(tag)));
    }
    if let Some(tp) = busca.tipo {
        onde.push("p.tipo = ?".into());
        binds.push(Valor::Texto(tp.codigo().into()));
    }
    if let Some(r) = busca.responsavel_id {
        onde.push("p.responsavel_id = ?".into());
        binds.push(Valor::Inteiro(r));
    }
    if let Some((sql, valores)) = campo::filtro_da_lista(&mut *c, busca, visao.ver_pii).await? {
        onde.push(sql);
        binds.extend(valores.into_iter().map(Valor::do_filtro));
    }
    if let Some(id) = busca.segmento_id {
        let (sql, valores) = segmento::filtro(&mut *c, b.fuso(), id, quem, agora).await?;
        onde.push(sql);
        binds.extend(valores.into_iter().map(Valor::do_filtro));
    }
    let (de, ate) = tempo::intervalo_de_dias(
        ("criada_de", &busca.criada_de),
        ("criada_ate", &busca.criada_ate),
        ("pessoa.data_invalida", "pessoa.periodo_invertido"),
        b.fuso(),
    )?;
    if let Some(de) = de {
        onde.push("p.criado_em >= ?".into());
        binds.push(Valor::Texto(de));
    }
    if let Some(ate) = ate {
        onde.push("p.criado_em < ?".into());
        binds.push(Valor::Texto(ate));
    }
    if let Some(o) = &busca.origem {
        onde.push("p.origem = ?".into());
        binds.push(Valor::Texto(o.clone()));
    }
    if let Some(f) = busca.contato {
        onde.push(format!("p.estagio IN ({ACOMPANHADAS})"));
        let ultimo = sql_ultimo_contato();
        match f.dias() {
            None => onde.push(format!("{ultimo} IS NULL")),
            Some((minimo, maximo)) => {
                // `d` dias sem contato = ultimo contato no dia local `hoje - d`: a faixa vira dois instantes
                let hoje = tempo::data_local(agora, b.fuso());
                if let Some(maximo) = maximo {
                    onde.push(format!("{ultimo} >= ?"));
                    binds.push(Valor::Texto(tempo::inicio_do_dia(
                        hoje - Duration::days(maximo),
                        b.fuso(),
                    )));
                }
                // sem teto ("mais de 90"), o piso abaixo ja' deixa de fora quem nunca teve contato (NULL < ? e' falso)
                if minimo > i64::MIN {
                    onde.push(format!("{ultimo} < ?"));
                    binds.push(Valor::Texto(tempo::inicio_do_dia(
                        hoje - Duration::days(minimo - 1),
                        b.fuso(),
                    )));
                }
            }
        }
    }
    Ok((onde, binds))
}

/// Os estagios de quem se acompanha (os que contam em "dias sem contato" no painel).
pub(crate) const ACOMPANHADAS: &str = "'interessado', 'em_negociacao', 'cliente'";

enum Valor {
    Texto(String),
    Inteiro(i64),
    Real(f64),
}

impl Valor {
    fn do_filtro(v: campo::Filtro) -> Self {
        match v {
            campo::Filtro::Texto(s) => Valor::Texto(s),
            campo::Filtro::Inteiro(i) => Valor::Inteiro(i),
            campo::Filtro::Numero(n) => Valor::Real(n),
        }
    }
}

/// A semelhanca minima (0 a 1) para avisar nome parecido.
pub const NOME_PARECIDO: f64 = 0.92;

/// Quantas fichas o aviso de nome parecido le' por vez (le' todas, lote a lote).
const LOTE_DE_NOMES: i64 = 5000;

/// As fichas vivas de nome parecido pelo som (ate' 5, a mais parecida primeiro): so' AVISO (`duplicidade.nome`),
/// nunca duplicidade. Nome de uma palavra so' nao se compara.
pub async fn nomes_parecidos(
    b: &Banco,
    nome: &str,
    excluir: Option<i64>,
) -> Resultado<Vec<Parecida>> {
    let mut c = b.pool().acquire().await?;
    nomes_parecidos_em(&mut c, nome, excluir).await
}

/// O mesmo que [`nomes_parecidos`], na conexao de quem chama.
pub(crate) async fn nomes_parecidos_em(
    c: &mut SqliteConnection,
    nome: &str,
    excluir: Option<i64>,
) -> Resultado<Vec<Parecida>> {
    if texto::fonetica(nome).len() < 2 {
        return Ok(Vec::new());
    }
    // todas as fichas vivas, em lotes (a memoria fica num lote so'): um teto aqui esconderia, calado, as antigas
    let mut achadas: Vec<(f64, i64, String)> = Vec::new();
    let mut antes = i64::MAX;
    loop {
        let linhas: Vec<(i64, String)> = sqlx::query_as(
            "SELECT id, nome FROM pessoa WHERE excluido_em IS NULL AND id <> ?1 AND id < ?2
             ORDER BY id DESC LIMIT ?3",
        )
        .bind(excluir.unwrap_or(0))
        .bind(antes)
        .bind(LOTE_DE_NOMES)
        .fetch_all(&mut *c)
        .await?;
        let Some(&(ultimo, _)) = linhas.last() else {
            break;
        };
        antes = ultimo;
        achadas.extend(
            linhas
                .into_iter()
                .map(|(id, n)| (texto::semelhanca_de_nomes(nome, &n), id, n))
                .filter(|(s, _, _)| *s >= NOME_PARECIDO),
        );
    }
    achadas.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    Ok(achadas
        .into_iter()
        .take(5)
        .map(|(_, id, nome)| Parecida {
            id,
            nome,
            motivo: "duplicidade.nome".into(),
        })
        .collect())
}
