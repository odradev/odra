//! An in-memory [ContractContext] for the unit tests of the storage primitives and of
//! [ContractEnv]: values, named values and dictionaries live in maps, a revert panics with
//! the error's `Debug` output, and the key hash is blake2b, as on Casper and in OdraVM. And
//! [FakeHost], a host backend that records what a [HostEnv](crate::host::HostEnv) asks of it.
use crate::call_def::CallDef;
use crate::casper_types::bytesrepr::Bytes;
use crate::casper_types::{
    AccessRights, CLValue, Digest, PublicKey, RuntimeArgs, Signature, URef, U512
};
use crate::consts::RANDOM_BYTES_COUNT;
use crate::entry_point_callback::EntryPointsCaller;
use crate::prelude::*;
use crate::validator::ValidatorInfo;
use crate::EventError;
use crate::{ContractContext, ContractEnv};
use std::collections::BTreeMap;

/// A [ContractContext] that keeps its state in memory.
#[derive(Default)]
pub(crate) struct MemoryContext {
    /// Values written with `set_value`, by key.
    pub values: RefCell<BTreeMap<Vec<u8>, Bytes>>,
    /// Named values, as the bytes of their `CLValue`.
    pub named: RefCell<BTreeMap<String, Bytes>>,
    /// Dictionary entries, by dictionary name and key.
    pub dictionaries: RefCell<BTreeMap<(String, Vec<u8>), Bytes>>,
    /// Emitted events, in order.
    pub events: RefCell<Vec<Bytes>>,
    /// The call stack, the current contract last.
    pub call_stack: Vec<Address>,
    /// The block time in milliseconds.
    pub block_time: u64,
    /// What `pseudorandom_bytes` returns.
    pub random_seed: [u8; RANDOM_BYTES_COUNT],
    /// The named args of the call.
    pub named_args: BTreeMap<String, Bytes>,
    /// Emitted native events, in order.
    pub native_events: RefCell<Vec<Bytes>>,
    /// The children deployed, with their init args.
    pub children: RefCell<Vec<(String, RuntimeArgs)>>,
    /// The children upgraded, with their upgrade args.
    pub upgraded: RefCell<Vec<(String, RuntimeArgs)>>,
    /// The address of each child by name; a child not in here is unknown to an upgrade.
    pub child_addresses: BTreeMap<String, Address>,
    /// `handle_attached_value` and `clear_attached_value` calls, in order.
    pub attached_value_calls: RefCell<Vec<&'static str>>,
    /// `delegate` and `undelegate` calls with their amounts, in order.
    pub delegations: RefCell<Vec<(&'static str, U512)>>,
    /// The calls that only pass a value on to the backend, as text.
    pub log: RefCell<Vec<String>>
}

/// A fresh [ContractEnv] on an empty [MemoryContext], and the context to inspect it.
pub(crate) fn memory_env() -> (Rc<ContractEnv>, Rc<RefCell<MemoryContext>>) {
    with_context(MemoryContext::default())
}

/// A [ContractEnv] on the given context, and the context to inspect it.
pub(crate) fn with_context(ctx: MemoryContext) -> (Rc<ContractEnv>, Rc<RefCell<MemoryContext>>) {
    let ctx = Rc::new(RefCell::new(ctx));
    let env = ContractEnv::new(ctx.clone());
    (Rc::new(env), ctx)
}

/// The storage key the backends see for a key preimage: the blake2b hash, hex encoded.
pub(crate) fn key_of(preimage: &[u8]) -> Vec<u8> {
    let hash = Digest::hash(preimage).value();
    let mut key = [0u8; 64];
    crate::utils::hex_to_slice(&hash, &mut key);
    key.to_vec()
}

impl ContractContext for MemoryContext {
    fn get_value(&self, key: &[u8]) -> Option<Bytes> {
        self.values.borrow().get(key).cloned()
    }

    fn set_value(&self, key: &[u8], value: Bytes) {
        self.values.borrow_mut().insert(key.to_vec(), value);
    }

    fn get_named_value(&self, name: &str) -> Option<Bytes> {
        self.named.borrow().get(name).cloned()
    }

    fn set_named_value(&self, name: &str, value: CLValue) {
        let bytes = Bytes::from(value.inner_bytes().clone());
        self.named.borrow_mut().insert(name.to_string(), bytes);
    }

    fn get_dictionary_value(&self, dictionary_name: &str, key: &[u8]) -> Option<Bytes> {
        self.dictionaries
            .borrow()
            .get(&(dictionary_name.to_string(), key.to_vec()))
            .cloned()
    }

    fn set_dictionary_value(&self, dictionary_name: &str, key: &[u8], value: CLValue) {
        let bytes = Bytes::from(value.inner_bytes().clone());
        self.dictionaries
            .borrow_mut()
            .insert((dictionary_name.to_string(), key.to_vec()), bytes);
    }

