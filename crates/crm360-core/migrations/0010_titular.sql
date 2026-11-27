-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Direitos do titular (LGPD arts. 16, 18 e 19).
--
-- O pedido do titular: o que pediu (art. 18), quando chegou e o prazo de resposta (art. 19 II: 15 dias, que a
-- organizacao pode mudar), e como foi respondido. Fica para sempre (e' a prova de que o pedido foi atendido) e nao
-- tem texto livre: quem identifica a pessoa e' a ficha. A eliminacao so' se atende anonimizando a ficha.
CREATE TABLE pedido_titular (
    id              INTEGER PRIMARY KEY,
    pessoa_id       INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE RESTRICT,
    tipo            TEXT    NOT NULL CHECK (tipo IN ('confirmacao', 'acesso', 'correcao', 'eliminacao',
                        'portabilidade', 'informacao', 'revogacao', 'oposicao')),
    canal           TEXT    NOT NULL CHECK (canal IN ('presencial', 'telefone', 'email', 'whatsapp', 'carta')),
    -- AAAA-MM-DD no fuso da organizacao: o dia em que o pedido chegou e o ultimo dia para responder
    recebido_em     TEXT    NOT NULL CHECK (length(recebido_em) = 10),
    prazo           TEXT    NOT NULL CHECK (length(prazo) = 10 AND prazo >= recebido_em),
    estado          TEXT    NOT NULL DEFAULT 'aberto' CHECK (estado IN ('aberto', 'atendido', 'recusado')),
    motivo_recusa   TEXT    CHECK (motivo_recusa IN ('identidade', 'nao_e_titular', 'retencao_legal', 'outro')),
    resolvido_em    TEXT,
    resolvido_por   INTEGER REFERENCES usuario (id),
    rev             INTEGER NOT NULL DEFAULT 1,
    criado_em       TEXT    NOT NULL,
    criado_por      INTEGER REFERENCES usuario (id),
    CHECK ((estado = 'aberto') = (resolvido_em IS NULL)),
    CHECK ((estado = 'recusado') = (motivo_recusa IS NOT NULL))
) STRICT;
CREATE INDEX pedido_titular_aberto ON pedido_titular (prazo, id) WHERE estado = 'aberto';
CREATE INDEX pedido_titular_pessoa ON pedido_titular (pessoa_id, id);

-- So' o estado muda (de aberto para atendido ou recusado), uma vez.
CREATE TRIGGER pedido_titular_nao_se_altera BEFORE UPDATE ON pedido_titular
WHEN NOT (
    OLD.estado = 'aberto' AND NEW.estado <> 'aberto'
    AND NEW.id = OLD.id AND NEW.pessoa_id = OLD.pessoa_id AND NEW.tipo = OLD.tipo AND NEW.canal = OLD.canal
    AND NEW.recebido_em = OLD.recebido_em AND NEW.prazo = OLD.prazo AND NEW.criado_em = OLD.criado_em
    AND NEW.criado_por IS OLD.criado_por
)
BEGIN
    SELECT RAISE(ABORT, 'pedido_titular_nao_se_altera');
END;

CREATE TRIGGER pedido_titular_nao_se_apaga BEFORE DELETE ON pedido_titular
BEGIN
    SELECT RAISE(ABORT, 'pedido_titular_nao_se_apaga');
END;

-- A lista de supressao: quem pediu a eliminacao nao volta pela planilha, e o envio novo dele pelo formulario chega
-- com aviso. Guarda so' impressoes (HMAC com uma chave derivada da chave do banco) do documento e dos contatos,
-- nunca o valor, e as fichas anonimizadas, para refazer a anonimizacao se um backup de antes for restaurado. A lista
-- tambem vai para um arquivo ao lado do banco (`<banco>.supressao`), que a restauracao nao troca. `marca` e' o
-- nome do registro nos dois lugares.
CREATE TABLE supressao (
    id              INTEGER PRIMARY KEY,
    marca           TEXT    NOT NULL UNIQUE,
    em              TEXT    NOT NULL,
    -- JSON: os ids das fichas anonimizadas
    pessoas         TEXT    NOT NULL CHECK (json_valid(pessoas))
) STRICT;

CREATE TABLE supressao_chave (
    impressao       TEXT    NOT NULL,
    supressao_id    INTEGER NOT NULL REFERENCES supressao (id) ON DELETE RESTRICT,
    PRIMARY KEY (impressao, supressao_id)
) STRICT, WITHOUT ROWID;

CREATE TRIGGER supressao_nao_se_altera BEFORE UPDATE ON supressao
BEGIN
    SELECT RAISE(ABORT, 'supressao_nao_se_altera');
END;

CREATE TRIGGER supressao_nao_se_apaga BEFORE DELETE ON supressao
BEGIN
    SELECT RAISE(ABORT, 'supressao_nao_se_apaga');
END;

CREATE TRIGGER supressao_chave_nao_se_altera BEFORE UPDATE ON supressao_chave
BEGIN
    SELECT RAISE(ABORT, 'supressao_nao_se_altera');
END;

CREATE TRIGGER supressao_chave_nao_se_apaga BEFORE DELETE ON supressao_chave
BEGIN
    SELECT RAISE(ABORT, 'supressao_nao_se_apaga');
END;

-- Quando a ficha e o envio foram anonimizados: nada volta (a ficha nao reabre, o envio nao volta para a fila).
ALTER TABLE pessoa ADD COLUMN anonimizada_em TEXT;
ALTER TABLE entrada ADD COLUMN anonimizada_em TEXT;
