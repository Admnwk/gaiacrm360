// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Usuarios, perfis, permissoes e sessao.

use serde::{Deserialize, Serialize};

/// O perfil de um usuario. As permissoes de cada um estao em [`Perfil::pode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Perfil {
    /// Tudo, inclusive usuarios.
    Administrador,
    /// Tudo do negocio e a trilha de auditoria; nao mexe em usuario.
    Gestor,
    /// Cadastra e atende pessoas; ve dado pessoal; nao exclui.
    Vendedor,
    /// So' le, com dado pessoal mascarado.
    Consulta,
}

/// O cabecalho do pedido que a tela faz sozinha, sem ninguem mexer (o numero do menu, a cada minuto): nao conta como uso da
/// sessao.
pub const CABECALHO_SEM_USO: &str = "x-crm360-sem-uso";

/// O que se pode fazer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Permissao {
    /// Ver a lista, a ficha e a linha do tempo.
    PessoaLer,
    /// Cadastrar, alterar e anotar.
    PessoaEscrever,
    /// Excluir ficha.
    PessoaExcluir,
    /// Ver documento, nascimento e contatos sem mascara.
    DadoPessoalVer,
    /// Criar, alterar, desbloquear e redefinir senha de usuario.
    UsuarioGerir,
    /// Ler a trilha de auditoria (acessos e mudancas de usuario).
    TrilhaLer,
    /// Ver o quadro, os negocios e a configuracao do funil.
    NegocioLer,
    /// Abrir, alterar, mover, ganhar, perder e reabrir negocio.
    NegocioEscrever,
    /// Excluir negocio.
    NegocioExcluir,
    /// Criar e mudar funis, etapas e motivos de perda.
    FunilConfigurar,
    /// Criar tarefa para si e mexer nas tarefas de que e' responsavel ou que criou.
    TarefaEscrever,
    /// Dar tarefa a outro usuario e mexer em qualquer tarefa.
    TarefaDeTodos,
    /// Ver a fila de entrada e decidir: aceitar, juntar a uma ficha, descartar, reabrir.
    EntradaTriar,
    /// Criar e mudar os canais de entrada (formulario, webhook), ligar e girar o segredo.
    EntradaConfigurar,
    /// Importar planilha de pessoas e desfazer a importacao.
    PessoaImportar,
    /// Exportar as pessoas em planilha (com o dado pessoal sem mascara).
    PessoaExportar,
    /// Mesclar duas fichas da mesma pessoa e desfazer a mescla.
    PessoaMesclar,
    /// Ver os backups, fazer um agora e mudar quantos guardar. So' o administrador: o backup leva o banco inteiro.
    BackupGerir,
    /// Criar e mudar as finalidades (base legal, registro da operacao) e publicar o texto do consentimento.
    FinalidadeGerir,
    /// Registrar e responder os pedidos do titular (LGPD art. 18) e exportar tudo o que o sistema tem da pessoa.
    TitularAtender,
    /// Anonimizar a pessoa a pedido dela (eliminacao). So' o administrador: nao tem volta.
    TitularAnonimizar,
    /// Ler e escrever o livro de incidentes de seguranca e os dados do controlador que vao na comunicacao.
    IncidenteGerir,
    /// Criar e mudar os avisos para outro sistema (webhook de saida), ligar, girar o segredo, testar e ver as
    /// entregas. So' o administrador: o endereco e' escolhido por quem cadastra e o aviso leva dado para fora.
    IntegracaoGerir,
    /// Criar e mudar os campos customizados da ficha. So' o administrador: o campo `sensivel` decide o que o perfil
    /// consulta ve.
    CampoConfigurar,
    /// Criar e mudar os modelos de mensagem do WhatsApp (o texto e a finalidade de cada um).
    ModeloGerir,
    /// Arquivar o segmento compartilhado de outro usuario. So' o administrador: o segmento pessoal e' de quem o
    /// criou, e so' quem criou altera.
    SegmentoDeTodos,
    /// Ver no painel os numeros de cada pessoa da equipe lado a lado. Gestor e administrador: comparar quem vende e'
    /// de quem gerencia.
    PainelEquipe,
    /// Carregar e remover os dados de exemplo. So' o administrador: quem configura o sistema.
    ExemploGerir,
}

impl Perfil {
    /// Todos.
    pub const TODOS: [Perfil; 4] = [
        Perfil::Administrador,
        Perfil::Gestor,
        Perfil::Vendedor,
        Perfil::Consulta,
    ];

