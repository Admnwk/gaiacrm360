// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! As migracoes entram no binario pelo `sqlx::migrate!`; sem este aviso, mudar so' um `.sql` nao recompilaria o
//! crate e o binario seguiria com a migracao velha.

fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
