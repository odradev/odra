use crate::call_def::CallDef;
use crate::casper_types::bytesrepr::Bytes;
use crate::casper_types::U512;
use crate::consts::RANDOM_BYTES_COUNT;
use crate::entry_point_callback::EntryPointsCallerFn;
use crate::factory::ChildCode;
use crate::prelude::*;
use crate::validator::ValidatorInfo;
use casper_types::{CLValue, PublicKey, RuntimeArgs, Signature, URef};

/// Trait representing the context of a smart contract.
#[cfg_attr(test, allow(unreachable_code))]
#[cfg_attr(test, mockall::automock)]
pub trait ContractContext {
    /// Retrieves from the storage the value associated with the given key.
    ///
    /// # Arguments
    ///
    /// * `key` - The key to retrieve the value for.
    ///
    /// # Returns
    ///
    /// An `Option` containing the value associated with the key, or `None` if the key is not found.
    fn get_value(&self, key: &[u8]) -> Option<Bytes>;

    /// Writes to the storage the value associated with the given key.
    ///
    /// # Arguments
    ///
    /// * `key` - The key to set the value for.
    /// * `value` - The value to be set.
    fn set_value(&self, key: &[u8], value: Bytes);

    /// Retrieves the value behind a named key.
    ///
    /// # Arguments
    ///  
    /// * `name` - The name of the key.
    fn get_named_value(&self, name: &str) -> Option<Bytes>;

    /// Sets the value behind a named key.
    ///
    /// # Arguments
    ///
    /// * `name` - The name of the key.
    /// * `value` - The value to set.
    fn set_named_value(&self, name: &str, value: CLValue);

    /// Retrieves the key value behind a named dictionary.
    ///
    /// # Arguments
    ///
    /// * `dictionary_name` - The name of the dictionary.
    /// * `key` - The key to retrieve the value for.
    fn get_dictionary_value(&self, dictionary_name: &str, key: &[u8]) -> Option<Bytes>;

    /// Sets the key value behind a named dictionary.
    ///
    /// # Arguments
    ///
    /// * `dictionary_name` - The name of the dictionary.
    /// * `key` - The key to set the value for.
    /// * `value` - The value to set.
    fn set_dictionary_value(&self, dictionary_name: &str, key: &[u8], value: CLValue);

    /// Removes the named key from the storage.
    ///
    /// # Arguments
    /// * `dictionary_name` - The name of the dictionary.
    fn remove_dictionary(&self, dictionary_name: &str);

    /// Initializes the empty dictionary with the given name.
    ///
    /// # Arguments
    /// * `dictionary_name` - The name of the dictionary to initialize.
    fn init_dictionary(&self, dictionary_name: &str);

    /// Retrieves the address of the caller.
    fn caller(&self) -> Address;

    /// Retrieves the whole call stack: the account that initiated the call first, the contract
    /// being executed last, and every contract in between in call order.
    ///
    /// The default knows only the immediate caller and the current contract; backends that see
    /// the whole stack override it.
    fn call_stack(&self) -> Vec<Address> {
        vec![self.caller(), self.self_address()]
    }

    /// Retrieves the address of the current contract.
    fn self_address(&self) -> Address;

    /// Calls another contract at the specified address with the given call definition.
    ///
    /// # Arguments
    ///
    /// * `address` - The address of the contract to call.
    /// * `call_def` - The call definition specifying the method and arguments to call.
    ///
    /// # Returns
    ///
    /// The result of the contract call as a byte array.
    fn call_contract(&self, address: Address, call_def: CallDef) -> Bytes;

    /// Retrieves the current block time in milliseconds.
    ///
    /// # Returns
    ///
    /// The current block time as a `u64` value.
    fn get_block_time(&self) -> u64;

    /// Retrieves the value attached to the call.
    ///
    /// # Returns
    ///
    /// The attached value as a `U512` value.
    fn attached_value(&self) -> U512;

    /// Retrieves the balance of the current contract.
    ///
    /// # Returns
    /// The balance of the current contract in U512
    fn self_balance(&self) -> U512;

    /// Emits an event with the specified event data.
    ///
    /// # Arguments
    ///
    /// * `event` - The event data to emit.
    fn emit_event(&self, event: &Bytes);

    /// Emits an event with the specified event data using native mechanism.
    ///
    /// # Arguments
    ///
    /// * `event` - The event data to emit.
    fn emit_native_event(&self, event: &Bytes);

    /// Prints a debug message on the host: always on OdraVM and livenet, inside wasm only when the
    /// contract is built with the `test-support` feature of `odra`.
    ///
    /// The default discards the message.
    fn debug(&self, _message: &str) {}

    /// Transfers tokens to the specified address.
    ///
    /// # Arguments
    ///
    /// * `to` - The address to transfer the tokens to.
    /// * `amount` - The amount of tokens to transfer.
    fn transfer_tokens(&self, to: &Address, amount: &U512);

    /// Reverts the contract execution with the specified error.
    ///
    /// # Arguments
    ///
    /// * `error` - The error to revert with.
    ///
    /// # Panics
    ///
    /// This function will panic and abort the contract execution.
    fn revert(&self, error: OdraError) -> !;

    /// Retrieves the value of the named argument as a byte array.
    ///
    /// # Arguments
    ///
    /// * `name` - The name of the argument.
    ///
    /// # Returns
    ///
    /// The value of the named argument as a byte array.
    fn get_named_arg_bytes(&self, name: &str) -> OdraResult<Bytes>;

    /// Similar to `get_named_arg_bytes`, but returns `None` if the named argument is not present.
    fn get_opt_named_arg_bytes(&self, name: &str) -> Option<Bytes>;

