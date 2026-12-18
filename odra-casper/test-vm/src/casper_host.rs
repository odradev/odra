use odra_core::{prelude::*, GasReport};
use std::cell::RefCell;
use std::env;
use std::path::PathBuf;

use casper_engine_test_support::{
    DeployItemBuilder, ExecuteRequestBuilder, ARG_AMOUNT, DEFAULT_ACCOUNT_INITIAL_BALANCE,
    DEFAULT_CHAINSPEC_REGISTRY, DEFAULT_GENESIS_CONFIG_HASH, DEFAULT_PAYMENT
};
use std::rc::Rc;

use crate::offchain_contract_env::{
    no_such_method, CasperOffchainContractEnv, OffchainContract, OffchainRegister
};
use crate::CasperVm;
use odra_core::callstack::{Callstack, CallstackElement};
use odra_core::casper_types::account::AccountHash;
use odra_core::casper_types::bytesrepr::{Bytes, ToBytes};
use odra_core::casper_types::{runtime_args, BlockTime, Key, Motes, SecretKey};
use odra_core::casper_types::{PublicKey, RuntimeArgs, U512};
use odra_core::consts;
use odra_core::consts::*;
use odra_core::entry_point_callback::EntryPointsCaller;
use odra_core::prelude::*;
use odra_core::EventError;
use odra_core::{
    host::{HostContext, HostEnv},
    CallDef, ContractEnv, VmError
};

/// HostContext utilizing the Casper test virtual machine.
pub struct CasperHost {
    /// The Casper VM used by the host.
    pub vm: Rc<RefCell<CasperVm>>,
    /// The entry points of every deployed or loaded contract; used to run `#[odra(offchain)]`
    /// functions on the host, everything else goes to the VM.
    contract_register: OffchainRegister,
    callstack: Rc<RefCell<Callstack>>,
    contract_env: Rc<ContractEnv>,
    /// The error of the last offchain revert.
    offchain_error: Rc<RefCell<Option<OdraError>>>
}

impl HostContext for CasperHost {
    fn set_caller(&self, caller: Address) {
        self.vm.borrow_mut().set_caller(caller)
    }

    fn set_gas(&self, gas: u64) {
        // Set gas does nothing in this context
    }

    fn caller(&self) -> Address {
        self.vm.borrow().get_caller()
    }

    fn get_account(&self, index: usize) -> Address {
        self.vm.borrow().get_account(index)
    }

    fn get_validator(&self, index: usize) -> PublicKey {
        self.vm.borrow().get_validator(index)
    }

    fn remove_validator(&self, index: usize) {
        let validator = self.get_validator(index);
        let mut backend = self.vm.borrow_mut();
        backend.remove_validator(validator);
    }

    fn get_storage_value(&self, address: &Address, key: &[u8]) -> Option<Bytes> {
        self.vm.borrow().get_storage_value(address, key)
    }

    fn get_named_value(&self, address: &Address, name: &str) -> Option<Bytes> {
        self.vm.borrow().get_named_value(address, name)
    }

    fn get_dictionary_value(
        &self,
        address: &Address,
        dictionary_name: &str,
        key: &[u8]
    ) -> Option<Bytes> {
        self.vm
            .borrow()
            .get_dictionary_value(address, dictionary_name, key)
    }

    fn balance_of(&self, address: &Address) -> U512 {
        self.vm.borrow().balance_of(address)
    }

    fn advance_block_time(&self, time_diff: u64) {
        self.vm.borrow_mut().advance_block_time(time_diff)
    }

    fn advance_with_auctions(&self, time_diff: u64) {
        self.vm.borrow_mut().advance_with_auctions(time_diff)
    }

    fn auction_delay(&self) -> u64 {
        let mut backend = self.vm.borrow_mut();
        backend.auction_delay()
    }

    fn unbonding_delay(&self) -> u64 {
        let mut backend = self.vm.borrow_mut();
        backend.unbonding_delay()
    }

    fn delegated_amount(&self, delegator: Address, validator: PublicKey) -> U512 {
        let mut backend = self.vm.borrow_mut();
        backend.delegated_amount(delegator, validator)
    }

    fn block_time(&self) -> u64 {
        self.vm.borrow().block_time()
    }

    fn take_snapshot(&self) {
        self.vm.borrow_mut().take_snapshot()
    }

    fn restore_snapshot(&self) {
        self.vm.borrow_mut().restore_snapshot()
    }

    fn get_event(&self, contract_address: &Address, index: u32) -> Result<Bytes, EventError> {
        if !contract_address.is_contract() {
            return Err(EventError::TriedToQueryEventForNonContract);
        }
        self.vm.borrow().get_event(contract_address, index)
    }

    fn get_native_event(
        &self,
        contract_address: &Address,
        index: u32
    ) -> Result<Bytes, EventError> {
        if !contract_address.is_contract() {
            return Err(EventError::TriedToQueryEventForNonContract);
        }
        self.vm.borrow().get_native_event(contract_address, index)
    }

    fn get_events_count(&self, address: &Address) -> Result<u32, EventError> {
        self.vm.borrow().get_events_count(address)
    }

    fn get_native_events_count(&self, contract_address: &Address) -> Result<u32, EventError> {
        self.vm.borrow().get_native_events_count(contract_address)
    }

