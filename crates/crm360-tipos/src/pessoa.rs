// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pessoa (fisica ou juridica), contatos, enderecos, etiquetas, vinculos e a linha do tempo.

use serde::{Deserialize, Serialize};

/// Pessoa fisica ou juridica.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum TipoPessoa {
    /// Pessoa fisica.
    #[default]
    #[serde(rename = "pf")]
    Fisica,
    /// Pessoa juridica (empresa).
    #[serde(rename = "pj")]
    Juridica,
}

impl TipoPessoa {
    /// O codigo gravado no banco e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            TipoPessoa::Fisica => "pf",
            TipoPessoa::Juridica => "pj",
        }
    }

    /// O inverso de [`TipoPessoa::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        match codigo {
            "pf" => Some(TipoPessoa::Fisica),
            "pj" => Some(TipoPessoa::Juridica),
            _ => None,
        }
    }
}

/// Em que ponto do relacionamento a pessoa esta. Interessado e cliente sao a mesma ficha em momentos diferentes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Estagio {
    /// Ainda nao comprou; pode nao ter negocio aberto.
    #[default]
    Interessado,
    /// Tem negocio em andamento.
    EmNegociacao,
    /// Ja' comprou.
    Cliente,
    /// Parou de se relacionar.
    Inativo,
}

impl Estagio {
    /// Todos, na ordem do relacionamento.
    pub const TODOS: [Estagio; 4] = [
        Estagio::Interessado,
        Estagio::EmNegociacao,
        Estagio::Cliente,
        Estagio::Inativo,
    ];

    /// O codigo gravado no banco e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            Estagio::Interessado => "interessado",
            Estagio::EmNegociacao => "em_negociacao",
            Estagio::Cliente => "cliente",
            Estagio::Inativo => "inativo",
        }
    }

    /// O inverso de [`Estagio::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|e| e.codigo() == codigo)
    }
}

/// O meio de contato.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoContato {
    /// Telefone de voz.
    Telefone,
    /// Numero de WhatsApp (para duplicidade, e' o mesmo numero do telefone).
    Whatsapp,
    /// E-mail.
    Email,
    /// Pagina na internet.
    Site,
    /// Perfil em rede social.
    Rede,
}

impl TipoContato {
    /// Todos.
    pub const TODOS: [TipoContato; 5] = [
        TipoContato::Telefone,
        TipoContato::Whatsapp,
        TipoContato::Email,
        TipoContato::Site,
        TipoContato::Rede,
    ];

    /// O codigo gravado no banco e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            TipoContato::Telefone => "telefone",
            TipoContato::Whatsapp => "whatsapp",
            TipoContato::Email => "email",
            TipoContato::Site => "site",
            TipoContato::Rede => "rede",
        }
    }

    /// O inverso de [`TipoContato::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|t| t.codigo() == codigo)
    }

    /// `true` para telefone e WhatsApp.
    pub fn e_telefone(self) -> bool {
        matches!(self, TipoContato::Telefone | TipoContato::Whatsapp)
    }
}

/// Um contato da pessoa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Contato {
    /// O id do contato gravado; vazio no contato novo. Com o id, um valor que volta mascarado mantem o gravado.
    #[serde(default)]
    pub id: Option<i64>,
    /// O meio.
    pub tipo: TipoContato,
    /// O valor como a pessoa escreveu.
    pub valor: String,
    /// Etiqueta livre: "comercial", "casa", "ramal 22".
    #[serde(default)]
    pub rotulo: String,
    /// O principal do seu tipo. Sem nenhum marcado, o primeiro de cada tipo vira o principal.
    #[serde(default)]
    pub principal: bool,
}

/// Um endereco da pessoa.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Endereco {
    /// O id do endereco gravado; vazio no endereco novo. Com o id, mudar a rua ou o numero corrige o mesmo endereco.
    #[serde(default)]
    pub id: Option<i64>,
    /// Etiqueta livre: "entrega", "cobranca".
    #[serde(default)]
    pub rotulo: String,
    /// CEP.
    #[serde(default)]
    pub cep: String,
    /// Rua, avenida.
    #[serde(default)]
    pub logradouro: String,
    /// Numero.
    #[serde(default)]
    pub numero: String,
    /// Complemento.
    #[serde(default)]
    pub complemento: String,
    /// Bairro.
    #[serde(default)]
    pub bairro: String,
    /// Cidade.
    #[serde(default)]
    pub cidade: String,
    /// UF.
    #[serde(default)]
    pub uf: String,
    /// O principal. Sem nenhum marcado, o primeiro vira o principal.
    #[serde(default)]
    pub principal: bool,
}