    /// Handles the value attached to the call. Sets the value in the contract context.
    fn handle_attached_value(&self);

    /// Clears the value attached to the call.
    fn clear_attached_value(&self);

    /// Computes the hash of the given byte array.
    ///
    /// # Arguments
    ///
    /// * `bytes` - The byte array to compute the hash for.
    ///
    /// # Returns
    ///
    /// The computed hash as a fixed-size byte array of length 32.
    fn hash(&self, bytes: &[u8]) -> [u8; 32];

    /// Delegate the amount of tokens to the validator
    ///
    /// # Arguments
    ///
    /// * `validator` - The validator to delegate the tokens to.
    /// * `amount` - The amount of tokens to delegate.
    fn delegate(&self, validator: PublicKey, amount: U512);

    /// Undelegate the amount of tokens from the validator
    ///
    /// # Arguments
    ///
    /// * `validator` - The validator to undelegate the tokens from.
    /// * `amount` - The amount of tokens to undelegate.
    fn undelegate(&self, validator: PublicKey, amount: U512);

    /// Gets the amount of tokens delegated to the validator
    ///
    /// # Arguments
    ///
    /// * `validator` - The validator to get the delegated amount from.
    ///
    /// # Returns
    ///
    /// The amount of tokens delegated to the validator as a `U512` value.
    fn delegated_amount(&self, validator: PublicKey) -> U512;

    /// Returns information about the validator
    ///
    /// # Arguments
    /// - validator - The validator to query
    ///
    /// # Returns
    /// `Option<ValidatorInfo>`
    fn get_validator_info(&self, validator: PublicKey) -> Option<ValidatorInfo>;

    /// Returns a vector of pseudorandom bytes of the specified size.
    /// There is no guarantee that the returned bytes are in any way cryptographically secure.
    fn pseudorandom_bytes(&self) -> [u8; RANDOM_BYTES_COUNT];

    /// Verifies the signature of the given message against the given public key.
    ///
    /// # Arguments
    ///
    /// * `message` - The message to verify the signature for.
    /// * `signature` - The signature to verify.
    /// * `public_key` - The public key to verify the signature against.
    ///
    /// # Returns
    ///
    /// `true` if the signature is valid, `false` otherwise.
    fn verify_signature(
        &self,
        message: &[u8],
        signature: &Signature,
        public_key: &PublicKey
    ) -> bool;

    /// Deploys a child contract of the currently executed factory contract and calls its
    /// constructor, if there is one. The constructor sees the caller of the factory as its
    /// caller.
    ///
    /// The child is remembered by the factory under `name`, so it can be upgraded later with
    /// [ContractContext::upgrade_child_contract].
    ///
    /// Returns the address of the child and its access URef.
    ///
    /// Only a backend that runs contracts natively (OdraVM) supports it; a factory compiled to
    /// Wasm deploys its children on its own.
    fn new_child_contract(
        &self,
        _name: &str,
        _init_args: RuntimeArgs,
        _entry_points_caller: EntryPointsCallerFn
    ) -> OdraResult<(Address, URef)> {
        Err(factory_not_supported())
    }

    /// Upgrades the child contract the currently executed factory contract deployed under
    /// `name`, and calls its upgrader, if there is one.
    ///
    /// Only the account that deployed the factory may upgrade its children. Returns `None` if
    /// the factory has no child named `name`.
    ///
    /// See [ContractContext::new_child_contract] for the supported backends.
    fn upgrade_child_contract(
        &self,
        _name: &str,
        _upgrade_args: RuntimeArgs,
        _entry_points_caller: EntryPointsCallerFn
    ) -> OdraResult<Option<Address>> {
        Err(factory_not_supported())
    }

    /// Installs a child of the currently executed factory contract under `name` with the code
    /// `code`, and calls its constructor, if there is one, with `init_args`. The constructor
    /// sees the factory as its caller.
    ///
    /// Fails with [ExecutionError::CannotOverrideKeys](crate::prelude::ExecutionError::CannotOverrideKeys)
    /// when `name` is taken or reserved, see [Children::deploy](crate::factory::Children::deploy),
    /// and with [ExecutionError::ChildCodeMissing](crate::prelude::ExecutionError::ChildCodeMissing) when
    /// the backend cannot install a child with `code`.
    fn install_child(
        &self,
        _name: &str,
        _code: &ChildCode,
        _init_args: RuntimeArgs
    ) -> OdraResult<Address> {
        Err(OdraError::ExecutionError(ExecutionError::ChildCodeMissing))
    }

    /// Upgrades the child of the currently executed factory contract under `name` to the code
    /// `code`, and calls its upgrader, if there is one, with `upgrade_args`. The upgrader sees
    /// the factory as its caller.
    ///
    /// Fails with [ExecutionError::UnknownChild](crate::prelude::ExecutionError::UnknownChild) when the
    /// factory has no child under `name`.
    fn upgrade_child(
        &self,
        _name: &str,
        _code: &ChildCode,
        _upgrade_args: RuntimeArgs
    ) -> OdraResult<Address> {
        Err(OdraError::ExecutionError(ExecutionError::ChildCodeMissing))
    }

    /// The address of the child the currently executed factory contract has under `name`,
    /// installed by [install_child](Self::install_child) or by a factory generated with
    /// `factory = on`.
    fn child_address(&self, _name: &str) -> Option<Address> {
        None
    }
}

fn factory_not_supported() -> OdraError {
    OdraError::VmError(crate::VmError::Other(String::from(
        "Factory is not supported for this configuration."
    )))
}
