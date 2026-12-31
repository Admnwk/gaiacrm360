// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O servidor de e-mail (SMTP) que manda os avisos: o administrador preenche, liga, testa a conexao e manda um
//! e-mail de teste para si mesmo. A senha so' entra: a resposta diz se ha' uma gravada.

use axum::extract::State;
use axum::Json;
use crm360_core::aviso_email;
use crm360_core::email::{self, codigo};
use crm360_core::erro::Erro;
use crm360_tipos::acesso::Permissao;
use crm360_tipos::email::{
    AvisoEmail, ConfigEmail, PreferenciaAvisos, SalvaEmail, SalvaPreferenciaAvisos, TesteEmail,
};
use crm360_tipos::erro::Envelope;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::erro::{CorpoInteiro, Res};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(config_do_email, salvar_config_do_email))
        .routes(routes!(testar_email))
        .routes(routes!(enviar_email_de_teste))
        .routes(routes!(avisos_recentes))
        .routes(routes!(meus_avisos, salvar_meus_avisos))
}

fn envio(e: &Estado) -> Result<&crm360_saida::email::Email, Erro> {
    e.email.as_deref().ok_or(Erro::Conflito(codigo::SEM_REDE))
}

/// O servidor com a senha, ja' conferido: sem servidor ou sem remetente nao ha' o que testar.
async fn preenchido(e: &Estado) -> Result<email::ServidorEmail, Erro> {
    let s = email::servidor(&e.banco).await?;
    if s.servidor.is_empty() || s.remetente.is_empty() {
        return Err(Erro::Conflito(codigo::SEM_SERVIDOR));
    }
    Ok(s)
}

/// A configuracao do servidor de e-mail (sem a senha).
#[utoipa::path(get, path = "/email/config", tag = "email",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ConfigEmail), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn config_do_email(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<ConfigEmail>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    Ok(Json(email::config(&e.banco).await?))
}

/// Grava a configuracao. `senha` ausente mantem a gravada; vazia apaga.
#[utoipa::path(put, path = "/email/config", tag = "email", request_body = SalvaEmail,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ConfigEmail), (status = 409, body = Envelope), (status = 422, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn salvar_config_do_email(
    State(e): State<Estado>,
    Logado(s): Logado,
    CorpoInteiro(c): CorpoInteiro<SalvaEmail>,
) -> Res<Json<ConfigEmail>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    Ok(Json(email::salvar_config(&e.banco, &c, &s.autor()).await?))
}

/// O botao Testar conexao: conecta, cifra e entra no servidor gravado (ligado ou nao), sem enviar nada. Falha do
/// servidor vem com 200 e `ok: false`, com o codigo do que deu errado.
#[utoipa::path(post, path = "/email/testar", tag = "email",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = TesteEmail), (status = 409, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn testar_email(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<TesteEmail>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    let env = envio(&e)?;
    let servidor = preenchido(&e).await?;
    Ok(Json(env.testar(&servidor).await))
}

/// Manda um e-mail de teste para quem clicou (o e-mail do cadastro dele), pelo servidor gravado (ligado ou nao).
#[utoipa::path(post, path = "/email/teste", tag = "email",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = TesteEmail), (status = 409, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn enviar_email_de_teste(
    State(e): State<Estado>,
    Logado(s): Logado,
) -> Res<Json<TesteEmail>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    let env = envio(&e)?;
    let servidor = preenchido(&e).await?;
    let usuario_id = s.autor().usuario_id.ok_or(Erro::SemPermissao)?;
    let destino = email::destino_do_teste(&e.banco, usuario_id).await?;
    let m = email::mensagem_de_teste(&destino.nome);
    let mut r = env.enviar(&servidor, &destino, &m).await;
    r.para = destino.email;
    Ok(Json(r))
}

/// Quantos avisos a lista do administrador mostra.
const AVISOS_NA_LISTA: i64 = 50;

/// Os ultimos avisos por e-mail (tipo, para quem, estado, tentativas, codigo), do mais novo para o mais antigo. Sem
/// o texto: ele e' montado no envio e nao se guarda.
#[utoipa::path(get, path = "/email/avisos", tag = "email",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<AvisoEmail>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn avisos_recentes(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Vec<AvisoEmail>>> {
    s.exigir(Permissao::IntegracaoGerir)?;
    Ok(Json(aviso_email::listar(&e.banco, AVISOS_NA_LISTA).await?))
}

fn eu_id(s: &crm360_core::sessao::Sessao) -> Result<i64, Erro> {
    s.autor().usuario_id.ok_or(Erro::SemPermissao)
}

/// Os avisos por e-mail de quem esta logado (o de entradas so' para quem tria a fila).
#[utoipa::path(get, path = "/eu/avisos", tag = "email",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = PreferenciaAvisos), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn meus_avisos(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<PreferenciaAvisos>> {
    s.exigir_senha_propria()?;
    Ok(Json(aviso_email::preferencia(&e.banco, eu_id(&s)?).await?))
}

/// Liga ou desliga os proprios avisos por e-mail.
#[utoipa::path(put, path = "/eu/avisos", tag = "email", request_body = SalvaPreferenciaAvisos,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = PreferenciaAvisos), (status = 422, body = Envelope), (status = 401, body = Envelope),
        (status = 403, body = Envelope)))]
async fn salvar_meus_avisos(
    State(e): State<Estado>,
    Logado(s): Logado,
    CorpoInteiro(p): CorpoInteiro<SalvaPreferenciaAvisos>,
) -> Res<Json<PreferenciaAvisos>> {
    s.exigir_senha_propria()?;
    Ok(Json(
        aviso_email::salvar_preferencia(&e.banco, eu_id(&s)?, &p).await?,
    ))
}
