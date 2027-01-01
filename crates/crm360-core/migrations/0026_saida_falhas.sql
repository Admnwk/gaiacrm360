-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- Quando comecou a sequencia de falhas de agora (NULL = a ultima entrega entrou, ou nada falhou desde que ligou). Os
-- dias sem entrega contam daqui, e nao da ultima entrega: uma semana sem evento nao e' uma semana de falha.
ALTER TABLE saida_destino ADD COLUMN falhas_desde TEXT;

-- O que nao chegou, por destino (a contagem da tela e o reenvio de todas).
CREATE INDEX saida_entrega_aberta ON saida_entrega (destino_id, estado, criada_em) WHERE estado <> 'entregue';
