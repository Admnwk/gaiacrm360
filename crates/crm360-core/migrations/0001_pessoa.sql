-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Pessoas, empresas e a linha do tempo.
--
-- Datas em texto UTC ISO-8601 com `Z` (`2026-11-26T14:05:00Z`), que ordena como texto. Dinheiro, quando entrar,
-- em centavos inteiros. Exclusao de pessoa e' logica (`excluido_em`): a historia fica.

CREATE TABLE usuario (
    id              INTEGER PRIMARY KEY,
    login           TEXT    NOT NULL COLLATE NOCASE UNIQUE,
    nome            TEXT    NOT NULL,
    perfil          TEXT    NOT NULL CHECK (perfil IN ('administrador', 'gestor', 'vendedor', 'consulta')),
    senha_hash      TEXT    NOT NULL,
    trocar_senha    INTEGER NOT NULL DEFAULT 1 CHECK (trocar_senha IN (0, 1)),
    ativo           INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    falhas          INTEGER NOT NULL DEFAULT 0,
    bloqueado_ate   TEXT,
    rev             INTEGER NOT NULL DEFAULT 1,
    criado_em       TEXT    NOT NULL,
    atualizado_em   TEXT    NOT NULL
) STRICT;

-- A sessao guarda so' o hash do token: quem le o banco nao entra no lugar de ninguem.
CREATE TABLE sessao (
    token_hash      TEXT    PRIMARY KEY,
    usuario_id      INTEGER NOT NULL REFERENCES usuario (id) ON DELETE CASCADE,
    criada_em       TEXT    NOT NULL,
    usada_em        TEXT    NOT NULL,
    expira_em       TEXT    NOT NULL
) STRICT;
CREATE INDEX sessao_usuario ON sessao (usuario_id);

CREATE TABLE pessoa (
    id              INTEGER PRIMARY KEY,
    tipo            TEXT    NOT NULL CHECK (tipo IN ('pf', 'pj')),
    nome            TEXT    NOT NULL CHECK (length(trim(nome)) > 0),
    -- nome comparavel na busca: sem acento, minusculo, espacos simples
    nome_busca      TEXT    NOT NULL,
    fantasia        TEXT    NOT NULL DEFAULT '',
    documento       TEXT    NOT NULL DEFAULT '',
    nascimento      TEXT    NOT NULL DEFAULT '',
    estagio         TEXT    NOT NULL DEFAULT 'interessado'
                    CHECK (estagio IN ('interessado', 'em_negociacao', 'cliente', 'inativo')),
    origem          TEXT    NOT NULL DEFAULT '',
    responsavel_id  INTEGER REFERENCES usuario (id),
    observacao      TEXT    NOT NULL DEFAULT '',
    rev             INTEGER NOT NULL DEFAULT 1,
    criado_em       TEXT    NOT NULL,
    criado_por      INTEGER REFERENCES usuario (id),
    atualizado_em   TEXT    NOT NULL,
    excluido_em     TEXT
) STRICT;
-- documento unico entre as fichas vivas: excluir libera o documento para um cadastro novo
CREATE UNIQUE INDEX pessoa_documento ON pessoa (documento) WHERE documento <> '' AND excluido_em IS NULL;
CREATE INDEX pessoa_nome_busca ON pessoa (nome_busca) WHERE excluido_em IS NULL;

CREATE TABLE pessoa_contato (
    id              INTEGER PRIMARY KEY,
    pessoa_id       INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE CASCADE,
    tipo            TEXT    NOT NULL CHECK (tipo IN ('telefone', 'whatsapp', 'email', 'site', 'rede')),
    valor           TEXT    NOT NULL CHECK (length(valor) > 0),
    -- chave de comparacao (telefone com DDD e nono digito; e-mail minusculo); vazia em site e rede
    chave           TEXT    NOT NULL DEFAULT '',
    rotulo          TEXT    NOT NULL DEFAULT '',
    principal       INTEGER NOT NULL DEFAULT 0 CHECK (principal IN (0, 1))
) STRICT;
CREATE INDEX pessoa_contato_pessoa ON pessoa_contato (pessoa_id);
CREATE INDEX pessoa_contato_chave ON pessoa_contato (chave) WHERE chave <> '';

