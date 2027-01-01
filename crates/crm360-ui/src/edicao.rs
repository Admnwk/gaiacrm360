// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A edicao completa da ficha: dados, contatos, enderecos, etiquetas e vinculos, numa gravacao so'.
//!
//! O que a pessoa muda mora num rascunho acima das telas, por ficha: sair para outra tela e voltar nao perde nada,
//! e o rascunho so' some ao salvar ou ao descartar. A gravacao leva a revisao que a tela carregou; se outra pessoa
//! gravou no meio, o servidor recusa e a tela oferece recarregar.
//!
//! Para quem ve dado pessoal mascarado, documento, nascimento e o valor dos telefones e e-mails gravados ficam so'
//! para leitura e voltam ao servidor como vieram: o servidor reconhece o mascarado e mantem o gravado.

use std::collections::BTreeMap;

use crm360_tipos::campo::{ler_moeda, ler_numero, TipoCampo, ValorCampo};
use crm360_tipos::consulta::{
    ConsultaCep, ConsultaCnpj, EmpresaConsultada, EnderecoConsultado, EstadoConsulta,
    PedidoConsulta,
};
use crm360_tipos::pessoa::{
    Contato, Endereco, Estagio, Etiqueta, Ficha as DadosFicha, Gravado, Pagina, PessoaEntrada,
    PessoaResumo, Responsavel, TipoContato, TipoPessoa, VinculoEntrada,
};
use dioxus::prelude::*;

use crate::api::{esperar, use_api, ErroApi, Metodo};
use crate::busca::{compor, dobrar};
use crate::entrar::Falha;
use crate::formato::{codificar, nome_da_origem, nome_do_contato, nome_do_estagio, ORIGENS};
use crate::textos::t;
use crate::{use_eu, Catalogo, Rota};
use crm360_tipos::acesso::Permissao;

/// Uma empresa em que a pessoa trabalha, como a tela edita.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinhaVinculo {
    pub(crate) empresa_id: i64,
    pub(crate) nome: String,
    pub(crate) cargo: String,
}

/// A ficha como a tela edita.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Edicao {
    pub(crate) id: i64,
    pub(crate) rev: i64,
    pub(crate) mascarado: bool,
    pub(crate) tipo: TipoPessoa,
    pub(crate) nome: String,
    pub(crate) fantasia: String,
    pub(crate) documento: String,
    pub(crate) nascimento: String,
    pub(crate) estagio: Estagio,
    pub(crate) origem: String,
    pub(crate) responsavel_id: Option<i64>,
    pub(crate) responsavel_nome: String,
    pub(crate) observacao: String,
    pub(crate) contatos: Vec<Contato>,
    pub(crate) enderecos: Vec<Endereco>,
    pub(crate) tags: Vec<String>,
    pub(crate) vinculos: Vec<LinhaVinculo>,
    /// Os campos customizados ativos, com o valor de agora em `valor`.
    pub(crate) campos: Vec<ValorCampo>,
    /// O valor de cada campo como veio do servidor: so' o que mudou vai na gravacao.
    pub(crate) campos_gravados: BTreeMap<String, String>,
}

