// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Livro de incidentes de seguranca (LGPD art. 48; regulamento de comunicacao de incidente da ANPD, Res. CD/ANPD
//! 15/2024): o registro de TODO incidente, comunicado ou nao, com a avaliacao do risco, as comunicacoes e os prazos.

use serde::{Deserialize, Serialize};

/// Natureza dos dados afetados (art. 3 XV do regulamento).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Natureza {
    /// Dados pessoais gerais.
    #[default]
    Gerais,
    /// Ha' dado pessoal sensivel (LGPD art. 5 II).
    Sensiveis,
}

codigos!(Natureza {
    Gerais => "gerais",
    Sensiveis => "sensiveis",
});

/// Categoria de dado afetado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Categoria {
    /// Nome e dados de identificacao.
    #[default]
    Identificacao,
    /// CPF, CNPJ ou outro documento.
    Documento,
    /// Telefone, WhatsApp, e-mail.
    Contato,
    /// Endereco.
    Endereco,
    /// Data de nascimento.
    Nascimento,
    /// Valores de negocio, dados financeiros.
    Financeiro,
    /// Login, senha, sessao.
    Autenticacao,
    /// Historico de atendimento: notas, tarefas, mensagens.
    Relacionamento,
    /// Outra (descrita nas circunstancias).
    Outra,
}

codigos!(Categoria {
    Identificacao => "identificacao",
    Documento => "documento",
    Contato => "contato",
    Endereco => "endereco",
    Nascimento => "nascimento",
    Financeiro => "financeiro",
    Autenticacao => "autenticacao",
    Relacionamento => "relacionamento",
    Outra => "outra",
});

/// Os criterios do art. 5 do regulamento: com o efeito significativo sobre direitos, basta UM para o incidente ter de
/// ser comunicado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Criterio {
    /// I - dados pessoais sensiveis.
    #[default]
    Sensiveis,
    /// II - dados de criancas, de adolescentes ou de idosos.
    Vulneraveis,
    /// III - dados financeiros.
    Financeiros,
    /// IV - dados de autenticacao em sistemas.
    Autenticacao,
    /// V - dados protegidos por sigilo legal, judicial ou profissional.
    Sigilo,
    /// VI - dados em larga escala.
    LargaEscala,
}

codigos!(Criterio {
    Sensiveis => "sensiveis",
    Vulneraveis => "vulneraveis",
    Financeiros => "financeiros",
    Autenticacao => "autenticacao",
    Sigilo => "sigilo",
    LargaEscala => "larga_escala",
});

/// Por onde os titulares foram avisados (art. 9 pars. 2 e 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Meio {
    /// Telefone.
    Telefone,
    /// E-mail.
    #[default]
    Email,
    /// Mensagem eletronica (WhatsApp, SMS).
    Mensagem,
    /// Carta.
    Carta,
    /// Pagina na internet (comunicacao ampla, por no minimo 3 meses).
    Site,
    /// Aplicativo.
    Aplicativo,
    /// Redes sociais.
    RedesSociais,
    /// Canal de atendimento.
    Atendimento,
}

codigos!(Meio {
    Telefone => "telefone",
    Email => "email",
    Mensagem => "mensagem",
    Carta => "carta",
    Site => "site",
    Aplicativo => "aplicativo",
    RedesSociais => "redes_sociais",
    Atendimento => "atendimento",
});

/// Os tipos de passo do livro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoPasso {
    /// Avaliacao do incidente e do risco (a mais nova vale; as anteriores ficam).
    #[default]
    Avaliacao,
    /// Comunicado a ANPD.
    ComunicadoAnpd,
    /// Comunicado aos titulares.
    ComunicadoTitulares,
    /// Declaracao a ANPD de que os titulares foram avisados (art. 9 par. 4).
    DeclaracaoTitulares,
    /// Complemento do comunicado a ANPD (art. 6 par. 3).
    ComplementoAnpd,
    /// Decisao de nao comunicar, com o motivo (art. 10 par. 1 VIII).
    SemComunicacao,
    /// Incidente encerrado.
    Encerrado,
}

