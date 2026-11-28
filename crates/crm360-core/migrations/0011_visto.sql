-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Quem viu dado pessoal sem mascara (LGPD arts. 37 e 46): para responder "quem acessou o que" num incidente.
--
-- Uma linha por usuario, ficha e dia (a primeira e a ultima vez e quantas vezes) e, da lista de pessoas, uma linha
-- por usuario e dia (quantas consultas e quantas linhas com contato sem mascara). So' guarda ids, datas e contas.
-- A linha so' cresce (o usuario, a ficha e o dia nao mudam, as contas nao voltam atras) e nao se apaga antes de
-- completar um ano contado do registro mais novo da tabela: a guarda nao depende do relogio de quem apaga.
CREATE TABLE visto_ficha (
    -- AAAA-MM-DD no fuso da organizacao
    dia             TEXT    NOT NULL CHECK (length(dia) = 10),
    usuario_id      INTEGER NOT NULL REFERENCES usuario (id) ON DELETE RESTRICT,
    pessoa_id       INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE RESTRICT,
    vezes           INTEGER NOT NULL CHECK (vezes >= 1),
    primeiro_em     TEXT    NOT NULL,
    ultimo_em       TEXT    NOT NULL CHECK (ultimo_em >= primeiro_em),
    PRIMARY KEY (dia, usuario_id, pessoa_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX visto_ficha_pessoa ON visto_ficha (pessoa_id, dia);
CREATE INDEX visto_ficha_usuario ON visto_ficha (usuario_id, dia);

CREATE TABLE visto_lista (
    dia             TEXT    NOT NULL CHECK (length(dia) = 10),
    usuario_id      INTEGER NOT NULL REFERENCES usuario (id) ON DELETE RESTRICT,
    consultas       INTEGER NOT NULL CHECK (consultas >= 1),
    linhas          INTEGER NOT NULL CHECK (linhas >= 0),
    primeiro_em     TEXT    NOT NULL,
    ultimo_em       TEXT    NOT NULL CHECK (ultimo_em >= primeiro_em),
    PRIMARY KEY (dia, usuario_id)
) STRICT, WITHOUT ROWID;

CREATE TRIGGER visto_ficha_so_cresce BEFORE UPDATE ON visto_ficha
WHEN NOT (
    NEW.dia = OLD.dia AND NEW.usuario_id = OLD.usuario_id AND NEW.pessoa_id = OLD.pessoa_id
    AND NEW.vezes >= OLD.vezes AND NEW.primeiro_em = OLD.primeiro_em AND NEW.ultimo_em >= OLD.ultimo_em
)
BEGIN
    SELECT RAISE(ABORT, 'visto_so_cresce');
END;

CREATE TRIGGER visto_lista_so_cresce BEFORE UPDATE ON visto_lista
WHEN NOT (
    NEW.dia = OLD.dia AND NEW.usuario_id = OLD.usuario_id AND NEW.consultas >= OLD.consultas
    AND NEW.linhas >= OLD.linhas AND NEW.primeiro_em = OLD.primeiro_em AND NEW.ultimo_em >= OLD.ultimo_em
)
BEGIN
    SELECT RAISE(ABORT, 'visto_so_cresce');
END;

CREATE TRIGGER visto_ficha_na_guarda BEFORE DELETE ON visto_ficha
WHEN OLD.dia >= date((SELECT MAX(dia) FROM visto_ficha), '-365 days')
BEGIN
    SELECT RAISE(ABORT, 'visto_na_guarda');
END;

CREATE TRIGGER visto_lista_na_guarda BEFORE DELETE ON visto_lista
WHEN OLD.dia >= date((SELECT MAX(dia) FROM visto_lista), '-365 days')
BEGIN
    SELECT RAISE(ABORT, 'visto_na_guarda');
END;