impl Edicao {
    /// A ficha carregada, pronta para editar. Na empresa, os vinculos da ficha sao as pessoas que trabalham nela
    /// (o outro lado): a empresa nao edita esses, cada pessoa edita o seu.
    pub(crate) fn da_ficha(f: &DadosFicha) -> Self {
        let p = &f.pessoa;
        let vinculos = if p.tipo == TipoPessoa::Fisica {
            f.vinculos
                .iter()
                .map(|v| LinhaVinculo {
                    empresa_id: v.outra_id,
                    nome: v.outra_nome.clone(),
                    cargo: v.cargo.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            id: p.id,
            rev: p.rev,
            mascarado: f.mascarado,
            tipo: p.tipo,
            nome: p.nome.clone(),
            fantasia: p.fantasia.clone(),
            documento: p.documento.clone(),
            nascimento: p.nascimento.clone(),
            estagio: p.estagio,
            origem: p.origem.clone(),
            responsavel_id: p.responsavel_id,
            responsavel_nome: f.responsavel_nome.clone(),
            observacao: p.observacao.clone(),
            contatos: f
                .contatos
                .iter()
                .map(|c| Contato {
                    id: Some(c.id),
                    tipo: c.tipo,
                    valor: c.valor.clone(),
                    rotulo: c.rotulo.clone(),
                    principal: c.principal,
                })
                .collect(),
            enderecos: f.enderecos.clone(),
            tags: f.tags.clone(),
            vinculos,
            campos: f.campos.clone(),
            campos_gravados: f
                .campos
                .iter()
                .map(|c| (c.chave.clone(), c.valor.clone()))
                .collect(),
        }
    }

    /// Muda o valor do campo customizado `chave`.
    pub(crate) fn mudar_campo(&mut self, chave: &str, valor: String) {
        if let Some(c) = self.campos.iter_mut().find(|c| c.chave == chave) {
            c.valor = valor;
        }
    }

    /// Os campos customizados que mudaram (o servidor mantem o que nao vem). O oculto nunca vai: o valor nao chegou.
    pub(crate) fn campos_mudados(&self) -> BTreeMap<String, String> {
        self.campos
            .iter()
            .filter(|c| !c.oculto)
            .filter(|c| self.campos_gravados.get(&c.chave) != Some(&c.valor))
            .map(|c| (c.chave.clone(), c.valor.clone()))
            .collect()
    }

    /// O pedido para a API. As listas vao inteiras e na ordem da tela, linha vazia inclusive: o servidor aponta o
    /// erro pela posicao (`contatos.2.valor`), e a posicao tem de ser a da linha que a pessoa ve.
    pub(crate) fn entrada(&self, ignorar_parecidas: bool) -> PessoaEntrada {
        let vinculos = if self.tipo == TipoPessoa::Fisica {
            self.vinculos
                .iter()
                .map(|v| VinculoEntrada {
                    empresa_id: v.empresa_id,
                    cargo: v.cargo.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };
        PessoaEntrada {
            tipo: self.tipo,
            nome: self.nome.clone(),
            fantasia: self.fantasia.clone(),
            documento: self.documento.clone(),
            nascimento: self.nascimento.clone(),
            estagio: self.estagio,
            origem: self.origem.clone(),
            responsavel_id: self.responsavel_id,
            observacao: self.observacao.clone(),
            contatos: self.contatos.clone(),
            enderecos: self.enderecos.clone(),
            tags: self.tags.clone(),
            vinculos,
            campos: self.campos_mudados(),
            rev: self.rev,
            ignorar_parecidas,
            // so' a ficha nova leva chave
            chave_pedido: String::new(),
        }
    }

    /// Pode salvar quando ha' nome.
    pub(crate) fn pode_salvar(&self) -> bool {
        !self.nome.trim().is_empty()
    }

    /// Usa o que a consulta do CNPJ achou, so' nos campos vazios: razao social, fantasia e o endereco (na linha do
    /// mesmo CEP ou numa linha vazia; sem nenhuma das duas, numa linha nova). Devolve quantos campos mudaram.
    pub(crate) fn usar_empresa(&mut self, e: &EmpresaConsultada) -> usize {
        let mut n =
            encher(&mut self.nome, &e.razao_social) + encher(&mut self.fantasia, &e.fantasia);
        let en = &e.endereco;
        if en.cidade.is_empty() && en.logradouro.is_empty() {
            return n;
        }
        let linha = self
            .enderecos
            .iter()
            .position(|x| so_digitos(&x.cep) == en.cep)
            .or_else(|| self.enderecos.iter().position(endereco_vazio));
        match linha {
            Some(i) => n += usar_endereco(&mut self.enderecos[i], en),
            None => {
                let mut novo = Endereco {
                    principal: self.enderecos.is_empty(),
                    ..Endereco::default()
                };
                n += usar_endereco(&mut novo, en);
                self.enderecos.push(novo);
            }
        }
        n
    }

    /// A etiqueta digitada entra minuscula, com espacos simples, sem repetir. `false` = nao entrou.
    pub(crate) fn adicionar_tag(&mut self, texto: &str) -> bool {
        let tag = texto
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let tag = compor(&tag);
        if tag.is_empty() || self.tags.contains(&tag) {
            return false;
        }
        self.tags.push(tag);
        true
    }

    /// Marca o contato `i` como o principal do tipo dele (e so' ele).
    pub(crate) fn principal_contato(&mut self, i: usize) {
        let Some(tipo) = self.contatos.get(i).map(|c| c.tipo) else {
            return;
        };
        for (j, c) in self.contatos.iter_mut().enumerate() {
            if c.tipo == tipo {
                c.principal = j == i;
            }
        }
    }

    /// Marca o endereco `i` como o principal.
    pub(crate) fn principal_endereco(&mut self, i: usize) {
        if i >= self.enderecos.len() {
            return;
        }
        for (j, e) in self.enderecos.iter_mut().enumerate() {
            e.principal = j == i;
        }
    }

    /// Um contato novo, vazio. O tipo e' o que ainda falta: sem telefone, telefone; com telefone, e-mail.
    pub(crate) fn novo_contato(&mut self) {
        let tem_fone = self.contatos.iter().any(|c| c.tipo.e_telefone());
        self.contatos.push(Contato {
            id: None,
            tipo: if tem_fone {
                TipoContato::Email
            } else {
                TipoContato::Telefone
            },
            valor: String::new(),
            rotulo: String::new(),
            principal: false,
        });
    }

    /// Vincula a empresa; a propria ficha e empresa ja' vinculada nao entram. `false` = nao entrou.
    pub(crate) fn vincular(&mut self, empresa: &PessoaResumo) -> bool {
        if empresa.id == self.id
            || empresa.tipo != TipoPessoa::Juridica
            || self.vinculos.iter().any(|v| v.empresa_id == empresa.id)
        {
            return false;
        }
        self.vinculos.push(LinhaVinculo {
            empresa_id: empresa.id,
            nome: empresa.nome.clone(),
            cargo: String::new(),
        });
        true
    }

    /// Quantos vinculos saem ao salvar porque a ficha virou empresa.
    pub(crate) fn vinculos_que_saem(&self) -> usize {
        if self.tipo == TipoPessoa::Juridica {
            self.vinculos.len()
        } else {
            0
        }
    }

    /// O valor do contato `i` so' se le: veio mascarado e e' um telefone ou e-mail ja' gravado.
    pub(crate) fn contato_travado(&self, i: usize) -> bool {
        self.mascarado
            && self.contatos.get(i).is_some_and(|c| {
                c.id.is_some() && (c.tipo.e_telefone() || c.tipo == TipoContato::Email)
            })
    }
}

/// O que mudou numa ficha e ainda nao foi salvo.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RascunhoEdicao {
    /// A ficha como estava quando a edicao comecou.
    pub(crate) original: Edicao,
    /// Como esta agora.
    pub(crate) atual: Edicao,
}

impl RascunhoEdicao {
    pub(crate) fn novo(e: Edicao) -> Self {
        Self {
            original: e.clone(),
            atual: e,
        }
    }

    /// Mudou alguma coisa que vai para o servidor.
    pub(crate) fn mudou(&self) -> bool {
        self.atual.entrada(false) != self.original.entrada(false)
    }

    /// As mudancas desta pessoa por cima da ficha de agora (`nova`), que outra pessoa gravou no meio. O que so' um dos
    /// dois mudou fica como ele deixou; onde os dois mudaram a mesma coisa fica o desta pessoa, e o nome do campo volta
    /// na lista para ela conferir. Se o que ela mudou ja' esta' gravado (a resposta se perdeu), nao sobra nada a salvar e
    /// a lista vem vazia.
    pub(crate) fn sobre(&self, nova: Edicao) -> (Self, Vec<String>) {
        let (antes, meu) = (&self.original, &self.atual);
        let mut fica = nova.clone();
        let mut dos_dois: Vec<String> = Vec::new();
        // os nomes com que a tela mostra os campos
        let pj = meu.tipo == TipoPessoa::Juridica;
        // o servidor arruma o que grava (espacos, pontuacao): `$mesmo` compara o digitado com o arrumado
        macro_rules! simples {
            ($($campo:ident, $mesmo:expr, $nome:expr;)*) => {$(
                if meu.$campo != antes.$campo && !$mesmo(&meu.$campo, &nova.$campo) {
                    if nova.$campo != antes.$campo {
                        dos_dois.push($nome.to_string());
                    }
                    fica.$campo = meu.$campo.clone();
                }
            )*};
        }
        simples! {
            tipo, PartialEq::eq, t("campo.tipo");
            nome, mesmo_texto, if pj { t("edicao.razao_social") } else { t("novo.nome") };
            fantasia, mesmo_texto, if pj { t("edicao.fantasia") } else { t("edicao.apelido") };
            documento, mesmo_documento, if pj { t("ficha.cnpj") } else { t("ficha.cpf") };
            nascimento, PartialEq::eq, if pj { t("ficha.fundacao") } else { t("ficha.nascimento") };
            estagio, PartialEq::eq, t("campo.estagio");
            origem, mesmo_texto, t("campo.origem");
            responsavel_id, PartialEq::eq, t("campo.responsavel_id");
            observacao, mesma_observacao, t("campo.observacao");
        }
        if fica.responsavel_id == meu.responsavel_id {
            fica.responsavel_nome = meu.responsavel_nome.clone();
        }
        juntar(&antes.tags, &meu.tags, &mut fica.tags, |a, b| a == b);
        if juntar_contatos(antes, meu, &mut fica, &mut dos_dois) {
            dos_dois.push(t("campo.contatos").to_string());
        }
        if juntar_enderecos(antes, meu, &mut fica) {
            dos_dois.push(t("campo.enderecos").to_string());
        }
        if juntar_vinculos(antes, meu, &mut fica) {
            dos_dois.push(t("campo.vinculos").to_string());
        }
        for (chave, valor) in meu.campos_mudados() {
            match nova.campos.iter().find(|c| c.chave == chave) {
                Some(n) if mesmo_valor(n.tipo, &n.valor, &valor) => (),
                Some(n) => {
                    if Some(&n.valor) != meu.campos_gravados.get(&chave) {
                        dos_dois.push(n.rotulo.clone());
                    }
                    fica.mudar_campo(&chave, valor);
                }
                // o campo saiu da ficha: o que se digitou nele nao tem onde ficar
                None => dos_dois.extend(
                    meu.campos
                        .iter()
                        .filter(|c| c.chave == chave)
                        .map(|c| c.rotulo.clone()),
                ),
            }
        }
        let fica = Self {
            original: nova,
            atual: fica,
        };
        (fica, dos_dois)
    }

    /// O que a pessoa mudou ja' esta' na ficha de agora.
    fn ja_gravado(&self, nova: Edicao) -> bool {
        let (fica, dos_dois) = self.sobre(nova);
        !fica.mudou() && dos_dois.is_empty()
    }
}

/// Leva para `fica` o que `meu` pos e tirou em relacao a `antes`.
fn juntar<T: Clone>(antes: &[T], meu: &[T], fica: &mut Vec<T>, mesmo: impl Fn(&T, &T) -> bool) {
    let tem = |lista: &[T], x: &T| lista.iter().any(|y| mesmo(x, y));
    fica.retain(|x| !tem(antes, x) || tem(meu, x));
    for x in meu {
        if !tem(antes, x) && !tem(fica, x) {
            fica.push(x.clone());
        }
    }
}

/// Os contatos: o que ja' existia tem numero, e cada parte dele se junta por si (mudar o rotulo nao traz de volta o
/// numero antigo). O nome do tipo entra em `dos_dois` quando os dois mudaram a mesma parte; `true` = um tirou o contato
/// em que o outro mexeu.
fn juntar_contatos(
    antes: &Edicao,
    meu: &Edicao,
    fica: &mut Edicao,
    dos_dois: &mut Vec<String>,
) -> bool {
    let mut um_tirou = false;
    for era in &antes.contatos {
        let meu = meu.contatos.iter().find(|c| c.id == era.id);
        let dele = fica.contatos.iter().position(|c| c.id == era.id);
        match (meu, dele) {
            (None, None) => (),
            (None, Some(i)) => {
                let n = fica.contatos.remove(i);
                um_tirou |= (n.tipo, &n.valor, &n.rotulo) != (era.tipo, &era.valor, &era.rotulo);
            }
            (Some(c), None) => {
                let mexi = (c.tipo, &c.valor, &c.rotulo) != (era.tipo, &era.valor, &era.rotulo);
                um_tirou |= mexi || (c.principal && !era.principal);
                if mexi {
                    fica.contatos.push(Contato {
                        id: None,
                        ..c.clone()
                    });
                }
            }
            (Some(c), Some(i)) => {
                let n = &mut fica.contatos[i];
                let mut os_dois = false;
                if (c.tipo, &c.valor) != (era.tipo, &era.valor) && !mesmo_contato(c, n) {
                    os_dois |= (n.tipo, &n.valor) != (era.tipo, &era.valor);
                    (n.tipo, n.valor) = (c.tipo, c.valor.clone());
                }
                if c.rotulo != era.rotulo && !mesmo_texto(&c.rotulo, &n.rotulo) {
                    os_dois |= n.rotulo != era.rotulo;
                    n.rotulo = c.rotulo.clone();
                }
                if os_dois {
                    dos_dois.push(nome_do_contato(c.tipo).to_string());
                }
            }
        }
    }
    for c in meu.contatos.iter().filter(|c| c.id.is_none()) {
        if !fica.contatos.iter().any(|n| mesmo_contato(n, c)) {
            fica.contatos.push(c.clone());
        }
    }
    // um principal por tipo: vale o que esta pessoa marcou
    for c in meu.contatos.iter().filter(|c| c.principal) {
        if antes.contatos.iter().any(|a| a.id == c.id && a.principal) {
            continue;
        }
        let i = (fica
            .contatos
            .iter()
            .position(|n| n.id.is_some() && n.id == c.id))
        .or_else(|| fica.contatos.iter().position(|n| mesmo_contato(n, c)));
        if let Some(i) = i {
            fica.principal_contato(i);
        }
    }
    um_tirou
}

/// Qual endereco de `antes` cada um da `lista` era (indices). Endereco nao tem numero: o igual e' o mesmo; o que saiu e o
/// novo que esta' no lugar dele e' uma correcao do texto. Novo no fim da lista nao era nenhum.
fn que_endereco_era(antes: &[Endereco], lista: &[Endereco]) -> Vec<(usize, usize)> {
    let onde = |l: &[Endereco], x: &Endereco| l.iter().position(|y| mesmo_endereco(x, y));
    let mut pares: Vec<(usize, usize)> = (antes.iter().enumerate())
        .filter_map(|(i, a)| onde(lista, a).map(|j| (i, j)))
        .collect();
    let (mut i, mut j) = (0, 0);
    while let (Some(a), Some(x)) = (antes.get(i), lista.get(j)) {
        let (ficou, ja_havia) = (onde(lista, a).is_some(), onde(antes, x).is_some());
        if !ficou && !ja_havia {
            pares.push((i, j));
        }
        // so' um dos dois saiu do lugar: o outro espera o seu par
        i += usize::from(ja_havia || !ficou);
        j += usize::from(ficou || !ja_havia);
    }
    pares
}

/// Como [`que_endereco_era`], na lista que o servidor devolve com o principal na frente: ali o lugar nao diz nada. Alem
/// do igual, so' casa o que parece correcao: o unico mudado na mesma rua ou no mesmo CEP. Na duvida nao casa.
fn o_que_o_outro_fez(antes: &[Endereco], nova: &[Endereco]) -> Vec<(usize, usize)> {
    let tem = |lista: &[Endereco], x: &Endereco| lista.iter().any(|y| mesmo_endereco(x, y));
    let perto = |a: &Endereco, b: &Endereco| {
        let cep = so_digitos(&a.cep);
        (!cep.is_empty() && cep == so_digitos(&b.cep))
            || (!a.logradouro.trim().is_empty() && mesmo_texto(&a.logradouro, &b.logradouro))
    };
    let mut pares = Vec::new();
    for (i, a) in antes.iter().enumerate() {
        if let Some(j) = nova.iter().position(|n| mesmo_endereco(n, a)) {
            pares.push((i, j));
            continue;
        }
        let mut dele = (nova.iter().enumerate()).filter(|(_, n)| !tem(antes, n) && perto(a, n));
        if let (Some((j, n)), None) = (dele.next(), dele.next()) {
            let disputam = antes.iter().filter(|o| !tem(nova, o) && perto(o, n));
            if disputam.count() == 1 {
                pares.push((i, j));
            }
        }
    }
    pares
}

/// Os enderecos nao tem numero: cada um se reconhece pelo que diz. `true` = os dois mexeram no mesmo.
fn juntar_enderecos(antes: &Edicao, meu: &Edicao, fica: &mut Edicao) -> bool {
    let (antes, meu, nova) = (&antes.enderecos, &meu.enderecos, fica.enderecos.clone());
    let tem = |lista: &[Endereco], x: &Endereco| lista.iter().any(|y| mesmo_endereco(x, y));
    // um endereco que nem estava la' nem e' meu: o outro pos, ou e' o que ele fez do que estava la'
    let dele = nova.iter().any(|n| !tem(antes, n) && !tem(meu, n));
    let sumiu = antes.iter().any(|e| !tem(meu, e) && !tem(&nova, e));
    juntar(antes, meu, &mut fica.enderecos, mesmo_endereco);
    let mut os_dois = sumiu && (dele || fica.enderecos.len() > nova.len());

    // o principal: quem corrigiu o texto dele nao escolheu outro
    let era_o_principal = antes.iter().position(|a| a.principal);
    let meus = que_endereco_era(antes, meu);
    let os_dele = o_que_o_outro_fez(antes, &nova);
    let escolha = |lista: &[Endereco], pares: &[(usize, usize)]| {
        let j = lista.iter().position(|e| e.principal)?;
        let era = pares.iter().find(|p| p.1 == j).map(|p| p.0);
        (era.is_none() || era != era_o_principal).then_some((lista[j].clone(), era))
    };
    let meu_principal = meu.iter().find(|e| e.principal).cloned();
    let fica_este = match (escolha(meu, &meus), escolha(&nova, &os_dele)) {
        (None, None) => meu_principal
            .filter(|e| tem(&fica.enderecos, e))
            .map(|e| (e, None)),
        (Some(minha), None) => {
            // o principal dele tem outro texto: parece a correcao do que ja' era, mas pode ser um endereco que ele escolheu
            os_dois |= nova
                .iter()
                .any(|e| e.principal && !tem(antes, e) && !mesmo_endereco(e, &minha.0));
            Some(minha)
        }
        // cada um escolheu o seu: fica o desta pessoa, com o aviso
        (Some((e, era)), Some((d, era_dele))) => {
            let o_mesmo = mesmo_endereco(&e, &d) || (era.is_some() && era == era_dele);
            os_dois |= era_o_principal.is_some() && !o_mesmo;
            Some((e, era))
        }
        // so' o outro escolheu: vale a dele. Saiu, ou mudou de texto, com o que esta pessoa fez: nao se adivinha qual e'
        (None, Some((d, _))) => {
            os_dois |= (meu_principal.iter()).any(|e| !tem(antes, e));
            if tem(&fica.enderecos, &d) {
                Some((d, None))
            } else {
                os_dois = true;
                meu_principal.map(|e| (e, None))
            }
        }
    };
    if let Some((e, era)) = fica_este {
        let onde = |x: &Endereco| fica.enderecos.iter().position(|n| mesmo_endereco(n, x));
        let i = onde(&e).or_else(|| {
            // o que esta pessoa escolheu tem outro texto agora: parece correcao do outro, e quem confere e' ela
            os_dois = true;
            let j = os_dele.iter().find(|p| Some(p.0) == era)?.1;
            onde(&nova[j])
        });
        if let Some(i) = i {
            fica.principal_endereco(i);
        }
    }
    os_dois
}

/// Um vinculo por empresa: o cargo mudado volta para a mesma. `true` = os dois mexeram no mesmo.
fn juntar_vinculos(antes: &Edicao, meu: &Edicao, fica: &mut Edicao) -> bool {
    // esta pessoa tirou o vinculo em que o outro mudou o cargo
    let mut os_dois = antes.vinculos.iter().any(|a| {
        let e_este = |v: &&LinhaVinculo| v.empresa_id == a.empresa_id;
        !meu.vinculos.iter().any(|v| e_este(&v))
            && (fica.vinculos.iter().find(e_este)).is_some_and(|n| n.cargo != a.cargo)
    });
    juntar(
        &antes.vinculos,
        &meu.vinculos,
        &mut fica.vinculos,
        |a, b| a.empresa_id == b.empresa_id,
    );
    for v in &meu.vinculos {
        let era = antes.vinculos.iter().find(|a| a.empresa_id == v.empresa_id);
        if era.is_some_and(|a| a.cargo == v.cargo) {
            continue;
        }
        match fica
            .vinculos
            .iter_mut()
            .find(|n| n.empresa_id == v.empresa_id)
        {
            Some(n) if mesmo_texto(&n.cargo, &v.cargo) => (),
            Some(n) => {
                os_dois |= era.is_none_or(|a| a.cargo != n.cargo);
                n.cargo = v.cargo.clone();
            }
            // o outro tirou o vinculo em que esta pessoa mudou o cargo
            None => {
                os_dois = true;
                fica.vinculos.push(v.clone());
            }
        }
    }
    os_dois
}

/// O mesmo texto de uma linha: o servidor tira os espacos que sobram.
fn mesmo_texto(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

fn mesma_observacao(a: &str, b: &str) -> bool {
    a.trim() == b.trim()
}

/// O mesmo CPF ou CNPJ (que tem letra), com ou sem a pontuacao.
fn mesmo_documento(a: &str, b: &str) -> bool {
    let limpo = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect()
    };
    limpo(a) == limpo(b)
}

/// O mesmo valor de campo customizado: "R$ 1.500" digitado na moeda volta "1.500,00". So' numero e moeda se comparam pelo
/// valor (no texto, "007" e "7" sao dois), com a leitura do servidor: o que ele recusa nao e' igual a nada.
fn mesmo_valor(tipo: TipoCampo, a: &str, b: &str) -> bool {
    let pelo_valor = || match tipo {
        TipoCampo::Numero => matches!((ler_numero(a), ler_numero(b)), (Ok(x), Ok(y)) if x == y),
        TipoCampo::Moeda => ler_moeda(a).is_some_and(|x| ler_moeda(b) == Some(x)),
        _ => false,
    };
    mesmo_texto(a, b) || pelo_valor()
}

/// O mesmo telefone ou e-mail, com ou sem a mascara que o servidor poe.
fn mesmo_contato(a: &Contato, b: &Contato) -> bool {
    if a.tipo != b.tipo {
        return false;
    }
    if a.tipo.e_telefone() {
        so_digitos(&a.valor) == so_digitos(&b.valor)
    } else {
        a.valor.trim().eq_ignore_ascii_case(b.valor.trim())
    }
}

/// O mesmo endereco: o servidor grava o CEP so' com digitos, a UF em maiuscula e os textos sem espaco sobrando.
fn mesmo_endereco(a: &Endereco, b: &Endereco) -> bool {
    let limpo = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    so_digitos(&a.cep) == so_digitos(&b.cep)
        && a.uf.trim().eq_ignore_ascii_case(b.uf.trim())
        && [
            (&a.rotulo, &b.rotulo),
            (&a.logradouro, &b.logradouro),
            (&a.numero, &b.numero),
            (&a.complemento, &b.complemento),
            (&a.bairro, &b.bairro),
            (&a.cidade, &b.cidade),
        ]
        .into_iter()
        .all(|(x, y)| limpo(x) == limpo(y))
}

/// Os rascunhos de edicao, por ficha.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Rascunhos(pub(crate) BTreeMap<i64, RascunhoEdicao>);

/// As etiquetas para sugerir: as em uso que a ficha ainda nao tem, que contem o digitado, no maximo 8.
pub(crate) fn sugestoes(todas: &[Etiqueta], ed: &Edicao, digitado: &str) -> Vec<String> {
    let d = dobrar(digitado.trim());
    todas
        .iter()
        .filter(|e| !ed.tags.contains(&e.nome) && dobrar(&e.nome).contains(&d))
        .take(8)
        .map(|e| e.nome.clone())
        .collect()
}

/// As empresas achadas que ainda podem entrar como vinculo.
pub(crate) fn empresas_para_vincular(achadas: &[PessoaResumo], ed: &Edicao) -> Vec<PessoaResumo> {
    achadas
        .iter()
        .filter(|p| {
            p.id != ed.id
                && p.tipo == TipoPessoa::Juridica
                && !ed.vinculos.iter().any(|v| v.empresa_id == p.id)
        })
        .cloned()
        .collect()
}

/// As opcoes do responsavel: os usuarios ativos e, se o gravado saiu, ele tambem (senao a tela trocaria o
/// responsavel sem a pessoa pedir).
pub(crate) fn opcoes_de_responsavel(ativos: &[Responsavel], ed: &Edicao) -> Vec<(i64, String)> {
    let mut v: Vec<(i64, String)> = ativos.iter().map(|r| (r.id, r.nome.clone())).collect();
    if let Some(id) = ed.responsavel_id {
        if !ativos.iter().any(|r| r.id == id) {
            let nome = if ed.responsavel_nome.is_empty() {
                format!("#{id}")
            } else {
                ed.responsavel_nome.clone()
            };
            v.insert(
                0,
                (id, t("edicao.responsavel_inativo").replace("{nome}", &nome)),
            );
        }
    }
    v
}

fn so_digitos(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

/// Poe `valor` no campo se o campo esta vazio; 1 = mudou.
fn encher(campo: &mut String, valor: &str) -> usize {
    if campo.trim().is_empty() && !valor.trim().is_empty() {
        *campo = valor.trim().to_string();
        1
    } else {
        0
    }
}

fn endereco_vazio(e: &Endereco) -> bool {
    [
        &e.cep,
        &e.logradouro,
        &e.numero,
        &e.complemento,
        &e.bairro,
        &e.cidade,
        &e.uf,
    ]
    .iter()
    .all(|c| c.trim().is_empty())
}

/// A linha em que se pediu a busca do CEP, no lugar `i` de agora (`None` = saiu). Enquanto a resposta vinha, ela pode ter
/// mudado de CEP.
fn linha_do_cep<'a>(
    linhas: &'a mut [Endereco],
    i: Option<usize>,
    cep: &str,
) -> Option<&'a mut Endereco> {
    linhas
        .get_mut(i?)
        .filter(|e| so_digitos(&e.cep) == so_digitos(cep))
}

/// Usa o endereco que a consulta achou, so' nos campos vazios da linha. Devolve quantos campos mudaram.
pub(crate) fn usar_endereco(linha: &mut Endereco, e: &EnderecoConsultado) -> usize {
    let cep = if e.cep.len() == 8 && e.cep.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}", &e.cep[..5], &e.cep[5..])
    } else {
        e.cep.clone()
    };
    encher(&mut linha.cep, &cep)
        + encher(&mut linha.logradouro, &e.logradouro)
        + encher(&mut linha.numero, &e.numero)
        + encher(&mut linha.complemento, &e.complemento)
        + encher(&mut linha.bairro, &e.bairro)
        + encher(&mut linha.cidade, &e.cidade)
        + encher(&mut linha.uf, &e.uf)
}

