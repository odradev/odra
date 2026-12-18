//! Steps of `tests/features/token.feature`: what accounts do with `MyToken`.
use crate::common::{params::Tokens, world::TestWorld};
use cucumber::{given, then, when};
use odra::host::Deployer;
use odra_bdd::types::account::Account;
use {{project-name}}::token::{MyToken, MyTokenInitArgs};

#[given(expr = "MyToken is deployed with {tokens} tokens for {account}")]
fn deploy(world: &mut TestWorld, supply: Tokens, owner: Account) {
    world.bdd.set_caller(&owner);
    let init_args = MyTokenInitArgs {
        name: "MyToken".to_string(),
        symbol: "MT".to_string(),
        decimals: 9,
        initial_supply: supply.amount(),
    };
    world.token = Some(MyToken::deploy(world.env(), init_args));
}

#[when(expr = "{account} transfers {tokens} tokens to {account}")]
fn transfer(world: &mut TestWorld, from: Account, amount: Tokens, to: Account) {
    world.bdd.set_caller(&from);
    let to = world.bdd.get_address(&to);
    world.token().transfer(&to, &amount.amount());
}

#[when(expr = "{account} tries to transfer {tokens} tokens to {account}")]
fn try_transfer(world: &mut TestWorld, from: Account, amount: Tokens, to: Account) {
    world.bdd.set_caller(&from);
    let to = world.bdd.get_address(&to);
    let result = world.token().try_transfer(&to, &amount.amount());
    world.record(result);
}

#[when(expr = "{account} allows {account} to spend {tokens} tokens")]
fn approve(world: &mut TestWorld, owner: Account, spender: Account, amount: Tokens) {
    world.bdd.set_caller(&owner);
    let spender = world.bdd.get_address(&spender);
    world.token().approve(&spender, &amount.amount());
}

#[when(expr = "{account} tries to move {tokens} tokens from {account} to {account}")]
fn try_transfer_from(
    world: &mut TestWorld,
    spender: Account,
    amount: Tokens,
    owner: Account,
    to: Account,
) {
    world.bdd.set_caller(&spender);
    let owner = world.bdd.get_address(&owner);
    let to = world.bdd.get_address(&to);
    let result = world.token().try_transfer_from(&owner, &to, &amount.amount());
    world.record(result);
}

#[then(expr = "{account} holds {tokens} tokens")]
fn check_balance(world: &mut TestWorld, account: Account, expected: Tokens) {
    let address = world.bdd.get_address(&account);
    let balance = Tokens::from(world.token().balance_of(&address));
    assert_eq!(balance, expected, "{account} holds {balance:?}, expected {expected:?}");
}

#[then(expr = "{account} may still spend {tokens} tokens of {account}")]
fn check_allowance(world: &mut TestWorld, spender: Account, expected: Tokens, owner: Account) {
    let spender = world.bdd.get_address(&spender);
    let owner = world.bdd.get_address(&owner);
    let allowance = Tokens::from(world.token().allowance(&owner, &spender));
    assert_eq!(allowance, expected);
}
