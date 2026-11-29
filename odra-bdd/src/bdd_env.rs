use crate::types::account::Account;
use crate::types::cspr::CSPRAmount;
use crate::virtual_balances::VirtualBalances;
use odra::host::HostEnv;
use odra::prelude::Address;

pub struct BDDEnv {
    env: HostEnv,
    virtual_balances: VirtualBalances
}

impl BDDEnv {
    pub fn new(env: HostEnv) -> Self {
        Self {
            virtual_balances: VirtualBalances::new(env.clone()),
            env
        }
    }

    pub fn get_address(&self, account: &Account) -> Address {
        self.env.get_account(account.account_id())
    }

    pub fn set_caller(&mut self, account: &Account) {
        self.env.set_caller(self.get_address(account));
    }

    pub fn set_balance(&mut self, account: &Account, balance: CSPRAmount) {
        let address = self.get_address(account);
        self.virtual_balances.set_cspr_balance(&address, balance);
    }

    pub fn get_balance(&self, account: &Account) -> CSPRAmount {
        let address = self.get_address(account);
        self.virtual_balances.get_cspr_balance(&address)
    }

    pub fn env(&self) -> &HostEnv {
        &self.env
    }

    pub fn advance_with_rewards(&mut self) {
        self.env.advance_with_auctions(self.env.auction_delay());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use odra::casper_types::U512;
    use odra::prelude::*;
    use std::str::FromStr;

    fn cspr(s: &str) -> CSPRAmount {
        CSPRAmount::from_str(s).unwrap()
    }

    #[test]
    fn accounts_are_the_env_accounts_by_id() {
        let bdd = BDDEnv::new(odra_test::env());
        assert_eq!(bdd.get_address(&Account::OWNER), bdd.env().get_account(0));
        assert_eq!(bdd.get_address(&Account::BOB), bdd.env().get_account(2));
    }

    #[test]
    fn set_caller_sets_the_account() {
        let mut bdd = BDDEnv::new(odra_test::env());
        bdd.set_caller(&Account::ALICE);
        assert_eq!(bdd.env().caller(), bdd.env().get_account(1));
    }

    #[test]
    fn a_balance_is_the_set_one_plus_what_the_account_received_minus_what_it_spent() {
        let mut bdd = BDDEnv::new(odra_test::env());
        bdd.set_balance(&Account::ALICE, cspr("100"));
        bdd.set_balance(&Account::BOB, cspr("5"));
        assert_eq!(
            bdd.get_balance(&Account::ALICE).amount(),
            cspr("100").amount()
        );

        bdd.set_caller(&Account::ALICE);
        let bob = bdd.get_address(&Account::BOB);
        bdd.env().transfer(bob, cspr("10").amount()).unwrap();

        let alice = bdd.get_balance(&Account::ALICE);
        assert_eq!(alice.amount(), cspr("90").amount());
        assert_eq!(alice.precision(), 9);
        assert_eq!(bdd.get_balance(&Account::BOB).amount(), cspr("15").amount());
    }

    #[test]
    fn a_balance_starts_from_the_account_own_balance() {
        let mut bdd = BDDEnv::new(odra_test::env());
        // The owner spends before Alice's balance is set, so their balances differ.
        bdd.set_caller(&Account::OWNER);
        let bob = bdd.get_address(&Account::BOB);
        bdd.env().transfer(bob, cspr("10").amount()).unwrap();
        bdd.set_balance(&Account::ALICE, cspr("3"));
        assert_eq!(
            bdd.get_balance(&Account::ALICE).amount(),
            cspr("3").amount()
        );
    }

    #[test]
    #[should_panic(expected = "Cannot set cspr balance twice")]
    fn a_balance_is_set_once() {
        let mut bdd = BDDEnv::new(odra_test::env());
        bdd.set_balance(&Account::ALICE, cspr("1"));
        bdd.set_balance(&Account::ALICE, cspr("2"));
    }

    #[test]
    #[should_panic(expected = "No CSPR balance was set")]
    fn a_balance_that_was_not_set_cannot_be_read() {
        let bdd = BDDEnv::new(odra_test::env());
        bdd.get_balance(&Account::ALICE);
    }

    #[test]
    #[should_panic(expected = "spent more CSPR than the balance that was set for it")]
    fn spending_more_than_the_set_balance_panics() {
        let mut bdd = BDDEnv::new(odra_test::env());
        bdd.set_balance(&Account::ALICE, cspr("1"));
        bdd.set_caller(&Account::ALICE);
        let bob = bdd.get_address(&Account::BOB);
        bdd.env()
            .transfer(bob, U512::from(2_000_000_000u64))
            .unwrap();
        bdd.get_balance(&Account::ALICE);
    }

    /// Delegates what it is sent; only a contract can delegate.
    #[odra::module]
    struct Staker;

    #[odra::module]
    impl Staker {
        #[odra(payable)]
        pub fn stake(&mut self, validator: odra::casper_types::PublicKey) {
            self.env().delegate(validator, self.env().attached_value());
        }
    }

    #[test]
    fn advance_with_rewards_pays_staking_rewards() {
        use odra::host::{Deployer, HostRef, NoArgs};
        let mut bdd = BDDEnv::new(odra_test::env());
        let validator = bdd.env().get_validator(0);
        let staker = Staker::deploy(bdd.env(), NoArgs);
        let staked = cspr("1000").amount();
        staker.with_tokens(staked).stake(validator.clone());
        let delegated = |bdd: &BDDEnv| {
            bdd.env()
                .delegated_amount(staker.address(), validator.clone())
        };
        assert_eq!(delegated(&bdd), staked);
        bdd.advance_with_rewards();
        assert!(delegated(&bdd) > staked);
    }

    #[test]
    fn advance_with_rewards_moves_one_era() {
        let mut bdd = BDDEnv::new(odra_test::env());
        let before = bdd.env().block_time();
        bdd.advance_with_rewards();
        assert_eq!(bdd.env().block_time() - before, bdd.env().auction_delay());
    }
}
