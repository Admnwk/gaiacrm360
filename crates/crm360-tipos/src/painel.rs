// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O painel: os numeros do funil, das tarefas e das pessoas, ao vivo, num periodo comparado com o anterior.
//!
//! Dinheiro em centavos; percentual e variacao em milesimos inteiros (12,5% = 125), para nao haver arredondamento
//! diferente entre o servidor e a tela.

use serde::{Deserialize, Serialize};

use crate::negocio::{BuscaNegocios, EstadoNegocio};
use crate::pessoa::{BuscaPessoas, FaixaContato};

/// O periodo pedido. Os dias sao os da organizacao (o fuso da instalacao).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Periodo {
    /// So' hoje; compara com ontem.
    Hoje,
    /// Os ultimos 7 dias, hoje incluso; compara com os 7 antes.
    Dias7,
    /// Os ultimos 30 dias, hoje incluso; compara com os 30 antes.
    #[default]
    Dias30,
    /// Do dia 1 ate' hoje; compara com o dia 1 ate' o mesmo dia do mes anterior.
    Mes,
    /// O mes anterior inteiro; compara com o mes inteiro antes dele.
    MesAnterior,
    /// De `de` ate' `ate` (no maximo 366 dias, ate' hoje); compara com o mesmo numero de dias logo antes.
    Personalizado,
}

codigos!(Periodo {
    Hoje => "hoje",
    Dias7 => "dias7",
    Dias30 => "dias30",
    Mes => "mes",
    MesAnterior => "mes_anterior",
    Personalizado => "personalizado",
});

/// O filtro do painel.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
#[serde(default)]
pub struct BuscaPainel {
    /// O periodo.
    pub periodo: Periodo,
    /// So' no personalizado: o primeiro dia, `AAAA-MM-DD`.
    pub de: String,
    /// So' no personalizado: o ultimo dia, `AAAA-MM-DD`.
    pub ate: String,
    /// O funil do bloco do funil; vazio = o primeiro ativo.
    pub funil_id: Option<i64>,
    /// So' deste responsavel; vazio = de todos.
    pub responsavel_id: Option<i64>,
}

/// Um numero do periodo e o do periodo anterior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Medida {
    /// No periodo.
    pub atual: i64,
    /// No periodo anterior.
    pub anterior: i64,
    /// Quanto mudou, em milesimos do anterior (125 = +12,5%). Vazio quando o anterior e' zero e o atual nao: nao ha'
    /// base para o percentual.
    pub variacao: Option<i64>,
}

/// Os dias do periodo e do anterior.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Janela {
    /// O primeiro dia do periodo, `AAAA-MM-DD`.
    pub de: String,
    /// O ultimo dia do periodo.
    pub ate: String,
    /// O primeiro dia do periodo anterior.
    pub anterior_de: String,
    /// O ultimo dia do periodo anterior.
    pub anterior_ate: String,
}

/// Uma etapa do funil, agora.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EtapaPainel {
    /// A etapa.
    pub etapa_id: i64,
    /// O nome.
    pub nome: String,
    /// Negocios abertos nela.
    pub abertos: i64,
    /// A soma do valor deles, em centavos.
    pub valor_centavos: i64,
    /// Quantos deles estao parados (mais dias na etapa que o limite dela).
    pub parados: i64,
    /// O tempo na etapa das passagens que sairam dela no periodo (mudaram de etapa, ganharam ou perderam).
    #[serde(default)]
    pub tempo: TempoEtapa,
}

/// O tempo medio numa etapa: so' as passagens que ja' sairam dela, pelo dia em que sairam.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TempoEtapa {
    /// Passagens que sairam da etapa no periodo (o mesmo negocio pode passar mais de uma vez).
    pub passagens: i64,
    /// Quantos negocios fizeram essas passagens (o numero da lista que o tempo abre).
    pub negocios: i64,
    /// A media de segundos nelas; vazio sem passagem.
    pub media_segundos: Option<i64>,
    /// A mesma media no periodo anterior; vazio sem passagem.
    pub media_anterior_segundos: Option<i64>,
}

/// O funil, agora (nao depende do periodo).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FunilPainel {
    /// O funil mostrado; vazio quando nao ha' funil ativo.
    pub funil_id: Option<i64>,
    /// O nome dele.
    pub nome: String,
    /// As etapas ativas, na ordem; etapa sem negocio vem com zero.
    pub etapas: Vec<EtapaPainel>,
}

/// Negocios fechados no periodo (pela data em que fecharam).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Fechados {
    /// Ganhos.
    pub ganhos: Medida,
    /// Valor ganho, em centavos.
    pub ganhos_valor: Medida,
    /// Perdidos.
    pub perdidos: Medida,
    /// Valor perdido, em centavos.
    pub perdidos_valor: Medida,
    /// Ganhos sobre fechados, em milesimos; vazio sem negocio fechado no periodo.
    pub conversao: Option<i64>,
    /// A mesma conta no periodo anterior.
    pub conversao_anterior: Option<i64>,
}