/// Pessoa fisica que trabalha numa empresa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct VinculoEntrada {
    /// A empresa (pessoa juridica cadastrada).
    pub empresa_id: i64,
    /// Cargo ou funcao.
    #[serde(default)]
    pub cargo: String,
}

/// O que a tela envia para gravar uma pessoa: a ficha e as listas inteiras (a lista que vem e' a lista que fica).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PessoaEntrada {
    /// Fisica ou juridica.
    #[serde(default)]
    pub tipo: TipoPessoa,
    /// Nome (ou razao social).
    pub nome: String,
    /// Nome fantasia ou apelido.
    #[serde(default)]
    pub fantasia: String,
    /// CPF ou CNPJ, com ou sem mascara. Opcional.
    #[serde(default)]
    pub documento: String,
    /// Data de nascimento ou de fundacao, `AAAA-MM-DD`. Opcional.
    #[serde(default)]
    pub nascimento: String,
    /// Estagio do relacionamento.
    #[serde(default)]
    pub estagio: Estagio,
    /// De onde veio: "indicacao", "site", "feira".
    #[serde(default)]
    pub origem: String,
    /// O usuario responsavel pela pessoa.
    #[serde(default)]
    pub responsavel_id: Option<i64>,
    /// Observacao livre.
    #[serde(default)]
    pub observacao: String,
    /// Contatos.
    #[serde(default)]
    pub contatos: Vec<Contato>,
    /// Enderecos.
    #[serde(default)]
    pub enderecos: Vec<Endereco>,
    /// Etiquetas.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Empresas em que a pessoa fisica trabalha.
    #[serde(default)]
    pub vinculos: Vec<VinculoEntrada>,
    /// Os campos customizados, pela chave, com o valor na forma de editar. Ao contrario das listas, so' muda o que
    /// vem: chave ausente mantem o valor gravado; chave com texto vazio limpa.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub campos: std::collections::BTreeMap<String, String>,
    /// Na edicao, a revisao que a tela carregou: se outra pessoa gravou no meio, a gravacao e' recusada.
    #[serde(default)]
    pub rev: i64,
    /// `true` grava mesmo com outra ficha de mesmo telefone ou e-mail (a pessoa viu o aviso e confirmou).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ignorar_parecidas: bool,
    /// So' na ficha nova: um texto novo a cada pedido (ate' 64 caracteres). Repetir o pedido com o mesmo texto, porque
    /// a resposta se perdeu, devolve a ficha que ja' foi criada. Vazio = sem essa protecao.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chave_pedido: String,
}

/// O resultado de gravar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Gravado {
    /// O id da pessoa.
    pub id: i64,
    /// A revisao nova (a proxima edicao manda esta).
    pub rev: i64,
}

/// Outra ficha que parece ser a mesma pessoa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Parecida {
    /// O id da outra ficha.
    pub id: i64,
    /// O nome dela.
    pub nome: String,
    /// Chave do motivo: `duplicidade.documento`, `duplicidade.telefone`, `duplicidade.email`.
    pub motivo: String,
}

/// O vinculo visto de um dos lados.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Vinculo {
    /// A outra ficha (a empresa, vista da pessoa; a pessoa, vista da empresa).
    pub outra_id: i64,
    /// O nome da outra ficha.
    pub outra_nome: String,
    /// Cargo ou funcao.
    pub cargo: String,
}

/// Uma pessoa gravada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Pessoa {
    /// Id.
    pub id: i64,
    /// Fisica ou juridica.
    pub tipo: TipoPessoa,
    /// Nome.
    pub nome: String,
    /// Fantasia ou apelido.
    pub fantasia: String,
    /// Documento (mascarado para quem nao pode ver dado pessoal).
    pub documento: String,
    /// Nascimento (mascarado para quem nao pode ver dado pessoal).
    pub nascimento: String,
    /// Estagio.
    pub estagio: Estagio,
    /// Origem.
    pub origem: String,
    /// Responsavel.
    pub responsavel_id: Option<i64>,
    /// Observacao.
    pub observacao: String,
    /// Revisao.
    pub rev: i64,
    /// Quando foi cadastrada (UTC).
    pub criado_em: String,
    /// Quando foi alterada pela ultima vez (UTC).
    pub atualizado_em: String,
    /// Dado de exemplo (ficticio): sai ao remover os exemplos.
    #[serde(default)]
    pub exemplo: bool,
}

/// Contato gravado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContatoGravado {
    /// Id do contato.
    pub id: i64,
    /// O meio.
    pub tipo: TipoContato,
    /// O valor (mascarado para quem nao pode ver dado pessoal).
    pub valor: String,
    /// Etiqueta.
    pub rotulo: String,
    /// O principal do seu tipo.
    pub principal: bool,
}

