//! This example demonstrates how to handle errors in a contract.
use odra::prelude::*;

/// Contract that has an owner.
#[odra::module(errors = Error)]
pub struct OwnedContract {
    name: Var<String>,
    owner: Var<Address>
}

/// Errors that can occur in the `OwnedContract` module.
#[odra::odra_error]
pub enum Error {
    /// The owner is not set.
    OwnerNotSet = 1,
    /// The caller is not the owner.
    NotAnOwner = 2
}

#[odra::module]
impl OwnedContract {
    /// Initializes the contract with the given name.
    pub fn init(&mut self, name: String) {
        self.name.set(name);
        self.owner.set(self.env().caller())
    }

    /// Returns the contract's name.
    pub fn name(&self) -> String {
        self.name.get_or_default()
    }

    /// Returns the contract's owner.
    pub fn owner(&self) -> Address {
        self.owner.get_or_revert_with(Error::OwnerNotSet)
    }

    /// Changes the contract's name.
    pub fn change_name(&mut self, name: String) {
        let caller = self.env().caller();
        if caller != self.owner() {
            self.env().revert(Error::NotAnOwner)
        }

        self.name.set(name);
    }
}

/// A user error with any code, not one of an `#[odra::odra_error]` enum.
pub struct RawCode(pub u16);

impl From<RawCode> for OdraError {
    fn from(code: RawCode) -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            OdraError::user(code.0)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            OdraError::user(code.0, "RawCode")
        }
    }
}

/// Contract that reverts with the code it is given.
#[odra::module]
pub struct RawCodeContract;

#[odra::module]
impl RawCodeContract {
    /// Reverts with a user error with the given code (a `u32`, as Casper has no `u16` argument;
    /// a code above `u16::MAX` is `u16::MAX`).
    pub fn revert_with(&self, code: u32) {
        let code = u16::try_from(code).unwrap_or(u16::MAX);
        self.env().revert(RawCode(code))
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, OwnedContract, OwnedContractInitArgs, RawCodeContract};
    use odra::{
        host::{Deployer, NoArgs},
        prelude::*
    };

    /// A user code stops below `MaxUserError` (64535): from there on the code is Odra's, and the
    /// revert is `UserErrorTooHigh` (#835).
    #[test]
    fn test_user_error_codes_stop_below_max_user_error() {
        let test_env = odra_test::env();
        let contract = RawCodeContract::deploy(&test_env, NoArgs);

        let largest = contract.try_revert_with(64_534).unwrap_err();
        assert_eq!(largest.code(), 64_534);
        assert_eq!(largest, OdraError::user(64_534, "RawCode"));

        for code in [64_535, 64_536, u16::MAX as u32] {
            assert_eq!(
                contract.try_revert_with(code).unwrap_err(),
                ExecutionError::UserErrorTooHigh.into(),
                "{code}"
            );
        }
    }

    #[test]
    fn test_owner() {
        let test_env = odra_test::env();
        let owner = test_env.get_account(0);
        let not_an_owner = test_env.get_account(1);

        test_env.set_caller(owner);
        let mut owned_contract = OwnedContract::deploy(
            &test_env,
            OwnedContractInitArgs {
                name: "OwnedContract".to_string()
            }
        );

        test_env.set_caller(not_an_owner);
        assert_eq!(
            owned_contract
                .try_change_name("NewName".to_string())
                .unwrap_err(),
            Error::NotAnOwner.into()
        );
        assert_ne!(owned_contract.name(), "NewName");
    }

    #[test]
    fn test_owner_error() {
        let test_env = odra_test::env();
        let owner = test_env.get_account(0);
        let not_an_owner = test_env.get_account(1);

        test_env.set_caller(owner);
        let mut owned_contract = OwnedContract::deploy(
            &test_env,
            OwnedContractInitArgs {
                name: "OwnedContract".to_string()
            }
        );

        test_env.set_caller(not_an_owner);
        assert_eq!(
            owned_contract
                .try_change_name("NewName".to_string())
                .unwrap_err(),
            Error::NotAnOwner.into()
        );
    }
}
