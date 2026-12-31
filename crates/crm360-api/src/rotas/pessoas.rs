// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pessoas, a ficha 360, a linha do tempo e a conferencia de duplicidade.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use crm360_core::tempo;
use crm360_core::{atencao, pessoa, usuario, visto};
use crm360_tipos::acesso::Permissao;
use crm360_tipos::atencao::Atencao;
use crm360_tipos::erro::Envelope;
use crm360_tipos::pessoa::{
    BuscaEventos, BuscaPessoas, ContagemPessoas, Etiqueta, Evento, Ficha, Gravado, NovaNota,
    Pagina, Parecida, PedidoParecidas, PessoaEntrada, PessoaResumo, Responsavel, Revisao,
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::{limitar_busca_inteira, Consulta, Criado};
use crate::caminho::Caminho;
use crate::erro::{Corpo, CorpoInteiro, Res, ResLimitada};
use crate::logado::Logado;
use crate::Estado;

pub(crate) fn rotas() -> OpenApiRouter<Estado> {
    OpenApiRouter::new()
        .routes(routes!(listar_pessoas, criar_pessoa))
        .routes(routes!(contar_pessoas))
        .routes(routes!(ficha, alterar_pessoa, excluir_pessoa))
        .routes(routes!(atencao_da_ficha))
        .routes(routes!(eventos))
        .routes(routes!(nota))
        .routes(routes!(parecidas))
        .routes(routes!(etiquetas))
        .routes(routes!(responsaveis))
}

/// As etiquetas em uso nas fichas vivas, da mais usada para a menos, com quantas fichas cada uma tem.
#[utoipa::path(get, path = "/etiquetas", tag = "pessoas",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Etiqueta>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn etiquetas(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Vec<Etiqueta>>> {
    s.exigir(Permissao::PessoaLer)?;
    Ok(Json(pessoa::etiquetas(&e.banco).await?))
}

/// Os usuarios ativos que podem ser responsaveis por uma pessoa (so' id e nome).
#[utoipa::path(get, path = "/responsaveis", tag = "pessoas",
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Responsavel>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn responsaveis(State(e): State<Estado>, Logado(s): Logado) -> Res<Json<Vec<Responsavel>>> {
    s.exigir(Permissao::PessoaLer)?;
    Ok(Json(usuario::responsaveis(&e.banco).await?))
}

