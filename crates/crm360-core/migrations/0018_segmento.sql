-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Segmentos: uma pergunta salva sobre as pessoas, nunca uma lista de pessoas. A pergunta (JSON) so' fala de lista
-- fechada (estagio, tipo), etiqueta, chave de campo, numero de dias e id de usuario: nao tem titular. Quem roda ve
-- com a propria permissao e a propria mascara. Nada se apaga: arquivar tira da lista e libera o nome.
--
-- O segmento pronto (`padrao`) e' do sistema: de usuario nenhum, nome pelo catalogo, nao se altera nem se arquiva.
CREATE TABLE segmento (
    id              INTEGER PRIMARY KEY,
    nome            TEXT    NOT NULL CHECK (length(nome) BETWEEN 1 AND 60),
    -- o nome sem acento nem maiuscula, para o nome unico por usuario
    nome_chave      TEXT    NOT NULL,
    usuario_id      INTEGER REFERENCES usuario (id),
    compartilhado   INTEGER NOT NULL DEFAULT 0 CHECK (compartilhado IN (0, 1)),
    padrao          TEXT,
    definicao       TEXT    NOT NULL CHECK (json_valid(definicao) AND length(definicao) <= 8192),
    rev             INTEGER NOT NULL DEFAULT 1,
    criado_em       TEXT    NOT NULL,
    atualizado_em   TEXT    NOT NULL,
    arquivado_em    TEXT,
    -- o pronto nao e' de usuario nenhum e e' de todos; o outro e' de quem criou
    CHECK ((padrao IS NULL) = (usuario_id IS NOT NULL)),
    CHECK (padrao IS NULL OR (compartilhado = 1 AND arquivado_em IS NULL))
) STRICT;
CREATE UNIQUE INDEX segmento_nome ON segmento (usuario_id, nome_chave) WHERE arquivado_em IS NULL AND usuario_id IS NOT NULL;
CREATE UNIQUE INDEX segmento_padrao ON segmento (padrao) WHERE padrao IS NOT NULL;

CREATE TRIGGER segmento_padrao_nao_se_altera BEFORE UPDATE ON segmento WHEN OLD.padrao IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'segmento_padrao_nao_se_altera');
END;

CREATE TRIGGER segmento_nao_se_apaga BEFORE DELETE ON segmento
BEGIN
    SELECT RAISE(ABORT, 'segmento_nao_se_apaga');
END;

-- os prontos: o nome que a tela mostra vem do catalogo pelo codigo de `padrao`
INSERT INTO segmento (nome, nome_chave, usuario_id, compartilhado, padrao, definicao, criado_em, atualizado_em) VALUES
    ('Minhas pessoas', 'minhas pessoas', NULL, 1, 'minhas',
     '{"modo":"todos","condicoes":[{"tipo":"responsavel_eu"}]}',
     '2026-11-30T00:00:00Z', '2026-11-30T00:00:00Z'),
    ('Sem contato há 30 dias', 'sem contato ha 30 dias', NULL, 1, 'sem_contato_30',
     '{"modo":"todos","condicoes":[{"tipo":"sem_contato","dias":30},{"tipo":"estagio","nao":true,"valor":"inativo"}]}',
     '2026-11-30T00:00:00Z', '2026-11-30T00:00:00Z'),
    ('Com tarefa atrasada', 'com tarefa atrasada', NULL, 1, 'tarefa_atrasada',
     '{"modo":"todos","condicoes":[{"tipo":"tarefa_atrasada"}]}',
     '2026-11-30T00:00:00Z', '2026-11-30T00:00:00Z'),
    ('Interessados da semana', 'interessados da semana', NULL, 1, 'interessados_semana',
     '{"modo":"todos","condicoes":[{"tipo":"estagio","valor":"interessado"},{"tipo":"criada","dias":7}]}',
     '2026-11-30T00:00:00Z', '2026-11-30T00:00:00Z'),
    ('Sem responsável', 'sem responsavel', NULL, 1, 'sem_responsavel',
     '{"modo":"todos","condicoes":[{"tipo":"responsavel"}]}',
     '2026-11-30T00:00:00Z', '2026-11-30T00:00:00Z');
