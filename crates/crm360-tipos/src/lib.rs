// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tipos que trafegam na API do gaiacrm360.
//!
//! O servidor e a interface usam os mesmos tipos, entao um campo novo aparece dos dois lados ou o build quebra.
//! Este crate so' tem dados: nenhuma regra, nenhum banco, nenhum transporte. A feature `openapi` acrescenta a
//! descricao dos tipos para o contrato da API.

/// Gera `TODOS`, `codigo` e `do_codigo` de um enum de codigos.
macro_rules! codigos {
    ($tipo:ident { $($v:ident => $c:literal),+ $(,)? }) => {
        impl $tipo {
            /// Todos, na ordem da tela.
            pub const TODOS: &'static [$tipo] = &[$($tipo::$v),+];

            /// O codigo gravado no banco e usado na API.
            pub fn codigo(self) -> &'static str {
                match self {
                    $($tipo::$v => $c),+
                }
            }

            /// O inverso de `codigo`.
            pub fn do_codigo(codigo: &str) -> Option<Self> {
                Self::TODOS.iter().copied().find(|v| v.codigo() == codigo)
            }
        }
    };
}

/// O `Debug` de um tipo com segredo: os campos do segundo grupo aparecem como `(oculto)`. Uma linha de registro com
/// `{:?}` do pedido nao leva a senha junto.
macro_rules! debug_sem_segredo {
    ($tipo:ident { $($claro:ident),* ; $($oculto:ident),+ }) => {
        impl std::fmt::Debug for $tipo {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                // o padrao inteiro: campo novo sem lugar aqui nao compila
                let Self { $($claro,)* $($oculto: _,)+ } = self;
                f.debug_struct(stringify!($tipo))
                    $(.field(stringify!($claro), $claro))*
                    $(.field(stringify!($oculto), &"(oculto)"))+
                    .finish()
            }
        }
    };
}

pub mod acesso;
pub mod anexo;
pub mod atencao;
pub mod backup;
pub mod busca;
pub mod campo;
pub mod consentimento;
pub mod consulta;
pub mod email;
pub mod entrada;
pub mod erro;
pub mod exemplo;
pub mod fuso;
pub mod importacao;
pub mod incidente;
pub mod lote;
pub mod mensagem;
pub mod mescla;
pub mod negocio;
pub mod painel;
pub mod pessoa;
pub mod rede;
pub mod saida;
pub mod segmento;
pub mod tarefa;
pub mod titular;
