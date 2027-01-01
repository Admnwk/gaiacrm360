# Mudanças

O formato segue a ideia de "mantenha um registro de mudanças": uma seção por versão, a mais nova em cima.

## 0.11.0 - 2027-01-01

O banco da 0.10.0 abre nesta versão sem passo extra. O formato mudou: a 0.10.0 não abre o banco depois dela. Para voltar,
restaure com a 0.10.0 o backup que o programa guarda antes de atualizar; o que se gravou depois dele fica de fora. O aplicativo
0.10.0 continua funcionando com este servidor; baixar arquivos, o "Escrever" do e-mail e o fuso da empresa no celular pedem o novo.

### Adicionado

* Fuso horário da empresa em Configurações (UTC−2 a UTC−5; o padrão é o de Brasília). Vale na hora, sem reiniciar, e nas telas já
  abertas em até um minuto. Antes, no Amazonas, no Mato Grosso ou no Acre, a tarefa atrasava e o "hoje" virava uma ou duas
  horas cedo. API: `GET` e `PUT /fuso`; `fuso_minutos` em `GET /tarefas/contagem`.
* API: o endereço da pessoa traz `id`, como o contato já trazia. Devolvido no `PUT /pessoas/{id}`, mudar a rua ou o número corrige o
  mesmo endereço, e desfazer uma mescla o devolve à ficha de onde veio. Sem o `id`, vale como antes: o endereço se reconhece pelo
  que diz.
* Avisos para outro sistema: a tela conta os que não chegaram nos últimos 30 dias, e um botão manda todos de novo. API:
  `nao_entregues` no destino e `POST /saidas/{id}/reenviar`.

### Mudou

* Avisos para outro sistema: o envio que falha é tentado por uns 3 dias (era pouco mais de um): um fim de semana sem internet não
  perde aviso.
* A lista de pessoas acha as palavras soltas, como a busca do topo: "maria silva" acha "Maria da Silva".
* As janelas que abrem por cima da tela prendem o foco do teclado, fecham com Esc e devolvem o foco a quem as abriu. Campo
  recusado leva o cursor até ele.
* Sair do sistema, recarregar a página ou fechar a edição de uma tarefa com algo por salvar pergunta antes. Arquivar, excluir, girar
  segredo e desfazer mescla também.

### Corrigido

* A resposta que se perdia ao salvar virava "outra pessoa mudou". Agora a tela diz que a tentativa anterior pode ter gravado, e ao
  abrir a versão de agora confere se já está lá.
* Duas pessoas na mesma ficha: o que se digitou vai para a versão de agora, com o aviso do que as duas mudaram. Nos endereços, cada
  parte se junta por si: uma corrige a rua, a outra o bairro, e ficam as duas.
* O número (`id`) do contato que saía da ficha podia voltar em outro, e a tela aberta em outro computador mexeria no errado.
* API: dois contatos com o mesmo `id` no mesmo pedido viravam um só, sem aviso. Agora o segundo entra como contato novo.
* Nota, mensagem, formulário e edição continuam na tela se a sessão vence ou se a pessoa vai a outra tela e volta.
* A senha redefinida e o segredo girado aparecem mesmo se a janela fechou ou a tela mudou antes da resposta.
* Data ou hora pela metade apagava a data gravada, ou virava hoje no pedido do titular. Agora a tela recusa, no campo.
* Lista que não carregou dizia "nenhum". Agora diz que falhou.
* A história do negócio parava nos 50 eventos mais novos sem dizer.
* Desfazer no funil sem rede: o botão volta para tentar de novo.
* CNPJ ou CEP que respondia atrasado podia cair em outro documento ou em outro endereço.
* Recusa do servidor em campo que a tela não mostra não aparecia em lugar nenhum.
* A resposta de uma gravação que chegava depois de outro usuário entrar no mesmo navegador aparecia para ele.
* No aplicativo do celular, baixar anexo, lista, cópia do titular e certificado, e o "Escrever" do e-mail, não faziam nada. Agora o
  arquivo vai para a pasta Downloads (Android 10 ou mais novo) e o e-mail abre no aplicativo de e-mail.
* Avisos para outro sistema: depois de 5 dias sem evento, ou logo depois de ligar de novo, a primeira falha desligava o destino.
  Agora contam só os dias seguidos de falha.
* Parar o programa no meio do envio de um e-mail podia mandar o mesmo e-mail de novo na próxima partida. Agora ele termina o que
  está no ar antes de sair.

### Segurança

* Trocar o servidor de e-mail mantinha a senha do anterior, e o Testar a mandava para o novo. Agora a senha é pedida de novo. API:
  422 com o código `email.senha_de_outro_servidor`.
* O Android não copia mais a pasta do aplicativo, onde fica a sessão, para a conta Google nem para outro aparelho.

## 0.10.0 - 2026-12-31

O banco da 0.9.0 abre nesta versão sem passo extra, e a 0.9.0 abre o banco depois dela: o formato não mudou. O aplicativo 0.9.0
continua funcionando com este servidor.

### Adicionado

* Aviso na tela Hoje, para quem gere o backup, quando os dois últimos não foram feitos ou não chegaram à pasta espelho. API: `em_falta` em `GET /backups`.
* A versão que muda o banco guarda antes uma cópia dele na pasta dos backups; se a cópia não sai, o banco não é mudado.
* A lista de eliminações e o livro de incidentes vão junto com os backups, e a restauração em outro computador os traz de volta:
  quem pediu a eliminação continua eliminado.
* Guia do Windows: restaurar em outro computador e só com a frase de recuperação.

### Mudou

* Quem vê os contatos mascarados procura até 60 documentos, telefones ou e-mails inteiros diferentes por hora: em série, a busca
  dizia de quem era cada número. A procura por nome não tem limite. API: 429 com o código `pessoa.muitas_buscas`.
* API: letra no lugar do número no endereço (`/pessoas/abc`) responde 404 no formato dos outros erros.
* API: com o disco do servidor cheio, a resposta é 507 com o código `geral.disco_cheio`, em vez de 500. Nada foi gravado.
* O registro do servidor vai também para a pasta `registro`, ao lado do banco (até 25 MB): fechada a janela, o código do erro que
  a tela mostrou ainda se acha.
