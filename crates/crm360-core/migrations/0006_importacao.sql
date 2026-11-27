-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- A importacao de planilha. Cada arquivo importado e' um lote: guarda o que entrou, quem e quando, e as fichas criadas
-- apontam para ele. Desfazer o lote exclui (exclusao logica) as fichas dele que nao ganharam movimento depois.
CREATE TABLE importacao (
    id              INTEGER PRIMARY KEY,
    arquivo         TEXT    NOT NULL DEFAULT '',
    -- SHA-256 do arquivo: o mesmo arquivo de novo aparece como "ja' importado em ..."
    arquivo_hash    TEXT    NOT NULL,
    linhas          INTEGER NOT NULL,
    criadas         INTEGER NOT NULL,
    duplicadas      INTEGER NOT NULL,
    erros           INTEGER NOT NULL,
    -- JSON: o campo escolhido para cada coluna
    mapa            TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(mapa)),
    feita_em        TEXT    NOT NULL,
    feita_por       INTEGER REFERENCES usuario (id),
    desfeita_em     TEXT,
    desfeita_por    INTEGER REFERENCES usuario (id),
    rev             INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX importacao_hash ON importacao (arquivo_hash);

ALTER TABLE pessoa ADD COLUMN importacao_id INTEGER REFERENCES importacao (id);
CREATE INDEX pessoa_importacao ON pessoa (importacao_id) WHERE importacao_id IS NOT NULL;
