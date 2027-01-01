// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A API HTTP do gaiacrm360, em `/api/v1`.
//!
//! Este crate so' traduz: le o pedido, confere a sessao, chama o nucleo e escreve a resposta. Regra nenhuma mora
//! aqui. Todo erro sai no formato unico `{"erro": {"codigo", "mensagem", "id"}}`, com o mesmo `id` no cabecalho
//! `x-request-id` e no registro do servidor; erro interno nunca mostra o detalhe a quem pediu.
//!
//! A descricao OpenAPI sai do proprio codigo das rotas ([`descricao`]), entao rota sem descricao nao compila no
//! roteador.

use std::sync::Arc;

use axum::Router;
use crm360_core::backup::Agenda;
use crm360_core::banco::Banco;
use utoipa::openapi::security::{ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;

mod borda;
mod caminho;
mod erro;
mod face;
pub mod formulario;
mod limite;
mod logado;
mod rotas;

pub use borda::CABECALHO_ID;
pub use face::{tipo_do_arquivo, Arquivo};
pub use logado::{COOKIE_SESSAO, COOKIE_SESSAO_SEGURO};

/// O que toda rota recebe.
#[derive(Clone)]
pub struct Estado {
    pub(crate) banco: Banco,
    pub(crate) config: Arc<Config>,
    pub(crate) limite_de_entrada: Arc<limite::Janela>,
    pub(crate) limite_de_envio: Arc<limite::Janela>,
    pub(crate) limite_de_formulario: Arc<limite::Janela>,
    pub(crate) face: &'static [Arquivo],
    /// A rotina de backup do servidor; sem ela, as rotas de backup respondem `backup.sem_pasta`.
    pub(crate) backup: Option<Arc<Agenda>>,
    pub(crate) intervalo_backup_horas: u32,
    /// O envio dos avisos para outro sistema; sem ele, o Testar responde `saida.sem_rede` (a conferencia do endereco
    /// funciona igual).
    pub(crate) saida: Option<Arc<crm360_saida::Saida>>,
    /// A consulta de CNPJ e CEP; sem ela, consultar e Testar respondem `consulta.sem_rede` e a tela de cadastro nao
    /// mostra o botao.
    pub(crate) consulta: Option<Arc<crm360_saida::consulta::Consulta>>,
    /// O envio de e-mail; sem ele, Testar e o e-mail de teste respondem `email.sem_rede` (a configuracao grava
    /// igual).
    pub(crate) email: Option<Arc<crm360_saida::email::Email>>,
    /// O uso pela rede que esta valendo (o executavel abriu o ouvinte HTTPS); sem ele, a rede nao esta em uso.
    pub(crate) rede: Option<Arc<RedeEmUso>>,
    pub(crate) limite_de_consulta: Arc<limite::Janela<i64>>,
    pub(crate) buscas_inteiras: Arc<limite::Distintos>,
}

/// Documentos, telefones e e-mails inteiros, diferentes, que cada usuario que ve o dado mascarado procura por hora. Atende
/// quem confere um cadastro e outro; quem testa numeros em serie para descobrir o que a mascara esconde para aqui.
pub const BUSCAS_INTEIRAS_POR_HORA: usize = 60;

/// Consultas de CNPJ e CEP por usuario por minuto (a memoria local conta tambem): folga para quem cadastra, segura
/// quem tenta varrer numeros e fazer o servico publico bloquear este servidor.
pub const CONSULTAS_POR_MINUTO: usize = 20;

/// Envios do formulario publico por endereco IP por hora (conta toda tentativa, ate' a recusada).
pub const FORMULARIOS_POR_HORA: usize = 20;

/// Envios de fora (webhook) por endereco IP por minuto. Folgado para a integracao que manda em rajada; segura quem
/// testa chaves ou enche a fila.
pub const ENVIOS_POR_MINUTO: usize = 120;

/// O uso pela rede que esta valendo agora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedeEmUso {
    /// A porta do ouvinte HTTPS.
    pub porta: u16,
    /// Os enderecos para a equipe abrir.
    pub enderecos: Vec<String>,
}

