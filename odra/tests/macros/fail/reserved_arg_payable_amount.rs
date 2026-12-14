use odra::casper_types::U512;
use odra::prelude::*;

#[odra::module]
pub struct Contract {
    value: Var<U512>
}

#[odra::module]
impl Contract {
    #[odra(payable)]
    pub fn buy(&mut self, amount: u64) {
        self.value.set(self.env().attached_value() + U512::from(amount));
    }

    // `amount` is an ordinary argument of an entry point that is not payable.
    pub fn transfer(&mut self, amount: U512) {
        self.value.set(amount);
    }
}

fn main() {}
