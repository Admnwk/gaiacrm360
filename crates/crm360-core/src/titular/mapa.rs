// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O mapa: o destino de toda coluna de toda tabela na anonimizacao, e as linhas do titular em cada uma.

use serde_json::Value;
use sqlx::SqliteConnection;

use super::{Grupo, MARCADOR};
use crate::erro::{Erro, Resultado};

// ------------------------------------------------------------------ o mapa

/// O que a anonimizacao faz com uma coluna.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destino {
    /// A linha some com a ficha.
    Apaga,
    /// O valor passa a ser este (o marcador, vazio ou `{}`).
    Vira(&'static str),
    /// Fica como esta: nao identifica a pessoa (id, data, codigo, valor) ou e' a prova de uma obrigacao.
    Fica,
    /// Muda pela regra da anonimizacao (revisao, data, estado de quem saiu da fila ou do funil).
    Muda,
    /// A tabela nao tem dado do titular (equipe, configuracao, segredo da instalacao, a propria lista de supressao).
    Fora,
}

use Destino::{Apaga, Fica, Fora, Muda, Vira};

/// Uma tabela no mapa.
#[derive(Debug, Clone, Copy)]
pub struct Tabela {
    /// O nome.
    pub nome: &'static str,
    /// As linhas do titular: condicao SQL com `{P}` (as fichas), `{E}` (os envios) e `{M}` (as mesclas). Vazia =
    /// tabela fora do titular.
    pub ancora: &'static str,
    /// A ordem das linhas (a chave primaria: tres tabelas nao tem `rowid`).
    pub ordem: &'static str,
    /// Todas as colunas, cada uma com o destino.
    pub colunas: &'static [(&'static str, Destino)],
}

