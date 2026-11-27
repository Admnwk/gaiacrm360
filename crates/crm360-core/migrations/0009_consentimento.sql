-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Finalidades, termos e consentimentos (LGPD arts. 7, 8 e 37).
--
-- A finalidade e' o "para que" o dado e' usado, com a base legal (art. 7) e o registro da operacao (art. 37): que
-- dados, por quanto tempo, quem acessa, com quem se compartilha. Duas nascem com a instalacao (`sistema`):
-- `atendimento` (responder a quem pediu contato, art. 7 V) e `marketing` (ofertas, so' com consentimento, art. 7 I).
-- Os textos delas saem do catalogo na primeira partida (`rev = 0` = ainda sem texto).
--
-- O termo e' o texto que a pessoa le antes de consentir. Cada versao fica para sempre (o controlador prova o que a
-- pessoa viu, art. 8 par. 2): publicar texto novo cria outra versao, nunca muda a anterior. `pede_renovar` = a
-- mudanca altera a finalidade e quem consentiu antes precisa consentir de novo (art. 8 par. 6).
--
-- O consentimento e' so' de insercao: conceder e revogar sao linhas; o estado de agora e' a linha mais nova (maior
-- id) da pessoa naquela finalidade. Revogar sem ter concedido vale (recusa explicita, art. 8 par. 5). Nao ha' IP nem
-- texto livre: nada aqui precisa ser apagado quando o titular pede a eliminacao.

CREATE TABLE finalidade (
    id              INTEGER PRIMARY KEY,
    sistema         TEXT    UNIQUE CHECK (sistema IN ('atendimento', 'marketing')),
    nome            TEXT    NOT NULL,
    -- para que o dado e' usado, em linguagem de quem le
    descricao       TEXT    NOT NULL DEFAULT '',
    -- quais dados
    dados           TEXT    NOT NULL DEFAULT '',
    base_legal      TEXT    NOT NULL CHECK (base_legal IN (
                        'consentimento', 'obrigacao_legal', 'politica_publica', 'pesquisa', 'contrato',
                        'exercicio_de_direitos', 'protecao_da_vida', 'tutela_da_saude', 'interesse_legitimo',
                        'protecao_do_credito')),
    retencao        TEXT    NOT NULL DEFAULT '',
    acesso          TEXT    NOT NULL DEFAULT '',
    compartilhamento TEXT   NOT NULL DEFAULT '',
    ativo           INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    rev             INTEGER NOT NULL DEFAULT 1,
    criado_em       TEXT    NOT NULL,
    atualizado_em   TEXT    NOT NULL,
    CHECK (rev = 0 OR length(trim(nome)) > 0)
) STRICT;

CREATE TABLE termo (
    id              INTEGER PRIMARY KEY,
    finalidade_id   INTEGER NOT NULL REFERENCES finalidade (id) ON DELETE RESTRICT,
    versao          INTEGER NOT NULL CHECK (versao >= 1),
    texto           TEXT    NOT NULL CHECK (length(trim(texto)) > 0),
    pede_renovar    INTEGER NOT NULL DEFAULT 0 CHECK (pede_renovar IN (0, 1)),
    publicado_em    TEXT    NOT NULL,
    publicado_por   INTEGER REFERENCES usuario (id),
    UNIQUE (finalidade_id, versao)
) STRICT;

CREATE TRIGGER termo_nao_se_altera BEFORE UPDATE ON termo
BEGIN
    SELECT RAISE(ABORT, 'termo_nao_se_altera');
END;

CREATE TRIGGER termo_nao_se_apaga BEFORE DELETE ON termo
BEGIN
    SELECT RAISE(ABORT, 'termo_nao_se_apaga');
END;