codigos!(TipoPasso {
    Avaliacao => "avaliacao",
    ComunicadoAnpd => "comunicado_anpd",
    ComunicadoTitulares => "comunicado_titulares",
    DeclaracaoTitulares => "declaracao_titulares",
    ComplementoAnpd => "complemento_anpd",
    SemComunicacao => "sem_comunicacao",
    Encerrado => "encerrado",
});

/// O que ainda falta no incidente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Pendencia {
    /// Avaliar o incidente e o risco.
    #[default]
    Avaliar,
    /// Comunicar a ANPD.
    ComunicarAnpd,
    /// Comunicar os titulares.
    ComunicarTitulares,
    /// Declarar a ANPD que os titulares foram avisados.
    Declarar,
    /// Registrar por que nao foi comunicado.
    Justificar,
    /// Nada falta: encerrar.
    Encerrar,
}

codigos!(Pendencia {
    Avaliar => "avaliar",
    ComunicarAnpd => "comunicar_anpd",
    ComunicarTitulares => "comunicar_titulares",
    Declarar => "declarar",
    Justificar => "justificar",
    Encerrar => "encerrar",
});

/// Em que pe' esta o incidente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EstadoIncidente {
    /// Em andamento.
    #[default]
    Aberto,
    /// Encerrado (o registro continua guardado).
    Encerrado,
}

codigos!(EstadoIncidente {
    Aberto => "aberto",
    Encerrado => "encerrado",
});

/// Os dados da organizacao que entram na comunicacao (art. 6 par. 2 VIII e IX) e o calendario dos prazos.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ConfigIncidente {
    /// Razao social (ou nome) do controlador.
    pub controlador: String,
    /// CNPJ ou CPF do controlador.
    pub documento: String,
    /// A organizacao se declara agente de tratamento de pequeno porte: os prazos contam em dobro. Vale para os
    /// incidentes registrados depois da mudanca; cada incidente guarda o que estava declarado no dia.
    pub pequeno_porte: bool,
    /// O encarregado (ou quem representa o controlador).
    pub encarregado: String,
    /// O contato do encarregado (e-mail ou telefone).
    pub contato_encarregado: String,
    /// Feriados locais (AAAA-MM-DD), alem dos nacionais, que o calculo ja' conhece.
    pub feriados: Vec<String>,
    /// A revisao que a tela carregou (de `GET`). Se outra pessoa salvou no meio, a gravacao e' recusada (409).
    pub rev: i64,
}

/// Registrar um incidente.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct NovoIncidente {
    /// Um nome curto para achar o incidente na lista (sem nome nem documento de titular).
    pub titulo: String,
    /// O dia em que a organizacao soube que o incidente afetou dados pessoais (AAAA-MM-DD). Os prazos contam dele.
    pub conhecido_em: String,
    /// O dia em que aconteceu, se ja' se sabe (AAAA-MM-DD; vazio = nao se sabe).
    pub ocorrido_em: String,
    /// Um texto novo a cada pedido (ate' 64 caracteres). Repetir o pedido com o mesmo texto, porque a resposta se
    /// perdeu, devolve o que ja' foi feito em vez de fazer de novo. Vazio = sem essa protecao.
    pub chave_pedido: String,
}

/// A avaliacao do incidente e do risco (art. 6 par. 2 e art. 10 par. 1).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Avaliacao {
    /// O que aconteceu e em que circunstancias.
    pub circunstancias: String,
    /// A causa principal, se ja' se sabe.
    pub causa: String,
    /// Natureza dos dados.
    pub natureza: Natureza,
    /// Categorias dos dados afetados.
    pub categorias: Vec<Categoria>,
    /// Titulares afetados (estimativa, se ainda nao se sabe ao certo).
    pub titulares: i64,
    /// Destes, criancas.
    pub criancas: i64,
    /// Destes, adolescentes.
    pub adolescentes: i64,
    /// Destes, idosos.
    pub idosos: i64,
    /// Total de titulares tratados nas atividades afetadas (0 = nao informado).
    pub total_tratados: i64,
    /// Medidas de seguranca que ja' havia antes do incidente.
    pub medidas_antes: String,
    /// Medidas tomadas ou a tomar para reverter ou mitigar os efeitos.
    pub medidas_depois: String,
    /// Os riscos e os possiveis danos aos titulares.
    pub riscos: String,
    /// O operador envolvido, se houver.
    pub operador: String,
    /// O incidente pode afetar significativamente interesses e direitos dos titulares (art. 5 par. 1).
    pub afeta_direitos: bool,
    /// Os criterios do art. 5 presentes.
    pub criterios: Vec<Criterio>,
}

