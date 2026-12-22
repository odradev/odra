use crate::host_functions;
use casper_contract::contract_api::runtime;
use casper_types::bytesrepr::ToBytes;
use casper_types::ApiError;
use casper_types::U512;
use odra_core::casper_event_standard;
use odra_core::casper_types;
use odra_core::casper_types::bytesrepr::Bytes;
use odra_core::casper_types::system::auction::ValidatorBid;
use odra_core::casper_types::{CLType, CLValue, PublicKey, Signature, BLAKE2B_DIGEST_LENGTH};
use odra_core::consts::RANDOM_BYTES_COUNT;
use odra_core::factory::{ChildCode, WasmChildInstaller};
use odra_core::prelude::*;
use odra_core::validator::ValidatorInfo;
use odra_core::{ContractContext, ContractEnv};

/// ContractContext implementation for Wasm environment.
#[derive(Clone)]
pub struct WasmContractEnv;

impl ContractContext for WasmContractEnv {
    fn debug(&self, message: &str) {
        host_functions::debug(message);
    }

    fn get_value(&self, key: &[u8]) -> Option<Bytes> {
        host_functions::get_value(key).map(Bytes::from)
    }

    fn set_value(&self, key: &[u8], value: Bytes) {
        host_functions::set_value(key, value.as_slice());
    }

    fn get_named_value(&self, name: &str) -> Option<Bytes> {
        host_functions::get_named_key(name)
    }

    fn set_named_value(&self, name: &str, value: CLValue) {
        host_functions::set_named_key(name, value);
    }

    fn get_dictionary_value(&self, dictionary_name: &str, key: &[u8]) -> Option<Bytes> {
        host_functions::get_dictionary_value(dictionary_name, key)
    }

    fn set_dictionary_value(&self, dictionary_name: &str, key: &[u8], value: CLValue) {
        host_functions::set_dictionary_value(dictionary_name, key, value);
    }

    fn remove_dictionary(&self, dictionary_name: &str) {
        host_functions::remove_dictionary(dictionary_name);
    }

    fn init_dictionary(&self, dictionary_name: &str) {
        host_functions::init_dictionary(dictionary_name);
    }

    fn caller(&self) -> Address {
        host_functions::caller().unwrap_or_else(|e| self.revert(e))
    }

    fn call_stack(&self) -> Vec<Address> {
        host_functions::call_stack().unwrap_or_else(|e| self.revert(e))
    }

    fn self_address(&self) -> Address {
        host_functions::self_address().unwrap_or_else(|e| self.revert(e))
    }

    fn call_contract(&self, address: Address, call_def: odra_core::CallDef) -> Bytes {
        host_functions::call_contract(address, call_def)
    }

    fn get_block_time(&self) -> u64 {
        host_functions::get_block_time()
    }

    fn attached_value(&self) -> U512 {
        host_functions::attached_value()
    }

    fn self_balance(&self) -> U512 {
        host_functions::self_balance()
    }

    fn emit_event(&self, event: &Bytes) {
        host_functions::emit_event(event);
    }

    fn emit_native_event(&self, event: &Bytes) {
        host_functions::emit_native_event(event);
    }

    fn transfer_tokens(&self, to: &Address, amount: &U512) {
        host_functions::transfer_tokens(to, amount);
    }

    fn revert(&self, error: OdraError) -> ! {
        host_functions::revert(error)
    }

    fn get_named_arg_bytes(&self, name: &str) -> OdraResult<Bytes> {
        host_functions::get_named_arg(name)
            .map(Bytes::from)
            .map_err(|e| match e {
                ApiError::MissingArgument => ExecutionError::MissingArg,
                _ => ExecutionError::InvalidArg
            })
            .map_err(OdraError::ExecutionError)
    }

    fn get_opt_named_arg_bytes(&self, name: &str) -> Option<Bytes> {
        host_functions::get_named_arg(name).ok().map(Bytes::from)
    }

    fn handle_attached_value(&self) {
        host_functions::handle_attached_value();
    }

    fn clear_attached_value(&self) {
        host_functions::clear_attached_value();
    }

    fn hash(&self, bytes: &[u8]) -> [u8; BLAKE2B_DIGEST_LENGTH] {
        host_functions::blake2b(bytes)
    }

    fn delegate(&self, validator: PublicKey, amount: U512) {
        host_functions::delegate(validator, amount);
    }

    fn undelegate(&self, validator: PublicKey, amount: U512) {
        host_functions::undelegate(validator, amount);
    }

    fn delegated_amount(&self, validator: PublicKey) -> U512 {
        host_functions::delegated_amount(validator)
    }

    fn get_validator_info(&self, validator: PublicKey) -> Option<ValidatorInfo> {
        host_functions::get_validator_info(validator)
    }

    fn pseudorandom_bytes(&self) -> [u8; RANDOM_BYTES_COUNT] {
        host_functions::pseudorandom_bytes()
    }

    fn verify_signature(
        &self,
        message: &[u8],
        signature: &Signature,
        public_key: &PublicKey
    ) -> bool {
        host_functions::verify_signature(message, signature, public_key).is_ok()
    }

    fn install_child(
        &self,
        name: &str,
        code: &ChildCode,
        init_args: casper_types::RuntimeArgs
    ) -> OdraResult<Address> {
        // Only through the code: see [WasmChildInstaller] for why the install code is not here.
        let installer = code
            .installer()
            .ok_or(OdraError::ExecutionError(ExecutionError::ChildCodeMissing))?;
        (installer.install)(name, code, init_args)
    }

    fn upgrade_child(
        &self,
        name: &str,
        code: &ChildCode,
        upgrade_args: casper_types::RuntimeArgs
    ) -> OdraResult<Address> {
        let installer = code
            .installer()
            .ok_or(OdraError::ExecutionError(ExecutionError::ChildCodeMissing))?;
        (installer.upgrade)(name, code, upgrade_args)
    }

    fn child_address(&self, name: &str) -> Option<Address> {
        host_functions::factory_child(name).map(Into::into)
    }
}

impl WasmContractEnv {
    /// Creates new ContractEnv with WasmContractEnv as backend.
    pub fn new_env() -> ContractEnv {
        ContractEnv::new(Rc::new(RefCell::new(WasmContractEnv)))
    }
}

/// The wasm backend's install code for [ChildCode::wasm], which the code generated for a factory's
/// children passes: only a factory reaches it, so no other contract stores it.
pub const CHILD_INSTALLER: WasmChildInstaller = WasmChildInstaller {
    install: install_child,
    upgrade: upgrade_child
};

fn install_child(
    name: &str,
    code: &ChildCode,
    init_args: casper_types::RuntimeArgs
) -> OdraResult<Address> {
    let entry_points = code
        .entry_points()
        .ok_or(OdraError::ExecutionError(ExecutionError::ChildCodeMissing))?;
    let package_hash = host_functions::install_factory_child(
        name,
        code.kind(),
        entry_points,
        casper_event_standard::Schemas(code.event_schemas()),
        init_args
    );
    Ok(package_hash.into())
}

fn upgrade_child(
    name: &str,
    code: &ChildCode,
    upgrade_args: casper_types::RuntimeArgs
) -> OdraResult<Address> {
    let entry_points = code
        .entry_points()
        .ok_or(OdraError::ExecutionError(ExecutionError::ChildCodeMissing))?;
    host_functions::upgrade_factory_child(
        name,
        code.kind(),
        entry_points,
        casper_event_standard::Schemas(code.event_schemas()),
        upgrade_args
    )
    .map(Into::into)
    .ok_or(OdraError::ExecutionError(ExecutionError::UnknownChild))
}
