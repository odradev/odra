#![doc = "Examples of usages of Odra Framework"]
#![no_std]
#![allow(missing_docs)]
extern crate alloc;

pub mod contracts;
pub mod factory;
pub mod features;

/// `odra::link_contract_crates!()` from a crate with the `odra_build::build()` build script, as
/// in its `bin/build_contract.rs`: the macro includes the file the build script writes, so a
/// path that does not match the file does not compile.
#[cfg(test)]
mod link_contract_crates {
    odra::link_contract_crates!();

    #[test]
    fn includes_the_file_odra_build_writes() {
        let file = include_str!(concat!(env!("OUT_DIR"), "/odra_contract_crates.rs"));
        assert!(file.contains("extern crate odra_modules as _;"), "{file}");
    }
}
