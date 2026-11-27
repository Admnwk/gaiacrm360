-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- A mescla de duas fichas da mesma pessoa. A que sai e' excluida (logicamente) e aponta para a que fica; o que era
-- dela (contatos, enderecos, etiquetas, vinculos, negocios, tarefas, entradas) passa para a que fica, e o que foi
-- passado fica registrado para o desfazer devolver. Os eventos nao mudam (sao imutaveis): a linha do tempo da que
-- fica le tambem os da que saiu enquanto a mescla vale.
CREATE TABLE mescla (
    id              INTEGER PRIMARY KEY,
    ficou_id        INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE RESTRICT,
    saiu_id         INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE RESTRICT,
    -- JSON: os campos da que ficou antes e depois, e as linhas passadas (por tabela, os ids)
    registro        TEXT    NOT NULL CHECK (json_valid(registro)),
    feita_em        TEXT    NOT NULL,
    feita_por       INTEGER REFERENCES usuario (id),
    desfeita_em     TEXT,
    desfeita_por    INTEGER REFERENCES usuario (id),
    rev             INTEGER NOT NULL DEFAULT 1,
    CHECK (ficou_id <> saiu_id)
) STRICT;
-- uma ficha sai de uma mescla valendo por vez
CREATE UNIQUE INDEX mescla_saiu ON mescla (saiu_id) WHERE desfeita_em IS NULL;
CREATE INDEX mescla_ficou ON mescla (ficou_id) WHERE desfeita_em IS NULL;

ALTER TABLE pessoa ADD COLUMN mesclada_em INTEGER REFERENCES pessoa (id);
