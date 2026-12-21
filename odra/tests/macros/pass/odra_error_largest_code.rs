//! 64534 is the largest user error code (#835).
use odra::prelude::*;

#[odra::odra_error]
pub enum Error {
    Small = 1,
    Largest = 64534
}

fn main() {}
