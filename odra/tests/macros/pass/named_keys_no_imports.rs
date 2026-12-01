//! The `odra::named_keys` macros need nothing but the `odra` dependency: no `base64`, and no
//! prelude for `String` or `UnwrapOrRevert` (#837). The 4-argument `compound_key_value_storage!`
//! calls the 5-argument one by its full path.
#![deny(warnings)]

// The `impl Module` that `#[odra::module]` emits for each struct needs the trait in scope until
// #838 is fixed.
use odra::module::Module;

odra::named_keys::single_value_storage!(
    Name,
    odra::prelude::String,
    "name",
    odra::prelude::ExecutionError::UnwrapError
);
odra::named_keys::single_value_storage!(Symbol, odra::prelude::String, "symbol");
odra::named_keys::key_value_storage!(Labels, "labels", u32);
odra::named_keys::base64_encoded_key_value_storage!(Balances, "balances", odra::prelude::Address, u64);
odra::named_keys::dictionary_value_storage!(Total, u64, "totals", "total");
odra::named_keys::compound_key_value_storage!(Allowances, "allowances", odra::prelude::Address, u64);
odra::named_keys::compound_key_value_storage!(Grants, "grants", u32, odra::prelude::Address, bool);

fn main() {}
