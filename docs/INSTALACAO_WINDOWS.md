# Instalação no Windows

O gaiacrm360 é um executável só (`gaiacrm360.exe`), com a interface dentro. Não há instalador: ele roda da pasta
onde você o puser, e o banco fica ao lado dele. Precisa de Windows 10 ou 11 de 64 bits e de um navegador atual.

## 1. Baixar e conferir

1. Baixe o `gaiacrm360.exe` na página de versões do repositório
   (<https://github.com/Admnwk/gaiacrm360/releases>).
2. Confira se o arquivo chegou inteiro: no PowerShell, na pasta do download,

   ```
   Get-FileHash .\gaiacrm360.exe -Algorithm SHA256
   ```

   O resultado tem de ser igual ao SHA-256 publicado na página da versão. Diferente: apague e baixe de novo.

## 2. Escolher a pasta

Crie uma pasta sua, por exemplo `gaiacrm360` na raiz do disco, e ponha o executável nela. Evite "Arquivos de Programas": o
programa grava o banco, o segredo e os backups em `dados\`, ao lado do executável, e ali o Windows não deixa gravar.

## 3. Primeira partida

Abra o `gaiacrm360.exe` com dois cliques. O Windows pode avisar que o programa não é conhecido (o executável não é
assinado): "Mais informações" e "Executar assim mesmo".

A janela que abre é o servidor. Na primeira vez ela mostra, uma vez só:

* a **senha provisória** do usuário `admin` (a primeira entrada pede a troca);
* a **frase de recuperação** do banco.

Em seguida a tela do programa abre sozinha, numa janela própria, sem barra de endereço: pelo Edge, que vem com o
Windows, ou pelo Chrome ou pelo Brave. Sem nenhum deles (só com o Firefox, por exemplo), ela abre numa aba do
navegador padrão. O endereço é `http://127.0.0.1:8360/`.

São duas janelas: a do servidor (preta, com o texto) e a tela do programa. Fechar a tela não para o programa: dois
cliques no `gaiacrm360.exe` de novo abrem só a tela. Para parar o programa, feche a janela do servidor.
Os avisos e os erros do servidor ficam também na pasta `registro`, ao lado do banco: se a tela mostrar um erro com
código, é ali que ele está. A senha provisória só aparece na janela.

**Antes de cadastrar qualquer pessoa, guarde fora deste computador:**

* a frase de recuperação (em papel, ou num gerenciador de senhas);
* uma cópia do arquivo `dados\gaiacrm360.segredo`.

O banco é cifrado por inteiro. Sem o segredo e sem a frase ele não abre, e ninguém consegue recuperar os dados.
Para o banco valer também contra o roubo do disco, o segredo não pode ficar no mesmo disco do banco: mova-o para um
pendrive ou uma pasta de rede e abra o programa com `--segredo` apontando para ele (veja a seção 6).

## 4. Primeiros passos dentro do programa

O cartão "Primeiros passos", na tela Hoje, guia o começo. Em resumo:

1. Troque a senha do `admin`.
2. Em **Configurações > Usuários**, crie um usuário para cada pessoa que vai usar, com o perfil de cada uma. A
   senha de cada usuário novo aparece uma vez; entregue-a à pessoa, que troca na primeira entrada.
3. Se for usar o formulário de interessados no seu site, publique antes o texto do consentimento de marketing em
   **Configurações > Finalidades e bases**.

## 5. Backup

O programa faz um backup sozinho a cada 24 horas em `dados\backup`. Cada backup sai cifrado, é conferido e leva o
cofre da chave ao lado. Vão para a mesma pasta a lista de eliminações e o livro de incidentes. Para ter uma cópia em outro lugar (outro disco, pendrive, pasta de rede), abra o programa com
`--backup-espelho PASTA`. Quantos backups guardar e o botão "Fazer backup agora" ficam em **Configurações > Backup**. Se o backup parar de sair, quem é administrador vê o aviso na tela Hoje.

### Restaurar neste computador

Restaurar é com o programa fechado. Abra um PowerShell na pasta do programa:

```
.\gaiacrm360.exe restaurar --de dados\backup\gaiacrm360_AAAAMMDD-HHMMSSZ.db
```

O banco de antes fica guardado em `dados\antes_da_restauracao_<data>`; se a restauração falhar, ele volta ao lugar. O
segredo que vale é o que abria o banco quando o backup foi feito.

Se o computador desligar no meio da restauração, o programa avisa ao abrir: rode o mesmo comando de novo.

O programa não abre, e diz por quê, quando o arquivo do banco sumiu, ficou vazio ou está danificado. Nada é criado nem
gravado por cima: restaure o backup mais novo com o comando acima.

### Restaurar em outro computador

Você precisa da pasta dos backups (`dados\backup` ou a do espelho) e da cópia do `gaiacrm360.segredo`.

1. Ponha o `gaiacrm360.exe` numa pasta, como na seção 2, e **ainda não o abra**.
2. Crie ali a pasta `dados` e ponha nela só a cópia do `gaiacrm360.segredo`.
3. Num PowerShell na pasta do programa, troque `PASTA` pela pasta dos backups:

   ```
   .\gaiacrm360.exe restaurar --de PASTA\gaiacrm360_AAAAMMDD-HHMMSSZ.db
   ```

4. Abra o programa com dois cliques. Os usuários e as senhas são os do backup.

### Restaurar só com a frase de recuperação

Sem o segredo, a frase cria outro. Siga os passos acima, mas deixe a pasta `dados` vazia e, antes do `restaurar`, rode:

```
.\gaiacrm360.exe cofre recuperar --novo dados\gaiacrm360.segredo --banco PASTA\gaiacrm360_AAAAMMDD-HHMMSSZ.db
```

O programa pede a frase. O segredo novo abre só o backup indicado no comando: guarde uma cópia dele fora do computador.

## 6. Abrir com opções (atalho)

Os dois cliques usam o padrão. Para usar opções, crie um atalho para o `gaiacrm360.exe` e, em **Destino**, acrescente
`servir` e as opções depois do caminho. Por exemplo, segredo no pendrive e backup espelhado (troque `PASTA` pelo caminho da pasta do programa e
`PENDRIVE` pela letra do pendrive):

```
PASTA\gaiacrm360.exe servir --segredo PENDRIVE\gaiacrm360.segredo --backup-espelho PENDRIVE\backup-crm
```

Todas as opções: `gaiacrm360.exe --help` num PowerShell.

## 7. Uso pela rede

O computador onde o programa roda abre sempre em `http://127.0.0.1:8360`. Para a equipe usar de outros computadores e
celulares da mesma rede:

1. Neste computador, em **Configurações > Uso pela rede**, marque "Atender os outros computadores da rede", deixe a
   porta 8361 (ou outra) e salve. Feche a janela do gaiacrm360 e abra de novo. Se o Windows perguntar se libera o
   programa na rede, escolha só as redes privadas.
2. A tela passa a mostrar o endereço para a equipe (`https://<número deste computador>:8361`) e o botão para baixar o
   certificado desta instalação (`gaiacrm360-autoridade.crt`), com a impressão digital.
3. Em cada computador ou celular da equipe, instale o certificado uma vez, conferindo a impressão digital:
   - **Windows:** dois cliques no arquivo, Instalar Certificado, Máquina Local, "Colocar todos os certificados no
     repositório a seguir", **Autoridades de Certificação Raiz Confiáveis**, Concluir.
   - **Android:** Configurações, Segurança, Criptografia e credenciais, Instalar um certificado, Certificado de CA.
   - **iPhone:** abra o arquivo, instale o perfil em Ajustes e ligue a confiança em Ajustes, Geral, Sobre, Ajustes de
     Confiança de Certificados.
4. Abra o endereço no navegador e entre com o seu usuário.

O certificado só vale para endereços da rede interna e para o próprio computador: mesmo instalado, não serve para se
passar por nenhum site da internet. Se o roteador der outro número a este computador, o endereço muda (o certificado
é refeito sozinho ao abrir o programa); para não mudar, fixe o número no roteador ("reserva de IP"). O uso pela
internet, fora da loja, não está nesta versão.

## 8. Senha esquecida

Com o programa fechado, num PowerShell na pasta dele:

```
.\gaiacrm360.exe redefinir-senha admin
```

## 9. Atualizar para uma versão nova

1. Faça um backup (**Configurações > Backup**, "Fazer backup agora").
2. Feche o programa.
3. Troque o `gaiacrm360.exe` pelo novo (conferido como na seção 1), na mesma pasta.
4. Abra de novo. Na primeira partida da versão nova o banco é atualizado sozinho. Quando a versão nova
   muda o banco, o programa guarda antes uma cópia em `dados\backup` e mostra o nome dela na janela: é a que serve para
   voltar à versão anterior.

## 10. Desinstalar

Feche o programa e apague a pasta. Antes, se quiser guardar os dados, copie a pasta `dados\` inteira (banco, cofre,
segredo e backups).