/// As origens oferecidas: as conhecidas e, se a gravada for outra, ela tambem.
pub(crate) fn opcoes_de_origem(origem: &str) -> Vec<String> {
    let mut v: Vec<String> = ORIGENS.iter().map(|o| o.to_string()).collect();
    if !origem.is_empty() && !ORIGENS.contains(&origem) {
        v.insert(0, origem.to_string());
    }
    v
}

/// Muda o rascunho da ficha `id`; sem rascunho ainda, ele nasce da ficha carregada.
fn mexer(mut rascunhos: Signal<Rascunhos>, base: Signal<Edicao>, f: impl FnOnce(&mut Edicao)) {
    let id = base.peek().id;
    let mut w = rascunhos.write();
    let r =
        w.0.entry(id)
            .or_insert_with(|| RascunhoEdicao::novo(base.peek().clone()));
    f(&mut r.atual);
}

#[component]
pub(crate) fn Editar(id: i64) -> Element {
    // o servidor recusaria a gravacao; a tela nem oferece o formulario a quem nao pode
    if !use_eu().perfil.pode(Permissao::PessoaEscrever) {
        return rsx! {
            div { class: "cartao estreito", style: "margin-top:24px", id: "sem-permissao",
                h2 { {t("edicao.sem_permissao")} }
                Link { class: "botao cheio", to: Rota::Ficha { id }, {t("edicao.voltar_ficha")} }
            }
        };
    }
    // como na ficha: so' dentro de uma lista a chave troca o componente
    rsx! {
        for id in [id] {
            EditarDe { key: "{id}", id }
        }
    }
}

#[component]
fn EditarDe(id: i64) -> Element {
    let api = use_api();
    let mut ficha =
        use_resource(move || async move { api.ler::<DadosFicha>(&format!("/pessoas/{id}")).await });
    let recarregar = move |_: ()| ficha.restart();
    let estado = ficha.read().clone();
    match estado {
        None => {
            rsx! { div { class: "cartao suave", style: "margin-top:8px", {t("geral.carregando")} } }
        }
        Some(Err(e)) if e.status == 404 => rsx! {
            div { class: "cartao estreito", style: "margin-top:24px", id: "ficha-nao-existe",
                h2 { {t("ficha.nao_existe")} }
                Link { class: "botao cheio", to: Rota::Pessoas {}, {t("casca.pessoas")} }
            }
        },
        Some(Err(e)) => rsx! {
            div { class: "cartao", style: "margin-top:8px",
                Falha { erro: e }
                button { class: "botao", onclick: move |_| ficha.restart(), {t("geral.tentar_de_novo")} }
            }
        },
        // a revisao na chave: recarregar depois de um conflito monta o formulario de novo sobre a ficha nova
        Some(Ok(f)) => rsx! {
            for f in [f] {
                Formulario { key: "{f.pessoa.rev}", f, recarregar }
            }
        },
    }
}