/// O destino de toda coluna de toda tabela do banco (fora a das migracoes). O teste `titular` confere contra o banco
/// vivo e contra o que a anonimizacao faz de verdade.
pub const MAPA: &[Tabela] = &[
    Tabela {
        nome: "pessoa",
        ancora: "id IN {P}",
        ordem: "id",
        colunas: &[
            ("id", Fica),
            ("tipo", Fica),
            ("nome", Vira(MARCADOR)),
            ("nome_busca", Vira("")),
            ("fantasia", Vira("")),
            ("documento", Vira("")),
            ("nascimento", Vira("")),
            ("estagio", Fica),
            ("origem", Vira("")),
            ("responsavel_id", Fica),
            ("observacao", Vira("")),
            ("rev", Muda),
            ("criado_em", Fica),
            ("criado_por", Fica),
            ("atualizado_em", Muda),
            ("excluido_em", Muda),
            ("importacao_id", Fica),
            ("mesclada_em", Fica),
            ("anonimizada_em", Muda),
            // a marca de dado ficticio (0/1): nao identifica ninguem
            ("exemplo", Fica),
        ],
    },
    Tabela {
        nome: "pessoa_contato",
        ancora: "pessoa_id IN {P}",
        ordem: "id",
        colunas: &[
            ("id", Apaga),
            ("pessoa_id", Apaga),
            ("tipo", Apaga),
            ("valor", Apaga),
            ("chave", Apaga),
            ("rotulo", Apaga),
            ("principal", Apaga),
        ],
    },
    Tabela {
        nome: "pessoa_endereco",
        ancora: "pessoa_id IN {P}",
        ordem: "id",
        colunas: &[
            ("id", Apaga),
            ("pessoa_id", Apaga),
            ("rotulo", Apaga),
            ("cep", Apaga),
            ("logradouro", Apaga),
            ("numero", Apaga),
            ("complemento", Apaga),
            ("bairro", Apaga),
            ("cidade", Apaga),
            ("uf", Apaga),
            ("principal", Apaga),
        ],
    },
    Tabela {
        nome: "pessoa_tag",
        ancora: "pessoa_id IN {P}",
        ordem: "pessoa_id, tag",
        colunas: &[("pessoa_id", Apaga), ("tag", Apaga)],
    },
    Tabela {
        nome: "vinculo",
        ancora: "pessoa_id IN {P} OR empresa_id IN {P}",
        ordem: "id",
        colunas: &[
            ("id", Apaga),
            ("pessoa_id", Apaga),
            ("empresa_id", Apaga),
            ("cargo", Apaga),
        ],
    },
    Tabela {
        nome: "evento",
        ancora:
            "pessoa_id IN {P} OR (alvo = 'entrada' AND alvo_id IN {E}) OR (alvo = 'mescla' AND alvo_id IN {M})",
        ordem: "id",
        colunas: &[
            ("id", Fica),
            ("em", Fica),
            ("tipo", Fica),
            ("pessoa_id", Fica),
            ("usuario_id", Fica),
            ("alvo", Fica),
            ("alvo_id", Fica),
            ("dados", Vira("{}")),
            ("origem", Fica),
            ("anonimizado", Muda),
        ],
    },
    Tabela {
        nome: "negocio",
        ancora: "pessoa_id IN {P}",
        ordem: "id",
        colunas: &[
            ("id", Fica),
            ("pessoa_id", Fica),
            ("etapa_id", Fica),
            ("titulo", Vira(MARCADOR)),
            ("titulo_busca", Vira("")),
            ("valor_centavos", Fica),
            ("previsao", Fica),
            ("responsavel_id", Fica),
            ("estado", Fica),
            ("motivo_perda_id", Fica),
            ("motivo_texto", Vira("")),
            ("fechado_em", Fica),
            ("etapa_desde", Fica),
            ("rev", Muda),
            ("criado_em", Fica),
            ("criado_por", Fica),
            ("atualizado_em", Muda),
            ("excluido_em", Muda),
            ("exemplo", Fica),
        ],
    },
    Tabela {
        nome: "tarefa",
        ancora: "pessoa_id IN {P}",
        ordem: "id",
        colunas: &[
            ("id", Fica),
            ("titulo", Vira(MARCADOR)),
            ("titulo_busca", Vira("")),
            ("tipo", Fica),
            ("dia", Fica),
            ("hora", Fica),
            ("pessoa_id", Fica),
            ("negocio_id", Fica),
            ("responsavel_id", Fica),
            ("estado", Fica),
            ("resultado", Vira("")),
            ("concluida_em", Fica),
            ("concluida_por", Fica),
            ("rev", Muda),
            ("criado_em", Fica),
            ("criado_por", Fica),
            ("atualizado_em", Muda),
            ("excluido_em", Muda),
            ("exemplo", Fica),
        ],
    },
    Tabela {
        nome: "entrada",
        ancora: "id IN {E}",
        ordem: "id",
        colunas: &[
            ("id", Fica),
            ("origem_id", Fica),
            ("ref_externa", Fica),
            ("recebida_em", Fica),
            ("nome", Vira(MARCADOR)),
            ("documento", Vira("")),
            ("telefone", Vira("")),
            ("telefone_chave", Vira("")),
            ("email", Vira("")),
            ("email_chave", Vira("")),
            ("empresa", Vira("")),
            ("mensagem", Vira("")),
            ("utm_source", Vira("")),
            ("utm_medium", Vira("")),
            ("utm_campaign", Vira("")),
            ("utm_term", Vira("")),
            ("utm_content", Vira("")),
            ("pagina", Vira("")),
            ("referencia", Vira("")),
            ("marketing", Fica),
            ("avisos", Fica),
            ("estado", Muda),
            ("pessoa_id", Fica),
            ("negocio_id", Fica),
            ("motivo", Muda),
            ("motivo_texto", Vira("")),
            ("decidida_em", Muda),
            ("decidida_por", Muda),
            ("rev", Muda),
            ("termo_id", Fica),
            ("anonimizada_em", Muda),
        ],
    },
    Tabela {
        nome: "importacao",
        ancora: "id IN (SELECT importacao_id FROM pessoa WHERE id IN {P})",
        ordem: "id",
        colunas: &[
            ("id", Fica),
            ("arquivo", Fica),
            ("arquivo_hash", Fica),
            ("linhas", Fica),
            ("criadas", Fica),
            ("duplicadas", Fica),
            ("erros", Fica),
            ("mapa", Fica),
            ("feita_em", Fica),
            ("feita_por", Fica),
            ("desfeita_em", Fica),
            ("desfeita_por", Fica),
            ("rev", Fica),
        ],
    },
    Tabela {
        nome: "mescla",
        ancora: "id IN {M}",
        ordem: "id",
        colunas: &[
            ("id", Fica),
            ("ficou_id", Fica),
            ("saiu_id", Fica),
            ("registro", Vira("{}")),
            ("feita_em", Fica),
            ("feita_por", Fica),
            ("desfeita_em", Fica),
            ("desfeita_por", Fica),
            ("rev", Fica),
        ],
    },
    Tabela {
        nome: "termo",
        ancora: "id IN (SELECT termo_id FROM consentimento WHERE pessoa_id IN {P}) \
                 OR id IN (SELECT termo_id FROM entrada WHERE id IN {E})",
        ordem: "id",
        colunas: &[
            ("id", Fica),
            ("finalidade_id", Fica),
            ("versao", Fica),
            ("texto", Fica),
            ("pede_renovar", Fica),
            ("publicado_em", Fica),
            ("publicado_por", Fica),
        ],
    },
    Tabela {
        nome: "consentimento",
        ancora: "pessoa_id IN {P}",
        ordem: "id",
        colunas: &[
            ("id", Fica),
            ("pessoa_id", Fica),
            ("finalidade_id", Fica),
            ("acao", Fica),
            ("termo_id", Fica),
            ("canal", Fica),
            ("motivo", Fica),
            ("entrada_id", Fica),
            ("em", Fica),
            ("usuario_id", Fica),
        ],
    },
    Tabela {
        nome: "pedido_titular",
        ancora: "pessoa_id IN {P}",
        ordem: "id",
        colunas: &[
            ("id", Fica),
            ("pessoa_id", Fica),
            ("tipo", Fica),
            ("canal", Fica),
            ("recebido_em", Fica),
            ("prazo", Fica),
            ("estado", Muda),
            ("motivo_recusa", Fica),
            ("resolvido_em", Muda),
            ("resolvido_por", Muda),
            ("rev", Muda),
            ("criado_em", Fica),
            ("criado_por", Fica),
        ],
    },
    Tabela {
        // quem viu a ficha: so' ids, dias e contas; e' a prova de quem acessou e vai na exportacao do titular
        nome: "visto_ficha",
        ancora: "pessoa_id IN {P}",
        ordem: "dia, usuario_id, pessoa_id",
        colunas: &[
            ("dia", Fica),
            ("usuario_id", Fica),
            ("pessoa_id", Fica),
            ("vezes", Fica),
            ("primeiro_em", Fica),
            ("ultimo_em", Fica),
        ],
    },
    Tabela {
        // quem viu os envios do titular na fila: so' ids, dias e contas, como a ficha
        nome: "visto_entrada",
        ancora: "entrada_id IN {E}",
        ordem: "dia, usuario_id, entrada_id",
        colunas: &[
            ("dia", Fica),
            ("usuario_id", Fica),
            ("entrada_id", Fica),
            ("vezes", Fica),
            ("primeiro_em", Fica),
            ("ultimo_em", Fica),
        ],
    },
    Tabela {
        nome: "visto_lista",
        ancora: "",
        ordem: "dia, usuario_id",
        colunas: &[
            ("dia", Fora),
            ("usuario_id", Fora),
            ("consultas", Fora),
            ("linhas", Fora),
            ("primeiro_em", Fora),
            ("ultimo_em", Fora),
        ],
    },
    Tabela {
        nome: "usuario",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("login", Fora),
            ("nome", Fora),
            ("perfil", Fora),
            ("senha_hash", Fora),
            ("trocar_senha", Fora),
            ("ativo", Fora),
            ("falhas", Fora),
            ("bloqueado_ate", Fora),
            ("rev", Fora),
            ("criado_em", Fora),
            ("atualizado_em", Fora),
            // o e-mail de trabalho de quem usa o sistema (equipe), nao de cliente
            ("email", Fora),
            ("aviso_lead", Fora),
            ("aviso_resumo", Fora),
        ],
    },
    // os avisos por e-mail para a equipe: so' ids, instantes e codigos (o texto nunca e' guardado)
    Tabela {
        nome: "aviso_email",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("tipo", Fora),
            ("usuario_id", Fora),
            ("chave", Fora),
            ("desde", Fora),
            ("estado", Fora),
            ("tentativas", Fora),
            ("proxima_em", Fora),
            ("reservado_ate", Fora),
            ("message_id", Fora),
            ("codigo", Fora),
            ("resposta", Fora),
            ("criado_em", Fora),
            ("atualizado_em", Fora),
            // numeros de entrada (o cursor do aviso de entradas), nao o dado dela
            ("desde_id", Fora),
            ("ate_entrada", Fora),
        ],
    },
    Tabela {
        nome: "sessao",
        ancora: "",
        ordem: "token_hash",
        colunas: &[
            ("token_hash", Fora),
            ("usuario_id", Fora),
            ("criada_em", Fora),
            ("usada_em", Fora),
            ("expira_em", Fora),
        ],
    },
    Tabela {
        nome: "funil",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("nome", Fora),
            ("posicao", Fora),
            ("arquivado_em", Fora),
            ("rev", Fora),
            ("criado_em", Fora),
            ("atualizado_em", Fora),
        ],
    },
    Tabela {
        nome: "etapa",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("funil_id", Fora),
            ("nome", Fora),
            ("posicao", Fora),
            ("dias_parado", Fora),
            ("arquivada_em", Fora),
            ("rev", Fora),
        ],
    },
    Tabela {
        nome: "motivo_perda",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("nome", Fora),
            ("posicao", Fora),
            ("pede_texto", Fora),
            ("ativo", Fora),
        ],
    },
    Tabela {
        nome: "origem_entrada",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("tipo", Fora),
            ("nome", Fora),
            ("chave", Fora),
            ("ativo", Fora),
            ("segredo", Fora),
            ("segredo_anterior", Fora),
            ("segredo_anterior_ate", Fora),
            ("rev", Fora),
            ("criado_em", Fora),
            ("atualizado_em", Fora),
            ("excluido_em", Fora),
            ("sites", Fora),
            ("pede_marketing", Fora),
        ],
    },
    Tabela {
        nome: "instalacao",
        ancora: "",
        ordem: "chave",
        colunas: &[("chave", Fora), ("valor", Fora)],
    },
    Tabela {
        nome: "configuracao",
        ancora: "",
        ordem: "chave",
        colunas: &[
            ("chave", Fora),
            ("valor", Fora),
            ("atualizado_em", Fora),
            ("atualizado_por", Fora),
        ],
    },
    Tabela {
        nome: "finalidade",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("sistema", Fora),
            ("nome", Fora),
            ("descricao", Fora),
            ("dados", Fora),
            ("base_legal", Fora),
            ("retencao", Fora),
            ("acesso", Fora),
            ("compartilhamento", Fora),
            ("ativo", Fora),
            ("rev", Fora),
            ("criado_em", Fora),
            ("atualizado_em", Fora),
        ],
    },
    Tabela {
        nome: "supressao",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("marca", Fora),
            ("em", Fora),
            ("pessoas", Fora),
        ],
    },
    Tabela {
        nome: "supressao_chave",
        ancora: "",
        ordem: "impressao, supressao_id",
        colunas: &[("impressao", Fora), ("supressao_id", Fora)],
    },
    // o livro de incidentes nao tem ficha: o texto e' de quem registra, que a tela avisa para nao escrever nome nem
    // documento de titular; o registro e' de 5 anos e nao se apaga
    Tabela {
        nome: "incidente",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("marca", Fora),
            ("titulo", Fora),
            ("conhecido_em", Fora),
            ("ocorrido_em", Fora),
            ("pequeno_porte", Fora),
            ("guardar_ate", Fora),
            ("registrado_em", Fora),
            ("registrado_por", Fora),
        ],
    },
    Tabela {
        nome: "incidente_passo",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("marca", Fora),
            ("incidente_id", Fora),
            ("tipo", Fora),
            ("dados", Fora),
            ("em", Fora),
            ("por", Fora),
        ],
    },
    // avisos para outro sistema: so' ids e codigos. O corpo nunca e' guardado; a entrega do evento ou da ficha
    // anonimizados e' cancelada na hora de sair (`saida::reservar`).
    Tabela {
        nome: "saida_destino",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("nome", Fora),
            ("url", Fora),
            ("segredo", Fora),
            ("segredo_anterior", Fora),
            ("segredo_anterior_ate", Fora),
            ("eventos", Fora),
            ("com_contato", Fora),
            ("rede_interna", Fora),
            ("ativo", Fora),
            ("desligado_motivo", Fora),
            ("desligado_em", Fora),
            ("ultimo_evento", Fora),
            ("ligado_em", Fora),
            ("ultimo_sucesso_em", Fora),
            ("falhas_seguidas", Fora),
            ("falhas_desde", Fora),
            ("rev", Fora),
            ("criado_em", Fora),
            ("atualizado_em", Fora),
            ("excluido_em", Fora),
        ],
    },
    Tabela {
        nome: "saida_entrega",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("destino_id", Fora),
            ("evento_id", Fora),
            ("tipo", Fora),
            ("msg_id", Fora),
            ("estado", Fora),
            ("tentativas", Fora),
            ("proxima_em", Fora),
            ("reservada_ate", Fora),
            ("ultima_resposta", Fora),
            ("ultimo_codigo", Fora),
            ("criada_em", Fora),
            ("encerrada_em", Fora),
        ],
    },
    Tabela {
        nome: "saida_tentativa",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("destino_id", Fora),
            ("entrega_id", Fora),
            ("numero", Fora),
            ("em", Fora),
            ("resposta", Fora),
            ("codigo", Fora),
            ("duracao_ms", Fora),
        ],
    },
    // os anexos da ficha: o arquivo e o nome somem com ela (o hash identifica o arquivo, entao nada da linha fica); o
    // fato fica no evento `anexo.*`
    Tabela {
        nome: "anexo",
        ancora: "pessoa_id IN {P}",
        ordem: "id",
        colunas: &[
            ("id", Apaga),
            ("pessoa_id", Apaga),
            ("nome", Apaga),
            ("tipo", Apaga),
            ("bytes", Apaga),
            ("sha256", Apaga),
            ("criado_em", Apaga),
            ("criado_por", Apaga),
        ],
    },
    Tabela {
        nome: "anexo_conteudo",
        ancora: "anexo_id IN (SELECT id FROM anexo WHERE pessoa_id IN {P})",
        ordem: "anexo_id",
        colunas: &[("anexo_id", Apaga), ("dados", Apaga)],
    },
    // os campos customizados: a definicao e as opcoes sao da configuracao; o valor e' da ficha (texto livre pode ter
    // qualquer dado pessoal) e some com ela, inclusive o do negocio dela
    Tabela {
        nome: "campo_def",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("alvo", Fora),
            ("chave", Fora),
            ("rotulo", Fora),
            ("tipo", Fora),
            ("ajuda", Fora),
            ("obrigatorio", Fora),
            ("sensivel", Fora),
            ("ativo", Fora),
            ("posicao", Fora),
            ("rev", Fora),
            ("criado_em", Fora),
            ("atualizado_em", Fora),
        ],
    },
    Tabela {
        nome: "campo_opcao",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("campo_id", Fora),
            ("chave", Fora),
            ("rotulo", Fora),
            ("posicao", Fora),
            ("ativa", Fora),
        ],
    },
    // os modelos de mensagem sao da configuracao: o texto e' o do modelo, nunca o que foi para a pessoa (a mensagem
    // nao se guarda; o evento leva o modelo e o contato)
    Tabela {
        nome: "modelo_mensagem",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("nome", Fora),
            ("finalidade_id", Fora),
            ("corpo", Fora),
            ("ativo", Fora),
            ("rev", Fora),
            ("criado_em", Fora),
            ("criado_por", Fora),
            ("atualizado_em", Fora),
            ("atualizado_por", Fora),
        ],
    },
    // os segmentos sao perguntas salvas: lista fechada, etiqueta, chave de campo, dias e id de usuario; nenhuma
    // pessoa dentro (nao ha' membro guardado)
    Tabela {
        nome: "segmento",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("nome", Fora),
            ("nome_chave", Fora),
            ("usuario_id", Fora),
            ("compartilhado", Fora),
            ("padrao", Fora),
            ("definicao", Fora),
            ("rev", Fora),
            ("criado_em", Fora),
            ("atualizado_em", Fora),
            ("arquivado_em", Fora),
        ],
    },
    // a foto diaria do funil: dias, ids de funil, etapa e usuario e numeros somados; nenhuma pessoa dentro
    Tabela {
        nome: "painel_foto",
        ancora: "",
        ordem: "dia",
        colunas: &[("dia", Fora), ("tirada_em", Fora)],
    },
    Tabela {
        nome: "painel_dia",
        ancora: "",
        ordem: "id",
        colunas: &[
            ("id", Fora),
            ("dia", Fora),
            ("funil_id", Fora),
            ("etapa_id", Fora),
            ("responsavel_id", Fora),
            ("abertos", Fora),
            ("valor_centavos", Fora),
            ("parados", Fora),
        ],
    },
    Tabela {
        nome: "campo_valor",
        ancora: "pessoa_id IN {P} OR negocio_id IN (SELECT id FROM negocio WHERE pessoa_id IN {P})",
        ordem: "id",
        colunas: &[
            ("id", Apaga),
            ("campo_id", Apaga),
            ("pessoa_id", Apaga),
            ("negocio_id", Apaga),
            ("texto", Apaga),
            ("inteiro", Apaga),
            ("numero", Apaga),
        ],
    },
    // a memoria da consulta de CNPJ: a do empresario individual tem o nome dele; sai junto com a ficha. A de CEP
    // nao diz de quem e' o endereco e fica.
    Tabela {
        nome: "consulta_cache",
        ancora: "assunto = 'cnpj' AND chave IN (SELECT documento FROM pessoa WHERE id IN {P} AND documento <> '')",
        ordem: "assunto, chave",
        colunas: &[
            ("assunto", Apaga),
            ("chave", Apaga),
            ("situacao", Apaga),
            ("dados", Apaga),
            ("provedor", Apaga),
            ("consultado_em", Apaga),
            ("valido_ate", Apaga),
        ],
    },
];

