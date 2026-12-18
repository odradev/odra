//! Steps of `tests/features/token.feature`: what accounts do with `MyToken`.
use crate::common::world::TestWorld;
use cucumber::{given, then, when};
use odra::casper_types::U256;
use odra::host::Deployer;
use odra_bdd::types::account::Account;
use {{project-name}}::token::{MyToken, MyTokenInitArgs};

#[given(expr = "MyToken is deployed by {account}")]
fn deploy(world: &mut TestWorld, owner: Account) {
    world.bdd.set_caller(&owner);
    let init_args = MyTokenInitArgs {
        name: "MyToken".to_string(),
        symbol: "MT".to_string(),
    };
    world.token = Some(MyToken::deploy(world.env(), init_args));
}

#[when(expr = "{account} mints token {int} to {account}")]
fn mint(world: &mut TestWorld, minter: Account, id: u64, to: Account) {
    world.bdd.set_caller(&minter);
    let to = world.bdd.get_address(&to);
    world.token().mint(to, U256::from(id), vec![]);
}

#[given(expr = "{account} minted token {int} to {account}")]
fn minted(world: &mut TestWorld, minter: Account, id: u64, to: Account) {
    mint(world, minter, id, to);
}

#[when(expr = "{account} tries to mint token {int} to {account}")]
fn try_mint(world: &mut TestWorld, minter: Account, id: u64, to: Account) {
    world.bdd.set_caller(&minter);
    let to = world.bdd.get_address(&to);
    let result = world.token().try_mint(to, U256::from(id), vec![]);
    world.record(result);
}

#[when(expr = "{account} transfers token {int} to {account}")]
fn transfer(world: &mut TestWorld, from: Account, id: u64, to: Account) {
    world.bdd.set_caller(&from);
    let from = world.bdd.get_address(&from);
    let to = world.bdd.get_address(&to);
    world.token().transfer_from(from, to, U256::from(id));
}

#[when(expr = "{account} tries to burn token {int}")]
fn try_burn(world: &mut TestWorld, caller: Account, id: u64) {
    world.bdd.set_caller(&caller);
    let result = world.token().try_burn(U256::from(id));
    world.record(result);
}

#[then(expr = "{account} owns token {int}")]
fn check_owner(world: &mut TestWorld, owner: Account, id: u64) {
    let owner = world.bdd.get_address(&owner);
    assert_eq!(world.token().owner_of(U256::from(id)), Some(owner));
}

#[then(expr = "{account} holds {int} token(s)")]
fn check_balance(world: &mut TestWorld, account: Account, expected: u64) {
    let address = world.bdd.get_address(&account);
    assert_eq!(world.token().balance_of(address), U256::from(expected));
}

#[then(expr = "token {int} does not exist")]
fn check_burnt(world: &mut TestWorld, id: u64) {
    assert_eq!(world.token().owner_of(U256::from(id)), None);
}
