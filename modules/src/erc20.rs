//! ERC20 token standard implementation.
use crate::erc20::errors::Error;
use crate::erc20::events::*;
use odra::casper_types::U256;
use odra::prelude::*;

/// ERC20 token module
#[odra::module(events = [Approval, Transfer], errors = Error)]
pub struct Erc20 {
    decimals: Var<u8>,
    symbol: Var<String>,
    name: Var<String>,
    total_supply: Var<U256>,
    balances: Mapping<Address, U256>,
    allowances: Mapping<(Address, Address), U256>
}

#[odra::module]
impl Erc20 {
    /// Initializes the contract with the given metadata and initial supply.
    pub fn init(
        &mut self,
        symbol: String,
        name: String,
        decimals: u8,
        initial_supply: Option<U256>
    ) {
        let caller = self.env().caller();
        self.symbol.set(symbol);
        self.name.set(name);
        self.decimals.set(decimals);

        if let Some(initial_supply) = initial_supply {
            self.total_supply.set(initial_supply);
            self.balances.set(&caller, initial_supply);

            if !initial_supply.is_zero() {
                self.env().emit_event(Transfer {
                    from: None,
                    to: Some(caller),
                    amount: initial_supply
                });
            }
        }
    }

    /// Transfers tokens from the caller to the recipient.
    pub fn transfer(&mut self, recipient: &Address, amount: &U256) {
        let caller = self.env().caller();
        self.raw_transfer(&caller, recipient, amount);
    }

    /// Transfers tokens from the owner to the recipient using the spender's allowance.
    pub fn transfer_from(&mut self, owner: &Address, recipient: &Address, amount: &U256) {
        let spender = self.env().caller();

        self.spend_allowance(owner, &spender, amount);
        self.raw_transfer(owner, recipient, amount);
    }

    /// Approves the spender to spend the given amount of tokens on behalf of the caller.
    pub fn approve(&mut self, spender: &Address, amount: &U256) {
        let owner = self.env().caller();

        self.allowances.set(&(owner, *spender), *amount);
        self.env().emit_event(Approval {
            owner,
            spender: *spender,
            value: *amount
        });
    }

    /// Returns the name of the token.
    pub fn name(&self) -> String {
        self.name.get_or_revert_with(Error::NameNotSet)
    }

    /// Returns the symbol of the token.
    pub fn symbol(&self) -> String {
        self.symbol.get_or_revert_with(Error::SymbolNotSet)
    }

    /// Returns the number of decimals the token uses.
    pub fn decimals(&self) -> u8 {
        self.decimals.get_or_revert_with(Error::DecimalsNotSet)
    }

    /// Returns the total supply of the token.
    pub fn total_supply(&self) -> U256 {
        self.total_supply.get_or_default()
    }

    /// Returns the balance of the given address.
    pub fn balance_of(&self, address: &Address) -> U256 {
        self.balances.get_or_default(address)
    }

    /// Returns the amount of tokens the owner has allowed the spender to spend.
    pub fn allowance(&self, owner: &Address, spender: &Address) -> U256 {
        self.allowances.get_or_default(&(*owner, *spender))
    }
}

impl Erc20 {
    /// Mints new tokens and assigns them to the given address.
    /// SECURITY: Do not expose this function publicly without proper access control.
    pub fn mint(&mut self, address: &Address, amount: &U256) {
        self.total_supply.add(*amount);
        self.balances.add(address, *amount);

        self.env().emit_event(Transfer {
            from: None,
            to: Some(*address),
            amount: *amount
        });
    }

    /// Burns the given amount of tokens from the given address.
    /// SECURITY: Do not expose this function publicly without proper access control.
    pub fn burn(&mut self, address: &Address, amount: &U256) {
        if self.balance_of(address) < *amount {
            self.env().revert(Error::InsufficientBalance);
        }
        self.total_supply.subtract(*amount);
        self.balances.subtract(address, *amount);

        self.env().emit_event(Transfer {
            from: Some(*address),
            to: None,
            amount: *amount
        });
    }

