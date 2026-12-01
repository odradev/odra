//! The codes from 64535 (`MaxUserError`) up are Odra's own errors, written or implied (#835).
#[odra::odra_error]
pub enum Error {
    Largest = 64534,
    Implied,
    Max = 65535,
    Fine = 1
}

fn main() {}
