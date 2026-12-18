#![allow(missing_docs)]

use odra::casper_types::U256;
use odra::named_keys::{
    base64_encoded_key_value_storage, compound_key_value_storage, single_value_storage
};
use odra::prelude::*;

const ALLOWANCES_KEY: &str = "allowances";
const BALANCES_KEY: &str = "balances";
const NAME_KEY: &str = "name";
const DECIMALS_KEY: &str = "decimals";
const SYMBOL_KEY: &str = "symbol";
const TOTAL_SUPPLY_KEY: &str = "total_supply";

single_value_storage!(
    Cep18NameStorage,
    String,
    NAME_KEY,
    ExecutionError::KeyNotFound
);
single_value_storage!(
    Cep18DecimalsStorage,
    u8,
    DECIMALS_KEY,
    ExecutionError::KeyNotFound
);
single_value_storage!(
    Cep18SymbolStorage,
    String,
    SYMBOL_KEY,
    ExecutionError::KeyNotFound
);
single_value_storage!(
    Cep18TotalSupplyStorage,
    U256,
    TOTAL_SUPPLY_KEY,
    ExecutionError::KeyNotFound
);
impl Cep18TotalSupplyStorage {
    /// Adds the given amount to the total supply of the token.
    pub fn add(&self, amount: U256) {
        let total_supply = self.get();
        let new_total_supply = total_supply
            .checked_add(amount)
            .unwrap_or_revert_with(&self.env(), ExecutionError::AdditionOverflow);
        self.set(new_total_supply);
    }

    /// Subtracts the given amount from the total supply of the token.
    pub fn subtract(&self, amount: U256) {
        let total_supply = self.get();
        let new_total_supply = total_supply
            .checked_sub(amount)
            .unwrap_or_revert_with(&self.env(), ExecutionError::SubtractionOverflow);
        self.set(new_total_supply);
    }
}
base64_encoded_key_value_storage!(Cep18BalancesStorage, BALANCES_KEY, Address, U256);
impl Cep18BalancesStorage {
    /// Adds the given amount to the balance of the given account.
    pub fn add(&self, account: &Address, amount: U256) {
        let balance = self.get(account).unwrap_or_default();
        let new_balance = balance.checked_add(amount).unwrap_or_revert(self);
        self.set(account, new_balance);
    }

    /// Subtracts the given amount from the balance of the given account.
    pub fn subtract(&self, account: &Address, amount: U256) {
        let balance = self.get(account).unwrap_or_default();
        let new_balance = balance
            .checked_sub(amount)
            .unwrap_or_revert_with(self, ExecutionError::SubtractionOverflow);
        self.set(account, new_balance);
    }
}
compound_key_value_storage!(Cep18AllowancesStorage, ALLOWANCES_KEY, Address, U256);
impl Cep18AllowancesStorage {
    /// Adds the given amount to the allowance of the given owner and spender.
    pub fn add(&self, owner: &Address, spender: &Address, amount: U256) {
        let allowance = self.get_or_default(owner, spender);
        let new_allowance = allowance
            .checked_add(amount)
            .unwrap_or_revert_with(&self.env(), ExecutionError::AdditionOverflow);
        self.set(owner, spender, new_allowance);
    }

    /// Subtracts the given amount from the allowance of the given owner and spender.
    pub fn subtract(&self, owner: &Address, spender: &Address, amount: U256) {
        let allowance = self.get_or_default(owner, spender);
        let new_allowance = allowance
            .checked_sub(amount)
            .unwrap_or_revert_with(&self.env(), ExecutionError::SubtractionOverflow);
        self.set(owner, spender, new_allowance);
    }
}

#[cfg(test)]
mod tests {
    use super::Cep18AllowancesStorage;
    use odra::casper_types::U256;
    use odra::host::{Deployer, NoArgs};
    use odra::prelude::*;

    #[odra::module]
    struct AllowancesProbe {
        allowances: SubModule<Cep18AllowancesStorage>
    }

    #[odra::module]
    impl AllowancesProbe {
        pub fn init(&mut self) {
            self.allowances.init();
        }

        pub fn add(&self, owner: Address, spender: Address, amount: U256) {
            self.allowances.add(&owner, &spender, amount);
        }

        pub fn subtract(&self, owner: Address, spender: Address, amount: U256) {
            self.allowances.subtract(&owner, &spender, amount);
        }

        pub fn allowance(&self, owner: Address, spender: Address) -> U256 {
            self.allowances.get_or_default(&owner, &spender)
        }
    }

    // The probe is not a contract in `Odra.toml` and has no wasm: `odra_env()` runs it on OdraVM
    // under `cargo odra test -b casper` too.
    fn setup() -> (AllowancesProbeHostRef, Address, Address) {
        let env = odra_test::odra_env();
        let (owner, spender) = (env.get_account(1), env.get_account(2));
        (AllowancesProbe::deploy(&env, NoArgs), owner, spender)
    }

    #[test]
    fn allowance_add_and_subtract() {
        let (probe, owner, spender) = setup();
        probe.add(owner, spender, 10.into());
        probe.subtract(owner, spender, 4.into());
        assert_eq!(probe.allowance(owner, spender), U256::from(6));
        assert_eq!(probe.allowance(spender, owner), U256::zero());
    }

    #[test]
    fn allowance_add_over_the_max_is_an_addition_overflow() {
        let (probe, owner, spender) = setup();
        probe.add(owner, spender, U256::MAX);
        assert_eq!(
            probe.try_add(owner, spender, 1.into()),
            Err(ExecutionError::AdditionOverflow.into())
        );
        assert_eq!(probe.allowance(owner, spender), U256::MAX);
    }

    #[test]
    fn allowance_subtract_below_zero_is_a_subtraction_overflow() {
        let (probe, owner, spender) = setup();
        probe.add(owner, spender, 3.into());
        assert_eq!(
            probe.try_subtract(owner, spender, 4.into()),
            Err(ExecutionError::SubtractionOverflow.into())
        );
        assert_eq!(probe.allowance(owner, spender), U256::from(3));
        assert_eq!(
            probe.try_subtract(spender, owner, 1.into()),
            Err(ExecutionError::SubtractionOverflow.into())
        );
    }
}
