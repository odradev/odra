//! `Self` in an external contract's signature has no type to stand for: in the trait it is the
//! implementor, in the generated contract refs the ref. (In a module it is the module, see
//! `pass/self_in_signature.rs`.)
#[odra::external_contract]
pub trait Merger {
    fn merge(&self, other: Self) -> Option<Self>;
    fn total(&self) -> u32;
}

fn main() {}