#[component]
fn Formulario(f: DadosFicha, recarregar: Callback<()>) -> Element {
    let api = use_api();
    let navegador = use_navigator();
    let catalogo = use_context::<Signal<Catalogo>>();
    let rascunhos = use_context::<Signal<Rascunhos>>();
    let base = use_signal(|| Edicao::da_ficha(&f));
    // o nome de cada linha de endereco (endereco nao tem numero) e o proximo: removida uma, a busca de CEP da outra segue
    let mut chaves: ChavesDasLinhas = use_hook(|| CopyValue::new((Vec::new(), 0)));
    let id = f.pessoa.id;
    let mut enviando = use_signal(|| false);
    let mut erro = use_signal(|| None::<ErroApi>);
    crate::folha::use_foco_no_erro("edicao", erro);
    let mut descartando = use_signal(|| false);
    // a ficha mudou no servidor e o que esta pessoa tinha mudado ja' esta' la' (a resposta do Salvar se perdeu)
    let ja_gravado = use_hook(|| {
        let agora = base.peek().clone();
        let feito = rascunhos
            .peek()
            .0
            .get(&id)
            .is_some_and(|r| r.mudou() && r.original.rev != agora.rev && r.ja_gravado(agora));
        if feito {
            let mut w = rascunhos;
            w.write().0.remove(&id);
        }
        feito
    });
    // os campos que os dois mudaram, depois de trazer as mudancas para a ficha de agora
    let mut dos_dois = use_signal(|| None::<Vec<String>>);
    // o rascunho que ja' existia quando a tela abriu (a pessoa saiu no meio e voltou)
    let veio_de_antes = use_hook(|| {
        rascunhos
            .peek()
            .0
            .get(&id)
            .is_some_and(RascunhoEdicao::mudou)
    });

    let responsaveis = use_resource(move || async move {
        api.ler::<Vec<Responsavel>>("/responsaveis")
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });
    let etiquetas = use_resource(move || async move {
        api.ler::<Vec<Etiqueta>>("/etiquetas")
            .await
            .map_err(|e| api.faltou(e))
            .unwrap_or_default()
    });
    // a consulta de CNPJ e CEP: so' aparece ligada (e nunca para quem ve o documento mascarado)
    let estado_consulta = use_resource(move || async move {
        api.ler::<EstadoConsulta>("/consulta")
            .await
            .map_err(|e| api.faltou(e))
            .is_ok_and(|e| e.ativa)
    });

    let r = rascunhos
        .read()
        .0
        .get(&id)
        .cloned()
        .unwrap_or_else(|| RascunhoEdicao::novo(base()));
    let ed = r.atual.clone();
    // a ficha mudou no servidor depois que o rascunho comecou: salvar daria conflito
    let desatualizado = r.original.rev != f.pessoa.rev;

    let sair = move || {
        let mut w = rascunhos;
        w.write().0.remove(&id);
        navegador.replace(Rota::Ficha { id });
    };

    let salvar = move |ignorar: bool| async move {
        if enviando() {
            return;
        }
        let Some(r) = rascunhos.peek().0.get(&id).cloned() else {
            navegador.replace(Rota::Ficha { id });
            return;
        };
        if !r.atual.pode_salvar() {
            return;
        }
        enviando.set(true);
        erro.set(None);
        if let Err(e) = crate::datas::conferir(&["ed-dados", "ed-campos"]).await {
            erro.set(Some(e));
            enviando.set(false);
            return;
        }
        let enviado = r.clone();
        let gravou = move |_: &Gravado| {
            // a tela pode ja' ter saido: o rascunho gravado sai mesmo assim
            let mut w = rascunhos;
            if w.peek().0.get(&id) == Some(&enviado) {
                w.write().0.remove(&id);
            }
        };
        match api
            .enviar_e::<Gravado, _>(
                Metodo::Put,
                &format!("/pessoas/{id}"),
                &r.atual.entrada(ignorar),
                gravou,
            )
            .await
        {
            Ok(_) => {
                let mut w = rascunhos;
                w.write().0.remove(&id);
                navegador.replace(Rota::Ficha { id });
            }
            Err(e) => erro.set(Some(e)),
        }
        enviando.set(false);
    };

    let e = erro();
    let do_campo = |campo: &str| -> Option<String> {
        e.as_ref()
            .and_then(|e| e.do_campo(campo))
            .map(str::to_string)
    };
    let chaves_das_linhas = {
        let mut c = chaves.write();
        while c.0.len() < ed.enderecos.len() {
            let nova = c.1;
            c.0.push(nova);
            c.1 += 1;
        }
        c.0.truncate(ed.enderecos.len());
        c.0.clone()
    };
    let conflito = e.as_ref().is_some_and(|e| e.codigo == "geral.conflito");
    let talvez_gravado = e.as_ref().is_some_and(|e| e.talvez_gravado);
    let duplicidade = e.as_ref().filter(|e| !e.parecidas.is_empty()).cloned();
    let geral = e
        .clone()
        .filter(|e| e.codigo != "geral.conflito" && e.parecidas.is_empty())
        .map(|e| {
            // o que nao tem caixa na tela se diz aqui embaixo
            e.sem_caixa_com(
                &[
                    "nome",
                    "fantasia",
                    "documento",
                    "nascimento",
                    "estagio",
                    "origem",
                    "responsavel_id",
                    "observacao",
                    "tags",
                    "contatos.*",
                    "enderecos.*.bairro",
                    "enderecos.*.cep",
                    "enderecos.*.cidade",
                    "enderecos.*.complemento",
                    "enderecos.*.logradouro",
                    "enderecos.*.numero",
                    "enderecos.*.rotulo",
                    "enderecos.*.uf",
                    "vinculos.*",
                ],
                &ed.campos,
            )
            .unwrap_or(e)
        });
    let pj = ed.tipo == TipoPessoa::Juridica;
    let opcoes_resp = opcoes_de_responsavel(&responsaveis.read().clone().unwrap_or_default(), &ed);
    let todas_etiquetas = etiquetas.read().clone().unwrap_or_default();
    let mudou = r.mudou();
    let r_velho = r.clone();
    let cat = catalogo();
    let consulta = estado_consulta.read().unwrap_or(false) && !ed.mascarado;

    rsx! {
        div { class: "cabeca",
            h1 { {t("edicao.titulo")} }
        }
        // depois de trazer as mudancas, o aviso de baixo ja' diz tudo
        if veio_de_antes && dos_dois().is_none() {
            div { class: "aviso", id: "rascunho-restaurado",
                span { {t("edicao.continuando")} }
            }
        }
        if desatualizado {
            div { class: "aviso", id: "rascunho-velho",
                div {
                    p { style: "margin:0 0 8px", {t("edicao.desatualizado")} }
                    div { class: "acoes",
                        button { r#type: "button", class: "botao cheio pequeno", id: "trazer-mudancas",
                            onclick: move |_| {
                                let mut w = rascunhos;
                                let (novo, nomes) = r_velho.sobre(base.peek().clone());
                                w.write().0.insert(id, novo);
                                dos_dois.set(Some(nomes));
                                erro.set(None);
                            },
                            {t("edicao.trazer")}
                        }
                        button { r#type: "button", class: "botao pequeno", id: "descartar-velho", onclick: move |_| descartando.set(true), {t("edicao.descartar")} }
                    }
                }
            }
        }
        if ja_gravado {
            div { class: "aviso ok", id: "ja-gravado", role: "status", {t("edicao.ja_gravado")} }
        }
        if let Some(nomes) = dos_dois() {
            div { class: "aviso", id: "mudancas-trazidas", role: "status",
                if nomes.is_empty() {
                    {t("edicao.trazidas")}
                } else {
                    {t("edicao.trazidas_dos_dois").replace("{campos}", &nomes.join(", "))}
                }
            }
        }
        form {
            id: "edicao",
            class: "grade g2",
            onsubmit: move |ev: FormEvent| async move {
                ev.prevent_default();
                salvar(false).await;
            },
            div { class: "grade",
                // ---------------------------------------------------------------- dados
                div { class: "cartao", id: "ed-dados",
                    h2 { {t("edicao.dados")} }
                    div { class: "segmento", role: "group",
                        for (tipo, nome) in [(TipoPessoa::Fisica, t("novo.pessoa")), (TipoPessoa::Juridica, t("novo.empresa"))] {
                            button {
                                r#type: "button",
                                class: if ed.tipo == tipo { "ativo" } else { "" },
                                "aria-pressed": if ed.tipo == tipo { "true" } else { "false" },
                                onclick: move |_| mexer(rascunhos, base, |e| e.tipo = tipo),
                                "{nome}"
                            }
                        }
                    }
                    if ed.vinculos_que_saem() > 0 {
                        div { class: "aviso", id: "vinculos-saem",
                            span { {t("edicao.vinculos_saem").replace("{n}", &ed.vinculos_que_saem().to_string())} }
                        }
                    }
                    Campo { rotulo: if pj { t("edicao.razao_social") } else { t("novo.nome") }, erro: do_campo("nome"),
                        input { id: "ed-nome", autocomplete: "off", value: "{ed.nome}",
                            oninput: move |v| mexer(rascunhos, base, |e| e.nome = v.value()) }
                    }
                    Campo { rotulo: if pj { t("edicao.fantasia") } else { t("edicao.apelido") }, erro: do_campo("fantasia"),
                        input { id: "ed-fantasia", autocomplete: "off", value: "{ed.fantasia}",
                            oninput: move |v| mexer(rascunhos, base, |e| e.fantasia = v.value()) }
                    }
                    div { class: "lado-a-lado",
                        Campo { rotulo: if pj { t("ficha.cnpj") } else { t("ficha.cpf") }, erro: do_campo("documento"),
                            input { id: "ed-documento", autocomplete: "off", inputmode: if pj { "text" } else { "numeric" },
                                readonly: ed.mascarado, value: "{ed.documento}",
                                oninput: move |v| mexer(rascunhos, base, |e| e.documento = v.value()) }
                        }
                        Campo { rotulo: if pj { t("ficha.fundacao") } else { t("ficha.nascimento") }, erro: None,
                            if ed.mascarado {
                                input { id: "ed-nascimento", readonly: true, value: "{ed.nascimento}" }
                            } else {
                                crate::datas::CaixaData { id: "ed-nascimento", campo: "nascimento", valor: ed.nascimento.clone(),
                                    erro: do_campo("nascimento"),
                                    ao_mudar: move |v: String| mexer(rascunhos, base, |e| e.nascimento = v) }
                            }
                        }
                    }
                    if ed.mascarado {
                        p { class: "legenda", id: "ed-mascarado", {t("edicao.mascarado")} }
                    }
                    if pj && consulta {
                        BuscaCnpj { documento: ed.documento.clone(), rascunhos, base }
                    }
                    div { class: "lado-a-lado",
                        Campo { rotulo: t("campo.estagio"), erro: do_campo("estagio"),
                            select { id: "ed-estagio",
                                onchange: move |v| {
                                    if let Some(es) = Estagio::do_codigo(&v.value()) {
                                        mexer(rascunhos, base, |e| e.estagio = es);
                                    }
                                },
                                for es in Estagio::TODOS {
                                    option { value: es.codigo(), selected: ed.estagio == es, {nome_do_estagio(es)} }
                                }
                            }
                        }
                        Campo { rotulo: t("novo.origem"), erro: do_campo("origem"),
                            select { id: "ed-origem",
                                onchange: move |v| mexer(rascunhos, base, |e| e.origem = v.value()),
                                option { value: "", selected: ed.origem.is_empty(), {t("novo.origem_nao_sei")} }
                                for o in opcoes_de_origem(&ed.origem) {
                                    option { value: "{o}", selected: ed.origem == o, {nome_da_origem(&o)} }
                                }
                            }
                        }
                    }
                    Campo { rotulo: t("campo.responsavel_id"), erro: do_campo("responsavel_id"),
                        select { id: "ed-responsavel",
                            onchange: move |v| {
                                let id = v.value().parse::<i64>().ok();
                                mexer(rascunhos, base, |e| e.responsavel_id = id);
                            },
                            option { value: "", selected: ed.responsavel_id.is_none(), {t("edicao.sem_responsavel")} }
                            for (uid, nome) in opcoes_resp {
                                option { value: "{uid}", selected: ed.responsavel_id == Some(uid), "{nome}" }
                            }
                        }
                    }
                    Campo { rotulo: t("ficha.observacao"), erro: do_campo("observacao"),
                        textarea { id: "ed-observacao", rows: "3", value: "{ed.observacao}",
                            oninput: move |v| mexer(rascunhos, base, |e| e.observacao = v.value()) }
                    }
                }
                // ---------------------------------------------------------------- campos customizados
                if !ed.campos.is_empty() {
                    div { class: "cartao", id: "ed-campos",
                        h2 { {t("extra.titulo")} }
                        for c in ed.campos.iter().cloned() {
                            if c.oculto {
                                div { class: "item", key: "{c.id}",
                                    span { class: "legenda", "{c.rotulo}" }
                                    span { class: "suave", {t("extra.oculto")} }
                                }
                            } else {
                                crate::extras::EntradaExtra {
                                    key: "{c.id}",
                                    v: c.clone(),
                                    valor: c.valor.clone(),
                                    erro: do_campo(&format!("campos.{}", c.chave)),
                                    ao_mudar: move |valor: String| {
                                        let chave = c.chave.clone();
                                        mexer(rascunhos, base, move |e| e.mudar_campo(&chave, valor));
                                    },
                                }
                            }
                        }
                    }
                }
                // ---------------------------------------------------------------- etiquetas
                Etiquetas { ed: ed.clone(), todas: todas_etiquetas, rascunhos, base, erro: do_campo("tags") }
            }
            div { class: "grade",
                // ---------------------------------------------------------------- contatos
                div { class: "cartao", id: "ed-contatos",
                    h2 { {t("ficha.contatos")} }
                    if ed.contatos.is_empty() {
                        p { class: "suave", {t("ficha.sem_contatos")} }
                    }
                    for (i, c) in ed.contatos.iter().cloned().enumerate() {
                        LinhaContato { key: "{i}", i, c, travado: ed.contato_travado(i), rascunhos, base,
                            erro: do_campo(&format!("contatos.{i}.valor")).or(do_campo(&format!("contatos.{i}.rotulo"))) }
                    }
                    button { r#type: "button", class: "botao contorno", id: "ed-mais-contato",
                        onclick: move |_| mexer(rascunhos, base, Edicao::novo_contato),
                        {t("edicao.mais_contato")}
                    }
                }
                // ---------------------------------------------------------------- enderecos
                div { class: "cartao", id: "ed-enderecos",
                    h2 { {t("ficha.enderecos")} }
                    if ed.enderecos.is_empty() {
                        p { class: "suave", {t("edicao.sem_enderecos")} }
                    }
                    for (i, (en, chave)) in ed.enderecos.iter().cloned().zip(chaves_das_linhas).enumerate() {
                        LinhaEndereco { key: "{chave}", i, chave, chaves, en, rascunhos, base, consulta,
                            remover: move |i| {
                                let linhas = &mut chaves.write().0;
                                if i < linhas.len() {
                                    linhas.remove(i);
                                }
                                mexer(rascunhos, base, |e| { if i < e.enderecos.len() { e.enderecos.remove(i); } });
                            },
                            erros: CAIXAS_DO_ENDERECO.iter()
                                .filter_map(|c| Some((*c, do_campo(&format!("enderecos.{i}.{c}"))?)))
                                .collect::<Vec<_>>() }
                    }
                    button { r#type: "button", class: "botao contorno", id: "ed-mais-endereco",
                        onclick: move |_| mexer(rascunhos, base, |e| e.enderecos.push(Endereco::default())),
                        {t("edicao.mais_endereco")}
                    }
                }
                // ---------------------------------------------------------------- vinculos
                div { class: "cartao", id: "ed-vinculos",
                    h2 { if pj { {t("ficha.pessoas_da_empresa")} } else { {t("ficha.empresas")} } }
                    if pj {
                        p { class: "suave", {t("edicao.empresa_sem_vinculo")} }
                    } else {
                        for (i, v) in ed.vinculos.iter().cloned().enumerate() {
                            div { class: "linha-ed", key: "{v.empresa_id}",
                                div { class: "rotulo", "{v.nome}" }
                                Campo { rotulo: t("edicao.cargo"), erro: do_campo(&format!("vinculos.{i}.cargo")).or(do_campo(&format!("vinculos.{i}.empresa_id"))),
                                    input { class: "ed-cargo", autocomplete: "off", value: "{v.cargo}",
                                        oninput: move |x| mexer(rascunhos, base, |e| {
                                            if let Some(v) = e.vinculos.get_mut(i) { v.cargo = x.value(); }
                                        }) }
                                }
                                button { r#type: "button", class: "botao contorno ed-desvincular",
                                    onclick: move |_| mexer(rascunhos, base, |e| { if i < e.vinculos.len() { e.vinculos.remove(i); } }),
                                    {t("edicao.desvincular")}
                                }
                            }
                        }
                        BuscaEmpresa { ed: ed.clone(), rascunhos, base }
                    }
                }
            }
        }
        if conflito {
            div { class: "falha", id: "conflito", role: "alert",
                span { if talvez_gravado { {t("edicao.talvez_gravado")} } else { {t("edicao.conflito")} } }
                // o que se digitou fica: a ficha de agora abre com a escolha de trazer as mudancas ou descartar
                button { r#type: "button", class: "botao", id: "recarregar",
                    onclick: move |_| recarregar.call(()),
                    {t("edicao.recarregar")}
                }
            }
        }
        if let Some(d) = duplicidade {
            div { class: "falha", id: "duplicidade", role: "alert",
                span { "{d.mensagem}" }
                for p in d.parecidas.clone() {
                    span { class: "legenda", "{p.nome} ({cat.texto(&p.motivo)})" }
                }
                button { r#type: "button", class: "botao", id: "salvar-mesmo-assim", disabled: enviando(),
                    onclick: move |_| salvar(true), {t("novo.outra_pessoa")} }
            }
        }
        if let Some(e) = geral {
            Falha { erro: e }
        }
        div { class: "barra-salvar",
            if descartando() {
                span { class: "rotulo", {t("edicao.descartar_pergunta")} }
                button { r#type: "button", class: "botao", onclick: move |_| descartando.set(false), {t("edicao.continuar")} }
                button { r#type: "button", class: "botao perigo", id: "confirmar-descartar", onclick: move |_| sair(), {t("edicao.descartar")} }
            } else {
                button { r#type: "button", class: "botao", id: "ed-cancelar",
                    onclick: move |_| if mudou { descartando.set(true) } else { sair() },
                    {t("geral.cancelar")}
                }
                // a barra fica fora do formulario (presa ao pe' da tela): o botao chama o salvar direto
                button { r#type: "button", class: "botao cheio", id: "ed-salvar",
                    disabled: enviando() || !mudou || !ed.pode_salvar(),
                    onclick: move |_| salvar(false),
                    {t("edicao.salvar")}
                }
            }
        }
    }
}

/// "Buscar dados do CNPJ": mostra o que o servico achou e a pessoa escolhe usar (so' os campos vazios mudam). Nada
/// e' gravado ate' o Salvar.
#[component]
fn BuscaCnpj(documento: String, rascunhos: Signal<Rascunhos>, base: Signal<Edicao>) -> Element {
    let api = use_api();
    // a resposta com o documento que se perguntou: mudou na tela, ela ja' nao e' desta empresa
    let mut achado = use_signal(|| None::<(String, ConsultaCnpj)>);
    let mut erro = use_signal(|| None::<ErroApi>);
    let mut buscando = use_signal(|| false);
    let mut usados = use_signal(|| None::<usize>);
    let doc = documento.clone();
    let buscar = move |_| {
        let valor = doc.clone();
        let perguntado = doc.clone();
        async move {
            if buscando() {
                return;
            }
            buscando.set(true);
            erro.set(None);
            achado.set(None);
            usados.set(None);
            match api
                .enviar::<ConsultaCnpj, _>(
                    Metodo::Post,
                    "/consulta/cnpj",
                    &PedidoConsulta { valor },
                )
                .await
            {
                Ok(r) => achado.set(Some((perguntado, r))),
                Err(e) => erro.set(Some(e)),
            }
            buscando.set(false);
        }
    };
    let outro_documento = achado
        .read()
        .as_ref()
        .is_some_and(|(de, _)| !mesmo_documento(de, &documento));
    let resultado = achado().filter(|_| !outro_documento).map(|(_, r)| r);
    rsx! {
        div { class: "consulta-externa", id: "ed-consulta-cnpj",
            button { r#type: "button", class: "botao contorno pequeno", id: "ed-buscar-cnpj",
                disabled: buscando() || documento.trim().is_empty(),
                onclick: buscar,
                if buscando() { {t("consultar.buscando")} } else { {t("consultar.buscar_cnpj")} }
            }
            if let Some(e) = erro() {
                small { class: "erro-campo", id: "ed-consulta-erro", role: "alert", "{e.mensagem}" }
            }
            if outro_documento {
                small { class: "legenda", id: "ed-consulta-mudou", role: "status", {t("consultar.mudou_no_meio")} }
            }
            if let Some(n) = usados() {
                small { class: "legenda", id: "ed-consulta-usados", role: "status",
                    if n == 0 { {t("consultar.nada_a_usar")} } else { {t("consultar.usados").replace("{n}", &n.to_string())} }
                }
            }
            match resultado {
                None => rsx! {},
                Some(ConsultaCnpj { empresa: None, situacao, .. }) => rsx! {
                    small { class: "legenda", id: "ed-consulta-situacao", role: "status",
                        {crate::consulta::nome_da_situacao(situacao)}
                    }
                },
                Some(ConsultaCnpj { empresa: Some(emp), provedor, do_cache, .. }) => {
                    let ativa = emp.situacao_cadastral.is_empty() || emp.situacao_cadastral == "ATIVA";
                    let en = &emp.endereco;
                    let linha = [en.logradouro.as_str(), en.numero.as_str(), en.bairro.as_str()]
                        .iter()
                        .filter(|x| !x.is_empty())
                        .copied()
                        .collect::<Vec<_>>()
                        .join(", ");
                    let cidade = [en.cidade.as_str(), en.uf.as_str()]
                        .iter()
                        .filter(|x| !x.is_empty())
                        .copied()
                        .collect::<Vec<_>>()
                        .join(" / ");
                    let usar = emp.clone();
                    rsx! {
                        div { class: "cartao suave achado", id: "ed-achado-cnpj",
                            p { class: "legenda",
                                {t("consultar.de_onde").replace("{p}", &provedor)}
                                if do_cache { " " {t("consultar.da_memoria")} }
                            }
                            b { id: "ed-achado-razao", "{emp.razao_social}" }
                            if !emp.fantasia.is_empty() { span { class: "suave", " ({emp.fantasia})" } }
                            if !emp.situacao_cadastral.is_empty() {
                                p { class: if ativa { "legenda" } else { "erro-campo" }, id: "ed-achado-situacao",
                                    {t("consultar.situacao").replace("{s}", &emp.situacao_cadastral)}
                                }
                            }
                            if !linha.is_empty() || !cidade.is_empty() {
                                p { class: "legenda", "{linha} {cidade}" }
                            }
                            p { class: "legenda", {t("consultar.so_vazios")} }
                            div { class: "acoes",
                                button { r#type: "button", class: "botao cheio pequeno", id: "ed-usar-cnpj",
                                    onclick: move |_| {
                                        let mut n = 0;
                                        mexer(rascunhos, base, |e| n = e.usar_empresa(&usar));
                                        usados.set(Some(n));
                                        achado.set(None);
                                    },
                                    {t("consultar.usar")}
                                }
                                button { r#type: "button", class: "botao contorno pequeno", id: "ed-fechar-cnpj",
                                    onclick: move |_| achado.set(None), {t("consultar.fechar")} }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Campo(#[props(into)] rotulo: String, erro: Option<String>, children: Element) -> Element {
    rsx! {
        label { class: "campo",
            span { "{rotulo}" }
            {children}
            if let Some(m) = erro { small { class: "erro-campo", "{m}" } }
        }
    }
}

#[component]
fn LinhaContato(
    i: usize,
    c: Contato,
    travado: bool,
    rascunhos: Signal<Rascunhos>,
    base: Signal<Edicao>,
    erro: Option<String>,
) -> Element {
    let tipo_entrada = match c.tipo {
        TipoContato::Email => "email",
        TipoContato::Telefone | TipoContato::Whatsapp => "tel",
        TipoContato::Site | TipoContato::Rede => "url",
    };
    rsx! {
        div { class: "linha-ed ed-contato",
            div { class: "lado-a-lado",
                label { class: "campo",
                    span { {t("edicao.tipo")} }
                    select { class: "ed-contato-tipo", disabled: travado,
                        onchange: move |v| {
                            if let Some(tp) = TipoContato::do_codigo(&v.value()) {
                                mexer(rascunhos, base, |e| if let Some(c) = e.contatos.get_mut(i) { c.tipo = tp; });
                            }
                        },
                        for tp in TipoContato::TODOS {
                            option { value: tp.codigo(), selected: c.tipo == tp, {nome_do_contato(tp)} }
                        }
                    }
                }
                label { class: "campo",
                    span { {t("edicao.rotulo")} }
                    input { class: "ed-contato-rotulo", autocomplete: "off", placeholder: t("edicao.rotulo_dica"),
                        value: "{c.rotulo}",
                        oninput: move |v| mexer(rascunhos, base, |e| if let Some(c) = e.contatos.get_mut(i) { c.rotulo = v.value(); }) }
                }
            }
            label { class: "campo",
                span { class: "so-leitor", {nome_do_contato(c.tipo)} }
                input { class: "ed-contato-valor", r#type: if travado { "text" } else { tipo_entrada },
                    autocomplete: "off", readonly: travado, value: "{c.valor}",
                    oninput: move |v| mexer(rascunhos, base, |e| if let Some(c) = e.contatos.get_mut(i) { c.valor = v.value(); }) }
                if let Some(m) = erro { small { class: "erro-campo", "{m}" } }
            }
            div { class: "acoes",
                button { r#type: "button", class: if c.principal { "chip ativo" } else { "chip" },
                    "aria-pressed": if c.principal { "true" } else { "false" },
                    onclick: move |_| mexer(rascunhos, base, |e| e.principal_contato(i)),
                    {t("edicao.principal")}
                }
                button { r#type: "button", class: "botao contorno ed-remover-contato",
                    onclick: move |_| mexer(rascunhos, base, |e| { if i < e.contatos.len() { e.contatos.remove(i); } }),
                    {t("edicao.remover")}
                }
            }
        }
    }
}

/// As caixas de cada linha de endereco, com o nome do campo do pedido.
const CAIXAS_DO_ENDERECO: [&str; 8] = [
    "rotulo",
    "cep",
    "logradouro",
    "numero",
    "complemento",
    "bairro",
    "cidade",
    "uf",
];

/// O nome de cada linha de endereco da tela, e o proximo nome.
type ChavesDasLinhas = CopyValue<(Vec<u32>, u32)>;

#[component]
fn LinhaEndereco(
    i: usize,
    chave: u32,
    chaves: ChavesDasLinhas,
    en: Endereco,
    rascunhos: Signal<Rascunhos>,
    base: Signal<Edicao>,
    consulta: bool,
    remover: Callback<usize>,
    erros: Vec<(&'static str, String)>,
) -> Element {
    let api = use_api();
    let mut aviso = use_signal(|| None::<String>);
    let mut buscando = use_signal(|| false);
    let cep_digitado = en.cep.clone();
    let buscar_cep = move |_| {
        let cep = cep_digitado.clone();
        let pedido = cep.clone();
        async move {
            if buscando() {
                return;
            }
            buscando.set(true);
            aviso.set(None);
            let r = api
                .enviar::<ConsultaCep, _>(
                    Metodo::Post,
                    "/consulta/cep",
                    &PedidoConsulta { valor: cep },
                )
                .await;
            let texto = match r {
                Ok(ConsultaCep {
                    endereco: Some(achado),
                    provedor,
                    ..
                }) => {
                    // a linha pode ter mudado de lugar ou de CEP enquanto a resposta vinha
                    let mut usou = None;
                    let onde = chaves.peek().0.iter().position(|c| *c == chave);
                    mexer(rascunhos, base, |e| {
                        if let Some(linha) = linha_do_cep(&mut e.enderecos, onde, &pedido) {
                            usou = Some(usar_endereco(linha, &achado));
                        }
                    });
                    if usou.is_none() {
                        t("consultar.mudou_no_meio").to_string()
                    } else if usou == Some(0) {
                        t("consultar.nada_a_usar").to_string()
                    } else {
                        t("consultar.cep_usado").replace("{p}", &provedor)
                    }
                }
                Ok(r) => crate::consulta::nome_da_situacao(r.situacao).to_string(),
                Err(e) => e.mensagem,
            };
            aviso.set(Some(texto));
            buscando.set(false);
        }
    };
    // cada campo do endereco escreve no proprio pedaco da linha `i`
    let campo = |nome: &'static str, valor: String, rotulo: &'static str, classe: &'static str| {
        let erro = erros.iter().find(|e| e.0 == nome).map(|e| e.1.clone());
        rsx! {
            label { class: "campo {classe}",
                span { {t(rotulo)} }
                input { class: "ed-end-{nome}", autocomplete: "off", value: "{valor}",
                    oninput: move |v| mexer(rascunhos, base, |e| {
                        if let Some(en) = e.enderecos.get_mut(i) {
                            let alvo = match nome {
                                "cep" => &mut en.cep,
                                "logradouro" => &mut en.logradouro,
                                "numero" => &mut en.numero,
                                "complemento" => &mut en.complemento,
                                "bairro" => &mut en.bairro,
                                "cidade" => &mut en.cidade,
                                "uf" => &mut en.uf,
                                _ => &mut en.rotulo,
                            };
                            *alvo = v.value();
                        }
                    }) }
                if let Some(m) = erro { small { class: "erro-campo", "{m}" } }
            }
        }
    };
    rsx! {
        div { class: "linha-ed ed-endereco",
            div { class: "lado-a-lado",
                {campo("cep", en.cep.clone(), "edicao.cep", "")}
                {campo("rotulo", en.rotulo.clone(), "edicao.rotulo", "")}
            }
            if consulta {
                div { class: "acoes",
                    button { r#type: "button", class: "botao contorno pequeno ed-buscar-cep",
                        disabled: buscando() || so_digitos(&en.cep).len() != 8,
                        onclick: buscar_cep,
                        if buscando() { {t("consultar.buscando")} } else { {t("consultar.buscar_cep")} }
                    }
                    if let Some(m) = aviso() { small { class: "legenda ed-aviso-cep", role: "status", "{m}" } }
                }
            }
            {campo("logradouro", en.logradouro.clone(), "edicao.logradouro", "")}
            div { class: "lado-a-lado",
                {campo("numero", en.numero.clone(), "edicao.numero", "")}
                {campo("complemento", en.complemento.clone(), "edicao.complemento", "")}
            }
            {campo("bairro", en.bairro.clone(), "edicao.bairro", "")}
            div { class: "lado-a-lado cidade-uf",
                {campo("cidade", en.cidade.clone(), "edicao.cidade", "")}
                {campo("uf", en.uf.clone(), "edicao.uf", "uf")}
            }
            div { class: "acoes",
                button { r#type: "button", class: if en.principal { "chip ativo" } else { "chip" },
                    "aria-pressed": if en.principal { "true" } else { "false" },
                    onclick: move |_| mexer(rascunhos, base, |e| e.principal_endereco(i)),
                    {t("edicao.principal")}
                }
                button { r#type: "button", class: "botao contorno ed-remover-endereco",
                    onclick: move |_| remover.call(i),
                    {t("edicao.remover")}
                }
            }
        }
    }
}

#[component]
fn Etiquetas(
    ed: Edicao,
    todas: Vec<Etiqueta>,
    rascunhos: Signal<Rascunhos>,
    base: Signal<Edicao>,
    erro: Option<String>,
) -> Element {
    let mut digitado = use_signal(String::new);
    let mut adicionar = move |texto: String| {
        mexer(rascunhos, base, |e| {
            e.adicionar_tag(&texto);
        });
        digitado.set(String::new());
    };
    let sugeridas = sugestoes(&todas, &ed, &digitado());
    rsx! {
        div { class: "cartao", id: "ed-etiquetas",
            h2 { {t("campo.tags")} }
            div { class: "pilulas",
                for tag in ed.tags.iter().cloned() {
                    button { r#type: "button", class: "pilula p-tag tira", key: "{tag}",
                        title: t("edicao.tirar_etiqueta"),
                        onclick: move |_| {
                            let tag = tag.clone();
                            mexer(rascunhos, base, move |e| e.tags.retain(|x| *x != tag));
                        },
                        "{tag} ×"
                    }
                }
            }
            div { class: "lado-a-lado", style: "margin-top:12px",
                label { class: "campo",
                    span { class: "so-leitor", {t("edicao.nova_etiqueta")} }
                    input { id: "ed-etiqueta", autocomplete: "off", placeholder: t("edicao.nova_etiqueta"),
                        value: "{digitado}",
                        oninput: move |v| digitado.set(v.value()),
                        onkeydown: move |e: KeyboardEvent| {
                            if e.key() == Key::Enter {
                                e.prevent_default();
                                adicionar(digitado());
                            }
                        },
                    }
                }
                button { r#type: "button", class: "botao", id: "ed-adicionar-etiqueta",
                    onclick: move |_| adicionar(digitado()), {t("edicao.adicionar")} }
            }
            if let Some(m) = erro { small { class: "erro-campo", "{m}" } }
            if !sugeridas.is_empty() {
                div { class: "pilulas", id: "ed-sugestoes",
                    for s in sugeridas {
                        button { r#type: "button", class: "chip", key: "{s}",
                            onclick: move |_| adicionar(s.clone()), "+ {s}" }
                    }
                }
            }
        }
    }
}

#[component]
fn BuscaEmpresa(ed: Edicao, rascunhos: Signal<Rascunhos>, base: Signal<Edicao>) -> Element {
    let api = use_api();
    let mut texto = use_signal(String::new);
    // o use_resource abandona o pedido anterior quando o texto muda: resposta velha nunca aparece por cima
    let achadas = use_resource(move || async move {
        let t = texto();
        let t = t.trim();
        if t.chars().count() < 2 {
            return Ok(Vec::new());
        }
        esperar(250).await;
        api.ler::<Pagina<PessoaResumo>>(&format!(
            "/pessoas?tipo=pj&limite=8&texto={}",
            codificar(t)
        ))
        .await
        .map(|p| p.itens)
    });
    let estado = achadas.read().clone();
    let digitou = texto().trim().chars().count() >= 2;
    rsx! {
        label { class: "campo", style: "margin-top:12px",
            span { {t("edicao.vincular")} }
            input { id: "ed-busca-empresa", r#type: "search", autocomplete: "off",
                placeholder: t("edicao.vincular_dica"), value: "{texto}",
                oninput: move |v| texto.set(v.value()) }
        }
        match estado {
            Some(Ok(lista)) if digitou => {
                let possiveis = empresas_para_vincular(&lista, &ed);
                rsx! {
                    if possiveis.is_empty() {
                        p { class: "legenda", id: "ed-sem-empresa", {t("edicao.nenhuma_empresa")} }
                    }
                    div { class: "pilulas", id: "ed-empresas",
                        for p in possiveis {
                            button { r#type: "button", class: "chip", key: "{p.id}",
                                onclick: move |_| {
                                    let p = p.clone();
                                    mexer(rascunhos, base, move |e| { e.vincular(&p); });
                                    texto.set(String::new());
                                },
                                "+ {p.nome}"
                            }
                        }
                    }
                }
            }
            Some(Err(e)) => rsx! { Falha { erro: e } },
            _ => rsx! {},
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crm360_tipos::pessoa::{ContatoGravado, Pessoa, Resumo360, Vinculo};

    fn ficha(tipo: TipoPessoa) -> DadosFicha {
        DadosFicha {
            pessoa: Pessoa {
                id: 7,
                tipo,
                nome: "Helena Prado".into(),
                fantasia: String::new(),
                documento: "52998224725".into(),
                nascimento: "1990-05-01".into(),
                estagio: Estagio::Interessado,
                origem: "feira de maio".into(),
                responsavel_id: Some(3),
                observacao: String::new(),
                rev: 4,
                criado_em: String::new(),
                atualizado_em: String::new(),
                exemplo: false,
            },
            responsavel_nome: "Marina Souza".into(),
            contatos: vec![
                ContatoGravado {
                    id: 11,
                    tipo: TipoContato::Telefone,
                    valor: "(34) 99999-0000".into(),
                    rotulo: "casa".into(),
                    principal: true,
                },
                ContatoGravado {
                    id: 12,
                    tipo: TipoContato::Site,
                    valor: "exemplo.com.br".into(),
                    rotulo: String::new(),
                    principal: true,
                },
            ],
            enderecos: vec![],
            tags: vec!["vip".into()],
            vinculos: vec![Vinculo {
                outra_id: 20,
                outra_nome: "Padaria Aurora".into(),
                cargo: "Compras".into(),
            }],
            resumo: Resumo360::default(),
            eventos: vec![],
            eventos_proxima: None,
            campos: vec![],
            mascarado: false,
        }
    }

    fn empresa(id: i64, nome: &str) -> PessoaResumo {
        PessoaResumo {
            id,
            tipo: TipoPessoa::Juridica,
            nome: nome.into(),
            fantasia: String::new(),
            estagio: Estagio::Interessado,
            telefone: String::new(),
            email: String::new(),
            tags: vec![],
            responsavel_id: None,
            atualizado_em: String::new(),
            ultimo_contato: None,
            dias_sem_contato: None,
            campos: vec![],
            exemplo: false,
        }
    }

    #[test]
    fn sem_mexer_nada_muda_e_o_pedido_e_a_ficha_como_veio() {
        let r = RascunhoEdicao::novo(Edicao::da_ficha(&ficha(TipoPessoa::Fisica)));
        assert!(!r.mudou());
        let e = r.atual.entrada(false);
        assert_eq!(e.rev, 4, "a revisao carregada vai junto");
        assert_eq!(e.nome, "Helena Prado");
        assert_eq!(e.origem, "feira de maio");
        assert_eq!(e.responsavel_id, Some(3));
        assert_eq!(e.contatos[0].id, Some(11), "o contato vai com o id gravado");
        assert_eq!(e.tags, ["vip"]);
        assert_eq!(e.vinculos.len(), 1);
        assert_eq!(
            (e.vinculos[0].empresa_id, e.vinculos[0].cargo.as_str()),
            (20, "Compras")
        );
        assert!(!e.ignorar_parecidas);
        assert!(r.atual.entrada(true).ignorar_parecidas);
    }

    #[test]
    fn qualquer_mudanca_que_vai_ao_servidor_conta() {
        let mut r = RascunhoEdicao::novo(Edicao::da_ficha(&ficha(TipoPessoa::Fisica)));
        r.atual.contatos[0].rotulo = "trabalho".into();
        assert!(r.mudou());
        r.atual.contatos[0].rotulo = "casa".into();
        assert!(!r.mudou(), "voltar ao valor de antes nao e' mudanca");
        r.atual.vinculos[0].cargo = "Gerente".into();
        assert!(r.mudou());
    }

    fn novo_contato(tipo: TipoContato, valor: &str) -> Contato {
        Contato {
            id: None,
            tipo,
            valor: valor.into(),
            rotulo: String::new(),
            principal: false,
        }
    }

    #[test]
    fn as_mudancas_vao_para_a_ficha_de_agora_sem_apagar_as_do_outro() {
        let mut f = ficha(TipoPessoa::Fisica);
        let mut r = RascunhoEdicao::novo(Edicao::da_ficha(&f));
        r.atual.observacao = "minha".into();
        r.atual.fantasia = "Lena".into();
        r.atual.tags = vec!["feira".into()];
        r.atual.contatos[0].rotulo = "recado".into();
        r.atual.contatos.remove(1);
        r.atual
            .contatos
            .push(novo_contato(TipoContato::Email, "h@exemplo.com"));
        r.atual.vinculos[0].cargo = "Gerente".into();
        // o outro: nome, apelido, etiqueta, telefone e endereco
        f.pessoa.rev = 5;
        f.pessoa.nome = "Helena P. Souza".into();
        f.pessoa.fantasia = "Helo".into();
        f.tags = vec!["vip".into(), "sul".into()];
        f.contatos.push(ContatoGravado {
            id: 13,
            tipo: TipoContato::Telefone,
            valor: "(34) 98888-0000".into(),
            rotulo: String::new(),
            principal: false,
        });
        f.enderecos = vec![Endereco {
            cidade: "Uberlandia".into(),
            ..Endereco::default()
        }];
        let (r, dos_dois) = r.sobre(Edicao::da_ficha(&f));
        let a = &r.atual;
        assert_eq!((a.rev, r.original.rev), (5, 5));
        assert_eq!(a.nome, "Helena P. Souza", "so' o outro mudou");
        assert_eq!(a.observacao, "minha");
        assert_eq!(a.fantasia, "Lena");
        assert_eq!(dos_dois, [t("edicao.apelido")]);
        assert_eq!(
            a.tags,
            ["sul", "feira"],
            "tirei vip, ele pos sul, eu pus feira"
        );
        let c: Vec<_> = a
            .contatos
            .iter()
            .map(|c| (c.id, c.rotulo.as_str()))
            .collect();
        assert_eq!(c, [(Some(11), "recado"), (Some(13), ""), (None, "")]);
        assert_eq!(a.enderecos.len(), 1);
        assert_eq!(a.vinculos[0].cargo, "Gerente");
        assert!(r.mudou());
    }

    #[test]
    fn se_o_que_mudei_ja_esta_gravado_nao_sobra_nada_a_salvar() {
        let mut f = ficha(TipoPessoa::Fisica);
        let mut r = RascunhoEdicao::novo(Edicao::da_ficha(&f));
        r.atual.nome = "Helena Lima".into();
        r.atual
            .contatos
            .push(novo_contato(TipoContato::Telefone, "34 97777-1111"));
        r.atual.enderecos.push(Endereco {
            cep: "38400-000".into(),
            uf: "mg".into(),
            cidade: "Uberlandia ".into(),
            ..Endereco::default()
        });
        // o servidor gravou (a resposta se perdeu) e arrumou o telefone, o CEP e a UF
        f.pessoa.rev = 5;
        f.pessoa.nome = "Helena Lima".into();
        f.contatos.push(ContatoGravado {
            id: 13,
            tipo: TipoContato::Telefone,
            valor: "(34) 97777-1111".into(),
            rotulo: String::new(),
            principal: false,
        });
        f.enderecos = vec![Endereco {
            cep: "38400000".into(),
            uf: "MG".into(),
            cidade: "Uberlandia".into(),
            ..Endereco::default()
        }];
        let (r, dos_dois) = r.sobre(Edicao::da_ficha(&f));
        assert!(!r.mudou(), "{:?}", r.atual.entrada(false));
        assert!(dos_dois.is_empty(), "{dos_dois:?}");
    }

    #[test]
    fn o_que_o_servidor_arrumou_ao_gravar_nao_parece_mudanca_de_outro() {
        let mut f = ficha(TipoPessoa::Fisica);
        f.campos = vec![ValorCampo {
            id: 1,
            chave: "limite".into(),
            rotulo: "Limite".into(),
            tipo: TipoCampo::Moeda,
            ..ValorCampo::default()
        }];
        let mut r = RascunhoEdicao::novo(Edicao::da_ficha(&f));
        r.atual.nome = " Helena  Lima ".into();
        r.atual.documento = "123.456.789-09".into();
        r.atual.observacao = "ligar\n".into();
        r.atual.vinculos[0].cargo = "Gerente ".into();
        r.atual.mudar_campo("limite", "R$ 1.500".into());
        f.pessoa.rev = 5;
        f.pessoa.nome = "Helena Lima".into();
        f.pessoa.documento = "12345678909".into();
        f.pessoa.observacao = "ligar".into();
        f.vinculos[0].cargo = "Gerente".into();
        f.campos[0].valor = "1500,00".into();
        assert!(
            r.ja_gravado(Edicao::da_ficha(&f)),
            "{:?}",
            r.sobre(Edicao::da_ficha(&f))
        );
        f.campos[0].valor = "1500,01".into();
        assert!(!r.ja_gravado(Edicao::da_ficha(&f)));
        // o campo saiu da ficha: nao se diz que gravou
        f.campos.clear();
        assert!(!r.ja_gravado(Edicao::da_ficha(&f)));
    }

    #[test]
    fn so_numero_e_moeda_se_comparam_pelo_valor() {
        use TipoCampo::{Moeda, Numero, Texto};
        for (tipo, a, b, mesmo) in [
            (Texto, "007", "7", false),
            (Texto, "1.02", "102", false),
            (Texto, " Galo  Doido ", "Galo Doido", true),
            (Numero, "12.5", "125", false),
            (Numero, "12.5", "12,50", true),
            (Numero, "1.234,5", "1234,5", true),
            (Numero, "-3", "3", false),
            (Moeda, "R$ 1.500", "1.500,00", true),
            (Moeda, "1,5", "15", false),
            (Numero, "1,5", "1.500", false),
            (Numero, "1", "1.000", false),
            (Moeda, "15,00", "1.5", false),
            (Moeda, "R$ 0,50", "0,5", true),
            (Moeda, "1,50", "1,500", false),
            (Moeda, "mil", "dois mil", false),
            (Numero, "mil", "dois mil", false),
        ] {
            assert_eq!(mesmo_valor(tipo, a, b), mesmo, "{a} {b}");
        }
    }

    #[test]
    fn tirei_o_vinculo_em_que_o_outro_mudou_o_cargo() {
        let mut f = ficha(TipoPessoa::Fisica);
        let mut r = RascunhoEdicao::novo(Edicao::da_ficha(&f));
        r.atual.vinculos.clear();
        assert!(r.sobre(Edicao::da_ficha(&f)).1.is_empty());
        f.vinculos[0].cargo = "Outro cargo".into();
        let (r, dos_dois) = r.sobre(Edicao::da_ficha(&f));
        assert_eq!(dos_dois, [t("campo.vinculos")]);
        assert!(r.atual.vinculos.is_empty());
    }

    #[test]
    fn o_cep_atrasado_vai_para_a_linha_que_perguntou() {
        let com = |cep: &str| Endereco {
            cep: cep.into(),
            ..Endereco::default()
        };
        let mut l = vec![com("38400-000"), com("38400-100"), com("38400-100")];
        linha_do_cep(&mut l, Some(2), "38400100").unwrap().cidade = "A".into();
        assert_eq!(
            (l[1].cidade.as_str(), l[2].cidade.as_str()),
            ("", "A"),
            "a vizinha de mesmo CEP"
        );
        // o CEP mudou, ou a linha saiu: nao ha' para onde ir
        assert!(linha_do_cep(&mut l, Some(0), "01000-000").is_none());
        assert!(linha_do_cep(&mut l, None, "38400-100").is_none());
        assert!(linha_do_cep(&mut [], Some(0), "01000-000").is_none());
    }

    #[test]
    fn os_dois_mexeram_no_mesmo_endereco() {
        let casa = |numero: &str, principal| Endereco {
            logradouro: "Rua A".into(),
            numero: numero.into(),
            principal,
            ..Endereco::default()
        };
        let com = |lista: Vec<Endereco>, rev| {
            let mut f = ficha(TipoPessoa::Fisica);
            f.pessoa.rev = rev;
            f.enderecos = lista;
            Edicao::da_ficha(&f)
        };
        let antes = vec![casa("1", true), casa("2", false)];
        // o novo no comeco nao e' correcao do que continua la'
        let com_novo = [casa("9", false), casa("1", true), casa("2", false)];
        assert_eq!(que_endereco_era(&antes, &com_novo), [(0, 1), (1, 2)]);
        let caso = |meu: Vec<Endereco>, nova: Vec<Endereco>| {
            let mut r = RascunhoEdicao::novo(com(antes.clone(), 4));
            r.atual.enderecos = meu;
            let gravou = r.ja_gravado(com(nova.clone(), 5));
            let (r, dos_dois) = r.sobre(com(nova, 5));
            let ficou: Vec<(String, bool)> = (r.atual.enderecos.into_iter())
                .map(|e| (e.numero, e.principal))
                .collect();
            (gravou, dos_dois.len(), ficou)
        };
        let n = |x: &str, p| (x.to_string(), p);
        // tirei o 2 e o outro corrigiu o 2
        let (gravou, avisos, _) = caso(
            vec![casa("1", true)],
            vec![casa("1", true), casa("22", false)],
        );
        assert_eq!((gravou, avisos), (false, 1));
        // pus o 2 como principal e o outro corrigiu o 2: a minha escolha segue no texto dele, com o aviso
        let (gravou, avisos, ficou) = caso(
            vec![casa("1", false), casa("2", true)],
            vec![casa("1", true), casa("22", false)],
        );
        assert_eq!((gravou, avisos), (false, 1));
        assert_eq!(ficou, [n("1", false), n("22", true)]);
        // o outro corrigiu o 2 e o fez principal, e eu nao toquei em endereco: nada a avisar
        let dele = vec![casa("22", true), casa("1", false)];
        let (_, avisos, ficou) = caso(antes.clone(), dele);
        assert_eq!((avisos, ficou), (0, vec![n("22", true), n("1", false)]));
        // so' o principal, e o outro nao mexeu
        let (gravou, avisos, ficou) = caso(vec![casa("1", false), casa("2", true)], antes.clone());
        assert_eq!((gravou, avisos), (false, 0));
        assert_eq!(ficou, [n("1", false), n("2", true)]);
        // corrigi o 2 e a resposta se perdeu
        let meu = vec![casa("1", true), casa("3", false)];
        assert!(caso(meu.clone(), meu.clone()).0);
        // corrigi o texto do principal e o outro passou o principal para o 2: a escolha dele fica, com o aviso
        let (gravou, avisos, ficou) = caso(
            vec![casa("11", true), casa("2", false)],
            vec![casa("1", false), casa("2", true)],
        );
        assert_eq!((gravou, avisos), (false, 1));
        assert_eq!(ficou, [n("2", true), n("11", false)]);
        // cada um passou o principal para um: fica o meu, com o aviso
        let tres = |a, b, c| vec![casa("1", a), casa("2", b), casa("3", c)];
        let mut r = RascunhoEdicao::novo(com(tres(true, false, false), 4));
        r.atual.enderecos = tres(false, true, false);
        let (fica, dos_dois) = r.sobre(com(tres(false, false, true), 5));
        assert_eq!(
            (fica.atual.enderecos, dos_dois.len()),
            (tres(false, true, false), 1)
        );
        assert!(r.sobre(com(tres(false, true, false), 5)).1.is_empty());
        // e o outro tambem corrigiu o que escolhi: o servidor poe o principal dele na frente
        let nova = vec![casa("3", true), casa("1", false), casa("22", false)];
        let (fica, dos_dois) = r.sobre(com(nova, 5));
        let principal = fica.atual.enderecos.iter().find(|e| e.principal);
        assert_eq!(
            (principal.map(|e| e.numero.as_str()), dos_dois.len()),
            (Some("22"), 1)
        );
        // sem par certo nao se adivinha: o aviso, e ninguem vira principal sem alguem ter escolhido
        let longe = Endereco {
            logradouro: "Rua Z".into(),
            ..casa("9", false)
        };
        for (nova, fica_com) in [
            (
                vec![casa("33", true), casa("1", false), casa("22", false)],
                "33",
            ),
            (
                vec![casa("33", true), casa("11", false), casa("2", false)],
                "2",
            ),
            (vec![casa("1", true), casa("3", false), longe], "1"),
            // um so' no lugar de dois: pode ser o 2 ou o 3
            (vec![casa("1", true), casa("23", false)], "1"),
            // o principal dele, na mesma rua: a correcao do 1, ou um novo que ele escolheu? fica o meu, com o aviso
            (
                vec![casa("7", true), casa("2", false), casa("3", false)],
                "2",
            ),
        ] {
            let (fica, dos_dois) = r.sobre(com(nova, 5));
            let principais: Vec<&str> = (fica.atual.enderecos.iter())
                .filter(|e| e.principal)
                .map(|e| e.numero.as_str())
                .collect();
            assert_eq!((principais, dos_dois.len()), (vec![fica_com], 1));
        }
        // mudei o 2 (corrigi, ou troquei por outro: nao se sabe) e o outro o fez principal: o aviso, e o novo nao vira
        // principal sem ninguem escolher
        let (gravou, avisos, ficou) = caso(
            vec![casa("1", true), casa("22", false)],
            vec![casa("2", true), casa("1", false)],
        );
        assert_eq!((gravou, avisos), (false, 1));
        assert_eq!(ficou, [n("1", true), n("22", false)]);
        // troquei o principal por um endereco novo e o outro escolheu o 2: a minha escolha, com o aviso
        let (gravou, avisos, ficou) = caso(
            vec![casa("2", false), casa("3", true)],
            vec![casa("2", true), casa("1", false)],
        );
        assert_eq!((gravou, avisos), (false, 1));
        assert_eq!(ficou, [n("2", false), n("3", true)]);
        // tirei o 2, que o outro escolheu: fica o meu, com o aviso
        let (_, avisos, ficou) = caso(
            vec![casa("1", true)],
            vec![casa("2", true), casa("1", false)],
        );
        assert_eq!((avisos, ficou), (1, vec![n("1", true)]));
        // sem a escolha dele, o meu segue principal
        let (_, avisos, ficou) = caso(vec![casa("11", true), casa("2", false)], antes.clone());
        assert_eq!((avisos, ficou), (0, vec![n("2", false), n("11", true)]));
        // corrigimos o 2, cada um de um jeito
        let (gravou, avisos, _) = caso(meu, vec![casa("1", true), casa("22", false)]);
        assert_eq!((gravou, avisos), (false, 1));
    }

    #[test]
    fn os_dois_mexeram_no_mesmo_contato_e_no_mesmo_campo() {
        let mut f = ficha(TipoPessoa::Fisica);
        f.campos = vec![ValorCampo {
            id: 1,
            chave: "time".into(),
            rotulo: "Time".into(),
            valor: "Galo".into(),
            ..ValorCampo::default()
        }];
        let mut r = RascunhoEdicao::novo(Edicao::da_ficha(&f));
        r.atual.contatos[0].valor = "(34) 96666-0000".into();
        r.atual.mudar_campo("time", "Cruzeiro".into());
        // marquei um telefone novo como principal
        r.atual
            .contatos
            .push(novo_contato(TipoContato::Telefone, "34 95555-0000"));
        r.atual.principal_contato(2);
        f.pessoa.rev = 5;
        f.contatos[0].valor = "(34) 94444-0000".into();
        f.campos[0].valor = "America".into();
        let (r, dos_dois) = r.sobre(Edicao::da_ficha(&f));
        assert_eq!(dos_dois, [nome_do_contato(TipoContato::Telefone), "Time"]);
        assert_eq!(r.atual.contatos[0].valor, "(34) 96666-0000");
        assert_eq!(r.atual.campos[0].valor, "Cruzeiro");
        let principais: Vec<_> = r
            .atual
            .contatos
            .iter()
            .filter(|c| c.tipo == TipoContato::Telefone && c.principal)
            .map(|c| c.valor.as_str())
            .collect();
        assert_eq!(principais, ["34 95555-0000"]);

        // mudar so' o rotulo, ou so' o principal, nao traz de volta o numero que o outro corrigiu
        let mut antes = f.clone();
        antes.contatos[0].valor = "(34) 90000-0000".into();
        let mut r = RascunhoEdicao::novo(Edicao::da_ficha(&antes));
        r.atual.contatos[0].rotulo = "recado".into();
        r.atual
            .contatos
            .push(novo_contato(TipoContato::Telefone, "34 95555-0000"));
        r.atual.principal_contato(2);
        let (r, dos_dois) = r.sobre(Edicao::da_ficha(&f));
        assert_eq!(r.atual.contatos[0].valor, "(34) 94444-0000");
        assert_eq!(r.atual.contatos[0].rotulo, "recado");
        assert!(dos_dois.is_empty(), "{dos_dois:?}");

        // o outro apagou o contato que eu mudei: ele volta como contato novo, e a tela diz
        let mut r = RascunhoEdicao::novo(Edicao::da_ficha(&f));
        r.atual.contatos[0].rotulo = "recado".into();
        f.contatos.remove(0);
        let (r, dos_dois) = r.sobre(Edicao::da_ficha(&f));
        assert_eq!(dos_dois, [t("campo.contatos")]);
        let volta = r
            .atual
            .contatos
            .iter()
            .find(|c| c.rotulo == "recado")
            .unwrap();
        assert_eq!(volta.id, None);
    }

    #[test]
    fn na_empresa_os_vinculos_da_ficha_sao_o_outro_lado_e_nao_vao_no_pedido() {
        let ed = Edicao::da_ficha(&ficha(TipoPessoa::Juridica));
        assert!(ed.vinculos.is_empty());
        assert!(ed.entrada(false).vinculos.is_empty());
        assert_eq!(ed.vinculos_que_saem(), 0);
    }

    #[test]
    fn virar_empresa_tira_os_vinculos_do_pedido_e_avisa_quantos() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        assert_eq!(ed.vinculos_que_saem(), 0);
        ed.tipo = TipoPessoa::Juridica;
        assert_eq!(ed.vinculos_que_saem(), 1);
        assert!(ed.entrada(false).vinculos.is_empty());
        ed.tipo = TipoPessoa::Fisica;
        assert_eq!(
            ed.entrada(false).vinculos.len(),
            1,
            "voltar a pessoa devolve"
        );
    }

    #[test]
    fn a_linha_vazia_vai_no_pedido_para_o_erro_apontar_a_linha_certa() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        ed.novo_contato();
        ed.novo_contato();
        ed.contatos[3].valor = "helena@".into();
        let e = ed.entrada(false);
        assert_eq!(e.contatos.len(), 4);
        assert_eq!(e.contatos[2].valor, "");
        assert_eq!(
            e.contatos[3].valor, "helena@",
            "o servidor diz contatos.3: e' esta linha"
        );
        ed.enderecos.push(Endereco::default());
        ed.enderecos.push(Endereco {
            cep: "1".into(),
            ..Default::default()
        });
        assert_eq!(ed.entrada(false).enderecos[1].cep, "1");
    }

    #[test]
    fn o_contato_novo_e_o_tipo_que_falta() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        ed.novo_contato();
        assert_eq!(ed.contatos[2].tipo, TipoContato::Email, "ja' tem telefone");
        assert_eq!(ed.contatos[2].id, None);
        assert!(!ed.contatos[2].principal);
        ed.contatos.clear();
        ed.novo_contato();
        assert_eq!(ed.contatos[0].tipo, TipoContato::Telefone);
    }

    #[test]
    fn principal_e_um_por_tipo() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        ed.contatos.push(Contato {
            id: None,
            tipo: TipoContato::Telefone,
            valor: "(34) 3333-0000".into(),
            rotulo: String::new(),
            principal: false,
        });
        ed.principal_contato(2);
        let p: Vec<bool> = ed.contatos.iter().map(|c| c.principal).collect();
        assert_eq!(
            p,
            [false, true, true],
            "o site continua principal do tipo dele"
        );
        ed.principal_contato(99);
        assert_eq!(ed.contatos.iter().filter(|c| c.principal).count(), 2);

        ed.enderecos = vec![
            Endereco::default(),
            Endereco::default(),
            Endereco::default(),
        ];
        ed.enderecos[0].principal = true;
        ed.principal_endereco(2);
        let p: Vec<bool> = ed.enderecos.iter().map(|e| e.principal).collect();
        assert_eq!(p, [false, false, true]);
        // o do meio: os de antes E os de depois deixam de ser principal
        ed.principal_endereco(1);
        let p: Vec<bool> = ed.enderecos.iter().map(|e| e.principal).collect();
        assert_eq!(p, [false, true, false]);
        ed.principal_endereco(5);
        assert_eq!(ed.enderecos.iter().filter(|e| e.principal).count(), 1);
    }

    #[test]
    fn etiqueta_entra_minuscula_sem_espaco_sobrando_e_sem_repetir() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        assert!(ed.adicionar_tag("  Cliente   Antigo "));
        assert!(!ed.adicionar_tag("cliente antigo"));
        assert!(!ed.adicionar_tag("VIP"));
        assert!(!ed.adicionar_tag("   "));
        assert_eq!(ed.tags, ["vip", "cliente antigo"]);
        // o acento separado da letra (texto copiado do macOS, por exemplo) e' o mesmo acento
        assert!(ed.adicionar_tag("Fam\u{ed}lia"));
        assert!(!ed.adicionar_tag("fami\u{301}lia"));
        assert!(ed.adicionar_tag("tup\u{129}"));
        assert!(!ed.adicionar_tag("tupi\u{303}"));
    }

    #[test]
    fn a_sugestao_tira_as_que_a_ficha_tem_e_filtra_pelo_digitado() {
        let ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        let todas: Vec<Etiqueta> = ["vip", "atacado", "varejo", "bairro"]
            .iter()
            .map(|n| Etiqueta {
                nome: n.to_string(),
                pessoas: 1,
            })
            .collect();
        assert_eq!(sugestoes(&todas, &ed, ""), ["atacado", "varejo", "bairro"]);
        assert_eq!(sugestoes(&todas, &ed, " VA "), ["varejo"]);
        let familia = [Etiqueta {
            nome: "fam\u{ed}lia".into(),
            pessoas: 1,
        }];
        for digitado in ["FAM\u{cd}", "fami\u{301}", "fami"] {
            assert_eq!(
                sugestoes(&familia, &ed, digitado),
                ["fam\u{ed}lia"],
                "{digitado:?}"
            );
        }
        let muitas: Vec<Etiqueta> = (0..20)
            .map(|i| Etiqueta {
                nome: format!("t{i}"),
                pessoas: 1,
            })
            .collect();
        assert_eq!(sugestoes(&muitas, &ed, "").len(), 8);
    }

    #[test]
    fn vinculo_nao_aceita_a_propria_ficha_pessoa_fisica_nem_repeticao() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        assert!(
            !ed.vincular(&empresa(20, "Padaria Aurora")),
            "ja' vinculada"
        );
        assert!(!ed.vincular(&empresa(7, "A propria")));
        let mut pf = empresa(30, "Ana Lima");
        pf.tipo = TipoPessoa::Fisica;
        assert!(!ed.vincular(&pf));
        assert!(ed.vincular(&empresa(31, "Lima Ltda")));
        assert_eq!(ed.vinculos[1].nome, "Lima Ltda");
        assert_eq!(ed.vinculos[1].cargo, "");
        let achadas = [
            empresa(20, "Padaria Aurora"),
            empresa(7, "A propria"),
            empresa(32, "Nova"),
        ];
        let ids: Vec<i64> = empresas_para_vincular(&achadas, &ed)
            .iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(ids, [32]);
    }

    #[test]
    fn mascarado_trava_so_telefone_e_email_gravados_e_devolve_como_veio() {
        let mut f = ficha(TipoPessoa::Fisica);
        f.mascarado = true;
        f.pessoa.documento = "529*****725".into();
        f.contatos[0].valor = "(34) 9****-**00".into();
        let mut ed = Edicao::da_ficha(&f);
        ed.novo_contato();
        assert!(ed.contato_travado(0), "telefone gravado");
        assert!(!ed.contato_travado(1), "site nao e' dado pessoal mascarado");
        assert!(!ed.contato_travado(2), "contato novo se digita");
        assert!(!ed.contato_travado(9));
        let e = ed.entrada(false);
        assert_eq!(
            e.documento, "529*****725",
            "o servidor reconhece o mascarado e mantem o gravado"
        );
        assert_eq!(
            (e.contatos[0].id, e.contatos[0].valor.as_str()),
            (Some(11), "(34) 9****-**00")
        );
        let sem = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        assert!(!sem.contato_travado(0));
    }

    #[test]
    fn o_responsavel_que_saiu_continua_na_lista_com_aviso() {
        let ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        let ativos = vec![Responsavel {
            id: 5,
            nome: "Zeca".into(),
        }];
        let v = opcoes_de_responsavel(&ativos, &ed);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0, 3);
        assert!(v[0].1.contains("Marina Souza"), "{}", v[0].1);
        assert_ne!(v[0].1, "Marina Souza", "marcado como inativo");
        let com = vec![Responsavel {
            id: 3,
            nome: "Marina Souza".into(),
        }];
        assert_eq!(
            opcoes_de_responsavel(&com, &ed),
            [(3, "Marina Souza".to_string())]
        );
        let mut sem = ed.clone();
        sem.responsavel_id = None;
        assert_eq!(opcoes_de_responsavel(&ativos, &sem).len(), 1);
    }

    #[test]
    fn origem_fora_da_lista_continua_oferecida() {
        assert_eq!(opcoes_de_origem("").len(), ORIGENS.len());
        assert_eq!(opcoes_de_origem("site").len(), ORIGENS.len());
        let v = opcoes_de_origem("feira de maio");
        assert_eq!(v.len(), ORIGENS.len() + 1);
        assert_eq!(v[0], "feira de maio");
    }

    #[test]
    fn so_salva_com_nome() {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Fisica));
        assert!(ed.pode_salvar());
        ed.nome = "   ".into();
        assert!(!ed.pode_salvar());
    }

    fn achada() -> EmpresaConsultada {
        EmpresaConsultada {
            cnpj: "11222333000181".into(),
            razao_social: "EMPRESA DE EXEMPLO LTDA".into(),
            fantasia: "EXEMPLO".into(),
            situacao_cadastral: "ATIVA".into(),
            abertura: "2001-01-01".into(),
            natureza: String::new(),
            endereco: EnderecoConsultado {
                cep: "01001000".into(),
                logradouro: "Praça da Sé".into(),
                numero: "100".into(),
                complemento: String::new(),
                bairro: "Sé".into(),
                cidade: "São Paulo".into(),
                uf: "SP".into(),
            },
        }
    }

    fn empresa_sem_endereco() -> Edicao {
        let mut ed = Edicao::da_ficha(&ficha(TipoPessoa::Juridica));
        ed.nome = "Loja da Esquina".into();
        ed.enderecos.clear();
        ed
    }

    #[test]
    fn usar_a_empresa_so_enche_o_vazio_e_o_endereco_vai_numa_linha_nova() {
        let mut ed = empresa_sem_endereco();
        let n = ed.usar_empresa(&achada());
        assert_eq!(ed.nome, "Loja da Esquina", "o nome digitado fica");
        assert_eq!(ed.fantasia, "EXEMPLO");
        assert_eq!(ed.enderecos.len(), 1);
        let en = &ed.enderecos[0];
        assert!(en.principal, "a unica linha e' a principal");
        assert_eq!(
            (
                en.cep.as_str(),
                en.logradouro.as_str(),
                en.numero.as_str(),
                en.cidade.as_str(),
                en.uf.as_str()
            ),
            ("01001-000", "Praça da Sé", "100", "São Paulo", "SP")
        );
        assert_eq!(n, 7, "fantasia + 6 campos do endereco");
        // de novo: nada a preencher
        assert_eq!(ed.usar_empresa(&achada()), 0);
        assert_eq!(
            ed.enderecos.len(),
            1,
            "a linha do mesmo CEP e' reaproveitada"
        );
    }

    #[test]
    fn a_linha_do_mesmo_cep_ou_a_vazia_recebe_so_os_campos_vazios() {
        let mut ed = empresa_sem_endereco();
        ed.enderecos = vec![
            Endereco {
                cep: "38400-123".into(),
                cidade: "Uberlandia".into(),
                principal: true,
                ..Default::default()
            },
            Endereco {
                cep: "01001-000".into(),
                numero: "12A".into(),
                ..Default::default()
            },
        ];
        ed.usar_empresa(&achada());
        assert_eq!(ed.enderecos.len(), 2);
        assert_eq!(ed.enderecos[0].cidade, "Uberlandia", "outro CEP nao muda");
        assert_eq!(ed.enderecos[1].numero, "12A", "o numero digitado fica");
        assert_eq!(ed.enderecos[1].logradouro, "Praça da Sé");
        // sem linha do mesmo CEP, a vazia e' usada
        let mut ed = empresa_sem_endereco();
        ed.enderecos = vec![Endereco::default()];
        ed.usar_empresa(&achada());
        assert_eq!(ed.enderecos.len(), 1);
        assert_eq!(ed.enderecos[0].bairro, "Sé");
        // a empresa sem endereco nao cria linha
        let mut ed = empresa_sem_endereco();
        let mut e = achada();
        e.endereco = EnderecoConsultado::default();
        assert_eq!(ed.usar_empresa(&e), 1);
        assert!(ed.enderecos.is_empty());
    }

    #[test]
    fn usar_o_endereco_do_cep_nao_apaga_o_que_foi_digitado() {
        let mut linha = Endereco {
            cep: "01001000".into(),
            logradouro: "Praca da Se, lado par".into(),
            ..Default::default()
        };
        let n = usar_endereco(&mut linha, &achada().endereco);
        assert_eq!(linha.cep, "01001000", "o CEP digitado fica como estava");
        assert_eq!(linha.logradouro, "Praca da Se, lado par");
        assert_eq!((linha.bairro.as_str(), linha.uf.as_str()), ("Sé", "SP"));
        assert_eq!(n, 4, "numero, bairro, cidade e uf");
    }

    #[test]
    fn so_os_campos_que_mudaram_vao_e_o_oculto_nunca() {
        use crm360_tipos::campo::{TipoCampo, ValorCampo};
        let campo = |chave: &str, valor: &str, oculto: bool| ValorCampo {
            chave: chave.into(),
            tipo: TipoCampo::Texto,
            valor: valor.into(),
            oculto,
            ..Default::default()
        };
        let mut f = ficha(TipoPessoa::Fisica);
        f.campos = vec![
            campo("apelido", "Leninha", false),
            campo("time", "", false),
            campo("renda", "", true),
        ];
        let mut ed = Edicao::da_ficha(&f);
        assert!(ed.entrada(false).campos.is_empty(), "nada mudou, nada vai");
        ed.mudar_campo("time", "Galo".into());
        ed.mudar_campo("apelido", String::new());
        ed.mudar_campo("renda", "999".into());
        let vai = ed.entrada(false).campos;
        let pares: Vec<(&str, &str)> = vai.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(pares, [("apelido", ""), ("time", "Galo")]);
    }
}
