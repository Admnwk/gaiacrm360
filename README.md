# gaiacrm360

CRM com visão 360 do cliente, para quem ainda não tem um CRM e quer começar. Escrito em Rust.

## Estado

**Versão 0.11.0 para Windows e Android**, num computador ou pela rede: os outros computadores abrem pelo navegador e os
celulares pelo aplicativo ou pelo navegador, por conexão cifrada.
Já tem: pessoas e empresas com contatos, endereços e etiquetas; aviso de duplicidade por documento, telefone e e-mail,
e mescla com desfazer; linha do tempo; negócios em funil; tarefas e a tela Hoje; captura de interessados com triagem
e importação de planilha; consentimento por finalidade e os direitos do titular; anexos e campos customizados;
segmentos e ação em lote; painel com os números do período; conversa no WhatsApp com mensagem pronta; busca global
e paleta de comandos (Ctrl+K); dados de exemplo para conhecer o sistema; registro por meio (ligação, WhatsApp,
e-mail, reunião, visita) na linha do tempo; avisos por e-mail para a equipe; banco
cifrado com backup automático; usuários e perfis com trilha de auditoria; e a API `/api/v1` com descrição OpenAPI.

Para instalar: [docs/INSTALACAO_WINDOWS.md](docs/INSTALACAO_WINDOWS.md). Para o primeiro dia de uso:
[docs/TUTORIAL.md](docs/TUTORIAL.md).

## Telas

| | |
|---|---|
| ![Painel: os números do período](docs/telas/vitrine/11_painel.png) | ![Painel no tema escuro: como o funil estava em cada dia](docs/telas/vitrine/12_painel_escuro.png) |
| **Painel**: ganhos, perdidos e conversão comparados com o período anterior; o funil agora | **Painel**: como o funil estava em cada dia, por que perdemos, tempo sem contato |
| ![Hoje: o que fazer no dia](docs/telas/vitrine/03_hoje.png) | ![Ficha da pessoa com a linha do tempo](docs/telas/vitrine/06_ficha.png) |
| **Hoje**: tarefas do dia, atrasadas e próximas, negócios parados | **Ficha 360**: tarefas, negócios, contatos e a linha do tempo |
| ![Funil de vendas](docs/telas/vitrine/07_funil.png) | ![Pessoas](docs/telas/vitrine/05_pessoas.png) |
| **Funil**: negócios por etapa, com valor | **Pessoas**: busca por nome, telefone, e-mail ou documento |
| ![Configurações](docs/telas/vitrine/10_configuracoes_escuro.png) | |
| **Configurações** num lugar só, no tema escuro | |

## A fazer

O que vem depois da primeira versão, em linhas gerais:

- [ ] **Vários idiomas**, começando pelo inglês, com o que é próprio de cada país (documento, telefone, endereço,
      moeda, lei de proteção de dados).
- [ ] **Aplicativo nativo para Android**.
- [x] Uso pela equipe a partir de outros computadores da rede.
- [x] Conversa no WhatsApp com mensagem pronta.
- [x] Campos customizados no negócio, nos filtros e na importação.
- [x] Segmentos e ação em lote; painel com números.
- [x] Busca global e paleta de comandos.
- [x] Dados de exemplo para conhecer o programa.
- [x] Aviso por e-mail.


## O que o projeto pretende ser

* **Uma pessoa, um registro, desde o primeiro contato.** Quem chega como interessado e depois vira cliente continua
  sendo o mesmo registro: o histórico não se parte na conversão.
* **Visão 360:** uma linha do tempo única por pessoa, com notas, tarefas, negócios, mensagens e mudanças de estágio.
* **O essencial de um CRM:** pessoas e empresas, negócios em funil, tarefas e lembretes, importação de planilha,
  painel e permissões.
* **Fácil de operar:** a tela inicial responde "o que eu faço hoje"; cadastrar alguém leva segundos.
* **Feito para o Brasil:** CPF, CNPJ alfanumérico e os direitos do titular previstos na LGPD (consentimento,
  exportação e eliminação dos dados).
* **Um executável, instalado na máquina de quem usa**, com uma API documentada.

## Como rodar

No Windows, com o executável pronto: ponha o `gaiacrm360.exe` numa pasta sua (fora de "Arquivos de
Programas", porque o banco fica ao lado dele) e abra com dois cliques. A janela que abre é o servidor:
ela mostra o endereço, a senha provisória do `admin` e a frase de recuperação na primeira vez, e a tela do programa abre
sozinha, numa janela própria (pelo Edge, Chrome ou Brave; sem nenhum deles, numa aba do navegador padrão). Para parar, feche a janela. O Windows pode avisar que o programa não é conhecido (o executável não é
assinado): "Mais informações" e "Executar assim mesmo".

A partir do código:

```
cargo run -p gaiacrm360 -- servir
```

O servidor sobe em `http://127.0.0.1:8360` com o banco em `dados/gaiacrm360.db`, ao lado do executável. O banco é
cifrado por inteiro (SQLCipher). Na primeira partida nascem:

* o **segredo** (`dados/gaiacrm360.segredo`), que abre o cofre da chave do banco (`dados/gaiacrm360.db.cofre`);
* a **frase de recuperação**, mostrada uma vez no terminal: ela abre o banco se o segredo se perder;
* o usuário `admin`, com uma senha provisória sorteada, mostrada uma vez no terminal; a primeira entrada pede a troca.

Guarde uma cópia do segredo e a frase fora do computador: sem um dos dois, o banco não abre. Para o banco valer contra
roubo do disco, o segredo não pode ficar no mesmo disco: mova-o (pendrive, pasta de rede) e aponte com
`--segredo ARQUIVO` ou com a variável `GAIACRM360_SEGREDO`. `gaiacrm360 cofre trocar-segredo`, `cofre frase` e
`cofre recuperar` trocam o segredo, geram uma frase nova e recuperam o banco pela frase; `cifrar-banco` passa um banco
em claro para um cifrado novo, sem mexer na origem.

O servidor faz backup sozinho a cada 24 horas (`--backup-horas`) em `dados/backup` (`--backup-pasta`), e copia cada
backup para uma segunda pasta se houver `--backup-espelho` (outro disco, pendrive, pasta de rede). Cada cópia sai
cifrada, é conferida e leva o cofre ao lado; quantas guardar e "fazer agora" ficam na tela de backup do
administrador. Restaurar é com o servidor parado:

```
cargo run -p gaiacrm360 -- restaurar --de dados/backup/gaiacrm360_AAAAMMDD-HHMMSSZ.db
```

O banco de antes fica guardado em `dados/antes_da_restauracao_<data>`. A API fica em `/api/v1` e a descrição dela em `/api/v1/openapi.json` (também versionada em
[crates/crm360-api/openapi.json](crates/crm360-api/openapi.json)). Antes de pôr um formulário no ar, publique o texto do consentimento de marketing em **Finalidades e bases** (botão no
topo, para gestor e administrador): é ali que ficam a base legal e o registro de cada finalidade, para imprimir. Senha
esquecida, com o servidor parado:

```
cargo run -p gaiacrm360 -- redefinir-senha admin
```

## Como rodar os testes

```
cargo test -p crm360-core --test pessoa
cargo test -p crm360-api --test api
```

Veja o [CONTRIBUTING.md](CONTRIBUTING.md) para o que cada teste cobre e para as regras de contribuição.

## Licença

[Mozilla Public License 2.0](LICENSE).
