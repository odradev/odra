//! A payable call hands the callee a cargo purse. These contracts check that a balance found in
//! that purse before a payable call does not reach the next callee.
use odra::casper_types::U512;
use odra::prelude::*;
use odra::ContractRef;

use crate::features::native_token::WalletProxyContractRef;

/// A callee that keeps the cargo purse of a payable call and later puts 1 mote into it, so the
/// purse is not empty before the payer's next payable call.
#[odra::module]
pub struct PurseKeeper {
    kept: Var<u32>
}

#[odra::module]
impl PurseKeeper {
    /// A payable entry point an account calls.
    #[odra(payable)]
    pub fn pay(&mut self) {
        self.keep_cargo_purse();
    }

    /// The payable entry point a [crate::features::native_token::WalletProxy] calls.
    #[odra(payable)]
    pub fn deposit(&mut self) {
        self.keep_cargo_purse();
    }

    /// Puts 1 mote of this contract's balance into the kept purse.
    pub fn poke(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            use odra::odra_casper_wasm_env::casper_contract::contract_api::{runtime, system};
            use odra::odra_casper_wasm_env::casper_contract::unwrap_or_revert::UnwrapOrRevert as U;
            use odra::odra_casper_wasm_env::host_functions::get_or_create_main_purse;
            let purse = runtime::get_key("kept_purse")
                .and_then(|key| key.into_uref())
                .unwrap_or_else(|| self.env().revert(ExecutionError::MissingArg));
            let main_purse = get_or_create_main_purse();
            U::unwrap_or_revert(system::transfer_from_purse_to_purse(
                main_purse,
                purse,
                U512::one(),
                None
            ));
        }
    }

    /// How many cargo purses were kept.
    pub fn kept(&self) -> u32 {
        self.kept.get_or_default()
    }

    fn keep_cargo_purse(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            use odra::casper_types::URef;
            use odra::odra_casper_wasm_env::casper_contract::contract_api::runtime;
            let purse: URef = runtime::get_named_arg("cargo_purse");
            runtime::put_key("kept_purse", purse.into());
        }
        self.kept.set(self.kept.get_or_default() + 1);
    }
}

/// A payable callee that calls back into the payer, which then makes another payable call.
#[odra::module]
pub struct Bouncer {
    proxy: Var<Address>,
    wallet: Var<Address>
}

#[odra::module]
impl Bouncer {
    /// Sets the [crate::features::native_token::WalletProxy] to call back and the wallet it pays.
    pub fn init(&mut self, proxy: Address, wallet: Address) {
        self.proxy.set(proxy);
        self.wallet.set(wallet);
    }

    /// Keeps the attached value and makes the proxy forward its balance to the wallet.
    #[odra(payable)]
    pub fn deposit(&mut self) {
        let proxy = self.proxy.get_or_revert_with(ExecutionError::MissingArg);
        let wallet = self.wallet.get_or_revert_with(ExecutionError::MissingArg);
        WalletProxyContractRef::new(self.env(), proxy).forward_balance(&wallet);
    }

    /// This contract's balance.
    pub fn balance(&self) -> U512 {
        self.env().self_balance()
    }
}

#[cfg(test)]
mod tests {
    use super::{Bouncer, BouncerInitArgs, PurseKeeper};
    use crate::features::native_token::{PublicWallet, WalletProxy};
    use odra::{
        casper_types::U512,
        host::{Deployer, HostRef, NoArgs},
        prelude::Addressable
    };

    #[test]
    fn a_balance_left_in_the_cargo_purse_does_not_block_an_account() {
        let env = odra_test::env();
        let alice = env.get_account(1);
        let mut keeper = PurseKeeper::deploy(&env, NoArgs);
        let wallet = PublicWallet::deploy(&env, NoArgs);

        // Alice pays the keeper once, and it keeps her cargo purse.
        env.set_caller(alice);
        keeper.with_tokens(U512::from(10)).pay();
        assert_eq!(keeper.kept(), 1);

        // Later somebody else makes the keeper put 1 mote into it.
        env.set_caller(env.get_account(2));
        keeper.poke();

        // Alice's next payable call works, and the callee gets exactly what she sent.
        env.set_caller(alice);
        wallet.with_tokens(U512::from(7)).deposit();
        assert_eq!(env.balance_of(&wallet), U512::from(7));
    }

    #[test]
    fn a_balance_left_in_a_contracts_cargo_purse_does_not_reach_the_next_callee() {
        let env = odra_test::env();
        let mut keeper = PurseKeeper::deploy(&env, NoArgs);
        let wallet = PublicWallet::deploy(&env, NoArgs);
        let proxy = WalletProxy::deploy(&env, NoArgs);

        // The proxy pays the keeper once, and it keeps the proxy's cargo purse.
        proxy.with_tokens(U512::from(10)).forward(&keeper.address());
        assert_eq!(keeper.kept(), 1);
        keeper.poke();

        // The proxy's next payable call: the wallet gets exactly the amount.
        proxy.with_tokens(U512::from(5)).forward(&wallet.address());
        assert_eq!(env.balance_of(&wallet), U512::from(5));
    }

    #[test]
    fn a_payable_call_made_while_the_payer_is_reentered() {
        let env = odra_test::env();
        let wallet = PublicWallet::deploy(&env, NoArgs);
        let proxy = WalletProxy::deploy(&env, NoArgs);
        let bouncer = Bouncer::deploy(
            &env,
            BouncerInitArgs {
                proxy: proxy.address(),
                wallet: wallet.address()
            }
        );
        proxy.with_tokens(U512::from(4)).fund();

        // The proxy pays the bouncer 10; inside that call the bouncer makes the proxy pay its
        // balance (4) to the wallet. Each callee gets exactly its own amount.
        proxy
            .with_tokens(U512::from(10))
            .forward(&bouncer.address());
        assert_eq!(env.balance_of(&bouncer), U512::from(10));
        assert_eq!(env.balance_of(&wallet), U512::from(4));
        assert_eq!(env.balance_of(&proxy), U512::zero());
    }
}
