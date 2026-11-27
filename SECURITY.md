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

## Material de teste

O arquivo `.gitignore` bloqueia `*.pfx`, `*.p12`, `*.pem`, `*.key` e `.env` para que material real não entre por
engano. Para varrer segredo no repositório, use o `gitleaks` com a configuração da raiz (`.gitleaks.toml`), que usa
as regras padrão.

## Dependências

O CI roda `cargo deny check licenses advisories`. Os avisos conhecidos e aceitos ficam em `deny.toml`, cada um com o
motivo; mudar essa lista exige justificativa no pedido de mudança.