/// Os negocios abertos no periodo e como estao agora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Coorte {
    /// Abertos no periodo.
    pub criados: i64,
    /// Destes, ganhos.
    pub ganhos: i64,
    /// Destes, perdidos.
    pub perdidos: i64,
    /// Destes, ainda abertos.
    pub abertos: i64,
    /// Ganhos sobre criados, em milesimos (nunca passa de 1000); vazio sem negocio criado.
    pub conversao: Option<i64>,
    /// `false` = ainda ha' negocio aberto e o periodo terminou ha' pouco: a conversao ainda vai mudar.
    pub madura: bool,
}

/// Um motivo de perda no periodo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PerdaPainel {
    /// O motivo.
    pub motivo_id: i64,
    /// O nome.
    pub nome: String,
    /// Quantos negocios.
    pub negocios: i64,
    /// A soma do valor, em centavos.
    pub valor_centavos: i64,
}

/// As tarefas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TarefasPainel {
    /// Abertas que ja' venceram, agora.
    pub vencidas: i64,
    /// Abertas para hoje que ainda nao venceram, agora.
    pub hoje: i64,
    /// Feitas no periodo.
    pub feitas: Medida,
}

/// Pessoas sem contato, por faixa de dias, agora (so' interessado, em negociacao e cliente).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContatoPainel {
    /// Contato real nos ultimos 7 dias.
    pub ate_7: i64,
    /// De 8 a 30 dias.
    pub de_8_a_30: i64,
    /// De 31 a 90 dias.
    pub de_31_a_90: i64,
    /// Mais de 90 dias.
    pub mais_de_90: i64,
    /// Nunca houve contato real.
    pub nunca: i64,
}

/// Uma origem de pessoa.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrigemPainel {
    /// O texto da origem; vazio = sem origem.
    pub origem: String,
    /// `true` = a soma das origens que nao couberam na lista.
    pub outras: bool,
    /// Pessoas cadastradas no periodo com esta origem.
    pub novas: i64,
    /// Negocios ganhos no periodo de pessoas com esta origem.
    pub ganhos: i64,
}

/// Um ponto da serie.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Ponto {
    /// O primeiro dia do ponto, `AAAA-MM-DD`.
    pub dia: String,
    /// Quantas.
    pub valor: i64,
}

/// Pessoas novas no periodo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NovasPainel {
    /// O total, comparado com o anterior.
    pub total: Medida,
    /// `true` = cada ponto e' uma semana (periodo de mais de 31 dias); `false` = cada ponto e' um dia.
    pub por_semana: bool,
    /// Os pontos, do primeiro ao ultimo; sem cadastro = zero.
    pub serie: Vec<Ponto>,
}

/// Uma pessoa da equipe (ou "sem responsavel").
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MembroPainel {
    /// O usuario; vazio = os sem responsavel.
    pub usuario_id: Option<i64>,
    /// O nome.
    pub nome: String,
    /// Negocios abertos agora.
    pub abertos: i64,
    /// Ganhos no periodo.
    pub ganhos: i64,
    /// Valor ganho no periodo, em centavos.
    pub ganhos_valor: i64,
    /// Perdidos no periodo.
    pub perdidos: i64,
    /// Tarefas abertas vencidas, agora.
    pub tarefas_vencidas: i64,
}

/// O painel.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Painel {
    /// Os dias do periodo e do anterior.
    pub janela: Janela,
    /// O funil, agora.
    pub funil: FunilPainel,
    /// Os fechados no periodo.
    pub fechados: Fechados,
    /// Os abertos no periodo e como estao.
    pub coorte: Coorte,
    /// As perdas do periodo por motivo, da maior para a menor.
    pub perdas: Vec<PerdaPainel>,
    /// As tarefas.
    pub tarefas: TarefasPainel,
    /// Dias sem contato, agora.
    pub contato: ContatoPainel,
    /// As origens das pessoas novas no periodo, da maior para a menor.
    pub origens: Vec<OrigemPainel>,
    /// Pessoas novas.
    pub novas: NovasPainel,
    /// `false` = quem pede nao compara a equipe (a lista `equipe` vem vazia).
    pub equipe_visivel: bool,
    /// Por pessoa da equipe, de quem tem mais ganho para quem tem menos.
    pub equipe: Vec<MembroPainel>,
    /// Como o funil do bloco `funil` estava em cada dia do periodo, do primeiro ao ultimo (vazio sem funil).
    pub historico: Vec<PontoFunil>,
}

