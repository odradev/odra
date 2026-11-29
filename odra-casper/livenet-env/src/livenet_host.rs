//! Livenet implementation of HostContext for HostEnv.

use crate::error;
use crate::livenet_contract_env::{call_locally, CallFrame, LivenetContractEnv};
use odra_casper_rpc_client::casper_client::configuration::CasperClientConfiguration;
use odra_casper_rpc_client::casper_client::CasperClient;
use odra_casper_rpc_client::error::LivenetError;
use odra_casper_rpc_client::log::info;
use odra_casper_rpc_client::utils::find_wasm_file_path;
use odra_core::callstack::{Callstack, CallstackElement};
use odra_core::casper_types::Timestamp;
use odra_core::entry_point_callback::EntryPointsCaller;
use odra_core::host::revert_hook;
use odra_core::{
    casper_types::{bytesrepr::Bytes, PublicKey, RuntimeArgs, U512},
    host::{HostContext, HostEnv, ThreadEnvFactory},
    CallDef, ContractEnv, GasReport
};
use odra_core::{prelude::*, EventError, VmError};
use odra_core::{ContractContainer, ContractRegister};
use std::fs;
use std::sync::RwLock;
use std::thread::sleep;

/// LivenetHost struct.
pub struct LivenetHost {
    casper_client: Rc<RefCell<CasperClient>>,
    contract_register: Rc<RwLock<ContractRegister>>,
    contract_env: Rc<ContractEnv>,
    callstack: Rc<RefCell<Callstack>>,
    /// The error of the last revert of a locally executed call.
    error: Rc<RefCell<Option<OdraError>>>
}

impl LivenetHost {
    /// Creates a new instance of LivenetHost.
    pub fn new() -> Rc<Self> {
        Rc::new(Self::new_instance().unwrap())
    }

    pub fn new_safe() -> Result<Rc<Self>, LivenetError> {
        let instance = Self::new_instance()?;
        Ok(Rc::new(instance))
    }

    fn new_instance() -> Result<Self, LivenetError> {
        let configuration = CasperClientConfiguration::from_env()?;
        Ok(Self::with_configuration(configuration))
    }

    fn with_configuration(configuration: CasperClientConfiguration) -> Self {
        let casper_client: Rc<RefCell<CasperClient>> =
            Rc::new(RefCell::new(CasperClient::new(configuration)));
        let callstack: Rc<RefCell<Callstack>> = Default::default();
        let contract_register = Rc::new(RwLock::new(Default::default()));
        let error: Rc<RefCell<Option<OdraError>>> = Default::default();
        let livenet_contract_env = LivenetContractEnv::new(
            casper_client.clone(),
            callstack.clone(),
            contract_register.clone(),
            error.clone()
        );
        let contract_env = Rc::new(ContractEnv::new(livenet_contract_env.clone()));
        livenet_contract_env
            .borrow()
            .set_contract_env(&contract_env);
        Self {
            casper_client,
            contract_register,
            contract_env,
            callstack,
            error
        }
    }

    /// Runs a non-mutable entry point on this machine, called by the caller of this host like a
    /// transaction would. A revert unwinds the call with a panic, it is caught here and returned
    /// as the error the contract reverted with.
    fn execute_locally(&self, address: &Address, call_def: CallDef) -> OdraResult<Bytes> {
        revert_hook::install();
        *self.error.borrow_mut() = None;
        let caller = CallstackElement::new_account(self.caller());
        let _caller_frame = CallFrame::push(&self.callstack, caller);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            call_locally(
                &self.callstack,
                &self.contract_register,
                (*self.contract_env).clone(),
                address,
                call_def
            )
        }));
        match result {
            Ok(result) => result,
            Err(_) => {
                let error = self.error.borrow_mut().take();
                Err(error.unwrap_or(OdraError::VmError(VmError::Panic)))
            }
        }
    }
}

impl HostContext for LivenetHost {
    fn set_caller(&self, caller: Address) {
        self.casper_client.borrow_mut().set_caller(caller);
    }

    fn set_gas(&self, gas: u64) {
        self.casper_client.borrow_mut().set_gas(gas);
    }

    fn caller(&self) -> Address {
        self.casper_client.borrow().caller()
    }

    fn get_account(&self, index: usize) -> Address {
        self.casper_client.borrow().get_account(index)
    }

    fn get_validator(&self, index: usize) -> PublicKey {
        let client = self.casper_client.borrow_mut();
        client.get_validator(index)
    }

    fn remove_validator(&self, _index: usize) {
        panic!("remove_validator is not supported on livenet");
    }

    fn get_storage_value(&self, address: &Address, key: &[u8]) -> Option<Bytes> {
        self.casper_client
            .borrow()
            .get_value(address, key)
            .unwrap_or_else(|e| read_failed("state value", address, e))
    }