/// Configuracao da borda.
#[derive(Debug, Clone)]
pub struct Config {
    /// Cookie so' por HTTPS (`Secure`). Desligado so' para uso local em `http://127.0.0.1`.
    pub cookie_seguro: bool,
    /// Tentativas de entrada por endereco IP por minuto (alem do bloqueio da conta).
    pub entradas_por_minuto: usize,
    /// O cabecalho em que o proxy deste computador escreve o endereco do cliente. `None` = a regra automatica, que
    /// serve ao tunel da Cloudflare e ao nginx com `X-Forwarded-For`.
    pub cabecalho_do_proxy: Option<axum::http::HeaderName>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cookie_seguro: true,
            entradas_por_minuto: 10,
            cabecalho_do_proxy: None,
        }
    }
}

impl Estado {
    /// Junta o banco e a configuracao.
    pub fn novo(banco: Banco, config: Config) -> Self {
        let por_minuto = config.entradas_por_minuto;
        Self {
            banco,
            config: Arc::new(config),
            limite_de_entrada: Arc::new(limite::Janela::nova(
                por_minuto,
                std::time::Duration::from_secs(60),
            )),
            limite_de_envio: Arc::new(limite::Janela::nova(
                ENVIOS_POR_MINUTO,
                std::time::Duration::from_secs(60),
            )),
            limite_de_formulario: Arc::new(limite::Janela::nova(
                FORMULARIOS_POR_HORA,
                std::time::Duration::from_secs(3600),
            )),
            face: &[],
            backup: None,
            intervalo_backup_horas: 0,
            saida: None,
            consulta: None,
            email: None,
            rede: None,
            buscas_inteiras: Arc::new(limite::Distintos::novo(
                BUSCAS_INTEIRAS_POR_HORA,
                std::time::Duration::from_secs(3600),
            )),
            limite_de_consulta: Arc::new(limite::Janela::nova(
                CONSULTAS_POR_MINUTO,
                std::time::Duration::from_secs(60),
            )),
        }
    }

    /// Serve tambem a interface, fora de `/api`. Sem ela, o que nao e' `/api` e' 404.
    pub fn com_face(mut self, face: &'static [Arquivo]) -> Self {
        self.face = face;
        self
    }

    /// Liga as rotas de backup a rotina do servidor (a mesma que roda sozinha a cada `intervalo_horas`).
    pub fn com_backup(mut self, agenda: Arc<Agenda>, intervalo_horas: u32) -> Self {
        self.backup = Some(agenda);
        self.intervalo_backup_horas = intervalo_horas;
        self
    }

    /// Liga o envio dos avisos (o mesmo que a rotina do servidor usa).
    pub fn com_saida(mut self, saida: Arc<crm360_saida::Saida>) -> Self {
        self.saida = Some(saida);
        self
    }

    /// Liga a consulta de CNPJ e CEP.
    pub fn com_consulta(mut self, consulta: Arc<crm360_saida::consulta::Consulta>) -> Self {
        self.consulta = Some(consulta);
        self
    }

    /// O uso pela rede esta valendo (o executavel abriu o ouvinte HTTPS na porta).
    pub fn com_rede(mut self, rede: RedeEmUso) -> Self {
        self.rede = Some(Arc::new(rede));
        self
    }

    /// O mesmo estado com outro cookie: o ouvinte HTTPS da rede manda o cookie com `Secure`; o do proprio computador
    /// (http em 127.0.0.1), sem.
    pub fn com_cookie_seguro(mut self, seguro: bool) -> Self {
        let mut c = (*self.config).clone();
        c.cookie_seguro = seguro;
        self.config = Arc::new(c);
        self
    }

