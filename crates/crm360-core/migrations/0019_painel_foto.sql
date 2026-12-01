-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- A foto diaria do funil: quantos negocios abertos, quanto valor e quantos parados havia em cada etapa, por
-- responsavel, no dia da organizacao. O servidor refaz a foto do dia que corre a cada 10 minutos; a ultima do dia
-- fica. So' numeros, ids e dias: nenhum titular dentro.
--
-- `painel_foto` diz que o dia TEM foto: dia com foto e sem linha em `painel_dia` = funil vazio (zero); dia sem
-- `painel_foto` = o programa nao estava no ar (sem foto, que nao e' zero).
CREATE TABLE painel_foto (
    dia             TEXT    PRIMARY KEY CHECK (dia GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    tirada_em       TEXT    NOT NULL
) STRICT;

CREATE TABLE painel_dia (
    id              INTEGER PRIMARY KEY,
    dia             TEXT    NOT NULL REFERENCES painel_foto (dia) ON DELETE CASCADE,
    funil_id        INTEGER NOT NULL REFERENCES funil (id),
    etapa_id        INTEGER NOT NULL REFERENCES etapa (id),
    responsavel_id  INTEGER REFERENCES usuario (id),
    abertos         INTEGER NOT NULL CHECK (abertos > 0),
    valor_centavos  INTEGER NOT NULL,
    parados         INTEGER NOT NULL CHECK (parados BETWEEN 0 AND abertos)
) STRICT;
CREATE INDEX painel_dia_funil ON painel_dia (funil_id, dia);
CREATE INDEX painel_dia_dia ON painel_dia (dia);
