//! The public surface of the `odra` facade: every item it re-exports, named by its `odra::` path.
//!
//! The code `odra-macros` generates and the code users write refer to these paths, so a
//! re-export that goes missing breaks every contract that uses it. Each test names its item the
//! way a user would and checks one thing only that item gives, so a path that points elsewhere
//! fails too.
#![cfg(not(target_arch = "wasm32"))]
#![allow(missing_docs)]

use odra::prelude::*;

#[test]
fn args_is_the_core_args_module() {
    let none: odra::args::Maybe<u32> = odra::args::Maybe::None;
    assert!(none.is_none());
    assert_eq!(odra::args::Maybe::Some(7u32).unwrap_or(1), 7);
}

#[test]
fn consts_are_the_core_named_keys() {
    assert_eq!(odra::consts::RESULT_KEY, "__result");
    assert_eq!(odra::consts::CONSTRUCTOR_NAME, "init");
}

#[test]
fn contract_def_has_the_entrypoint_definitions() {
    let ty = odra::contract_def::EntrypointType::Public;
    assert!(matches!(ty, odra::contract_def::EntrypointType::Public));
    assert!(odra::contract_def::cl_type_has_any(
        &odra::casper_types::CLType::Any
    ));
    assert!(!odra::contract_def::cl_type_has_any(
        &odra::casper_types::CLType::U8
    ));
}

#[test]
fn entry_point_and_entry_point_callback_are_two_modules() {
    fn is_type<T>() -> &'static str {
        core::any::type_name::<T>()
    }
    assert_eq!(
        is_type::<odra::entry_point::EntryPoint>(),
        "odra_core::entry_point::EntryPoint"
    );
    assert_eq!(
        is_type::<odra::entry_point_callback::EntryPoint>(),
        "odra_core::entry_point_callback::EntryPoint"
    );
    assert_eq!(
        is_type::<odra::entry_point_callback::EntryPointsCallerFn>(),
        core::any::type_name::<fn() -> odra::entry_point_callback::EntryPointsCaller>()
    );
}

#[test]
fn host_has_the_host_env() {
    assert_eq!(
        core::any::type_name::<odra::host::HostEnv>(),
        "odra_core::host::HostEnv"
    );
}

#[test]
fn module_has_the_module_traits() {
    fn sub_module_of<T: odra::module::Module>() -> &'static str {
        core::any::type_name::<odra::module::SubModule<T>>()
    }
    assert!(sub_module_of::<Counter>().starts_with("odra_core::module::SubModule<"));
}

#[test]
fn uints_convert_to_u256() {
    use odra::casper_types::{U256, U512};
    use odra::uints::ToU256;
    assert_eq!(U512::from(7).to_u256().unwrap(), U256::from(7));
}

#[test]
fn utils_encode_hex() {
    let mut out = [0u8; 4];
    odra::utils::hex_to_slice(&[0x0a, 0xff], &mut out);
    assert_eq!(&out, b"0aff");
}

#[odra::module]
pub struct Counter {
    count: Var<u32>
}

#[odra::module]
impl Counter {
    pub fn get(&self) -> u32 {
        self.count.get_or_default()
    }
}
