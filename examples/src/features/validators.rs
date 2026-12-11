//! This example shows how to test delegation.

use odra::{
    casper_types::{PublicKey, U512},
    prelude::*
};

/// Contract presenting the test
#[odra::module]
pub struct ValidatorsContract {
    validator: Var<PublicKey>
}

/// Implementation of the TestingContract
#[odra::module]
impl ValidatorsContract {
    /// Initialises the contract with the validator's public key
    pub fn init(&mut self, validator: PublicKey) {
        self.validator.set(validator);
    }

    /// Stake the number of tokens
    #[odra(payable)]
    pub fn stake(&mut self) {
        let amount = self.env().attached_value();
        if amount.is_zero() {
            self.env().revert(ValError::InsufficientBalance);
        }
        self.env()
            .delegate(self.validator.get().unwrap_or_revert(&self.env()), amount);
    }

    /// Undelegate the amount from the validator
    pub fn unstake(&mut self, amount: U512) {
        self.env()
            .undelegate(self.validator.get().unwrap_or_revert(&self.env()), amount);
    }

    /// Withdraw the amount from the validator
    pub fn withdraw(&mut self, amount: U512) {
        self.env().transfer_tokens(&self.env().caller(), &amount);
    }

    /// Get the currently delegated amount
    pub fn currently_delegated_amount(&self) -> U512 {
        self.env()
            .delegated_amount(self.validator.get().unwrap_or_revert(&self.env()))
    }

    /// Get the current casper balance of the contract
    pub fn current_casper_balance(&self) -> U512 {
        self.env().self_balance()
    }

    /// Get minimum delegation amount
    pub fn get_minimum_delegation_amount(&self) -> u64 {
        self.env()
            .get_validator_info(self.validator.get().unwrap_or_revert(&self.env()))
            .unwrap_or_revert(&self.env())
            .minimum_delegation_amount
    }

    /// Get the amount staked with the validator, as the validator info reports it
    pub fn validator_staked_amount(&self) -> U512 {
        self.env()
            .get_validator_info(self.validator.get().unwrap_or_revert(&self.env()))
            .unwrap_or_revert(&self.env())
            .staked_amount
    }
}

/// Error enum for the ValidatorsContract
#[odra::odra_error]
pub enum ValError {
    /// Error for insufficient balance
    InsufficientBalance = 1
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;
    use odra::casper_types::U512;
    use odra::host::HostRef;

    #[test]
    fn test_advance_with_auctions() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::host::Deployer;
        use odra::host::HostRef;

        let test_env = odra_test::env();
        let auction_delay = test_env.auction_delay();

        // Deploy 5 staking contracts, one for each validator
        let mut staking_contracts = Vec::new();
        let staking_amount = U512::from(1_000_000_000_000u64);
        for i in 0..5 {
            test_env.set_caller(test_env.get_account(i));
            let staking = ValidatorsContract::deploy(
                &test_env,
                ValidatorsContractInitArgs {
                    validator: test_env.get_validator(i)
                }
            );
            staking.with_tokens(staking_amount).stake();
            assert_eq!(staking.currently_delegated_amount(), staking_amount);
            staking_contracts.push(staking);
        }

        // First auction for dwarves, we are waiting for the auction delay to pass
        test_env.advance_with_auctions(auction_delay);

        // Advance one auction at a time and verify rewards
        test_env.advance_with_auctions(auction_delay);

