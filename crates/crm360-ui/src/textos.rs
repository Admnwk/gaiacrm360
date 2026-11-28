// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O texto da tela, num lugar so'. Outro idioma e' outra tabela com as mesmas chaves.
//!
//! O texto que vem do servidor (erro, evento) sai do catalogo de `/api/v1/mensagens`; aqui fica o que e' so' da
//! tela (rotulos, botoes, avisos). O teste confere que toda chave usada no codigo tem texto.

use crm360_tipos::acesso::Perfil;

/// O texto da chave; chave sem texto volta como veio (aparece na tela e o teste reprova antes).
pub(crate) fn t(chave: &str) -> &str {
    PT_BR
        .iter()
        .find(|(c, _)| *c == chave)
        .map_or(chave, |(_, texto)| *texto)
}

/// O nome do perfil.
pub(crate) fn nome_do_perfil(p: Perfil) -> &'static str {
    match p {
        Perfil::Administrador => t("perfil.administrador"),
        Perfil::Gestor => t("perfil.gestor"),
        Perfil::Vendedor => t("perfil.vendedor"),
        Perfil::Consulta => t("perfil.consulta"),
    }
}

const PT_BR: &[(&str, &str)] = &[
    // geral
    ("geral.carregando", "Carregando..."),
    ("geral.tentar_de_novo", "Tentar de novo"),
    ("geral.cancelar", "Cancelar"),
    ("geral.fechar", "Fechar"),
    ("geral.nao_encontrada", "Página não encontrada"),
    (
        "geral.nao_encontrada_detalhe",
        "O endereço não existe ou mudou.",
    ),
    // erro
    (
        "erro.rede",
        "Sem conexão com o servidor. Confira a rede e tente de novo.",
    ),
    (
        "erro.resposta_estranha",
        "O servidor respondeu de um jeito inesperado (código {n}). Tente de novo.",
    ),
    ("erro.sem_servidor", "O servidor não respondeu"),
    ("erro.codigo", "código do erro: {id}"),
    // casca
    ("casca.pessoas", "Pessoas"),
    ("casca.novo", "Novo"),
    ("casca.sair", "Sair"),
    ("casca.tema", "Tema claro ou escuro"),
    ("casca.claro", "Claro"),
    ("casca.escuro", "Escuro"),
    // perfis
    ("perfil.administrador", "administrador"),
    ("perfil.gestor", "gestor"),
    ("perfil.vendedor", "vendedor"),
    ("perfil.consulta", "consulta"),
    // entrada
    ("entrar.titulo", "Entrar"),
    ("entrar.login", "Login"),
    ("entrar.senha", "Senha"),
    ("entrar.entrar", "Entrar"),
    ("entrar.entrando", "Entrando..."),
    (
        "entrar.esqueci",
        "Esqueceu a senha? Peça ao administrador uma senha provisória.",
    ),
    // troca de senha
    ("troca.titulo", "Crie a sua senha"),
    (
        "troca.explica",
        "{nome}, a senha que você recebeu é provisória. Escolha a sua para continuar.",
    ),
    ("troca.atual", "Senha provisória"),
    ("troca.nova", "Senha nova"),
    ("troca.repetir", "Repita a senha nova"),
    (
        "troca.regra",
        "Pelo menos 15 caracteres. Uma frase curta serve.",
    ),
    ("troca.nao_confere", "As duas senhas não são iguais."),
    ("troca.trocar", "Salvar a senha"),
    // estagios
    ("estagio.interessado", "Interessado"),
    ("estagio.em_negociacao", "Em negociação"),
    ("estagio.cliente", "Cliente"),
    ("estagio.inativo", "Inativo"),
    ("estagio.interessados", "Interessados"),
    ("estagio.clientes", "Clientes"),
    ("estagio.inativos", "Inativos"),
    // dias sem contato
    ("dias.nunca", "sem contato"),
    ("dias.hoje", "hoje"),
    ("dias.ontem", "ontem"),
    ("dias.ha_n", "há {n} dias"),
    // contatos
    ("contato.telefone", "Telefone"),
    ("contato.whatsapp", "WhatsApp"),
    ("contato.email", "E-mail"),
    ("contato.site", "Site"),
    ("contato.rede", "Rede social"),
    // origens
    ("origem.indicacao", "Indicação"),
    ("origem.redes_sociais", "Redes sociais"),
    ("origem.loja", "Passou na loja"),
    ("origem.site", "Site"),
    ("origem.outro", "Outro"),
    // lista
    ("pessoas.titulo", "Pessoas"),
    ("pessoas.buscar", "Buscar"),
    ("pessoas.buscar_dica", "Nome, telefone, e-mail ou documento"),
    ("pessoas.todas", "Todas"),
    ("pessoas.empresa", "empresa"),
    ("pessoas.carregar_mais", "Carregar mais"),
    (
        "pessoas.nada_encontrado",
        "Ninguém encontrado com este filtro.",
    ),
    ("pessoas.vazia", "Nenhuma pessoa cadastrada ainda"),
    (
        "pessoas.vazia_detalhe",
        "Comece pelo nome e um contato: o resto vem com o tempo.",
    ),
    ("pessoas.cadastrar_primeira", "Cadastrar a primeira"),
    ("pessoas.limpar_filtros", "Limpar filtros"),
    // cadastro rapido
    ("novo.titulo", "Nova pessoa"),
    (
        "novo.explica",
        "Só o nome e um contato. O resto fica para depois.",
    ),
    ("novo.pessoa", "Pessoa"),
    ("novo.empresa", "Empresa"),
    ("novo.nome", "Nome"),
    ("novo.nome_dica", "Nome da pessoa ou da empresa"),
    ("novo.contato", "Telefone ou e-mail"),
    (
        "novo.contato_dica",
        "(11) 90000-0000 ou nome@exemplo.com.br",
    ),
    ("novo.origem", "Como chegou"),
    ("novo.origem_nao_sei", "Não sei"),
    ("novo.ja_existe", "Já existe ficha com {motivo}:"),
    ("novo.abrir", "Abrir {nome}"),
    ("novo.outra_pessoa", "É outra pessoa: salvar assim mesmo"),
    ("novo.salvar", "Salvar"),
    // ficha
    ("ficha.nao_existe", "Esta ficha não existe ou foi excluída."),
    ("ficha.responsavel", "responsável: {nome}"),
    ("ficha.anotar", "Anotar"),
    ("ficha.ligar", "Ligar"),
    ("ficha.escrever", "E-mail"),
    ("ficha.sem_contato_ha", "Sem contato há"),
    ("ficha.eventos", "Registros na linha do tempo"),
    ("ficha.cadastrada_em", "Cadastrada em"),
    ("ficha.contatos", "Contatos"),
    ("ficha.sem_contatos", "Nenhum contato."),
    (
        "ficha.mascarado",
        "Dados pessoais mascarados para o seu perfil: documento, nascimento, contatos e endereço aparecem em parte, e o texto livre fica oculto.",
    ),
    ("ficha.cpf", "CPF"),
    ("ficha.cnpj", "CNPJ"),
    ("ficha.nascimento", "Nascimento"),
    ("ficha.fundacao", "Fundação"),
    ("ficha.enderecos", "Endereços"),
    ("ficha.empresas", "Trabalha em"),
    ("ficha.pessoas_da_empresa", "Pessoas da empresa"),
    ("ficha.observacao", "Observação"),
    ("ficha.linha_do_tempo", "Linha do tempo"),
    ("ficha.nota", "Nota"),
    (
        "ficha.nota_dica",
        "O que aconteceu? Uma ligação, uma visita, um combinado...",
    ),
    ("ficha.nota_atalho", "Ctrl+Enter anota"),
    ("ficha.mais_antigos", "Mais antigos"),
    ("ficha.anonimizado", "Conteúdo apagado a pedido do titular."),
    ("ficha.oculto", "Texto oculto para o seu perfil."),
    ("ficha.quem_viu", "Quem viu"),
    // trilha de acesso
    ("trilha.titulo", "Trilha de acesso"),
    (
        "trilha.explica",
        "Quem abriu fichas e a lista de pessoas com os dados pessoais à mostra, e o que tirou dados do sistema. Fica guardado por um ano.",
    ),
    ("trilha.sem_acesso", "A trilha de acesso é da gestão e da administração."),
    ("trilha.voltar_ficha", "Voltar para a ficha"),
    ("trilha.toda", "Ver a trilha toda"),
    ("trilha.quem", "Quem"),
    ("trilha.todos", "Todos"),
    ("trilha.desde", "Desde"),
    ("trilha.ate", "Até"),
    (
        "trilha.cortado",
        "Há mais registros do que cabem aqui. Escolha uma pessoa da equipe ou um período menor.",
    ),
    ("trilha.fichas", "Fichas abertas"),
    (
        "trilha.fichas_explica",
        "Uma linha por pessoa da equipe, ficha e dia. Quem só vê dados mascarados não aparece.",
    ),
    ("trilha.nenhuma_ficha", "Ninguém abriu ficha neste filtro."),
    ("trilha.listas", "Lista de pessoas"),
    (
        "trilha.listas_explica",
        "Quantas páginas da lista cada pessoa da equipe pediu no dia e quantas linhas vieram com telefone e e-mail à mostra.",
    ),
    ("trilha.nenhuma_lista", "Ninguém abriu a lista neste filtro."),
    ("trilha.uma_pagina", "1 página"),
    ("trilha.paginas", "{n} páginas"),
    ("trilha.uma_linha", "1 linha"),
    ("trilha.linhas_n", "{n} linhas"),
    ("trilha.sensiveis", "Operações sensíveis"),
    (
        "trilha.sensiveis_explica",
        "Exportar a planilha ou os dados de uma pessoa, anonimizar, fazer e restaurar backup. As 50 mais recentes.",
    ),
    ("trilha.nenhuma_sensivel", "Nenhuma operação sensível."),
    ("trilha.sistema", "o sistema"),
    ("trilha.uma_vez", "1 vez"),
    ("trilha.vezes", "{n} vezes"),
    ("trilha.das_as", "{a} a {b}"),
    ("ficha.de_para", "de {de} para {para}"),
    ("ficha.editar", "Editar"),
    ("ficha.ver_etiqueta", "Ver todas com esta etiqueta"),
    ("ficha.aba_tudo", "Tudo"),
    ("ficha.aba_notas", "Notas"),
    ("ficha.aba_mudancas", "Mudanças"),
    ("ficha.recorte_vazio", "Nada aqui ainda."),
    ("ficha.excluir", "Excluir ficha"),
    ("ficha.excluir_pergunta", "Excluir a ficha de {nome}?"),
    (
        "ficha.excluir_explica",
        "Ela sai da lista. A linha do tempo continua guardada.",
    ),
    // dias da linha do tempo
    ("dia.hoje", "Hoje"),
    ("dia.ontem", "Ontem"),
    ("dia.sem_data", "Sem data"),
    ("mes.1", "janeiro"),
    ("mes.2", "fevereiro"),
    ("mes.3", "março"),
    ("mes.4", "abril"),
    ("mes.5", "maio"),
    ("mes.6", "junho"),
    ("mes.7", "julho"),
    ("mes.8", "agosto"),
    ("mes.9", "setembro"),
    ("mes.10", "outubro"),
    ("mes.11", "novembro"),
    ("mes.12", "dezembro"),
    // edicao da ficha
    ("edicao.titulo", "Editar ficha"),
    ("edicao.sem_permissao", "O seu perfil não altera fichas."),
    ("edicao.voltar_ficha", "Voltar para a ficha"),
    ("edicao.dados", "Dados"),
    (
        "edicao.continuando",
        "Você continua de onde parou: as mudanças ainda não foram salvas.",
    ),
    (
        "edicao.desatualizado",
        "Outra pessoa alterou esta ficha depois que você começou.",
    ),
    ("edicao.descartar", "Descartar o que mudei"),
    ("edicao.descartar_pergunta", "Descartar as mudanças?"),
    ("edicao.continuar", "Continuar editando"),
    ("edicao.salvar", "Salvar"),
    ("edicao.razao_social", "Razão social"),
    ("edicao.fantasia", "Nome fantasia"),
    ("edicao.apelido", "Apelido"),
    (
        "edicao.mascarado",
        "Documento, nascimento e contatos gravados aparecem mascarados para o seu perfil e não mudam aqui.",
    ),
    ("edicao.sem_responsavel", "Ninguém"),
    ("edicao.responsavel_inativo", "{nome} (inativo)"),
    (
        "edicao.vinculos_saem",
        "Empresa não tem vínculo de trabalho: ao salvar, {n} vínculo(s) desta ficha saem.",
    ),
    ("edicao.tipo", "Tipo"),
    ("edicao.rotulo", "Rótulo"),
    ("edicao.rotulo_dica", "comercial, casa..."),
    ("edicao.principal", "Principal"),
    ("edicao.remover", "Remover"),
    ("edicao.mais_contato", "+ Contato"),
    ("edicao.sem_enderecos", "Nenhum endereço."),
    ("edicao.mais_endereco", "+ Endereço"),
    ("edicao.cep", "CEP"),
    ("edicao.logradouro", "Rua, avenida"),
    ("edicao.numero", "Número"),
    ("edicao.complemento", "Complemento"),
    ("edicao.bairro", "Bairro"),
    ("edicao.cidade", "Cidade"),
    ("edicao.uf", "UF"),
    ("edicao.nova_etiqueta", "Nova etiqueta"),
    ("edicao.adicionar", "Adicionar"),
    ("edicao.tirar_etiqueta", "Tirar a etiqueta"),
    ("edicao.cargo", "Cargo"),
    ("edicao.desvincular", "Desvincular"),
    ("edicao.vincular", "Vincular a uma empresa"),
    ("edicao.vincular_dica", "Nome da empresa"),
    ("edicao.nenhuma_empresa", "Nenhuma empresa cadastrada com esse nome."),
    (
        "edicao.empresa_sem_vinculo",
        "Quem trabalha nesta empresa aparece aqui quando a ficha da pessoa é vinculada a ela.",
    ),
    (
        "edicao.conflito",
        "Outra pessoa salvou esta ficha enquanto você editava. Recarregue para ver a versão nova.",
    ),
    ("edicao.recarregar", "Descartar e recarregar"),
    // nomes dos campos (o evento de alteracao guarda so' o nome do campo)
    ("campo.tipo", "Tipo"),
    ("campo.nome", "Nome"),
    ("campo.fantasia", "Fantasia"),
    ("campo.documento", "Documento"),
    ("campo.nascimento", "Nascimento"),
    ("campo.estagio", "Estágio"),
    ("campo.origem", "Origem"),
    ("campo.responsavel_id", "Responsável"),
    ("campo.responsavel", "Responsável"),
    ("campo.observacao", "Observação"),
    ("campo.contatos", "Contatos"),
    ("campo.enderecos", "Endereços"),
    ("campo.tags", "Etiquetas"),
    ("campo.vinculos", "Vínculos"),
    ("campo.titulo", "Título"),
    ("campo.valor_centavos", "Valor"),
    ("campo.previsao", "Previsão"),
    // quadro do funil
    ("casca.funil", "Funil"),
    ("casca.entradas", "Entradas"),
    ("casca.entradas_contagem", "Entradas, {n} esperando decisão"),
    // entradas
    ("entradas.titulo", "Entradas"),
    (
        "entradas.explica",
        "O que chegou pelo site ou por outro sistema. Aceite para virar ficha, junte a uma ficha que já existe ou descarte.",
    ),
    ("entradas.quais", "Quais entradas"),
    ("entradas.novas", "Novas"),
    ("entradas.aceitas", "Aceitas"),
    ("entradas.juntadas", "Juntadas"),
    ("entradas.descartadas", "Descartadas"),
    ("entradas.sem_acesso", "Seu perfil não vê a fila de entrada."),
    ("entradas.vazia", "Nenhuma entrada esperando decisão."),
    ("entradas.vazia_outras", "Nada por aqui."),
    ("entradas.ha_mais", "Mostrando as {n} mais recentes."),
    ("entradas.telefone", "Telefone"),
    ("entradas.email", "E-mail"),
    ("entradas.documento", "Documento"),
    ("entradas.empresa", "Empresa"),
    ("entradas.pagina", "Página:"),
    ("entradas.referencia", "Veio de:"),
    ("entradas.campanha", "Campanha: {c}"),
    ("entradas.marketing", "Aceita ofertas"),
    (
        "entradas.marketing_explica",
        "Marcou que aceita receber comunicação de marketing, com o texto de marketing daquela data.",
    ),
    ("entradas.parece_com", "Parece com uma ficha que já existe:"),
    ("entradas.juntar_a_esta", "Juntar a esta"),
    ("entradas.e_outra_pessoa", "É outra pessoa: criar ficha nova"),
    ("entradas.repetida_uma", "Mais 1 entrada nova com o mesmo contato."),
    ("entradas.repetidas", "Mais {n} entradas novas com o mesmo contato."),
    ("entradas.abrir_negocio", "Abrir também um negócio no funil"),
    ("entradas.aceitar", "Aceitar"),
    ("entradas.juntar", "Juntar a uma ficha"),
    ("entradas.juntar_a_qual", "Juntar a qual ficha?"),
    ("entradas.busca_dica", "Nome, telefone ou e-mail"),
    ("entradas.descartar", "Descartar"),
    ("entradas.por_que", "Por que descartar"),
    ("entradas.porque", "Por quê?"),
    ("entradas.reabrir", "Reabrir"),
    ("entradas.virou_ficha", "{nome} agora tem ficha."),
    ("entradas.descartada_uma", "Entrada de {nome} descartada."),
    ("entradas.juntada_a", "Entrada de {nome} juntada à ficha."),
    ("entradas.descartadas_n", "{n} entradas descartadas."),
    ("entradas.abrir_ficha", "Abrir a ficha"),
    ("entradas.uma_marcada", "1 marcada"),
    ("entradas.n_marcadas", "{n} marcadas"),
    ("entradas.descartar_marcadas", "Descartar as marcadas"),
    ("entradas.motivo.spam", "Spam"),
    ("entradas.motivo.teste", "Teste"),
    ("entradas.motivo.repetida", "Repetida"),
    ("entradas.motivo.fora_do_perfil", "Fora do perfil"),
    ("entradas.motivo.outro", "Outro"),
    ("entradas.veio_por", "pelo canal {o}"),
    ("entradas.canais", "Canais de entrada"),
    // mesclar
    ("ficha.mesclar", "Mesclar"),
    ("ficha.mesclada_campos", "{nome} (vieram dela: {campos})"),
    ("ficha.absorvida_em", "mesclada em {nome}"),
    ("mesclar.titulo", "Mesclar fichas"),
    (
        "mesclar.explica",
        "A ficha de {nome} fica. A outra é excluída e o que era dela passa para esta: contatos, endereços, etiquetas, negócios, tarefas e a linha do tempo.",
    ),
    ("mesclar.voltar", "Voltar à ficha"),
    ("mesclar.sem_acesso", "Seu perfil não mescla fichas."),
    ("mesclar.qual", "Qual ficha é a mesma pessoa?"),
    ("mesclar.sugeridas", "Parecidas com esta:"),
    ("mesclar.buscar", "Ou busque"),
    ("mesclar.plano", "O que fica de cada uma"),
    ("mesclar.fica", "Fica:"),
    ("mesclar.desta", "desta ficha"),
    ("mesclar.da_outra", "da outra"),
    ("mesclar.sai", "Sai:"),
    ("mesclar.campos_iguais", "Os campos das duas fichas são iguais."),
    ("mesclar.passa", "Passam para a que fica: {lista}."),
    ("mesclar.nada_passa", "nada além dos campos"),
    ("mesclar.contatos", "{n} contato(s)"),
    ("mesclar.enderecos", "{n} endereço(s)"),
    ("mesclar.etiquetas", "{n} etiqueta(s)"),
    ("mesclar.vinculos", "{n} vínculo(s)"),
    ("mesclar.negocios", "{n} negócio(s)"),
    ("mesclar.tarefas", "{n} tarefa(s)"),
    ("mesclar.entradas", "{n} entrada(s)"),
    ("mesclar.eventos", "{n} evento(s) da linha do tempo"),
    ("mesclar.desfazer_depois", "Dá para desfazer depois, pela ficha que ficou."),
    ("mesclar.confirmar", "Mesclar as fichas"),
    ("mesclar.da_ficha", "Fichas mescladas nesta"),
    ("mesclar.desfeita", "Desfeita"),
    ("mesclar.desfazer", "Desfazer"),
    ("mesclar.desfeita_ok", "Mescla desfeita: a outra ficha voltou."),
    ("mesclar.desfeita_mantidos", "Mescla desfeita. Mudaram depois e ficaram como estão: {campos}."),
    ("mesclar.campo.nome", "Nome"),
    ("mesclar.campo.fantasia", "Fantasia"),
    ("mesclar.campo.documento", "CPF ou CNPJ"),
    ("mesclar.campo.nascimento", "Nascimento"),
    ("mesclar.campo.estagio", "Estágio"),
    ("mesclar.campo.origem", "Origem"),
    ("mesclar.campo.responsavel", "Responsável"),
    ("mesclar.campo.observacao", "Observação"),
    // importar
    ("pessoas.importar", "Importar planilha"),
    ("pessoas.exportar", "Exportar"),
    ("importar.titulo", "Importar planilha"),
    (
        "importar.explica",
        "Traga sua lista de clientes de uma planilha (CSV). Nada é gravado até você conferir a simulação e confirmar.",
    ),
    ("importar.voltar", "Voltar às pessoas"),
    ("importar.sem_acesso", "Seu perfil não importa planilhas."),
    ("importar.arquivo", "Arquivo CSV"),
    (
        "importar.arquivo_dica",
        "No Excel: Salvar como > CSV. Até 10 MB e 20 mil linhas; a primeira linha tem os títulos das colunas.",
    ),
    ("importar.nao_leu", "Não deu para ler o arquivo. Escolha de novo."),
    ("importar.conferindo", "Conferindo a planilha..."),
    ("importar.leitura", "lida como {c}, separador {s}"),
    ("importar.ja_importado", "Este mesmo arquivo já foi importado em {quando}. As linhas que já viraram ficha aparecem como duplicadas."),
    ("importar.total", "Linhas"),
    ("importar.criar", "Viram ficha"),
    ("importar.duplicadas", "Já existem"),
    ("importar.erros", "Com erro"),
    ("importar.colunas", "Colunas"),
    ("importar.colunas_dica", "Confira para qual campo vai cada coluna. Mudar refaz a simulação."),
    ("importar.sem_titulo", "(sem título)"),
    ("importar.ignorar", "Ignorar"),
    ("importar.de_fora", "Ficam de fora"),
    ("importar.linha", "Linha {n}"),
    ("importar.repete_linha", "repete a linha {n}"),
    ("importar.ja_existe", "já existe: {nome} ({motivo})"),
    ("importar.abrir_ficha", "Abrir a ficha"),
    ("importar.amostra", "Viram ficha (amostra)"),
    (
        "importar.sem_consentimento",
        "Quem vem da planilha entra sem consentimento de marketing: a planilha não prova que a pessoa aceitou.",
    ),
    ("importar.importar", "Importar agora ({n})"),
    ("importar.feita", "Importação feita. Fichas criadas: {n}."),
    ("importar.ver_pessoas", "Ver as pessoas"),
    ("importar.feitas", "Importações feitas"),
    ("importar.contas", "{c} criadas, {d} duplicadas, {e} com erro"),
    ("importar.desfeita", "Desfeita"),
    ("importar.desfazer", "Desfazer"),
    (
        "importar.desfazer_explica",
        "Desfazer exclui as fichas desta importação que não tiveram nada depois (negócio, tarefa, nota, edição). As outras ficam.",
    ),
    ("importar.desfazer_confirmar", "Desfazer a importação"),
    ("importar.excluidas", "Fichas excluídas: {n}."),
    ("importar.mantidas", "Ficaram, porque já tinham movimento:"),
    ("importar.atualizar", "Atualizar a lista"),
    ("importar.campo.nome", "Nome"),
    ("importar.campo.fantasia", "Nome fantasia"),
    ("importar.campo.documento", "CPF ou CNPJ"),
    ("importar.campo.telefone", "Telefone"),
    ("importar.campo.whatsapp", "WhatsApp"),
    ("importar.campo.email", "E-mail"),
    ("importar.campo.nascimento", "Nascimento"),
    ("importar.campo.cep", "CEP"),
    ("importar.campo.logradouro", "Endereço"),
    ("importar.campo.numero", "Número"),
    ("importar.campo.complemento", "Complemento"),
    ("importar.campo.bairro", "Bairro"),
    ("importar.campo.cidade", "Cidade"),
    ("importar.campo.uf", "UF"),
    ("importar.campo.etiquetas", "Etiquetas"),
    ("importar.campo.origem", "Origem"),
    ("importar.campo.observacao", "Observação"),
    // canais
    ("canais.titulo", "Canais de entrada"),
    (
        "canais.explica",
        "Por onde os contatos chegam: o formulário do seu site e a integração com outro sistema. Todo canal nasce desligado.",
    ),
    ("canais.voltar", "Voltar às entradas"),
    ("canais.sem_acesso", "Seu perfil não configura os canais de entrada."),
    ("canais.nenhum", "Nenhum canal ainda. Crie o formulário do site acima."),
    ("canais.novo", "Novo canal"),
    ("canais.tipo", "Tipo do canal"),
    ("canais.tipo.formulario", "Formulário do site"),
    ("canais.tipo.webhook", "Outro sistema"),
    ("canais.nome", "Nome"),
    ("canais.nome_dica", "Site, Loja virtual"),
    ("canais.criar", "Criar"),
    ("canais.nasce_desligado", "O canal nasce desligado: confira, teste e ligue quando estiver pronto."),
    ("canais.segredo_de", "Segredo de assinatura de {nome}:"),
    (
        "canais.segredo_uma_vez",
        "Copie agora e guarde no outro sistema: ele não aparece de novo. Se perder, gire o segredo.",
    ),
    ("canais.anterior_ate", "O segredo anterior ainda vale até {quando}."),
    ("canais.novas", "{n} esperando decisão"),
    ("canais.recebendo", "Recebendo"),
    ("canais.desligado", "Desligado"),
    ("canais.link", "Link do formulário"),
    ("canais.trecho", "Para colar na página do site"),
    ("canais.endereco_webhook", "Endereço para o outro sistema enviar (POST, JSON)"),
    (
        "canais.como_assinar",
        "Assinatura no padrão Standard Webhooks: cabeçalhos webhook-id, webhook-timestamp e webhook-signature (v1, HMAC-SHA256 de id.horário.corpo com o segredo). Horário até 5 minutos do relógio do servidor; o mesmo webhook-id entra uma vez só.",
    ),
    ("canais.ligado", "Recebendo contatos"),
    ("canais.pede_marketing", "Pedir o consentimento de marketing (a caixa de ofertas)"),
    (
        "canais.marketing_versao",
        "O texto é o da finalidade Marketing, versão {v}; cada contato guarda a versão que viu.",
    ),
    (
        "canais.marketing_sem_texto",
        "A finalidade Marketing ainda não tem texto: até ele ser publicado, a caixa não aparece.",
    ),
    ("canais.ver_finalidades", "Ver em Finalidades"),
    ("canais.sites", "Sites que podem mostrar o formulário dentro da página"),
    (
        "canais.sites_explica",
        "Um por linha, com https:// e sem caminho. Vazio = só o link direto funciona.",
    ),
    ("canais.salvar", "Salvar"),
    ("canais.testar", "Testar"),
    ("canais.girar", "Girar segredo"),
    ("ficha.aba_negocios", "Negócios"),
    ("funil.sem_funil", "Nenhum funil ativo. Peça a quem configura o sistema para criar um."),
    ("funil.resumo", "{n} em aberto · {valor}"),
    ("funil.novo", "Novo negócio"),
    ("funil.filtro", "Quais negócios"),
    ("funil.meus", "Meus"),
    ("funil.todos", "Todos"),
    ("funil.movido", "{titulo} foi para {etapa}."),
    ("funil.ganho", "{titulo}: ganho."),
    ("funil.perdido", "{titulo}: perdido."),
    ("funil.desfazer", "Desfazer"),
    ("funil.parados", "{n} parados"),
    ("funil.coluna_vazia", "Nenhum negócio nesta etapa."),
    ("funil.arrastar", "Arraste para outra etapa"),
    ("funil.parado_explica", "Está nesta etapa há mais dias que o limite dela."),
    ("funil.parado_ha", "parado há {dias}"),
    ("funil.mover", "Mover"),
    ("funil.mover_rotulo", "Mover {titulo}"),
    ("funil.mover_para", "Mover para"),
    ("funil.etapa_atual", "{etapa} (está aqui)"),
    ("funil.ganhou", "Ganhou"),
    ("funil.perdeu", "Perdeu"),
    ("funil.vazio", "Nenhum negócio aberto neste funil. Comece por \"Novo negócio\"."),
    ("funil.vazio_meus", "Você não tem negócio aberto. Veja \"Todos\" ou comece por \"Novo negócio\"."),
    ("funil.configurar", "Configurar"),
    ("funil.trocar", "Qual funil"),
    ("funil.mostrando", "mostrando {n} de {total}"),
    ("funil.outro_funil", "Em outro funil"),
    // configuracao do funil
    ("config.sem_permissao", "Seu perfil não configura o funil."),
    ("config.titulo", "Configurar o funil"),
    ("config.explica", "Etapas, prazos de parado e motivos de perda. Vale para todos."),
    ("config.ver_quadro", "Ver o quadro"),
    ("config.funil", "Funil"),
    ("config.nome_funil", "Nome do funil"),
    ("config.nome_funil_dica", "Pós-venda, Locação..."),
    ("config.salvar", "Salvar"),
    ("config.etapas", "Etapas"),
    ("config.etapas_explica", "Na ordem do quadro. Parado = dias na mesma etapa até o cartão avisar; 0 = nunca."),
    ("config.nome_etapa", "Nome da etapa"),
    ("config.dias_parado", "Parado depois de (dias)"),
    ("config.dias_invalidos", "De 0 a 365 dias."),
    ("config.subir", "Subir {etapa}"),
    ("config.descer", "Descer {etapa}"),
    ("config.subir_curto", "Subir"),
    ("config.descer_curto", "Descer"),
    ("config.arquivar", "Arquivar"),
    ("config.arquivar_mover", "Mover e arquivar"),
    ("config.escolha_destino", "Escolha a etapa"),
    ("config.nova_etapa", "Nova etapa (entra no fim)"),
    ("config.criar_etapa", "Criar etapa"),
    ("config.arquivar_funil", "Arquivar este funil"),
    ("config.arquivar_funil_pergunta", "Arquivar o funil \"{nome}\"? Ele sai do quadro; os negócios fechados nele continuam na história."),
    ("config.novo_funil", "Novo funil"),
    ("config.criar", "Criar"),
    ("config.etapas_uma_por_linha", "Etapas, uma por linha"),
    ("config.etapas_dica", "Visita\nOrçamento\nContrato"),
    ("config.motivos", "Motivos de perda"),
    ("config.motivos_explica", "A lista que aparece quando alguém marca um negócio como perdido. Inativo some da lista; quem já perdeu por ele continua com ele."),
    ("config.nome_motivo", "Nome do motivo"),
    ("config.novo_motivo", "Novo motivo"),
    ("config.pede_texto", "Pede o porquê"),
    ("config.ativo", "Ativo"),
    ("config.criar_motivo", "Criar motivo"),
    // negocio
    ("negocio.hoje", "hoje"),
    ("negocio.um_dia", "1 dia"),
    ("negocio.n_dias", "{n} dias"),
    ("negocio.aberto", "Aberto"),
    ("negocio.ganho", "Ganho"),
    ("negocio.perdido", "Perdido"),
    ("negocio.escolha_pessoa", "Escolha a pessoa ou empresa."),
    ("negocio.titulo_obrigatorio", "Diga o que está sendo negociado."),
    ("negocio.valor_invalido", "Valor em reais, como 2.800,00."),
    ("negocio.previsao_invalida", "Data inválida."),
    ("negocio.novo", "Novo negócio"),
    ("negocio.novo_explica", "Com quem, o quê e quanto. O resto pode ficar para depois."),
    ("negocio.pessoa", "Com quem"),
    ("negocio.pessoa_dica", "Digite o nome, o telefone ou o e-mail"),
    ("negocio.trocar", "Trocar"),
    ("negocio.titulo", "O que está sendo negociado"),
    ("negocio.titulo_dica", "Kit de inauguração, plano anual..."),
    ("negocio.valor", "Valor (R$)"),
    ("negocio.previsao", "Previsão de fechamento"),
    ("negocio.etapa", "Etapa"),
    ("negocio.responsavel", "Responsável"),
    ("negocio.ninguem", "Ninguém"),
    ("negocio.salvar", "Salvar"),
    ("negocio.por_que_perdeu", "Por que perdeu?"),
    ("negocio.motivo", "Motivo"),
    ("negocio.motivo_conte", "Conte em poucas palavras"),
    ("negocio.motivo_detalhe", "Algo mais? (opcional)"),
    ("negocio.marcar_perdido", "Marcar como perdido"),
    ("negocio.nao_existe", "Este negócio não existe ou foi excluído."),
    ("negocio.reabrir", "Reabrir"),
    ("negocio.recarregar", "Recarregar"),
    ("negocio.dados", "Dados do negócio"),
    ("negocio.na_etapa", "Nesta etapa há"),
    ("negocio.sem_previsao", "Sem previsão"),
    ("negocio.aberto_em", "Aberto em"),
    ("negocio.fechado_em", "Fechado em"),
    ("negocio.historia", "História"),
    ("negocio.excluir_pergunta", "Excluir o negócio \"{titulo}\"? Ele sai do funil e da ficha; a história fica na linha do tempo."),
    ("negocio.editar", "Editar negócio"),
    ("negocio.da_pessoa", "Negócios"),
    ("negocio.nenhum", "Nenhum negócio ainda."),
    ("negocio.entre_funis", " (do funil {de} para {para})"),
    ("negocio.motivo_e", "motivo: {motivo}"),
    ("negocio.volta_para", "volta para {etapa}"),
    // casca
    ("casca.hoje", "Hoje"),
    ("casca.hoje_contagem", "Hoje: {n} tarefas para hoje ou atrasadas, {a} atrasadas"),
    // campos da tarefa (evento de alteracao)
    ("campo.dia", "Dia"),
    ("campo.hora", "Hora"),
    // dias da semana
    ("semana.seg", "seg."),
    ("semana.ter", "ter."),
    ("semana.qua", "qua."),
    ("semana.qui", "qui."),
    ("semana.sex", "sex."),
    ("semana.sab", "sáb."),
    ("semana.dom", "dom."),
    ("semana.segunda", "segunda-feira"),
    ("semana.terca", "terça-feira"),
    ("semana.quarta", "quarta-feira"),
    ("semana.quinta", "quinta-feira"),
    ("semana.sexta", "sexta-feira"),
    ("semana.sabado", "sábado"),
    ("semana.domingo", "domingo"),
    // tarefa
    ("tarefa.nova", "Nova tarefa"),
    ("tarefa.editar", "Editar tarefa"),
    ("tarefa.tipo", "Tipo"),
    ("tarefa.tipo.ligacao", "Ligação"),
    ("tarefa.tipo.whatsapp", "WhatsApp"),
    ("tarefa.tipo.email", "E-mail"),
    ("tarefa.tipo.reuniao", "Reunião"),
    ("tarefa.tipo.visita", "Visita"),
    ("tarefa.tipo.outra", "Outra"),
    ("tarefa.verbo.ligacao", "Ligar"),
    ("tarefa.verbo.whatsapp", "Mandar WhatsApp"),
    ("tarefa.verbo.email", "Mandar e-mail"),
    ("tarefa.verbo.reuniao", "Reunião"),
    ("tarefa.verbo.visita", "Visita"),
    ("tarefa.verbo.outra", "Tarefa"),
    ("tarefa.titulo", "O que fazer"),
    ("tarefa.dia", "Dia"),
    ("tarefa.hora", "Hora"),
    ("tarefa.hora_dica", "Vazia = o dia todo."),
    ("tarefa.atalho.hoje", "Hoje"),
    ("tarefa.atalho.amanha", "Amanhã"),
    ("tarefa.atalho.segunda", "Próxima segunda"),
    ("tarefa.atalho.semana", "Em 7 dias"),
    ("tarefa.com_quem", "Com quem"),
    ("tarefa.pessoa_dica", "Nome, telefone ou e-mail (vazio = tarefa só sua)"),
    ("tarefa.pessoal", "Tarefa sem pessoa"),
    ("tarefa.responsavel", "Quem faz"),
    ("tarefa.eu", "Eu"),
    ("tarefa.agendar", "Agendar"),
    ("tarefa.salvar", "Salvar"),
    ("tarefa.excluir", "Excluir"),
    ("tarefa.escolha_dia", "Escolha o dia."),
    ("tarefa.hora_invalida", "Hora no formato 14:30, ou deixe vazia para o dia todo."),
    ("tarefa.feita_as", "feita às {hora}"),
    ("tarefa.atrasada", "Atrasada:"),
    ("tarefa.atrasada_ha", "atrasada há {n} dias"),
    ("tarefa.atrasada_ontem", "atrasada desde ontem"),
    ("tarefa.atrasada_hora", "atrasada, era às {hora}"),
    ("tarefa.amanha", "amanhã"),
    ("tarefa.concluir_rotulo", "Concluir: {titulo}"),
    ("tarefa.marcar_rotulo", "Marcar para levar a outro dia: {titulo}"),
    ("tarefa.desfazer", "Desfazer"),
    ("tarefa.como_foi", "Como foi? (opcional)"),
    ("tarefa.como_foi_dica", "Ex.: pediu retorno na sexta. Ctrl+Enter conclui."),
    ("tarefa.concluir", "Concluir"),
    ("tarefa.concluir_e_agendar", "Concluir e agendar a próxima"),
    // hoje
    ("hoje.bom_dia", "Bom dia"),
    ("hoje.boa_tarde", "Boa tarde"),
    ("hoje.boa_noite", "Boa noite"),
    ("hoje.de_quem", "De quem"),
    ("hoje.minhas", "Minhas"),
    ("hoje.todas", "Da equipe"),
    ("hoje.atrasadas", "Atrasadas"),
    ("hoje.para_hoje", "Para hoje"),
    ("hoje.proximas", "Próximos 7 dias"),
    ("hoje.feitas", "Feitas hoje"),
    ("hoje.parados", "Negócios parados"),
    ("hoje.parados_explica", "Nenhum negócio passou do tempo da etapa."),
    ("hoje.sem_tarefa", "Negócios sem próxima tarefa"),
    ("hoje.sem_tarefa_explica", "Todo negócio aberto tem um próximo passo agendado."),
    ("hoje.novos", "Interessados novos"),
    ("hoje.novos_explica", "Quem chegou nos últimos 7 dias já tem tarefa agendada."),
    ("hoje.o_que_fazer", "O que fazer"),
    ("hoje.nada", "Nenhuma tarefa agendada. Use Novo para agendar a primeira."),
    ("hoje.e_mais", "e mais {n}"),
    ("hoje.agendar", "Agendar"),
    ("hoje.selecionar", "Selecionar"),
    ("hoje.parar_selecao", "Cancelar seleção"),
    ("hoje.uma_marcada", "1 tarefa marcada"),
    ("hoje.n_marcadas", "{n} tarefas marcadas"),
    ("hoje.levar_para", "Levar para"),
    ("hoje.outro_dia", "Outro dia"),
    ("hoje.levar", "Levar"),
    ("ficha.aba_tarefas", "Tarefas"),
    ("ficha.tarefa", "Tarefa"),
    ("tarefa.da_lista", "Tarefas"),
    ("tarefa.nenhuma", "Nenhuma tarefa ainda."),
    ("tarefa.feitas", "Feitas"),
    ("tarefa.proxima", "Próxima tarefa"),
    ("tarefa.nenhuma_agendada", "Nenhuma agendada"),
    ("funil.sem_tarefa", "sem próxima tarefa"),
    ("funil.sem_tarefa_explica", "Nenhuma tarefa aberta neste negócio: agende o próximo passo."),
    // backup
    ("casca.backup", "Backup"),
    ("backup.titulo", "Backup"),
    (
        "backup.explica",
        "Cada cópia sai cifrada, é conferida e leva o cofre da chave ao lado. Guarde uma cópia fora deste computador.",
    ),
    ("backup.sem_acesso", "Só o administrador cuida do backup."),
    ("backup.automatico", "Backup automático a cada {n} h"),
    ("backup.automatico_desligado", "Backup automático desligado neste servidor"),
    ("backup.com_espelho", "Cada cópia vai também para a pasta espelho."),
    (
        "backup.sem_espelho",
        "Sem pasta espelho: as cópias ficam no mesmo disco do banco. Configure uma no servidor (--backup-espelho).",
    ),
    ("backup.fazer", "Fazer backup agora"),
    ("backup.fazendo", "Fazendo o backup..."),
    ("backup.ultima", "Último backup, {quando}:"),
    ("backup.rodada_ok", "conferido, {tabelas} tabelas, {linhas} linhas, {tamanho}."),
    ("backup.removidos", "{n} cópia(s) antiga(s) apagada(s) pela regra."),
    ("backup.copias", "Cópias guardadas"),
    ("backup.nenhum", "Nenhuma cópia ainda."),
    ("backup.sem_cofre", "sem o cofre: não abre"),
    (
        "backup.restaurar",
        "Restaurar troca o banco inteiro: é feito na console do servidor, com ele parado (comando restaurar). O banco de antes fica guardado.",
    ),
    ("backup.regra", "Quantas cópias guardar"),
    (
        "backup.regra_explica",
        "As cópias das últimas 24 horas ficam todas. Das mais velhas, fica a mais nova de cada um dos últimos dias, semanas e meses.",
    ),
    ("backup.dias", "Dias"),
    ("backup.semanas", "Semanas"),
    ("backup.meses", "Meses"),
    ("backup.so_numero", "Use só números inteiros."),
    ("backup.salvar_regra", "Salvar a regra"),
    ("backup.regra_gravada", "Regra gravada."),
    // consentimento (cartao da ficha)
    ("casca.finalidades", "Finalidades"),
    ("consentimento.titulo", "Consentimentos"),
    ("consentimento.nenhuma", "Nenhuma finalidade depende de consentimento."),
    ("consentimento.estado.nunca", "Nunca consentiu"),
    ("consentimento.estado.concedido", "Consentiu"),
    ("consentimento.estado.revogado", "Revogou"),
    ("consentimento.estado.renovar", "Pedir de novo"),
    (
        "consentimento.renovar_explica",
        "O texto mudou o que é feito com os dados depois do aceite: confirme com a pessoa antes de usar.",
    ),
    ("consentimento.concedeu", "Consentiu em"),
    ("consentimento.revogou", "Revogou em"),
    ("consentimento.por", "por {canal}"),
    ("consentimento.versao", "texto versão {v}"),
    ("consentimento.registrou", "registrado por {nome}"),
    ("consentimento.registrar", "Registrar consentimento"),
    ("consentimento.revogar", "Revogar"),
    ("consentimento.historico", "Histórico ({n})"),
    ("consentimento.canal", "Por onde a pessoa respondeu"),
    ("consentimento.motivo", "Motivo"),
    ("consentimento.leia", "Leia para a pessoa (ou mostre) o texto da versão {v}, e registre só se ela disser que aceita:"),
    ("consentimento.confirmar", "A pessoa aceitou"),
    (
        "consentimento.revogar_explica",
        "A partir de agora a pessoa não recebe nada desta finalidade. O registro de antes fica no histórico.",
    ),
    ("consentimento.confirmar_revogar", "Registrar a revogação"),
    (
        "consentimento.sem_texto",
        "Esta finalidade ainda não tem texto publicado. Peça ao gestor para publicar em Finalidades.",
    ),
    ("canal.formulario", "formulário do site"),
    ("canal.integracao", "outro sistema"),
    ("canal.presencial", "em pessoa"),
    ("canal.telefone", "telefone"),
    ("canal.email", "e-mail"),
    ("canal.whatsapp", "WhatsApp"),
    ("revogacao.pedido_do_titular", "a pessoa pediu"),
    ("revogacao.descadastro", "saiu da lista"),
    ("revogacao.reclamacao", "reclamou do contato"),
    ("revogacao.outro", "outro motivo"),
    // finalidades e bases
    ("finalidades.titulo", "Finalidades e bases"),
    (
        "finalidades.explica",
        "Para que os dados são usados, com qual base da LGPD (art. 7) e o registro de cada operação (art. 37). O texto de cada finalidade por consentimento fica guardado em todas as versões.",
    ),
    ("finalidades.imprimir", "Imprimir ou salvar em PDF"),
    ("finalidades.nova", "Nova finalidade"),
    ("finalidades.nome", "Nome"),
    ("finalidades.base", "Base legal"),
    ("finalidades.base_fixa", "O marketing é sempre por consentimento: é o que os formulários pedem."),
    ("finalidades.criar", "Criar"),
    ("finalidades.descricao", "Para que os dados são usados"),
    ("finalidades.dados", "Quais dados"),
    ("finalidades.retencao", "Por quanto tempo ficam"),
    ("finalidades.acesso", "Quem acessa"),
    ("finalidades.compartilhamento", "Com quem se compartilha"),
    ("finalidades.ativa", "Em uso"),
    ("finalidades.desligada", "fora de uso"),
    ("finalidades.salvar", "Salvar"),
    ("finalidades.texto_vigente", "Texto vigente, versão {v}, publicado em {quando}:"),
    ("finalidades.impressao", "Impressão SHA-256: {h}..."),
    (
        "finalidades.sem_texto",
        "Sem texto publicado: os formulários não mostram a caixa e a ficha não registra o consentimento.",
    ),
    ("finalidades.primeiro_texto", "Texto que a pessoa lê antes de aceitar"),
    ("finalidades.novo_texto", "Nova versão do texto"),
    (
        "finalidades.texto_dica",
        "Aceito receber ofertas e novidades por e-mail e WhatsApp. Posso cancelar quando quiser.",
    ),
    (
        "finalidades.pede_renovar",
        "A mudança altera o que é feito com os dados: quem aceitou antes precisa aceitar de novo",
    ),
    (
        "finalidades.publicar_explica",
        "Publicar cria uma versão nova; as anteriores nunca mudam e continuam provando o que cada pessoa viu.",
    ),
    ("finalidades.publicar", "Publicar o texto"),
    ("finalidades.versoes", "Versões anteriores"),
    ("finalidades.versao_de", "Versão {v}, de {quando}"),
    ("finalidades.pediu_renovar", "pediu o aceite de novo"),
    ("base.consentimento", "Consentimento (art. 7, I)"),
    ("base.obrigacao_legal", "Obrigação legal ou regulatória (art. 7, II)"),
    ("base.politica_publica", "Política pública, pela administração pública (art. 7, III)"),
    ("base.pesquisa", "Estudo por órgão de pesquisa (art. 7, IV)"),
    ("base.contrato", "Contrato ou pedido da própria pessoa (art. 7, V)"),
    ("base.exercicio_de_direitos", "Exercício de direitos em processo (art. 7, VI)"),
    ("base.protecao_da_vida", "Proteção da vida (art. 7, VII)"),
    ("base.tutela_da_saude", "Tutela da saúde, por profissional de saúde (art. 7, VIII)"),
    ("base.interesse_legitimo", "Interesse legítimo (art. 7, IX)"),
    ("base.protecao_do_credito", "Proteção do crédito (art. 7, X)"),
    // direitos do titular
    ("pedido.tipo.confirmacao", "Confirmar se há dados"),
    ("pedido.tipo.acesso", "Acesso aos dados"),
    ("pedido.tipo.correcao", "Correção de dados"),
    ("pedido.tipo.eliminacao", "Eliminação dos dados"),
    ("pedido.tipo.portabilidade", "Portabilidade (arquivo com os dados)"),
    ("pedido.tipo.informacao", "Com quem os dados são compartilhados"),
    ("pedido.tipo.revogacao", "Revogar o consentimento"),
    ("pedido.tipo.oposicao", "Oposição a um uso dos dados"),
    ("pedido.canal.presencial", "em pessoa"),
    ("pedido.canal.telefone", "por telefone"),
    ("pedido.canal.email", "por e-mail"),
    ("pedido.canal.whatsapp", "por WhatsApp"),
    ("pedido.canal.carta", "por carta"),
    ("pedido.estado.aberto", "Em aberto"),
    ("pedido.estado.atendido", "Atendido"),
    ("pedido.estado.recusado", "Recusado"),
    ("pedido.recusa.identidade", "não deu para confirmar a identidade"),
    ("pedido.recusa.nao_e_titular", "quem pediu não é a pessoa nem a representa"),
    ("pedido.recusa.retencao_legal", "a lei manda guardar"),
    ("pedido.recusa.outro", "outro motivo, explicado à pessoa"),
    ("pedido.atrasado", "atrasado {n} dias"),
    ("pedido.atrasado_um_dia", "atrasado 1 dia"),
    ("pedido.vence_hoje", "vence hoje"),
    ("pedido.vence_amanha", "vence amanhã"),
    ("pedido.vence_em", "vence em {n} dias"),
    ("pedido.prazo_ate", "responder até {dia}"),
    ("pedido.recebido", "chegou em {dia}"),
    ("titular.cartao", "Direitos do titular"),
    ("titular.todos", "Todos os pedidos"),
    (
        "titular.cartao_explica",
        "O que a pessoa pede sobre os dados dela (LGPD art. 18). A resposta tem prazo: registre o pedido no dia em que chegou.",
    ),
    ("titular.sem_pedidos", "Nenhum pedido desta pessoa."),
    ("titular.eliminar", "Eliminar os dados..."),
    (
        "titular.eliminar_e_do_admin",
        "A eliminação é feita pelo administrador.",
    ),
    ("titular.atendido", "Marcar atendido"),
    ("titular.eliminar_na_ficha", "Abrir a ficha para eliminar"),
    ("titular.recusar", "Recusar"),
    ("titular.registrar", "Registrar pedido"),
    ("titular.exportar_json", "Baixar tudo (JSON)"),
    ("titular.exportar_csv", "Baixar em planilha"),
    ("titular.o_que_pediu", "O que a pessoa pediu"),
    ("titular.por_onde", "Por onde chegou"),
    ("titular.quando_chegou", "Quando chegou (vazio = hoje)"),
    (
        "titular.prazo_conta",
        "O prazo conta do dia em que o pedido chegou, mesmo que ele seja registrado depois.",
    ),
    ("titular.confirmar_pedido", "Registrar"),
    (
        "titular.recusar_explica",
        "Recusar é responder: diga à pessoa o motivo. O pedido fica registrado.",
    ),
    ("titular.motivo", "Motivo"),
    ("titular.confirmar_recusa", "Recusar o pedido"),
    ("titular.previa.titulo", "O que a eliminação faz, antes de fazer:"),
    ("titular.previa.fichas", "São {n} fichas da mesma pessoa (mescladas):"),
    ("titular.previa.somem", "Some de vez"),
    ("titular.previa.sem_identificar", "Fica, sem nada que identifique a pessoa"),
    ("titular.previa.guardados", "Fica guardado, e por quê"),
    ("titular.previa.contatos", "{n} contato(s): telefone, e-mail, site"),
    ("titular.previa.enderecos", "{n} endereço(s)"),
    ("titular.previa.etiquetas", "{n} etiqueta(s)"),
    ("titular.previa.vinculos", "{n} vínculo(s) com empresa ou pessoa"),
    ("titular.previa.negocios_abertos", "{n} negócio(s) em andamento saem do funil"),
    ("titular.previa.tarefas_abertas", "{n} tarefa(s) em aberto saem da agenda"),
    (
        "titular.previa.eventos",
        "{n} acontecimento(s) da linha do tempo: o conteúdo é apagado, ficam o fato e a data",
    ),
    (
        "titular.previa.negocios_fechados",
        "{n} negócio(s) fechado(s): ficam valor, datas e etapa, sem o título",
    ),
    ("titular.previa.tarefas_feitas", "{n} tarefa(s) feita(s), sem título nem resultado"),
    (
        "titular.previa.entradas",
        "{n} envio(s) do formulário ou de outro sistema, sem o conteúdo",
    ),
    (
        "titular.previa.mesclas",
        "{n} mescla(s): o registro do que passou é apagado e ela não se desfaz mais",
    ),
    (
        "titular.previa.consentimentos",
        "{n} registro(s) de consentimento: a prova do que a pessoa aceitou ou recusou (art. 8), sem dado pessoal",
    ),
    (
        "titular.previa.pedidos",
        "{n} pedido(s) do titular: a prova de que o pedido foi atendido",
    ),
    (
        "titular.previa.impressoes",
        "{n} impressão(ões) do documento e dos contatos na lista de supressão: a planilha não cadastra a pessoa de novo e um backup antigo restaurado não a traz de volta",
    ),
    ("titular.previa.entendi", "Entendi: a eliminação não tem volta."),
    ("titular.previa.confirmar", "Eliminar agora"),
    ("titular.sem_acesso", "Seu perfil não atende os pedidos do titular."),
    ("titular.titulo", "Pedidos do titular"),
    (
        "titular.explica",
        "Os pedidos que as pessoas fazem sobre os dados delas (LGPD art. 18), do prazo mais curto ao mais longo. A lei dá 15 dias para a resposta completa (art. 19).",
    ),
    ("titular.eliminada", "Pronto: {n} ficha(s) anonimizada(s). O pedido ficou como atendido."),
    ("titular.filtro", "Estado dos pedidos"),
    ("titular.filtro.aberto", "Em aberto"),
    ("titular.filtro.atendido", "Atendidos"),
    ("titular.filtro.recusado", "Recusados"),
    ("titular.abertos", "Em aberto"),
    ("titular.atrasados", "Atrasados"),
    ("titular.nenhum", "Nenhum pedido aqui."),
    ("titular.ficha_fechada", "Ficha anonimizada ou excluída"),
    ("titular.respondido_em", "respondido em {dia}"),
    ("titular.prazo", "Prazo para responder"),
    (
        "titular.prazo_explica",
        "Dias corridos a partir do dia em que o pedido chega. A lei diz 15; 30 só para agente de pequeno porte (Resolução CD/ANPD 2/2022, art. 14). Vale para os pedidos registrados depois.",
    ),
    ("titular.dias", "Dias"),
    ("titular.salvar_prazo", "Salvar"),
    ("titular.prazo_gravado", "Prazo gravado."),
    ("titular.aviso_abertos", "Pedidos do titular em aberto: {n}."),
    (
        "titular.aviso_atrasados",
        "Pedidos do titular em aberto: {n}, {a} com o prazo vencido.",
    ),
];