    /// O codigo gravado no banco e usado na API.
    pub fn codigo(self) -> &'static str {
        match self {
            Perfil::Administrador => "administrador",
            Perfil::Gestor => "gestor",
            Perfil::Vendedor => "vendedor",
            Perfil::Consulta => "consulta",
        }
    }

    /// O inverso de [`Perfil::codigo`].
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|p| p.codigo() == codigo)
    }

    /// A matriz de permissao, num lugar so'. A interface usa a mesma funcao para esconder o que o perfil nao faz.
    pub fn pode(self, p: Permissao) -> bool {
        use Permissao::*;
        match self {
            Perfil::Administrador => true,
            Perfil::Gestor => !matches!(
                p,
                UsuarioGerir
                    | BackupGerir
                    | TitularAnonimizar
                    | IntegracaoGerir
                    | CampoConfigurar
                    | SegmentoDeTodos
                    | ExemploGerir
            ),
            Perfil::Vendedor => matches!(
                p,
                PessoaLer
                    | PessoaEscrever
                    | DadoPessoalVer
                    | NegocioLer
                    | NegocioEscrever
                    | TarefaEscrever
                    | EntradaTriar
            ),
            Perfil::Consulta => matches!(p, PessoaLer | NegocioLer),
        }
    }
}

/// Login e senha.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Entrar {
    /// Login (sem diferenciar maiuscula).
    pub login: String,
    /// Senha.
    pub senha: String,
}

debug_sem_segredo!(Entrar { login ; senha });

/// Quem esta logado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Eu {
    /// Id do usuario.
    pub id: i64,
    /// Login.
    pub login: String,
    /// Nome.
    pub nome: String,
    /// Perfil.
    pub perfil: Perfil,
    /// `true` = a senha e' provisoria: enquanto nao trocar, so' a troca de senha funciona.
    pub trocar_senha: bool,
    /// O fuso da organizacao, em minutos a partir do UTC (Brasilia = -180): a interface mostra data e hora nele,
    /// o mesmo que define "hoje" e "dias sem contato".
    pub fuso_minutos: i32,
}

/// O aviso da tela de entrar, lido antes do login.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AvisoEntrada {
    /// `true` = o pedido veio do proprio computador do servidor e ha' administrador ativo com a senha provisoria
    /// ainda sem trocar: a tela lembra que essa senha esta na janela do servidor.
    pub senha_na_janela: bool,
}

/// Os primeiros passos de quem configura o sistema, tirados do que o banco ja' tem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PrimeirosPassos {
    /// Ha' outro usuario ativo alem do primeiro.
    pub equipe: bool,
    /// Ha' ao menos uma pessoa cadastrada (nao excluida, e nao de exemplo).
    pub pessoas: bool,
    /// Ha' ao menos um negocio (nao excluido, e nao de exemplo).
    pub negocios: bool,
    /// Quantas fichas de exemplo estao no sistema.
    #[serde(default)]
    pub exemplos: i64,
}

/// Troca da propria senha.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TrocaSenha {
    /// A senha de agora.
    pub atual: String,
    /// A nova.
    pub nova: String,
}

debug_sem_segredo!(TrocaSenha {  ; atual, nova });

/// Um usuario, na lista da administracao.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Usuario {
    /// Id.
    pub id: i64,
    /// Login.
    pub login: String,
    /// Nome.
    pub nome: String,
    /// Perfil.
    pub perfil: Perfil,
    /// Ativo.
    pub ativo: bool,
    /// A senha e' provisoria.
    pub trocar_senha: bool,
    /// Bloqueado por senha errada ate' (UTC); vazio = livre.
    pub bloqueado_ate: Option<String>,
    /// O e-mail que recebe os avisos (vazio = nao recebe).
    #[serde(default)]
    pub email: Option<String>,
    /// Revisao.
    pub rev: i64,
}

/// Usuario novo (a senha nasce provisoria: o usuario troca no primeiro acesso).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NovoUsuario {
    /// Login: letras minusculas, digitos, ponto, traco, sublinhado e arroba.
    pub login: String,
    /// Nome.
    pub nome: String,
    /// Perfil.
    pub perfil: Perfil,
    /// Senha provisoria. Vazia ou ausente = o sistema sorteia e devolve na resposta.
    #[serde(default)]
    pub senha: String,
    /// O e-mail que recebe os avisos. Vazio ou ausente = nenhum.
    #[serde(default)]
    pub email: String,
}

debug_sem_segredo!(NovoUsuario { login, nome, perfil, email ; senha });

/// O usuario criado. `senha` so' vem quando o sistema a sorteou: e' mostrada UMA vez.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UsuarioCriado {
    /// Id.
    pub id: i64,
    /// A senha provisoria sorteada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub senha: Option<String>,
}

debug_sem_segredo!(UsuarioCriado { id ; senha });

/// Alteracao de usuario pela administracao.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlteraUsuario {
    /// Nome.
    pub nome: String,
    /// Perfil.
    pub perfil: Perfil,
    /// Ativo.
    pub ativo: bool,
    /// O e-mail: ausente mantem o gravado; vazio apaga.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// A revisao que a tela carregou.
    pub rev: i64,
}

/// Senha provisoria gerada pelo sistema, mostrada uma vez.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SenhaProvisoria {
    /// A senha.
    pub senha: String,
}

debug_sem_segredo!(SenhaProvisoria {  ; senha });

/// O resultado de entrar. O navegador recebe a sessao num cookie `HttpOnly` e nao precisa do token; o token no
/// corpo e' para o cliente que nao usa cookie (aplicativo, integracao), que o manda em `Authorization: Bearer`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SessaoAberta {
    /// Quem entrou.
    pub eu: Eu,
    /// O token da sessao.
    pub token: String,
}

