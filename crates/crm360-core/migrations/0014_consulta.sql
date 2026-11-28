-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- A memoria local da consulta de CNPJ e CEP: o que um servico publico respondeu, ja' no formato do programa (o
-- quadro de socios e o resto do que veio nao entram). "Achou" vale 30 dias e "nao existe" vale 1; servico fora do ar
-- nao se guarda. A linha vencida sai na consulta seguinte. A configuracao (ligada, servicos e ordem) fica em
-- `configuracao`, chave `consulta_externa`.
CREATE TABLE consulta_cache (
    assunto         TEXT    NOT NULL CHECK (assunto IN ('cnpj', 'cep')),
    chave           TEXT    NOT NULL CHECK (length(chave) > 0),
    situacao        TEXT    NOT NULL CHECK (situacao IN ('ok', 'nao_encontrado')),
    dados           TEXT    NOT NULL DEFAULT '{}' CHECK (json_valid(dados)),
    provedor        TEXT    NOT NULL DEFAULT '',
    consultado_em   TEXT    NOT NULL,
    valido_ate      TEXT    NOT NULL,
    PRIMARY KEY (assunto, chave)
) STRICT, WITHOUT ROWID;
CREATE INDEX consulta_cache_validade ON consulta_cache (valido_ate);
