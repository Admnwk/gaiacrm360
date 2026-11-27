-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Configuracao que o administrador muda pela tela (hoje: quantos backups guardar). `valor` e' JSON; a mudanca
-- tambem vai para a linha do tempo (evento), com quem mudou.
CREATE TABLE configuracao (
    chave           TEXT    PRIMARY KEY,
    valor           TEXT    NOT NULL CHECK (json_valid(valor)),
    atualizado_em   TEXT    NOT NULL,
    atualizado_por  INTEGER REFERENCES usuario (id)
) STRICT, WITHOUT ROWID;
