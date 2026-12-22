#![doc = "Binary for building schema definitions from odra contracts."]
#[allow(unused_imports, clippy::single_component_path_imports)]
use odra_examples;

// Links the dependency crates that Odra.toml lists contracts of (`odra_modules`).
odra::link_contract_crates!();

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    odra::write_contract_schemas!();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
