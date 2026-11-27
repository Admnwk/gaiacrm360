-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- O formulario publico.
--
-- `sites`: os enderecos (um por linha, `https://www.exemplo.com.br`) que podem mostrar o formulario dentro da pagina
-- deles; vazio = so' o link direto.
ALTER TABLE origem_entrada ADD COLUMN sites TEXT NOT NULL DEFAULT '';

-- Valores da instalacao que o sistema gera sozinho (o segredo do carimbo do formulario). Nao e' configuracao de
-- quem usa: nao tem tela.
CREATE TABLE instalacao (
    chave   TEXT PRIMARY KEY,
    valor   TEXT NOT NULL
) STRICT, WITHOUT ROWID;
