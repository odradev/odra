//! A module is a factory or the child of one, not both.
use odra::prelude::*;

#[odra::module(factory = Parent, factory_of = Child)]
pub struct Both {
    value: Var<u32>
}

#[odra::module(factory = on, factory_of = Child)]
pub struct Generated {
    value: Var<u32>
}

fn main() {}
