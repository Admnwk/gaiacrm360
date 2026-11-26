// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Catalogo de mensagens: o unico lugar com texto para a pessoa ler.
//!
//! O nucleo devolve um [`Codigo`] estavel (`pessoa.cpf_invalido`); quem mostra a mensagem busca o texto aqui, no
//! idioma da pessoa. Outro idioma e' outra tabela com as mesmas chaves. O teste `catalogo` confere que todo codigo
//! escrito no codigo-fonte do nucleo tem texto na tabela.

/// A chave estavel de uma mensagem.
pub type Codigo = &'static str;

/// Idiomas com tabela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Idioma {
    /// Portugues do Brasil.
    #[default]
    PtBr,
}

/// O texto da mensagem no idioma pedido. Codigo sem texto devolve o proprio codigo: aparece na tela e o teste do
/// catalogo reprova antes de chegar la.
pub fn texto(codigo: &str, idioma: Idioma) -> &str {
    let tabela = match idioma {
        Idioma::PtBr => PT_BR,
    };
    tabela
        .iter()
        .find(|(c, _)| *c == codigo)
        .map_or(codigo, |(_, t)| t)
}

/// Todos os codigos do catalogo (para o teste e para quem gera a lista de erros da API).
pub fn codigos() -> impl Iterator<Item = Codigo> {
    PT_BR.iter().map(|(c, _)| *c)
}

const PT_BR: &[(Codigo, &str)] = &[
    // geral
    ("geral.interno", "Erro interno. Tente de novo; se repetir, informe o codigo do erro."),
    ("geral.nao_encontrado", "Registro nao encontrado."),
    ("geral.campos", "Ha campos para corrigir."),
    ("geral.obrigatorio", "Obrigatorio."),
    ("geral.conflito", "Outra pessoa alterou este registro enquanto voce editava. Recarregue para ver a versao atual; nada foi gravado."),
    ("geral.requisicao_invalida", "Pedido em formato invalido."),
    ("geral.muito_longo", "Texto longo demais."),
    ("geral.duplicidade", "Ja' existe ficha com o mesmo telefone ou e-mail. Abra a ficha existente ou confirme que e' outra pessoa."),
    ("geral.sem_permissao", "Seu perfil nao permite esta operacao."),
    // pessoa
    ("pessoa.tipo_invalido", "Pessoa fisica ou juridica."),
    ("pessoa.cpf_invalido", "CPF invalido: confira os digitos."),
    ("pessoa.cnpj_invalido", "CNPJ invalido: confira os digitos."),
    ("pessoa.documento_duplicado", "Documento ja cadastrado em outra ficha. Abra essa ficha em vez de criar outra."),
    ("pessoa.nascimento_invalido", "Data invalida."),
    ("pessoa.estagio_invalido", "Estagio desconhecido."),
    ("pessoa.telefone_invalido", "Telefone invalido: DDD em uso e 8 ou 9 digitos, ou numero internacional com +."),
    ("pessoa.email_invalido", "E-mail invalido."),
    ("pessoa.contato_tipo_invalido", "Tipo de contato desconhecido."),
    ("pessoa.contato_mascarado", "Um contato mascarado foi alterado. Mostre os dados antes de editar os contatos."),
    ("pessoa.cep_invalido", "CEP com 8 digitos."),
    ("pessoa.uf_invalida", "UF inexistente."),
    ("pessoa.empresa_invalida", "A empresa do vinculo tem de ser uma pessoa juridica cadastrada."),
    ("pessoa.vinculo_so_pf", "So' pessoa fisica tem vinculo com empresa; na empresa, o vinculo e' feito pela ficha da pessoa."),
    ("pessoa.responsavel_invalido", "O responsavel tem de ser um usuario ativo."),
    ("pessoa.nota_vazia", "Escreva a nota."),
    // linha do tempo
    ("evento.pessoa.cadastrada", "Cadastro"),
    ("evento.pessoa.alterada", "Ficha alterada"),
    ("evento.pessoa.estagio", "Mudou de estagio"),
    ("evento.pessoa.excluida", "Ficha excluida"),
    ("evento.pessoa.nota", "Nota"),
    ("evento.sessao.entrada", "Entrou"),
    ("evento.sessao.falha", "Tentativa de entrada recusada"),
    ("evento.sessao.saida", "Saiu"),
    ("evento.usuario.criado", "Usuario criado"),
    ("evento.usuario.alterado", "Usuario alterado"),
    ("evento.usuario.senha_trocada", "Trocou a senha"),
    ("evento.usuario.senha_redefinida", "Senha redefinida"),
    ("evento.usuario.desbloqueado", "Usuario desbloqueado"),
    // sessao
    ("sessao.credenciais", "Login ou senha invalidos. Depois de 5 erros seguidos, o acesso espera alguns minutos."),
    ("sessao.expirada", "Sua sessao terminou. Entre de novo."),
    ("sessao.senha_provisoria", "Troque a senha provisoria antes de continuar."),
    ("sessao.muitas_tentativas", "Muitas tentativas de entrada deste endereco. Espere um minuto."),
    // usuario
    ("usuario.login_invalido", "Login de 2 a 40 caracteres: letras minusculas, digitos, ponto, traco, sublinhado ou arroba."),
    ("usuario.login_repetido", "Ja' existe usuario com este login."),
    ("usuario.senha_curta", "Senha com pelo menos 15 caracteres. Uma frase curta serve."),
    ("usuario.senha_longa", "Senha com ate' 128 caracteres."),
    ("usuario.senha_com_login", "A senha nao pode conter o login."),
    ("usuario.senha_comum", "Senha facil de adivinhar: evite repeticao e sequencia."),
    ("usuario.senha_atual_errada", "A senha atual nao confere."),
    ("usuario.senha_igual", "A senha nova tem de ser diferente da atual."),
    ("usuario.ultimo_administrador", "Este e' o ultimo administrador ativo: crie outro antes de mudar o perfil ou desativar."),
    // motivos de duplicidade
    ("duplicidade.documento", "mesmo documento"),
    ("duplicidade.telefone", "mesmo telefone"),
    ("duplicidade.email", "mesmo e-mail"),
];
