//! A factory's child and the factory name each other: `factory = F` on the child,
//! `factory_of = C` on the factory, on the impl blocks too.
use odra::factory::Children;
use odra::prelude::*;

// Names a module that is not a factory.
#[odra::module(factory = Plain)]
pub struct Orphan {
    value: Var<u32>
}

#[odra::module(factory = Plain)]
impl Orphan {
    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }
}

#[odra::module]
pub struct Plain {
    value: Var<u32>
}

#[odra::module]
impl Plain {
    pub fn get(&self) -> u32 {
        self.value.get_or_default()
    }
}

// The factory of a module that does not name it.
#[odra::module(factory_of = Plain)]
pub struct PlainFactory {
    children: SubModule<Children<Plain>>
}

#[odra::module(factory_of = Plain)]
impl PlainFactory {
    pub fn create(&mut self, name: String) -> Address {
        self.children.deploy(&name, odra::host::NoArgs)
    }
}

// `factory_of` on the struct only.
#[odra::module(factory = HalfFactory)]
pub struct Half {
    value: Var<u32>
}

#[odra::module(factory = HalfFactory)]
impl Half {
    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }
}

#[odra::module(factory_of = Half)]
pub struct HalfFactory {
    children: SubModule<Children<Half>>
}

#[odra::module]
impl HalfFactory {
    pub fn count(&self) -> u32 {
        self.children.len()
    }
}

fn main() {}
