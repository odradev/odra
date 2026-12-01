//! `Self` in an entry point's argument or return type is the module, also in the generated
//! contract and host refs, where `Self` is the ref (#759).
#![deny(warnings)]

use odra::prelude::*;

#[odra::module]
pub struct Bytes {
    value: Var<[u8; 4]>
}

impl Bytes {
    const LEN: usize = 4;
}

#[odra::module]
impl Bytes {
    pub fn set(&mut self, value: [u8; Self::LEN]) {
        self.value.set(value);
    }

    pub fn get(&self) -> [u8; Self::LEN] {
        self.value.get_or_default()
    }

    pub fn first(&self, values: Vec<[u8; Self::LEN]>) -> Option<[u8; Self::LEN]> {
        values.first().copied()
    }
}

fn calls(bytes: &mut BytesHostRef) {
    bytes.set([1, 2, 3, 4]);
    let _: [u8; 4] = bytes.get();
    let _: Option<[u8; 4]> = bytes.first(vec![[0; 4]]);
}

fn main() {
    let _ = calls;
}