/// O comunicado a ANPD.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ComunicadoAnpd {
    /// O dia do envio (AAAA-MM-DD).
    pub em: String,
    /// O numero do protocolo ou do processo.
    pub protocolo: String,
    /// O que foi informado (resumo ou o texto enviado).
    pub conteudo: String,
    /// Por que passou do prazo (obrigatorio quando passou).
    pub motivo_demora: String,
}

/// O comunicado aos titulares.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ComunicadoTitulares {
    /// O dia do envio (AAAA-MM-DD).
    pub em: String,
    /// Os meios usados.
    pub meios: Vec<Meio>,
    /// Foi direto a cada titular (art. 9 par. 1 II); `false` = divulgacao ampla (par. 3).
    pub individual: bool,
    /// O texto enviado.
    pub conteudo: String,
    /// Por que passou do prazo (obrigatorio quando passou).
    pub motivo_demora: String,
}

/// A declaracao a ANPD de que os titulares foram avisados.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Declaracao {
    /// O dia do envio (AAAA-MM-DD).
    pub em: String,
}

/// Um complemento do comunicado a ANPD.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Complemento {
    /// O dia do envio (AAAA-MM-DD).
    pub em: String,
    /// O que foi complementado.
    pub conteudo: String,
}

/// A decisao de nao comunicar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct SemComunicacao {
    /// Por que o incidente nao foi comunicado.
    pub motivo: String,
}

/// Um passo do livro, com os dados dele.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(tag = "tipo", content = "dados", rename_all = "snake_case")]
pub enum Passo {
    /// Avaliacao.
    Avaliacao(Avaliacao),
    /// Comunicado a ANPD.
    ComunicadoAnpd(ComunicadoAnpd),
    /// Comunicado aos titulares.
    ComunicadoTitulares(ComunicadoTitulares),
    /// Declaracao de que os titulares foram avisados.
    DeclaracaoTitulares(Declaracao),
    /// Complemento a ANPD.
    ComplementoAnpd(Complemento),
    /// Nao sera' comunicado.
    SemComunicacao(SemComunicacao),
    /// Encerrar.
    Encerrado,
}

impl Passo {
    /// O tipo.
    pub fn tipo(&self) -> TipoPasso {
        match self {
            Passo::Avaliacao(_) => TipoPasso::Avaliacao,
            Passo::ComunicadoAnpd(_) => TipoPasso::ComunicadoAnpd,
            Passo::ComunicadoTitulares(_) => TipoPasso::ComunicadoTitulares,
            Passo::DeclaracaoTitulares(_) => TipoPasso::DeclaracaoTitulares,
            Passo::ComplementoAnpd(_) => TipoPasso::ComplementoAnpd,
            Passo::SemComunicacao(_) => TipoPasso::SemComunicacao,
            Passo::Encerrado => TipoPasso::Encerrado,
        }
    }
}

/// Acrescentar um passo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NovoPasso {
    /// A revisao do incidente que a tela mostrava (quantos passos ele tinha): outra = alguem mexeu no meio.
    pub rev: i64,
    /// O passo.
    pub passo: Passo,
}

/// Um passo gravado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PassoGravado {
    /// Id.
    pub id: i64,
    /// Quando (UTC).
    pub em: String,
    /// Quem.
    pub por: String,
    /// O passo.
    pub passo: Passo,
}