#[cfg(test)]
mod testes {
    use super::*;

    /// As chaves escritas como `t("...")` no codigo da interface.
    fn chaves_usadas() -> Vec<String> {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut chaves = Vec::new();
        for entrada in std::fs::read_dir(pasta).unwrap() {
            let caminho = entrada.unwrap().path();
            // este arquivo cita chaves de exemplo no proprio teste
            let deste = caminho.file_name().is_some_and(|n| n == "textos.rs");
            if !deste && caminho.extension().is_some_and(|e| e == "rs") {
                let texto = std::fs::read_to_string(&caminho).unwrap();
                let mut resto = texto.as_str();
                while let Some(i) = resto.find("t(\"") {
                    let depois = &resto[i + 3..];
                    let fim = depois.find('"').unwrap();
                    let chave = &depois[..fim];
                    if chave.contains('.') && !chave.contains(' ') {
                        chaves.push(chave.to_string());
                    }
                    resto = &depois[fim..];
                }
            }
        }
        chaves
    }

    #[test]
    fn toda_chave_usada_tem_texto() {
        let usadas = chaves_usadas();
        assert!(usadas.len() > 50, "achou so' {} chaves", usadas.len());
        let faltam: Vec<&String> = usadas
            .iter()
            .filter(|c| !PT_BR.iter().any(|(k, _)| k == c))
            .collect();
        assert!(faltam.is_empty(), "chaves sem texto: {faltam:?}");
    }

