//! An in-memory [ContractContext] for the unit tests of the storage primitives and of
//! [ContractEnv]: values, named values and dictionaries live in maps, a revert panics with
//! the error's `Debug` output, and the key hash is blake2b, as on Casper and in OdraVM.
use crate::call_def::CallDef;
use crate::casper_types::bytesrepr::Bytes;
use crate::casper_types::{CLValue, Digest, PublicKey, Signature, U512};
use crate::consts::RANDOM_BYTES_COUNT;
use crate::prelude::*;
use crate::validator::ValidatorInfo;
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
    pub random_seed: [u8; RANDOM_BYTES_COUNT]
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

    fn init_dictionary(&self, _dictionary_name: &str) {}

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

    fn call_contract(&self, _address: Address, _call_def: CallDef) -> Bytes {
        unimplemented!()
    }

    fn get_block_time(&self) -> u64 {
        self.block_time
    }

    fn attached_value(&self) -> U512 {
        unimplemented!()
    }

    fn self_balance(&self) -> U512 {
        unimplemented!()
    }

    fn emit_event(&self, event: &Bytes) {
        self.events.borrow_mut().push(event.clone());
    }

    fn emit_native_event(&self, _event: &Bytes) {
        unimplemented!()
    }

    fn transfer_tokens(&self, _to: &Address, _amount: &U512) {
        unimplemented!()
    }

    fn revert(&self, error: OdraError) -> ! {
        panic!("{error:?}")
    }

    fn get_named_arg_bytes(&self, _name: &str) -> OdraResult<Bytes> {
        unimplemented!()
    }

    fn get_opt_named_arg_bytes(&self, _name: &str) -> Option<Bytes> {
        unimplemented!()
    }

    fn handle_attached_value(&self) {
        unimplemented!()
    }

    fn clear_attached_value(&self) {
        unimplemented!()
    }

    fn hash(&self, bytes: &[u8]) -> [u8; 32] {
        Digest::hash(bytes).value()
    }

    fn delegate(&self, _validator: PublicKey, _amount: U512) {
        unimplemented!()
    }

    fn undelegate(&self, _validator: PublicKey, _amount: U512) {
        unimplemented!()
    }

    fn delegated_amount(&self, _validator: PublicKey) -> U512 {
        unimplemented!()
    }

    fn get_validator_info(&self, _validator: PublicKey) -> Option<ValidatorInfo> {
        unimplemented!()
    }

    fn pseudorandom_bytes(&self) -> [u8; RANDOM_BYTES_COUNT] {
        self.random_seed
    }

    fn verify_signature(
        &self,
        _message: &[u8],
        _signature: &Signature,
        _public_key: &PublicKey
    ) -> bool {
        unimplemented!()
    }
}
