// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O servidor de e-mail (SMTP) que manda os avisos: a configuracao e as regras que nao dependem da rede.
//!
//! O nucleo decide e a borda (`crm360-saida`) so' conversa com o servidor. Regras:
//! * nasce DESLIGADO; quem liga, preenche e testa e' o administrador;
//! * a conexao e' sempre cifrada: desde o inicio (porta 465) ou STARTTLS obrigatorio (porta 587). Nao existe opcao
//!   em claro nem "cifra se der": servidor que nao oferece a cifra e' recusado antes de receber usuario e senha;
//! * a senha do servidor so' entra: a tela recebe `senha_definida`; ausente no pedido mantem, vazia apaga. Mudou o
//!   servidor, a gravada nao segue: outro administrador a receberia no servidor dele, pelo Testar. A trilha diz o
//!   que aconteceu com ela (trocada, mantida, apagada), nunca o valor;
//! * todo texto que vira cabecalho passa por [`linha`] (nada de quebra de linha nem caractere de controle: ninguem
//!   acrescenta destinatario pelo nome do remetente) e todo e-mail sai com [`message_id`] proprio;
//! * o resultado da conversa e' um codigo de [`codigo::RESULTADOS`], por etapa (conectar, cifrar, entrar, enviar),
//!   nunca o texto cru do servidor.

use std::net::IpAddr;

use crm360_tipos::email::{ConfigEmail, SalvaEmail, Seguranca};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqliteConnection;

use crate::banco::Banco;
use crate::configuracao;
use crate::erro::{Erro, Problema, Resultado};
use crate::evento::{self, Autor, Novo};
use crate::mensagens::{self, Idioma};
use crate::tempo;

/// Tipos de evento.
pub mod tipo {
    use crate::mensagens::Codigo;

    /// A configuracao do servidor de e-mail mudou (trilha); `dados`: `ligado`, `servidor`, `porta`, `seguranca`,
    /// `remetente`, `autenticacao` e `senha` (`trocada`, `mantida`, `apagada` ou `nenhuma`), nunca a senha.
    pub const CONFIGURADO: Codigo = "email.configurado";
}

/// Os codigos do servidor de e-mail.
pub mod codigo {
    use crate::mensagens::Codigo;

    /// Servidor que nao e' um nome nem um numero.
    pub const SERVIDOR_INVALIDO: Codigo = "email.servidor_invalido";
    /// Hora do resumo fora de 0 a 23.
    pub const HORA_INVALIDA: Codigo = "email.hora_invalida";
    /// Endereco do sistema que nao e' http/https.
    pub const ENDERECO_INVALIDO: Codigo = "email.endereco_invalido";
    /// Porta fora de 1 a 65535.
    pub const PORTA_INVALIDA: Codigo = "email.porta_invalida";
    /// Remetente que nao e' um e-mail.
    pub const REMETENTE_INVALIDO: Codigo = "email.remetente_invalido";
    /// O e-mail de teste vai para quem pediu, e quem pediu nao tem e-mail.
    pub const USUARIO_SEM_EMAIL: Codigo = "email.usuario_sem_email";
    /// O servidor mudou e a senha nao veio: a gravada era do outro.
    pub const SENHA_DE_OUTRO_SERVIDOR: Codigo = "email.senha_de_outro_servidor";
    /// Testar sem servidor preenchido.
    pub const SEM_SERVIDOR: Codigo = "email.sem_servidor";
    /// O servidor foi aberto sem a rede de saida.
    pub const SEM_REDE: Codigo = "email.sem_rede";

    /// Conectou, cifrou e entrou.
    pub const OK: Codigo = "email.ok";
    /// O servidor aceitou o e-mail.
    pub const ENVIADO: Codigo = "email.enviado";
    /// O servidor recusou o usuario e a senha (ou pede login e nao ha').
    pub const AUTH: Codigo = "email.auth";
    /// O servidor nao tem nenhum jeito de entrar que o programa saiba usar.
    pub const AUTH_SEM_METODO: Codigo = "email.auth_sem_metodo";
    /// A cifra nao fechou (certificado vencido, de outro nome, nao confiavel).
    pub const TLS: Codigo = "email.tls";
    /// Escolhido STARTTLS e o servidor nao oferece.
    pub const SEM_STARTTLS: Codigo = "email.sem_starttls";
    /// O servidor recusou o envio (remetente ou destinatario).
    pub const RECUSADO: Codigo = "email.recusado";
    /// O servidor pediu para tentar mais tarde.
    pub const TEMPORARIO: Codigo = "email.temporario";
    /// Nao conectou (servidor fora do ar, porta fechada).
    pub const CONEXAO: Codigo = "email.conexao";
    /// Demorou demais.
    pub const TEMPO_ESGOTADO: Codigo = "email.tempo_esgotado";
    /// O nome do servidor nao foi encontrado.
    pub const NOME_NAO_RESOLVE: Codigo = "email.nome_nao_resolve";
    /// O servidor aponta para um lugar que nao recebe conexao deste programa.
    pub const REDE_PROIBIDA: Codigo = "email.rede_proibida";
    /// A conversa saiu do combinado (resposta que nao se entende).
    pub const PROTOCOLO: Codigo = "email.protocolo";