* Simular uma importação só lê: não espera quem está gravando nem faz os outros esperarem.
* API: com o banco ocupado por outra gravação, a resposta é 503 com `Retry-After` e o código `geral.ocupado` ("tente de novo
  em instantes"), em vez de 500. Nada foi gravado.

### Corrigido

* Fechar a janela do servidor, ou desligar o computador, para o programa com calma, como o Ctrl+C.
* Importar uma planilha grande lia o cadastro inteiro a cada linha, e desfazer a importação lia os negócios e as tarefas a cada
  ficha: enquanto isso ninguém mais gravava. Agora o tempo cresce só com o tamanho da planilha.
* Com o banco ocupado, abrir uma ficha, uma lista ou as entradas não falha mais: o registro de quem viu entra em seguida.
* O formulário do site, com o banco ocupado, volta com o que a pessoa escreveu e pede para tentar de novo.
* Banco que sumiu ou ficou com zero byte não vira mais um CRM vazio: o programa não abre e ensina a trazer o banco de volta.
* Banco danificado não sobe mais como se estivesse bom: o programa confere o arquivo ao abrir e diz o que fazer.
* Banco de uma versão mais nova, ou só para leitura, e programa já aberto em outra janela têm mensagem própria.
* Um backup com data no futuro, feito com o relógio errado, não desliga mais o automático. O mesmo vale para as filas de avisos
  por e-mail e de webhooks.
* Com o disco cheio, o backup tira as cópias que a regra já não guarda e tenta de novo.
* Duas instalações com a mesma pasta espelho não apagam mais uma as cópias da outra.
* Restaurar num computador novo cria a pasta do banco.
* O segredo salvo pelo Bloco de Notas como "UTF-8 com BOM" abre o banco.
* Dois visitantes que abriam o formulário do site no mesmo segundo viravam um contato só: o segundo se perdia.
* A sessão parada vence com a aba aberta: o número do menu, relido a cada minuto, não conta mais como uso.
* Com a senha provisória, a busca do topo e os avisos por e-mail também esperam a troca da senha.

## 0.9.0 - 2026-12-31

O banco da 0.8.1 abre nesta versão sem passo extra, e a 0.8.1 abre o banco depois dela; só as mesclas feitas antes não se
desfazem mais na 0.8.1. O aplicativo 0.8.1 continua funcionando com este servidor.

### Mudou

* LGPD: o envio do formulário com o telefone ou o e-mail de uma ficha e **outro nome** não entra mais sozinho na cópia nem
  na eliminação dessa pessoa: a casa, a empresa e a família dividem contato. A tela mostra esses envios e quem atende marca
  os que são dela (`GET /pessoas/{id}/envios-em-duvida`; `envios` na exportação e na anonimização). O envio com outro
  documento também aparece ali.
* API: desfazer a mescla devolve também `faltaram`, quantas coisas não puderam voltar.
* "Interessado novo" conta 7 dias no Hoje, como no segmento.

### Novo

* LGPD: quem só mandou um formulário também pode pedir para ver ou apagar os dados. Na entrada, "Atender pedido da pessoa"
  abre a ficha por onde o pedido se registra.
* LGPD: prazo para apagar os dados pessoais dos envios descartados (Direitos do titular). Vem em 0 = guardar sempre; a
  sugestão é 180 dias.

### Corrigido

* Consentimento: a recusa registrada numa ficha que depois foi mesclada continua valendo, e o aceite que veio num envio
  antigo não passa por cima de uma recusa mais nova.
* Desfazer a mescla devolve endereços, vínculos, campos e etiquetas mesmo quando a ficha foi editada no meio, e não traz de
  volta o que alguém apagou depois. A ficha fica com um contato e um endereço principal só.
* LGPD: desfeita a mescla, a cópia dos dados de uma pessoa não leva o nome, o documento nem os campos da outra. Nas mesclas
  desfeitas antes, isso sai ao abrir o banco.
* O número de um anexo apagado não é dado a outro.
* "Sem contato há N dias" conta o contato das fichas mescladas e dá o mesmo resultado no segmento e na ficha.
* LGPD: a eliminação que não chegou a gravar não fica na lista ao lado do banco (a próxima abertura a faria sozinha), e a
  eliminação refeita depois de restaurar um backup não alcança outra pessoa que tenha ficado com o mesmo número.
* A consulta de CNPJ guardada some também quando o documento veio num envio, e as vencidas e as sessões vencidas saem a cada
  10 minutos.

## 0.8.1 - 2026-12-30

O banco da 0.8.0 abre nesta versão sem passo extra, e a 0.8.0 abre o banco depois dela. O aplicativo 0.8.0 continua
funcionando com este servidor.

### Mudou

* Bibliotecas: hyper 1.13.1 e hyper-util 0.1.22 (rede), lettre 0.11.27 (e-mail).

### Corrigido

* A etiqueta copiada com o acento separado da letra (texto que vem do macOS, por exemplo) é a mesma etiqueta: antes
  "família" podia aparecer duas vezes na ficha e na lista, e o filtro, o segmento, a ação em lote e a mescla achavam só
  uma delas. As que já estão gravadas assim se juntam ao abrir o banco.
* Tela: a busca do topo e a sugestão de etiqueta também reconhecem esse texto, e a sugestão acha com ou sem acento.

## 0.8.0 - 2026-12-28

O banco da 0.7.1 abre nesta versão sem passo extra, e a 0.7.1 abre o banco depois dela. Atualize o computador e o
aplicativo do celular juntos: o aplicativo 0.7.1 não salva configurações com este servidor.

### Mudou

* API: as configurações (controlador, prazo do titular, consulta de CNPJ, e-mail, uso pela rede e regra dos backups) têm
  `rev`. O `PUT` leva a revisão lida; se outra pessoa salvou no meio, volta 409 e nada é gravado. Antes o último apagava
  a mudança do outro sem aviso.
* API: criar pessoa, negócio, tarefa ou incidente e aplicar uma ação em lote aceitam `chave_pedido`. Repetir o pedido com a mesma
  chave devolve o que já foi feito; a mesma chave para outra coisa volta 409. A tela usa isso quando a resposta se perde
  e a pessoa tenta de novo.
* A tarefa de hoje com a hora vencida conta como atrasada no Hoje, no menu, no e-mail e na ficha. Antes só a ficha dizia.
  Ela atrasa depois do minuto marcado.
* Os anexos das fichas têm um limite somado: 10 GB, ou o que disser a opção `--anexos-gb` do `servir` (0 = sem limite).
  Antes só havia limite por arquivo e por ficha, e o banco podia encher o disco.
* API: registrar na linha do tempo também aceita `chave_pedido`; `prazo_dias` dos pedidos do titular vem nulo quando o
  prazo gravado não se lê.
* Datas valem de 1500 a 2999.
* A tela usa a hora do servidor para "hoje", "venceu" e "atrasada", mesmo com o relógio do aparelho errado.

### Segurança

* O servidor dá prazo ao cabeçalho de cada pedido, ao corpo do que chega sem login (formulário, webhook, entrar) e à
  conexão parada, e limita as conexões abertas ao mesmo tempo. Antes, quem abria muitas e mandava um byte de cada vez
  segurava o servidor.
  Um endereço da rede tem no máximo 128 conexões (o próprio computador não tem esse limite), e a falta de vaga aparece no
  registro.
* A resposta leva `Permissions-Policy`, `Cross-Origin-Opener-Policy` e `Cross-Origin-Resource-Policy` (o formulário que se
  embute em outro site fica sem os dois últimos).
* Senha, token e segredo não aparecem no texto de depuração dos pedidos. A chave do banco não sai mais do núcleo nem
  para os testes.
* Só endereço `http` e `https` abre fora do aplicativo.

### Corrigido

* LGPD: linha ilegível no arquivo de eliminações ou de incidentes não esconde as outras, e fica na trilha. Passo ilegível
  de um incidente aparece como erro, em vez de sumir do livro.
* LGPD: a revogação que chega enquanto uma mensagem é aberta passa a valer, e a exportação do titular sai de um instante
  só. A mesma pessoa não fica com dois pedidos iguais em aberto.
* LGPD: o aceite de ofertas que chega com um texto desconhecido não vale, e quem decide a entrada fica sabendo.
* Incidente: número de titulares que não se lê aponta o campo, em vez de virar 0.
* Importação: a linha só com o nome não vira outra ficha quando o mesmo arquivo entra de novo.
* Webhook: dois envios com identificadores compridos e o mesmo começo não são mais tratados como um.
* Tela: a lista que não carregou avisa, em vez de aparecer vazia; os contadores do menu mostram "?" quando não dá para
  contar; o aviso de pedidos do titular diz quando não pôde conferir.
* Tela: pedido sem resposta não prende mais o botão. A mensagem separa falta de conexão, demora, resposta ilegível e
  certificado que não é o da instalação.
* Tela: dois toques seguidos em remover, desfazer, excluir, testar ou desbloquear não mandam dois pedidos. O cartão solto de
  novo no quadro antes da resposta segue para o último lugar, sem erro.
* Tela: o que se digita enquanto uma nota é gravada não se perde.
* Aplicativo: a barra recolhida, os primeiros passos dispensados e as colunas da lista ficam guardados no celular.
* Tela: o cartão movido no quadro chega ao servidor mesmo que a pessoa troque o filtro ou saia da tela antes da resposta.
* Aplicativo: o texto que chega de uma vez só (leitor de código de barras, sugestão do teclado) não perde mais letras.
* Configuração gravada e ilegível (e-mail, consulta, controlador, prazo do titular, uso pela rede) pode ser refeita pela
  tela, e os pedidos do titular continuam aparecendo.
* Importação: planilha com aspas que não fecham é recusada, em vez de engolir as linhas de baixo. A linha `sep=` vale
  também com a quebra de linha antiga do Mac.
* Desfazer uma mescla com o registro ilegível para e avisa, em vez de devolver só uma parte.
* Filtrar por data até 31/12/9999 não dá mais erro interno.
* A lista de etiquetas e a de importações vêm inteiras; antes paravam em 500 e em 50 sem avisar.
* Livro de incidentes: um incidente que não se lê aparece marcado, e os prazos dos outros continuam na tela.
* Tela: quem salva uma configuração que outra pessoa mudou vê o valor atual e pode salvar de novo.
* O assunto de e-mail comprido termina em reticências.
* A consulta de CNPJ e CEP sem resposta diz o motivo no registro do servidor.
* Hoje: o texto dos primeiros passos fica ao lado do marcador, em vez de encostado na outra ponta do cartão.
* O trecho para colar o formulário num site escapa `&`, aspas e quebra de linha do nome.

## 0.7.1 - 2026-12-27

Segurança: a cifra do banco passa para o OpenSSL 4, e o limite de tentativas não se dribla mais atrás de um proxy. O
banco da 0.7.0 abre nesta versão sem passo extra, e a 0.7.0 abre o banco depois dela. O aplicativo 0.7.0 do celular
continua funcionando com este servidor.

### Segurança

* OpenSSL 4.0.4 na cifra do banco (a série 3.6 saiu de suporte). O banco e os backups da versão anterior abrem sem passo
  extra.
* Atrás de um proxy no mesmo computador (nginx, por exemplo), o limite de tentativas de entrada, do formulário e do
  webhook conta pelo endereço que o proxy viu. Antes, quem mandasse o próprio `CF-Connecting-IP` escolhia o endereço
  contado, e a tela de entrar tratava quem vinha de fora como se estivesse no computador do servidor.
* Opção `--cabecalho-do-proxy NOME` do `servir`: diz em qual cabeçalho o seu proxy escreve o endereço do cliente. Use com
  a Cloudflare na frente de um nginx (`CF-Connecting-IP`; sem a opção, os clientes que chegam pela mesma borda dela dividem
  o limite) ou com o nginx que só escreve o `X-Real-IP`.

### Corrigido

* Uma conta que passa do maior número inteiro responde erro, em vez de gravar um valor errado.
* A falha inesperada em uma rotina de fundo (backup automático, foto do funil, avisos) vai para o registro, e a rotina
  tenta de novo na volta seguinte. Antes ela parava até o programa abrir de novo.

## 0.7.0 - 2026-12-22

Backup e restauração que não perdem dado quando algo falha no meio, e alterações que não apagam mais o que não foi
enviado. O banco da 0.6.3 abre nesta versão sem passo extra. Atualize o computador e o aplicativo do celular juntos: o
aplicativo 0.6.3 não reordena os campos personalizados com este servidor. Antes de trocar o executável, faça um backup
("Atualizar para uma versão nova" no guia de instalação).

### Mudou

* API: toda alteração (`PUT`) leva o corpo inteiro. O campo que falta volta em 422, `geral.obrigatorio`, com o nome
  dele. Antes ele virava o valor padrão e apagava o gravado: um negócio alterado só com o título ficava com valor
  zero, uma ficha só com o nome perdia os contatos, e a configuração de e-mail pela metade desligava os avisos. Vazio
  de propósito se diz (`""`, `[]`, `null`). Podem faltar, e mantêm o gravado: `campos`, a senha do servidor de e-mail
  e o e-mail do usuário.
* API: `PUT /campos/ordem` leva também `antes`, a ordem que a tela carregou.
* API: `GET /backups` traz `politica_ilegivel`: a regra gravada não pôde ser lida, e nenhuma cópia antiga é apagada.

### Corrigido

* Campos: reordenar com a lista aberta há tempo não desfaz mais a ordem que outra pessoa acabou de mudar; a tela avisa
  e mostra a ordem nova.
* API: a opção de um campo enviada sem `ativa` continua ativa (antes era arquivada).
* Clicar duas vezes em Reenviar (avisos para outros sistemas), em "Marquei como enviada" (WhatsApp) ou nas setas da
  ordem dos campos manda um pedido só; antes o segundo mostrava um erro depois de ter dado certo.
* Minhas preferências: marcar dois avisos por e-mail em seguida grava os dois (um deles se perdia), e a gravação que
  falha volta a caixa ao que está gravado.
* Restaurar: a restauração que falha em qualquer passo, até o banco restaurado abrir, devolve o banco de antes ao
  lugar. Antes, uma falha no fim deixava o restaurado pela metade no lugar dele.
* Restaurar interrompido (a energia caiu no meio da troca): o programa não abre mais um banco vazio no lugar; ele diz
  que a restauração parou e onde está o banco de antes.
* Backup: fechar a tela no meio de "Fazer backup agora" não interrompe mais o backup nem trava os seguintes (até
  reiniciar o programa, todos respondiam "já há um backup sendo feito").
* Backup: a cópia interrompida pela metade (sem o cofre) não conta mais como backup em dia, não toma o lugar de uma
  boa na rotação e não fica sozinha na pasta espelho.
* Configuração gravada que o programa não consegue ler não vira mais a padrão em silêncio: com a regra do backup
  ilegível nenhuma cópia antiga é apagada e a tela avisa; consulta de CNPJ e CEP, e-mail, uso pela rede e livro de
  incidentes mostram o erro.
* Uso pela rede: a autoridade gravada que não se lê não é mais trocada por uma nova (todos os computadores da equipe
  perderiam a confiança), e a que vence, depois de 10 anos, é renovada.
* Cofre: trocar o segredo e gerar frase nova ao mesmo tempo, em duas janelas, guarda as duas mudanças.

## 0.6.3 - 2026-12-21

Correções nas filas de aviso (e-mail para a equipe e avisos para outros sistemas) e na rotação do backup. O banco da
0.6.2 abre nesta versão sem passo extra: a fila de avisos por e-mail ganha duas colunas na primeira abertura. Antes de
trocar o executável, faça um backup ("Atualizar para uma versão nova" no guia de instalação): é ele que permite voltar
para a 0.6.2.

### Corrigido

* Avisos por e-mail e avisos para outros sistemas: a rodada que demorou além do prazo da reserva não grava mais o
  resultado na reserva da rodada seguinte; só quem reservou registra o envio.
* Avisos por e-mail e avisos para outros sistemas: o aviso que ficou sem resultado gravado (o programa caiu no meio,
  ou enviou e não conseguiu gravar) volta gastando uma tentativa e desiste na última, em vez de ser reenviado sem fim.
  No registro do destino a tentativa aparece como "resultado não gravado".
* Avisos por e-mail: um aviso com erro não segura mais os outros da mesma rodada.
* Avisos por e-mail: a reserva de cada rodada passa a 5 minutos e cobre a rodada inteira (antes, com o servidor de
  e-mail lento, ela podia vencer no meio e o mesmo aviso sair duas vezes).
* Avisos por e-mail: o aviso de entradas conta pelo número da entrada, não pelo horário: a entrada que chega no mesmo
  segundo do envio anterior nem fica sem aviso nem conta duas vezes.
* Avisos por e-mail: duas rodadas ao mesmo tempo (dois programas no mesmo banco) criam um aviso de entradas só.
* Avisos para outros sistemas: sem nenhum segredo que assine, o aviso não sai (antes saía sem assinatura).
* Avisos para outros sistemas: a lista de eventos do destino que não se lê não faz mais os eventos passarem sem sair;
  eles esperam a lista ser arrumada.
* Backup: com dois backups no mesmo segundo, a rotação guarda o mais novo (antes guardava o mais velho e apagava o
  novo).

## 0.6.2 - 2026-12-16

Correções de segurança na entrada, na sessão e no backup. O banco da 0.6.1 abre nesta versão sem passo extra; antes de
trocar o executável, faça um backup ("Atualizar para uma versão nova" no guia de instalação). Quem usa pela rede
(conexão cifrada) entra de novo uma vez depois da troca: o cookie da sessão mudou de nome.

### Corrigido

* Backup: dois backups pedidos no mesmo segundo (o automático e o da tela, ou dois processos) gravavam no mesmo
  arquivo e um apagava o do outro; agora cada um reserva o próprio nome antes de copiar.
* Entrar: a contagem de senhas erradas e o bloqueio da conta acontecem juntos; tentativas em paralelo não passam mais
  do limite de 5.
* Entrar: pelo túnel, o limite de tentativas conta pelo endereço de quem acessa, não pelo do túnel (um cliente que
  errava a senha fazia todos os outros esperarem).
* Entrar: o limite por endereço conta o IPv6 pela rede /64, trata o IPv4 escrito como IPv6 como o próprio IPv4, vale
  também quando o servidor não sabe o endereço, e guarda no máximo 10 mil endereços sem deixar um cliente novo de fora.
  O mesmo vale para o formulário público e o webhook de entrada.
* Entrar: senha com mais de 2048 bytes não é conferida (antes ia inteira para o cálculo do hash).
* Entrar: login que não existe não é mais gravado na trilha (alguém que digitasse a senha ou o CPF no campo do login
  deixava isso gravado para sempre), e a mesma recusa repetida entra na trilha uma vez a cada 10 minutos por conta.
* Trocar a senha: duas trocas ao mesmo tempo não passam juntas, e a redefinição feita pelo administrador no meio da
  troca prevalece.
* Sair sem conexão: a tela sai e avisa; a sessão é encerrada no servidor na próxima abertura ou entrada, antes de
  qualquer outra coisa (antes o navegador e o aplicativo voltavam logados).
* Rascunhos e filtros da tela pertencem a quem digitou: outro usuário que entra no mesmo navegador ou aparelho começa
  em branco; o mesmo usuário que volta de uma sessão vencida reencontra o que deixou.
* Sessão por conexão cifrada: o cookie passa a se chamar `__Host-crm360_sessao`, que o navegador só aceita do próprio
  servidor, por https; um cookie de mesmo nome sem o prefixo não abre sessão.
* `Authorization: Bearer` aceito com o esquema em qualquer caixa (`bearer`, `BEARER`).
* Aplicativo: ao trocar de servidor, a sessão do servidor antigo não vai para o novo, e uma resposta atrasada do
  antigo não regrava a sessão; se o aparelho não conseguir esquecer o servidor anterior, a tela de pareamento avisa.
* Usuários: prazo de bloqueio que não se consegue ler aparece como bloqueado, não como livre.
* `gaiacrm360 redefinir-senha` pela console: reativar a conta entra na trilha, como na tela.

## 0.6.1 - 2026-12-14

Correções de robustez: o aviso de nome parecido passa a comparar todas as fichas, o painel lê tudo no mesmo instante e
a restauração de backup e a redefinição de senha pela console não deixam nada pela metade sem avisar. O banco da
0.6.0 abre nesta versão sem passo extra; antes de trocar o executável, faça um backup ("Atualizar para uma versão
nova" no guia de instalação).

### Corrigido

* Aviso de nome parecido no cadastro: com mais de 50 mil fichas, as mais antigas deixavam de ser comparadas sem
  avisar; agora todas as fichas vivas entram na comparação.
* Painel: os blocos (funil, fechados, coorte, perdas, tarefas e os demais) passam a ler o banco no mesmo instante; um
  negócio fechado durante a montagem do painel não aparece mais em dois blocos nem some de todos.
* Foto diária do funil: grava com a mesma trava de escrita das outras gravações.
* Restauração de backup: se algo falhar no meio e um arquivo do banco não voltar ao lugar, a mensagem agora diz
  quantos ficaram e em que pasta (antes a segunda falha era engolida).
* `gaiacrm360 redefinir-senha` pela console: achar o usuário, reativá-lo e trocar a senha acontecem numa só
  transação; se a troca falhar, o usuário não fica reativado sem senha nova.

## 0.6.0 - 2026-12-13

O aplicativo do celular passa a ser publicado, assinado, na página da versão (instalação em
`docs/INSTALACAO_ANDROID.md`). O que precisa de atenção aparece antes que alguém pergunte: a faixa "Atenção agora" no
negócio e na ficha, o cartão do quadro com o atraso e o prazo, e o tempo em cada etapa do funil. O banco da 0.5.0 abre
nesta versão sem passo extra; antes de trocar o executável, faça um backup ("Atualizar para uma versão nova" no guia
de instalação).

### Adicionado

* Aplicativo do celular publicado: `gaiacrm360-vX.Y.Z-android-arm64.apk` na página da versão, assinado com a chave
  do projeto (Android 8 ou mais novo, 64 bits). Instalação, ligação ao servidor e atualização em
  `docs/INSTALACAO_ANDROID.md`. O aplicativo segue o claro ou escuro do celular até a pessoa escolher um no menu.
* "Atenção agora" no topo do negócio e da ficha: tarefa atrasada, previsão de fechamento vencida, negócio parado na
  etapa e pessoa sem contato há 30 dias ou mais, o mais urgente primeiro. Cada aviso leva ao bloco ou à tela que
  resolve. API: `GET /negocios/{id}/atencao` e `GET /pessoas/{id}/atencao`.
* Cartão do quadro do funil: borda e rótulo de "Tarefa atrasada" e "Previsão vencida", "mover até dd/mm" (o último
  dia na etapa antes de contar como parado) e uma barra com o tempo que já passou até a previsão de fechamento.
* Painel: tempo médio em cada etapa do funil no período, com a lista dos negócios que saíram dela. Negócio: cartão
  "Andamento no funil" com o tempo em cada etapa, a entrada e a saída, e o prazo da etapa atual; tocar numa etapa
  move o negócio. API: `GET /negocios/{id}/andamento`.
* Aplicativo do celular: "Tirar foto" na ficha abre a câmera de trás dentro da tela; a foto vai como anexo JPEG, com
  a data e a hora locais no nome (`foto-20261212-153045.jpg`). O Android pede a permissão da câmera na primeira vez;
  sem ela, a tela diz como liberar.
* A tela "Uso pela rede" mostra um QR para cada endereço, com o endereço e o código de pareamento. No aplicativo,
  "Ler o QR do computador" lê esse QR pela câmera, preenche os dois campos e liga ao servidor.

### Segurança

* As conexões cifradas (uso pela rede, avisos para outro sistema, e-mail, consulta de CNPJ e CEP e o aplicativo do
  celular) passam a usar o provedor de criptografia aws-lc-rs, com troca de chaves pós-quântica (X25519MLKEM768)
  preferida quando o outro lado oferece.

### Corrigido

* Aplicativo do celular: "Anexar arquivo" e o campo do arquivo da importação não abriam nada; agora abrem o seletor
  do Android (arquivos, galeria, nuvem) e o arquivo escolhido é enviado.

## 0.5.0 - 2026-12-11

Atualizações de segurança das dependências, correções na impressão e no filtro de pessoas, e o executável compilado
pelo GitHub, sem caminho de pasta da máquina. O aplicativo do celular segue em desenvolvimento e ainda não tem pacote
publicado; os itens dele abaixo valem para quando ele sair. O banco da 0.4.0 abre nesta versão sem passo extra; antes
de trocar o executável, faça um backup ("Atualizar para uma versão nova" no guia de instalação).

### Segurança

* Dependências atualizadas por avisos de segurança: `lettre` 0.11.26 (envio de e-mail: injeção de comando SMTP e de
  cabeçalho, entre outros; RUSTSEC-2026-0665 a 0669) e `serde_json` 1.0.157 (RUSTSEC-2026-0649, 0650 e 0659).
* Dependências atualizadas: `rustls` 0.23.48, `rcgen` 0.14.12, `sha2` 0.11.3, `getrandom` 0.4.4 e `brotli` 9.1.5.
  O provedor de cifra `ring`, que o `rustls` passou a marcar como obsoleto por não ter a troca de chaves
  pós-quântica, continua em uso por ora.
* Dependências atualizadas: `base64` 0.23.1, e na interface web `gloo-net` 0.8.0 e `gloo-timers` 0.4.1.

### Corrigido

* Impressão: no tema escuro os cartões saíam escuros no papel, com o texto escuro; a impressão sai agora com as cores
  do tema claro em qualquer tema.
* Aplicativo do celular: a tela Hoje usava sempre o mesmo dia (e a saudação, a mesma hora); agora são o dia e a hora
  reais no fuso da organização.
* Aplicativo do celular: o topo da tela ficava por baixo da barra de status no Android 15 em diante; a tela agora
  respeita a área segura do aparelho.
* Lista de pessoas: no filtro por campo, o limite da faixa ("de"/"até") que a pessoa estava digitando voltava vazio
  quando a lista chegava no meio da digitação (rede lenta); agora ele fica até o Enter ou a saída do campo.

### Mudou

* Aplicativo do celular: arrastar no funil com o dedo, copiar a senha sorteada, o foco dos botões (como "Anotar"), os
  atalhos de teclado e o tema escolhido (que fica no aparelho) passam a funcionar como no navegador; o link do
  formulário usa o servidor pareado.
* Aplicativo do celular (Android): "Ligar" abre o discador com o número; o link do formulário em Canais pode ser
  compartilhado pela folha do sistema; imprimir abre a impressão do aparelho; a senha sorteada é copiada marcada como
  sensível, e a prévia do sistema não mostra o texto.
* O executável da release sai de um executor do GitHub (`.github/workflows/release.yml`), com o SHA-256 ao lado:
  o binário não leva mais caminho de pasta da máquina em que foi compilado.

## 0.4.0 - 2026-12-03

Uso pela equipe a partir de outros computadores e celulares da rede, por conexão cifrada; avisos por e-mail; registro
por meio na linha do tempo; visual novo; e a interface chega comprimida ao navegador. O banco da 0.3.0 abre nesta
versão e as colunas novas entram sozinhas na primeira partida; antes de trocar o executável, faça um backup (o passo a
passo está em "Atualizar para uma versão nova" no guia de instalação).

### Novo

* Uso pela equipe a partir de outros computadores e celulares da rede (Configurações, Uso pela rede): ligado, o
  programa atende também a rede, por conexão cifrada, numa segunda porta (padrão 8361); este computador continua
  abrindo como antes. O certificado é desta instalação: a autoridade é gerada na primeira vez, guardada no banco e só
  vale para endereços da rede interna, então, instalada nos computadores da equipe, não serve para se passar por site
  nenhum da internet. A tela mostra os endereços, a impressão digital e o passo a passo de instalar o certificado.
* Servidor de e-mail (Configurações, Servidor de e-mail): a conexão é sempre cifrada (desde o início ou STARTTLS
  obrigatório; servidor sem a cifra é recusado antes da senha sair), a senha só entra (a tela nunca a mostra), Testar
  conexão e e-mail de teste para quem clicou. Usuários ganham o campo e-mail.
* Avisos por e-mail para a equipe: entradas novas na fila (no máximo um e-mail a cada 10 minutos, para quem atende a
  fila) e o resumo da manhã (tarefas atrasadas, de hoje e a fila, uma vez por dia, na hora escolhida). Cada pessoa
  liga e desliga os seus em Minhas preferências. O e-mail diz só quantas, com o link; nunca o nome nem o contato de
  cliente. Falha passageira tenta de novo em 1, 5, 30 e 120 minutos; recusa definitiva do servidor (resposta 5xx,
  como caixa inexistente) desiste na hora.
* Registro por meio na linha do tempo: acima do campo da ficha escolhe-se Nota, Ligação, WhatsApp, E-mail, Reunião ou
  Visita; o registro aparece com o nome e o ícone do meio, e, com mais de um meio na ficha, dá para filtrar por ele.
  As notas que já existiam continuam notas. Quem só consulta vê o meio, não o texto. Na API, `tipo` no
  `POST /pessoas/{id}/notas`, `registro=` em `/pessoas/{id}/eventos` e a contagem por meio no resumo da ficha.

### Mudado

* Visual novo: barra de navegação escura com a marca, cada pessoa com o avatar na sua cor, a ficha com uma faixa no
  topo na cor do estágio, a lista de pessoas com um filete na cor do estágio, cada etapa do funil com a sua cor, os
  números do Hoje com ícone e a tarefa com o ícone do seu tipo (ligação, WhatsApp, e-mail, reunião, visita). Os selos
  de "Cliente" e "Em negociação" e os avisos sobre fundo claro ficaram mais escuros: estavam abaixo do contraste
  mínimo de leitura (4,5:1) no tema claro. Um teste confere o contraste de cada par de cores nos dois temas.
* A interface chega menor ao navegador: o executável leva cada arquivo também comprimido em gzip e brotli, feitos uma
  vez na compilação, e entrega o que o navegador aceita (o maior arquivo passa de 4,2 MB para 0,95 MB em brotli ou
  1,35 MB em gzip). O Chrome e o Edge só pedem brotli em HTTPS ou no próprio computador; pela rede em `http://` sai o
  gzip. Cada arquivo leva a sua marca (`ETag`): ao abrir de novo, o navegador confere e o servidor responde 304, sem
  baixar outra vez.

### Corrigido

* O contrato da API (`openapi.json`) descrevia os filtros de consulta (`?grupo=`, `?limite=`, `?rev=`...) de 25
  rotas como parâmetros de caminho obrigatórios: um cliente gerado a partir dele montava a URL errada. Agora saem como
  parâmetros de consulta, e um teste recusa parâmetro de caminho que não está no caminho.
* Um endereço dentro de `/assets/` que não é arquivo da interface responde 404, e não a tela inicial.
* Telefone discado com o prefixo internacional `00` (`0055 11 98888-7777`) era recusado como inválido e, na
  importação, virava erro de linha. Agora vale como o `+`: `0055` é o Brasil e dá a mesma ficha que `+55` ou só o
  DDD; `00` com outro país vira o número internacional.
* Um erro inesperado dentro de uma rota fechava a conexão sem resposta. Agora volta como erro 500 no formato de sempre,
  com o número do pedido para achar o registro no servidor.
* A recusa por excesso de tentativas (login, envios de outro sistema, formulário do site e consulta de CNPJ/CEP) diz
  em quantos segundos tentar de novo (cabeçalho `Retry-After`).

## 0.3.0 - 2026-12-01

Busca global e paleta de comandos, dados de exemplo para ver o sistema funcionando antes do primeiro cadastro, e a
fila de entradas em "quem viu". Continua para Windows, num computador só. O banco da 0.2.0 abre nesta versão e as
colunas novas entram sozinhas na primeira partida; antes de trocar o executável, faça um backup (o passo a passo está
em "Atualizar para uma versão nova" no guia de instalação).

### Adicionado

* Dados de exemplo: em Configurações > Dados > "Dados de exemplo" (só o administrador), um clique carrega algumas
  fichas, negócios e tarefas fictícios para ver o funil, o painel e a tela Hoje funcionando; nos primeiros passos,
  "Ver com dados de exemplo" faz o mesmo enquanto não há ficha real. Os exemplos não têm documento nem telefone, o
  e-mail é do domínio reservado `example.com` e cada um aparece com o selo "exemplo" em todas as telas; o negócio ou a
  tarefa criados depois numa ficha de exemplo também levam a marca. Ficam de fora da planilha, dos avisos para outro
  sistema, da foto do funil e da mescla. Remover tira tudo de uma vez, depois de confirmar as quantidades (se mudaram
  no meio, nada sai); o que foi registrado sobre um exemplo mexido fica na linha do tempo. API: `GET /exemplos`,
  `POST /exemplos` e `POST /exemplos/remover`.
* Busca global e paleta numa caixa só, no topo: **Ctrl+K** (ou Cmd+K) em qualquer lugar, ou **/** fora de um campo.
  Vazia, mostra o que criar (pessoa, negócio, tarefa) e para onde ir; digitando, as ações que casam (inclusive as
  telas de Configurações e o tema) e, a partir de 2 caracteres, pessoas, negócios e tarefas em grupos, até 5 por
  grupo, do melhor achado para o pior (igual, começa, palavra que começa, contém). Acento e maiúscula não importam e
  as palavras valem em qualquer ordem. Documento e telefone ou e-mail acham só pelo valor inteiro, e o achado nunca
  mostra o documento nem o contato. Cada grupo aparece só para quem o lê; quem vê dado pessoal fica em "quem viu".
  A tarefa abre o negócio dela, senão a ficha. API: `GET /busca`.
* A fila de entradas entra em "quem viu": cada entrada que vem na tela de quem tria fica registrada (pessoa da
  equipe, entrada, dia, quantas vezes), com a mesma guarda de um ano da ficha, e a entrada anonimizada não conta. A
  trilha de acesso ganha o cartão "Entradas da fila"; na trilha de uma ficha, aparecem as entradas que viraram ou
  foram juntadas a ela. O registro vai na exportação do titular. API: `GET /trilha/vistos` ganha `entradas`.

## 0.2.0 - 2026-12-01

Painel, segmentos e ação em lote, campos customizados no negócio e na planilha, conversa no WhatsApp. Continua para
Windows, num computador só. O banco da 0.1.0 abre nesta versão e as tabelas novas entram sozinhas na primeira
partida; antes de trocar o executável, faça um backup (o passo a passo está em "Atualizar para uma versão nova" no
guia de instalação).

### Adicionado

* Como o funil estava em cada dia: o programa tira uma foto do funil (abertos, valor e parados por etapa e por
  responsável) ao abrir e a cada 10 minutos, e a última do dia fica. No painel, o cartão "Como o funil estava" mostra
  os dias do período, com os parados na base da coluna; hoje é o funil de agora. Dia em que o programa não esteve
  aberto aparece como "sem foto", nunca como zero. A foto não guarda nada da pessoa (fora da anonimização) e vai no
  backup com o resto do banco. API: `historico` em `GET /painel`.
* O número do painel abre a lista por trás dele, com o mesmo número: ganhos, perdidos, valores, negócios abertos no
  período, cada motivo de perda, os parados de cada etapa e as células da equipe abrem a nova lista de negócios
  (abertos e fechados, com a quantidade e a soma de tudo que o filtro pega); pessoas novas, cada origem e cada faixa
  de dias sem contato abrem a lista de pessoas, que mostra quantas o filtro pega. Cada filtro aparece como chip e sai
  sozinho; a ação em lote e "Salvar como segmento" partem do mesmo filtro. "Ver em lista" no quadro do funil. API:
  `GET /negocios` (estado, funil, etapa, motivo, responsável ou sem responsável, dias de fechamento e de abertura,
  parados) e `GET /pessoas/contagem`; `criada_de`, `criada_ate`, `origem` e `contato` em `GET /pessoas`.
* Conversa no WhatsApp com mensagem pronta: botão na ficha (número, modelo, texto que se pode mudar) que registra
  a conversa na linha do tempo e abre o WhatsApp com o texto; "Marquei como enviada" conta como contato. Modelos
  de mensagem em Configurações (gestor e administrador), com variáveis de uma lista fechada e a finalidade de cada
  um: a de marketing só abre para quem consentiu. O sistema não envia nada nem guarda o texto.
* Campos customizados do negócio: em Campos, o administrador escolhe "Na ficha" ou "No negócio". O campo do
  negócio aparece na folha de negócio novo, no cartão "Campos" e na edição do negócio, com as mesmas regras da ficha
  (tipo conferido no servidor, obrigatório que não trava negócio antigo nem o que a triagem abre, sensível e texto
  ocultos para quem não vê dado pessoal, linha do tempo só com o nome do campo).
* Campos customizados na lista e na planilha: a lista de pessoas filtra por um campo (opção e sim/não pelo valor;
  número, valor em reais e data por faixa; qualquer campo por "Preenchido" ou "Sem valor", que mostra as fichas
  pendentes) e mostra até 3 campos como coluna, lembrados no navegador. Para quem não vê dado pessoal, o campo
  sensível aparece "oculto" na coluna e só filtra por ter ou não ter valor. A importação manda a coluna para um
  campo customizado (sugerido pelo nome do campo, pela chave ou por `campo:<chave>` no cabeçalho), confere o valor
  pelo tipo e exige o obrigatório na coluna mapeada; a exportação leva os campos ativos no fim e volta pela
  importação. API: `campo`, `campo_valor`, `campo_de`, `campo_ate`, `campo_vazio` e `colunas` em `GET /pessoas`;
  `campos` no pedido e na simulação da importação.
* Segmentos: uma pergunta salva sobre as pessoas ("clientes com a etiqueta vip", "sem contato há 30 dias"), que
  roda de novo a cada vez, nunca uma lista guardada. Na lista de pessoas, o seletor "Segmento" traz os prontos
  (Minhas pessoas, Sem contato há 30 dias, Com tarefa atrasada, Interessados da semana, Sem responsável), os seus e
  os que os outros compartilharam, cada um com quantas pessoas atendem agora; o segmento escolhido junta com a
  busca e os outros filtros. "Salvar como segmento" parte do filtro de agora (a busca por texto não entra) e o
  editor monta a pergunta: todas ou alguma de até 20 condições, cada uma com "é" ou "não é" (estágio, tipo,
  etiqueta, responsável, "o responsável sou eu", campo customizado, dias sem contato, cadastrada nos últimos dias,
  negócio aberto, tarefa atrasada), mostrando a contagem enquanto edita. Pergunta sem condição ou com valor vazio
  é recusada (pegaria todo mundo). O segmento roda com a permissão e a máscara de quem roda: para quem não vê dado
  pessoal, o que filtra pelo valor de um campo sensível não roda nem conta. Campo desativado deixa o segmento
  "não roda", com a condição apontada. Cada usuário tem até 50; só quem criou altera; o administrador arquiva o
  compartilhado de outro; os prontos não se alteram. API: `GET/POST /segmentos`, `POST /segmentos/contagem`,
  `PUT/DELETE /segmentos/{id}` e `segmento_id` em `GET /pessoas`.
* Ação em lote na lista de pessoas: "Ação em lote" põe ou tira uma etiqueta, troca o responsável ou agenda uma
  tarefa para todas as pessoas do filtro de agora (com o segmento), não só as que aparecem na tela. O botão diz em
  quantas pessoas vai aplicar; se a lista mudar até o clique, nada muda e o número é contado de novo. No máximo 500
  por vez, tudo ou nada; quem já estava assim não ganha revisão nem linha do tempo, e o resultado diz quantas
  eram. Cada mudança entra na linha do tempo da pessoa com o número do lote, e a trilha registra o lote sem a lista
  de pessoas. Etiqueta e responsável pedem quem cadastra; a tarefa para outra pessoa, quem distribui tarefas. API:
  `POST /pessoas/lote/previa` e `POST /pessoas/lote`.
* Painel, na barra lateral: os números de hoje, 7 dias, 30 dias, este mês, mês passado ou de datas escolhidas (até
  366 dias), cada um comparado com o mesmo trecho anterior (o mês até hoje contra o mês anterior até o mesmo dia).
  Ganhos, valor ganho, perdidos e conversão; o funil de agora por etapa, com os parados; por que perdemos; tarefas
  vencidas, para hoje e feitas; os negócios abertos no período e como estão ("ainda vai mudar" enquanto é cedo);
  tempo sem contato em faixas; de onde vieram as pessoas novas e quantas viraram ganho; pessoas novas por dia (por
  semana acima de 31 dias). Sem base para comparar, o painel diz isso em vez de inventar um percentual; uma conta
  que falha mostra o erro, nunca zero. Filtra por funil e por pessoa da equipe; a tabela da equipe lado a lado é só
  de gestor e administrador. API: `GET /painel`.
* Tutorial do primeiro dia (`docs/TUTORIAL.md`), telas no README e a lista do que vem depois (vários idiomas,
  aplicativo nativo para Android).

## 0.1.0 - 2026-11-29

Primeira versão, para Windows, num computador só.

### Mudado

* O texto da caixa de ofertas sai do canal de entrada e passa a ser o da finalidade Marketing: o canal só diz se
  pede o consentimento. A migração leva os textos que os canais já mostraram para as versões do Marketing.
* `rust-version` do workspace passa a 1.94 (exigido pelo sqlx 0.9).
* Máscara do perfil consulta, no servidor e por tipo: CPF `529.***.***-25`, CNPJ `11.***.***/****-81`, telefone
  com o DDD e os quatro últimos, e-mail com a primeira letra do nome e do domínio, nascimento escondido, endereço só
  com cidade, UF e o começo do CEP. Observação, texto das notas, mensagem da entrada, resultado da tarefa e motivo
  escrito da perda ficam de fora da resposta (a linha do tempo diz "texto oculto"), em toda rota de leitura.
* Conferir fichas parecidas passa a pedir permissão de cadastrar: devolver o nome a partir do documento desfaria a
  máscara de quem só lê.

### Adicionado

* Guia de instalação no Windows (`docs/INSTALACAO_WINDOWS.md`): conferir o download, primeira partida, backup,
  atalho com opções, atualização e desinstalação. Esta versão é para um computador só.
* Aberto sem argumento (dois cliques no Windows), o executável sobe o servidor e abre a tela numa janela
  própria, sem barra de endereço (Edge, Chrome ou Brave; sem nenhum deles, uma aba do navegador padrão); com o
  programa já aberto, abre só a tela de novo; se der erro, a janela espera um Enter antes de fechar.
* Campos customizados da ficha: o administrador cria campos de texto, número, valor em reais, data, sim ou não e lista
  de opções, com nome, ajuda e ordem. A chave nasce do nome e não muda (é o nome do campo na API). O valor é conferido
  pelo tipo: número com vírgula decimal (`1.234` sozinho é ambíguo e volta com o motivo), valor em reais pela mesma
  regra do negócio, data em `dd/mm/aaaa` ou `AAAA-MM-DD`. Obrigatório vale para a ficha nova (o cadastro rápido pede o
  campo) e não trava a ficha de antes, que aparece pendente; a entrada aceita na triagem nasce pendente. Desativar
  esconde e guarda o valor, a opção que sai da lista se arquiva, o tipo só muda sem valor e apagar só acontece sem
  valor. O campo sensível e todo campo de texto ficam ocultos para quem não vê dado pessoal. A anonimização apaga os
  valores, a exportação do titular os leva e a mescla passa o valor só onde a ficha que fica não tem (o desfazer
  devolve). A linha do tempo diz qual campo mudou, nunca o valor.
* Anexos na ficha: PDF e imagens PNG, JPEG e WebP, até 10 MB cada e 25 por ficha. O tipo é conferido pelos bytes (o
  arquivo com a extensão trocada é recusado com o motivo), o mesmo arquivo entra uma vez e o nome perde caminho e
  caractere perigoso. O arquivo fica dentro do banco cifrado e vai no backup. Baixar é sempre download e só para quem
  vê dado pessoal, e conta em "quem viu"; o perfil consulta vê que há anexo, o tipo e o tamanho, sem o nome. A linha
  do tempo registra anexar e remover com o tipo e o tamanho, nunca o nome. A mescla leva os anexos (o desfazer
  devolve), a anonimização apaga e a exportação do titular leva o arquivo em base64. Rotas `/pessoas/{id}/anexos` e
  `/anexos/{id}`.
* Pedido maior que o aceito pela rota responde 413 (`geral.corpo_grande`) no formato único.
* Consulta de CNPJ e CEP num serviço público, desligada até o administrador ligar: na edição da ficha, "Buscar dados
  do CNPJ" mostra razão social, fantasia, situação e endereço para quem cadastra escolher usar, e "Buscar endereço do
  CEP" preenche a linha do endereço; só os campos vazios mudam e nada é gravado sem o Salvar. Serviços escolhidos e
  ordenados pelo administrador (BrasilAPI e OpenCNPJ; ViaCEP e BrasilAPI), com Testar por um CNPJ e um CEP públicos.
  Só CNPJ com dígito válido e CEP dentro da faixa de um estado saem; CPF nunca. "Não existe" só quando todos dizem que
  não; memória local de 30 dias (1 dia para "não existe"); quadro de sócios fora; razão do empresário individual sem
  o CPF; até 20 consultas por usuário por minuto. Rotas `/consulta` e a opção de teste `servir --consulta-base`.
* Avisos para outro sistema (webhook de saída), só para o administrador: destinos com os eventos escolhidos (cadastro,
  estágio, negócio aberto, mudou de etapa, ganho, perdido, reaberto, tarefa agendada e feita, chegou pela entrada),
  assinados no formato Standard Webhooks, com segredo mostrado uma vez e giro em que o anterior assina junto por 24
  horas. A fila nasce da linha do tempo: o aviso só sai de mudança gravada. Sem contato por padrão; o corpo é montado
  na hora do envio e a ficha anonimizada não sai. Tentativas em 5 s, 5 min, 30 min, 2 h, 5 h, 10 h e 10 h; resposta
  410 ou 5 dias sem entrega desligam o destino. Testar envia um aviso de verdade; as entregas mostram cada tentativa
  e reenviam a que falhou. O endereço é conferido contra o próprio servidor, a rede interna e os metadados de nuvem
  no cadastro, a cada envio e na resolução do nome; sem redirecionamento e sem proxy. Rotas `/saidas`, permissão
  nova `integracao_gerir` e a opção de teste `servir --saida-local`.
* Livro de incidentes de segurança (gestão e administração): registro de todo incidente, comunicado ou não, guardado
  no mínimo 5 anos do registro e só de inserção; avaliação com o teste cumulativo do regulamento da ANPD (afeta
  direitos e ao menos um critério); prazos em dias úteis com os feriados nacionais e os locais (ANPD e titulares,
  declaração, complemento), em dobro para pequeno porte; motivo da demora quando passa do prazo; os 12 itens do
  comunicado à ANPD montados com o que falta; dados do controlador e do encarregado. O livro volta inteiro ao banco
  restaurado de um backup de antes, por um arquivo cifrado ao lado do banco.

* Trilha de acesso (gestão e administração): quem abriu ficha e lista de pessoas com o dado pessoal à mostra, por
  pessoa da equipe e dia, guardada por um ano, e as operações sensíveis (exportar, anonimizar, backup). Filtro por
  pessoa da equipe e período; "Quem viu" na ficha abre só a dela. A exportação do titular leva quem viu a ficha.

* Direitos do titular (LGPD arts. 16, 18 e 19): pedido registrado na ficha com o tipo, o canal e o dia em que
  chegou, prazo de 15 dias (de 1 a 30 pela tela), página "Pedidos do titular" com os abertos do prazo mais curto ao
  mais longo e os atrasados, e aviso no Hoje. Exportar tudo o que o sistema tem da pessoa em JSON (por tabela) ou em
  planilha. Eliminar em dois passos, só pelo administrador: a prévia diz o que some, o que fica sem identificar a
  pessoa e o que fica guardado; a confirmação anonimiza todas as fichas da pessoa numa transação, e a mescla deixa
  de se desfazer. Lista de supressão: a planilha não traz a pessoa de volta, o envio novo dela chega com aviso e o
  backup de antes restaurado não a ressuscita.
* Consentimento por finalidade (LGPD arts. 7, 8 e 37): página "Finalidades e bases" com a base legal e o registro
  de cada operação (que dados, por quanto tempo, quem acessa, com quem se compartilha), para imprimir; Atendimento e
  Marketing vêm com a instalação. O texto que a pessoa lê fica em versões que não mudam, com a impressão SHA-256; a
  versão que muda a finalidade pede o aceite de novo. Na ficha, um cartão por finalidade com o estado, o histórico e
  os botões de registrar o aceite (lendo o texto vigente) e a revogação (com o motivo). A entrada aceita ou juntada
  leva o aceite do formulário com o texto que a pessoa viu; a planilha nunca traz aceite; a mescla não leva o aceite
  para a ficha que fica.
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