/// Um acontecimento na linha do tempo (ou na trilha de auditoria).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Evento {
    /// Id (cresce com o tempo: serve de cursor).
    pub id: i64,
    /// Quando (UTC).
    pub em: String,
    /// Chave do tipo: `pessoa.cadastrada`, `pessoa.nota`. O texto sai do catalogo de mensagens.
    pub tipo: String,
    /// A pessoa, quando o evento e' de uma pessoa.
    pub pessoa_id: Option<i64>,
    /// O usuario que fez, se foi uma pessoa.
    pub usuario_id: Option<i64>,
    /// O nome de quem fez; vazio quando foi o sistema.
    pub autor: String,
    /// Os valores do evento (o texto da nota, os campos alterados).
    pub dados: serde_json::Value,
    /// `humano`, `sistema`, `importacao` ou `api`.
    pub origem: String,
    /// O conteudo foi apagado por pedido do titular.
    pub anonimizado: bool,
    /// Parte dos valores (o texto livre) ficou de fora porque o perfil de quem pediu nao ve dado pessoal.
    #[serde(default)]
    pub oculto: bool,
}

/// O resumo da ficha 360: so' numeros que existem de verdade.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Resumo360 {
    /// Quantos eventos a pessoa tem.
    pub eventos: i64,
    /// O ultimo contato real (nota, conversa, tarefa feita), UTC.
    pub ultimo_contato: Option<String>,
    /// Dias desde o ultimo contato real, na data do fuso da organizacao.
    pub dias_sem_contato: Option<i64>,
    /// Quantas notas.
    pub notas: i64,
    /// Quantas mudancas da ficha (cadastro, alteracao, estagio, exclusao).
    pub mudancas: i64,
    /// Quantos eventos de negocio.
    #[serde(default)]
    pub negocios: i64,
    /// Quantos eventos de tarefa.
    #[serde(default)]
    pub tarefas: i64,
    /// A proxima tarefa aberta (a mais atrasada, ou a de dia e hora mais perto).
    #[serde(default)]
    pub proxima_tarefa: Option<crate::tarefa::Tarefa>,
    /// Quantos registros de cada meio (so' os que tem algum), na ordem de [`TipoRegistro::TODOS`].
    #[serde(default)]
    pub registros: Vec<ContagemRegistro>,
}

/// Um recorte da linha do tempo. Sem grupo, vem tudo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum GrupoEvento {
    /// O que se anotou sobre a pessoa.
    Notas,
    /// Cadastro, alteracao da ficha, mudanca de estagio e exclusao.
    Mudancas,
    /// O que aconteceu nos negocios da pessoa: abertura, etapa, ganho, perda, reabertura.
    Negocios,
    /// Tarefas: criadas, reprogramadas, feitas, reabertas.
    Tarefas,
}

/// Uma etiqueta em uso e em quantas fichas vivas ela esta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Etiqueta {
    /// A etiqueta (minuscula).
    pub nome: String,
    /// Quantas fichas vivas a usam.
    pub pessoas: i64,
}

/// Um usuario ativo que pode ser responsavel por uma pessoa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Responsavel {
    /// Id do usuario.
    pub id: i64,
    /// Nome.
    pub nome: String,
}

/// A ficha 360.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Ficha {
    /// A pessoa.
    pub pessoa: Pessoa,
    /// O nome do responsavel; vazio sem responsavel.
    pub responsavel_nome: String,
    /// Contatos, o principal de cada tipo primeiro.
    pub contatos: Vec<ContatoGravado>,
    /// Enderecos, o principal primeiro.
    pub enderecos: Vec<Endereco>,
    /// Etiquetas, em ordem alfabetica.
    pub tags: Vec<String>,
    /// Empresas em que a pessoa trabalha (ou, numa empresa, as pessoas que trabalham nela).
    pub vinculos: Vec<Vinculo>,
    /// Numeros da relacao.
    pub resumo: Resumo360,
    /// Os eventos mais recentes (a pagina seguinte vem de `/pessoas/{id}/eventos`).
    pub eventos: Vec<Evento>,
    /// O cursor dos mais antigos que `eventos`; vazio quando nao ha mais.
    pub eventos_proxima: Option<i64>,
    /// Os campos customizados ativos, na ordem da configuracao, com o valor (ou vazio).
    #[serde(default)]
    pub campos: Vec<crate::campo::ValorCampo>,
    /// `true` = documento, nascimento, contatos e endereco vieram mascarados e o texto livre (observacao, notas,
    /// mensagens) ficou de fora.
    pub mascarado: bool,
}

