-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Campos customizados. A definicao e' do administrador; a chave nasce do rotulo e nao muda (e' o nome do campo na
-- API e na planilha). Nada que a ficha gravou se perde por mexer na definicao: desativar esconde, a opcao se
-- arquiva, e apagar a definicao so' acontece sem valor.
CREATE TABLE campo_def (
    id              INTEGER PRIMARY KEY,
    alvo            TEXT    NOT NULL CHECK (alvo IN ('pessoa', 'negocio')),
    chave           TEXT    NOT NULL CHECK (length(chave) BETWEEN 1 AND 40 AND chave NOT GLOB '*[^a-z0-9_]*'
                                            AND substr(chave, 1, 1) GLOB '[a-z]'),
    rotulo          TEXT    NOT NULL CHECK (length(rotulo) BETWEEN 1 AND 60),
    tipo            TEXT    NOT NULL CHECK (tipo IN ('texto', 'numero', 'moeda', 'data', 'sim_nao', 'opcao')),
    ajuda           TEXT    NOT NULL DEFAULT '' CHECK (length(ajuda) <= 200),
    obrigatorio     INTEGER NOT NULL DEFAULT 0 CHECK (obrigatorio IN (0, 1)),
    sensivel        INTEGER NOT NULL DEFAULT 0 CHECK (sensivel IN (0, 1)),
    ativo           INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    posicao         INTEGER NOT NULL,
    rev             INTEGER NOT NULL DEFAULT 1,
    criado_em       TEXT    NOT NULL,
    atualizado_em   TEXT    NOT NULL,
    UNIQUE (alvo, chave)
) STRICT;

-- As opcoes de um campo do tipo opcao. A chave e' o que o valor grava: renomear o rotulo nao mexe em valor nenhum.
CREATE TABLE campo_opcao (
    id              INTEGER PRIMARY KEY,
    campo_id        INTEGER NOT NULL REFERENCES campo_def (id) ON DELETE CASCADE,
    chave           TEXT    NOT NULL CHECK (length(chave) BETWEEN 1 AND 40),
    rotulo          TEXT    NOT NULL CHECK (length(rotulo) BETWEEN 1 AND 60),
    posicao         INTEGER NOT NULL,
    ativa           INTEGER NOT NULL DEFAULT 1 CHECK (ativa IN (0, 1)),
    UNIQUE (campo_id, chave)
) STRICT;

-- O valor, tipado em coluna: `texto` (texto, data AAAA-MM-DD, chave da opcao), `inteiro` (moeda em centavos, sim/nao
-- 1/0) ou `numero` (numero). Uma coluna so' por linha. Sem valor = sem linha.
CREATE TABLE campo_valor (
    id              INTEGER PRIMARY KEY,
    campo_id        INTEGER NOT NULL REFERENCES campo_def (id) ON DELETE RESTRICT,
    pessoa_id       INTEGER REFERENCES pessoa (id) ON DELETE RESTRICT,
    negocio_id      INTEGER REFERENCES negocio (id) ON DELETE RESTRICT,
    texto           TEXT,
    inteiro         INTEGER,
    numero          REAL,
    CHECK ((pessoa_id IS NULL) <> (negocio_id IS NULL)),
    CHECK ((texto IS NOT NULL) + (inteiro IS NOT NULL) + (numero IS NOT NULL) = 1),
    UNIQUE (campo_id, pessoa_id),
    UNIQUE (campo_id, negocio_id)
) STRICT;

CREATE INDEX campo_valor_pessoa ON campo_valor (pessoa_id) WHERE pessoa_id IS NOT NULL;
CREATE INDEX campo_valor_negocio ON campo_valor (negocio_id) WHERE negocio_id IS NOT NULL;