    fn remove_dictionary(&self, dictionary_name: &str) {
        self.dictionaries
            .borrow_mut()
            .retain(|(name, _), _| name != dictionary_name);
    }

    fn init_dictionary(&self, dictionary_name: &str) {
        self.log
            .borrow_mut()
            .push(format!("init_dictionary {dictionary_name}"));
    }

    fn caller(&self) -> Address {
        let len = self.call_stack.len();
        self.call_stack[len - 2]
    }

    fn call_stack(&self) -> Vec<Address> {
        self.call_stack.clone()
    }

    fn self_address(&self) -> Address {
        *self.call_stack.last().unwrap()
    }

    fn call_contract(&self, address: Address, call_def: CallDef) -> Bytes {
        self.log.borrow_mut().push(format!(
            "call {} {}",
            address.value()[0],
            call_def.entry_point()
        ));
        Bytes::from(u32::from(address.value()[0]).to_le_bytes().to_vec())
    }

    fn get_block_time(&self) -> u64 {
        self.block_time
    }

    fn attached_value(&self) -> U512 {
        U512::from(3)
    }

    fn self_balance(&self) -> U512 {
        U512::from(4)
    }

    fn emit_event(&self, event: &Bytes) {
        self.events.borrow_mut().push(event.clone());
    }

    fn emit_native_event(&self, event: &Bytes) {
        self.native_events.borrow_mut().push(event.clone());
    }

    fn transfer_tokens(&self, to: &Address, amount: &U512) {
        self.log
            .borrow_mut()
            .push(format!("transfer {} to {}", amount, to.value()[0]));
    }

    fn debug(&self, message: &str) {
        self.log.borrow_mut().push(format!("debug {message}"));
    }

    fn revert(&self, error: OdraError) -> ! {
        panic!("{error:?}")
    }

    fn get_named_arg_bytes(&self, name: &str) -> OdraResult<Bytes> {
        self.get_opt_named_arg_bytes(name)
            .ok_or(ExecutionError::MissingArg.into())
    }

    fn get_opt_named_arg_bytes(&self, name: &str) -> Option<Bytes> {
        self.named_args.get(name).cloned()
    }

    fn handle_attached_value(&self) {
        self.attached_value_calls.borrow_mut().push("handle");
    }

    fn clear_attached_value(&self) {
        self.attached_value_calls.borrow_mut().push("clear");
    }

    fn hash(&self, bytes: &[u8]) -> [u8; 32] {
        Digest::hash(bytes).value()
    }

    fn delegate(&self, _validator: PublicKey, amount: U512) {
        self.delegations.borrow_mut().push(("delegate", amount));
    }

    fn undelegate(&self, _validator: PublicKey, amount: U512) {
        self.delegations.borrow_mut().push(("undelegate", amount));
    }

    fn delegated_amount(&self, validator: PublicKey) -> U512 {
        U512::from(validator.to_account_hash().value()[0])
    }

    fn get_validator_info(&self, validator: PublicKey) -> Option<ValidatorInfo> {
        let staked = U512::from(validator.to_account_hash().value()[0]);
        Some(ValidatorInfo::new(staked, 7))
    }

    fn pseudorandom_bytes(&self) -> [u8; RANDOM_BYTES_COUNT] {
        self.random_seed
    }

    fn verify_signature(
        &self,
        message: &[u8],
        signature: &Signature,
        public_key: &PublicKey
    ) -> bool {
        casper_types::crypto::verify(message, signature, public_key).is_ok()
    }

    fn new_child_contract(
        &self,
        name: &str,
        init_args: RuntimeArgs,
        _entry_points_caller: crate::entry_point_callback::EntryPointsCallerFn
    ) -> OdraResult<(Address, URef)> {
        self.children
            .borrow_mut()
            .push((name.to_string(), init_args));
        let address = self
            .child_addresses
            .get(name)
            .copied()
            .unwrap_or(contract(9));
        Ok((address, URef::new([1; 32], AccessRights::READ)))
    }

