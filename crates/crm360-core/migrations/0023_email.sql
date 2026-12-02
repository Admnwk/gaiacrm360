-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.

-- O e-mail do usuario, que recebe os avisos (opcional). Gravado em minuscula; dois usuarios nao tem o mesmo, sem
-- diferenciar maiuscula. O servidor de e-mail fica na tabela `configuracao` (chave `email_saida`).
ALTER TABLE usuario ADD COLUMN email TEXT;

CREATE UNIQUE INDEX usuario_email ON usuario (email COLLATE NOCASE) WHERE email IS NOT NULL;
