//! `#[cfg]` on a module field applies to everything generated for it: with the cfg off, the
//! field, its instance in `Module::new`, its storage layout entry, and the events, errors and
//! custom types read from its type are all gone, and the module still builds. The other fields
//! keep their storage index. `cfg(false)` is never set, `cfg(true)` always is.
#![deny(warnings)]

use odra::prelude::*;
use odra::schema::{SchemaStorageLayout, StorageKind};

/// Exists only with the cfg on, like the fields that use it.
#[cfg(false)]
#[odra::odra_type]
pub struct Hidden {
    value: u32
}

/// Exists only with the cfg on.
#[cfg(false)]
#[odra::event]
pub struct HiddenEvent {
    value: u32
}

/// Exists only with the cfg on.
#[cfg(false)]
#[odra::odra_error]
pub enum HiddenError {
    Hidden = 1
}

/// A submodule that exists only with the cfg on.
#[cfg(false)]
#[odra::module(events = [HiddenEvent], errors = HiddenError)]
pub struct HiddenModule {
    value: Var<Hidden>
}

#[cfg(false)]
#[odra::module]
impl HiddenModule {}

#[odra::module]
pub struct CfgFields {
    #[cfg(false)]
    hidden: Var<Hidden>,
    #[cfg(false)]
    sub: SubModule<HiddenModule>,
    value: Var<u32>,
    #[cfg(true)]
    shown: Var<u32>
}

#[odra::module]
impl CfgFields {
    pub fn get(&self) -> u32 {
        self.value.get_or_default() + self.shown.get_or_default()
    }
}

fn main() {
    let StorageKind::Module { fields } = <CfgFields as SchemaStorageLayout>::storage_kind() else {
        panic!("a module's storage is a module");
    };
    let fields = fields
        .into_iter()
        .map(|f| (f.name, f.index))
        .collect::<Vec<_>>();
    assert_eq!(fields, [(String::from("value"), 3), (String::from("shown"), 4)]);
}
