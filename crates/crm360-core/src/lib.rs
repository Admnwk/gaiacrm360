// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Nucleo do gaiacrm360: regras de CRM e de cliente 360.
//!
//! Este crate nao conhece transporte: nada de rede, de tela nem de linha de comando (o teste `arquitetura`
//! confere). Quem expoe as regras e' outro crate, que so' le a entrada, chama o nucleo e escreve a saida.
//!
//! Por onde comecar: [`banco::Banco`] abre o banco; [`pessoa`] e' o cadastro e a ficha 360, [`anexo`] o arquivo guardado nela e [`campo`] o campo customizado; [`sessao`] e
//! [`usuario`] sao o acesso; [`evento`] e' a linha do tempo e a trilha; [`funil`] e [`negocio`] sao o funil de
//! vendas; [`tarefa`] e' a agenda e a tela "Hoje"; [`entrada`] e' a fila do que chega de fora e a triagem;
//! [`consentimento`] e [`titular`] sao a LGPD (finalidades, consentimento, pedidos do titular, exportar e
//! anonimizar); [`mascara`] e' o que o perfil consulta ve e [`visto`], quem viu dado pessoal sem mascara;
//! [`pais`] guarda a regra de pais e [`mensagens`], todo texto que a pessoa le; [`saida`] e' a fila dos avisos para
//! outro sistema (webhook de saida) [`consulta`], a regra da consulta de CNPJ e CEP num servico publico, [`email`], o servidor de e-mail, e [`aviso_email`], os avisos por e-mail para a equipe.

mod acaso;
pub mod andamento;
pub mod anexo;
mod anotacao;
mod arquivo_ao_lado;
pub mod atencao;
pub mod aviso_email;
pub mod backup;
pub mod banco;
pub mod busca;
pub mod campo;
pub mod cofre;
pub mod configuracao;
pub mod consentimento;
pub mod consulta;
pub mod documento;
pub mod email;
pub mod entrada;
pub mod erro;
pub mod evento;
pub mod exemplo;
pub mod funil;
pub mod fuso;
pub mod importacao;
pub mod incidente;
pub mod lote;
pub mod mascara;
pub mod mensagem;
pub mod mensagens;
pub mod mescla;
pub mod negocio;
pub mod painel;
pub mod pais;
pub mod panico;
pub mod passos;
pub mod pessoa;
pub mod rede;
pub mod saida;
pub mod segmento;
pub mod senha;
pub mod sessao;
pub mod tarefa;
pub mod tempo;
pub mod texto;
pub mod titular;
pub mod usuario;
pub mod visto;