    fn get_named_value(&self, address: &Address, name: &str) -> Option<Bytes> {
        self.casper_client
            .borrow()
            .get_named_value(address, name)
            .unwrap_or_else(|e| read_failed(name, address, e))
    }

    fn get_dictionary_value(
        &self,
        address: &Address,
        dictionary_name: &str,
        key: &[u8]
    ) -> Option<Bytes> {
        self.casper_client
            .borrow()
            .get_dictionary_value(address, dictionary_name, key)
            .unwrap_or_else(|e| read_failed(dictionary_name, address, e))
    }

    fn balance_of(&self, address: &Address) -> U512 {
        let client = self.casper_client.borrow();
        client.get_balance(address).unwrap_or_else(|e| {
            panic!(
                "Failed to get balance for address {:?}: {}",
                address,
                e.error_message()
            )
        })
    }

    fn advance_block_time(&self, time_diff: u64) {
        info(format!(
            "advance_block_time called - Waiting for {} ms",
            time_diff
        ));
        sleep(std::time::Duration::from_millis(time_diff));
    }

    fn advance_with_auctions(&self, diff: u64) {
        println!("advance_with_auctions called - Waiting for {diff} ms");
        sleep(std::time::Duration::from_millis(diff));
    }

    fn auction_delay(&self) -> u64 {
        let client = self.casper_client.borrow_mut();
        client.auction_delay()
    }

    fn unbonding_delay(&self) -> u64 {
        let client = self.casper_client.borrow_mut();
        client.unbonding_delay()
    }

    fn delegated_amount(&self, delegator: Address, validator: PublicKey) -> U512 {
        let client = self.casper_client.borrow_mut();
        client.delegated_amount(delegator, validator)
    }

    fn block_time(&self) -> u64 {
        let client = self.casper_client.borrow();
        client.get_block_time().unwrap()
    }

    fn thread_env_factory(&self) -> Option<ThreadEnvFactory> {
        // Every worker gets its own client (connection, caches) with this host's caller and gas.
        let client = self.casper_client.borrow();
        let caller = client.caller();
        let gas = client.gas().as_u64();
        Some(ThreadEnvFactory::new(move || {
            let env = HostEnv::new(LivenetHost::new());
            env.set_caller(caller);
            env.set_gas(gas);
            env
        }))
    }

    fn take_snapshot(&self) {
        panic!("Snapshots are not available on livenet: the state lives on a real chain")
    }

    fn restore_snapshot(&self) {
        panic!("Snapshots are not available on livenet: the state lives on a real chain")
    }

    fn get_event(&self, contract_address: &Address, index: u32) -> Result<Bytes, EventError> {
        let client = self.casper_client.borrow();
        client
            .get_event(contract_address, index)
            .map_err(|_| EventError::CouldntExtractEventData)
    }

    fn get_native_event(
        &self,
        contract_address: &Address,
        index: u32
    ) -> Result<Bytes, EventError> {
        // Only the native events of the transactions this environment sent, see
        // `CasperClient::native_events_count`.
        self.casper_client
            .borrow()
            .get_native_event(contract_address, index)
            .unwrap_or_else(|e| read_failed("native event", contract_address, e))
            .ok_or(EventError::IndexOutOfBounds)
    }

    fn get_events_count(&self, contract_address: &Address) -> Result<u32, EventError> {
        let client = self.casper_client.borrow();
        client
            .events_count(contract_address)
            .unwrap_or_else(|e| read_failed("events count", contract_address, e))
            .ok_or(EventError::CouldntExtractEventData)
    }

    fn get_native_events_count(&self, contract_address: &Address) -> Result<u32, EventError> {
        self.casper_client
            .borrow()
            .native_events_count(contract_address)
            .map_err(|e| read_failed("native events count", contract_address, e))
    }

    fn call_contract(
        &self,
        address: &Address,
        call_def: CallDef,
        use_proxy: bool
    ) -> OdraResult<Bytes> {
        if !call_def.is_mut() {
            return self.execute_locally(address, call_def);
        }
        let timestamp = Timestamp::now();
        let client = self.casper_client.borrow_mut();
        let result = match use_proxy {
            true => client.deploy_entrypoint_call_with_proxy(*address, call_def, timestamp),
            false => client.deploy_entrypoint_call(*address, call_def, timestamp)
        };
        result.map_err(|e| self.error_msg_to_odra_error(e.error_message(), Some(address)))
    }

