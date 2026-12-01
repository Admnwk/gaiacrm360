-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Dados de exemplo: a marca e' estrutural (esta coluna), nunca o nome. 1 = ficticio, carregado pelo administrador
-- para ver o sistema funcionando; negocio e tarefa abertos depois numa ficha (ou negocio) de exemplo herdam a marca.
-- Remover os exemplos e' a exclusao logica de sempre (`excluido_em`): o que foi registrado sobre eles na linha do
-- tempo fica. O que sai do sistema (planilha, aviso para outro sistema), a foto diaria do funil e os primeiros passos
-- nao contam exemplo.
ALTER TABLE pessoa ADD COLUMN exemplo INTEGER NOT NULL DEFAULT 0 CHECK (exemplo IN (0, 1));
ALTER TABLE negocio ADD COLUMN exemplo INTEGER NOT NULL DEFAULT 0 CHECK (exemplo IN (0, 1));
ALTER TABLE tarefa ADD COLUMN exemplo INTEGER NOT NULL DEFAULT 0 CHECK (exemplo IN (0, 1));
CREATE INDEX pessoa_exemplo ON pessoa (id) WHERE exemplo = 1 AND excluido_em IS NULL;