CREATE TABLE pessoa_endereco (
    id              INTEGER PRIMARY KEY,
    pessoa_id       INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE CASCADE,
    rotulo          TEXT    NOT NULL DEFAULT '',
    cep             TEXT    NOT NULL DEFAULT '',
    logradouro      TEXT    NOT NULL DEFAULT '',
    numero          TEXT    NOT NULL DEFAULT '',
    complemento     TEXT    NOT NULL DEFAULT '',
    bairro          TEXT    NOT NULL DEFAULT '',
    cidade          TEXT    NOT NULL DEFAULT '',
    uf              TEXT    NOT NULL DEFAULT '',
    principal       INTEGER NOT NULL DEFAULT 0 CHECK (principal IN (0, 1))
) STRICT;
CREATE INDEX pessoa_endereco_pessoa ON pessoa_endereco (pessoa_id);

CREATE TABLE pessoa_tag (
    pessoa_id       INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE CASCADE,
    tag             TEXT    NOT NULL CHECK (length(tag) > 0),
    PRIMARY KEY (pessoa_id, tag)
) STRICT, WITHOUT ROWID;
CREATE INDEX pessoa_tag_tag ON pessoa_tag (tag);

-- Pessoa fisica que trabalha numa empresa (pessoa juridica).
CREATE TABLE vinculo (
    id              INTEGER PRIMARY KEY,
    pessoa_id       INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE CASCADE,
    empresa_id      INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE CASCADE,
    cargo           TEXT    NOT NULL DEFAULT '',
    CHECK (pessoa_id <> empresa_id),
    UNIQUE (pessoa_id, empresa_id)
) STRICT;
CREATE INDEX vinculo_empresa ON vinculo (empresa_id);

-- A linha do tempo e a trilha de auditoria sao a mesma tabela: tudo o que acontece vira um evento, gravado uma
-- vez. `pessoa_id` vazio = evento que nao e' de uma pessoa (login, usuario, configuracao). `dados` e' JSON com os
-- valores do evento; o texto que a pessoa le sai do catalogo de mensagens pelo `tipo`.
CREATE TABLE evento (
    id              INTEGER PRIMARY KEY,
    em              TEXT    NOT NULL,
    tipo            TEXT    NOT NULL,
    pessoa_id       INTEGER REFERENCES pessoa (id) ON DELETE RESTRICT,
    usuario_id      INTEGER REFERENCES usuario (id) ON DELETE RESTRICT,
    alvo            TEXT    NOT NULL DEFAULT '',
    alvo_id         INTEGER,
    dados           TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(dados)),
    -- `humano`, `sistema`, `importacao`, `api`
    origem          TEXT    NOT NULL DEFAULT 'humano',
    -- 1 = o conteudo foi apagado por pedido do titular (LGPD art. 18); o fato de ter existido fica
    anonimizado     INTEGER NOT NULL DEFAULT 0 CHECK (anonimizado IN (0, 1))
) STRICT;
CREATE INDEX evento_pessoa ON evento (pessoa_id, id) WHERE pessoa_id IS NOT NULL;
CREATE INDEX evento_alvo ON evento (alvo, alvo_id);

-- So' de insercao. A unica alteracao aceita e' a anonimizacao: `dados` vira '{}' e nada mais muda.
CREATE TRIGGER evento_nao_se_altera BEFORE UPDATE ON evento
WHEN NOT (
    OLD.anonimizado = 0 AND NEW.anonimizado = 1 AND NEW.dados = '{}'
    AND NEW.id = OLD.id AND NEW.em = OLD.em AND NEW.tipo = OLD.tipo
    AND NEW.pessoa_id IS OLD.pessoa_id AND NEW.usuario_id IS OLD.usuario_id
    AND NEW.alvo = OLD.alvo AND NEW.alvo_id IS OLD.alvo_id AND NEW.origem = OLD.origem
)
BEGIN
    SELECT RAISE(ABORT, 'evento_nao_se_altera');
END;

CREATE TRIGGER evento_nao_se_apaga BEFORE DELETE ON evento
BEGIN
    SELECT RAISE(ABORT, 'evento_nao_se_apaga');
END;