CREATE TABLE consentimento (
    id              INTEGER PRIMARY KEY,
    pessoa_id       INTEGER NOT NULL REFERENCES pessoa (id) ON DELETE RESTRICT,
    finalidade_id   INTEGER NOT NULL REFERENCES finalidade (id) ON DELETE RESTRICT,
    acao            TEXT    NOT NULL CHECK (acao IN ('concede', 'revoga')),
    -- o termo que a pessoa viu (so' no conceder)
    termo_id        INTEGER REFERENCES termo (id) ON DELETE RESTRICT,
    canal           TEXT    NOT NULL
                    CHECK (canal IN ('formulario', 'integracao', 'presencial', 'telefone', 'email', 'whatsapp')),
    -- por que revogou (so' no revogar)
    motivo          TEXT    CHECK (motivo IN ('pedido_do_titular', 'descadastro', 'reclamacao', 'outro')),
    -- o envio de onde veio, quando veio de um formulario ou de outro sistema
    entrada_id      INTEGER REFERENCES entrada (id) ON DELETE RESTRICT,
    em              TEXT    NOT NULL,
    usuario_id      INTEGER REFERENCES usuario (id),
    CHECK ((acao = 'concede') = (termo_id IS NOT NULL)),
    CHECK ((acao = 'revoga') = (motivo IS NOT NULL))
) STRICT;
CREATE INDEX consentimento_pessoa ON consentimento (pessoa_id, finalidade_id, id);

-- o termo tem de ser da mesma finalidade
CREATE TRIGGER consentimento_termo_da_finalidade BEFORE INSERT ON consentimento
WHEN NEW.termo_id IS NOT NULL
     AND NOT EXISTS (SELECT 1 FROM termo WHERE id = NEW.termo_id AND finalidade_id = NEW.finalidade_id)
BEGIN
    SELECT RAISE(ABORT, 'consentimento_termo_de_outra_finalidade');
END;

CREATE TRIGGER consentimento_nao_se_altera BEFORE UPDATE ON consentimento
BEGIN
    SELECT RAISE(ABORT, 'consentimento_nao_se_altera');
END;

CREATE TRIGGER consentimento_nao_se_apaga BEFORE DELETE ON consentimento
BEGIN
    SELECT RAISE(ABORT, 'consentimento_nao_se_apaga');
END;

INSERT INTO finalidade (sistema, nome, base_legal, rev, criado_em, atualizado_em)
VALUES ('atendimento', '', 'contrato', 0, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
       ('marketing', '', 'consentimento', 0, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
        strftime('%Y-%m-%dT%H:%M:%SZ', 'now'));

-- O texto do termo sai do canal e vai para a finalidade `marketing`: um texto so', com versoes. Os textos que os
-- canais ja' mostraram viram as versoes, na ordem em que apareceram pela primeira vez.
INSERT INTO termo (finalidade_id, versao, texto, publicado_em)
SELECT (SELECT id FROM finalidade WHERE sistema = 'marketing'),
       ROW_NUMBER() OVER (ORDER BY primeiro, texto), texto, primeiro
FROM (
    SELECT texto, min(em) AS primeiro FROM (
        SELECT texto_termo AS texto, atualizado_em AS em FROM origem_entrada WHERE trim(texto_termo) <> ''
        UNION ALL
        SELECT texto_termo, recebida_em FROM entrada WHERE marketing = 1 AND trim(texto_termo) <> ''
    ) GROUP BY texto
);

ALTER TABLE origem_entrada ADD COLUMN pede_marketing INTEGER NOT NULL DEFAULT 0 CHECK (pede_marketing IN (0, 1));
UPDATE origem_entrada SET pede_marketing = 1 WHERE trim(texto_termo) <> '';
ALTER TABLE origem_entrada DROP COLUMN texto_termo;
ALTER TABLE origem_entrada DROP COLUMN versao_termo;

-- a entrada aponta o termo que a pessoa viu (o texto continua guardado, no termo)
ALTER TABLE entrada ADD COLUMN termo_id INTEGER REFERENCES termo (id) ON DELETE RESTRICT;
UPDATE entrada SET termo_id = (
    SELECT t.id FROM termo t JOIN finalidade f ON f.id = t.finalidade_id
    WHERE f.sistema = 'marketing' AND t.texto = entrada.texto_termo
)
WHERE marketing = 1;
UPDATE entrada SET marketing = 0 WHERE marketing = 1 AND termo_id IS NULL;
ALTER TABLE entrada DROP COLUMN texto_termo;
ALTER TABLE entrada DROP COLUMN versao_termo;

-- quem ja' aceitou marketing pelo formulario e teve a entrada aceita ou juntada passa a ter o consentimento
INSERT INTO consentimento (pessoa_id, finalidade_id, acao, termo_id, canal, entrada_id, em, usuario_id)
SELECT e.pessoa_id, t.finalidade_id, 'concede', e.termo_id,
       CASE o.tipo WHEN 'webhook' THEN 'integracao' ELSE 'formulario' END,
       e.id, e.decidida_em, e.decidida_por
FROM entrada e
JOIN termo t ON t.id = e.termo_id
JOIN origem_entrada o ON o.id = e.origem_id
WHERE e.marketing = 1 AND e.estado IN ('aceita', 'juntada') AND e.pessoa_id IS NOT NULL
      AND e.decidida_em IS NOT NULL
ORDER BY e.decidida_em, e.id;
