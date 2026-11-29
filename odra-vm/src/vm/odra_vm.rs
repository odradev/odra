use std::cell::RefCell;
use std::panic::{self, AssertUnwindSafe};
use std::rc::{Rc, Weak};

use super::odra_vm_state::{OdraVmSnapshot, OdraVmState};
use crate::odra_vm_contract_env::OdraVmContractEnv;
use anyhow::Result;
use odra_core::callstack::CallstackElement;
use odra_core::casper_types::bytesrepr::{deserialize, deserialize_from_slice, serialize};
use odra_core::casper_types::system::auction::ValidatorBid;
use odra_core::casper_types::{
    AccessRights, CLType, CLValue, HashAddr, PackageHash, RuntimeArgs, URef
};
use odra_core::entry_point_callback::{EntryPointsCaller, EntryPointsCallerFn};
use odra_core::prelude::*;
use odra_core::validator::ValidatorInfo;
use odra_core::EventError;
use odra_core::VmError;
use odra_core::{
    callstack,
    casper_types::{
        bytesrepr::{Bytes, FromBytes, ToBytes},
        PublicKey, SecretKey, U512
    }
};
use odra_core::{CallDef, ContractEnv};
use odra_core::{ContractContainer, ContractRegister, ContractVersion};
const NAMED_KEY_PREFIX: &str = "NAMED_KEY";
/// The dictionary of a factory contract mapping the names of its children to their addresses.
const FACTORY_CHILDREN_DICT: &str = "__odra_factory_children";

/// Odra in-memory virtual machine.
pub struct OdraVm {
    state: Rc<RefCell<OdraVmState>>,
    contract_register: Rc<RefCell<ContractRegister>>,
    snapshot: RefCell<Option<(OdraVmSnapshot, CodeSnapshot)>>,
    /// The code before the outermost call, brought back if the call reverts.
    call_snapshot: RefCell<Option<CodeSnapshot>>,
    /// The account that installed each contract; a loaded contract has none. On Casper the
    /// installer holds the package's access URef and, for a factory, the factory group, so it is
    /// the account that may upgrade the children of a factory.
    deployers: RefCell<BTreeMap<Address, Address>>,
    /// The children deployed by factories, not yet handed to the host, see
    /// [take_child_contracts](Self::take_child_contracts).
    child_contracts: RefCell<Vec<Address>>,
    /// This VM, to build the environment the contracts are called in.
    this: Weak<OdraVm>
}

/// What a revert undoes on top of [OdraVmState]: the contracts deployed or upgraded, and their
/// deployers.
///
/// Only the latest version of each contract is kept, the versions added later are dropped. The
/// kept versions need no other care: a version is post-installed right after it is added, by
/// the same deploy or upgrade.
#[derive(Clone)]
struct CodeSnapshot {
    versions: BTreeMap<Address, ContractVersion>,
    deployers: BTreeMap<Address, Address>
}

