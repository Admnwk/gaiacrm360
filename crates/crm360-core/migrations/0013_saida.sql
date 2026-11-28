-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Avisos para outro sistema (webhook de saida). A fila nasce da tabela `evento`: cada destino tem um cursor e a
-- rotina enfileira os eventos novos dos tipos que ele assina. Nenhuma tabela guarda o corpo enviado nem o que o outro
-- sistema respondeu por extenso: o corpo e' montado na hora da entrega, a partir do evento e da ficha de agora.

-- O destino. Nasce desligado. `segredo` assina cada envio e fica guardado porque a assinatura precisa do valor (a
-- cifra do banco inteiro protege o arquivo); a API nunca o devolve depois de criado ou girado.
CREATE TABLE saida_destino (
    id                      INTEGER PRIMARY KEY,
    nome                    TEXT    NOT NULL CHECK (length(trim(nome)) > 0),
    url                     TEXT    NOT NULL CHECK (length(url) BETWEEN 8 AND 2000),
    segredo                 TEXT    NOT NULL,
    segredo_anterior        TEXT    NOT NULL DEFAULT '',
    segredo_anterior_ate    TEXT,
    -- lista JSON dos tipos de evento assinados
    eventos                 TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(eventos)),
    -- 1 = o corpo leva nome, e-mail, telefone e titulos (escolha do administrador, com aviso)
    com_contato             INTEGER NOT NULL DEFAULT 0 CHECK (com_contato IN (0, 1)),
    -- 1 = o destino pode estar na rede interna (endereco privado, sem https)
    rede_interna            INTEGER NOT NULL DEFAULT 0 CHECK (rede_interna IN (0, 1)),
    ativo                   INTEGER NOT NULL DEFAULT 0 CHECK (ativo IN (0, 1)),
    -- por que esta desligado: '' (nunca ligado ou desligado pelo administrador), 'removido' (o outro sistema disse que
    -- o endereco nao existe mais), 'falhas' (dias seguidos sem nenhuma entrega)
    desligado_motivo        TEXT    NOT NULL DEFAULT '' CHECK (desligado_motivo IN ('', 'removido', 'falhas')),
    desligado_em            TEXT,
    -- o ultimo evento ja' olhado pela fila deste destino
    ultimo_evento           INTEGER NOT NULL DEFAULT 0,
    -- quando foi ligado pela ultima vez (conta os dias sem entrega a partir dai, se nunca entregou)
    ligado_em               TEXT,
    ultimo_sucesso_em       TEXT,
    falhas_seguidas         INTEGER NOT NULL DEFAULT 0,
    rev                     INTEGER NOT NULL DEFAULT 1,
    criado_em               TEXT    NOT NULL,
    atualizado_em           TEXT    NOT NULL,
    excluido_em             TEXT
) STRICT;

-- Uma entrega: um evento para um destino. `msg_id` e' o mesmo em todas as tentativas (o outro sistema descarta a
-- repetida por ele).
CREATE TABLE saida_entrega (
    id              INTEGER PRIMARY KEY,
    destino_id      INTEGER NOT NULL REFERENCES saida_destino (id) ON DELETE RESTRICT,
    -- NULL = o teste do botao Testar (nao vem de evento)
    evento_id       INTEGER REFERENCES evento (id) ON DELETE RESTRICT,
    tipo            TEXT    NOT NULL,
    msg_id          TEXT    NOT NULL UNIQUE,
    estado          TEXT    NOT NULL DEFAULT 'pendente'
                    CHECK (estado IN ('pendente', 'enviando', 'entregue', 'falhou', 'cancelada')),
    tentativas      INTEGER NOT NULL DEFAULT 0,
    proxima_em      TEXT    NOT NULL,
    reservada_ate   TEXT,
    -- a ultima resposta: o numero que o outro sistema devolveu (NULL = sem resposta) e o codigo do resultado
    ultima_resposta INTEGER,
    ultimo_codigo   TEXT    NOT NULL DEFAULT '',
    criada_em       TEXT    NOT NULL,
    encerrada_em    TEXT,
    UNIQUE (destino_id, evento_id)
) STRICT;
CREATE INDEX saida_entrega_fila ON saida_entrega (estado, proxima_em);
CREATE INDEX saida_entrega_destino ON saida_entrega (destino_id, id);

-- O registro de cada tentativa (o que a tela mostra). Guarda as mais novas de cada destino.
CREATE TABLE saida_tentativa (
    id              INTEGER PRIMARY KEY,
    destino_id      INTEGER NOT NULL REFERENCES saida_destino (id) ON DELETE RESTRICT,
    entrega_id      INTEGER NOT NULL REFERENCES saida_entrega (id) ON DELETE CASCADE,
    numero          INTEGER NOT NULL,
    em              TEXT    NOT NULL,
    resposta        INTEGER,
    codigo          TEXT    NOT NULL,
    duracao_ms      INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX saida_tentativa_destino ON saida_tentativa (destino_id, id);
