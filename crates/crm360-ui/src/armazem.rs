// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O armazenamento deste navegador, so' para conveniencia de quem usa (barra recolhida, cartao dispensado). Pode
//! faltar (janela privada, dado bloqueado): ler devolve `None` e gravar nao faz nada, e a tela segue no padrao.

/// O valor guardado na chave, se houver e se o navegador deixar ler.
#[cfg(target_arch = "wasm32")]
pub(crate) fn ler(chave: &str) -> Option<String> {
    web_sys::window()
        .and_then(|j| j.local_storage().ok().flatten())
        .and_then(|s| s.get_item(chave).ok().flatten())
}

/// Guarda o valor; sem armazenamento, a escolha vale so' ate' recarregar.
#[cfg(target_arch = "wasm32")]
pub(crate) fn gravar(chave: &str, valor: &str) {
    if let Some(s) = web_sys::window().and_then(|j| j.local_storage().ok().flatten()) {
        let _ = s.set_item(chave, valor);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn ler(chave: &str) -> Option<String> {
    let _ = chave;
    None
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn gravar(chave: &str, valor: &str) {
    let _ = (chave, valor);
}