/// Uma linha da lista de pessoas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PessoaResumo {
    /// Id.
    pub id: i64,
    /// Fisica ou juridica.
    pub tipo: TipoPessoa,
    /// Nome.
    pub nome: String,
    /// Fantasia.
    pub fantasia: String,
    /// Estagio.
    pub estagio: Estagio,
    /// Telefone ou WhatsApp principal (mascarado para quem nao pode ver dado pessoal).
    pub telefone: String,
    /// E-mail principal (mascarado para quem nao pode ver dado pessoal).
    pub email: String,
    /// Etiquetas.
    pub tags: Vec<String>,
    /// Responsavel.
    pub responsavel_id: Option<i64>,
    /// Ultima alteracao (UTC).
    pub atualizado_em: String,
    /// O ultimo contato real (UTC); vazio se nunca houve.
    pub ultimo_contato: Option<String>,
    /// Dias desde o ultimo contato real, na data do fuso da organizacao.
    pub dias_sem_contato: Option<i64>,
    /// Os campos pedidos em `colunas`, na ordem pedida (mascarados como na ficha para quem nao ve dado pessoal).
    #[serde(default)]
    pub campos: Vec<crate::campo::ValorCampo>,
    /// Dado de exemplo (ficticio): sai ao remover os exemplos.
    #[serde(default)]
    pub exemplo: bool,
}

/// Uma pagina da lista.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Pagina<T> {
    /// Os itens.
    pub itens: Vec<T>,
    /// O cursor da proxima pagina; vazio na ultima.
    pub proxima: Option<i64>,
}

/// O filtro da lista de pessoas.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaPessoas {
    /// Nome (sem diferenciar acento nem maiuscula), documento, telefone em qualquer grafia ou e-mail.
    pub texto: String,
    /// So' deste estagio.
    pub estagio: Option<Estagio>,
    /// So' com esta etiqueta.
    pub tag: Option<String>,
    /// So' pessoas fisicas ou so' empresas.
    pub tipo: Option<TipoPessoa>,
    /// So' deste responsavel.
    pub responsavel_id: Option<i64>,
    /// O cursor devolvido pela pagina anterior.
    pub antes_de: Option<i64>,
    /// Quantos por pagina (1 a 200; 0 = 50).
    pub limite: i64,
    /// Filtrar por um campo customizado da ficha: a chave (vazio = sem filtro). Vai com `campo_valor`, com
    /// `campo_de`/`campo_ate` ou com `campo_vazio`.
    pub campo: String,
    /// O valor do campo: a opcao (chave ou rotulo) ou sim/nao. Campo de texto nao filtra pelo valor.
    pub campo_valor: String,
    /// A partir de (numero, moeda ou data, como se digita); vazio = sem limite.
    pub campo_de: String,
    /// Ate' (numero, moeda ou data, como se digita); vazio = sem limite.
    pub campo_ate: String,
    /// `true` = so' as fichas sem valor no campo (as pendentes, se for obrigatorio); `false` = so' as com valor.
    pub campo_vazio: Option<bool>,
    /// Ate' 3 chaves de campo da ficha, separadas por virgula, que vem em `PessoaResumo.campos`.
    pub colunas: String,
    /// So' quem atende este segmento (junta com os outros filtros).
    pub segmento_id: Option<i64>,
    /// Cadastradas a partir deste dia da organizacao, `AAAA-MM-DD`; vazio = sem limite.
    pub criada_de: String,
    /// Cadastradas ate' este dia da organizacao, `AAAA-MM-DD`; vazio = sem limite.
    pub criada_ate: String,
    /// So' desta origem (o texto exato); vazio = so' as sem origem; ausente = todas.
    pub origem: Option<String>,
    /// So' desta faixa de dias sem contato real (a conta do painel: so' interessado, em negociacao e cliente).
    pub contato: Option<FaixaContato>,
}

/// Faixa de dias sem contato real. So' conta quem se acompanha: interessado, em negociacao e cliente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum FaixaContato {
    /// Contato real nos ultimos 7 dias.
    #[serde(rename = "ate_7")]
    Ate7,
    /// De 8 a 30 dias.
    #[serde(rename = "de_8_a_30")]
    De8a30,
    /// De 31 a 90 dias.
    #[serde(rename = "de_31_a_90")]
    De31a90,
    /// Mais de 90 dias.
    #[serde(rename = "mais_de_90")]
    MaisDe90,
    /// Nunca houve contato real.
    #[serde(rename = "nunca")]
    Nunca,
}