debug_sem_segredo!(SessaoAberta { eu ; token });

/// O filtro da trilha de auditoria.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaTrilha {
    /// `usuario` (acessos e mudancas de usuario), `pessoa` (fichas) ou `sensivel` (o que tira dado pessoal do sistema
    /// ou o troca inteiro: exportar, anonimizar, fazer e restaurar backup); vazio = tudo.
    pub alvo: Option<String>,
    /// So' o que este usuario fez.
    pub usuario_id: Option<i64>,
    /// O cursor devolvido pela pagina anterior.
    pub antes_de: Option<i64>,
    /// Quantos por pagina (1 a 200; 0 = 50).
    pub limite: i64,
}

/// O filtro de quem viu dado pessoal sem mascara.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaVistos {
    /// So' o que este usuario viu.
    pub usuario_id: Option<i64>,
    /// So' quem viu esta ficha.
    pub pessoa_id: Option<i64>,
    /// Desde este dia, `AAAA-MM-DD` (no fuso da organizacao).
    pub desde: Option<String>,
    /// Ate' este dia, `AAAA-MM-DD`.
    pub ate: Option<String>,
}

/// Uma ficha vista sem mascara por um usuario num dia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct VistoFicha {
    /// O dia, `AAAA-MM-DD`, no fuso da organizacao.
    pub dia: String,
    /// Quem viu.
    pub usuario_id: i64,
    /// O nome de quem viu.
    pub usuario_nome: String,
    /// A ficha.
    pub pessoa_id: i64,
    /// O nome da ficha (o marcador, se ela foi anonimizada depois).
    pub pessoa_nome: String,
    /// Quantas vezes abriu a ficha no dia.
    pub vezes: i64,
    /// A primeira vez no dia (UTC).
    pub primeiro_em: String,
    /// A ultima vez no dia (UTC).
    pub ultimo_em: String,
}

/// A lista de pessoas vista sem mascara por um usuario num dia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct VistoLista {
    /// O dia, `AAAA-MM-DD`, no fuso da organizacao.
    pub dia: String,
    /// Quem viu.
    pub usuario_id: i64,
    /// O nome de quem viu.
    pub usuario_nome: String,
    /// Quantas paginas da lista pediu.
    pub consultas: i64,
    /// Quantas linhas, somadas, vieram com contato sem mascara.
    pub linhas: i64,
    /// A primeira vez no dia (UTC).
    pub primeiro_em: String,
    /// A ultima vez no dia (UTC).
    pub ultimo_em: String,
}

/// Uma entrada da fila (o que alguem mandou pelo site ou por outro sistema) vista por um usuario num dia: a fila
/// mostra o contato de quem mandou a quem tria.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct VistoEntrada {
    /// O dia, `AAAA-MM-DD`, no fuso da organizacao.
    pub dia: String,
    /// Quem viu.
    pub usuario_id: i64,
    /// O nome de quem viu.
    pub usuario_nome: String,
    /// A entrada.
    pub entrada_id: i64,
    /// O nome de quem mandou (o marcador, se a entrada foi anonimizada depois).
    pub entrada_nome: String,
    /// A ficha em que a entrada virou ou foi juntada, se ja' foi decidida assim.
    pub pessoa_id: Option<i64>,
    /// Quantas vezes a entrada veio na tela no dia.
    pub vezes: i64,
    /// A primeira vez no dia (UTC).
    pub primeiro_em: String,
    /// A ultima vez no dia (UTC).
    pub ultimo_em: String,
}

/// Quem viu dado pessoal sem mascara, do dia mais novo para o mais antigo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Vistos {
    /// As fichas abertas (ate' 500 linhas).
    pub fichas: Vec<VistoFicha>,
    /// A lista de pessoas (ate' 500 linhas); vazia quando o filtro e' por ficha.
    pub listas: Vec<VistoLista>,
    /// As entradas da fila (ate' 500 linhas); com filtro por ficha, as que viraram ou foram juntadas a ela.
    #[serde(default)]
    pub entradas: Vec<VistoEntrada>,
    /// `true` = havia mais linhas que o limite: estreite o filtro.
    pub cortado: bool,
}

#[cfg(test)]
mod testes_do_debug {
    use super::*;

    #[test]
    fn o_debug_do_pedido_nao_leva_a_senha() {
        let e = Entrar {
            login: "ana".into(),
            senha: "segredo-da-ana".into(),
        };
        assert_eq!(
            format!("{e:?}"),
            r#"Entrar { login: "ana", senha: "(oculto)" }"#
        );
        let t = TrocaSenha {
            atual: "segredo-da-ana".into(),
            nova: "outro-segredo".into(),
        };
        assert_eq!(
            format!("{t:?}"),
            r#"TrocaSenha { atual: "(oculto)", nova: "(oculto)" }"#
        );
        let s = crate::email::SalvaEmail {
            senha: Some("segredo-da-loja".into()),
            ..Default::default()
        };
        assert!(!format!("{s:?}").contains("segredo-da-loja"));
    }
}
