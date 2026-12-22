#![doc = "Binary for building the contract schema of the benchmark contract."]
#[allow(unused_imports, clippy::single_component_path_imports)]
use benchmark;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    odra::write_contract_schemas!();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
