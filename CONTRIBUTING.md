# Como contribuir

Obrigado pelo interesse. Este documento diz como rodar os testes, o que uma mudança precisa trazer e o que o teste de
higiene barra.

## Antes de começar

1. Faça uma cópia do repositório na sua conta e crie um ramo para a mudança.
2. Rode os testes (abaixo) antes de mexer, para saber que o ponto de partida está verde.
3. Mudanças grandes (entidade nova, rota nova na API, tela nova): abra uma issue antes e descreva o que pretende.

## Como rodar os testes

Os testes não dependem de rede nem de porta fixa. Rode só o que a mudança toca:

```
cargo test -p crm360-core --test documento    # CPF e CNPJ
cargo test -p crm360-core --test pais         # telefone, e-mail, CEP e UF
cargo test -p crm360-core --test pessoa       # cadastro, duplicidade, ficha 360, linha do tempo
cargo test -p crm360-core --test acesso       # usuarios, senha, sessao, bloqueio, perfis
cargo test -p crm360-core --test catalogo     # todo codigo de mensagem tem texto
cargo test -p crm360-core --test arquitetura  # o nucleo nao fala de transporte
cargo test -p crm360-core --test higiene      # o que nao pode entrar no repositorio
cargo test -p crm360-core --test saida        # avisos para outro sistema: fila, corpo, tentativas
cargo test -p crm360-saida --test rede        # rede segura: para onde um aviso pode ir
cargo test -p crm360-saida --test envio       # envio assinado para um recebedor local
cargo test -p crm360-api --test api           # a API de ponta a ponta e o contrato OpenAPI
cargo test -p crm360-ui                       # regras das telas (funil, tabela, rascunho)
```

Mudou uma rota ou um tipo da API: rode `cargo test -p crm360-api --test api` com a variavel `ATUALIZAR_OPENAPI=1`,
confira o diff de `crates/crm360-api/openapi.json` e envie o arquivo junto. Sem a variavel, o teste reprova quando o
arquivo nao bate com o codigo.

A interface (`crates/crm360-ui`) compila para o navegador com o `dx`, a ferramenta de linha de comando do Dioxus,
na mesma versão do crate `dioxus` do `Cargo.lock`, e com o alvo `wasm32-unknown-unknown` instalado:

```
cd crates/crm360-ui
dx serve --web                    # desenvolvimento, com recarga
dx bundle --web --profile web     # pacote de producao em target/dx/crm360-ui/release/web/public
```

Antes de pedir a integração, o CI roda também:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo deny check licenses advisories
```

O executável de cada versão sai do fluxo `release` (`.github/workflows/release.yml`), num executor Windows do GitHub:
ele roda ao criar a tag `v*`, ou a pedido para uma tag que já existe, e deixa o `gaiacrm360.exe` e o `SHA256SUMS`
como artefato da execução.

Rode `cargo` com poucos núcleos se a máquina for compartilhada (`CARGO_BUILD_JOBS=2` e `RUST_TEST_THREADS=2`).

## Estilo do código

* Rust sem `unsafe`; sem `unwrap`, `expect` nem `panic!` fora de teste; erro tipado (enum com `Display` e
  `std::error::Error`, `#[non_exhaustive]` no que é público), nunca `Result<_, String>`.
* Todo arquivo `.rs` começa pelas três linhas do aviso da MPL 2.0 (copie de outro arquivo).
* Texto, comentários e mensagens em português do Brasil; identificadores sem acento.
* Dinheiro em centavos, em número inteiro; nada de ponto flutuante nas contas de valor.
* O núcleo (`crates/crm360-core`) não conhece transporte: nada de HTTP, de tela nem de linha de comando dentro dele.
  Os outros crates só leem a entrada, chamam o núcleo e escrevem a saída.
* Dado pessoal (documento, telefone, e-mail) nunca vai para mensagem de erro nem para o registro do servidor.
* Nenhum texto de tela no codigo: o nucleo devolve um codigo (`pessoa.cpf_invalido`) e o texto fica no catalogo
  (`crates/crm360-core/src/mensagens.rs`). Regra que muda de um pais para outro (documento, telefone, CEP) fica
  atras da trait `RegrasDoPais`.
* Toda mudanca de dado grava o seu evento na mesma transacao (`crm360_core::evento::registrar`); o banco recusa
  alterar ou apagar evento.

## Contrato para mudar uma regra

Regra que vem de norma (dígito verificador, formato de documento, direito do titular na LGPD) não se muda por opinião
nem por "funciona assim na prática". A mudança precisa trazer, no mesmo pedido:

1. **A fonte oficial**, citada no código (comentário): a lei, a norma ou a página do órgão, com o artigo ou o item.
2. **O teste que falha sem a mudança** e passa com ela, com o resultado esperado escrito a partir da fonte (não
   copiado da saída do próprio código).
3. **Uma linha no `CHANGELOG.md`**.

## O teste de higiene

`cargo test -p crm360-core --test higiene` varre os arquivos do repositório (rastreados e ainda não rastreados) e as
mensagens de commit. Ele reprova:

* **dado real**: CPF ou CNPJ com dígito verificador válido que não esteja na lista de documentos fictícios
  (`crates/crm360-core/tests/higiene_documentos.txt`). Use só os documentos dessa lista nos exemplos e nos testes;
* **endereço (URL) fora de fonte oficial**: só passam os endereços listados no teste (portais do governo, W3C, RFC,
  a licença, o índice de pacotes, este repositório) e os de teste (`127.0.0.1`, `localhost`, `exemplo.com.br`);
* **dependência fora do crates.io**: `git`, `registry` alternativo ou `path` para fora do repositório;
* **arquivo `.rs` sem o aviso da licença** nas três primeiras linhas;
* **termos proibidos** (`crates/crm360-core/tests/higiene_termos.txt`): caminho de máquina (letra de unidade de
  disco) e rodapé de ferramenta em mensagem de commit. A lista vale para arquivos e para mensagens de commit;
  mensagem de commit descreve o que o código faz, em português neutro. O único rodapé aceito é o de coautoria do
  projeto, exatamente como o teste o define (`rodape_de_autoria`). Quem mantém o projeto roda o mesmo teste com uma
  lista adicional de termos, guardada fora do repositório.

Não altere a lista de termos nem a de endereços para fazer o teste passar: mude o texto que ele acusou. Se um endereço
oficial novo for necessário, explique no pedido de mudança.

## Licença da contribuição

O projeto é distribuído sob a [Mozilla Public License 2.0](LICENSE). Ao enviar uma contribuição, você concorda em
licenciá-la sob a MPL 2.0, e declara que tem o direito de fazê-lo. Não envie código copiado de projeto com licença
incompatível, nem dado de pessoa ou empresa real.

## Relato de vulnerabilidade

Não use issue nem pedido de mudança: veja o [SECURITY.md](SECURITY.md).
