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

O navegador abre sozinho em `http://127.0.0.1:8360/`. Para parar o programa, feche a janela.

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
cofre da chave ao lado. Para ter uma cópia em outro lugar (outro disco, pendrive, pasta de rede), abra o programa com
`--backup-espelho PASTA`. Quantos backups guardar e o botão "Fazer backup agora" ficam em **Configurações > Backup**.

Restaurar é com o programa fechado. Abra um PowerShell na pasta do programa:

```
.\gaiacrm360.exe restaurar --de dados\backup\gaiacrm360_AAAAMMDD-HHMMSSZ.db
```

O banco de antes fica guardado em `dados\antes_da_restauracao_<data>`. O segredo que vale é o que abria o banco
quando o backup foi feito.

## 6. Abrir com opções (atalho)

Os dois cliques usam o padrão. Para usar opções, crie um atalho para o `gaiacrm360.exe` e, em **Destino**, acrescente
`servir` e as opções depois do caminho. Por exemplo, segredo no pendrive e backup espelhado (troque `PASTA` pelo caminho da pasta do programa e
`PENDRIVE` pela letra do pendrive):

```
PASTA\gaiacrm360.exe servir --segredo PENDRIVE\gaiacrm360.segredo --backup-espelho PENDRIVE\backup-crm
```

Todas as opções: `gaiacrm360.exe --help` num PowerShell.

## 7. Usar de outros computadores da rede

Por padrão o programa só atende o próprio computador (`127.0.0.1`). Para a equipe usar de outros computadores do
escritório, abra pelo atalho com:

```
PASTA\gaiacrm360.exe servir --endereco 0.0.0.0:8360 --sem-cookie-seguro
```

e, nos outros computadores, abra `http://IP-DESTE-COMPUTADOR:8360/` no navegador. O Windows pergunta se libera o
programa no firewall: libere só para redes privadas.

Atenção: assim a senha e a sessão passam pela rede do escritório sem cifra. Serve para uma rede interna em que você
confia. Para acesso de fora do escritório, ponha o programa atrás de um servidor HTTPS (proxy reverso ou túnel) e
abra sem `--sem-cookie-seguro`: fora do próprio computador o cookie da sessão sai com `Secure`, que o navegador só
devolve por HTTPS.

## 8. Senha esquecida

Com o programa fechado, num PowerShell na pasta dele:

```
.\gaiacrm360.exe redefinir-senha admin
```

## 9. Atualizar para uma versão nova

1. Faça um backup (**Configurações > Backup**, "Fazer backup agora").
2. Feche o programa.
3. Troque o `gaiacrm360.exe` pelo novo (conferido como na seção 1), na mesma pasta.
4. Abra de novo. Na primeira partida da versão nova o banco é atualizado sozinho.

## 10. Desinstalar

Feche o programa e apague a pasta. Antes, se quiser guardar os dados, copie a pasta `dados\` inteira (banco, cofre,
segredo e backups).
