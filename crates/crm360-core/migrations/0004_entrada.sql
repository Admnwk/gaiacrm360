-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- A fila de entrada: o que chega de fora (formulario do site, outro sistema) antes de virar ficha.
--
-- Um envio nao e' uma pessoa: a ficha so' nasce quando alguem aceita. A entrada nunca se apaga; a decisao (aceitar,
-- juntar a uma ficha, descartar com motivo) fica nela, com quem e quando, e o descarte pode ser reaberto.

-- O canal de entrada. Nasce desligado. `chave` vai no endereco publico (nao e' segredo); `segredo` assina o envio
-- do webhook e fica guardado porque a conferencia precisa do valor (a cifra do banco inteiro protege o arquivo).
CREATE TABLE origem_entrada (
    id                      INTEGER PRIMARY KEY,
    tipo                    TEXT    NOT NULL CHECK (tipo IN ('formulario', 'webhook')),
    nome                    TEXT    NOT NULL CHECK (length(trim(nome)) > 0),
    chave                   TEXT    NOT NULL UNIQUE,
    ativo                   INTEGER NOT NULL DEFAULT 0 CHECK (ativo IN (0, 1)),
    segredo                 TEXT    NOT NULL DEFAULT '',
    -- depois de girar, o segredo anterior vale ate' `segredo_anterior_ate` (o outro sistema troca sem perder envio)
    segredo_anterior        TEXT    NOT NULL DEFAULT '',
    segredo_anterior_ate    TEXT,
    texto_termo             TEXT    NOT NULL DEFAULT '',
    versao_termo            INTEGER NOT NULL DEFAULT 0,
    rev                     INTEGER NOT NULL DEFAULT 1,
    criado_em               TEXT    NOT NULL,
    atualizado_em           TEXT    NOT NULL,
    excluido_em             TEXT
) STRICT;

CREATE TABLE entrada (
    id              INTEGER PRIMARY KEY,
    origem_id       INTEGER NOT NULL REFERENCES origem_entrada (id) ON DELETE RESTRICT,
    -- o id do envio dado por quem manda (webhook-id) ou o carimbo do formulario: o mesmo envio entra uma vez so'
    ref_externa     TEXT    NOT NULL DEFAULT '',
    recebida_em     TEXT    NOT NULL,
    nome            TEXT    NOT NULL CHECK (length(trim(nome)) > 0),
    documento       TEXT    NOT NULL DEFAULT '',
    telefone        TEXT    NOT NULL DEFAULT '',
    -- chave de comparacao (vazia se o valor nao serviu: o valor fica como veio, com aviso)
    telefone_chave  TEXT    NOT NULL DEFAULT '',
    email           TEXT    NOT NULL DEFAULT '',
    email_chave     TEXT    NOT NULL DEFAULT '',
    empresa         TEXT    NOT NULL DEFAULT '',
    mensagem        TEXT    NOT NULL DEFAULT '',
    utm_source      TEXT    NOT NULL DEFAULT '',
    utm_medium      TEXT    NOT NULL DEFAULT '',
    utm_campaign    TEXT    NOT NULL DEFAULT '',
    utm_term        TEXT    NOT NULL DEFAULT '',
    utm_content     TEXT    NOT NULL DEFAULT '',
    pagina          TEXT    NOT NULL DEFAULT '',
    referencia      TEXT    NOT NULL DEFAULT '',
    -- consentimento de marketing: a caixa marcada e o texto que a pessoa viu (versao do canal na hora do envio)
    marketing       INTEGER NOT NULL DEFAULT 0 CHECK (marketing IN (0, 1)),
    versao_termo    INTEGER NOT NULL DEFAULT 0,
    texto_termo     TEXT    NOT NULL DEFAULT '',
    -- JSON: codigos dos campos que vieram e nao servem
    avisos          TEXT    NOT NULL DEFAULT '[]' CHECK (json_valid(avisos)),
    estado          TEXT    NOT NULL DEFAULT 'nova'
                    CHECK (estado IN ('nova', 'aceita', 'juntada', 'descartada')),
    pessoa_id       INTEGER REFERENCES pessoa (id) ON DELETE RESTRICT,
    negocio_id      INTEGER REFERENCES negocio (id) ON DELETE RESTRICT,
    motivo          TEXT    CHECK (motivo IN ('spam', 'teste', 'repetida', 'fora_do_perfil', 'outro')),
    motivo_texto    TEXT    NOT NULL DEFAULT '',
    decidida_em     TEXT,
    decidida_por    INTEGER REFERENCES usuario (id),
    rev             INTEGER NOT NULL DEFAULT 1,
    -- aceita e juntada tem ficha; descartada tem motivo; nova nao tem nenhum dos dois
    CHECK ((estado IN ('aceita', 'juntada')) = (pessoa_id IS NOT NULL)),
    CHECK ((estado = 'descartada') = (motivo IS NOT NULL)),
    CHECK (negocio_id IS NULL OR pessoa_id IS NOT NULL)
) STRICT;
CREATE UNIQUE INDEX entrada_ref ON entrada (origem_id, ref_externa) WHERE ref_externa <> '';
CREATE INDEX entrada_estado ON entrada (estado, id);
CREATE INDEX entrada_telefone ON entrada (telefone_chave) WHERE telefone_chave <> '' AND estado = 'nova';
CREATE INDEX entrada_email ON entrada (email_chave) WHERE email_chave <> '' AND estado = 'nova';
CREATE INDEX entrada_pessoa ON entrada (pessoa_id) WHERE pessoa_id IS NOT NULL;
