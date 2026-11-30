//! A module allowing to implement an emergency stop mechanism that can be triggered by any account.
///
/// You can use this module in a custom module by adding it as a field.
///
/// It will make available `require_not_paused()` and `require_paused()` functions,
/// which can be used in the functions of your contract to ensure the contract is
/// in the correct state.
use crate::security::errors::Error;
use crate::security::events::{Paused, Unpaused};
use odra::prelude::*;

/// The Pauseable module.
#[odra::module(events = [Paused, Unpaused], errors = Error)]
pub struct Pauseable {
    is_paused: Var<bool>
}

impl Pauseable {
    /// Returns true if the contract is paused, and false otherwise.
    pub fn is_paused(&self) -> bool {
        self.is_paused.get_or_default()
    }

    /// Reverts with `[Error::UnpausedRequired]` if the contract is paused.
    pub fn require_not_paused(&self) {
        if self.is_paused() {
            self.env().revert(Error::UnpausedRequired);
        }
    }

    /// Reverts with `[Error::PausedRequired]` if the contract is paused.
    pub fn require_paused(&self) {
        if !self.is_paused() {
            self.env().revert(Error::PausedRequired);
        }
    }

    /// Changes the state to `stopped`.
    ///
    /// The contract must not be paused.
    ///
    /// Emits Paused event.
    /// SECURITY: Do not expose this function publicly without proper access control.
    pub fn pause(&mut self) {
        self.require_not_paused();
        self.is_paused.set(true);

        self.env().emit_event(Paused {
            account: self.env().caller()
        });
    }

    /// Returns the contract to normal state.
    ///
    /// The contract must be paused.
    ///
    /// Emits Unpaused event.
    /// SECURITY: Do not expose this function publicly without proper access control.
    pub fn unpause(&mut self) {
        self.require_paused();
        self.is_paused.set(false);

        self.env().emit_event(Unpaused {
            account: self.env().caller()
        });
    }
}

/// Contracts the tests deploy. They are outside `cfg(test)` and listed in `Odra.toml`, so
/// `cargo odra test -b casper` builds them to wasm and the tests run on both backends.
mod utils {
    #![allow(missing_docs)]
    #![allow(dead_code)]
    use super::*;

    #[odra::module]
    pub struct Pausing {
        pauseable: SubModule<Pauseable>
    }

    #[odra::module]
    impl Pausing {
        pub fn is_paused(&self) -> bool {
            self.pauseable.is_paused()
        }

        pub fn require_not_paused(&self) {
            self.pauseable.require_not_paused()
        }

        pub fn require_paused(&self) {
            self.pauseable.require_paused()
        }

        pub fn pause(&mut self) {
            self.pauseable.pause()
        }

        pub fn unpause(&mut self) {
            self.pauseable.unpause()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::utils::*;
    use super::*;
    use crate::test_utils::last_event_is;
    use odra::host::{Deployer, HostEnv, NoArgs};

    fn setup() -> (HostEnv, PausingHostRef) {
        let env = odra_test::env();
        let contract = Pausing::deploy(&env, NoArgs);
        (env, contract)
    }

    #[test]
    fn a_new_contract_is_not_paused() {
        let (_, contract) = setup();

        assert!(!contract.is_paused());
        assert_eq!(contract.try_require_not_paused(), Ok(()));
        assert_eq!(
            contract.try_require_paused(),
            Err(Error::PausedRequired.into())
        );
    }

    #[test]
    fn pause_and_unpause() {
        let (env, mut contract) = setup();
        let account = env.get_account(1);
        env.set_caller(account);

        contract.pause();
        assert!(contract.is_paused());
        assert!(last_event_is(&env, &contract, Paused { account }));
        assert_eq!(contract.try_require_paused(), Ok(()));
        assert_eq!(
            contract.try_require_not_paused(),
            Err(Error::UnpausedRequired.into())
        );
        assert_eq!(contract.try_pause(), Err(Error::UnpausedRequired.into()));

        contract.unpause();
        assert!(!contract.is_paused());
        assert!(last_event_is(&env, &contract, Unpaused { account }));
        assert_eq!(contract.try_unpause(), Err(Error::PausedRequired.into()));
        assert_eq!(env.events_count(&contract), 2);
    }
}