    fn call_contract(
        &self,
        address: &Address,
        call_def: CallDef,
        use_proxy: bool
    ) -> OdraResult<Bytes> {
        if self.is_offchain(address, call_def.entry_point()) {
            return self.call_offchain(address, call_def);
        }
        let mut opt_result: Option<Bytes> = None;
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            opt_result = Some(
                self.vm
                    .borrow_mut()
                    .call_contract(address, call_def, use_proxy)
            );
        }));

        match opt_result {
            Some(result) => Ok(result),
            None => {
                let error = self.vm.borrow().error();
                Err(error.unwrap_or(OdraError::VmError(VmError::Panic)))
            }
        }
    }

    fn new_contract(
        &self,
        name: &str,
        init_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> OdraResult<Address> {
        let mut opt_result: Option<Address> = None;
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            opt_result = Some(self.vm.borrow_mut().new_contract(
                name,
                init_args,
                entry_points_caller.clone()
            ));
        }));

        match opt_result {
            Some(address) => {
                self.register(address, name, entry_points_caller);
                Ok(address)
            }
            None => {
                let error = self.vm.borrow().error();
                Err(error.unwrap_or(OdraError::VmError(VmError::Panic)))
            }
        }
    }

    fn upgrade_contract(
        &self,
        name: &str,
        contract_to_upgrade: Address,
        upgrade_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> OdraResult<Address> {
        let mut opt_result: Option<Address> = None;
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            opt_result = Some(self.vm.borrow_mut().upgrade_contract(
                name,
                contract_to_upgrade,
                upgrade_args,
                entry_points_caller.clone()
            ));
        }));

        match opt_result {
            Some(address) => {
                self.register(address, name, entry_points_caller);
                Ok(address)
            }
            None => {
                let error = self.vm.borrow().error();
                Err(error.unwrap_or(OdraError::VmError(VmError::Panic)))
            }
        }
    }

    fn register_contract(
        &self,
        address: Address,
        contract_name: String,
        entry_points_caller: EntryPointsCaller
    ) {
        // The state lives in the VM; the entry points are kept for the offchain functions.
        self.register(address, &contract_name, entry_points_caller);
    }

    fn has_contract(&self, address: &Address) -> bool {
        self.vm.borrow().has_contract(address)
    }

    fn child_address(&self, factory: &Address, name: &str) -> Option<Address> {
        self.vm.borrow().child_address(factory, name)
    }

    fn contract_env(&self) -> ContractEnv {
        (*self.contract_env).clone()
    }

    fn gas_report(&self) -> GasReport {
        self.vm.borrow().gas_report().clone()
    }

    fn last_call_gas_cost(&self) -> u64 {
        self.vm.borrow().last_call_gas_cost()
    }

    fn sign_message(&self, message: &Bytes, address: &Address) -> Bytes {
        self.vm.borrow().sign_message(message, address)
    }

    fn public_key(&self, address: &Address) -> PublicKey {
        self.vm.borrow().public_key(address)
    }

    fn transfer(&self, to: Address, amount: U512) -> OdraResult<()> {
        self.vm.borrow_mut().transfer(to, amount)
    }
}

impl CasperHost {
    /// Creates a new instance of the host.
    pub fn new(vm: Rc<RefCell<CasperVm>>) -> Rc<Self> {
        let contract_register: OffchainRegister = Default::default();
        let callstack: Rc<RefCell<Callstack>> = Default::default();
        let offchain_error: Rc<RefCell<Option<OdraError>>> = Default::default();
        let offchain_env = CasperOffchainContractEnv::new(
            vm.clone(),
            callstack.clone(),
            contract_register.clone(),
            offchain_error.clone()
        );
        let contract_env = Rc::new(ContractEnv::new(offchain_env.clone()));
        offchain_env.borrow().set_contract_env(&contract_env);
        Rc::new(Self {
            vm,
            contract_register,
            callstack,
            contract_env,
            offchain_error
        })
    }

    fn register(&self, address: Address, name: &str, entry_points_caller: EntryPointsCaller) {
        self.contract_register
            .borrow_mut()
            .insert(address, OffchainContract::new(name, &entry_points_caller));
    }

    fn is_offchain(&self, address: &Address, entry_point: &str) -> bool {
        self.contract_register
            .borrow()
            .get(address)
            .is_some_and(|c| c.is_offchain(entry_point))
    }

    /// Runs an `#[odra(offchain)]` function on the host, reading the contract's state from the VM.
    fn call_offchain(&self, address: &Address, call_def: CallDef) -> OdraResult<Bytes> {
        let (contract_name, call) = {
            let register = self.contract_register.borrow();
            let contract = register
                .get(address)
                .ok_or_else(|| no_such_method(call_def.entry_point()))?;
            (contract.name().to_string(), contract.callback())
        };
        {
            let mut callstack = self.callstack.borrow_mut();
            callstack.push(CallstackElement::new_account(self.vm.borrow().get_caller()));
            callstack.push(CallstackElement::new_contract_call(
                contract_name,
                *address,
                call_def.clone()
            ));
        }
        *self.offchain_error.borrow_mut() = None;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            call(self.contract_env(), call_def)
        }));
        *self.callstack.borrow_mut() = Callstack::default();
        match result {
            Ok(result) => result,
            Err(_) => {
                let error = self.offchain_error.borrow_mut().take();
                Err(error.unwrap_or(OdraError::VmError(VmError::Panic)))
            }
        }
    }
}