/// Colunas guardadas como JSON: vao para a exportacao como JSON, nao como texto.
const COLUNAS_JSON: &[(&str, &str)] = &[
    ("evento", "dados"),
    ("mescla", "registro"),
    ("entrada", "avisos"),
    ("importacao", "mapa"),
    ("consulta_cache", "dados"),
];

/// Colunas de bytes: vao para a exportacao em base64 (JSON nao guarda bytes).
pub(super) const COLUNAS_BYTES: &[(&str, &str)] = &[("anexo_conteudo", "dados")];

/// A lista de ids como literal SQL (`(1, 2)`; vazia = `(NULL)`, que nao casa com nada). So' ids do proprio banco.
pub(super) fn lista(ids: &[i64]) -> String {
    if ids.is_empty() {
        return "(NULL)".into();
    }
    let v: Vec<String> = ids.iter().map(i64::to_string).collect();
    format!("({})", v.join(", "))
}

impl Tabela {
    /// A condicao das linhas do titular, com as listas no lugar (`None` = tabela fora do titular).
    pub fn condicao(&self, g: &Grupo) -> Option<String> {
        if self.ancora.is_empty() {
            return None;
        }
        Some(
            self.ancora
                .replace("{P}", &lista(&g.pessoas))
                .replace("{E}", &lista(&g.entradas))
                .replace("{M}", &lista(&g.mesclas)),
        )
    }

