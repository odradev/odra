//! Steps of `tests/features/flipper.feature`.
use crate::common::world::TestWorld;
use cucumber::{given, then, when};
use odra::host::{Deployer, NoArgs};
use odra_bdd::types::account::Account;
use {{project-name}}::flipper::Flipper;

#[given("Flipper is deployed")]
fn deploy(world: &mut TestWorld) {
    world.flipper = Some(Flipper::deploy(world.env(), NoArgs));
}

#[when(expr = "{account} flips it")]
fn flip(world: &mut TestWorld, caller: Account) {
    world.bdd.set_caller(&caller);
    world.flipper().flip();
}

#[when(expr = "{account} sets it to {word}")]
fn set(world: &mut TestWorld, caller: Account, value: bool) {
    world.bdd.set_caller(&caller);
    world.flipper().set(value);
}

#[then(expr = "it is {word}")]
fn check(world: &mut TestWorld, expected: bool) {
    assert_eq!(world.flipper().get(), expected);
}