    /// Todo resultado possivel da conversa com o servidor.
    pub const RESULTADOS: &[Codigo] = &[
        OK,
        ENVIADO,
        AUTH,
        AUTH_SEM_METODO,
        TLS,
        SEM_STARTTLS,
        RECUSADO,
        TEMPORARIO,
        CONEXAO,
        TEMPO_ESGOTADO,
        NOME_NAO_RESOLVE,
        REDE_PROIBIDA,
        PROTOCOLO,
    ];
}

/// Chave da configuracao.
const CHAVE_CONFIG: &str = "email_saida";

/// Maior nome do remetente.
pub const NOME_MAX: usize = 80;
/// Maior usuario do servidor.
pub const USUARIO_MAX: usize = 254;
/// Maior senha do servidor.
pub const SENHA_MAX: usize = 1024;
/// Maior assunto.
pub const ASSUNTO_MAX: usize = 200;
/// O dominio do Message-ID quando o remetente nao tem um (nao deveria acontecer: o remetente e' conferido).
const DOMINIO_RESERVA: &str = "gaiacrm360.invalid";

/// O que fica gravado (com a senha). Campo que falta no gravado (configuracao de antes dele) vale o padrao.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Gravada {
    ligado: bool,
    servidor: String,
    porta: u16,
    seguranca: Seguranca,
    usuario: String,
    senha: String,
    remetente: String,
    nome_remetente: String,
    hora_resumo: u8,
    endereco: String,
}

impl Default for Gravada {
    fn default() -> Self {
        let c = ConfigEmail::default();
        Self {
            ligado: c.ligado,
            servidor: c.servidor,
            porta: c.porta,
            seguranca: c.seguranca,
            usuario: c.usuario,
            senha: String::new(),
            remetente: c.remetente,
            nome_remetente: c.nome_remetente,
            hora_resumo: c.hora_resumo,
            endereco: c.endereco,
        }
    }
}

impl Gravada {
    fn padrao() -> Self {
        Self::default()
    }

    fn para_tela(&self, rev: i64) -> ConfigEmail {
        ConfigEmail {
            ligado: self.ligado,
            servidor: self.servidor.clone(),
            porta: self.porta,
            seguranca: self.seguranca,
            usuario: self.usuario.clone(),
            senha_definida: !self.senha.is_empty(),
            remetente: self.remetente.clone(),
            nome_remetente: self.nome_remetente.clone(),
            hora_resumo: self.hora_resumo,
            endereco: self.endereco.clone(),
            rev,
        }
    }
}

/// O endereco do sistema como fica gravado: `http://` ou `https://`, sem espaco, sem usuario/senha (`@`), sem a
/// barra final; `None` se nao for isso.
fn endereco_normalizado(texto: &str) -> Option<String> {
    let t = texto.trim().trim_end_matches('/');
    let resto = t
        .strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))?;
    let ok = !resto.is_empty()
        && t.len() <= 200
        && !t
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '@');
    ok.then(|| t.to_string())
}

/// O servidor inteiro, com a senha, para a borda conversar com ele. O `Debug` nao mostra a senha.
#[derive(Clone, PartialEq, Eq)]
pub struct ServidorEmail {
    /// Ligado.
    pub ligado: bool,
    /// O nome ou o numero do servidor.
    pub servidor: String,
    /// A porta.
    pub porta: u16,
    /// A cifra.
    pub seguranca: Seguranca,
    /// O usuario (vazio = sem login).
    pub usuario: String,
    /// A senha (vazia = sem login).
    pub senha: String,
    /// O remetente.
    pub remetente: String,
    /// O nome do remetente.
    pub nome_remetente: String,
}

impl std::fmt::Debug for ServidorEmail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServidorEmail")
            .field("ligado", &self.ligado)
            .field("servidor", &self.servidor)
            .field("porta", &self.porta)
            .field("seguranca", &self.seguranca)
            .field("usuario", &self.usuario)
            .field("senha_definida", &!self.senha.is_empty())
            .field("remetente", &self.remetente)
            .finish_non_exhaustive()
    }
}

impl ServidorEmail {
    /// Pede login (usuario e senha).
    pub fn com_login(&self) -> bool {
        !self.usuario.is_empty() && !self.senha.is_empty()
    }
}

