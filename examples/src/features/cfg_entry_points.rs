//! `#[cfg]` on an entry point: the entry point exists only in the builds where its cfg is set,
//! on the host and in the wasm alike. `cfg(true)` is always set, `cfg(false)` never is.
use odra::prelude::*;

/// A contract with one entry point compiled in and one compiled out by `#[cfg]`.
#[odra::module]
pub struct CfgEntryPoints {
    value: Var<u32>
}

#[odra::module]
impl CfgEntryPoints {
    /// The stored value.
    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }

    /// Stores `value`: its cfg is set, so it is an entry point.
    #[cfg(true)]
    pub fn set(&mut self, value: u32) {
        self.value.set(value);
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

        let reset = CallDef::new("reset", true, RuntimeArgs::new());
        assert!(env.call_contract::<()>(contract.address(), reset).is_err());
        assert_eq!(contract.value(), 7);
    }
}
