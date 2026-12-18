//! `factory = <value>` other than `on` / `off` names the factory of a child: it must be a type
//! in scope.
use odra::prelude::*;

#[odra::module(factory = CounterFactroy)]
pub struct Counter {
    value: Var<u32>
}

#[odra::module(factory = CounterFactroy)]
impl Counter {
    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }
}

fn main() {}
