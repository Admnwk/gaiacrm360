-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Funil de vendas: funis, etapas, motivos de perda e negocios.
--
-- Ganho e perdido sao o estado do negocio, nao etapas: a etapa e' sempre de negocio em andamento, e o negocio
-- fechado guarda a ultima etapa. O funil do negocio e' o da etapa (nao ha' coluna repetida para divergir). Nada
-- se apaga: etapa e funil se arquivam, negocio se exclui logicamente, e cada mudanca e' um evento (so' insercao).
-- Dinheiro em centavos, de 0 a 10^12 (R$ 10 bilhoes): a soma de um milhao deles ainda cabe em 64 bits.

CREATE TABLE funil (
    id              INTEGER PRIMARY KEY,
    nome            TEXT    NOT NULL CHECK (length(trim(nome)) > 0),
    posicao         INTEGER NOT NULL DEFAULT 0,
    arquivado_em    TEXT,
    rev             INTEGER NOT NULL DEFAULT 1,
    criado_em       TEXT    NOT NULL,
    atualizado_em   TEXT    NOT NULL
) STRICT;

CREATE TABLE etapa (
    id              INTEGER PRIMARY KEY,
    funil_id        INTEGER NOT NULL REFERENCES funil (id) ON DELETE RESTRICT,
    nome            TEXT    NOT NULL CHECK (length(trim(nome)) > 0),
    posicao         INTEGER NOT NULL,
    -- dias na etapa ate' o negocio contar como parado; 0 = nunca
    dias_parado     INTEGER NOT NULL DEFAULT 0 CHECK (dias_parado BETWEEN 0 AND 365),
    arquivada_em    TEXT,
    rev             INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX etapa_funil ON etapa (funil_id, posicao);

CREATE TABLE motivo_perda (
    id              INTEGER PRIMARY KEY,
    nome            TEXT    NOT NULL CHECK (length(trim(nome)) > 0),
    posicao         INTEGER NOT NULL,
    -- 1 = quem escolhe escreve o porque (o "Outro")
    pede_texto      INTEGER NOT NULL DEFAULT 0 CHECK (pede_texto IN (0, 1)),
    ativo           INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1))
) STRICT;

CREATE TABLE negocio (
    id              INTEGER PRIMARY KEY,
    pessoa_id       INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE RESTRICT,
    etapa_id        INTEGER NOT NULL REFERENCES etapa (id) ON DELETE RESTRICT,
    titulo          TEXT    NOT NULL CHECK (length(trim(titulo)) > 0),
    valor_centavos  INTEGER NOT NULL DEFAULT 0 CHECK (valor_centavos BETWEEN 0 AND 1000000000000),
    -- AAAA-MM-DD ou vazio
    previsao        TEXT    NOT NULL DEFAULT '',
    responsavel_id  INTEGER REFERENCES usuario (id),
    estado          TEXT    NOT NULL DEFAULT 'aberto' CHECK (estado IN ('aberto', 'ganho', 'perdido')),
    motivo_perda_id INTEGER REFERENCES motivo_perda (id),
    motivo_texto    TEXT    NOT NULL DEFAULT '',
    fechado_em      TEXT,
    etapa_desde     TEXT    NOT NULL,
    rev             INTEGER NOT NULL DEFAULT 1,
    criado_em       TEXT    NOT NULL,
    criado_por      INTEGER REFERENCES usuario (id),
    atualizado_em   TEXT    NOT NULL,
    excluido_em     TEXT,
    -- so' o perdido tem motivo, e so' o aberto nao tem data de fechamento
    CHECK ((estado = 'perdido') = (motivo_perda_id IS NOT NULL)),
    CHECK ((estado = 'aberto') = (fechado_em IS NULL))
) STRICT;
CREATE INDEX negocio_etapa ON negocio (etapa_id, estado) WHERE excluido_em IS NULL;
CREATE INDEX negocio_pessoa ON negocio (pessoa_id) WHERE excluido_em IS NULL;
