-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Modelos de mensagem do WhatsApp. O texto leva variaveis de uma lista fechada; a finalidade diz para que serve a
-- mensagem (e, pela base legal dela, se pede consentimento). Nada se apaga: desativar tira o modelo da lista de quem
-- envia, e a linha do tempo continua dizendo qual modelo foi usado. A mensagem em si nao se guarda: o sistema so'
-- monta o link, e o evento registra o modelo, nunca o texto.
CREATE TABLE modelo_mensagem (
    id              INTEGER PRIMARY KEY,
    nome            TEXT    NOT NULL CHECK (length(nome) BETWEEN 1 AND 60),
    finalidade_id   INTEGER NOT NULL REFERENCES finalidade (id) ON DELETE RESTRICT,
    corpo           TEXT    NOT NULL CHECK (length(trim(corpo)) BETWEEN 1 AND 1000),
    ativo           INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    rev             INTEGER NOT NULL DEFAULT 1,
    criado_em       TEXT    NOT NULL,
    criado_por      INTEGER REFERENCES usuario (id),
    atualizado_em   TEXT    NOT NULL,
    atualizado_por  INTEGER REFERENCES usuario (id)
) STRICT;
