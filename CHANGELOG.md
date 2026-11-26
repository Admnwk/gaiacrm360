# Mudanças

O formato segue a ideia de "mantenha um registro de mudanças": uma seção por versão, a mais nova em cima.

## Não lançado

### Adicionado

* Fundação do repositório: licença MPL 2.0, teste de higiene, integração contínua, conferência de licenças e de
  avisos de segurança das dependências, varredura de segredo.
* `crm360-ui`: prova da interface em Rust (Dioxus), com dados fictícios: tema claro e escuro gerado de
  `docs/desenho/tokens.json`, gráficos em SVG, tabela com ordenação, filtro e páginas, quadro do funil com arrastar
  por ponteiro (mouse e toque) e formulário cujo rascunho sobrevive à troca de tela.
* Medidas e cores da interface (`docs/desenho/tokens.json`).
* `crm360-core::documento`: normalização e dígito verificador de CPF e de CNPJ, inclusive o CNPJ alfanumérico.
