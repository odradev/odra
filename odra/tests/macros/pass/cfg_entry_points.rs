//! `#[cfg]` on an entry point applies to everything generated for it: with the cfg off, the
//! function, its exec part, its wasm export, its entry point listings, its dispatch arm, its
//! schema entry and the custom types of its arguments are all gone, and the module still builds.
//! `cfg(false)` is never set, `cfg(true)` always is.
#![deny(warnings)]

use odra::contract_def::HasEntrypoints;
use odra::host::EntryPointsCallerProvider;
use odra::prelude::*;
use odra::schema::SchemaEntrypoints;

/// Exists only with the cfg on, like the entry point that takes it.
#[cfg(false)]
#[odra::odra_type]
pub struct Hidden {
    value: u32
}

#[odra::module]
pub struct CfgEntryPoints {
    value: Var<u32>
}

#[odra::module]
impl CfgEntryPoints {
    pub fn get(&self) -> u32 {
        self.value.get_or_default()
    }

    #[cfg(true)]
    pub fn shown(&self) -> u32 {
        1
    }

    #[cfg(false)]
    pub fn hidden(&mut self, hidden: Hidden) -> Hidden {
        self.value.set(hidden.value);
        hidden
    }

    #[cfg(false)]
    #[odra(payable)]
    pub fn hidden_payable(&mut self) {}

    #[cfg(false)]
    #[odra(non_reentrant)]
    pub fn hidden_guarded(&mut self) -> u32 {
        self.missing_field.get()
    }

    #[cfg(false)]
    #[odra(offchain)]
    pub fn hidden_offchain(&self) -> u32 {
        2
    }
}

#[odra::module(factory = on)]
pub struct CfgFactory {
    value: Var<u32>
}

#[odra::module(factory = on)]
impl CfgFactory {
    pub fn get(&self) -> u32 {
        self.value.get_or_default()
    }

    #[cfg(false)]
    pub fn hidden(&self, hidden: Hidden) -> u32 {
        hidden.value
    }
}

#[odra::external_contract]
pub trait CfgExternal {
    fn get(&self) -> u32;
    #[cfg(false)]
    fn hidden(&self, hidden: Hidden) -> u32;
}

fn main() {
    let names = <CfgEntryPoints as HasEntrypoints>::entrypoints()
        .into_iter()
        .map(|ep| ep.name)
        .collect::<Vec<_>>();
    assert_eq!(names, ["get", "shown"]);

    let names = <CfgEntryPoints as SchemaEntrypoints>::schema_entrypoints()
        .into_iter()
        .map(|ep| ep.name)
        .collect::<Vec<_>>();
    assert_eq!(names, ["get", "shown"]);
    assert!(<CfgEntryPoints as SchemaEntrypoints>::schema_offchain_entrypoints().is_empty());

    let caller = <CfgEntryPointsHostRef as EntryPointsCallerProvider>::entry_points_caller();
    let names = caller
        .entry_points()
        .iter()
        .map(|ep| ep.name.clone())
        .collect::<Vec<_>>();
    assert_eq!(names, ["get", "shown"]);

    let names = <CfgFactory as HasEntrypoints>::entrypoints()
        .into_iter()
        .map(|ep| ep.name)
        .collect::<Vec<_>>();
    assert!(!names.contains(&String::from("hidden")), "{names:?}");
}
