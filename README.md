# gaiacrm360

CRM com visão 360 do cliente, para quem ainda não tem um CRM e quer começar. Escrito em Rust.

## Estado

**Em construção: ainda não há versão para instalar.** Já existem o núcleo (pessoas e empresas com contatos,
endereços, etiquetas e vínculos; aviso de duplicidade por documento, telefone e e-mail; linha do tempo; usuários,
perfis, sessão e trilha de auditoria) e a API `/api/v1` com descrição OpenAPI. A interface ainda é uma prova com
dados fictícios.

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

```
cargo run -p gaiacrm360 -- servir
```

O servidor sobe em `http://127.0.0.1:8360` com o banco em `dados/gaiacrm360.db`, ao lado do executável. Na primeira
partida o usuário `admin` nasce com uma senha provisória sorteada, mostrada uma vez no terminal; a primeira entrada
pede a troca. A API fica em `/api/v1` e a descrição dela em `/api/v1/openapi.json` (também versionada em
[crates/crm360-api/openapi.json](crates/crm360-api/openapi.json)). Senha esquecida, com o servidor parado:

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