/// A lista de pessoas, das mais novas para as mais antigas. Contatos mascarados para quem nao ve dado pessoal; para
/// quem ve, a pagina fica na trilha de quem viu (usuario, dia, quantas linhas). Com `segmento_id`, so' quem atende o
/// segmento, rodado com a permissao de quem pede (404 se nao ve o segmento; 409 `segmento.orfao` ou
/// `segmento.oculto` se ele nao roda).
#[utoipa::path(get, path = "/pessoas", tag = "pessoas", params(BuscaPessoas),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Pagina<PessoaResumo>),
        (status = 409, body = Envelope, description = "segmento.orfao ou segmento.oculto"),
        (status = 404, body = Envelope, description = "segmento que quem pede nao ve"),
        (status = 429, body = Envelope, description = "pessoa.muitas_buscas"),
        (status = 422, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn listar_pessoas(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(busca): Consulta<BuscaPessoas>,
) -> ResLimitada<Json<Pagina<PessoaResumo>>> {
    s.exigir(Permissao::PessoaLer)?;
    limitar_busca_inteira(&e, &s, &busca.texto)?;
    let agora = tempo::agora();
    let p = pessoa::listar_de(&e.banco, &busca, &s.quem(), agora).await?;
    if s.visao().ver_pii {
        visto::lista(&e.banco, s.eu.id, p.itens.len() as i64, agora).await?;
    }
    Ok(Json(p))
}

/// Quantas pessoas o filtro da lista pega (o mesmo filtro de `GET /pessoas`, sem cursor nem limite): o numero que a
/// lista mostra quando abre de um cartao do painel. So' numero, nada de dado pessoal.
#[utoipa::path(get, path = "/pessoas/contagem", tag = "pessoas", params(BuscaPessoas),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = ContagemPessoas),
        (status = 409, body = Envelope, description = "segmento.orfao ou segmento.oculto"),
        (status = 404, body = Envelope, description = "segmento que quem pede nao ve"),
        (status = 429, body = Envelope, description = "pessoa.muitas_buscas"),
        (status = 422, body = Envelope, description = "pessoa.data_invalida, .periodo_invertido; filtro de campo"),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn contar_pessoas(
    State(e): State<Estado>,
    Logado(s): Logado,
    Consulta(busca): Consulta<BuscaPessoas>,
) -> ResLimitada<Json<ContagemPessoas>> {
    s.exigir(Permissao::PessoaLer)?;
    limitar_busca_inteira(&e, &s, &busca.texto)?;
    let pessoas = pessoa::contar_de(&e.banco, &busca, &s.quem(), tempo::agora()).await?;
    Ok(Json(ContagemPessoas { pessoas }))
}

/// Cadastra uma pessoa. Telefone ou e-mail de outra ficha devolve 409 com as parecidas; reenviar com
/// `ignorar_parecidas` grava assim mesmo.
#[utoipa::path(post, path = "/pessoas", tag = "pessoas", request_body = PessoaEntrada,
    security(("cookie" = []), ("token" = [])),
    responses(
        (status = 201, body = Gravado),
        (status = 409, body = Envelope, description = "geral.duplicidade, com as parecidas"),
        (status = 422, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn criar_pessoa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(entrada): Corpo<PessoaEntrada>,
) -> Res<(StatusCode, Json<Gravado>)> {
    s.exigir(Permissao::PessoaEscrever)?;
    let g = pessoa::salvar(&e.banco, None, entrada, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(g)))
}

/// A ficha 360. Para quem nao ve dado pessoal, mascarada e sem o texto livre; para quem ve, fica na trilha de quem
/// viu (usuario, ficha, dia).
#[utoipa::path(get, path = "/pessoas/{id}", tag = "pessoas", params(("id" = i64, Path, description = "Id da pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Ficha), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn ficha(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Ficha>> {
    s.exigir(Permissao::PessoaLer)?;
    let agora = tempo::agora();
    let f = pessoa::ficha(&e.banco, id, s.visao(), agora).await?;
    if !f.mascarado {
        visto::ficha(&e.banco, s.eu.id, id, agora).await?;
    }
    Ok(Json(f))
}

/// "Atencao agora" da ficha: tarefas atrasadas da pessoa, negocios abertos com a previsao vencida ou parados (so'
/// para quem le negocios) e a pessoa sem contato ha' 30 dias ou mais.
#[utoipa::path(get, path = "/pessoas/{id}/atencao", tag = "pessoas", params(("id" = i64, Path, description = "Id da pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Atencao), (status = 404, body = Envelope), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn atencao_da_ficha(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
) -> Res<Json<Atencao>> {
    s.exigir(Permissao::PessoaLer)?;
    let com_negocios = s.eu.perfil.pode(Permissao::NegocioLer);
    Ok(Json(
        atencao::da_pessoa(&e.banco, id, tempo::agora(), com_negocios).await?,
    ))
}