    /// Liga o envio de e-mail.
    pub fn com_email(mut self, email: Arc<crm360_saida::email::Email>) -> Self {
        self.email = Some(email);
        self
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "gaiacrm360",
        description = "API do gaiacrm360. Todo erro vem como {\"erro\": {\"codigo\", \"mensagem\", \"id\"}}; o \
                       id e' o mesmo do cabecalho x-request-id. O PUT leva o corpo inteiro: o campo que falta volta em \
                       geral.obrigatorio com o nome dele, em vez de apagar o gravado.",
        license(name = "MPL-2.0", identifier = "MPL-2.0")
    ),
    servers((url = "/api/v1")),
    modifiers(&Seguranca),
    tags(
        (name = "sessao", description = "Entrar, sair e a propria conta"),
        (name = "pessoas", description = "Pessoas, empresas e a ficha 360"),
        (name = "negocios", description = "Funis, etapas, motivos de perda, quadro e negocios"),
        (name = "tarefas", description = "Tarefas, a tela Hoje e reprogramar em lote"),
        (name = "painel", description = "Painel: funil, resultado, tarefas e pessoas num periodo, comparado com o anterior"),
        (name = "busca", description = "Busca global: pessoas, negocios e tarefas de uma vez"),
        (name = "entradas", description = "Fila de entrada (formulario, outro sistema), triagem e canais"),
        (name = "importacao", description = "Importacao de planilha (simular, importar, desfazer) e exportacao"),
        (name = "usuarios", description = "Usuarios e perfis"),
        (name = "trilha", description = "Trilha de auditoria"),
        (name = "backup", description = "Backups do banco: lista, fazer agora e quantos guardar"),
        (name = "consentimento", description = "Finalidades, base legal, texto do consentimento e o consentimento da pessoa"),
        (name = "titular", description = "Pedidos do titular com prazo, exportacao de tudo da pessoa e anonimizacao"),
        (name = "incidente", description = "Livro de incidentes de seguranca, prazos, comunicado a ANPD e dados do controlador"),
        (name = "saida", description = "Avisos para outro sistema (webhook de saida): destinos, Testar, tentativas e reenvio"),
        (name = "consulta", description = "Consulta de CNPJ e CEP num servico publico: consultar, ligar, escolher os servicos e Testar"),
        (name = "email", description = "Servidor de e-mail (SMTP) dos avisos: configurar, Testar conexao e e-mail de teste"),
        (name = "rede", description = "Uso pela equipe a partir de outros computadores da rede: ligar, porta, enderecos e a autoridade desta instalacao"),
        (name = "sistema", description = "Saude e catalogo de mensagens")
    )
)]
struct Documento;

struct Seguranca;

impl Modify for Seguranca {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        let c = api.components.get_or_insert_with(Default::default);
        c.add_security_scheme(
            "cookie",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(COOKIE_SESSAO_SEGURO))),
        );
        c.add_security_scheme(
            "token",
            SecurityScheme::Http(HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build()),
        );
    }
}

fn montar() -> (Router<Estado>, utoipa::openapi::OpenApi) {
    OpenApiRouter::with_openapi(Documento::openapi())
        .merge(rotas::sistema::rotas())
        .merge(rotas::sessao::rotas())
        .merge(rotas::pessoas::rotas())
        .merge(rotas::anexos::rotas())
        .merge(rotas::campos::rotas())
        .merge(rotas::mensagens::rotas())
        .merge(rotas::negocios::rotas())
        .merge(rotas::segmentos::rotas())
        .merge(rotas::lote::rotas())
        .merge(rotas::tarefas::rotas())
        .merge(rotas::painel::rotas())
        .merge(rotas::busca::rotas())
        .merge(rotas::entradas::rotas())
        .merge(rotas::importacao::rotas())
        .merge(rotas::mescla::rotas())
        .merge(rotas::usuarios::rotas())
        .merge(rotas::passos::rotas())
        .merge(rotas::trilha::rotas())
        .merge(rotas::backup::rotas())
        .merge(rotas::consentimento::rotas())
        .merge(rotas::titular::rotas())
        .merge(rotas::incidente::rotas())
        .merge(rotas::saidas::rotas())
        .merge(rotas::consulta::rotas())
        .merge(rotas::email::rotas())
        .merge(rotas::rede::rotas())
        .merge(rotas::fuso::rotas())
        .split_for_parts()
}

/// O roteador inteiro, ja' com o prefixo `/api/v1`, a interface (se o estado tiver uma) e a borda (id do pedido,
/// cabecalhos de seguranca).
pub fn roteador(estado: Estado) -> Router {
    let (api, _) = montar();
    let api = api.route(
        "/openapi.json",
        axum::routing::get(|| async { axum::Json(descricao()) }),
    );
    Router::new()
        .nest("/api/v1", api)
        .route(
            "/f/{chave}",
            axum::routing::get(formulario::mostrar).post(formulario::receber),
        )
        .fallback(borda::nao_encontrado)
        .layer(axum::middleware::from_fn(borda::borda))
        .with_state(estado)
}

/// A descricao OpenAPI 3.1 da API.
pub fn descricao() -> utoipa::openapi::OpenApi {
    montar().1
}