    fn upgrade_child_contract(
        &self,
        name: &str,
        upgrade_args: RuntimeArgs,
        _entry_points_caller: crate::entry_point_callback::EntryPointsCallerFn
    ) -> OdraResult<Option<Address>> {
        self.upgraded
            .borrow_mut()
            .push((name.to_string(), upgrade_args));
        Ok(self.child_addresses.get(name).copied())
    }
}

/// A [HostContext](crate::host::HostContext) that records what the [HostEnv](crate::host::HostEnv)
/// asks of it. Contracts are addresses only: a call or a deploy emits the `pending_events` and
/// deploys the `pending_children`, and returns `call_result` (or empty bytes).
#[derive(Default)]
pub(crate) struct FakeHost {
    /// The caller, or account [9; 32].
    pub caller: RefCell<Option<Address>>,
    /// The block time in milliseconds.
    pub block_time: RefCell<u64>,
    /// Events by contract.
    pub events: RefCell<BTreeMap<Address, Vec<Bytes>>>,
    /// Native events by contract.
    pub native_events: RefCell<BTreeMap<Address, Vec<Bytes>>>,
    /// Emitted (event, native event) by the next call or deploy.
    pub pending_events: RefCell<Vec<(Address, Bytes, bool)>>,
    /// Deployed by the next call, reported by `take_child_contracts`.
    pub pending_children: RefCell<Vec<Address>>,
    /// Children deployed and not taken yet.
    pub children: RefCell<Vec<Address>>,
    /// What the next calls return; `Ok(empty)` when `None`.
    pub call_result: RefCell<Option<OdraResult<Bytes>>>,
    /// Every call: address, entry point, attached amount, use_proxy.
    pub calls: RefCell<Vec<(Address, String, U512, bool)>>,
    /// Every deploy and upgrade: name and the entry points it was given.
    pub installs: RefCell<Vec<(String, Vec<String>)>>,
    /// The init or upgrade args of every deploy and upgrade.
    pub install_args: RefCell<Vec<RuntimeArgs>>,
    /// Every registration: address and name.
    pub registered: RefCell<Vec<(Address, String)>>,
    /// What `has_contract` answers; `true` when `None`.
    pub has_contract: RefCell<Option<bool>>,
    /// The number of deploys so far, for the next address.
    pub deployed: RefCell<u8>,
    /// Snapshots taken and restored.
    pub snapshots: RefCell<(u32, u32)>,
    /// The calls that only pass a value on to the backend, as text.
    pub log: RefCell<Vec<String>>
}

impl FakeHost {
    fn run_pending(&self) {
        for (address, event, native) in self.pending_events.borrow_mut().drain(..) {
            let events = if native {
                &self.native_events
            } else {
                &self.events
            };
            events.borrow_mut().entry(address).or_default().push(event);
        }
        let children: Vec<Address> = self.pending_children.borrow_mut().drain(..).collect();
        self.children.borrow_mut().extend(children);
    }

    fn entry_point_names(caller: &EntryPointsCaller) -> Vec<String> {
        caller
            .entry_points()
            .iter()
            .map(|ep| ep.name.clone())
            .collect()
    }
}

/// A contract address made of one repeated byte.
pub(crate) fn contract(n: u8) -> Address {
    Address::Contract(casper_types::contracts::ContractPackageHash::new([n; 32]))
}

/// An account address made of one repeated byte.
pub(crate) fn account(n: u8) -> Address {
    Address::Account(casper_types::account::AccountHash::new([n; 32]))
}

impl crate::host::HostContext for FakeHost {
    fn set_caller(&self, caller: Address) {
        *self.caller.borrow_mut() = Some(caller);
    }

    fn set_gas(&self, gas: u64) {
        self.log.borrow_mut().push(format!("set_gas {gas}"));
    }

    fn caller(&self) -> Address {
        self.caller.borrow().unwrap_or(account(9))
    }

    fn get_account(&self, index: usize) -> Address {
        account(index as u8)
    }

    fn get_validator(&self, index: usize) -> PublicKey {
        validator(index as u8)
    }

    fn remove_validator(&self, index: usize) {
        self.log
            .borrow_mut()
            .push(format!("remove_validator {index}"));
    }

    fn balance_of(&self, address: &Address) -> U512 {
        U512::from(address.value()[0])
    }

    fn advance_block_time(&self, time_diff: u64) {
        *self.block_time.borrow_mut() += time_diff;
    }

    fn advance_with_auctions(&self, time_diff: u64) {
        self.log
            .borrow_mut()
            .push(format!("advance_with_auctions {time_diff}"));
        *self.block_time.borrow_mut() += time_diff;
    }

    fn auction_delay(&self) -> u64 {
        11
    }

    fn unbonding_delay(&self) -> u64 {
        22
    }

    fn delegated_amount(&self, delegator: Address, validator: PublicKey) -> U512 {
        U512::from(delegator.value()[0]) + U512::from(validator.to_account_hash().value()[0])
    }

    fn block_time(&self) -> u64 {
        *self.block_time.borrow()
    }

    fn take_snapshot(&self) {
        self.snapshots.borrow_mut().0 += 1;
    }

    fn restore_snapshot(&self) {
        self.snapshots.borrow_mut().1 += 1;
    }

    fn get_event(&self, contract_address: &Address, index: u32) -> Result<Bytes, EventError> {
        self.events
            .borrow()
            .get(contract_address)
            .and_then(|events| events.get(index as usize).cloned())
            .ok_or(EventError::IndexOutOfBounds)
    }

