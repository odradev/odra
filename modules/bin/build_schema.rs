#![doc = "Binary for building schema definitions from odra contracts."]
#[allow(unused_imports, clippy::single_component_path_imports)]
use odra_modules;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    odra::write_contract_schemas!();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
