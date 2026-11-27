// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Finalidades, termos e consentimentos (LGPD arts. 7, 8 e 37).
//!
//! A finalidade e' o "para que" o dado e' usado, com a base legal e o registro da operacao. O termo e' o texto que a
//! pessoa le antes de consentir, com versao. O consentimento e' so' de insercao: conceder e revogar sao registros, e
//! o estado de agora e' o registro mais novo.

use serde::{Deserialize, Serialize};

/// Gera `TODOS`, `codigo` e `do_codigo` de um enum de codigos.
macro_rules! codigos {
    ($tipo:ident { $($v:ident => $c:literal),+ $(,)? }) => {
        impl $tipo {
            /// Todos, na ordem da tela.
            pub const TODOS: &'static [$tipo] = &[$($tipo::$v),+];

            /// O codigo gravado no banco e usado na API.
            pub fn codigo(self) -> &'static str {
                match self {
                    $($tipo::$v => $c),+
                }
            }

            /// O inverso de `codigo`.
            pub fn do_codigo(codigo: &str) -> Option<Self> {
                Self::TODOS.iter().copied().find(|v| v.codigo() == codigo)
            }
        }
    };
}

/// A base legal do tratamento (LGPD art. 7, incisos I a X).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum BaseLegal {
    /// I - consentimento do titular.
    #[default]
    Consentimento,
    /// II - cumprimento de obrigacao legal ou regulatoria.
    ObrigacaoLegal,
    /// III - execucao de politica publica (administracao publica).
    PoliticaPublica,
    /// IV - estudo por orgao de pesquisa.
    Pesquisa,
    /// V - execucao de contrato ou de procedimentos preliminares a pedido do titular.
    Contrato,
    /// VI - exercicio regular de direitos em processo.
    ExercicioDeDireitos,
    /// VII - protecao da vida ou da incolumidade fisica.
    ProtecaoDaVida,
    /// VIII - tutela da saude, por profissional de saude.
    TutelaDaSaude,
    /// IX - interesse legitimo do controlador ou de terceiro.
    InteresseLegitimo,
    /// X - protecao do credito.
    ProtecaoDoCredito,
}

codigos!(BaseLegal {
    Consentimento => "consentimento",
    ObrigacaoLegal => "obrigacao_legal",
    PoliticaPublica => "politica_publica",
    Pesquisa => "pesquisa",
    Contrato => "contrato",
    ExercicioDeDireitos => "exercicio_de_direitos",
    ProtecaoDaVida => "protecao_da_vida",
    TutelaDaSaude => "tutela_da_saude",
    InteresseLegitimo => "interesse_legitimo",
    ProtecaoDoCredito => "protecao_do_credito",
});

/// Por onde a pessoa consentiu ou revogou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Canal {
    /// Formulario publico (so' pela entrada).
    Formulario,
    /// Outro sistema (so' pela entrada).
    Integracao,
    /// Em pessoa, no balcao.
    #[default]
    Presencial,
    /// Por telefone.
    Telefone,
    /// Por e-mail.
    Email,
    /// Por WhatsApp.
    Whatsapp,
}

codigos!(Canal {
    Formulario => "formulario",
    Integracao => "integracao",
    Presencial => "presencial",
    Telefone => "telefone",
    Email => "email",
    Whatsapp => "whatsapp",
});

impl Canal {
    /// Os canais que a equipe registra na ficha (formulario e integracao chegam so' pela entrada).
    pub const DA_EQUIPE: &'static [Canal] = &[
        Canal::Presencial,
        Canal::Telefone,
        Canal::Email,
        Canal::Whatsapp,
    ];
}

/// Conceder ou revogar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Acao {
    /// A pessoa consentiu.
    #[default]
    Concede,
    /// A pessoa revogou (ou recusou).
    Revoga,
}

codigos!(Acao {
    Concede => "concede",
    Revoga => "revoga",
});

/// Por que revogou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MotivoRevogacao {
    /// A pessoa pediu.
    #[default]
    PedidoDoTitular,
    /// Pediu para sair da lista (descadastro de uma mensagem).
    Descadastro,
    /// Reclamou do contato.
    Reclamacao,
    /// Outro motivo.
    Outro,
}

codigos!(MotivoRevogacao {
    PedidoDoTitular => "pedido_do_titular",
    Descadastro => "descadastro",
    Reclamacao => "reclamacao",
    Outro => "outro",
});

/// Em que pe' esta o consentimento de uma pessoa numa finalidade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EstadoConsentimento {
    /// Nunca consentiu: nao pode.
    #[default]
    Nunca,
    /// Consentiu e vale.
    Concedido,
    /// Revogou ou recusou: nao pode.
    Revogado,
    /// Consentiu, mas o termo mudou a finalidade depois: precisa consentir de novo antes de usar.
    Renovar,
}

codigos!(EstadoConsentimento {
    Nunca => "nunca",
    Concedido => "concedido",
    Revogado => "revogado",
    Renovar => "renovar",
});

impl EstadoConsentimento {
    /// So' o consentimento que vale autoriza o uso.
    pub fn autoriza(self) -> bool {
        self == EstadoConsentimento::Concedido
    }
}

