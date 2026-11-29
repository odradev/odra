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

#[test]
fn casper_event_standard_and_its_event_derive() {
    #[derive(odra::Event, PartialEq, Eq, Debug)]
    struct Pinged {
        times: u32
    }

    assert_eq!(
        <Pinged as odra::casper_event_standard::EventInstance>::name(),
        "Pinged"
    );
    assert_eq!(odra::casper_event_standard::EVENTS_DICT, "__events");
}

#[test]
fn the_core_types_are_at_the_crate_root() {
    use core::any::type_name;
    assert_eq!(
        type_name::<odra::AddressError>(),
        "odra_core::error::AddressError"
    );
    assert_eq!(
        type_name::<odra::CollectionError>(),
        "odra_core::error::CollectionError"
    );
    assert_eq!(
        type_name::<odra::EventError>(),
        "odra_core::error::EventError"
    );
    assert_eq!(type_name::<odra::VmError>(), "odra_core::error::VmError");
    assert_eq!(
        type_name::<odra::GasReport>(),
        "odra_core::gas_report::GasReport"
    );
    assert_eq!(
        type_name::<odra::DeployReport>(),
        "odra_core::gas_report::DeployReport"
    );
    assert_eq!(
        type_name::<odra::ExecutionEnv>(),
        "odra_core::contract_env::ExecutionEnv"
    );
    assert_eq!(
        type_name::<dyn odra::ContractContext>(),
        "dyn odra_core::contract_context::ContractContext"
    );
    assert_eq!(
        type_name::<dyn odra::ContractAddress>(),
        "dyn odra_core::contract_env::ContractAddress"
    );
}

odra::named_keys::single_value_storage!(NkSingle, u32, "nk_single");
odra::named_keys::key_value_storage!(NkKeyValue, "nk_key_value", u32);
// Needs base64 among the dev-dependencies: the macro names `base64::` directly (reported in the
// mewtwo post, not a requirement).
odra::named_keys::base64_encoded_key_value_storage!(NkBase64, "nk_base64", Address, u32);
odra::named_keys::dictionary_value_storage!(NkDictionary, u32, "nk_dictionary", "value");
odra::named_keys::compound_key_value_storage!(NkCompound, "nk_compound", Address, u32, u32);

#[test]
fn named_keys_macros_make_modules() {
    fn module<T: odra::module::Module>() -> &'static str {
        core::any::type_name::<T>()
    }
    assert!(module::<NkSingle>().ends_with("NkSingle"));
    assert!(module::<NkKeyValue>().ends_with("NkKeyValue"));
    assert!(module::<NkBase64>().ends_with("NkBase64"));
    assert!(module::<NkDictionary>().ends_with("NkDictionary"));
    assert!(module::<NkCompound>().ends_with("NkCompound"));
}