    fn new_contract(
        &self,
        name: &str,
        init_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> OdraResult<Address> {
        let timestamp = Timestamp::now();
        let wasm_path = find_wasm_file_path(name)?;
        let wasm_bytes = fs::read(wasm_path).unwrap();
        let address = {
            let client = self.casper_client.borrow();
            match client.deploy_wasm(name, init_args, timestamp, wasm_bytes) {
                Ok(addr) => addr,
                Err(e) => {
                    log::error!("Error deploying contract: {}", e);
                    return Err(deployment_error(e, name));
                }
            }
        };
        self.register_contract(address, name.to_string(), entry_points_caller);
        Ok(address)
    }

    fn upgrade_contract(
        &self,
        name: &str,
        contract_to_upgrade: Address,
        upgrade_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> OdraResult<Address> {
        let timestamp = Timestamp::now();
        let wasm_path = find_wasm_file_path(name)?;
        let wasm_bytes = fs::read(wasm_path).unwrap();
        let client = self.casper_client.borrow();
        match client.deploy_wasm(name, upgrade_args, timestamp, wasm_bytes) {
            Ok(_) => {}
            Err(e) => {
                log::error!("Error deploying contract: {}", e);
                return Err(deployment_error(e, name));
            }
        }
        // The new code, even if registered under the same name.
        self.contract_register
            .write()
            .expect("Couldn't write contract register.")
            .add(
                contract_to_upgrade,
                ContractContainer::new(name, entry_points_caller)
            );
        Ok(contract_to_upgrade)
    }

    fn register_contract(
        &self,
        address: Address,
        contract_name: String,
        entry_points_caller: EntryPointsCaller
    ) {
        let mut register = self
            .contract_register
            .write()
            .expect("Couldn't write contract register.");
        // Every host ref registers its contract. Code registered before stays, as any version:
        // the latest code (an upgrade, or the last contract type registered) runs the getters.
        if register.is_registered(&address, &contract_name) {
            return;
        }
        register.add(
            address,
            ContractContainer::new(&contract_name, entry_points_caller)
        );
    }

    fn has_contract(&self, address: &Address) -> bool {
        self.casper_client
            .borrow()
            .has_contract(address)
            .unwrap_or_else(|e| read_failed("contract package", address, e))
    }

    fn contract_env(&self) -> ContractEnv {
        (*self.contract_env).clone()
    }

    fn gas_report(&self) -> GasReport {
        // The transactions sent by this host's client; a `concurrently` worker has its own.
        self.casper_client.borrow().gas_report()
    }

    fn last_call_gas_cost(&self) -> u64 {
        self.casper_client.borrow().last_transaction_gas().as_u64()
    }

    fn sign_message(&self, message: &Bytes, address: &Address) -> Bytes {
        self.casper_client
            .borrow()
            .sign_message(message, address)
            .unwrap()
    }

    fn public_key(&self, address: &Address) -> PublicKey {
        self.casper_client.borrow().address_public_key(address)
    }

    fn transfer(&self, to: Address, amount: U512) -> OdraResult<()> {
        let timestamp = Timestamp::now();
        let client = self.casper_client.borrow_mut();
        client
            .transfer(to, amount, timestamp)
            .map(|_| ())
            .map_err(|e| self.error_msg_to_odra_error(e.error_message(), None))
    }
}

impl LivenetHost {
    /// Decodes the error of a transaction, sent to the contract at `address` if any. A user error
    /// is named after the schema of that contract.
    fn error_msg_to_odra_error(&self, error_msg: String, address: Option<&Address>) -> OdraError {
        let register = self
            .contract_register
            .read()
            .expect("Couldn't read contract register.");
        let contract_name = address.and_then(|address| register.get_name(address));
        match error::find(&error_msg, contract_name) {
            Ok(err) => err,
            _ => OdraError::VmError(VmError::Other(error_msg))
        }
    }
}

/// The error of a failed deployment of the contract `contract_name`. A revert of its constructor
/// or upgrade, or running out of gas, is decoded like the error of an entry point call; any other
/// failure did not get to run the contract and is a deployment error.
fn deployment_error(e: LivenetError, contract_name: &str) -> OdraError {
    if let LivenetError::ExecutionError(error_msg) = &e {
        if let Ok(error) = error::find(error_msg, Some(contract_name)) {
            return error;
        }
    }
    ExecutionError::ContractDeploymentError(e.to_string()).into()
}

/// A read could not be served by the node. `None` would be mistaken for "value not set" by the
/// contract code, so stop with the real reason instead.
pub(crate) fn read_failed(what: &str, address: &Address, e: LivenetError) -> ! {
    panic!(
        "Livenet: reading {what} of {} failed: {}",
        address.to_formatted_string(),
        e.error_message()
    )
}

#[cfg(test)]
mod tests {
    use super::{deployment_error, LivenetHost};
    use crate::livenet_contract_env::{unregistered_contract_message, LivenetContractEnv};
    use odra_casper_rpc_client::casper_client::configuration::CasperClientConfiguration;
    use odra_casper_rpc_client::error::LivenetError;
    use odra_core::callstack::CallstackElement;
    use odra_core::casper_types::account::AccountHash;
    use odra_core::casper_types::bytesrepr::{Bytes, ToBytes};
    use odra_core::casper_types::contracts::ContractPackageHash;
    use odra_core::casper_types::{runtime_args, Digest, PublicKey, RuntimeArgs, SecretKey, U512};
    use odra_core::entry_point_callback::{EntryPoint, EntryPointsCaller};
    use odra_core::host::{HostContext, HostEnv};
    use odra_core::prelude::*;
    use odra_core::ContractContext;
    use odra_core::EventError;
    use odra_core::{CallDef, ContractEnv, VmError};
    use std::process::Command;

    const SCENARIO_ENV: &str = "ODRA_LIVENET_PANIC_SCENARIO";
    const ADDRESS: Address = Address::Contract(ContractPackageHash::new([1; 32]));

    #[test]
    fn registered_contract_does_not_keep_the_host_alive() {
        let (host, env) = setup();
        call(&env, "nested_probe").unwrap();
        let weak = Rc::downgrade(&host);
        drop((host, env));
        assert!(
            weak.upgrade().is_none(),
            "the host outlived its environment"
        );
    }

    #[test]
    fn getter_is_called_by_the_account() {
        let (host, env) = setup();
        let account = env.caller();
        assert_eq!(call(&env, "probe"), Ok((account, vec![account, ADDRESS])));
        assert!(host.callstack.borrow().is_empty());
    }

    #[test]
    fn nested_getter_is_called_by_the_contract() {
        let (host, env) = setup();
        let account = env.caller();
        assert_eq!(
            call(&env, "nested_probe"),
            Ok((ADDRESS, vec![account, ADDRESS, ADDRESS]))
        );
        assert!(host.callstack.borrow().is_empty());
    }

    #[test]
    fn reverting_getter_returns_the_error() {
        let (host, env) = setup();
        let account = env.caller();
        assert_eq!(call(&env, "fail"), Err(OdraError::user(7, "Boom")));
        assert!(host.callstack.borrow().is_empty());
        assert_eq!(call(&env, "probe"), Ok((account, vec![account, ADDRESS])));
    }

    #[test]
    fn revert_in_a_nested_getter_returns_the_error() {
        let (host, env) = setup();
        let account = env.caller();
        assert_eq!(call(&env, "nested_fail"), Err(OdraError::user(7, "Boom")));
        assert!(host.callstack.borrow().is_empty());
        assert_eq!(
            call(&env, "nested_probe"),
            Ok((ADDRESS, vec![account, ADDRESS, ADDRESS]))
        );
    }

    #[test]
    fn panicking_getter_returns_a_vm_error() {
        let (host, env) = setup();
        let account = env.caller();
        assert_eq!(call(&env, "panic"), Err(OdraError::VmError(VmError::Panic)));
        assert!(host.callstack.borrow().is_empty());
        assert_eq!(call(&env, "probe"), Ok((account, vec![account, ADDRESS])));
    }

    #[test]
    fn unknown_getter_returns_an_error() {
        let (host, env) = setup();
        assert_eq!(
            call(&env, "nested_unknown"),
            Err(OdraError::VmError(VmError::NoSuchMethod("unknown".into())))
        );
        assert!(host.callstack.borrow().is_empty());
    }

    #[test]
    fn registering_a_contract_again_keeps_its_code() {
        let (host, _env) = setup();
        let version = || host.contract_register.read().unwrap().versions()[&ADDRESS];
        host.register_contract(ADDRESS, String::from("Contract"), no_entry_points());
        assert_eq!(version(), 0);
        // A host ref of another contract type brings its code.
        host.register_contract(ADDRESS, String::from("Other"), no_entry_points());
        assert_eq!(version(), 1);
        assert_eq!(
            host.contract_register.read().unwrap().get_name(&ADDRESS),
            Some("Other")
        );
        // Code registered before is there already, whichever version it is.
        host.register_contract(ADDRESS, String::from("Contract"), no_entry_points());
        host.register_contract(ADDRESS, String::from("Other"), no_entry_points());
        assert_eq!(version(), 1);
        assert_eq!(
            host.contract_register.read().unwrap().get_name(&ADDRESS),
            Some("Other")
        );
    }

    #[test]
    fn getter_of_an_unregistered_contract_says_how_to_register_it() {
        let (_host, env) = setup();
        let unknown = Address::Contract(ContractPackageHash::new([2; 32]));
        let result: OdraResult<Probe> =
            env.call_contract(unknown, CallDef::new("probe", false, RuntimeArgs::new()));
        assert_eq!(
            result,
            Err(OdraError::VmError(VmError::InvalidContractAddress))
        );
        let message = unregistered_contract_message(&unknown);
        assert!(
            message.contains(&unknown.to_formatted_string()),
            "{message}"
        );
        assert!(message.contains("::load(&env, address)"), "{message}");
    }

    #[test]
    fn named_arg_of_an_account_frame_is_missing() {
        let (host, env) = setup();
        let context = LivenetContractEnv::new(
            host.casper_client.clone(),
            host.callstack.clone(),
            host.contract_register.clone(),
            host.error.clone()
        );
        host.callstack
            .borrow_mut()
            .push(CallstackElement::Account(env.caller()));
        let context = context.borrow();
        assert_eq!(context.get_opt_named_arg_bytes("amount"), None);
        assert_eq!(
            context.get_named_arg_bytes("amount"),
            Err(ExecutionError::MissingArg.into())
        );
    }

    #[test]
    fn gas_is_empty_before_the_first_transaction() {
        let (host, env) = setup();
        assert_eq!(env.gas_report().iter().count(), 0);
        assert_eq!(host.last_call_gas_cost(), 0);
    }

    #[test]
    fn reverted_deployment_returns_the_contract_error() {
        let revert = LivenetError::ExecutionError(String::from("User error: 1"));
        assert_eq!(
            deployment_error(revert, "Second"),
            OdraError::user(1, "SecondError")
        );
        let out_of_gas = LivenetError::ExecutionError(String::from("Out of gas error"));
        assert_eq!(
            deployment_error(out_of_gas, "Second"),
            ExecutionError::OutOfGas.into()
        );
    }

    #[test]
    fn failed_deployment_is_a_deployment_error() {
        let deployment_failed = |e: LivenetError| {
            let message = e.to_string();
            assert_eq!(
                deployment_error(e, "Second"),
                ExecutionError::ContractDeploymentError(message).into()
            );
        };
        deployment_failed(LivenetError::GasNotSet);
        deployment_failed(LivenetError::RpcCommunicationFailure);
        deployment_failed(LivenetError::ExecutionError(String::from(
            "Missing required argument: odra_cfg_package_hash_key_name"
        )));
        deployment_failed(LivenetError::ExecutionError(String::from(
            "Casper Engine error"
        )));
    }

    #[test]
    fn revert_does_not_print_a_panic() {
        let stderr = run_child("revert");
        assert!(!stderr.contains("panicked at"), "{stderr}");
    }

    #[test]
    fn other_panic_prints_the_standard_message() {
        let stderr = run_child("panic");
        assert!(stderr.contains("panicked at"), "{stderr}");
        assert!(stderr.contains("boom"), "{stderr}");
    }

    /// Runs a scenario when started by [run_child], does nothing in a regular test run.
    #[test]
    fn child() {
        let Ok(scenario) = std::env::var(SCENARIO_ENV) else {
            return;
        };
        let (_, env) = setup();
        match scenario.as_str() {
            "revert" => assert!(call(&env, "nested_fail").is_err()),
            "panic" => assert!(call(&env, "panic").is_err()),
            _ => panic!("unknown scenario {scenario}")
        }
    }

    fn run_child(scenario: &str) -> String {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "livenet_host::tests::child", "--nocapture"])
            .env(SCENARIO_ENV, scenario)
            .env_remove("RUST_BACKTRACE")
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    /// A host with one registered contract; nothing in the scenarios reaches the node.
    fn setup() -> (Rc<LivenetHost>, HostEnv) {
        let configuration = CasperClientConfiguration {
            node_address: String::from("http://localhost:1"),
            events_url: String::from("http://localhost:1/events"),
            chain_name: String::from("casper-test"),
            secret_keys: vec![SecretKey::ed25519_from_bytes([1; 32]).unwrap()],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 60,
            state_root_hash: None
        };
        let host = Rc::new(LivenetHost::with_configuration(configuration));
        let env = HostEnv::new(host.clone());
        let entry_points = [
            "probe",
            "fail",
            "panic",
            "nested_probe",
            "nested_fail",
            "nested_unknown",
            "nested_mut"
        ]
        .into_iter()
        .map(|name| EntryPoint::new(String::from(name), vec![]))
        .collect();
        let caller = EntryPointsCaller::new(entry_points, entry_point);
        host.register_contract(ADDRESS, String::from("Contract"), caller);
        (host, env)
    }

    fn no_entry_points() -> EntryPointsCaller {
        EntryPointsCaller::new(vec![], entry_point)
    }

    /// The caller and the call stack seen by the called contract.
    type Probe = (Address, Vec<Address>);

    fn call(env: &HostEnv, entry_point: &str) -> OdraResult<Probe> {
        env.call_contract(
            ADDRESS,
            CallDef::new(entry_point, false, RuntimeArgs::new())
        )
    }

    fn entry_point(env: ContractEnv, call_def: CallDef) -> OdraResult<Bytes> {
        let nested = |entry_point: &str| {
            env.call_contract::<Probe>(
                env.self_address(),
                CallDef::new(entry_point, false, RuntimeArgs::new())
            )
        };
        let result: Probe = match call_def.entry_point() {
            "fail" => env.revert(OdraError::user(7, "Boom")),
            "panic" => panic!("boom"),
            "nested_probe" => nested("probe"),
            "nested_fail" => nested("fail"),
            "nested_unknown" => nested("unknown"),
            "nested_mut" => env.call_contract::<Probe>(
                env.self_address(),
                CallDef::new("probe", true, RuntimeArgs::new())
            ),
            _ => (env.caller(), env.call_stack())
        };
        Ok(Bytes::from(result.to_bytes().unwrap()))
    }

    /// A host with two test accounts (keys from fixed seeds) whose reads are pinned to a past
    /// state root hash: every transaction is refused before anything is sent.
    fn pinned_setup() -> (Rc<LivenetHost>, HostEnv) {
        let configuration = CasperClientConfiguration {
            node_address: String::from("http://127.0.0.1:1"),
            events_url: String::from("http://127.0.0.1:1/events"),
            chain_name: String::from("casper-test"),
            secret_keys: vec![
                SecretKey::ed25519_from_bytes([1; 32]).unwrap(),
                SecretKey::ed25519_from_bytes([2; 32]).unwrap(),
            ],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 60,
            state_root_hash: Some(Digest::hash(b"past"))
        };
        let host = Rc::new(LivenetHost::with_configuration(configuration));
        let env = HostEnv::new(host.clone());
        host.register_contract(ADDRESS, String::from("Second"), no_entry_points());
        (host, env)
    }

    const ACCOUNT: Address = Address::Account(AccountHash::new([9; 32]));

    fn vm_error_message(result: OdraResult<Bytes>) -> String {
        match result {
            Err(OdraError::VmError(VmError::Other(message))) => message,
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn mutable_call_is_sent_as_a_transaction() {
        let (host, _env) = pinned_setup();
        let call_def = CallDef::new("probe", true, RuntimeArgs::new());
        let message = vm_error_message(host.call_contract(&ADDRESS, call_def, false));
        assert!(
            message.contains("Transactions are disabled while reads are pinned"),
            "{message}"
        );
    }

    #[test]
    fn proxy_flag_picks_the_kind_of_transaction() {
        let (host, _env) = pinned_setup();
        let call_def = || CallDef::new("probe", true, RuntimeArgs::new());
        // The node message of an execution error, without the "Livenet execution error" prefix.
        let proxy = vm_error_message(host.call_contract(&ACCOUNT, call_def(), true));
        assert!(proxy.starts_with("Address "), "{proxy}");
        assert!(proxy.contains("is not a contract package hash"), "{proxy}");
        let direct = vm_error_message(host.call_contract(&ACCOUNT, call_def(), false));
        assert!(
            direct.starts_with("Invalid target address for transfer"),
            "{direct}"
        );
    }

    #[test]
    fn transaction_errors_are_named_after_the_called_contract() {
        let (host, _env) = pinned_setup();
        assert_eq!(
            host.error_msg_to_odra_error(String::from("User error: 1"), Some(&ADDRESS)),
            OdraError::user(1, "SecondError")
        );
        assert_eq!(
            host.error_msg_to_odra_error(String::from("User error: 1"), None),
            OdraError::user(1, "FirstError")
        );
        assert_eq!(
            host.error_msg_to_odra_error(String::from("Casper Engine error"), Some(&ADDRESS)),
            OdraError::VmError(VmError::Other(String::from("Casper Engine error")))
        );
    }

    #[test]
    fn waiting_takes_the_given_time() {
        let (host, _env) = pinned_setup();
        let started = std::time::Instant::now();
        host.advance_block_time(60);
        assert!(started.elapsed() >= std::time::Duration::from_millis(60));
        let started = std::time::Instant::now();
        host.advance_with_auctions(60);
        assert!(started.elapsed() >= std::time::Duration::from_millis(60));
    }

    #[test]
    fn caller_and_gas_are_set_on_the_client() {
        let (host, env) = pinned_setup();
        let second = env.get_account(1);
        assert_ne!(second, env.get_account(0));
        assert_eq!(
            second,
            Address::from(PublicKey::from(
                &SecretKey::ed25519_from_bytes([2; 32]).unwrap()
            ))
        );
        env.set_caller(second);
        assert_eq!(env.caller(), second);
        host.set_gas(5);
        assert_eq!(host.casper_client.borrow().gas(), U512::from(5));
    }

    #[test]
    fn event_that_cannot_be_read_is_an_event_error() {
        let (host, _env) = pinned_setup();
        assert_eq!(
            host.get_event(&ADDRESS, 0),
            Err(EventError::CouldntExtractEventData)
        );
    }

    #[test]
    #[should_panic(expected = "Livenet: reading state value of contract-package-")]
    fn failed_storage_read_panics_with_the_reason() {
        let (host, _env) = pinned_setup();
        host.get_storage_value(&ADDRESS, b"key");
    }

    #[test]
    #[should_panic(expected = "Livenet: reading contract package of contract-package-")]
    fn failed_contract_lookup_panics_with_the_reason() {
        let (host, _env) = pinned_setup();
        host.has_contract(&ADDRESS);
    }

    /// A wasm file `wasm/<name>.wasm` in the crate directory, removed (with the directory, if it
    /// created it) when dropped.
    struct WasmFile {
        created_dir: Option<std::path::PathBuf>,
        path: std::path::PathBuf
    }

    impl WasmFile {
        fn new(name: &str) -> Self {
            let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("wasm");
            let created_dir = (!dir.exists()).then(|| dir.clone());
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(name).with_extension("wasm");
            std::fs::write(&path, b"\0asm").unwrap();
            Self { created_dir, path }
        }
    }

    impl Drop for WasmFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
            if let Some(dir) = &self.created_dir {
                let _ = std::fs::remove_dir(dir);
            }
        }
    }

    #[test]
    fn deploying_without_a_wasm_file_is_a_deployment_error() {
        let (host, _env) = pinned_setup();
        assert_eq!(
            host.new_contract("MewtwoMissingWasm", RuntimeArgs::new(), no_entry_points()),
            Err(
                ExecutionError::ContractDeploymentError(String::from("Failed to find wasm file"))
                    .into()
            )
        );
    }

    #[test]
    fn failed_deployment_and_upgrade_are_deployment_errors() {
        let name = format!("MewtwoDeploy{}", std::process::id());
        let _wasm = WasmFile::new(&name);
        let (host, _env) = pinned_setup();
        let missing_arg = LivenetError::ExecutionError(String::from(
            "Missing required argument: odra_cfg_package_hash_key_name"
        ))
        .to_string();
        assert_eq!(
            host.new_contract(&name, RuntimeArgs::new(), no_entry_points()),
            Err(ExecutionError::ContractDeploymentError(missing_arg.clone()).into())
        );
        assert_eq!(
            host.upgrade_contract(&name, ADDRESS, RuntimeArgs::new(), no_entry_points()),
            Err(ExecutionError::ContractDeploymentError(missing_arg).into())
        );
        let args = runtime_args! {
            "odra_cfg_package_hash_key_name" => String::from("probe_package_hash")
        };
        assert_eq!(
            host.new_contract(&name, args, no_entry_points()),
            Err(ExecutionError::ContractDeploymentError(String::from("Gas not set")).into())
        );
    }

    #[test]
    fn worker_environments_get_the_caller_and_the_gas_of_the_host() {
        // The worker builds its host from the environment: test keys from fixed seeds, written
        // to a scratch directory, and reads pinned so nothing is sent.
        let _lock = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("odra-livenet-env-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key_path = |seed: u8| {
            let path = dir.join(format!("key_{seed}.pem"));
            SecretKey::ed25519_from_bytes([seed; 32])
                .unwrap()
                .to_file(&path)
                .unwrap();
            path.to_string_lossy().into_owned()
        };
        let variables = [
            ("ODRA_CASPER_LIVENET_SECRET_KEY_PATH", key_path(1)),
            ("ODRA_CASPER_LIVENET_KEY_1", key_path(2)),
            (
                "ODRA_CASPER_LIVENET_NODE_ADDRESS",
                String::from("http://127.0.0.1:1")
            ),
            (
                "ODRA_CASPER_LIVENET_EVENTS_URL",
                String::from("http://127.0.0.1:1/events")
            ),
            (
                "ODRA_CASPER_LIVENET_CHAIN_NAME",
                String::from("casper-test")
            ),
            (
                "ODRA_CASPER_LIVENET_STATE_ROOT_HASH",
                String::from("0303030303030303030303030303030303030303030303030303030303030303")
            )
        ];
        for (name, value) in &variables {
            std::env::set_var(name, value);
        }
        let name = format!("MewtwoWorker{}", std::process::id());
        let _wasm = WasmFile::new(&name);
        let (host, env) = pinned_setup();
        let second = env.get_account(1);
        env.set_caller(second);

        let without_gas = host.thread_env_factory().unwrap().build();
        assert_eq!(without_gas.caller(), second);
        let args = || {
            runtime_args! {
                "odra_cfg_package_hash_key_name" => String::from("probe_package_hash")
            }
        };
        assert_eq!(
            without_gas.new_contract(&name, args(), no_entry_points()),
            Err(ExecutionError::ContractDeploymentError(String::from("Gas not set")).into())
        );
        host.set_gas(5);
        let with_gas = host.thread_env_factory().unwrap().build();
        match with_gas.new_contract(&name, args(), no_entry_points()) {
            Err(OdraError::ExecutionError(ExecutionError::ContractDeploymentError(message))) => {
                assert!(message.contains("Transactions are disabled"), "{message}")
            }
            other => panic!("unexpected {other:?}")
        }

        for (name, _) in &variables {
            std::env::remove_var(name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn getter_cannot_call_a_mutable_entry_point() {
        let (_host, env) = setup();
        assert_eq!(
            call(&env, "nested_mut"),
            Err(OdraError::VmError(VmError::Panic))
        );
    }

    /// A contract context whose current frame is a call of `call_def` on [ADDRESS], made by the
    /// first account; reads are pinned, so nothing is sent.
    fn context_in_a_call(call_def: CallDef) -> (Rc<LivenetHost>, Rc<RefCell<LivenetContractEnv>>) {
        let (host, env) = pinned_setup();
        let context = LivenetContractEnv::new(
            host.casper_client.clone(),
            host.callstack.clone(),
            host.contract_register.clone(),
            host.error.clone()
        );
        let mut callstack = host.callstack.borrow_mut();
        callstack.push(CallstackElement::Account(env.caller()));
        callstack.push(CallstackElement::new_contract_call(
            String::from("Second"),
            ADDRESS,
            call_def
        ));
        drop(callstack);
        (host, context)
    }

    fn getter() -> CallDef {
        CallDef::new("get", false, RuntimeArgs::new())
    }

    #[test]
    fn attached_value_and_args_are_those_of_the_current_call() {
        let call_def =
            CallDef::new("get", true, runtime_args! { "x" => 7u32 }).with_amount(U512::from(5));
        let (_host, context) = context_in_a_call(call_def);
        let context = context.borrow();
        assert_eq!(context.attached_value(), U512::from(5));
        assert_eq!(
            context.get_opt_named_arg_bytes("x"),
            Some(Bytes::from(7u32.to_bytes().unwrap()))
        );
        assert_eq!(context.get_opt_named_arg_bytes("y"), None);
    }

    #[test]
    fn hash_is_blake2b_256() {
        let (_host, context) = context_in_a_call(getter());
        assert_eq!(context.borrow().hash(b"abc"), Digest::hash(b"abc").value());
    }

    #[test]
    fn signatures_are_verified_against_the_public_key() {
        let (_host, context) = context_in_a_call(getter());
        let secret_key = SecretKey::ed25519_from_bytes([1; 32]).unwrap();
        let public_key = PublicKey::from(&secret_key);
        let signature = odra_core::casper_types::crypto::sign(b"hello", &secret_key, &public_key);
        let context = context.borrow();
        assert!(context.verify_signature(b"hello", &signature, &public_key));
        let other = PublicKey::from(&SecretKey::ed25519_from_bytes([2; 32]).unwrap());
        assert!(!context.verify_signature(b"hello", &signature, &other));
    }

    #[test]
    #[should_panic(expected = "Livenet: reading state value of contract-package-")]
    fn failed_state_read_in_a_contract_panics_with_the_reason() {
        let (_host, context) = context_in_a_call(getter());
        context.borrow().get_value(b"key");
    }

    #[test]
    #[should_panic(expected = "Livenet: reading total_supply of contract-package-")]
    fn failed_named_value_read_in_a_contract_panics_with_the_reason() {
        let (_host, context) = context_in_a_call(getter());
        context.borrow().get_named_value("total_supply");
    }

    #[test]
    #[should_panic(expected = "Livenet: reading balances of contract-package-")]
    fn failed_dictionary_read_in_a_contract_panics_with_the_reason() {
        let (_host, context) = context_in_a_call(getter());
        context.borrow().get_dictionary_value("balances", b"key");
    }

    #[test]
    #[should_panic(expected = "Failed to get balance")]
    fn failed_balance_read_in_a_contract_panics() {
        let (_host, context) = context_in_a_call(getter());
        context.borrow().self_balance();
    }
}
