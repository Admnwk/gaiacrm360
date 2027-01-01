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
pub(crate) struct Digitados {
    caixas: BTreeMap<String, Value>,
    /// Quantas vezes o guardado de cada caixa mudou por fora dela (gravou enquanto a pessoa estava noutra tela): a caixa
    /// que esta' na tela se acerta por aqui.
    por_fora: BTreeMap<String, u32>,
}

impl Digitados {
    fn ler<T: DeserializeOwned>(&self, chave: &str) -> Option<T> {
        let v = self.caixas.get(chave)?;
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
        if self.caixas.get(chave) == novo.as_ref() {
            return false;
        }
        match novo {
            Some(v) => self.caixas.insert(chave.to_string(), v),
            None => self.caixas.remove(chave),
        };
        true
    }

    /// Gravou a mudanca de um registro, ou desistiu: esquece as caixas que comecam por `prefixo`. As que estao na tela
    /// ficam como estao ate' o registro ser relido.
    pub(crate) fn esquecer(&mut self, prefixo: &str) {
        self.caixas.retain(|k, _| !k.starts_with(prefixo));
    }

    /// Criou: as caixas que comecam por `prefixo` voltam ao comeco, tambem as de um formulario que a pessoa abriu de novo
    /// antes de a resposta chegar.
    pub(crate) fn zerar(&mut self, prefixo: &str) {
        let suas: Vec<String> = self
            .caixas
            .keys()
            .filter(|k| k.starts_with(prefixo))
            .cloned()
            .collect();
        for k in suas {
            self.caixas.remove(&k);
            *self.por_fora.entry(k).or_default() += 1;
        }
    }

    /// Poe na caixa o que veio da resposta, tambem na tela que se abriu de novo.
    pub(crate) fn por<T: Serialize>(&mut self, chave: &str, valor: &T) {
        // CALADO-OK: texto, marca e escolha sempre viram JSON
        if let Ok(v) = serde_json::to_value(valor) {
            self.caixas.insert(chave.to_string(), v);
            *self.por_fora.entry(chave.to_string()).or_default() += 1;
        }
    }

    /// Troca o texto guardado na `chave` (vazio = esquece).
    pub(crate) fn mudar_texto(&mut self, chave: &str, muda: impl FnOnce(&str) -> String) {
        if let Some(Value::String(t)) = self.caixas.get(chave) {
            let novo = muda(t);
            if self.guardar(chave, &novo, &String::new()) {
                *self.por_fora.entry(chave.to_string()).or_default() += 1;
            }
        }
    }

    /// O registro mudou de revisao por um ato da propria pessoa (girou o segredo): o digitado segue para a nova.
    pub(crate) fn mudar_revisao(&mut self, registro: &str, de: i64, para: i64) {
        let (velha, nova) = (format!("{registro}-{de}-"), format!("{registro}-{para}-"));
        for (k, v) in std::mem::take(&mut self.caixas) {
            let k = match k.strip_prefix(&velha) {
                Some(resto) => format!("{nova}{resto}"),
                None => k,
            };
            self.caixas.insert(k, v);
        }
    }

    fn vezes_por_fora(&self, chave: &str) -> u32 {
        // CALADO-OK: caixa que nunca mudou por fora; nada falhou
        self.por_fora.get(chave).copied().unwrap_or(0)
    }

    /// Do `registro`, so' fica o que comeca por `esta`. `true` = esqueceu alguma coisa.
    fn so_a_revisao(&mut self, registro: &str, esta: &str) -> bool {
        let antes = self.caixas.len();
        let dele = format!("{registro}-");
        self.caixas
            .retain(|k, _| !k.starts_with(&dele) || k.starts_with(esta));
        self.caixas.len() != antes
    }

    /// Ha' algo digitado numa caixa que comeca por `prefixo` (o formulario abre de novo sozinho).
    pub(crate) fn tem(&self, prefixo: &str) -> bool {
        self.caixas.keys().any(|k| k.starts_with(prefixo))
    }

    /// Nada esperando ser salvo.
    pub(crate) fn vazio(&self) -> bool {
        self.caixas.is_empty()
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
    let (chave_dela, base_dela) = (chave.clone(), base.clone());
    use_effect(move || {
        let agora = valor.read();
        // so' escreve quando muda: quem le os guardados redesenha
        let mut copia = digitados.peek().clone();
        if copia.guardar(&chave, &*agora, &*base) {
            digitados.set(copia);
        }
    });
    let mut vistas = use_hook(|| CopyValue::new(digitados.peek().vezes_por_fora(&chave_dela)));
    use_effect(move || {
        let d = digitados.read();
        let vezes = d.vezes_por_fora(&chave_dela);
        if vezes != vistas() {
            vistas.set(vezes);
            let mut valor = valor;
            valor.set(d.ler(&chave_dela).unwrap_or_else(|| (*base_dela).clone()));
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
        // girar o segredo muda a revisao: o digitado segue
        d.mudar_revisao("canal-3", 1, 4);
        assert!(d.tem("canal-3-4-nome") && !d.tem("canal-3-1-"));
        assert_eq!(d.vezes_por_fora("canal-3-4-nome"), 0);
        d.esquecer("canal-3-");
        assert!(!d.tem("canal-3-") && d.tem("nota-7"));
        d.mudar_texto("nota-7", |t| format!("{t} amanha"));
        assert_eq!(d.ler::<String>("nota-7").as_deref(), Some("ligar amanha"));
        assert_eq!(d.vezes_por_fora("nota-7"), 1, "a caixa na tela se acerta");
        // criou com a pessoa noutra tela: a caixa volta ao comeco
        d.zerar("nota-");
        assert_eq!(
            (d.ler::<String>("nota-7"), d.vezes_por_fora("nota-7")),
            (None, 2)
        );
        d.por("nota-7", &"da resposta");
        assert_eq!(d.ler::<String>("nota-7").as_deref(), Some("da resposta"));
        assert_eq!(d.vezes_por_fora("nota-7"), 3);
        assert!(d.guardar("nota-7", &"outra".to_string(), &String::new()));
        // voltou ao gravado: nao ha' mais o que salvar
        assert!(d.guardar("nota-7", &String::new(), &String::new()));
        assert!(d.vazio());
    }
}