/// O estoque do funil num dia: a ultima foto tirada nele; hoje, o funil de agora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FotoFunil {
    /// Negocios abertos.
    pub abertos: i64,
    /// A soma do valor deles, em centavos.
    pub valor_centavos: i64,
    /// Quantos deles estavam parados naquele dia.
    pub parados: i64,
}

/// Um dia do historico do funil.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PontoFunil {
    /// O dia, `AAAA-MM-DD`.
    pub dia: String,
    /// A foto do dia; vazio = o dia passou sem o programa no ar (sem foto, que nao e' zero).
    pub foto: Option<FotoFunil>,
}

/// O que cada numero do painel abre: o filtro da lista que da' o MESMO numero (mesma regra, mesmos dias, mesmo
/// responsavel). A tela usa estas funcoes e o teste do servidor confere o numero do painel contra a lista.
pub mod abrir {
    use super::*;

    fn negocios(responsavel: Option<i64>) -> BuscaNegocios {
        BuscaNegocios {
            responsavel_id: responsavel,
            ..Default::default()
        }
    }

    fn pessoas(responsavel: Option<i64>) -> BuscaPessoas {
        BuscaPessoas {
            responsavel_id: responsavel,
            ..Default::default()
        }
    }

    /// Fechados no periodo neste estado (ganhos ou perdidos, e o valor deles).
    pub fn fechados(j: &Janela, responsavel: Option<i64>, estado: EstadoNegocio) -> BuscaNegocios {
        BuscaNegocios {
            estado: Some(estado),
            fechado_de: j.de.clone(),
            fechado_ate: j.ate.clone(),
            ..negocios(responsavel)
        }
    }

    /// Perdidos no periodo por este motivo.
    pub fn perdas(j: &Janela, responsavel: Option<i64>, motivo_id: i64) -> BuscaNegocios {
        BuscaNegocios {
            motivo_perda_id: Some(motivo_id),
            ..fechados(j, responsavel, EstadoNegocio::Perdido)
        }
    }

    /// Abertos (criados) no periodo; com estado, so' os que estao nele agora.
    pub fn coorte(
        j: &Janela,
        responsavel: Option<i64>,
        estado: Option<EstadoNegocio>,
    ) -> BuscaNegocios {
        BuscaNegocios {
            estado,
            criado_de: j.de.clone(),
            criado_ate: j.ate.clone(),
            ..negocios(responsavel)
        }
    }

    /// Os parados de uma etapa, agora.
    pub fn parados(etapa_id: i64, responsavel: Option<i64>) -> BuscaNegocios {
        BuscaNegocios {
            estado: Some(EstadoNegocio::Aberto),
            etapa_id: Some(etapa_id),
            parado: true,
            ..negocios(responsavel)
        }
    }

    /// Os que sairam da etapa no periodo (o tempo medio dela).
    pub fn tempo(j: &Janela, responsavel: Option<i64>, etapa_id: i64) -> BuscaNegocios {
        BuscaNegocios {
            saiu_etapa_id: Some(etapa_id),
            saiu_de: j.de.clone(),
            saiu_ate: j.ate.clone(),
            ..negocios(responsavel)
        }
    }

    /// Uma celula da equipe: os abertos agora (estado aberto) ou os fechados no periodo (ganho/perdido) de um
    /// usuario, ou dos sem responsavel (`usuario` vazio).
    pub fn membro(j: &Janela, usuario: Option<i64>, estado: EstadoNegocio) -> BuscaNegocios {
        let mut b = match estado {
            EstadoNegocio::Aberto => BuscaNegocios {
                estado: Some(EstadoNegocio::Aberto),
                ..Default::default()
            },
            fechado => fechados(j, None, fechado),
        };
        b.responsavel_id = usuario;
        b.sem_responsavel = usuario.is_none();
        b
    }

    /// Pessoas cadastradas no periodo.
    pub fn novas(j: &Janela, responsavel: Option<i64>) -> BuscaPessoas {
        BuscaPessoas {
            criada_de: j.de.clone(),
            criada_ate: j.ate.clone(),
            ..pessoas(responsavel)
        }
    }

    /// Pessoas cadastradas no periodo com esta origem (vazia = sem origem).
    pub fn origem(j: &Janela, responsavel: Option<i64>, origem: &str) -> BuscaPessoas {
        BuscaPessoas {
            origem: Some(origem.to_string()),
            ..novas(j, responsavel)
        }
    }

    /// Pessoas nesta faixa de dias sem contato, agora.
    pub fn contato(faixa: FaixaContato, responsavel: Option<i64>) -> BuscaPessoas {
        BuscaPessoas {
            contato: Some(faixa),
            ..pessoas(responsavel)
        }
    }
}