/// Uma versao do texto de uma finalidade. Nunca muda depois de publicada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Termo {
    /// Id.
    pub id: i64,
    /// A finalidade.
    pub finalidade_id: i64,
    /// Versao (1, 2, ...).
    pub versao: i64,
    /// O texto que a pessoa le.
    pub texto: String,
    /// Esta versao muda a finalidade: quem consentiu numa versao anterior precisa consentir de novo.
    pub pede_renovar: bool,
    /// Quando foi publicada (UTC).
    pub publicado_em: String,
    /// Quem publicou (vazio = o sistema).
    pub publicado_por: String,
    /// SHA-256 do texto (Unicode NFC, fim de linha `\n`), em hexadecimal: confere que o texto e' o mesmo fora daqui.
    pub impressao: String,
}

/// Uma finalidade e o registro da operacao (LGPD art. 37).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Finalidade {
    /// Id.
    pub id: i64,
    /// `atendimento` ou `marketing` nas que vem com a instalacao; vazio nas criadas pela organizacao.
    pub sistema: Option<String>,
    /// Nome.
    pub nome: String,
    /// Para que o dado e' usado.
    pub descricao: String,
    /// Quais dados.
    pub dados: String,
    /// Base legal.
    pub base_legal: BaseLegal,
    /// Por quanto tempo o dado fica.
    pub retencao: String,
    /// Quem acessa.
    pub acesso: String,
    /// Com quem se compartilha (hospedagem, envio de e-mail).
    pub compartilhamento: String,
    /// Em uso.
    pub ativo: bool,
    /// A base legal nao muda (o marketing e' sempre por consentimento: os formularios pedem por ele).
    pub base_fixa: bool,
    /// O texto vigente (a versao mais nova), quando ha'.
    pub termo: Option<Termo>,
    /// Revisao.
    pub rev: i64,
}

/// Finalidade nova.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovaFinalidade {
    /// Nome.
    pub nome: String,
    /// Para que o dado e' usado.
    pub descricao: String,
    /// Quais dados.
    pub dados: String,
    /// Base legal.
    pub base_legal: BaseLegal,
    /// Por quanto tempo o dado fica.
    pub retencao: String,
    /// Quem acessa.
    pub acesso: String,
    /// Com quem se compartilha.
    pub compartilhamento: String,
}

/// Mudanca de uma finalidade.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct AlteraFinalidade {
    /// Nome.
    pub nome: String,
    /// Para que o dado e' usado.
    pub descricao: String,
    /// Quais dados.
    pub dados: String,
    /// Base legal.
    pub base_legal: BaseLegal,
    /// Por quanto tempo o dado fica.
    pub retencao: String,
    /// Quem acessa.
    pub acesso: String,
    /// Com quem se compartilha.
    pub compartilhamento: String,
    /// Em uso.
    pub ativo: bool,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// Versao nova do texto de uma finalidade.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovoTermo {
    /// O texto.
    pub texto: String,
    /// A mudanca altera a finalidade: quem consentiu antes precisa consentir de novo.
    pub pede_renovar: bool,
    /// A versao vigente que a tela mostrava (0 = nenhuma): se outra pessoa publicou no meio, e' conflito.
    pub versao_atual: i64,
}

/// Um registro de consentimento (conceder ou revogar).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Registro {
    /// Id.
    pub id: i64,
    /// A finalidade.
    pub finalidade_id: i64,
    /// O nome dela.
    pub finalidade_nome: String,
    /// Conceder ou revogar.
    pub acao: Acao,
    /// Por onde.
    pub canal: Canal,
    /// Por que revogou.
    pub motivo: Option<MotivoRevogacao>,
    /// A versao do termo que a pessoa viu (no conceder).
    pub termo_versao: Option<i64>,
    /// O envio de onde veio, quando veio pela entrada.
    pub entrada_id: Option<i64>,
    /// Quando (UTC).
    pub em: String,
    /// Quem registrou (vazio = o sistema).
    pub usuario_nome: String,
}

/// O consentimento de uma pessoa numa finalidade, para o cartao da ficha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CartaoConsentimento {
    /// A finalidade.
    pub finalidade_id: i64,
    /// O nome dela.
    pub nome: String,
    /// Para que.
    pub descricao: String,
    /// O estado de agora.
    pub estado: EstadoConsentimento,
    /// O registro que decide o estado (o mais novo).
    pub ultimo: Option<Registro>,
    /// O texto vigente, para ler a pessoa antes de registrar.
    pub termo: Option<Termo>,
}

/// Os consentimentos de uma pessoa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ConsentimentosDaPessoa {
    /// Um cartao por finalidade ativa que depende de consentimento.
    pub cartoes: Vec<CartaoConsentimento>,
    /// Todos os registros, do mais novo ao mais velho.
    pub historico: Vec<Registro>,
}

/// Registro novo pela ficha.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovoConsentimento {
    /// A finalidade.
    pub finalidade_id: i64,
    /// Conceder ou revogar.
    pub acao: Acao,
    /// Por onde (presencial, telefone, e-mail, WhatsApp).
    pub canal: Canal,
    /// No conceder: o termo que a pessoa ouviu ou leu (tem de ser o vigente).
    pub termo_id: Option<i64>,
    /// No revogar: por que.
    pub motivo: Option<MotivoRevogacao>,
}