impl OdraVm {
    /// Creates a new instance of OdraVm.
    pub fn new() -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            state: Rc::new(RefCell::new(OdraVmState::default())),
            contract_register: Rc::new(RefCell::new(ContractRegister::default())),
            snapshot: RefCell::new(None),
            call_snapshot: RefCell::new(None),
            deployers: RefCell::new(BTreeMap::new()),
            child_contracts: RefCell::new(Vec::new()),
            this: this.clone()
        })
    }

    /// The environment a contract of this VM is called in.
    fn contract_env(&self) -> ContractEnv {
        let vm = self.this.upgrade().expect("the VM is alive while it runs");
        ContractEnv::new(OdraVmContractEnv::new(vm))
    }

    /// Hands over the children deployed by factories since the last call, see
    /// [HostContext::take_child_contracts](odra_core::host::HostContext::take_child_contracts).
    pub fn take_child_contracts(&self) -> Vec<Address> {
        self.child_contracts.take()
    }

    /// Adds a new contract to the virtual machine.
    pub fn new_contract(
        &self,
        name: &str,
        init_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> Address {
        // Create a new address.
        let address = self.state.borrow_mut().next_contract_address();

        // Register the contract under the address.
        {
            let contract = ContractContainer::new(name, entry_points_caller);
            let mut contract_register = self.contract_register.borrow_mut();
            contract_register.add(address, contract);
            self.state.borrow_mut().set_balance(address, U512::zero());
        }

        address
    }

    /// Makes a contract callable under `address` without deploying it (`HostRefLoader::load`).
    ///
    /// A contract deployed in this VM is already registered and is left as it is.
    pub fn register_contract(
        &self,
        address: Address,
        name: &str,
        entry_points_caller: EntryPointsCaller
    ) {
        let mut contract_register = self.contract_register.borrow_mut();
        if contract_register.get(&address).is_some() {
            return;
        }
        contract_register.add(address, ContractContainer::new(name, entry_points_caller));
        self.state.borrow_mut().set_balance(address, U512::zero());
    }

    /// Whether a contract is deployed (or registered) under `address`.
    pub fn has_contract(&self, address: &Address) -> bool {
        self.contract_register.borrow().get(address).is_some()
    }

    /// Upgrades an existing contract.
    pub fn upgrade_contract(
        &self,
        name: &str,
        contract_to_upgrade: Address,
        upgrade_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> Address {
        let mut contract_register = self.contract_register.borrow_mut();

        // Register the contract under the address.
        let contract = ContractContainer::new(name, entry_points_caller);
        contract_register.add(contract_to_upgrade, contract);
        contract_to_upgrade
    }

    pub(crate) fn post_install(&self, address: Address) {
        self.contract_register.borrow_mut().post_install(&address);
    }

    /// Runs `f`, a deploy or an upgrade, and forgets the code it registered if it fails.
    ///
    /// The code is registered before the constructor or the upgrader is called, so a revert of
    /// that call alone would leave it behind.
    pub(crate) fn install<T>(&self, f: impl FnOnce() -> OdraResult<T>) -> OdraResult<T> {
        let code = self.code_snapshot();
        let result = f();
        if result.is_err() {
            self.restore_code(&code);
        }
        result
    }

    /// Records `deployer` as the account that installed the contract at `address`, see
    /// [deployer](Self::deployer).
    pub(crate) fn set_deployer(&self, address: Address, deployer: Address) {
        self.deployers.borrow_mut().insert(address, deployer);
    }

    /// The account that installed the contract at `address`, if it was deployed or upgraded in
    /// this VM rather than loaded. On Casper it holds the package's access URef, so for a factory
    /// it is the only account that may upgrade the children.
    pub(crate) fn deployer(&self, address: &Address) -> Option<Address> {
        self.deployers.borrow().get(address).copied()
    }

    /// Deploys a child of the factory contract being executed, see
    /// [ContractContext::new_child_contract](odra_core::ContractContext::new_child_contract).
    pub fn new_child_contract(
        &self,
        name: &str,
        init_args: RuntimeArgs,
        entry_points_caller: EntryPointsCallerFn
    ) -> OdraResult<(Address, URef)> {
        let mut entry_points_caller = entry_points_caller();
        entry_points_caller.remove_entry_point("upgrade");
        let has_init = entry_points_caller.has_entry_point("init");

        let address = self.new_contract(name, init_args.clone(), entry_points_caller);
        // Let the host track the events of the child.
        self.child_contracts.borrow_mut().push(address);
        self.set_dict_value(
            FACTORY_CHILDREN_DICT,
            name.as_bytes(),
            CLValue::from_t(address)?
        );

        if has_init {
            self.call_factory_child(address, CallDef::new("init", true, init_args))?;
            self.post_install(address);
        }

        let access_uref = URef::new(address.value(), AccessRights::READ_ADD_WRITE);
        Ok((address, access_uref))
    }

    /// Upgrades a child of the factory contract being executed, see
    /// [ContractContext::upgrade_child_contract](odra_core::ContractContext::upgrade_child_contract).
    pub fn upgrade_child_contract(
        &self,
        name: &str,
        upgrade_args: RuntimeArgs,
        entry_points_caller: EntryPointsCallerFn
    ) -> OdraResult<Option<Address>> {
        // As on Casper, where the installer of the factory holds its factory group URef.
        let factory = self.self_address();
        if self.deployer(&factory) != Some(self.caller()) {
            return Err(OdraError::VmError(VmError::InvalidContext));
        }
        let Some(address) = self
            .get_dict_value(FACTORY_CHILDREN_DICT, name.as_bytes())
            .and_then(|bytes| deserialize_from_slice::<_, Address>(bytes).ok())
        else {
            return Ok(None);
        };

        let mut entry_points_caller = entry_points_caller();
        entry_points_caller.remove_entry_point("init");
        let has_upgrade = entry_points_caller.has_entry_point("upgrade");

        self.upgrade_contract(name, address, upgrade_args.clone(), entry_points_caller);
        if has_upgrade {
            self.call_factory_child(address, CallDef::new("upgrade", true, upgrade_args))?;
            self.post_install(address);
        }
        Ok(Some(address))
    }

    /// Calls a contract with the specified address and call definition.
    ///
    /// Returns the result of the call as [Bytes].
    /// If the call fails, the virtual machine is in error state, all the changes are reverted.
    pub fn call_contract(&self, address: Address, call_def: CallDef) -> Bytes {
        let contract_name = self
            .contract_register
            .borrow()
            .get(&address)
            .map(|c| String::from(c.name()))
            .unwrap_or(String::from("UnknownContractName"));

        self.prepare_call(contract_name, address, &call_def);
        // Call contract from register.
        if call_def.amount() > U512::zero() {
            let status = self.checked_transfer_tokens(&self.caller(), &address, &call_def.amount());
            if let Err(err) = status {
                self.revert(err);
            }
        }
        // The register is not borrowed during the call, the contract may deploy another one.
        let contract = self.contract_register.borrow().get_shared(&address);
        let result = match contract {
            Some(contract) => contract.call(self.contract_env(), call_def),
            None => Err(OdraError::VmError(VmError::InvalidContractAddress))
        };

        match result {
            Err(err) => self.revert(err),
            Ok(bytes) => self.handle_call_result(bytes)
        }
    }

    /// Stops the execution of the virtual machine and reverts all the changes.
    pub fn revert(&self, error: OdraError) -> ! {
        let mut revert_msg = String::from("");
        if let CallstackElement::ContractCall {
            contract_name,
            address,
            call_def
        } = self.callstack_tip()
        {
            revert_msg = format!(
                "{}({:?})::{}",
                contract_name,
                address,
                call_def.entry_point()
            );
        }

        let mut state = self.state.borrow_mut();
        state.set_error(error.clone());
        state.clear_callstack();
        if state.is_in_caller_context() {
            state.restore_snapshot();
            if let Some(code) = self.call_snapshot.take() {
                self.restore_code(&code);
            }
        }
        drop(state);

        crate::panic_hook::mark_revert();
        panic!("Revert: {:?} - {}", error, revert_msg);
    }

    /// Returns the error of the virtual machine.
    ///
    /// If the virtual machine is not in error state, returns `None`.
    pub fn error(&self) -> Option<OdraError> {
        self.state.borrow().error()
    }

    /// Returns the callee, i.e. the currently executing contract.
    pub fn self_address(&self) -> Address {
        self.state.borrow().callee()
    }

    /// Retrieves from the state the address of the current caller.
    pub fn caller(&self) -> Address {
        self.state.borrow().caller()
    }

    /// Retrieves from the state the whole call stack, initiating account first.
    pub fn call_stack(&self) -> Vec<Address> {
        self.state.borrow().call_stack()
    }

    /// Remembers the current state, replacing any previous snapshot.
    pub fn take_snapshot(&self) {
        let snapshot = self.state.borrow().snapshot();
        *self.snapshot.borrow_mut() = Some((snapshot, self.code_snapshot()));
    }

    /// Brings back the state remembered by [`take_snapshot`](Self::take_snapshot). The snapshot
    /// is kept, so it can be restored again.
    ///
    /// # Panics
    ///
    /// Panics if no snapshot has been taken.
    pub fn restore_snapshot(&self) {
        let snapshot = self.snapshot.borrow();
        let (snapshot, code) = snapshot
            .as_ref()
            .expect("No snapshot to restore: call `take_snapshot` first");
        self.state.borrow_mut().restore(snapshot);
        self.restore_code(code);
    }

    /// Retrieves the callstack record.
    pub fn read_stack_record(&self) -> String {
        self.state.borrow().read_stack_record()
    }

    /// Retrieves from the state the address of the current callee. It is taken from the
    /// tip of the callstack.
    pub fn callee(&self) -> Address {
        self.state.borrow().callee()
    }

    /// Retrieves the first element from the callstack.
    pub fn callstack_tip(&self) -> CallstackElement {
        self.state.borrow().callstack_tip().clone()
    }

    /// Gets the value of the named argument.
    ///
    /// The argument must be present in the call definition.
    pub fn get_named_arg(&self, name: &str) -> OdraResult<Vec<u8>> {
        match self.state.borrow().callstack_tip() {
            CallstackElement::Account(_) => todo!(),
            CallstackElement::ContractCall { call_def, .. } => call_def
                .args()
                .get(name)
                .map(|arg| arg.inner_bytes().to_vec())
                .ok_or(OdraError::ExecutionError(ExecutionError::MissingArg))
        }
    }

    /// Overrides the current caller address.
    pub fn set_caller(&self, caller: Address) {
        self.state.borrow_mut().set_caller(caller);
    }

    /// Sets the value of the named argument.
    ///
    /// If the global state write fails, the virtual machine is in error state.
    pub fn set_var(&self, key: &[u8], value: Bytes) {
        self.state.borrow_mut().set_var(key, value);
    }

    /// Gets the value of the named variable from the global state.
    ///
    /// Returns `None` if the variable does not exist.
    /// If the global state read fails, the virtual machine is in error state.
    pub fn get_var(&self, key: &[u8]) -> Option<Bytes> {
        let result = { self.state.borrow().get_var(key) };
        match result {
            Ok(result) => result,
            Err(error) => {
                self.state
                    .borrow_mut()
                    .set_error(Into::<ExecutionError>::into(error));
                None
            }
        }
    }

    /// Sets the value of the named key.
    pub fn set_named_key(&self, name: &str, value: CLValue) {
        let key = Self::key_of_named_key(name);
        self.set_var(key.as_bytes(), Bytes::from(value.inner_bytes().as_slice()));
    }

    /// Retrieves the value of the named key.
    pub fn get_named_key(&self, name: &str) -> Option<Bytes> {
        let key = Self::key_of_named_key(name);
        self.get_var(key.as_bytes())
    }

    /// Sets the value of the dictionary item.
    pub fn set_dict_value(&self, dict: &str, key: &[u8], value: CLValue) {
        self.state.borrow_mut().set_dict_value(
            dict.as_bytes(),
            key,
            Bytes::from(value.inner_bytes().as_slice())
        );
    }

    /// Removes the dictionary from the global state.
    pub fn remove_dictionary(&self, dictionary_name: &str) {
        self.state
            .borrow_mut()
            .remove_dictionary(dictionary_name.as_bytes());
    }

    /// Gets the value of the dictionary item.
    ///
    /// Returns `None` if the dictionary or the key does not exist.
    /// If the dictionary or the key does not exist, the virtual machine is in error state.
    pub fn get_dict_value(&self, dict: &str, key: &[u8]) -> Option<Bytes> {
        let result = { self.state.borrow().get_dict_value(dict.as_bytes(), key) };
        match result {
            Ok(result) => result,
            Err(error) => {
                self.state
                    .borrow_mut()
                    .set_error(Into::<ExecutionError>::into(error));
                None
            }
        }
    }

    /// Reads a value from the Odra storage of the contract at the given address.
    ///
    /// Unlike [OdraVm::get_var], it does not depend on the callstack and never sets
    /// the virtual machine in the error state.
    pub fn get_storage_value(&self, address: &Address, key: &[u8]) -> Option<Bytes> {
        self.state.borrow().get_var_of(address, key).ok().flatten()
    }

    /// Reads the value of the named key of the contract at the given address.
    pub fn get_named_value(&self, address: &Address, name: &str) -> Option<Bytes> {
        let key = Self::key_of_named_key(name);
        self.get_storage_value(address, key.as_bytes())
    }

    /// Reads the value of the dictionary item of the contract at the given address.
    pub fn get_dictionary_value(&self, address: &Address, dict: &str, key: &[u8]) -> Option<Bytes> {
        self.state
            .borrow()
            .get_dict_value_of(address, dict.as_bytes(), key)
            .ok()
            .flatten()
    }

    /// Writes an event data to the global state.
    pub fn emit_event(&self, event_data: &Bytes) {
        self.state.borrow_mut().emit_event(event_data);
    }

    /// Writes an event data to the global state and marks it as native.
    pub fn emit_native_event(&self, event_data: &Bytes) {
        self.state.borrow_mut().emit_native_event(event_data);
    }

    /// Gets the event emitted by the given address at the given index from the global state.
    pub fn get_event(&self, address: &Address, index: u32) -> Result<Bytes, EventError> {
        self.state.borrow().get_event(address, index)
    }

    /// Gets the native event emitted by the given address at the given index from the global state.
    pub fn get_native_event(&self, address: &Address, index: u32) -> Result<Bytes, EventError> {
        self.state.borrow().get_native_event(address, index)
    }

    /// Gets the number of events emitted by the given address from the global state.
    pub fn get_events_count(&self, address: &Address) -> Result<u32, EventError> {
        self.state.borrow().get_events_count(address)
    }

    /// Gets the number of events emitted by the given address from the global state.
    pub fn get_native_events_count(&self, address: &Address) -> Result<u32, EventError> {
        self.state.borrow().get_native_events_count(address)
    }

    /// Attaches the given amount of tokens to the current call from the global state.
    pub fn attach_value(&self, amount: U512) {
        self.state.borrow_mut().attach_value(amount);
    }

    /// Gets the current block time.
    pub fn get_block_time(&self) -> u64 {
        self.state.borrow().block_time()
    }

    /// Advances the block time by the given number of milliseconds.
    pub fn advance_block_time_by(&self, milliseconds: u64) {
        self.state.borrow_mut().advance_block_time_by(milliseconds)
    }

    /// Advances the block time by the given number of milliseconds and updates the auctions.
    pub fn advance_with_auctions(&self, milliseconds: u64) {
        self.state.borrow_mut().advance_with_auctions(milliseconds)
    }

    /// Gets the value attached to the current call.
    pub fn attached_value(&self) -> U512 {
        self.state.borrow().attached_value()
    }

    /// Gets the address of the account at the given index.
    pub fn get_account(&self, n: usize) -> Address {
        self.state.borrow().accounts.get(n).cloned().unwrap()
    }

    /// Gets the public key of the validator at the given index.
    pub fn get_validator(&self, n: usize) -> PublicKey {
        self.state
            .borrow()
            .validators
            .iter()
            .map(|a| a.0)
            .nth(n)
            .unwrap_or_else(|| panic!("Validator with index {} does not exist", n))
            .clone()
    }

    /// Reads the balance of the given address from the global state.
    pub fn balance_of(&self, address: &Address) -> U512 {
        self.state.borrow().balance_of(address)
    }

    /// Updates the balances of the given address and the current address in the global state.
    ///
    /// If the global state write fails(wrong address, the passed amount exceeds the disposable balance),
    /// the virtual machine reverts.
    pub fn transfer_tokens(&self, to: &Address, amount: &U512) {
        if amount.is_zero() {
            return;
        }

        let from = &self.self_address();

        let mut transfer_error = None;
        {
            let mut state = self.state.borrow_mut();
            if state.transfer(from, to, amount).is_err() {
                transfer_error = Some(OdraError::VmError(VmError::BalanceExceeded));
            }
        }

        if let Some(result) = transfer_error {
            self.revert(result);
        }
    }

    /// Updates the balances of the given address and the current address in the global state.
    ///
    /// Similar to [transfer_tokens](OdraVm::transfer_tokens), but does not revert if the passed amount exceeds the disposable balance,
    /// but returns an error.
    pub fn checked_transfer_tokens(
        &self,
        from: &Address,
        to: &Address,
        amount: &U512
    ) -> OdraResult<()> {
        if amount.is_zero() {
            return Ok(());
        }

        let mut state = self.state.borrow_mut();
        if state.transfer(from, to, amount).is_err() {
            return Err(OdraError::VmError(VmError::BalanceExceeded));
        }

        Ok(())
    }

    /// Reads the balance of the current contract from the global state.
    pub fn self_balance(&self) -> U512 {
        let address = self.self_address();
        self.state.borrow().balance_of(&address)
    }

    /// Reads the public key of a given address from the global state.
    pub fn public_key(&self, address: &Address) -> PublicKey {
        self.state.borrow().public_key(address)
    }

    /// Signs a message using the secret key associated with the public key of a given address.
    ///
    /// # Arguments
    ///
    /// * `message` - The message to be signed.
    /// * `address` - The address which public key is used to sign the message.
    ///
    /// # Returns
    ///
    /// The signature of the message as a byte array.
    pub fn sign_message(&self, message: &Bytes, address: &Address) -> Bytes {
        let public_key = self.public_key(address);
        let signature = odra_core::casper_types::crypto::sign(
            message,
            self.state.borrow().secret_key(address),
            &public_key
        )
        .to_bytes()
        .unwrap();
        signature.into()
    }

    /// Gets the amount of tokens delegated to a given validator.
    ///
    /// # Arguments
    ///
    /// * `delegator` - The address of the delegator.
    /// * `validator` - The public key of the validator.
    ///
    /// # Returns
    ///
    /// The amount of tokens delegated to the validator.
    pub fn delegated_amount(&self, delegator: Address, validator: PublicKey) -> U512 {
        self.state.borrow().delegated_amount(validator, delegator)
    }

    /// Returns information about the validator
    ///
    /// # Arguments
    /// - validator - The validator to query
    ///
    /// # Returns
    /// Option<ValidatorBid>
    pub fn get_validator_info(&self, validator: PublicKey) -> Option<ValidatorInfo> {
        self.state.borrow().validators.get(&validator).cloned()
    }

    /// Disables the validator at the given index.
    /// Undelegates all tokens from the validator.
    pub fn remove_validator(&self, index: usize) {
        let validator = self.get_validator(index);
        self.state.borrow_mut().remove_validator(validator);
    }

    /// Delegates the given amount of tokens to a given validator.
    ///
    /// # Arguments
    ///
    /// * `validator` - The public key of the validator.
    /// * `amount` - The amount of tokens to delegate.
    pub fn delegate(&self, validator: PublicKey, delegator: Address, amount: U512) {
        let mut state = self.state.borrow_mut();
        state.delegate(validator, delegator, amount);
    }

    /// Undelegates the given amount of tokens from a given validator.
    /// The amount will be transferred to the caller after the unbonding period.
    ///
    /// # Arguments
    ///
    /// * `validator` - The public key of the validator.
    /// * `amount` - The amount of tokens to undelegate.
    pub fn undelegate(&self, validator: PublicKey, delegator: Address, amount: U512) {
        let mut state = self.state.borrow_mut();
        state.undelegate(validator, delegator, amount);
    }

    /// Gets the current auction delay.
    pub fn auction_delay(&self) -> u64 {
        self.state.borrow().auction_delay()
    }

    /// Returns the delay between the unstaking and the moment when the tokens can be transferred.
    pub fn unbonding_delay(&self) -> u64 {
        self.auction_delay() * 7
    }
}

impl OdraVm {
    fn prepare_call(&self, contract_name: String, address: Address, call_def: &CallDef) {
        let mut state = self.state.borrow_mut();
        // If only one address on the call_stack, record snapshot.
        if state.is_in_caller_context() {
            state.take_snapshot();
            state.clear_error();
            *self.call_snapshot.borrow_mut() = Some(self.code_snapshot());
        }
        // Put the address on stack.

        let element = CallstackElement::new_contract_call(contract_name, address, call_def.clone());
        state.push_callstack_element(element);
    }

    fn handle_call_result(&self, result: Bytes) -> Bytes {
        let mut state = self.state.borrow_mut();

        // Drop the address from stack.
        state.pop_callstack_element();

        // If only one address on the call_stack, drop the snapshot
        if state.is_in_caller_context() {
            state.drop_snapshot();
            self.call_snapshot.take();
        }
        result
    }

    fn code_snapshot(&self) -> CodeSnapshot {
        CodeSnapshot {
            versions: self.contract_register.borrow().versions(),
            deployers: self.deployers.borrow().clone()
        }
    }

    fn restore_code(&self, code: &CodeSnapshot) {
        self.contract_register
            .borrow_mut()
            .revert_to(&code.versions);
        *self.deployers.borrow_mut() = code.deployers.clone();
    }

    /// Calls the constructor or the upgrader of a child of the factory contract being executed.
    ///
    /// As on Casper, the frame of the factory is skipped: the child sees the caller of the
    /// factory as its caller.
    fn call_factory_child(&self, address: Address, call_def: CallDef) -> OdraResult<()> {
        let contract = self
            .contract_register
            .borrow()
            .get_shared(&address)
            .ok_or(OdraError::VmError(VmError::InvalidContractAddress))?;
        let factory_frame = self.callstack_tip();
        {
            let mut state = self.state.borrow_mut();
            state.pop_callstack_element();
            state.push_callstack_element(CallstackElement::new_contract_call(
                String::from(contract.name()),
                address,
                call_def.clone()
            ));
        }
        let result = contract.call(self.contract_env(), call_def);
        {
            let mut state = self.state.borrow_mut();
            state.pop_callstack_element();
            state.push_callstack_element(factory_frame);
        }
        result.map(|_| ())
    }

    fn key_of_named_key(name: &str) -> String {
        let key = format!("{}_{}", NAMED_KEY_PREFIX, name);
        key
    }
}

#[cfg(test)]
mod tests {
    use odra_core::callstack::CallstackElement;
    use odra_core::casper_types::bytesrepr::{Bytes, ToBytes};
    use odra_core::{
        entry_point_callback::{EntryPoint, EntryPointsCaller},
        host::HostEnv,
        utils::serialize
    };

    use std::collections::BTreeMap;
    use std::rc::{Rc, Weak};

    use odra_core::casper_types::bytesrepr::FromBytes;
    use odra_core::casper_types::{AccessRights, CLValue, RuntimeArgs, Signature, URef, U512};
    use odra_core::{prelude::*, CallDef, VmError};

    use crate::odra_vm_contract_env::OdraVmContractEnv;
    use crate::vm::utils;
    use crate::{OdraVm, OdraVmHost};
    use odra_core::host::HostContext;
    use odra_core::ContractContext;

    const TEST_ENTRY_POINT: &str = "abc";

    #[test]
    fn contracts_have_different_addresses() {
        // given a new instance
        let instance = OdraVm::new();
        // when register two contracts with the same entrypoints
        let address1 =
            instance.new_contract("A", RuntimeArgs::new(), test_caller(TEST_ENTRY_POINT));
        let address2 =
            instance.new_contract("B", RuntimeArgs::new(), test_caller(TEST_ENTRY_POINT));

        // then addresses are different
        assert_ne!(address1, address2);
    }

    #[test]
    fn addresses_have_different_type() {
        // given an address of a contract and an address of an account
        let instance = OdraVm::new();

        let account_address = instance.get_account(0);
        let contract_address = setup_contract(&instance, TEST_ENTRY_POINT);

        // Then the contract address is a contract
        assert!(contract_address.is_contract());
        // And the account address is not a contract
        assert!(!account_address.is_contract());
    }

    #[test]
    fn test_contract_call() {
        // given an instance with a registered contract having one entrypoint
        let instance = OdraVm::new();
        let contract_address = setup_contract(&instance, TEST_ENTRY_POINT);

        // when call an existing entrypoint
        let result = instance.call_contract(
            contract_address,
            CallDef::new(TEST_ENTRY_POINT, false, RuntimeArgs::new())
        );
        let expected_result: Bytes = test_call_result();

        // then returns the expected value
        assert_eq!(result, expected_result);
    }

    #[test]
    fn test_transfer() {
        // given an empty vm and two addresses
        let instance = OdraVm::new();
        let from = instance.get_account(0);
        let from_balance = instance.balance_of(&from);
        let to = instance.get_account(1);
        let to_balance = instance.balance_of(&to);
        let amount = U512::from(100);

        // when transferring tokens
        instance.transfer_tokens(&to, &amount);

        // then the balance of the sender is decreased and the balance of the receiver is increased
        assert_eq!(instance.balance_of(&from), from_balance - amount);
        assert_eq!(instance.balance_of(&to), to_balance + amount);
    }

    #[test]
    #[should_panic]
    fn test_transfer_too_much() {
        // given an empty vm and two addresses
        let instance = OdraVm::new();
        let from = instance.get_account(0);
        let from_balance = instance.balance_of(&from);
        let to = instance.get_account(1);
        let to_balance = instance.balance_of(&to);
        let amount = from_balance + 1;

        // when transferring tokens the vm should panic
        instance.transfer_tokens(&to, &amount);
    }

    #[test]
    fn test_call_non_existing_contract() {
        // given an empty vm
        let instance = OdraVm::new();

        let address = utils::contract_address_from_u32(42);

        // when call a contract
        let call_def = CallDef::new(TEST_ENTRY_POINT, false, RuntimeArgs::new());
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            instance.call_contract(address, call_def)
        }));

        // then the vm is in error state
        assert_eq!(
            instance.error(),
            Some(OdraError::VmError(VmError::InvalidContractAddress))
        );
    }

    #[test]
    fn test_call_non_existing_entrypoint() {
        // given an instance with a registered contract having one entrypoint
        let instance = OdraVm::new();
        let invalid_entry_point_name = "aaa";
        let contract_address = setup_contract(&instance, TEST_ENTRY_POINT);

        // when call non-existing entrypoint
        let call_def = CallDef::new(invalid_entry_point_name, false, RuntimeArgs::new());
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            instance.call_contract(contract_address, call_def)
        }));

        // then the vm is in error state
        assert_eq!(
            instance.error(),
            Some(OdraError::VmError(VmError::NoSuchMethod(
                invalid_entry_point_name.to_string()
            )))
        );
    }

    #[test]
    fn test_caller_switching() {
        // given an empty instance
        let instance = OdraVm::new();

        // when set a new caller
        let new_caller = utils::account_address_from_str("ff");
        instance.set_caller(new_caller);
        // put a fake contract on stack
        push_address(&instance, &new_caller);

        // then the caller is set
        assert_eq!(instance.caller(), new_caller);
    }

    #[test]
    #[should_panic]
    fn test_revert() {
        let instance = OdraVm::new();
        instance.revert(OdraError::user(1, "Test revert"));
    }

    #[test]
    fn test_read_write_value() {
        // given an empty instance
        let instance = OdraVm::new();

        // when set a value
        let key = b"key";
        let value = 32u8.to_bytes().map(Bytes::from).unwrap();
        instance.set_var(key, value.clone());

        // then the value can be read
        assert_eq!(instance.get_var(key), Some(value));
        // then the value under unknown key does not exist
        assert_eq!(instance.get_var(b"other_key"), None);
    }

    #[test]
    fn test_read_write_dict() {
        // given an empty instance
        let instance = OdraVm::new();

        // when set a value
        let dict = "dict";
        let key = b"key";
        let value = CLValue::from_t("value").unwrap();
        instance.set_dict_value(dict, key, value.clone());

        // then the value can be read
        assert_eq!(
            instance.get_dict_value(dict, key),
            Some(Bytes::from(value.inner_bytes().as_slice()))
        );
        // then the value under the key in unknown dict does not exist
        assert_eq!(instance.get_dict_value("other_dict", key), None);
        // then the value under unknown key does not exist
        assert_eq!(instance.get_dict_value(dict, b"other_key"), None);
    }

    #[test]
    fn test_named_key() {
        // given an empty instance
        let instance = OdraVm::new();

        // when set a value
        let name = "name";
        let value = CLValue::from_t("value").unwrap();
        instance.set_named_key(name, value.clone());

        // then the value can be read
        assert_eq!(
            instance.get_named_key(name),
            Some(Bytes::from(value.inner_bytes().as_slice()))
        );
        // then the value under unknown name does not exist
        assert_eq!(instance.get_named_key("other_name"), None);
    }

    #[test]
    fn events() {
        // given an empty instance
        let instance = OdraVm::new();

        let first_contract_address = utils::contract_address_from_u32(123);
        // put a contract on stack
        push_address(&instance, &first_contract_address);

        let first_event: Bytes = vec![1, 2, 3].into();
        let second_event: Bytes = vec![4, 5, 6].into();
        instance.emit_event(&first_event);
        instance.emit_event(&second_event);

        let second_contract_address = utils::contract_address_from_u32(321);
        // put a next contract on stack
        push_address(&instance, &second_contract_address);

        let third_event: Bytes = vec![7, 8, 9].into();
        let fourth_event: Bytes = vec![11, 22, 33].into();
        instance.emit_event(&third_event);
        instance.emit_event(&fourth_event);

        assert_eq!(
            instance.get_event(&first_contract_address, 0),
            Ok(first_event)
        );
        assert_eq!(
            instance.get_event(&first_contract_address, 1),
            Ok(second_event)
        );

        assert_eq!(
            instance.get_event(&second_contract_address, 0),
            Ok(third_event)
        );
        assert_eq!(
            instance.get_event(&second_contract_address, 1),
            Ok(fourth_event)
        );
    }

    #[test]
    fn test_current_contract_address() {
        // given an empty instance
        let instance = OdraVm::new();
        let contract_address = setup_contract(&instance, TEST_ENTRY_POINT);

        // when push a contract into the stack
        let contract_address = utils::contract_address_from_u32(100);
        push_address(&instance, &contract_address);

        // then the contract address in the callee
        assert_eq!(instance.self_address(), contract_address);
    }

    #[test]
    fn test_call_contract_with_amount() {
        // given an instance with a registered contract having one entrypoint
        let instance = OdraVm::new();
        let contract_address = setup_contract(&instance, TEST_ENTRY_POINT);

        // when call a contract with the whole balance of the caller
        let caller = instance.get_account(0);
        let caller_balance = instance.balance_of(&caller);

        let call_def =
            CallDef::new(TEST_ENTRY_POINT, false, RuntimeArgs::new()).with_amount(caller_balance);
        instance.call_contract(contract_address, call_def);

        // then the contract has the caller tokens and the caller balance is zero
        assert_eq!(instance.balance_of(&contract_address), caller_balance);
        assert_eq!(instance.balance_of(&caller), U512::zero());
    }

    #[test]
    #[should_panic(expected = "VmError(BalanceExceeded)")]
    fn test_call_contract_with_amount_exceeding_balance() {
        // given an instance with a registered contract having one entrypoint
        let instance = OdraVm::new();
        let contract_address = setup_contract(&instance, TEST_ENTRY_POINT);

        let caller = instance.get_account(0);
        let caller_balance = instance.balance_of(&caller);

        // when call a contract with the amount exceeding caller's balance
        let call_def = CallDef::new(TEST_ENTRY_POINT, false, RuntimeArgs::new())
            .with_amount(caller_balance + 1);
        instance.call_contract(contract_address, call_def);
    }

    #[test]
    fn reverted_init_leaves_no_contract() {
        // given a factory whose `init` reverts
        let (vm, env) = setup_env();

        // when deploying it
        let result = env.new_contract("Factory", RuntimeArgs::new(), reverting_factory());

        // then the deploy fails and leaves nothing behind
        assert_eq!(result, Err(OdraError::user(1, "Init")));
        let address = utils::contract_address_from_u32(1);
        assert!(vm.contract_register.borrow().get(&address).is_none());
        assert!(vm.deployers.borrow().is_empty());
    }

    #[test]
    fn reverted_child_init_leaves_no_child() {
        // given a factory
        let (vm, env) = setup_env();
        let factory = env
            .new_contract("Factory", RuntimeArgs::new(), test_factory())
            .unwrap();

        // when deploying a child whose `init` reverts
        let call_def = CallDef::new("new_contract", true, RuntimeArgs::new());
        let result = env.raw_call_contract(factory, call_def, false);

        // then the call fails and the child is not registered
        assert_eq!(result, Err(OdraError::user(1, "Init")));
        let child = utils::contract_address_from_u32(2);
        assert!(vm.contract_register.borrow().get(&child).is_none());
        assert!(vm.contract_register.borrow().get(&factory).is_some());
    }

    #[test]
    fn restoring_a_snapshot_forgets_newer_contracts() {
        // given a snapshot taken with one contract deployed
        let (vm, env) = setup_env();
        let factory = env
            .new_contract("Factory", RuntimeArgs::new(), test_factory())
            .unwrap();
        vm.take_snapshot();

        // when another contract is deployed, the first one upgraded and the snapshot restored
        let other = env
            .new_contract("Other", RuntimeArgs::new(), test_factory())
            .unwrap();
        env.upgrade_contract("Upgraded", factory, RuntimeArgs::new(), test_factory())
            .unwrap();
        vm.restore_snapshot();

        // then only the first version of the first contract is left
        let register = vm.contract_register.borrow();
        assert_eq!(register.get(&factory).map(|c| c.name()), Some("Factory"));
        assert!(register.get(&other).is_none());
        assert_eq!(vm.deployers.borrow().len(), 1);
    }

    #[test]
    fn deploying_records_the_deployer_and_upgrading_keeps_it() {
        // given a contract deployed by the default account
        let (vm, env) = setup_env();
        let deployer = env.caller();
        let address = env
            .new_contract("Plain", RuntimeArgs::new(), no_entry_points())
            .unwrap();
        assert_eq!(vm.deployer(&address), Some(deployer));

        // when another account upgrades it, into a factory even
        env.set_caller(env.get_account(1));
        env.upgrade_contract("Factory", address, RuntimeArgs::new(), test_factory())
            .unwrap();

        // then the installer is still the deployer, so only it may upgrade the children
        assert_eq!(vm.deployer(&address), Some(deployer));
    }

    #[test]
    fn upgrading_a_loaded_contract_records_the_upgrader() {
        // given a contract this VM did not deploy (`HostRefLoader::load`)
        let (vm, env) = setup_env();
        let address = utils::contract_address_from_u32(7);
        vm.register_contract(address, "Plain", no_entry_points());
        assert_eq!(vm.deployer(&address), None);

        // when it is upgraded here
        env.upgrade_contract("Factory", address, RuntimeArgs::new(), test_factory())
            .unwrap();

        // then the account that upgraded it is the nearest thing to its installer
        assert_eq!(vm.deployer(&address), Some(env.caller()));
    }

    #[test]
    fn reverted_child_init_emits_nothing() {
        // given a factory
        let (vm, env) = setup_env();
        let factory = env
            .new_contract("Factory", RuntimeArgs::new(), test_factory())
            .unwrap();

        // when deploying a child that emits events in its `init` and reverts
        let call_def = CallDef::new("new_contract", true, RuntimeArgs::new());
        let result = env.raw_call_contract(factory, call_def, false);

        // then the events are gone with the child
        assert_eq!(result, Err(OdraError::user(1, "Init")));
        let child = utils::contract_address_from_u32(2);
        assert!(vm.get_events_count(&child).is_err());
        assert!(vm.get_native_events_count(&child).is_err());
    }

    #[test]
    fn factory_children_are_handed_over_and_recorded_by_name() {
        // given a factory
        let (vm, env) = setup_env();
        let factory = deploy_kids_factory(&env);
        assert!(vm.take_child_contracts().is_empty());

        // when it deploys a child (called on the VM: the host takes the children itself)
        let call_def = CallDef::new("new_child", true, RuntimeArgs::new());
        let child = Address::from_bytes(&vm.call_contract(factory, call_def))
            .unwrap()
            .0;

        // then the host gets the child once, and the factory knows it by name
        assert_eq!(vm.take_child_contracts(), vec![child]);
        assert!(vm.take_child_contracts().is_empty());
        assert_eq!(
            vm.get_dictionary_value(&factory, super::FACTORY_CHILDREN_DICT, b"Kid"),
            Some(Bytes::from(child.to_bytes().unwrap()))
        );
    }

    #[test]
    fn a_child_is_initialized_once_by_the_caller_of_its_factory() {
        // given a factory
        let (_vm, env) = setup_env();
        let factory = deploy_kids_factory(&env);
        let account = env.caller();

        // when it deploys a child
        let child = new_kid(&env, factory);

        // then the child's `init` ran once, seeing the account, not the factory, as its caller
        assert_eq!(kid_log(), [(String::from("init"), account)]);
        assert_eq!(
            call(&env, child, "init"),
            Err(OdraError::VmError(VmError::InvalidContext))
        );
        // and a child cannot be upgraded on its own
        assert_eq!(
            call(&env, child, "upgrade"),
            Err(OdraError::VmError(VmError::NoSuchMethod(String::from(
                "upgrade"
            ))))
        );
        assert_eq!(call(&env, child, "ping"), Ok(Bytes::new()));
    }

    #[test]
    fn upgrading_a_child_runs_its_upgrader_and_drops_init() {
        // given a factory with a child
        let (_vm, env) = setup_env();
        let factory = deploy_kids_factory(&env);
        assert_eq!(upgrade_kid(&env, factory), Ok(None));
        let child = new_kid(&env, factory);
        let account = env.caller();
        kid_log();

        // when the deployer of the factory upgrades the child
        assert_eq!(upgrade_kid(&env, factory), Ok(Some(child)));

        // then the child's upgrader ran with the account as the caller, and `init` is gone
        assert_eq!(kid_log(), [(String::from("upgrade"), account)]);
        assert_eq!(
            call(&env, child, "init"),
            Err(OdraError::VmError(VmError::NoSuchMethod(String::from(
                "init"
            ))))
        );
    }

    #[test]
    fn only_the_deployer_of_a_factory_upgrades_its_children() {
        // given a factory with a child
        let (_vm, env) = setup_env();
        let factory = deploy_kids_factory(&env);
        new_kid(&env, factory);
        kid_log();

        // when another account asks the factory to upgrade the child
        env.set_caller(env.get_account(1));

        // then the factory is refused and the child untouched
        assert_eq!(
            upgrade_kid(&env, factory),
            Err(OdraError::VmError(VmError::InvalidContext))
        );
        assert!(kid_log().is_empty());
    }

    #[test]
    fn registering_leaves_a_deployed_contract_as_it_is() {
        let (vm, env) = setup_env();
        let address = env
            .new_contract("Plain", RuntimeArgs::new(), no_entry_points())
            .unwrap();
        vm.register_contract(address, "Other", no_entry_points());
        let register = vm.contract_register.borrow();
        assert_eq!(register.get(&address).map(|c| c.name()), Some("Plain"));
    }

    #[test]
    fn a_registered_contract_can_receive_tokens() {
        let (vm, env) = setup_env();
        let address = utils::contract_address_from_u32(9);
        vm.register_contract(address, "Loaded", no_entry_points());
        assert!(vm.has_contract(&address));
        let account = env.caller();
        assert_eq!(
            vm.checked_transfer_tokens(&account, &address, &U512::from(10)),
            Ok(())
        );
        assert_eq!(vm.balance_of(&address), U512::from(10));
    }

    #[test]
    fn named_keys_and_variables_do_not_collide() {
        let instance = OdraVm::new();
        let variable = serialize(&1u8);
        instance.set_var(b"name", variable.clone());
        instance.set_named_key("name", CLValue::from_t(2u8).unwrap());
        assert_eq!(instance.get_var(b"name"), Some(variable));
        assert_eq!(instance.get_named_key("name"), Some(serialize(&2u8)));
    }

    #[test]
    fn dictionaries_of_a_contract_are_read_apart() {
        let instance = OdraVm::new();
        let contract = utils::contract_address_from_u32(5);
        push_address(&instance, &contract);
        instance.set_dict_value("a", b"key", CLValue::from_t(1u8).unwrap());
        instance.set_dict_value("b", b"key", CLValue::from_t(2u8).unwrap());
        assert_eq!(
            instance.get_dictionary_value(&contract, "a", b"key"),
            Some(serialize(&1u8))
        );
        assert_eq!(
            instance.get_dictionary_value(&contract, "b", b"key"),
            Some(serialize(&2u8))
        );
    }

    #[test]
    fn a_zero_transfer_needs_no_balance() {
        // given a callee that holds no balance at all
        let instance = OdraVm::new();
        push_address(&instance, &utils::account_address_from_str("abc"));
        let to = instance.get_account(1);
        let before = instance.balance_of(&to);

        // when it transfers nothing, nothing happens, and nothing reverts
        instance.transfer_tokens(&to, &U512::zero());
        assert_eq!(instance.balance_of(&to), before);
        assert_eq!(instance.error(), None);
    }

    #[test]
    fn a_missing_named_arg_is_a_missing_arg_error() {
        let instance = OdraVm::new();
        let mut args = RuntimeArgs::new();
        args.insert("present", 7u32).unwrap();
        let call_def = CallDef::new(TEST_ENTRY_POINT, false, args);
        let element = CallstackElement::new_contract_call(
            String::from("contract"),
            utils::contract_address_from_u32(1),
            call_def
        );
        instance.state.borrow_mut().push_callstack_element(element);
        assert_eq!(
            instance.get_named_arg("present"),
            Ok(7u32.to_bytes().unwrap())
        );
        assert_eq!(
            instance.get_named_arg("missing"),
            Err(OdraError::ExecutionError(ExecutionError::MissingArg))
        );
    }

    #[test]
    fn a_successful_call_clears_the_error_of_a_failed_one() {
        let instance = OdraVm::new();
        let contract_address = setup_contract(&instance, TEST_ENTRY_POINT);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            instance.call_contract(
                contract_address,
                CallDef::new("aaa", false, RuntimeArgs::new())
            )
        }));
        assert!(instance.error().is_some());
        instance.call_contract(
            contract_address,
            CallDef::new(TEST_ENTRY_POINT, false, RuntimeArgs::new())
        );
        assert_eq!(instance.error(), None);
    }

    #[test]
    fn validators_are_listed_in_order() {
        let instance = OdraVm::new();
        let keys: Vec<_> = instance.state.borrow().validators.keys().cloned().collect();
        assert_eq!(keys.len(), 5);
        let listed: Vec<_> = (0..5).map(|n| instance.get_validator(n)).collect();
        assert_eq!(listed, keys);
    }

    #[test]
    fn the_unbonding_delay_is_the_period_undelegated_tokens_wait() {
        let instance = OdraVm::new();
        assert_eq!(
            instance.unbonding_delay(),
            instance.state.borrow().unbonding_period()
        );
    }

    #[test]
    fn a_message_is_signed_with_the_key_of_the_given_account() {
        let instance = OdraVm::new();
        let account = instance.get_account(1);
        let message = Bytes::from(b"hello".to_vec());
        let signature = instance.sign_message(&message, &account);
        let (signature, rest) = Signature::from_bytes(&signature).unwrap();
        assert!(rest.is_empty());
        let verify = |address: &Address| {
            odra_core::casper_types::crypto::verify(
                &message,
                &signature,
                &instance.public_key(address)
            )
        };
        assert!(verify(&account).is_ok());
        assert!(verify(&instance.get_account(0)).is_err());
    }

    /// The environment of a contract running at `contract`, called by the default account.
    fn contract_env_at(vm: &Rc<OdraVm>, contract: Address) -> Rc<RefCell<OdraVmContractEnv>> {
        push_address(vm, &contract);
        OdraVmContractEnv::new(vm.clone())
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn the_contract_env_hashes_with_blake2b_256() {
        let vm = OdraVm::new();
        let env = contract_env_at(&vm, utils::contract_address_from_u32(1));
        let env = env.borrow();
        assert_eq!(
            hex(&env.hash(b"")),
            "0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8"
        );
        assert_eq!(
            hex(&env.hash(b"abc")),
            "bddd813c634239723171ef3fee98579b94964e3bb1cb3e427262c8c068d52319"
        );
    }

    #[test]
    fn a_contract_delegates_on_its_own_behalf() {
        // given a contract holding tokens, called by an account
        let (vm, env) = setup_env();
        let account = env.caller();
        let contract = env
            .new_contract("Staker", RuntimeArgs::new(), no_entry_points())
            .unwrap();
        let min = U512::from(odra_core::consts::DEFAULT_MINIMUM_DELEGATION_AMOUNT);
        vm.checked_transfer_tokens(&account, &contract, &(min * 3))
            .unwrap();
        let validator = vm.get_validator(0);
        let contract_env = contract_env_at(&vm, contract);
        let contract_env = contract_env.borrow();

        // when it delegates and undelegates part of it
        contract_env.delegate(validator.clone(), min * 2);
        contract_env.undelegate(validator.clone(), min);

        // then the delegation is the contract's, not its caller's
        assert_eq!(contract_env.delegated_amount(validator.clone()), min);
        assert_eq!(vm.delegated_amount(contract, validator.clone()), min);
        assert_eq!(
            vm.delegated_amount(account, validator.clone()),
            U512::zero()
        );
        assert_eq!(vm.balance_of(&contract), min);
        let info = contract_env.get_validator_info(validator.clone()).unwrap();
        let expected = vm.state.borrow().validators[&validator].clone();
        assert_eq!(info.staked_amount, expected.staked_amount);
        assert_eq!(
            info.minimum_delegation_amount,
            expected.minimum_delegation_amount
        );
    }

    #[test]
    fn the_contract_env_reads_its_own_balance_args_and_named_values() {
        let vm = OdraVm::new();
        let contract = utils::contract_address_from_u32(1);
        vm.register_contract(contract, "Contract", no_entry_points());
        vm.checked_transfer_tokens(&vm.get_account(0), &contract, &U512::from(10))
            .unwrap();
        let mut args = RuntimeArgs::new();
        args.insert("present", 7u32).unwrap();
        let element = CallstackElement::new_contract_call(
            String::from("Contract"),
            contract,
            CallDef::new(TEST_ENTRY_POINT, false, args)
        );
        vm.state.borrow_mut().push_callstack_element(element);
        let env = OdraVmContractEnv::new(vm.clone());
        let env = env.borrow();

        assert_eq!(env.self_balance(), U512::from(10));
        assert_eq!(env.attached_value(), U512::zero());
        let seven = Bytes::from(7u32.to_bytes().unwrap());
        assert_eq!(env.get_opt_named_arg_bytes("present"), Some(seven.clone()));
        assert_eq!(env.get_opt_named_arg_bytes("missing"), None);
        assert_eq!(env.get_named_arg_bytes("present"), Ok(seven));
        assert_eq!(
            env.get_named_arg_bytes("missing"),
            Err(OdraError::ExecutionError(ExecutionError::MissingArg))
        );

        env.set_named_value("n", CLValue::from_t(5u8).unwrap());
        assert_eq!(env.get_named_value("n"), Some(serialize(&5u8)));
        assert_eq!(env.get_value(b"n"), None);
    }

    #[test]
    fn the_contract_env_verifies_signatures_against_the_key() {
        let vm = OdraVm::new();
        let signer = vm.get_account(1);
        let message = Bytes::from(b"hello".to_vec());
        let signature = vm.sign_message(&message, &signer);
        let (signature, _) = Signature::from_bytes(&signature).unwrap();
        let env = contract_env_at(&vm, utils::contract_address_from_u32(1));
        let env = env.borrow();
        assert!(env.verify_signature(&message, &signature, &vm.public_key(&signer)));
        let other = vm.public_key(&vm.get_account(0));
        assert!(!env.verify_signature(&message, &signature, &other));
    }

    #[test]
    fn the_contract_env_gives_fresh_random_bytes() {
        let vm = OdraVm::new();
        let env = contract_env_at(&vm, utils::contract_address_from_u32(1));
        let env = env.borrow();
        assert_ne!(env.pseudorandom_bytes(), env.pseudorandom_bytes());
    }

    #[test]
    fn the_host_reads_the_caller_and_transfers_from_it() {
        let vm = OdraVm::new();
        let host = OdraVmHost::new(vm.clone());
        let from = vm.get_account(3);
        let to = vm.get_account(4);
        host.set_caller(from);
        assert_eq!(host.caller(), from);
        let (from_balance, to_balance) = (vm.balance_of(&from), vm.balance_of(&to));
        assert_eq!(host.transfer(to, U512::from(10)), Ok(()));
        assert_eq!(vm.balance_of(&from), from_balance - 10);
        assert_eq!(vm.balance_of(&to), to_balance + 10);
    }

    #[test]
    fn the_host_knows_the_contracts_and_takes_the_children() {
        let (vm, env) = setup_env();
        let host = OdraVmHost::new(vm.clone());
        let factory = deploy_kids_factory(&env);
        assert!(host.has_contract(&factory));
        assert!(!host.has_contract(&utils::contract_address_from_u32(99)));
        let call_def = CallDef::new("new_child", true, RuntimeArgs::new());
        let child = Address::from_bytes(&vm.call_contract(factory, call_def))
            .unwrap()
            .0;
        assert_eq!(host.take_child_contracts(), vec![child]);
    }

    #[test]
    fn the_host_runs_auctions_with_the_vm_delays() {
        let vm = OdraVm::new();
        let host = OdraVmHost::new(vm.clone());
        assert_eq!(host.auction_delay(), vm.auction_delay());
        assert_eq!(host.unbonding_delay(), vm.unbonding_delay());

        let validator = host.get_validator(0);
        let delegator = vm.get_account(0);
        let min = U512::from(odra_core::consts::DEFAULT_MINIMUM_DELEGATION_AMOUNT);
        vm.delegate(validator.clone(), delegator, min);
        host.advance_with_auctions(vm.auction_delay());
        assert!(host.delegated_amount(delegator, validator.clone()) > min);
        assert_eq!(host.block_time(), vm.auction_delay());

        host.remove_validator(0);
        assert!(vm.state.borrow().removed_validators.contains(&validator));
        assert_eq!(host.delegated_amount(delegator, validator), U512::zero());
    }

    #[test]
    fn init_and_upgrade_run_once_when_deploying_and_upgrading() {
        // given a contract deployed with an `init`
        let (_vm, env) = setup_env();
        let account = env.caller();
        let address = env.new_contract("Kid", RuntimeArgs::new(), kid()).unwrap();
        assert_eq!(kid_log(), [(String::from("init"), account)]);
        assert_eq!(
            call(&env, address, "init"),
            Err(OdraError::VmError(VmError::InvalidContext))
        );

        // when it is upgraded to a version with an upgrader
        env.upgrade_contract("Kid", address, RuntimeArgs::new(), kid())
            .unwrap();

        // then the upgrader ran once and init is still closed
        assert_eq!(kid_log(), [(String::from("upgrade"), account)]);
        assert!(call(&env, address, "init").is_err());
        assert_eq!(call(&env, address, "ping"), Ok(Bytes::new()));
    }

    #[test]
    fn a_reverted_upgrade_keeps_the_old_code() {
        let (vm, env) = setup_env();
        let address = env
            .new_contract("Old", RuntimeArgs::new(), no_entry_points())
            .unwrap();
        let failing = EntryPointsCaller::new(
            vec![EntryPoint::new(String::from("upgrade"), vec![])],
            |_, _| Err(OdraError::user(3, "No"))
        );
        let result = env.upgrade_contract("New", address, RuntimeArgs::new(), failing);
        assert_eq!(result, Err(OdraError::user(3, "No")));
        let register = vm.contract_register.borrow();
        assert_eq!(register.get(&address).map(|c| c.name()), Some("Old"));
    }

    #[test]
    fn the_stack_record_names_the_called_contract() {
        let instance = OdraVm::new();
        let address = instance.new_contract("Named", RuntimeArgs::new(), test_caller("abc"));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            instance.call_contract(address, CallDef::new("nope", false, RuntimeArgs::new()))
        }));
        let record = instance.read_stack_record();
        assert!(record.contains("\"Named\""), "{record}");
    }

    #[test]
    fn validator_info_is_the_given_validator_s() {
        let instance = OdraVm::new();
        let first = instance.get_validator(0);
        let second = instance.get_validator(1);
        let min = U512::from(odra_core::consts::DEFAULT_MINIMUM_DELEGATION_AMOUNT);
        instance.delegate(second.clone(), instance.get_account(0), min);
        let staked = |v| instance.get_validator_info(v).unwrap().staked_amount;
        assert_eq!(staked(second), staked(first) + min);
    }

    #[test]
    fn a_revert_after_a_finished_call_keeps_what_the_call_did() {
        // given a call that wrote a value and finished
        let (vm, env) = setup_env();
        let address = env
            .new_contract("Store", RuntimeArgs::new(), store_contract())
            .unwrap();
        assert_eq!(call(&env, address, "store"), Ok(Bytes::new()));

        // when the VM reverts outside any call
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            vm.revert(OdraError::user(1, "late"))
        }));

        // then the finished call is not undone
        assert_eq!(
            vm.get_storage_value(&address, b"stored"),
            Some(serialize(&1u8))
        );
    }

    #[test]
    fn a_revert_after_a_nested_call_undoes_the_whole_call() {
        // given a contract that writes, calls itself successfully, then reverts
        let (vm, env) = setup_env();
        let address = env
            .new_contract("Store", RuntimeArgs::new(), store_contract())
            .unwrap();

        // when it is called
        let result = call(&env, address, "store_nested_and_revert");

        // then everything the call wrote is gone, the nested call's write too
        assert_eq!(result, Err(OdraError::user(2, "after nested")));
        assert_eq!(vm.get_storage_value(&address, b"stored"), None);
        assert_eq!(vm.get_storage_value(&address, b"nested"), None);
    }

    #[test]
    fn a_contract_reads_its_named_values_and_dictionaries() {
        let (vm, env) = setup_env();
        let address = env
            .new_contract("Store", RuntimeArgs::new(), store_contract())
            .unwrap();
        call(&env, address, "named_and_dict").unwrap();
        let host = OdraVmHost::new(vm.clone());
        assert_eq!(
            host.get_named_value(&address, "label"),
            Some(serialize(&3u8))
        );
        assert_eq!(host.get_storage_value(&address, b"label"), None);
        // the dictionary written and removed in the call is gone, the other one is kept
        assert_eq!(host.get_dictionary_value(&address, "gone", b"k"), None);
        assert_eq!(
            host.get_dictionary_value(&address, "kept", b"k"),
            Some(serialize(&4u8))
        );
    }

    #[test]
    fn the_host_reads_balances_events_and_restores_snapshots() {
        let (vm, env) = setup_env();
        let host = OdraVmHost::new(vm.clone());
        let address = env
            .new_contract("Store", RuntimeArgs::new(), store_contract())
            .unwrap();
        let account = vm.get_account(2);
        assert_eq!(host.balance_of(&account), vm.balance_of(&account));
        assert!(!host.balance_of(&account).is_zero());

        call(&env, address, "store").unwrap();
        assert_eq!(
            host.get_storage_value(&address, b"stored"),
            Some(serialize(&1u8))
        );

        host.take_snapshot();
        call(&env, address, "emit").unwrap();
        assert_eq!(host.get_events_count(&address), Ok(1));
        assert_eq!(host.get_native_events_count(&address), Ok(2));
        assert_eq!(host.get_event(&address, 0), Ok(Bytes::from(vec![1])));
        assert_eq!(host.get_native_event(&address, 1), Ok(Bytes::from(vec![3])));
        host.restore_snapshot();
        assert!(host.get_events_count(&address).is_err());
        assert!(host.get_native_events_count(&address).is_err());
    }

    #[test]
    fn a_contract_sees_the_block_time() {
        let vm = OdraVm::new();
        vm.advance_block_time_by(1234);
        let env = contract_env_at(&vm, utils::contract_address_from_u32(1));
        assert_eq!(env.borrow().get_block_time(), 1234);
    }

    #[test]
    fn a_child_gets_an_access_uref_of_its_own_address() {
        let (vm, env) = setup_env();
        let factory = deploy_kids_factory(&env);
        let call_def = CallDef::new("new_child_with_uref", true, RuntimeArgs::new());
        let bytes = vm.call_contract(factory, call_def);
        let (child, uref) = <(Address, URef)>::from_bytes(&bytes).unwrap().0;
        assert_eq!(uref.addr(), child.value());
        assert_eq!(uref.access_rights(), AccessRights::READ_ADD_WRITE);
    }

    #[test]
    fn a_contract_calls_another_and_pays_it() {
        // given two contracts, the first holding tokens
        let (vm, env) = setup_env();
        let payer = env
            .new_contract("Store", RuntimeArgs::new(), store_contract())
            .unwrap();
        let other = env
            .new_contract("Store", RuntimeArgs::new(), store_contract())
            .unwrap();
        vm.checked_transfer_tokens(&env.caller(), &payer, &U512::from(50))
            .unwrap();
        OTHER.with(|cell| cell.set(Some(other)));

        // when the first calls the second and pays it
        call(&env, payer, "call_other_and_pay").unwrap();

        // then the second one stored its value and holds the tokens
        assert_eq!(
            vm.get_storage_value(&other, b"stored"),
            Some(serialize(&1u8))
        );
        assert_eq!(vm.get_storage_value(&payer, b"stored"), None);
        assert_eq!(vm.balance_of(&other), U512::from(20));
        assert_eq!(vm.balance_of(&payer), U512::from(30));
    }

    #[test]
    fn a_zero_transfer_succeeds_and_moves_nothing() {
        let instance = OdraVm::new();
        let (from, to) = (instance.get_account(0), instance.get_account(1));
        let before = (instance.balance_of(&from), instance.balance_of(&to));
        assert_eq!(
            instance.checked_transfer_tokens(&from, &to, &U512::zero()),
            Ok(())
        );
        assert_eq!(
            (instance.balance_of(&from), instance.balance_of(&to)),
            before
        );
    }

    #[test]
    fn the_contract_env_sees_the_call_stack_and_the_attached_value() {
        let instance = OdraVm::new();
        let account = instance.get_account(0);
        let contract = utils::contract_address_from_u32(1);
        let call_def =
            CallDef::new(TEST_ENTRY_POINT, true, RuntimeArgs::new()).with_amount(U512::from(5));
        let element = CallstackElement::new_contract_call(String::from("C"), contract, call_def);
        instance.state.borrow_mut().push_callstack_element(element);
        let env = OdraVmContractEnv::new(instance.clone());
        let env = env.borrow();
        assert_eq!(env.call_stack(), vec![account, contract]);
        assert_eq!(env.attached_value(), U512::from(5));
    }

    #[test]
    fn the_host_reads_accounts_and_their_keys() {
        let vm = OdraVm::new();
        let host = OdraVmHost::new(vm.clone());
        for n in [0, 1, 19] {
            let account = vm.get_account(n);
            assert_eq!(host.get_account(n), account);
            assert_eq!(host.public_key(&account), vm.public_key(&account));
        }
        assert_ne!(
            host.public_key(&vm.get_account(1)),
            host.public_key(&vm.get_account(0))
        );
    }

    /// A contract that writes `stored`, emits events, or calls itself, see the entry points. It
    /// works through the VM's own [OdraVmContractEnv], the layer under `ContractEnv`.
    fn store_contract() -> EntryPointsCaller {
        let entry_points = [
            "store",
            "nested",
            "store_nested_and_revert",
            "named_and_dict",
            "emit",
            "call_other_and_pay"
        ]
        .map(|name| EntryPoint::new(String::from(name), vec![]))
        .to_vec();
        EntryPointsCaller::new(entry_points, |_, call_def| {
            let vm = VM.with(|cell| cell.borrow().clone().unwrap());
            let env = OdraVmContractEnv::new(vm);
            let env = env.borrow();
            let value = |v: u8| CLValue::from_t(v).unwrap();
            match call_def.entry_point() {
                "store" => env.set_value(b"stored", serialize(&1u8)),
                "nested" => env.set_value(b"nested", serialize(&1u8)),
                "store_nested_and_revert" => {
                    env.set_value(b"stored", serialize(&1u8));
                    let nested = CallDef::new("nested", true, RuntimeArgs::new());
                    env.call_contract(env.self_address(), nested);
                    return Err(OdraError::user(2, "after nested"));
                }
                "named_and_dict" => {
                    env.set_named_value("label", value(3));
                    env.set_dictionary_value("gone", b"k", value(1));
                    env.set_dictionary_value("kept", b"k", value(4));
                    env.remove_dictionary("gone");
                    assert_eq!(env.get_dictionary_value("gone", b"k"), None);
                }
                "call_other_and_pay" => {
                    let other = OTHER.with(|cell| cell.get()).unwrap();
                    env.call_contract(other, CallDef::new("store", true, RuntimeArgs::new()));
                    env.transfer_tokens(&other, &U512::from(20));
                }
                "emit" => {
                    env.emit_event(&Bytes::from(vec![1]));
                    env.emit_native_event(&Bytes::from(vec![2]));
                    env.emit_native_event(&Bytes::from(vec![3]));
                }
                _ => {}
            }
            Ok(Bytes::new())
        })
    }

    thread_local! {
        static VM: RefCell<Option<Rc<OdraVm>>> = const { RefCell::new(None) };
        /// The contract `call_other_and_pay` of [store_contract] calls.
        static OTHER: std::cell::Cell<Option<Address>> = const { std::cell::Cell::new(None) };
        /// The entry points called on a [kid], with the caller each one saw.
        static KID_LOG: RefCell<Vec<(String, Address)>> = const { RefCell::new(Vec::new()) };
    }

    /// Takes the calls logged by [kid] so far.
    fn kid_log() -> Vec<(String, Address)> {
        KID_LOG.with(|log| log.take())
    }

    /// A factory whose `new_child` deploys a [kid] named `Kid` and `upgrade_child` upgrades it.
    fn kids_factory() -> EntryPointsCaller {
        let entry_points = vec![
            EntryPoint::new(String::from("new_child"), vec![]),
            EntryPoint::new(String::from("new_child_with_uref"), vec![]),
            EntryPoint::new(String::from("upgrade_child"), vec![]),
        ];
        EntryPointsCaller::new(entry_points, |env, call_def| {
            if call_def.entry_point() == "new_child" {
                let (address, _) = env.new_child_contract("Kid", RuntimeArgs::new(), kid)?;
                Ok(serialize(&address))
            } else if call_def.entry_point() == "new_child_with_uref" {
                let child = env.new_child_contract("Kid", RuntimeArgs::new(), kid)?;
                Ok(serialize(&child))
            } else {
                let address = env.upgrade_child_contract("Kid", RuntimeArgs::new(), kid)?;
                Ok(serialize(&address))
            }
        })
    }

    /// A child with `init`, `upgrade` and `ping`, each logged with its caller in [KID_LOG].
    fn kid() -> EntryPointsCaller {
        let entry_points = ["init", "upgrade", "ping"]
            .map(|name| EntryPoint::new(String::from(name), vec![]))
            .to_vec();
        EntryPointsCaller::new(entry_points, |env, call_def| {
            let entry = (call_def.entry_point().to_string(), env.caller());
            KID_LOG.with(|log| log.borrow_mut().push(entry));
            Ok(Bytes::new())
        })
    }

    fn deploy_kids_factory(env: &HostEnv) -> Address {
        let factory = env
            .new_contract("Factory", RuntimeArgs::new(), kids_factory())
            .unwrap();
        kid_log();
        factory
    }

    fn call(env: &HostEnv, address: Address, entry_point: &str) -> OdraResult<Bytes> {
        let call_def = CallDef::new(entry_point, true, RuntimeArgs::new());
        env.raw_call_contract(address, call_def, false)
    }

    fn new_kid(env: &HostEnv, factory: Address) -> Address {
        let bytes = call(env, factory, "new_child").unwrap();
        Address::from_bytes(&bytes).unwrap().0
    }

    fn upgrade_kid(env: &HostEnv, factory: Address) -> OdraResult<Option<Address>> {
        let bytes = call(env, factory, "upgrade_child")?;
        Ok(Option::<Address>::from_bytes(&bytes).unwrap().0)
    }

    fn setup_env() -> (Rc<OdraVm>, HostEnv) {
        let vm = OdraVm::new();
        let env = HostEnv::new(OdraVmHost::new(vm.clone()));
        // Lets the entry points below reach the VM.
        VM.with(|cell| *cell.borrow_mut() = Some(vm.clone()));
        (vm, env)
    }

    /// A contract without entry points.
    fn no_entry_points() -> EntryPointsCaller {
        EntryPointsCaller::new(vec![], |_, _| Ok(Bytes::new()))
    }

    /// A factory whose `new_contract` deploys a child with a reverting `init`.
    fn test_factory() -> EntryPointsCaller {
        let entry_point = EntryPoint::new(String::from("new_contract"), vec![]);
        EntryPointsCaller::new(vec![entry_point], |env, _| {
            env.new_child_contract("Child", RuntimeArgs::new(), reverting_factory)?;
            Ok(Bytes::new())
        })
    }

    /// A factory with an `init` that emits events and reverts.
    fn reverting_factory() -> EntryPointsCaller {
        let entry_points = vec![
            EntryPoint::new(String::from("init"), vec![]),
            EntryPoint::new(String::from("new_contract"), vec![]),
        ];
        EntryPointsCaller::new(entry_points, |_, _| {
            VM.with(|cell| {
                let vm = cell.borrow();
                let vm = vm.as_ref().unwrap();
                vm.emit_event(&Bytes::from(vec![1]));
                vm.emit_native_event(&Bytes::from(vec![2]));
            });
            Err(OdraError::user(1, "Init"))
        })
    }

    fn push_address(vm: &OdraVm, address: &Address) {
        let element = CallstackElement::new_account(*address);
        vm.state.borrow_mut().push_callstack_element(element);
    }

    fn test_call_result() -> Bytes {
        vec![1, 1, 0, 0].into()
    }

    fn setup_contract(instance: &OdraVm, entry_point_name: &str) -> Address {
        let caller = test_caller(entry_point_name);
        instance.new_contract("contract", RuntimeArgs::new(), caller)
    }

    fn test_caller(entry_point_name: &str) -> EntryPointsCaller {
        let entry_point = EntryPoint::new_payable(String::from(entry_point_name), vec![]);
        EntryPointsCaller::new(vec![entry_point], |_, _| Ok(test_call_result()))
    }
}