    #[test]
    fn nenhuma_chave_repetida_e_nenhum_texto_vazio() {
        let mut vistas = std::collections::HashSet::new();
        for (c, texto) in PT_BR {
            assert!(vistas.insert(*c), "chave repetida: {c}");
            assert!(!texto.trim().is_empty(), "texto vazio: {c}");
        }
    }

    #[test]
    fn chave_sem_texto_volta_como_veio() {
        assert_eq!(t("nao.existe"), "nao.existe");
        assert_eq!(t("casca.sair"), "Sair");
    }

    #[test]
    fn chave_montada_no_codigo_tem_texto() {
        // os meses e os campos do endereco nao aparecem como `t("...")` no codigo: o teste das chaves nao os ve
        let montadas = (1..=12)
            .map(|m| format!("mes.{m}"))
            .chain(
                [
                    "cep",
                    "rotulo",
                    "logradouro",
                    "numero",
                    "complemento",
                    "bairro",
                    "cidade",
                    "uf",
                ]
                .iter()
                .map(|c| format!("edicao.{c}")),
            )
            // os dias da semana e os atalhos de dia ficam em tabelas
            .chain(
                [
                    "semana.seg",
                    "semana.ter",
                    "semana.qua",
                    "semana.qui",
                    "semana.sex",
                    "semana.sab",
                    "semana.dom",
                    "semana.segunda",
                    "semana.terca",
                    "semana.quarta",
                    "semana.quinta",
                    "semana.sexta",
                    "semana.sabado",
                    "semana.domingo",
                    "tarefa.atalho.hoje",
                    "tarefa.atalho.amanha",
                    "tarefa.atalho.segunda",
                    "tarefa.atalho.semana",
                ]
                .iter()
                .map(|c| c.to_string()),
            )
            // os nomes do consentimento saem do codigo de cada valor
            .chain(
                crm360_tipos::consentimento::BaseLegal::TODOS
                    .iter()
                    .map(|b| format!("base.{}", b.codigo())),
            )
            .chain(
                crm360_tipos::consentimento::Canal::TODOS
                    .iter()
                    .map(|c| format!("canal.{}", c.codigo())),
            )
            .chain(
                crm360_tipos::consentimento::MotivoRevogacao::TODOS
                    .iter()
                    .map(|m| format!("revogacao.{}", m.codigo())),
            )
            .chain(
                crm360_tipos::consentimento::EstadoConsentimento::TODOS
                    .iter()
                    .map(|e| format!("consentimento.estado.{}", e.codigo())),
            )
            // e os do titular tambem
            .chain(
                crm360_tipos::titular::TipoPedido::TODOS
                    .iter()
                    .map(|x| format!("pedido.tipo.{}", x.codigo())),
            )
            .chain(
                crm360_tipos::titular::CanalPedido::TODOS
                    .iter()
                    .map(|x| format!("pedido.canal.{}", x.codigo())),
            )
            .chain(
                crm360_tipos::titular::EstadoPedido::TODOS
                    .iter()
                    .flat_map(|x| {
                        [
                            format!("pedido.estado.{}", x.codigo()),
                            format!("titular.filtro.{}", x.codigo()),
                        ]
                    }),
            )
            .chain(
                crm360_tipos::titular::MotivoRecusa::TODOS
                    .iter()
                    .map(|x| format!("pedido.recusa.{}", x.codigo())),
            );
        for chave in montadas {
            assert_ne!(t(&chave), chave, "{chave} sem texto");
        }
    }

    #[test]
    fn todo_campo_que_o_evento_de_alteracao_cita_tem_nome() {
        for campo in [
            "tipo",
            "nome",
            "fantasia",
            "documento",
            "nascimento",
            "estagio",
            "origem",
            "responsavel_id",
            "observacao",
            "contatos",
            "enderecos",
            "tags",
            "vinculos",
            // do negocio
            "titulo",
            "valor_centavos",
            "previsao",
            // da tarefa
            "dia",
            "hora",
        ] {
            let chave = format!("campo.{campo}");
            assert_ne!(t(&chave), chave, "{campo} sem nome");
        }
    }
}
