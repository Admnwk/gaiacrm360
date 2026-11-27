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

// O texto e' para a pessoa ler: com acento (o teste `catalogo` reprova a grafia sem acento e o apostrofo no lugar).
const PT_BR: &[(Codigo, &str)] = &[
    // geral
    ("geral.interno", "Erro interno. Tente de novo; se repetir, informe o código do erro."),
    ("geral.nao_encontrado", "Registro não encontrado."),
    ("geral.campos", "Há campos para corrigir."),
    ("geral.obrigatorio", "Obrigatório."),
    ("geral.conflito", "Outra pessoa alterou este registro enquanto você editava. Recarregue para ver a versão atual; nada foi gravado."),
    ("geral.requisicao_invalida", "Pedido em formato inválido."),
    ("geral.muito_longo", "Texto longo demais."),
    ("geral.duplicidade", "Já existe ficha com o mesmo telefone ou e-mail. Abra a ficha existente ou confirme que é outra pessoa."),
    ("geral.sem_permissao", "Seu perfil não permite esta operação."),
    // pessoa
    ("pessoa.tipo_invalido", "Pessoa física ou jurídica."),
    ("pessoa.cpf_invalido", "CPF inválido: confira os dígitos."),
    ("pessoa.cnpj_invalido", "CNPJ inválido: confira os dígitos."),
    ("pessoa.documento_duplicado", "Documento já cadastrado em outra ficha. Abra essa ficha em vez de criar outra."),
    ("pessoa.nascimento_invalido", "Data inválida."),
    ("pessoa.estagio_invalido", "Estágio desconhecido."),
    ("pessoa.telefone_invalido", "Telefone inválido: DDD em uso e 8 ou 9 dígitos, ou número internacional com +."),
    ("pessoa.email_invalido", "E-mail inválido."),
    ("pessoa.contato_tipo_invalido", "Tipo de contato desconhecido."),
    ("pessoa.contato_mascarado", "Um contato mascarado foi alterado. Mostre os dados antes de editar os contatos."),
    ("pessoa.cep_invalido", "CEP com 8 dígitos."),
    ("pessoa.uf_invalida", "UF inexistente."),
    ("pessoa.empresa_invalida", "A empresa do vínculo tem de ser uma pessoa jurídica cadastrada."),
    ("pessoa.vinculo_so_pf", "Só pessoa física tem vínculo com empresa; na empresa, o vínculo é feito pela ficha da pessoa."),
    ("pessoa.responsavel_invalido", "O responsável tem de ser um usuário ativo."),
    ("pessoa.nota_vazia", "Escreva a nota."),
    // negocio
    ("negocio.valor_invalido", "Valor de R$ 0,00 até R$ 10 bilhões."),
    ("negocio.previsao_invalida", "Data inválida."),
    ("negocio.pessoa_invalida", "Escolha uma pessoa ou empresa cadastrada."),
    ("negocio.etapa_invalida", "Escolha uma etapa ativa do funil."),
    ("negocio.fechado", "Este negócio já foi fechado. Reabra-o para mudar de etapa."),
    ("negocio.aberto", "Este negócio já está aberto."),
    ("negocio.motivo_invalido", "Escolha um motivo da lista."),
    ("negocio.motivo_texto", "Conte em poucas palavras por que perdeu."),
    // funil
    ("funil.sem_etapa", "Não há funil com etapa ativa. Crie uma etapa na configuração do funil."),
    ("funil.precisa_etapa", "O funil precisa de pelo menos uma etapa."),
    ("funil.nome_repetido", "Já existe um funil ativo com este nome."),
    ("funil.etapa_repetida", "Já existe uma etapa com este nome neste funil."),
    ("funil.dias_invalidos", "De 0 a 365 dias (0 = nunca conta como parado)."),
    ("funil.ordem_invalida", "A ordem tem de ter cada etapa ativa do funil uma vez. Recarregue a configuração."),
    ("funil.ultima_etapa", "É a última etapa ativa do funil: crie outra antes de arquivar esta."),
    ("funil.etapa_com_negocios", "Esta etapa tem negócios abertos: escolha para qual etapa eles vão."),
    ("funil.destino_invalido", "Escolha outra etapa ativa para receber os negócios."),
    ("funil.ultimo", "É o último funil ativo: crie outro antes de arquivar este."),
    ("funil.com_negocios", "Este funil tem negócios abertos: mova-os ou feche-os antes de arquivar."),
    ("motivo.nome_repetido", "Já existe um motivo ativo com este nome."),
    ("motivo.ultimo", "É o último motivo ativo: quem perde um negócio precisa de um motivo para escolher."),
    // tarefa
    ("tarefa.dia_invalido", "Escolha um dia válido."),
    ("tarefa.dia_passado", "Esse dia já passou: escolha hoje ou um dia à frente."),
    ("tarefa.hora_invalida", "Hora no formato 14:30, ou deixe vazia para o dia todo."),
    ("tarefa.responsavel_obrigatorio", "Escolha quem vai fazer a tarefa."),
    ("tarefa.pessoa_invalida", "Escolha uma pessoa ou empresa cadastrada."),
    ("tarefa.negocio_invalido", "Escolha um negócio que ainda exista."),
    ("tarefa.negocio_de_outra", "Este negócio é de outra pessoa."),
    ("tarefa.feita", "Esta tarefa já foi feita. Desfaça a conclusão para mudá-la."),
    ("tarefa.aberta", "Esta tarefa ainda está aberta."),
    ("tarefa.lote_invalido", "Escolha de 1 a 200 tarefas, cada uma uma vez."),
    // entrada
    ("entrada.sem_contato", "Informe um telefone com DDD ou um e-mail válido."),
    ("entrada.documento_invalido", "O CPF ou CNPJ enviado não confere e foi deixado de fora."),
    ("entrada.ja_decidida", "Esta entrada já foi decidida por outra pessoa. A fila foi atualizada."),
    ("entrada.nao_descartada", "Só uma entrada descartada pode ser reaberta."),
    ("entrada.documento_divergente", "O documento da entrada é diferente do documento desta ficha: é outra pessoa."),
    ("entrada.pessoa_invalida", "Escolha uma ficha que ainda exista."),
    ("entrada.motivo_texto", "Conte em poucas palavras por que descartou."),
    ("entrada.lote_invalido", "Escolha de 1 a 200 entradas, cada uma uma vez."),
    ("entrada.assinatura_invalida", "Assinatura do envio ausente ou inválida."),
    ("entrada.assinatura_fora_da_janela", "O horário do envio está a mais de 5 minutos do relógio do servidor."),
    ("entrada.sem_segredo", "Só o canal de integração tem segredo de assinatura."),
    ("entrada.muitos_envios", "Muitos envios deste endereço. Espere um pouco e tente de novo."),
    ("entrada.site_invalido", "Endereço do site com https:// e sem caminho, como https://www.exemplo.com.br"),
    ("entrada.sites_demais", "Até 10 sites por formulário."),
    ("entrada.carimbo_invalido", "O formulário não conferiu. Recarregue a página e envie de novo."),
    ("entrada.teste_ok", "Tudo certo: um envio agora entraria na fila."),
    ("entrada.canal_desligado", "A conferência passou, mas o canal está desligado: ligue para receber."),
    ("entrada.corpo_grande", "Envio grande demais (até 64 KB)."),
    // mescla
    ("mescla.mesma_ficha", "Escolha outra ficha: esta é a própria."),
    ("mescla.tipos_diferentes", "Uma é pessoa física e a outra é empresa: não são a mesma pessoa."),
    ("mescla.documentos_diferentes", "As duas fichas têm documentos diferentes: são pessoas diferentes e não se mesclam."),
    ("mescla.plano_mudou", "Uma das fichas mudou enquanto você conferia. Confira o plano de novo."),
    ("mescla.ja_desfeita", "Esta mescla já foi desfeita."),
    ("mescla.desfazer_a_mais_nova", "A ficha que ficou foi mesclada depois em outra: desfaça a mescla mais nova primeiro."),
    ("mescla.documento_em_uso", "O documento da ficha que voltaria já está em outra ficha. Ajuste essa ficha e tente de novo."),
    // importacao
    ("importacao.vazio", "O arquivo está vazio."),
    ("importacao.grande", "Arquivo grande demais (até 10 MB). Divida a planilha em partes."),
    ("importacao.xlsx", "Este arquivo é do Excel (.xlsx). No Excel, use Salvar como > CSV (separado por vírgulas ou ponto e vírgula)."),
    ("importacao.nao_e_texto", "O arquivo não é uma planilha CSV legível."),
    ("importacao.colunas_demais", "Planilha com colunas demais (até 60)."),
    ("importacao.linhas_demais", "Planilha com linhas demais (até 20 mil). Divida em partes."),
    ("importacao.sem_linhas", "A planilha só tem o cabeçalho."),
    ("importacao.mapa_invalido", "As colunas mudaram: escolha o arquivo de novo."),
    ("importacao.campo_repetido", "Duas colunas estão indo para o mesmo campo."),
    ("importacao.sem_nome", "Escolha qual coluna tem o nome."),
    ("importacao.repetida_no_arquivo", "repete uma linha de cima"),
    ("importacao.ja_desfeita", "Esta importação já foi desfeita."),
    // formulario publico (a pagina servida pelo servidor)
    ("formulario.explica", "Deixe seu contato e a gente fala com você."),
    ("formulario.nome", "Nome"),
    ("formulario.telefone", "Telefone ou WhatsApp, com DDD"),
    ("formulario.email", "E-mail"),
    ("formulario.empresa", "Empresa (se for o caso)"),
    ("formulario.mensagem", "Mensagem"),
    ("formulario.enviar", "Enviar"),
    ("formulario.privacidade", "Usamos seus dados só para responder a este contato."),
    ("formulario.obrigado", "Recebemos seu contato"),
    ("formulario.obrigado_explica", "Obrigado! Em breve a gente fala com você."),
    ("formulario.indisponivel", "Formulário indisponível"),
    ("formulario.indisponivel_explica", "Este formulário não está recebendo contatos agora."),
    ("formulario.falhou", "Não deu para enviar"),
    ("formulario.grande", "O texto ficou grande demais. Encurte a mensagem e envie de novo."),
    // funil pronto da instalacao (depois, cada um muda como quiser)
    ("semente.funil", "Vendas"),
    ("semente.etapa.novo", "Novo contato"),
    ("semente.etapa.qualificado", "Qualificado"),
    ("semente.etapa.proposta", "Proposta enviada"),
    ("semente.etapa.negociacao", "Negociação"),
    ("semente.motivo.preco", "Preço"),
    ("semente.motivo.concorrente", "Escolheu a concorrência"),
    ("semente.motivo.sem_resposta", "Parou de responder"),
    ("semente.motivo.sem_orcamento", "Sem orçamento agora"),
    ("semente.motivo.prazo", "Prazo"),
    ("semente.motivo.perfil", "Não era o perfil"),
    ("semente.motivo.outro", "Outro"),
    // linha do tempo
    ("evento.negocio.aberto", "Negócio aberto"),
    ("evento.negocio.etapa", "Negócio mudou de etapa"),
    ("evento.negocio.ganho", "Negócio ganho"),
    ("evento.negocio.perdido", "Negócio perdido"),
    ("evento.negocio.reaberto", "Negócio reaberto"),
    ("evento.negocio.alterado", "Negócio alterado"),
    ("evento.negocio.excluido", "Negócio excluído"),
    ("evento.funil.configurado", "Funil configurado"),
    ("evento.tarefa.criada", "Tarefa agendada"),
    ("evento.tarefa.alterada", "Tarefa alterada"),
    ("evento.tarefa.reprogramada", "Tarefa mudou de dia"),
    ("evento.tarefa.feita", "Tarefa feita"),
    ("evento.tarefa.concluida", "Tarefa feita"),
    ("evento.tarefa.reaberta", "Tarefa reaberta"),
    ("evento.tarefa.excluida", "Tarefa excluída"),
    ("evento.entrada.aceita", "Chegou pela entrada"),
    ("evento.entrada.juntada", "Nova entrada juntada à ficha"),
    ("evento.entrada.descartada", "Entrada descartada"),
    ("evento.entrada.reaberta", "Entrada reaberta"),
    ("evento.entrada.canal", "Canal de entrada configurado"),
    ("evento.pessoa.mesclada", "Outra ficha da mesma pessoa foi mesclada aqui"),
    ("evento.pessoa.absorvida", "Ficha mesclada em outra"),
    ("evento.mescla.desfeita", "Mescla desfeita"),
    ("evento.importacao.feita", "Planilha importada"),
    ("evento.importacao.desfeita", "Importação desfeita"),
    ("evento.backup.feito", "Backup feito"),
    ("evento.backup.restaurado", "Banco restaurado de um backup"),
    ("evento.backup.politica", "Regra de backup alterada"),
    ("evento.pessoas.exportadas", "Pessoas exportadas em planilha"),
    ("evento.pessoa.cadastrada", "Cadastro"),
    ("evento.pessoa.alterada", "Ficha alterada"),
    ("evento.pessoa.estagio", "Mudou de estágio"),
    ("evento.pessoa.excluida", "Ficha excluída"),
    ("evento.pessoa.nota", "Nota"),
    ("evento.sessao.entrada", "Entrou"),
    ("evento.sessao.falha", "Tentativa de entrada recusada"),
    ("evento.sessao.saida", "Saiu"),
    ("evento.usuario.criado", "Usuário criado"),
    ("evento.usuario.alterado", "Usuário alterado"),
    ("evento.usuario.senha_trocada", "Trocou a senha"),
    ("evento.usuario.senha_redefinida", "Senha redefinida"),
    ("evento.usuario.desbloqueado", "Usuário desbloqueado"),
    // sessao
    ("sessao.credenciais", "Login ou senha inválidos. Depois de 5 erros seguidos, o acesso espera alguns minutos."),
    ("sessao.expirada", "Sua sessão terminou. Entre de novo."),
    ("sessao.senha_provisoria", "Troque a senha provisória antes de continuar."),
    ("sessao.muitas_tentativas", "Muitas tentativas de entrada deste endereço. Espere um minuto."),
    // usuario
    ("usuario.login_invalido", "Login de 2 a 40 caracteres: letras minúsculas, dígitos, ponto, traço, sublinhado ou arroba."),
    ("usuario.login_repetido", "Já existe usuário com este login."),
    ("usuario.senha_curta", "Senha com pelo menos 15 caracteres. Uma frase curta serve."),
    ("usuario.senha_longa", "Senha com até 128 caracteres."),
    ("usuario.senha_com_login", "A senha não pode conter o login."),
    ("usuario.senha_comum", "Senha fácil de adivinhar: evite repetição e sequência."),
    ("usuario.senha_atual_errada", "A senha atual não confere."),
    ("usuario.senha_igual", "A senha nova tem de ser diferente da atual."),
    ("usuario.ultimo_administrador", "Este é o último administrador ativo: crie outro antes de mudar o perfil ou desativar."),
    // cofre (lidas na console de quem instala)
    ("cofre.ausente", "Não há banco nem cofre: na primeira partida o servidor cria os dois."),
    ("cofre.banco_sem_cofre", "O banco existe, mas o cofre da chave (arquivo .cofre ao lado dele) não foi achado. Nenhuma chave nova é criada por cima de dados: traga o cofre de volta do backup."),
    ("cofre.ja_existe", "O arquivo já existe; nada foi gravado por cima."),
    ("cofre.corrompido", "O cofre da chave está danificado. Use o cofre que acompanha o backup mais recente."),
    ("cofre.segredo_invalido", "O segredo não abre o cofre deste banco."),
    ("cofre.segredo_fraco", "O arquivo do segredo tem menos de 32 caracteres."),
    ("cofre.sem_segredo", "O arquivo do segredo não foi achado ou não pôde ser lido."),
    ("cofre.frase_invalida", "A frase de recuperação não abre o cofre deste banco."),
    ("cofre.banco_em_claro", "Este banco não está cifrado. Gere a cópia cifrada com o comando cifrar-banco e use a cópia."),
    ("cofre.chave_nao_abre", "A chave do cofre não abre este banco: o cofre é de outro banco."),
    ("cofre.sem_cifra", "O banco abriu sem cifra: este executável não traz o SQLite cifrado. Nada deve ser gravado nele."),
    ("cofre.destino_existe", "O arquivo de destino já existe; escolha outro nome."),
    ("cofre.origem_nao_em_claro", "A origem não é um banco em claro: ela já está cifrada ou não é um banco."),
    ("cofre.copia_diferente", "A cópia cifrada não bateu com a origem e foi apagada; a origem não mudou."),
    ("cofre.disco", "Erro ao ler ou gravar no disco."),
    // backup
    ("backup.sem_arquivo", "Este banco não é um arquivo: não há o que copiar."),
    ("backup.invalido", "A cópia não passou na conferência e foi descartada."),
    ("backup.sem_cofre", "O backup não tem o cofre da chave ao lado (arquivo .cofre); sem ele a cópia não abre."),
    ("backup.versao_mais_nova", "Este backup é de uma versão mais nova do sistema. Atualize o programa antes de restaurar."),
    ("backup.em_uso", "O banco está em uso: pare o servidor antes de restaurar."),
    ("backup.politica_invalida", "Guarde de 0 a 90 dias, de 0 a 52 semanas e de 0 a 120 meses, e pelo menos um backup."),
    ("backup.disco", "Erro ao ler ou gravar a cópia no disco."),
    ("backup.em_andamento", "Já há um backup sendo feito agora. Espere ele terminar."),
    ("backup.espelho_falhou", "O backup saiu, mas a cópia para a pasta espelho falhou: confira o disco ou a pasta de rede."),
    ("backup.rotacao_falhou", "O backup saiu, mas os backups antigos não puderam ser apagados."),
    ("backup.sem_pasta", "Este servidor não tem pasta de backup configurada."),
    // motivos de duplicidade
    ("duplicidade.documento", "mesmo documento"),
    ("duplicidade.telefone", "mesmo telefone"),
    ("duplicidade.email", "mesmo e-mail"),
    ("duplicidade.nome", "nome parecido"),
];