codigos!(FaixaContato {
    Ate7 => "ate_7",
    De8a30 => "de_8_a_30",
    De31a90 => "de_31_a_90",
    MaisDe90 => "mais_de_90",
    Nunca => "nunca",
});

impl FaixaContato {
    /// Os dias sem contato da faixa, `(de, ate)`; `ate` vazio = sem teto. A faixa `nunca` nao tem dias.
    pub fn dias(self) -> Option<(i64, Option<i64>)> {
        match self {
            FaixaContato::Ate7 => Some((i64::MIN, Some(7))),
            FaixaContato::De8a30 => Some((8, Some(30))),
            FaixaContato::De31a90 => Some((31, Some(90))),
            FaixaContato::MaisDe90 => Some((91, None)),
            FaixaContato::Nunca => None,
        }
    }

    /// A faixa de quem esta ha' `dias` sem contato real (`None` = nunca houve).
    pub fn de(dias: Option<i64>) -> Self {
        match dias {
            None => FaixaContato::Nunca,
            Some(d) if d <= 7 => FaixaContato::Ate7,
            Some(d) if d <= 30 => FaixaContato::De8a30,
            Some(d) if d <= 90 => FaixaContato::De31a90,
            Some(_) => FaixaContato::MaisDe90,
        }
    }
}

/// Quantas pessoas o filtro da lista pega.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContagemPessoas {
    /// Pessoas vivas que o filtro pega (sem cursor nem limite).
    pub pessoas: i64,
}

/// Pedido de conferencia de duplicidade, enquanto a pessoa digita o cadastro.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct PedidoParecidas {
    /// CPF ou CNPJ, com ou sem mascara.
    pub documento: String,
    /// Os contatos digitados.
    pub contatos: Vec<Contato>,
    /// O nome digitado: nome parecido (pelo som) volta como aviso (`duplicidade.nome`), nunca como duplicidade.
    pub nome: String,
    /// A propria ficha, na edicao.
    pub excluir: Option<i64>,
}

/// O meio de um registro na linha do tempo: como foi a conversa com a pessoa. Sem meio, e' uma nota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoRegistro {
    /// Anotacao (o padrao, e o que toda nota antiga e').
    #[default]
    Nota,
    /// Ligacao.
    Ligacao,
    /// Conversa pelo WhatsApp.
    Whatsapp,
    /// E-mail.
    Email,
    /// Reuniao (presencial ou por video).
    Reuniao,
    /// Visita.
    Visita,
}

impl TipoRegistro {
    /// Todos, na ordem da tela.
    pub const TODOS: [TipoRegistro; 6] = [
        TipoRegistro::Nota,
        TipoRegistro::Ligacao,
        TipoRegistro::Whatsapp,
        TipoRegistro::Email,
        TipoRegistro::Reuniao,
        TipoRegistro::Visita,
    ];

    /// O codigo gravado em `dados.tipo` do evento e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            TipoRegistro::Nota => "nota",
            TipoRegistro::Ligacao => "ligacao",
            TipoRegistro::Whatsapp => "whatsapp",
            TipoRegistro::Email => "email",
            TipoRegistro::Reuniao => "reuniao",
            TipoRegistro::Visita => "visita",
        }
    }

    /// O inverso de [`TipoRegistro::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|t| t.codigo() == codigo)
    }
}

/// Quantos registros de um meio a pessoa tem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContagemRegistro {
    /// O meio.
    pub tipo: TipoRegistro,
    /// Quantos.
    pub quantos: i64,
}

/// Um registro na linha do tempo: a nota, ou a ligacao, a visita, a conversa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NovaNota {
    /// O texto.
    pub texto: String,
    /// O meio; sem ele, nota.
    #[serde(default)]
    pub tipo: TipoRegistro,
    /// Um texto novo a cada pedido (ate' 64 caracteres). Repetir o pedido com o mesmo texto, porque a resposta se
    /// perdeu, devolve o que ja' foi feito em vez de fazer de novo. Vazio = sem essa protecao.
    #[serde(default)]
    pub chave_pedido: String,
}

/// O cursor de uma pagina da linha do tempo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaEventos {
    /// So' este grupo; vazio = tudo.
    pub grupo: Option<GrupoEvento>,
    /// So' os registros deste meio (`nota` = os sem meio); vazio = todos.
    pub registro: Option<TipoRegistro>,
    /// O cursor devolvido pela pagina anterior.
    pub antes_de: Option<i64>,
    /// Quantos por pagina (1 a 200; 0 = 50).
    pub limite: i64,
}

/// A revisao que a tela carregou, para excluir.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
pub struct Revisao {
    /// A revisao.
    pub rev: i64,
}