    fn raw_transfer(&mut self, owner: &Address, recipient: &Address, amount: &U256) {
        if *amount > self.balances.get_or_default(owner) {
            self.env().revert(Error::InsufficientBalance)
        }

        self.balances.subtract(owner, *amount);
        self.balances.add(recipient, *amount);

        self.env().emit_event(Transfer {
            from: Some(*owner),
            to: Some(*recipient),
            amount: *amount
        });
    }

    fn spend_allowance(&mut self, owner: &Address, spender: &Address, amount: &U256) {
        let allowance = self.allowances.get_or_default(&(*owner, *spender));
        if allowance < *amount {
            self.env().revert(Error::InsufficientAllowance)
        }
        self.allowances.subtract(&(*owner, *spender), *amount);

        self.env().emit_event(Approval {
            owner: *owner,
            spender: *spender,
            value: allowance - *amount
        });
    }
}

/// ERC20 Events
pub mod events {
    use odra::casper_event_standard;
    use odra::casper_types::U256;
    use odra::prelude::*;

    /// Transfer event
    #[odra::event]
    pub struct Transfer {
        /// Sender of the tokens.
        pub from: Option<Address>,
        /// Recipient of the tokens.
        pub to: Option<Address>,
        /// Amount of tokens transferred.
        pub amount: U256
    }

    /// Approval event
    #[odra::event]
    pub struct Approval {
        /// Owner of the tokens.
        pub owner: Address,
        /// Spender of the tokens.
        pub spender: Address,
        /// Amount of tokens approved.
        pub value: U256
    }
}

/// ERC20 Errors
pub mod errors {
    use odra::prelude::*;

    /// ERC20 errors
    #[odra::odra_error]
    pub enum Error {
        /// Insufficient balance
        InsufficientBalance = 30_000,
        /// Insufficient allowance
        InsufficientAllowance = 30_001,
        /// Name not set
        NameNotSet = 30_002,
        /// Symbol not set
        SymbolNotSet = 30_003,
        /// Decimals not set
        DecimalsNotSet = 30_004
    }
}

/// Contracts the tests deploy. They are outside `cfg(test)` and listed in `Odra.toml`, so
/// `cargo odra test -b casper` builds them to wasm and the tests run on both backends.
mod utils {
    #![allow(missing_docs)]
    #![allow(dead_code)]
    use super::*;

    /// Erc20 composed without calling `init`, with `mint` and `burn` exposed.
    #[odra::module]
    pub struct MintableErc20 {
        erc20: SubModule<Erc20>
    }

