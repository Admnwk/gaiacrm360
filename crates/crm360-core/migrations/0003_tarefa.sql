-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Tarefas.
--
-- O dia e a hora sao do fuso da organizacao, e nao um instante: uma tarefa "para sexta" vale a sexta inteira, e o
-- dia nao muda se o fuso mudar. O dia e' obrigatorio (tarefa sem prazo e' tarefa esquecida); a hora e' opcional.
-- A pessoa vem do negocio quando ha' negocio. Nada se apaga: a tarefa se exclui logicamente, e cada mudanca e' um
-- evento (so' insercao).

CREATE TABLE tarefa (
    id              INTEGER PRIMARY KEY,
    titulo          TEXT    NOT NULL CHECK (length(trim(titulo)) > 0),
    tipo            TEXT    NOT NULL CHECK (tipo IN ('ligacao', 'whatsapp', 'email', 'reuniao', 'visita', 'outra')),
    -- AAAA-MM-DD
    dia             TEXT    NOT NULL CHECK (length(dia) = 10),
    -- HH:MM ou vazio (o dia todo)
    hora            TEXT    NOT NULL DEFAULT '' CHECK (hora = '' OR length(hora) = 5),
    pessoa_id       INTEGER REFERENCES pessoa (id) ON DELETE RESTRICT,
    negocio_id      INTEGER REFERENCES negocio (id) ON DELETE RESTRICT,
    responsavel_id  INTEGER NOT NULL REFERENCES usuario (id),
    estado          TEXT    NOT NULL DEFAULT 'aberta' CHECK (estado IN ('aberta', 'feita')),
    resultado       TEXT    NOT NULL DEFAULT '',
    concluida_em    TEXT,
    concluida_por   INTEGER REFERENCES usuario (id),
    rev             INTEGER NOT NULL DEFAULT 1,
    criado_em       TEXT    NOT NULL,
    criado_por      INTEGER REFERENCES usuario (id),
    atualizado_em   TEXT    NOT NULL,
    excluido_em     TEXT,
    -- so' a feita tem data de conclusao
    CHECK ((estado = 'feita') = (concluida_em IS NOT NULL)),
    -- negocio sem pessoa nao existe
    CHECK (negocio_id IS NULL OR pessoa_id IS NOT NULL)
) STRICT;
CREATE INDEX tarefa_aberta ON tarefa (responsavel_id, dia) WHERE estado = 'aberta' AND excluido_em IS NULL;
CREATE INDEX tarefa_pessoa ON tarefa (pessoa_id) WHERE excluido_em IS NULL;
CREATE INDEX tarefa_negocio ON tarefa (negocio_id) WHERE excluido_em IS NULL;
