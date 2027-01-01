// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! O que foi digitado e ainda nao foi salvo, acima das telas: a sessao venceu ou a pessoa foi a outra tela, e ao voltar
//! o texto esta' la'. Some ao gravar, ao cancelar, ao sair e quando entra outro usuario.

use std::collections::BTreeMap;
use std::rc::Rc;

use dioxus::prelude::*;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

/// Cada caixa que difere do gravado, pela chave dela. A chave leva o registro e, quando a caixa edita algo que ja'
/// existe, a revisao: o digitado sobre uma versao nao se cola por cima de outra.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Digitados(BTreeMap<String, Value>);

impl Digitados {
    fn ler<T: DeserializeOwned>(&self, chave: &str) -> Option<T> {
        let v = self.0.get(chave)?;
        // CALADO-OK: quem gravou foi a mesma caixa, com o mesmo tipo; sem ler, ela abre com o gravado
        serde_json::from_value(v.clone()).ok()
    }

    /// Guarda o valor da caixa; igual ao gravado (`base`), nao ha' o que guardar. `false` = nada mudou aqui.
    fn guardar<T: PartialEq + Serialize>(&mut self, chave: &str, valor: &T, base: &T) -> bool {
        let novo = if valor == base {
            None
        } else {
            // CALADO-OK: texto, marca e escolha sempre viram JSON; a caixa na tela nao depende disto
            serde_json::to_value(valor).ok()
        };
        if self.0.get(chave) == novo.as_ref() {
            return false;
        }
        match novo {
            Some(v) => self.0.insert(chave.to_string(), v),
            None => self.0.remove(chave),
        };
        true
    }

    /// Gravou ou desistiu: esquece as caixas que comecam por `prefixo`.
    pub(crate) fn esquecer(&mut self, prefixo: &str) {
        self.0.retain(|k, _| !k.starts_with(prefixo));
    }

    /// Troca o texto guardado na `chave` (vazio = esquece).
    pub(crate) fn mudar_texto(&mut self, chave: &str, muda: impl FnOnce(&str) -> String) {
        if let Some(Value::String(t)) = self.0.get(chave) {
            let novo = muda(t);
            self.guardar(chave, &novo, &String::new());
        }
    }

    /// Do `registro`, so' fica o que comeca por `esta`. `true` = esqueceu alguma coisa.
    fn so_a_revisao(&mut self, registro: &str, esta: &str) -> bool {
        let antes = self.0.len();
        let dele = format!("{registro}-");
        self.0
            .retain(|k, _| !k.starts_with(&dele) || k.starts_with(esta));
        self.0.len() != antes
    }

    /// Ha' algo digitado numa caixa que comeca por `prefixo` (o formulario abre de novo sozinho).
    pub(crate) fn tem(&self, prefixo: &str) -> bool {
        self.0.keys().any(|k| k.starts_with(prefixo))
    }

    /// Nada esperando ser salvo.
    pub(crate) fn vazio(&self) -> bool {
        self.0.is_empty()
    }
}

/// Como `use_signal`, para o que a pessoa digita ou escolhe num formulario: nasce do que ficou guardado na `chave` (ou de
/// `inicial`) e cada mudanca fica guardada acima da tela. Senha e segredo nao usam isto.
pub(crate) fn use_digitado<T>(chave: impl Into<String>, inicial: impl FnOnce() -> T) -> Signal<T>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + 'static,
{
    let mut digitados = use_context::<Signal<Digitados>>();
    let (valor, chave, base) = use_hook(|| {
        let chave: String = chave.into();
        let base = inicial();
        let valor = digitados.peek().ler(&chave).unwrap_or_else(|| base.clone());
        (Signal::new(valor), Rc::new(chave), Rc::new(base))
    });
    use_effect(move || {
        let agora = valor.read();
        // so' escreve quando muda: quem le os guardados redesenha
        let mut copia = digitados.peek().clone();
        if copia.guardar(&chave, &*agora, &*base) {
            digitados.set(copia);
        }
    });
    valor
}

/// O comeco das chaves de quem edita um registro que ja' existe: o registro e a revisao carregada. O que ficou digitado
/// sobre outra revisao se esquece: nao se cola por cima do que outra pessoa gravou.
pub(crate) fn use_revisao(registro: &str, rev: i64) -> String {
    let mut digitados = use_context::<Signal<Digitados>>();
    use_hook(|| {
        let esta = format!("{registro}-{rev}-");
        let mut copia = digitados.peek().clone();
        if copia.so_a_revisao(registro, &esta) {
            digitados.set(copia);
        }
        esta
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn guarda_o_que_difere_do_gravado_e_esquece_por_prefixo() {
        let mut d = Digitados::default();
        assert!(d.vazio());
        assert!(!d.guardar("nota-7", &String::new(), &String::new()));
        assert!(d.guardar("nota-7", &"ligar".to_string(), &String::new()));
        // igual ao que ja' esta' guardado: nada a escrever
        assert!(!d.guardar("nota-7", &"ligar".to_string(), &String::new()));
        assert_eq!(d.ler::<String>("nota-7").as_deref(), Some("ligar"));
        assert_eq!(d.ler::<String>("nota-70"), None);
        assert!(d.guardar("canal-3-1-ativo", &true, &false));
        assert!(d.guardar("canal-3-1-nome", &"Loja".to_string(), &"Site".to_string()));
        assert!(d.tem("canal-3-"));
        // o mesmo canal na mesma revisao fica; outro canal nao se mexe; a revisao velha some
        assert!(!d.so_a_revisao("canal-3", "canal-3-1-"));
        assert!(!d.so_a_revisao("canal", "canal-3-"));
        assert!(d.guardar("canal-3-2-nome", &"Novo".to_string(), &String::new()));
        assert!(d.so_a_revisao("canal-3", "canal-3-1-"));
        assert!(d.tem("canal-3-1-nome") && !d.tem("canal-3-2-"));
        d.esquecer("canal-3-");
        assert!(!d.tem("canal-3-") && d.tem("nota-7"));
        d.mudar_texto("nota-7", |t| format!("{t} amanha"));
        assert_eq!(d.ler::<String>("nota-7").as_deref(), Some("ligar amanha"));
        // voltou ao gravado: nao ha' mais o que salvar
        assert!(d.guardar("nota-7", &String::new(), &String::new()));
        assert!(d.vazio());
    }
}