        // Now we should have rewards for each validator
        for i in 0..5 {
            let contract = staking_contracts.get(i).unwrap();
            assert!(
                contract.currently_delegated_amount() > staking_amount,
                "Validator should have received rewards in contract no {}, delegated amount: {}, staking amount: {}",
                i, contract.currently_delegated_amount(), staking_amount
            );
        }
    }

    #[test]
    fn test_validators() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::casper_types::U512;
        use odra::host::Deployer;
        use odra::host::HostRef;

        let test_env = odra_test::env();
        let auction_delay = test_env.auction_delay();
        let unbonding_delay = test_env.unbonding_delay();

        test_env.set_caller(test_env.get_account(0));
        let mut staking = ValidatorsContract::deploy(
            &test_env,
            ValidatorsContractInitArgs {
                validator: test_env.get_validator(0)
            }
        );

        let initial_account_balance = test_env.balance_of(&test_env.get_account(0));

        // Stake some amount
        let staking_amount = U512::from(1_000_000_000_000u64);
        staking.with_tokens(staking_amount).stake();
        assert_eq!(staking.currently_delegated_amount(), staking_amount);
        assert_eq!(
            test_env.balance_of(&test_env.get_account(0)),
            initial_account_balance - staking_amount
        );

        // Advance time, run auctions and give off rewards
        test_env.advance_with_auctions(auction_delay * 2);

        // Check that the amount is greater than the staking amount
        let staking_with_reward = staking.currently_delegated_amount();
        assert!(staking_with_reward > staking_amount);

        let reward = staking_with_reward - staking_amount;

        // Unstake
        staking.unstake(staking_with_reward);
        assert_eq!(staking.currently_delegated_amount(), U512::from(0));

        // Withdraw should first fail, as we need to wait for the auction delay
        staking.try_withdraw(staking_with_reward).unwrap_err();
        // To confirm, the contract balance should be 0
        assert_eq!(staking.current_casper_balance(), U512::from(0));

        // Advance time, run auctions and give off rewards
        test_env.advance_with_auctions(unbonding_delay * 2);

        staking.withdraw(staking_with_reward);

        // The user now should have the tokens
        assert_eq!(
            test_env.balance_of(&test_env.get_account(0)),
            initial_account_balance + reward
        );
    }
    #[test]
    fn test_config() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::casper_types::U512;
        use odra::host::Deployer;
        use odra::host::HostRef;
        use odra::prelude::Addressable;

        let test_env = odra_test::env();
        let validator = test_env.get_validator(0);

        test_env.set_caller(test_env.get_account(0));
        let staking = ValidatorsContract::deploy(
            &test_env,
            ValidatorsContractInitArgs {
                validator: validator.clone()
            }
        );

        let staking_amount = U512::from(1_000_000_000_000u64);
        staking.with_tokens(staking_amount).stake();

        // HostEnv's staked amount should be equal to the staking amount
        assert_eq!(
            test_env.delegated_amount(staking.address(), validator),
            staking_amount
        );

        // And to the amount reported by the contract
        assert_eq!(staking.currently_delegated_amount(), staking_amount);
    }

    #[test]
    fn test_remove_validator() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::casper_types::U512;
        use odra::host::Deployer;
        use odra::host::HostRef;
        use odra::prelude::Addressable;

        let test_env = odra_test::env();
        let unbonding_delay = test_env.unbonding_delay();

        test_env.set_caller(test_env.get_account(0));
        let staking = ValidatorsContract::deploy(
            &test_env,
            ValidatorsContractInitArgs {
                validator: test_env.get_validator(0)
            }
        );

        // Stake some amount
        let staking_amount = U512::from(1_000_000_000_000u64);
        staking.with_tokens(staking_amount).stake();
        assert_eq!(staking.currently_delegated_amount(), staking_amount);

        // Remove the validator
        test_env.remove_validator(0);

        assert_eq!(staking.currently_delegated_amount(), U512::zero());
        assert_eq!(test_env.balance_of(&staking.address()), U512::zero());

        // Advance time, run auctions and give off rewards
        test_env.advance_with_auctions(unbonding_delay * 2);

        // No rewards should be given, as the validator was removed,
        // but the cspr should be returned
        assert_eq!(staking.currently_delegated_amount(), U512::zero());
        assert_eq!(test_env.balance_of(&staking.address()), staking_amount);
    }

    #[test]
    fn test_validator_info() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::host::Deployer;
        let test_env = odra_test::env();
        let validator = test_env.get_validator(0);

        test_env.set_caller(test_env.get_account(0));
        let staking = ValidatorsContract::deploy(
            &test_env,
            ValidatorsContractInitArgs {
                validator: validator.clone()
            }
        );

        let minimum_delegation_amount = staking.get_minimum_delegation_amount();

        assert_eq!(minimum_delegation_amount, 500_000_000_000u64);
    }

    #[test]
    fn test_minimum_delegation() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::host::Deployer;
        let test_env = odra_test::env();
        let validator = test_env.get_validator(0);

        test_env.set_caller(test_env.get_account(0));
        let mut staking = ValidatorsContract::deploy(
            &test_env,
            ValidatorsContractInitArgs {
                validator: validator.clone()
            }
        );

        let minimum_delegation_amount = staking.get_minimum_delegation_amount().into();
        assert_eq!(staking.currently_delegated_amount(), U512::zero());

        // When staking minimum
        staking.with_tokens(minimum_delegation_amount).stake();

        assert_eq!(
            staking.currently_delegated_amount(),
            minimum_delegation_amount
        );

        test_env.advance_with_auctions(test_env.auction_delay());

        assert_eq!(
            staking.currently_delegated_amount(),
            U512::from(500_000_049_999u64)
        );

        // And unstaking below it
        staking.unstake(U512::from(500_000_000_000u64));

        test_env.advance_with_auctions(test_env.auction_delay());
        test_env.advance_with_auctions(test_env.unbonding_delay() * 5);

        // Everything is unstaked
        assert_eq!(staking.currently_delegated_amount(), U512::zero());
    }

    #[test]
    fn test_unstaking_below_minimum_unstakes_everything() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::host::Deployer;
        use odra::prelude::Addressable;

        let test_env = odra_test::env();
        test_env.set_caller(test_env.get_account(0));
        let mut staking = ValidatorsContract::deploy(
            &test_env,
            ValidatorsContractInitArgs {
                validator: test_env.get_validator(0)
            }
        );
        let validator_stake = staking.validator_staked_amount();

        // Stake 10 motes above the minimum
        let minimum: U512 = staking.get_minimum_delegation_amount().into();
        let staked = minimum + U512::from(10);
        staking.with_tokens(staked).stake();
        assert_eq!(staking.currently_delegated_amount(), staked);

        // Unstaking 20 motes leaves less than the minimum, so everything is unstaked
        staking.unstake(U512::from(20));
        assert_eq!(staking.currently_delegated_amount(), U512::zero());
        assert_eq!(staking.validator_staked_amount(), validator_stake);
        assert_eq!(test_env.balance_of(&staking.address()), U512::zero());

        // And the whole stake comes back after the unbonding delay
        test_env.advance_with_auctions(test_env.unbonding_delay() * 2);
        assert_eq!(staking.currently_delegated_amount(), U512::zero());
        assert_eq!(test_env.balance_of(&staking.address()), staked);
    }

    #[test]
    fn test_delegating_does_not_change_the_validator_stake() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::host::Deployer;

        let test_env = odra_test::env();
        test_env.set_caller(test_env.get_account(0));
        let mut staking = ValidatorsContract::deploy(
            &test_env,
            ValidatorsContractInitArgs {
                validator: test_env.get_validator(0)
            }
        );
        let validator_stake = staking.validator_staked_amount();
        let minimum: U512 = staking.get_minimum_delegation_amount().into();

        // As on Casper, the validator info reports the validator's own bond, without delegations
        staking.with_tokens(minimum + U512::from(10)).stake();
        assert_eq!(staking.validator_staked_amount(), validator_stake);

        staking.unstake(U512::from(10));
        assert_eq!(staking.currently_delegated_amount(), minimum);
        assert_eq!(staking.validator_staked_amount(), validator_stake);
    }

    #[test]
    fn test_delegated_amount_of_two_delegators() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::host::Deployer;
        use odra::prelude::Addressable;

        let test_env = odra_test::env();
        let validator = test_env.get_validator(0);
        test_env.set_caller(test_env.get_account(0));
        let init_args = || ValidatorsContractInitArgs {
            validator: validator.clone()
        };
        let first = ValidatorsContract::deploy(&test_env, init_args());
        let second = ValidatorsContract::deploy(&test_env, init_args());
        let minimum: U512 = first.get_minimum_delegation_amount().into();

        // Two delegators of one validator
        first.with_tokens(minimum + U512::from(10)).stake();
        second.with_tokens(minimum + U512::from(20)).stake();

        // Each of them has its own delegation, seen from the host and from the contract
        assert_eq!(
            test_env.delegated_amount(first.address(), validator.clone()),
            minimum + U512::from(10)
        );
        assert_eq!(
            test_env.delegated_amount(second.address(), validator),
            minimum + U512::from(20)
        );
        assert_eq!(first.currently_delegated_amount(), minimum + U512::from(10));
        assert_eq!(
            second.currently_delegated_amount(),
            minimum + U512::from(20)
        );
    }

    #[test]
    fn test_unstaking_more_than_delegated_unstakes_everything() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::host::Deployer;
        use odra::prelude::Addressable;

        let test_env = odra_test::env();
        test_env.set_caller(test_env.get_account(0));
        let mut staking = ValidatorsContract::deploy(
            &test_env,
            ValidatorsContractInitArgs {
                validator: test_env.get_validator(0)
            }
        );
        let minimum: U512 = staking.get_minimum_delegation_amount().into();
        let staked = minimum + U512::from(10);
        staking.with_tokens(staked).stake();

        // As on Casper, the amount is capped at the delegation
        staking.unstake(staked + U512::from(1));
        assert_eq!(staking.currently_delegated_amount(), U512::zero());
        assert_eq!(test_env.balance_of(&staking.address()), U512::zero());

        // And the whole delegation comes back after the unbonding delay
        test_env.advance_with_auctions(test_env.unbonding_delay() * 2);
        assert_eq!(test_env.balance_of(&staking.address()), staked);
    }

    #[test]
    fn test_unstaking_without_a_delegation_reverts() {
        use crate::features::validators::{ValidatorsContract, ValidatorsContractInitArgs};
        use odra::host::Deployer;

        let test_env = odra_test::env();
        test_env.set_caller(test_env.get_account(0));
        let mut staking = ValidatorsContract::deploy(
            &test_env,
            ValidatorsContractInitArgs {
                validator: test_env.get_validator(0)
            }
        );

        // A delegation, all of it undelegated
        let minimum: U512 = staking.get_minimum_delegation_amount().into();
        staking.with_tokens(minimum).stake();
        staking.unstake(minimum);

        // As on Casper, there is nothing left to undelegate, so the call reverts
        let error = staking.try_unstake(U512::from(1)).unwrap_err();
        assert_eq!(
            error,
            odra::prelude::OdraError::VmError(odra::VmError::Other(
                "Casper ExecError: ApiError::AuctionError(DelegatorNotFound) [64520]".into()
            ))
        );
        assert_eq!(staking.currently_delegated_amount(), U512::zero());
    }
}