/// Os prazos, em dias uteis, contados como manda o regulamento.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Prazos {
    /// Dias uteis para comunicar (3, ou 6 em dobro).
    pub dias_uteis: i64,
    /// O ultimo dia para comunicar a ANPD (art. 6).
    pub anpd: String,
    /// O ultimo dia para comunicar os titulares (art. 9).
    pub titulares: String,
    /// O ultimo dia para declarar a ANPD que os titulares foram avisados (art. 9 par. 4).
    pub declaracao: String,
    /// O ultimo dia para complementar o comunicado (art. 6 par. 3), depois de comunicar.
    pub complemento: Option<String>,
}

/// Um incidente, com a historia inteira.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Incidente {
    /// Id.
    pub id: i64,
    /// Nome curto.
    pub titulo: String,
    /// O dia do conhecimento.
    pub conhecido_em: String,
    /// O dia em que aconteceu (vazio = nao se sabe).
    pub ocorrido_em: String,
    /// Os prazos contam em dobro (pequeno porte declarado no dia do registro).
    pub pequeno_porte: bool,
    /// Quando foi registrado (UTC).
    pub registrado_em: String,
    /// Quem registrou.
    pub registrado_por: String,
    /// Ate' quando o registro tem de ficar guardado, no minimo (5 anos do registro).
    pub guardar_ate: String,
    /// Estado.
    pub estado: EstadoIncidente,
    /// Pela avaliacao vigente, o incidente tem de ser comunicado; `None` = ainda nao avaliado.
    pub relevante: Option<bool>,
    /// A avaliacao vigente.
    pub avaliacao: Option<Avaliacao>,
    /// O comunicado a ANPD.
    pub comunicado_anpd: Option<ComunicadoAnpd>,
    /// O comunicado aos titulares.
    pub comunicado_titulares: Option<ComunicadoTitulares>,
    /// A declaracao de que os titulares foram avisados.
    pub declaracao: Option<Declaracao>,
    /// Os complementos, do mais antigo ao mais novo.
    pub complementos: Vec<Complemento>,
    /// A decisao de nao comunicar.
    pub sem_comunicacao: Option<SemComunicacao>,
    /// Quando foi encerrado (UTC).
    pub encerrado_em: Option<String>,
    /// Os prazos.
    pub prazos: Prazos,
    /// O que falta.
    pub pendencias: Vec<Pendencia>,
    /// Todos os passos, do mais antigo ao mais novo.
    pub passos: Vec<PassoGravado>,
    /// Revisao (quantos passos).
    pub rev: i64,
}

/// Um incidente na lista.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ResumoIncidente {
    /// Id.
    pub id: i64,
    /// Nome curto.
    pub titulo: String,
    /// O dia do conhecimento.
    pub conhecido_em: String,
    /// Estado.
    pub estado: EstadoIncidente,
    /// Tem de ser comunicado; `None` = ainda nao avaliado.
    pub relevante: Option<bool>,
    /// O que falta.
    pub pendencias: Vec<Pendencia>,
    /// O prazo da proxima comunicacao que falta (AAAA-MM-DD).
    pub proximo_prazo: Option<String>,
    /// Dias corridos ate' esse prazo (0 = vence hoje; negativo = atrasado).
    pub dias_restantes: Option<i64>,
    /// Um passo ou uma data deste incidente nao se le: estado, pendencias e prazo nao se sabem.
    #[serde(default)]
    pub ilegivel: bool,
}

/// O livro.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Incidentes {
    /// Os incidentes, abertos primeiro e o mais novo antes.
    pub itens: Vec<ResumoIncidente>,
}

/// Um item do formulario da ANPD (art. 6 par. 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ItemFormulario {
    /// O inciso (I a XII).
    pub inciso: String,
    /// O que o inciso pede.
    pub rotulo: String,
    /// O que o livro tem.
    pub valor: String,
    /// O livro nao tem o que o inciso pede.
    pub falta: bool,
}

/// Os 12 itens do comunicado, montados do livro, para copiar no formulario da ANPD. O sistema nao envia nada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FormularioAnpd {
    /// Os itens, na ordem do regulamento.
    pub itens: Vec<ItemFormulario>,
    /// Nenhum item falta.
    pub completo: bool,
}
