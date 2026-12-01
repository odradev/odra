//! `init` and `upgrade` define how the contract is installed, which cannot depend on a cfg.
use odra::prelude::*;

#[odra::module]
pub struct Contract0 {
    value: Var<u32>
}

#[odra::module]
impl Contract0 {
    #[cfg(true)]
    pub fn init(&mut self) {}
}

#[odra::module]
pub struct Contract1 {
    value: Var<u32>
}

#[odra::module]
impl Contract1 {
    #[cfg(true)]
    pub fn upgrade(&mut self) {}
}

fn main() {}
