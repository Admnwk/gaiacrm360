# Segurança

## Como relatar uma vulnerabilidade

Use o relato privado de vulnerabilidade do GitHub: na página do repositório, aba **Security**, botão
**Report a vulnerability** (em português, "Relatar uma vulnerabilidade"). Só quem mantém o repositório lê o relato.
Não abra uma issue pública nem um pedido de mudança para um problema de segurança, e não mande o relato por e-mail:
este projeto não usa e-mail para isso.

Descreva o que acontece, como reproduzir (de preferência com os documentos fictícios de
`crates/crm360-core/tests/higiene_documentos.txt`) e qual o efeito. Nunca anexe senha, token nem dado de pessoa ou
empresa de verdade: se o problema só aparece com dado real, descreva-o sem enviar o dado.

Vale o que está no código da versão mais recente do ramo principal; não há versões antigas mantidas.

## O que o projeto trata como segredo e como dado pessoal

Um CRM guarda dado pessoal de terceiros. O projeto trata como segredo as senhas, os tokens e a chave do banco, e
como dado pessoal o documento, o telefone, o e-mail e o endereço de cada pessoa cadastrada. As regras valem para todo
o código, desde já:

* mensagem de erro, resposta da API e registro do servidor não levam senha, token, caminho de arquivo nem dado
  pessoal;
* segredo não vem por argumento de linha de comando nem fica em arquivo de configuração;
* exemplo, teste e relato usam só dado fictício.

As proteções de cada parte (login, sessão, permissões, cifra do banco, backup) serão descritas aqui à
medida que entrarem no código.

### Cifra do banco

* O arquivo do banco é cifrado por inteiro pelo SQLCipher, com uma chave de 256 bits sorteada na criação. O servidor
  confere, ao abrir, que o arquivo não está legível; um banco em claro é recusado e passa antes pelo `cifrar-banco`.
* A chave nunca fica em claro no disco: vive em `<banco>.cofre`, embrulhada em AES-256-GCM por uma chave derivada do
  segredo do operador (Argon2id, 64 MiB, 3 passadas). Uma segunda via, embrulhada pela frase de recuperação, fica no
  mesmo cofre. Trocar o segredo ou gerar frase nova reembrulha a mesma chave; o banco não muda.
* Sem cofre e com banco existente, nenhuma chave nova é criada. O cofre é gravado num temporário e trocado de uma vez.
* A chave não vai ao registro: a conexão do banco desliga o registro de comandos do sqlx, que mostraria o `PRAGMA key`.
* O segredo vem de um arquivo (`--segredo` recebe o caminho, nunca o valor); a frase de recuperação é lida da entrada
  padrão. O backup leva o cofre e nunca o segredo nem a frase.
* Limites: com o segredo no mesmo disco do banco, a cifra protege as cópias do banco e do cofre levadas sem o
  segredo, mas não o roubo do disco inteiro. A chave fica na memória do processo enquanto ele roda.

### Backup e restauração

* O backup é um `VACUUM INTO` no banco vivo: sai cifrado com a mesma chave, é aberto e conferido
  (`integrity_check`, `cipher_integrity_check`, `foreign_key_check`, contagem por tabela) e leva o cofre ao lado.
  Cópia que não passa é apagada. O segredo e a frase nunca vão junto.
* A tela de backup é só do administrador e mostra só o nome do arquivo, nunca a pasta do servidor; o registro do
  servidor também leva só o nome.
* Restaurar é pela console, com o servidor parado: o servidor segura uma trava do sistema operacional sobre o banco
  enquanto roda, e a restauração (como um segundo servidor no mesmo banco) é recusada com ela. Antes de trocar, o
  backup é conferido e a versão do banco dele não pode ser mais nova que a do programa; o banco de antes fica
  guardado inteiro, com o cofre, e a troca vai para a trilha.
* Um backup antigo traz de volta o que foi apagado depois dele. Para os pedidos de eliminação, a lista de
  supressão (abaixo) fica também num arquivo ao lado do banco que a restauração não troca: ao abrir o banco
  restaurado, quem pediu a eliminação depois do backup é anonimizado de novo.

### Direitos do titular

* O pedido do titular (LGPD art. 18) fica registrado com o dia em que chegou e o prazo (15 dias corridos, de 1 a 30
  pela tela); não tem texto livre e o banco recusa apagá-lo ou mudar outra coisa além da resposta, que é uma vez.
* A exportação leva tudo o que o sistema tem da pessoa: todas as fichas dela (as mescladas nos dois sentidos),
  tabela por tabela, e o registro das finalidades. Nunca leva dado da equipe (usuário, senha, sessão) nem segredo
  da instalação. Na planilha, célula com cara de fórmula é neutralizada. Exportar exige ver o dado pessoal e fica na
  trilha.