    fn get_native_event(
        &self,
        contract_address: &Address,
        index: u32
    ) -> Result<Bytes, EventError> {
        self.native_events
            .borrow()
            .get(contract_address)
            .and_then(|events| events.get(index as usize).cloned())
            .ok_or(EventError::IndexOutOfBounds)
    }

    fn get_events_count(&self, contract_address: &Address) -> Result<u32, EventError> {
        let events = self.events.borrow();
        Ok(events.get(contract_address).map_or(0, |e| e.len() as u32))
    }

    fn get_native_events_count(&self, contract_address: &Address) -> Result<u32, EventError> {
        let events = self.native_events.borrow();
        Ok(events.get(contract_address).map_or(0, |e| e.len() as u32))
    }

    fn call_contract(
        &self,
        address: &Address,
        call_def: CallDef,
        use_proxy: bool
    ) -> OdraResult<Bytes> {
        self.calls.borrow_mut().push((
            *address,
            call_def.entry_point().to_string(),
            call_def.amount(),
            use_proxy
        ));
        self.run_pending();
        self.call_result
            .borrow()
            .clone()
            .unwrap_or(Ok(Bytes::new()))
    }

    fn new_contract(
        &self,
        name: &str,
        init_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> OdraResult<Address> {
        self.install_args.borrow_mut().push(init_args);
        self.installs.borrow_mut().push((
            name.to_string(),
            Self::entry_point_names(&entry_points_caller)
        ));
        *self.deployed.borrow_mut() += 1;
        let address = contract(*self.deployed.borrow());
        self.run_pending();
        Ok(address)
    }

    fn upgrade_contract(
        &self,
        name: &str,
        contract_to_upgrade: Address,
        upgrade_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> OdraResult<Address> {
        self.install_args.borrow_mut().push(upgrade_args);
        self.installs.borrow_mut().push((
            name.to_string(),
            Self::entry_point_names(&entry_points_caller)
        ));
        self.run_pending();
        Ok(contract_to_upgrade)
    }

    fn register_contract(
        &self,
        address: Address,
        contract_name: String,
        _entry_points_caller: EntryPointsCaller
    ) {
        self.registered.borrow_mut().push((address, contract_name));
    }

    fn has_contract(&self, _address: &Address) -> bool {
        self.has_contract.borrow().unwrap_or(true)
    }

    fn take_child_contracts(&self) -> Vec<Address> {
        self.children.borrow_mut().drain(..).collect()
    }

    fn contract_env(&self) -> ContractEnv {
        unimplemented!()
    }

    fn gas_report(&self) -> crate::GasReport {
        unimplemented!()
    }

    fn last_call_gas_cost(&self) -> u64 {
        7
    }

    fn sign_message(&self, message: &Bytes, address: &Address) -> Bytes {
        let mut signed = message.to_vec();
        signed.push(address.value()[0]);
        Bytes::from(signed)
    }

    fn public_key(&self, _address: &Address) -> PublicKey {
        unimplemented!()
    }

    fn transfer(&self, _to: Address, _amount: U512) -> OdraResult<()> {
        Ok(())
    }

    fn get_storage_value(&self, address: &Address, key: &[u8]) -> Option<Bytes> {
        let mut value = key.to_vec();
        value.push(address.value()[0]);
        Some(Bytes::from(value))
    }

    fn get_named_value(&self, address: &Address, name: &str) -> Option<Bytes> {
        let mut value = name.as_bytes().to_vec();
        value.push(address.value()[0]);
        Some(Bytes::from(value))
    }

    fn get_dictionary_value(
        &self,
        address: &Address,
        dictionary_name: &str,
        key: &[u8]
    ) -> Option<Bytes> {
        let mut value = dictionary_name.as_bytes().to_vec();
        value.extend_from_slice(key);
        value.push(address.value()[0]);
        Some(Bytes::from(value))
    }
}

/// The public key of a validator, from the repeated byte `n + 1`.
pub(crate) fn validator(n: u8) -> PublicKey {
    PublicKey::from(&casper_types::SecretKey::ed25519_from_bytes([n + 1; 32]).unwrap())
}

/// An event of the fake contracts.
#[derive(Debug, casper_event_standard::Event, PartialEq)]
pub(crate) struct Minted {
    pub amount: u32
}

/// Another event, with the same fields as [Minted].
#[derive(Debug, casper_event_standard::Event, PartialEq)]
pub(crate) struct Burned {
    pub amount: u32
}

/// The bytes of an event.
pub(crate) fn bytes_of<T: casper_types::bytesrepr::ToBytes>(event: &T) -> Bytes {
    Bytes::from(event.to_bytes().unwrap())
}
