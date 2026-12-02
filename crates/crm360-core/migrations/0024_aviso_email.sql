-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Os avisos por e-mail que cada usuario quer: NULL = o padrao (ligado para quem pode triar a fila).
ALTER TABLE usuario ADD COLUMN aviso_lead INTEGER CHECK (aviso_lead IN (0, 1));
ALTER TABLE usuario ADD COLUMN aviso_resumo INTEGER CHECK (aviso_resumo IN (0, 1));

-- A fila dos avisos por e-mail. NUNCA guarda o texto: ele e' montado no envio com os numeros de agora (e nunca leva
-- dado de cliente). `chave` faz o aviso unico: o resumo, pelo dia local (AAAA-MM-DD); o de entradas, pelo instante
-- em que foi criado. `desde` (so' no de entradas) = conta as entradas recebidas depois dele.
CREATE TABLE aviso_email (
    id              INTEGER PRIMARY KEY,
    tipo            TEXT    NOT NULL CHECK (tipo IN ('lead', 'resumo')),
    usuario_id      INTEGER NOT NULL REFERENCES usuario (id) ON DELETE CASCADE,
    chave           TEXT    NOT NULL,
    desde           TEXT,
    estado          TEXT    NOT NULL DEFAULT 'pendente'
                    CHECK (estado IN ('pendente', 'enviando', 'enviado', 'falhou', 'cancelado')),
    tentativas      INTEGER NOT NULL DEFAULT 0,
    proxima_em      TEXT    NOT NULL,
    reservado_ate   TEXT,
    message_id      TEXT,
    codigo          TEXT    NOT NULL DEFAULT '',
    resposta        INTEGER,
    criado_em       TEXT    NOT NULL,
    atualizado_em   TEXT    NOT NULL,
    UNIQUE (tipo, usuario_id, chave)
) STRICT;

CREATE INDEX aviso_email_fila ON aviso_email (estado, proxima_em);
CREATE INDEX aviso_email_usuario ON aviso_email (usuario_id, tipo, id);
