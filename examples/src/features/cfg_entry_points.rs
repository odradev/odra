//! `#[cfg]` on an entry point or a field: the entry point or the field exists only in the builds
//! where its cfg is set, on the host and in the wasm alike, and a field behind a cfg keeps its
//! storage index either way. `cfg(true)` is always set, `cfg(false)` never is.
use odra::prelude::*;

/// A contract with one entry point and one field compiled in, and one of each compiled out, by
/// `#[cfg]`.
#[odra::module]
pub struct CfgEntryPoints {
    /// Never compiled: `value` is still the second field, at storage index 2.
    #[cfg(false)]
    hidden: Var<u32>,
    value: Var<u32>,
    #[cfg(true)]
    calls: Var<u32>
}

#[odra::module]
impl CfgEntryPoints {
    /// The stored value.
    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }

    /// How many times [CfgEntryPoints::set] was called.
    pub fn calls(&self) -> u32 {
        self.calls.get_or_default()
    }

    /// Stores `value`: its cfg is set, so it is an entry point.
    #[cfg(true)]
    pub fn set(&mut self, value: u32) {
        self.value.set(value);
        self.calls.add(1);
    }

    /// Never compiled: its cfg is never set, so the contract has no `reset` entry point.
    #[cfg(false)]
    pub fn reset(&mut self) {
        self.value.set(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use odra::casper_types::RuntimeArgs;
    use odra::host::{Deployer, NoArgs};
    use odra::CallDef;

    #[test]
    fn only_the_entry_points_whose_cfg_is_set_are_installed() {
        let env = odra_test::env();
        let mut contract = CfgEntryPoints::deploy(&env, NoArgs);

        contract.set(7);
        assert_eq!(contract.value(), 7);
        assert_eq!(contract.calls(), 1);

        let reset = CallDef::new("reset", true, RuntimeArgs::new());
        assert!(env.call_contract::<()>(contract.address(), reset).is_err());
        assert_eq!(contract.value(), 7);
    }
}