async fn gravada(c: &mut SqliteConnection) -> Resultado<Gravada> {
    Ok(configuracao::ler(c, CHAVE_CONFIG)
        .await?
        .unwrap_or_else(Gravada::padrao))
}

/// A configuracao como a tela mostra (a padrao, desligada, se ninguem mudou).
pub async fn config(b: &Banco) -> Resultado<ConfigEmail> {
    let mut c = b.pool().acquire().await?;
    let (g, rev) = configuracao::ler_com_rev::<Gravada>(b, &mut c, CHAVE_CONFIG).await?;
    Ok(g.unwrap_or_else(Gravada::padrao).para_tela(rev))
}

/// O servidor com a senha, para a borda.
pub async fn servidor(b: &Banco) -> Resultado<ServidorEmail> {
    let g = gravada(&mut *b.pool().acquire().await?).await?;
    Ok(ServidorEmail {
        ligado: g.ligado,
        servidor: g.servidor,
        porta: g.porta,
        seguranca: g.seguranca,
        usuario: g.usuario,
        senha: g.senha,
        remetente: g.remetente,
        nome_remetente: g.nome_remetente,
    })
}

/// Um texto que vira linha de cabecalho: todo caractere de controle (inclusive quebra de linha) vira espaco (os
/// separadores de linha do Unicode ja' sao espaco para a juncao), espacos seguidos viram um, sem espaco nas pontas,
/// ate' `max` caracteres (o cortado termina em reticencias).
pub fn linha(texto: &str, max: usize) -> String {
    let trocado: String = texto
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let junto = trocado.split_whitespace().collect::<Vec<_>>().join(" ");
    if junto.chars().count() <= max {
        return junto;
    }
    let cabe: String = junto.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cabe.trim_end())
}

/// Um Message-ID novo: `<32 hexadecimais aleatorios@dominio do remetente>`.
pub fn message_id(remetente: &str) -> Resultado<String> {
    let mut b = [0u8; 16];
    crate::acaso::encher(&mut b)?;
    let dominio = remetente
        .rsplit_once('@')
        .map(|(_, d)| d)
        .filter(|d| !d.is_empty())
        .unwrap_or(DOMINIO_RESERVA);
    Ok(format!("<{}@{dominio}>", crate::acaso::hex(&b)))
}

/// O servidor como fica gravado: nome em minuscula (sem o ponto final) ou o numero; `None` se nao for nenhum dos
/// dois (com esquema, porta, espaco, arroba, rotulo vazio, tamanho fora do DNS).
fn servidor_normalizado(texto: &str) -> Option<String> {
    let s = texto.trim().to_ascii_lowercase();
    let sem_colchete = s
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .unwrap_or(&s);
    if let Ok(ip) = sem_colchete.parse::<IpAddr>() {
        return Some(ip.to_string());
    }
    let nome = s.strip_suffix('.').unwrap_or(&s);
    let rotulo_ok = |r: &str| {
        (1..=63).contains(&r.len())
            && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !r.starts_with('-')
            && !r.ends_with('-')
    };
    (nome.len() <= 253 && nome.split('.').all(rotulo_ok)).then(|| nome.to_string())
}

/// O que aconteceu com a senha, para a trilha.
fn destino_da_senha(pedido: Option<&str>, tinha: bool) -> &'static str {
    match pedido {
        Some("") if tinha => "apagada",
        Some("") => "nenhuma",
        Some(_) => "trocada",
        None if tinha => "mantida",
        None => "nenhuma",
    }
}