    /// As linhas do titular como JSON (um objeto por linha, todas as colunas), na ordem da chave primaria.
    pub async fn linhas(&self, c: &mut SqliteConnection, g: &Grupo) -> Resultado<Vec<Value>> {
        let Some(condicao) = self.condicao(g) else {
            return Ok(Vec::new());
        };
        let campos: Vec<String> = self
            .colunas
            .iter()
            .map(|(col, _)| {
                if COLUNAS_JSON.contains(&(self.nome, col)) {
                    format!("'{col}', json({col})")
                } else if COLUNAS_BYTES.contains(&(self.nome, col)) {
                    format!("'{col}', hex({col})")
                } else {
                    format!("'{col}', {col}")
                }
            })
            .collect();
        let sql = format!(
            "SELECT json_object({}) FROM {} WHERE {condicao} ORDER BY {}",
            campos.join(", "),
            self.nome,
            self.ordem
        );
        let linhas: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_all(c)
            .await?;
        linhas
            .iter()
            .map(|l| {
                let mut v: Value = serde_json::from_str(l)?;
                for (t, col) in COLUNAS_BYTES {
                    if *t == self.nome {
                        if let Some(campo) = v.get_mut(*col) {
                            *campo = Value::String(base64_do_hex(campo.as_str().unwrap_or(""))?);
                        }
                    }
                }
                Ok(v)
            })
            .collect()
    }
}

/// O texto hexadecimal do banco em base64.
fn base64_do_hex(h: &str) -> Resultado<String> {
    use base64::Engine as _;
    let bytes = (0..h.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(h.get(i..i + 2).unwrap_or("-"), 16))
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|_| Erro::Interno("hex invalido na exportacao".into()))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}
