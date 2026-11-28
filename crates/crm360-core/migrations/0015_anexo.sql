-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Anexos da ficha. O arquivo fica DENTRO do banco (cifrado como o resto, vai junto no backup e volta inteiro na
-- restauracao); nada vai para pasta ao lado. O nome e' so' para mostrar: ja' chega sem caminho e sem caractere
-- perigoso, e nenhum arquivo do disco usa esse nome. O tipo foi conferido pelos bytes. O mesmo arquivo (mesmo hash)
-- entra uma vez por ficha. O evento do anexo guarda o tipo e o tamanho, nunca o nome.
CREATE TABLE anexo (
    id              INTEGER PRIMARY KEY,
    pessoa_id       INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE RESTRICT,
    nome            TEXT    NOT NULL CHECK (length(nome) BETWEEN 1 AND 200),
    tipo            TEXT    NOT NULL CHECK (tipo IN ('pdf', 'png', 'jpeg', 'webp')),
    bytes           INTEGER NOT NULL CHECK (bytes > 0),
    sha256          TEXT    NOT NULL CHECK (length(sha256) = 64),
    criado_em       TEXT    NOT NULL,
    criado_por      INTEGER REFERENCES usuario (id),
    UNIQUE (pessoa_id, sha256)
) STRICT;

-- Os bytes, a parte: a lista de anexos nao le o arquivo.
CREATE TABLE anexo_conteudo (
    anexo_id        INTEGER PRIMARY KEY REFERENCES anexo (id) ON DELETE CASCADE,
    dados           BLOB    NOT NULL CHECK (length(dados) > 0)
) STRICT;
