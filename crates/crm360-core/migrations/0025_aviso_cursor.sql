-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- O aviso de entradas passa a contar pelo numero da entrada (que so' cresce: entrada nao se apaga), nao pelo horario:
-- com o horario em segundos, a entrada do mesmo segundo do envio anterior ou nunca virava aviso ou contava duas vezes.
-- `desde_id` = a janela deste aviso comeca depois desta entrada (NULL = pelo `desde`, o horario: o primeiro aviso e os
-- antigos). `ate_entrada` = a ultima entrada que a contagem do envio viu; o aviso seguinte comeca nela.
ALTER TABLE aviso_email ADD COLUMN desde_id INTEGER;
ALTER TABLE aviso_email ADD COLUMN ate_entrada INTEGER;
