# gaiacrm360

CRM com visão 360 do cliente, para quem ainda não tem um CRM e quer começar. Escrito em Rust.

## Estado

**Início do projeto: ainda não há nada para instalar ou usar.** O que existe hoje é a fundação do repositório
(licença, testes de higiene, integração contínua) e a validação de CPF e de CNPJ, inclusive o CNPJ alfanumérico.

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

## Como rodar os testes

```
cargo test -p crm360-core --test documento
cargo test -p crm360-core --test higiene
```

Veja o [CONTRIBUTING.md](CONTRIBUTING.md) para o que cada teste cobre e para as regras de contribuição.

## Licença

[Mozilla Public License 2.0](LICENSE).
