//! A factory with its own logic and its child in another module: the child names the factory
//! (`factory = ..` takes the factory's ident in scope), the factory names the child by path.
//! An entry point of the factory and one of the child may share a name when one of them is
//! `#[cfg]`'d out. A factory with its own logic may have a `new_contract`, reserved elsewhere.
#![deny(warnings)]

use odra::factory::{ChildOf, Children, FactoryChild, FactoryOf};
use odra::prelude::*;

mod child {
    use super::CounterFactory;
    use odra::prelude::*;

    #[odra::module(factory = CounterFactory)]
    pub struct Counter {
        value: Var<u32>
    }

    #[odra::module(factory = CounterFactory)]
    impl Counter {
        pub fn init(&mut self, value: u32) {
            self.value.set(value);
        }

        pub fn upgrade(&mut self) {}

        pub fn value(&self) -> u32 {
            self.value.get_or_default()
        }

        #[cfg(false)]
        pub fn total(&self) -> u32 {
            0
        }
    }
}

#[odra::module(factory_of = child::Counter)]
pub struct CounterFactory {
    counters: SubModule<Children<child::Counter>>
}

#[odra::module(factory_of = child::Counter)]
impl CounterFactory {
    pub fn create(&mut self, name: String, value: u32) -> Address {
        self.counters
            .deploy(&name, child::CounterInitArgs { value })
    }

    pub fn total(&self) -> u32 {
        self.counters.len()
    }

    /// The entry point of a factory generated with `factory = on`, kept by one that replaces it.
    pub fn new_contract(&mut self, contract_name: String, value: u32) -> Address {
        self.create(contract_name, value)
    }
}

fn child_of<F: FactoryOf>() -> &'static str {
    <F::Child as FactoryChild>::KIND
}

fn main() {
    assert_eq!(child_of::<CounterFactory>(), "Counter");
    assert_eq!(
        <child::Counter as ChildOf<CounterFactory>>::ENTRY_POINT_NAMES,
        &["value"]
    );
}