* Eliminar é anonimizar, só pelo administrador, só com um pedido de eliminação aberto e depois de ver a prévia: tudo
  numa transação. Contatos, endereços, etiquetas e vínculos somem; nome, documento e texto livre (observação, notas,
  título e resultado de tarefa, mensagem do envio, registro da mescla) são apagados; o que a lei pede para guardar
  fica sem identificar a pessoa (valor e datas do negócio fechado, o fato de cada evento, o consentimento e o
  pedido). O destino de cada coluna de cada tabela está declarado no código, e um teste reprova coluna nova sem
  destino.
* A lista de supressão guarda só impressões (HMAC com uma chave derivada da chave do banco) do documento e dos
  contatos, mais os ids das fichas: a planilha não cadastra a pessoa de novo e o envio novo dela pelo formulário
  chega com um aviso (o envio é dela; quem decide é a equipe). O arquivo da lista ao lado do banco só vale para o
  banco que o gravou.
* Limites: o cadastro manual de alguém com o mesmo documento não é barrado (a pessoa pode voltar a ser cliente); o
  pedido precisa de uma ficha (pedido de quem não está cadastrado se responde fora do sistema).

### Máscara e trilha de acesso

* O perfil consulta recebe o dado pessoal mascarado pelo servidor, nunca pela tela: a resposta da API já sai com o
  documento (`529.***.***-25`), o telefone (DDD e os quatro últimos), o e-mail (primeira letra do nome e do domínio)
  e o endereço (cidade, UF e começo do CEP) em parte, o nascimento escondido, e sem o texto livre (observação,
  notas, mensagem da entrada, resultado de tarefa, motivo escrito da perda). Dos valores de cada evento, só passam
  as chaves de uma lista no código; chave nova nasce escondida. Um teste percorre toda rota de leitura do contrato
  com o perfil consulta e reprova a que entrega um valor da ficha de teste.
* A busca só casa documento, telefone e e-mail inteiros: um pedaço nunca acha, então não dá para adivinhar o valor
  aos poucos. Conferir fichas parecidas (o nome a partir do documento ou do telefone) exige permissão de cadastrar.
* Quem vê o dado pessoal deixa rastro: cada ficha aberta (usuário, ficha, dia, quantas vezes, primeira e última) e
  cada página da lista de pessoas (usuário, dia, quantas páginas e linhas) e cada entrada da fila que vem na tela de
  quem tria (usuário, entrada, dia, quantas vezes, primeira e última; a anonimizada não conta, porque não mostra mais
  nada). Se o registro falha, a resposta não sai.
  O banco recusa diminuir as contas, mudar o usuário, a ficha ou o dia e apagar antes de um ano do registro mais
  novo; depois de um ano o registro sai. A trilha de acesso (gestão e administração) mostra isso e as operações que
  tiram dado do sistema (exportar, anonimizar, backup).
* Limites: a ficha mascarada não serve para editar (endereço e observação voltariam vazios); hoje nenhum perfil
  cadastra sem ver o dado pessoal, e um teste reprova o perfil que fizer isso.

### Livro de incidentes

* Todo incidente de segurança com dado pessoal é registrado, comunicado ou não (regulamento de comunicação de
  incidente da ANPD, Res. CD/ANPD 15/2024, art. 10), e fica no mínimo 5 anos contados do registro. O livro é só de
  inserção: avaliação, comunicados, declaração, complemento, decisão de não comunicar e encerramento são linhas
  novas, e o banco recusa mudar ou apagar qualquer linha. Não há expurgo: 5 anos é o mínimo.
* Os prazos são contados pelo sistema em dias úteis (fora sábado, domingo, os feriados nacionais de data fixa e os
  feriados locais que a organização cadastra), sem contar o dia de partida: ANPD e titulares em 3 dias do
  conhecimento, complemento em 20 dias do comunicado, declaração de que os titulares foram avisados em 3 dias do fim
  do prazo deles. Pequeno porte, declarado pela organização, conta em dobro os prazos de comunicar e de complementar.
  Comunicado depois do prazo pede o motivo da demora.
* "Tem de ser comunicado" é o teste cumulativo do art. 5: pode afetar significativamente direitos E envolve ao menos
  um dos seis critérios. Com a avaliação vigente dizendo que tem, "não comunicar" é recusado.
* O sistema monta os 12 itens do comunicado à ANPD e diz o que falta, mas não envia nada: o envio é pelo formulário
  da ANPD. O livro é só de quem gere (gestão e administração).
