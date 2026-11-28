-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Livro de incidentes de seguranca (LGPD art. 48; regulamento de comunicacao de incidente da ANPD, art. 10).
--
-- TODO incidente fica registrado, comunicado ou nao, por no minimo 5 anos contados do registro (`guardar_ate`). O
-- livro e' so' de insercao: o incidente guarda o que se sabia ao registrar (o dia do conhecimento, de onde os prazos
-- contam, e se a organizacao se declarava de pequeno porte, o que dobra os prazos) e cada passo (avaliacao,
-- comunicados, declaracao, complemento, decisao de nao comunicar, encerramento) e' uma linha nova: o retrato de agora
-- sai do passo mais novo de cada tipo, e a historia inteira fica. Nada se muda nem se apaga, e nao ha' expurgo: 5
-- anos e' o piso. `marca` identifica a linha no arquivo ao lado do banco (`<banco>.incidentes`), que devolve ao banco
-- restaurado de um backup de antes o que foi registrado depois dele.
CREATE TABLE incidente (
    id              INTEGER PRIMARY KEY,
    marca           TEXT    NOT NULL UNIQUE,
    titulo          TEXT    NOT NULL CHECK (length(titulo) BETWEEN 1 AND 120),
    -- AAAA-MM-DD no fuso da organizacao
    conhecido_em    TEXT    NOT NULL CHECK (length(conhecido_em) = 10),
    ocorrido_em     TEXT    CHECK (ocorrido_em IS NULL OR (length(ocorrido_em) = 10 AND ocorrido_em <= conhecido_em)),
    pequeno_porte   INTEGER NOT NULL CHECK (pequeno_porte IN (0, 1)),
    guardar_ate     TEXT    NOT NULL CHECK (length(guardar_ate) = 10 AND guardar_ate > conhecido_em),
    registrado_em   TEXT    NOT NULL,
    registrado_por  INTEGER REFERENCES usuario (id)
) STRICT;

CREATE TABLE incidente_passo (
    id              INTEGER PRIMARY KEY,
    marca           TEXT    NOT NULL UNIQUE,
    incidente_id    INTEGER NOT NULL REFERENCES incidente (id) ON DELETE RESTRICT,
    tipo            TEXT    NOT NULL CHECK (tipo IN ('avaliacao', 'comunicado_anpd', 'comunicado_titulares',
                        'declaracao_titulares', 'complemento_anpd', 'sem_comunicacao', 'encerrado')),
    dados           TEXT    NOT NULL CHECK (json_valid(dados)),
    em              TEXT    NOT NULL,
    por             INTEGER REFERENCES usuario (id)
) STRICT;
CREATE INDEX incidente_passo_do ON incidente_passo (incidente_id, id);

CREATE TRIGGER incidente_nao_se_altera BEFORE UPDATE ON incidente
BEGIN
    SELECT RAISE(ABORT, 'incidente_nao_se_altera');
END;

CREATE TRIGGER incidente_nao_se_apaga BEFORE DELETE ON incidente
BEGIN
    SELECT RAISE(ABORT, 'incidente_nao_se_apaga');
END;

CREATE TRIGGER incidente_passo_nao_se_altera BEFORE UPDATE ON incidente_passo
BEGIN
    SELECT RAISE(ABORT, 'incidente_nao_se_altera');
END;

CREATE TRIGGER incidente_passo_nao_se_apaga BEFORE DELETE ON incidente_passo
BEGIN
    SELECT RAISE(ABORT, 'incidente_nao_se_apaga');
END;
