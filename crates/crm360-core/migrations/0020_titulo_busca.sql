-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- O titulo de negocio e de tarefa na forma da busca (sem acento, minusculo, espacos simples), como `pessoa.nome_busca`:
-- o LIKE do SQLite nao tira acento. Quem grava o titulo grava esta coluna junto (catraca no teste `busca`).
--
-- NULL = ainda nao preenchida: as linhas que vieram de antes desta migracao sao preenchidas ao abrir o banco. A
-- anonimizacao grava '' (vazio nao casa com nada e nao e' preenchido de novo).
ALTER TABLE negocio ADD COLUMN titulo_busca TEXT;
ALTER TABLE tarefa ADD COLUMN titulo_busca TEXT;