* Um backup antigo não encurta o registro: cada linha do livro vai também, cifrada com uma chave derivada da chave do
  banco (AES-256-GCM), para um arquivo ao lado do banco que a restauração não troca. Ao abrir o banco restaurado, o
  que foi registrado depois do backup volta, e a volta fica na trilha.
* Limites: o livro tem texto livre escrito pela equipe, e a tela avisa para não escrever nome, documento nem contato
  de titular; esse texto não passa pela anonimização do titular. A Sexta-Feira da Paixão e os feriados da cidade não
  entram sozinhos (são por lei local): sem eles o prazo calculado sai mais cedo, nunca mais tarde.

### Avisos para outro sistema

* Só o administrador cria, muda, testa e liga um destino de aviso (webhook de saída). Todo destino nasce desligado.
* Antes de gravar e a cada envio, o endereço é conferido: `https` (http só para destino marcado como rede interna),
  sem usuário nem senha no endereço, porta padrão para fora. Nunca recebe aviso o próprio servidor (127.0.0.0/8,
  `::1`, `localhost`), o enlace local (169.254.0.0/16, onde ficam os metadados de nuvem; `fe80::/10`), multicast,
  faixas reservadas e de documentação, e os formatos que escondem um IPv4 dentro do IPv6 (mapeado, NAT64, 6to4) com
  essas classes. A rede interna (RFC 1918, 100.64.0.0/10, `fc00::/7`) só com a marca do administrador. O endereço é
  lido como o navegador lê (`2130706433` e `0x7f.1` são 127.0.0.1).
* O nome do destino é resolvido pelo próprio envio, e a conexão vai para o endereço conferido: um nome que passa a
  apontar para dentro (DNS rebinding) é recusado na hora; um endereço proibido entre os devolvidos recusa o nome
  inteiro. O envio não segue redirecionamento e não usa proxy do sistema.
* Cada aviso vai assinado no formato Standard Webhooks (`webhook-id`, `webhook-timestamp`, `webhook-signature` com
  HMAC-SHA256 de `id.timestamp.corpo`). Depois de girar o segredo, o anterior assina junto por 24 horas.
* Por padrão o aviso não leva nome, contato nem título: só ids, códigos, estágio, etapa, valor e motivo da perda.
  Levar o contato é uma escolha do administrador por destino, com aviso na tela. O corpo é montado na hora do envio
  e nunca é guardado; evento ou ficha anonimizados a pedido do titular cancelam a entrega sem sair nada. O registro
  das tentativas guarda só o número da resposta e o código do resultado, nunca o que o outro sistema respondeu.
* A resposta 410 desliga o destino na hora; 5 dias seguidos só de falha, quando uma entrega acaba as tentativas, também.
  Dias sem evento não contam. Desligar cancela o que esperava, e o desligamento fica na trilha.
* `servir --saida-local` aceita o próprio computador como destino: é só para teste e o servidor avisa no registro.
* Limites: a conferência é por endereço, não por serviço; um destino na internet que encaminha para dentro da rede
  dele está fora do alcance deste servidor. A fila entrega pelo menos uma vez, sem ordem garantida: o outro sistema
  descarta a repetida pelo `webhook-id`.

### Consulta de CNPJ e CEP

* Nasce desligada. Só o administrador liga, escolhe os serviços (BrasilAPI e OpenCNPJ para CNPJ, ViaCEP e BrasilAPI
  para CEP; a ordem é a ordem em que são tentados) e testa. O endereço de cada serviço está no programa: a tela
  escolhe, não digita.
* Só sai deste servidor o CNPJ com dígito verificador válido (numérico ou alfanumérico) ou o CEP dentro da faixa de
  um estado, no corpo do pedido e nunca no endereço da página. CPF nunca é consultado.
* A consulta vai só para a internet, só por `https`, pela mesma rede segura dos avisos (a resolução do nome recusa a
  rede interna e o próprio servidor), sem seguir redirecionamento, sem proxy, com 6 segundos para responder e lendo
  no máximo 256 KB da resposta. Cada campo que volta é limpo (sem caractere de controle, até 200 caracteres) e a
  resposta tem de ser do CNPJ ou do CEP pedido, e do estado da faixa do CEP.
* "Não existe" só quando todo serviço perguntado disse que não existe com certeza; um que caiu ou pediu para esperar
  faz a resposta ser "indisponível" ou "limite". O cadastro funciona sem a consulta.
* Do que volta, entram só razão social, fantasia, situação, abertura, natureza e endereço: o quadro de sócios não é
  guardado nem mostrado, e a razão social do empresário individual sai sem o CPF que a Receita põe no fim. A memória
  local guarda "achou" por 30 dias e "não existe" por 1 dia; a do CNPJ de uma ficha anonimizada sai junto.
