//! A factory and its child share the factory's wasm, so they have no entry point of the same
//! name; `init` and `upgrade` are the exception, the factory runs the child's.
use odra::factory::Children;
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

    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }
}

#[odra::module(factory_of = Counter)]
pub struct CounterFactory {
    counters: SubModule<Children<Counter>>,
    total: Var<u32>
}

#[odra::module(factory_of = Counter)]
impl CounterFactory {
    pub fn init(&mut self) {
        self.total.set(0);
    }

    pub fn create(&mut self, name: String, value: u32) -> Address {
        self.counters.deploy(&name, CounterInitArgs { value })
    }

    pub fn value(&self) -> u32 {
        self.total.get_or_default()
    }
}

fn main() {}