/// Altera a ficha. `rev` = a revisao que a tela carregou: se outra pessoa gravou antes, 409 e nada muda.
#[utoipa::path(put, path = "/pessoas/{id}", tag = "pessoas", request_body = PessoaEntrada,
    params(("id" = i64, Path, description = "Id da pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses(
        (status = 200, body = Gravado),
        (status = 409, body = Envelope, description = "geral.conflito ou geral.duplicidade"),
        (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn alterar_pessoa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    CorpoInteiro(entrada): CorpoInteiro<PessoaEntrada>,
) -> Res<Json<Gravado>> {
    s.exigir(Permissao::PessoaEscrever)?;
    Ok(Json(
        pessoa::salvar(&e.banco, Some(id), entrada, &s.autor()).await?,
    ))
}

/// Exclui a ficha (exclusao logica: a historia fica e o documento fica livre).
#[utoipa::path(delete, path = "/pessoas/{id}", tag = "pessoas",
    params(("id" = i64, Path, description = "Id da pessoa"), Revisao),
    security(("cookie" = []), ("token" = [])),
    responses((status = 204), (status = 409, body = Envelope), (status = 404, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn excluir_pessoa(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(r): Consulta<Revisao>,
) -> Res<StatusCode> {
    s.exigir(Permissao::PessoaExcluir)?;
    pessoa::excluir(&e.banco, id, r.rev, &s.autor()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A linha do tempo, do mais novo para o mais antigo, por cursor.
#[utoipa::path(get, path = "/pessoas/{id}/eventos", tag = "pessoas",
    params(("id" = i64, Path, description = "Id da pessoa"), BuscaEventos),
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Pagina<Evento>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn eventos(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Consulta(b): Consulta<BuscaEventos>,
) -> Res<Json<Pagina<Evento>>> {
    s.exigir(Permissao::PessoaLer)?;
    let limite = if b.limite <= 0 { 50 } else { b.limite };
    Ok(Json(
        pessoa::eventos_filtrados(
            &e.banco,
            id,
            b.grupo,
            b.registro,
            b.antes_de,
            limite,
            s.visao(),
        )
        .await?,
    ))
}

/// Anota na linha do tempo, com o meio (`tipo`: ligacao, whatsapp, email, reuniao, visita; sem ele, nota). Todo
/// registro conta como contato com a pessoa.
#[utoipa::path(post, path = "/pessoas/{id}/notas", tag = "pessoas", request_body = NovaNota,
    params(("id" = i64, Path, description = "Id da pessoa")),
    security(("cookie" = []), ("token" = [])),
    responses((status = 201, body = Criado), (status = 422, body = Envelope), (status = 404, body = Envelope),
        (status = 409, body = Envelope),
        (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn nota(
    State(e): State<Estado>,
    Logado(s): Logado,
    Caminho(id): Caminho<i64>,
    Corpo(n): Corpo<NovaNota>,
) -> Res<(StatusCode, Json<Criado>)> {
    s.exigir(Permissao::PessoaEscrever)?;
    let id = pessoa::registro(&e.banco, id, &n.texto, n.tipo, &n.chave_pedido, &s.autor()).await?;
    Ok((StatusCode::CREATED, Json(Criado { id })))
}

/// Fichas que parecem ser a mesma pessoa (documento, telefone em qualquer grafia, e-mail), para avisar enquanto
/// a pessoa digita; depois delas, as de nome parecido pelo som (`duplicidade.nome`), so' como aviso: nome nunca
/// barra o cadastro. So' para quem cadastra: para quem so' le, devolver o nome a partir do documento ou do telefone
/// desfaria a mascara.
#[utoipa::path(post, path = "/pessoas/parecidas", tag = "pessoas", request_body = PedidoParecidas,
    security(("cookie" = []), ("token" = [])),
    responses((status = 200, body = Vec<Parecida>), (status = 401, body = Envelope), (status = 403, body = Envelope)))]
async fn parecidas(
    State(e): State<Estado>,
    Logado(s): Logado,
    Corpo(p): Corpo<PedidoParecidas>,
) -> Res<Json<Vec<Parecida>>> {
    s.exigir(Permissao::PessoaEscrever)?;
    let mut v = pessoa::parecidas(&e.banco, &p.documento, &p.contatos, p.excluir).await?;
    for n in pessoa::nomes_parecidos(&e.banco, &p.nome, p.excluir).await? {
        if !v.iter().any(|x| x.id == n.id) {
            v.push(n);
        }
    }
    Ok(Json(v))
}