* A consulta não grava nada no cadastro: a tela mostra o que veio e quem cadastra escolhe usar, e só os campos vazios
  são preenchidos. Cada usuário faz no máximo 20 consultas por minuto, para o servidor não virar ferramenta de
  varredura e o serviço público não bloquear quem usa.
* `servir --saida-local --consulta-base URL` troca os serviços por um servidor de teste: é só para teste.

### Anexos

* O arquivo fica dentro do banco (cifrado como o resto e levado pelo backup); nada vai para pasta ao lado, e nenhum
  arquivo do disco usa o nome que veio.
* Entram só PDF, PNG, JPEG e WebP, conferidos pelos primeiros bytes: SVG, HTML, executável, planilha e arquivo com a
  extensão trocada são recusados. Arquivo vazio e acima de 10 MB também. A rota de anexar aceita até 15 MB de pedido
  (o arquivo em base64); as outras seguem com o limite comum.
* O nome é só para mostrar: sai sem caminho, sem caractere de controle nem de inversão de texto, sem os caracteres
  que o Windows recusa, sem nome reservado do Windows e com até 200 caracteres.
* Baixar exige ver dado pessoal, registra em "quem viu" e entrega sempre como download (`attachment`, nome em
  `filename` só com ASCII e em `filename*`), com `X-Content-Type-Options: nosniff`, `Cache-Control: private,
  no-store` e `Content-Security-Policy: sandbox`. O perfil consulta não recebe o nome.
* Uma ficha guarda até 25 anexos, contados na mesma transação que grava. O evento de anexar e de remover guarda o tipo
  e o tamanho, nunca o nome do arquivo (costuma levar o nome da pessoa). Remover apaga o arquivo.
* A anonimização apaga os anexos da pessoa (arquivo, nome e hash); a exportação do titular leva o arquivo.

### Campos customizados

* Só o administrador cria e muda campos: o campo `sensível` decide o que o perfil consulta vê.
* Para quem não vê dado pessoal, o valor do campo sensível e de todo campo de texto (texto livre) não sai do servidor;
  a ficha diz só que há valor oculto.
* O evento da alteração da ficha guarda a chave do campo que mudou, nunca o valor; o evento da configuração guarda a
  chave e o nome do campo.
* A anonimização apaga todos os valores da pessoa (inclusive os do negócio dela); a exportação do titular os leva.

### Consentimento

* O consentimento é só de inserção: conceder e revogar são linhas novas, e o banco recusa mudar ou apagar uma linha
  de consentimento ou uma versão de texto. O estado de agora é a linha mais nova.
* O registro não guarda IP nem texto livre: o que prova o aceite é a versão do texto (guardada inteira), o canal,
  quando e quem registrou. A impressão SHA-256 do texto (Unicode NFC, fim de linha `\n`) confere o texto fora
  daqui.
* A equipe só registra o aceite com o texto vigente; se outro texto foi publicado no meio, o pedido é recusado.
  O formulário público manda o id do texto que mostrou; um id que não é texto do Marketing não vale como aceite.
* Limite: o id do texto vai num campo escondido do formulário sem assinatura própria; quem envia pode apontar uma
  versão mais velha do Marketing, mas nunca um texto que não foi publicado.

### Mensagem pelo WhatsApp

* O sistema não envia mensagem: monta o link `https://wa.me/<número>?text=<texto>` e quem atende envia do próprio
  WhatsApp. O link nunca sai sem número (o link sem número abriria a lista de contatos e o texto iria para quem fosse
  escolhido); o número sai só de contato do tipo WhatsApp ou de telefone que seja celular.
* A conversa é registrada antes de o link voltar, com o modelo, a finalidade e o contato; nunca o texto nem o número.
* A finalidade com base no consentimento (o marketing sempre) só abre com o consentimento que vale; ficha excluída ou
  anonimizada não abre. A prévia e o link levam o número e o nome: só para quem escreve na ficha e vê dado pessoal, e
  a prévia fica na trilha de quem viu.
* O texto do modelo aceita só as variáveis da lista, trocadas uma vez (o valor nunca é trocado de novo); variável sem
  valor recusa em vez de mandar a mensagem pela metade.

## Material de teste

O arquivo `.gitignore` bloqueia `*.pfx`, `*.p12`, `*.pem`, `*.key` e `.env` para que material real não entre por
engano. Para varrer segredo no repositório, use o `gitleaks` com a configuração da raiz (`.gitleaks.toml`), que usa
as regras padrão.

## Dependências

O CI roda `cargo deny check licenses advisories`. Os avisos conhecidos e aceitos ficam em `deny.toml`, cada um com o
motivo; mudar essa lista exige justificativa no pedido de mudança.