/// Grava a configuracao, com o registro na trilha. Ligado pede servidor e remetente; usuario e senha andam juntos.
pub async fn salvar_config(b: &Banco, s: &SalvaEmail, autor: &Autor) -> Resultado<ConfigEmail> {
    let mut problemas = Vec::new();
    let servidor = if s.servidor.trim().is_empty() {
        if s.ligado {
            problemas.push(Problema::novo("servidor", "geral.obrigatorio"));
        }
        String::new()
    } else {
        servidor_normalizado(&s.servidor).unwrap_or_else(|| {
            problemas.push(Problema::novo("servidor", codigo::SERVIDOR_INVALIDO));
            String::new()
        })
    };
    if s.porta == 0 {
        problemas.push(Problema::novo("porta", codigo::PORTA_INVALIDA));
    }
    let usuario = linha(&s.usuario, usize::MAX);
    if usuario.chars().count() > USUARIO_MAX {
        problemas.push(Problema::novo("usuario", "geral.muito_longo"));
    }
    if s.senha
        .as_deref()
        .is_some_and(|x| x.chars().count() > SENHA_MAX)
    {
        problemas.push(Problema::novo("senha", "geral.muito_longo"));
    }
    let remetente = if s.remetente.trim().is_empty() {
        if s.ligado {
            problemas.push(Problema::novo("remetente", "geral.obrigatorio"));
        }
        String::new()
    } else {
        b.pais().email_chave(&s.remetente).unwrap_or_else(|| {
            problemas.push(Problema::novo("remetente", codigo::REMETENTE_INVALIDO));
            String::new()
        })
    };
    let nome_remetente = linha(&s.nome_remetente, usize::MAX);
    if nome_remetente.chars().count() > NOME_MAX {
        problemas.push(Problema::novo("nome_remetente", "geral.muito_longo"));
    }
    if s.hora_resumo > 23 {
        problemas.push(Problema::novo("hora_resumo", codigo::HORA_INVALIDA));
    }
    let endereco = if s.endereco.trim().is_empty() {
        String::new()
    } else {
        endereco_normalizado(&s.endereco).unwrap_or_else(|| {
            problemas.push(Problema::novo("endereco", codigo::ENDERECO_INVALIDO));
            String::new()
        })
    };

    let em = tempo::agora_texto();
    let mut tx = b.pool().begin_with("BEGIN IMMEDIATE").await?;
    let antes = match gravada(&mut tx).await {
        // a gravada nao se le, mas a senha veio de novo: gravar por cima e' o conserto
        Err(Erro::Conflito(configuracao::ILEGIVEL)) if s.senha.is_some() => Gravada::padrao(),
        outro => outro?,
    };
    let senha = match s.senha.as_deref() {
        Some(nova) => nova.to_string(),
        None => antes.senha.clone(),
    };
    if s.senha.is_none()
        && !antes.senha.is_empty()
        && servidor != antes.servidor
        && !problemas.iter().any(|p| p.campo == "servidor")
    {
        problemas.push(Problema::novo("senha", codigo::SENHA_DE_OUTRO_SERVIDOR));
    }
    if !usuario.is_empty() && senha.is_empty() {
        problemas.push(Problema::novo("senha", "geral.obrigatorio"));
    }
    if usuario.is_empty() && !senha.is_empty() {
        problemas.push(Problema::novo("usuario", "geral.obrigatorio"));
    }
    if !problemas.is_empty() {
        return Err(Erro::Campos(problemas));
    }
    let nova = Gravada {
        ligado: s.ligado,
        servidor,
        porta: s.porta,
        seguranca: s.seguranca,
        usuario,
        senha,
        remetente,
        nome_remetente,
        hora_resumo: s.hora_resumo,
        endereco,
    };
    configuracao::conferir_rev::<Gravada>(b, &mut tx, CHAVE_CONFIG, s.rev, |_| true).await?;
    let rev = configuracao::gravar(b, &mut tx, CHAVE_CONFIG, &nova, &em, autor.usuario_id).await?;
    evento::registrar(
        &mut tx,
        autor,
        &em,
        Novo {
            tipo: tipo::CONFIGURADO,
            pessoa_id: None,
            alvo: "",
            alvo_id: None,
            dados: json!({
                "ligado": nova.ligado,
                "servidor": nova.servidor,
                "porta": nova.porta,
                "seguranca": nova.seguranca.codigo(),
                "remetente": nova.remetente,
                "hora_resumo": nova.hora_resumo,
                "endereco": nova.endereco,
                "autenticacao": !nova.usuario.is_empty(),
                "senha": destino_da_senha(s.senha.as_deref(), !antes.senha.is_empty()),
            }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(nova.para_tela(rev))
}

/// Um e-mail a montar: o assunto e o texto (so' texto simples).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mensagem {
    /// O assunto (ja' em [`linha`]).
    pub assunto: String,
    /// O texto.
    pub texto: String,
}

/// O e-mail de teste: diz que o servidor esta configurado; nao leva dado de cliente.
pub fn mensagem_de_teste(nome_de_quem_pediu: &str) -> Mensagem {
    Mensagem {
        assunto: linha(
            mensagens::texto("email.teste_assunto", Idioma::PtBr),
            ASSUNTO_MAX,
        ),
        texto: mensagens::texto("email.teste_texto", Idioma::PtBr)
            .replace("{nome}", &linha(nome_de_quem_pediu, 120)),
    }
}

/// Para quem vai o e-mail de teste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destino {
    /// O e-mail.
    pub email: String,
    /// O nome.
    pub nome: String,
}

/// O e-mail de teste vai para quem pediu; sem e-mail no cadastro, recusa.
pub async fn destino_do_teste(b: &Banco, usuario_id: i64) -> Resultado<Destino> {
    let l: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT nome, email FROM usuario WHERE id = ?")
            .bind(usuario_id)
            .fetch_optional(b.pool())
            .await?;
    let (nome, email) = l.ok_or(Erro::NaoEncontrado)?;
    let email = email
        .filter(|e| !e.is_empty())
        .ok_or(Erro::Conflito(codigo::USUARIO_SEM_EMAIL))?;
    Ok(Destino { email, nome })
}
