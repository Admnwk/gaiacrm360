-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- A fila de entradas em "quem viu" (LGPD arts. 37 e 46): quem tria ve o nome, o telefone, o e-mail e o documento de
-- quem mandou, entao cada entrada que vem na tela fica registrada como a ficha aberta (migracao 11).
--
-- Uma linha por usuario, entrada e dia, com a primeira e a ultima vez e quantas vezes. So' ids, datas e contas. A
-- linha so' cresce e nao se apaga antes de completar um ano contado do registro mais novo da tabela.
CREATE TABLE visto_entrada (
    -- AAAA-MM-DD no fuso da organizacao
    dia             TEXT    NOT NULL CHECK (length(dia) = 10),
    usuario_id      INTEGER NOT NULL REFERENCES usuario (id) ON DELETE RESTRICT,
    entrada_id      INTEGER NOT NULL REFERENCES entrada (id) ON DELETE RESTRICT,
    vezes           INTEGER NOT NULL CHECK (vezes >= 1),
    primeiro_em     TEXT    NOT NULL,
    ultimo_em       TEXT    NOT NULL CHECK (ultimo_em >= primeiro_em),
    PRIMARY KEY (dia, usuario_id, entrada_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX visto_entrada_entrada ON visto_entrada (entrada_id, dia);
CREATE INDEX visto_entrada_usuario ON visto_entrada (usuario_id, dia);

CREATE TRIGGER visto_entrada_so_cresce BEFORE UPDATE ON visto_entrada
WHEN NOT (
    NEW.dia = OLD.dia AND NEW.usuario_id = OLD.usuario_id AND NEW.entrada_id = OLD.entrada_id
    AND NEW.vezes >= OLD.vezes AND NEW.primeiro_em = OLD.primeiro_em AND NEW.ultimo_em >= OLD.ultimo_em
)
BEGIN
    SELECT RAISE(ABORT, 'visto_so_cresce');
END;

CREATE TRIGGER visto_entrada_na_guarda BEFORE DELETE ON visto_entrada
WHEN OLD.dia >= date((SELECT MAX(dia) FROM visto_entrada), '-365 days')
BEGIN
    SELECT RAISE(ABORT, 'visto_na_guarda');
END;
