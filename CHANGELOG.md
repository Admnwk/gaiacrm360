# Mudanças

O formato segue a ideia de "mantenha um registro de mudanças": uma seção por versão, a mais nova em cima.

## Não lançado

### Mudado

* `rust-version` do workspace passa a 1.94 (exigido pelo sqlx 0.9).

### Adicionado

* Banco cifrado por inteiro (SQLCipher) e cofre da chave: segredo do operador em arquivo, frase de recuperação
  mostrada uma vez, troca de segredo e frase nova sem mexer no banco, recuperação pela frase, cópia conferida de um
  banco em claro para um cifrado (`cofre frase`, `cofre trocar-segredo`, `cofre recuperar`, `cifrar-banco`).
* Backup automático conferido, com o cofre junto, pasta espelho e rotação (todas as cópias das últimas 24 horas e
  a mais nova de cada dia, semana e mês); tela de backup do administrador (lista, fazer agora, quantas guardar);
  `backup` e `restaurar` pela console, com trava que recusa restaurar com o servidor no ar, conferência da versão
  do banco e o banco de antes guardado.
* Tarefas e a tela "Hoje", que passa a ser a tela inicial (Pessoas vai para `/pessoas`): tarefa com tipo
  (ligação, WhatsApp, e-mail, reunião, visita, outra), dia obrigatório e hora opcional no fuso da organização,
  pessoa e negócio opcionais e responsável; concluir com o que aconteceu e "concluir e agendar a próxima";
  desfazer; levar várias tarefas para outro dia de uma vez (tudo ou nada, nunca para o passado); blocos de
  atrasadas, de hoje, dos próximos 7 dias, feitas hoje, negócios parados, negócios sem próxima tarefa e
  interessados novos, filtro "Minhas" e "Da equipe"; número de tarefas atrasadas e de hoje no menu. A tarefa de
  conversa concluída conta como contato com a pessoa; cada mudança vai para a linha do tempo.
* Executavel `gaiacrm360` (`servir`, `redefinir-senha`, `versao`); o primeiro administrador nasce com senha
  provisoria sorteada.
* `crm360-api`: API `/api/v1` (sessao, pessoas, usuarios, trilha, saude e catalogo de mensagens), erro em formato
  unico com o id do pedido, cookie de sessao `HttpOnly` e `SameSite=Strict` com conferencia de origem, limite de
  entradas por IP e descricao OpenAPI 3.1 versionada e conferida por teste.
* `crm360-core`: usuarios, senha Argon2id, sessao com vencimento por ociosidade e por tempo total, bloqueio
  progressivo por tentativas e quatro perfis de permissao.
* `crm360-core`: banco SQLite com migracoes; pessoa fisica e juridica com contatos, enderecos, etiquetas e
  vinculos; aviso de duplicidade por documento, telefone (com e sem o nono digito) e e-mail; edicao concorrente
  como conflito; exclusao logica; ficha 360 e lista com busca; linha do tempo e trilha de auditoria so' de
  insercao, garantidas por trigger.
* `crm360-core`: regra de pais atras de `RegrasDoPais` (telefone, e-mail, CEP, UF) e catalogo de mensagens.
* `crm360-tipos`: os tipos da API, compartilhados pelo servidor e pela interface.
* Fundação do repositório: licença MPL 2.0, teste de higiene, integração contínua, conferência de licenças e de
  avisos de segurança das dependências, varredura de segredo.
* `crm360-ui`: prova da interface em Rust (Dioxus), com dados fictícios: tema claro e escuro gerado de
  `docs/desenho/tokens.json`, gráficos em SVG, tabela com ordenação, filtro e páginas, quadro do funil com arrastar
  por ponteiro (mouse e toque) e formulário cujo rascunho sobrevive à troca de tela.
* Medidas e cores da interface (`docs/desenho/tokens.json`).
* `crm360-core::documento`: normalização e dígito verificador de CPF e de CNPJ, inclusive o CNPJ alfanumérico.