    #[odra::module]
    impl MintableErc20 {
        delegate! {
            to self.erc20 {
                fn name(&self) -> String;
                fn symbol(&self) -> String;
                fn decimals(&self) -> u8;
                fn total_supply(&self) -> U256;
                fn balance_of(&self, address: &Address) -> U256;
                fn mint(&mut self, address: &Address, amount: &U256);
                fn burn(&mut self, address: &Address, amount: &U256);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::utils::*;
    use super::{
        errors::Error,
        events::{Approval, Transfer},
        Erc20, Erc20HostRef, Erc20InitArgs
    };
    use crate::test_utils::last_event_is;
    use odra::{
        casper_types::U256,
        host::{Deployer, HostEnv, NoArgs},
        prelude::*
    };

    const NAME: &str = "Plascoin";
    const SYMBOL: &str = "PLS";
    const DECIMALS: u8 = 10;
    const INITIAL_SUPPLY: u32 = 10_000;

    fn setup() -> (HostEnv, Erc20HostRef) {
        let env = odra_test::env();
        (
            env.clone(),
            Erc20::deploy(
                &env,
                Erc20InitArgs {
                    symbol: SYMBOL.to_string(),
                    name: NAME.to_string(),
                    decimals: DECIMALS,
                    initial_supply: Some(INITIAL_SUPPLY.into())
                }
            )
        )
    }

    #[test]
    fn initialization() {
        // When deploy a contract with the initial supply.
        let (env, erc20) = setup();

        // Then the contract has the metadata set.
        assert_eq!(erc20.symbol(), SYMBOL.to_string());
        assert_eq!(erc20.name(), NAME.to_string());
        assert_eq!(erc20.decimals(), DECIMALS);

        // Then the total supply is updated.
        assert_eq!(erc20.total_supply(), INITIAL_SUPPLY.into());

        // Then a Transfer event was emitted.
        assert!(env.emitted_event(
            &erc20,
            Transfer {
                from: None,
                to: Some(env.get_account(0)),
                amount: INITIAL_SUPPLY.into()
            }
        ));
    }

    #[test]
    fn transfer_works() {
        // Given a new contract.
        let (env, mut erc20) = setup();

        // When transfer tokens to a recipient.
        let sender = env.get_account(0);
        let recipient = env.get_account(1);
        let amount = 1_000.into();
        erc20.transfer(&recipient, &amount);

        // Then the sender balance is deducted.
        assert_eq!(
            erc20.balance_of(&sender),
            U256::from(INITIAL_SUPPLY) - amount
        );

        // Then the recipient balance is updated.
        assert_eq!(erc20.balance_of(&recipient), amount);

        // Then Transfer event was emitted.
        assert!(env.emitted_event(
            &erc20,
            Transfer {
                from: Some(sender),
                to: Some(recipient),
                amount
            }
        ));
    }

    #[test]
    fn transfer_error() {
        // Given a new contract.
        let (env, mut erc20) = setup();

        // When the transfer amount exceeds the sender balance.
        let recipient = env.get_account(1);
        let amount = U256::from(INITIAL_SUPPLY) + U256::one();

        // Then an error occurs.
        assert_eq!(
            erc20.try_transfer(&recipient, &amount),
            Err(Error::InsufficientBalance.into())
        );
    }

    #[test]
    fn transfer_of_the_whole_balance_works() {
        let (env, mut erc20) = setup();
        let (sender, recipient) = (env.get_account(0), env.get_account(1));

        erc20.transfer(&recipient, &INITIAL_SUPPLY.into());

        assert_eq!(erc20.balance_of(&sender), U256::zero());
        assert_eq!(erc20.balance_of(&recipient), INITIAL_SUPPLY.into());
    }

    #[test]
    fn init_with_zero_or_no_supply_emits_nothing() {
        let env = odra_test::env();
        for initial_supply in [Some(U256::zero()), None] {
            let erc20 = Erc20::deploy(
                &env,
                Erc20InitArgs {
                    symbol: SYMBOL.to_string(),
                    name: NAME.to_string(),
                    decimals: DECIMALS,
                    initial_supply
                }
            );
            assert_eq!(erc20.total_supply(), U256::zero());
            assert_eq!(env.events_count(&erc20), 0);
        }
    }

    #[test]
    fn init_gives_the_initial_supply_to_the_deployer() {
        let (env, erc20) = setup();

        assert_eq!(erc20.balance_of(&env.get_account(0)), INITIAL_SUPPLY.into());
        assert_eq!(erc20.balance_of(&env.get_account(1)), U256::zero());
    }

    #[test]
    fn transfer_from_and_approval_work() {
        let (env, mut erc20) = setup();

        let (owner, recipient, spender) =
            (env.get_account(0), env.get_account(1), env.get_account(2));
        let approved_amount = 3_000.into();
        let transfer_amount = 1_000.into();

        assert_eq!(erc20.balance_of(&owner), U256::from(INITIAL_SUPPLY));

        // Owner approves Spender.
        erc20.approve(&spender, &approved_amount);

        // Allowance was recorded.
        assert_eq!(erc20.allowance(&owner, &spender), approved_amount);
        assert!(env.emitted_event(
            &erc20,
            Approval {
                owner,
                spender,
                value: approved_amount
            }
        ));

        // Spender transfers tokens from Owner to Recipient.
        env.set_caller(spender);
        erc20.transfer_from(&owner, &recipient, &transfer_amount);

        // Tokens are transferred and allowance decremented.
        assert_eq!(
            erc20.balance_of(&owner),
            U256::from(INITIAL_SUPPLY) - transfer_amount
        );
        assert_eq!(erc20.balance_of(&recipient), transfer_amount);
        assert_eq!(
            erc20.allowance(&owner, &spender),
            approved_amount - transfer_amount
        );
        assert!(env.emitted_event(
            &erc20,
            Approval {
                owner,
                spender,
                value: approved_amount - transfer_amount
            }
        ));
        assert!(env.emitted_event(
            &erc20,
            Transfer {
                from: Some(owner),
                to: Some(recipient),
                amount: transfer_amount
            }
        ));
    }

    #[test]
    fn transfer_from_error() {
        // Given a new instance.
        let (env, mut erc20) = setup();

        // When the spender's allowance is zero.
        let (owner, spender, recipient) =
            (env.get_account(0), env.get_account(1), env.get_account(2));
        let amount = 1_000.into();
        env.set_caller(spender);

        // Then transfer fails.
        assert_eq!(
            erc20.try_transfer_from(&owner, &recipient, &amount),
            Err(Error::InsufficientAllowance.into())
        );
    }

    #[test]
    fn transfer_from_can_spend_the_whole_allowance() {
        let (env, mut erc20) = setup();
        let (owner, spender, recipient) =
            (env.get_account(0), env.get_account(1), env.get_account(2));
        let amount = 1_000.into();
        erc20.approve(&spender, &amount);

        env.set_caller(spender);
        erc20.transfer_from(&owner, &recipient, &amount);

        assert_eq!(erc20.allowance(&owner, &spender), U256::zero());
        assert_eq!(erc20.balance_of(&recipient), amount);
        assert_eq!(
            erc20.try_transfer_from(&owner, &recipient, &U256::one()),
            Err(Error::InsufficientAllowance.into())
        );
    }

    #[test]
    fn metadata_not_set_reverts_with_its_own_error() {
        let env = odra_test::env();
        let erc20 = MintableErc20::deploy(&env, NoArgs);

        assert_eq!(erc20.try_name(), Err(Error::NameNotSet.into()));
        assert_eq!(erc20.try_symbol(), Err(Error::SymbolNotSet.into()));
        assert_eq!(erc20.try_decimals(), Err(Error::DecimalsNotSet.into()));
    }

    #[test]
    fn mint_and_burn_update_the_supply_and_emit_transfers() {
        let env = odra_test::env();
        let mut erc20 = MintableErc20::deploy(&env, NoArgs);
        let (alice, bob) = (env.get_account(1), env.get_account(2));

        erc20.mint(&alice, &100.into());
        erc20.mint(&bob, &50.into());
        assert_eq!(erc20.total_supply(), 150.into());
        assert_eq!(erc20.balance_of(&alice), 100.into());
        assert!(env.emitted_event(
            &erc20,
            Transfer {
                from: None,
                to: Some(alice),
                amount: 100.into()
            }
        ));

        erc20.burn(&alice, &100.into());
        assert_eq!(erc20.total_supply(), 50.into());
        assert_eq!(erc20.balance_of(&alice), U256::zero());
        assert!(last_event_is(
            &env,
            &erc20,
            Transfer {
                from: Some(alice),
                to: None,
                amount: 100.into()
            }
        ));

        assert_eq!(
            erc20.try_burn(&bob, &51.into()),
            Err(Error::InsufficientBalance.into())
        );
        assert_eq!(erc20.balance_of(&bob), 50.into());
    }
}
