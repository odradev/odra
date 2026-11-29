use crate::casper_types::bytesrepr::{Bytes, ToBytes};
use crate::prelude::*;
use crate::utils::extract_event_name;
use casper_event_standard::EventInstance;

/// Represents the result of a contract call. Includes external contracts calls.
///
/// The result contains the address of the called contract, the address of the caller, the amount of gas
/// used, the result of the call, and the events emitted by the contract.
#[derive(Debug, Clone)]
pub struct CallResult {
    contract_address: Address,
    caller: Address,
    gas_used: u64,
    result: OdraResult<Bytes>,
    events: BTreeMap<Address, Vec<Bytes>>,
    native_events: BTreeMap<Address, Vec<Bytes>>
}

impl CallResult {
    /// Creates a new `CallResult` instance with the specified parameters.
    pub fn new(
        contract_address: Address,
        caller: Address,
        gas_used: u64,
        result: OdraResult<Bytes>,
        events: BTreeMap<Address, Vec<Bytes>>,
        native_events: BTreeMap<Address, Vec<Bytes>>
    ) -> Self {
        Self {
            contract_address,
            caller,
            gas_used,
            result,
            events,
            native_events
        }
    }

    /// Returns the result of the contract call as a [Bytes] object.
    ///
    /// # Panics
    ///
    /// Panics if the result is an error.
    pub fn bytes(&self) -> Bytes {
        match &self.result {
            Ok(result) => result.clone(),
            Err(error) => {
                panic!("Last call result is an error: {:?}", error);
            }
        }
    }

    /// Returns the result of the contract call as a [OdraResult] object.
    pub fn result(&self) -> OdraResult<Bytes> {
        self.result.clone()
    }

    /// Returns the error of the contract call as an `OdraError` object.
    pub fn error(&self) -> OdraError {
        match &self.result {
            Ok(_) => {
                panic!("Last call result is not an error");
            }
            Err(error) => error.clone()
        }
    }

    /// Returns the address of the caller.
    pub fn caller(&self) -> Address {
        self.caller
    }

    /// Returns the amount of gas used in the contract call.
    pub fn gas_used(&self) -> u64 {
        self.gas_used
    }

    /// Returns the address of the contract.
    pub fn contract_address(&self) -> Address {
        self.contract_address
    }

    /// Returns the names of the events emitted in the call.
    pub fn event_names(&self, contract_address: &Address) -> Vec<String> {
        self.events
            .get(contract_address)
            .unwrap_or(&vec![])
            .iter()
            .map(|event_bytes| extract_event_name(event_bytes).unwrap())
            .collect()
    }

    pub fn native_event_names(&self, contract_address: &Address) -> Vec<String> {
        self.native_events
            .get(contract_address)
            .unwrap_or(&vec![])
            .iter()
            .map(|event_bytes| extract_event_name(event_bytes).unwrap())
            .collect()
    }

    /// Returns the events emitted by the contract in this call.
    pub fn contract_events(&self, contract_address: &Address) -> Vec<Bytes> {
        self.events.get(contract_address).unwrap_or(&vec![]).clone()
    }

    /// Returns the native events emitted by the contract in this call.
    pub fn contract_native_events(&self, contract_address: &Address) -> Vec<Bytes> {
        self.native_events
            .get(contract_address)
            .unwrap_or(&vec![])
            .clone()
    }

    /// Checks if the specified event has been emitted by the contract during the call.
    pub fn emitted(&self, contract_address: &Address, event_name: &str) -> bool {
        self.event_names(contract_address)
            .contains(&event_name.to_string())
    }

    /// Checks if the specified native event has been emitted by the contract during the call.
    pub fn emitted_native(&self, contract_address: &Address, event_name: &str) -> bool {
        self.native_event_names(contract_address)
            .contains(&event_name.to_string())
    }

    /// Checks if the specified event instance has been emitted by the contract during the call.
    pub fn emitted_event<T: ToBytes + EventInstance>(
        &self,
        contract_address: &Address,
        event: T
    ) -> bool {
        self.contract_events(contract_address)
            .contains(&Bytes::from(event.to_bytes().unwrap()))
    }

    /// Checks if the specified native event instance has been emitted by the contract during the call.
    pub fn emitted_native_event<T: ToBytes + EventInstance>(
        &self,
        contract_address: &Address,
        event: T
    ) -> bool {
        self.contract_native_events(contract_address)
            .contains(&Bytes::from(event.to_bytes().unwrap()))
    }

    /// Returns a wrapper [ContractCallResult] object containing the current `CallResult` and the given contract address.
    pub fn contract_last_call(self, contract_address: Address) -> ContractCallResult {
        ContractCallResult {
            call_result: self,
            contract_address
        }
    }
}

/// Represents the result of a contract call.
///
/// It may represent not the original call but the an external call.
/// However the result and gas used come from the original call.
#[derive(Debug, Clone)]
pub struct ContractCallResult {
    call_result: CallResult,
    contract_address: Address
}

impl ContractCallResult {
    /// Returns the address of the contract.
    ///
    /// # Returns
    ///
    /// The address of the contract.
    pub fn contract_address(&self) -> Address {
        self.contract_address
    }

    /// Returns the address of the callee contract.
    ///
    /// # Returns
    ///
    /// The address of the callee contract.
    pub fn callee_contract_address(&self) -> Address {
        self.call_result.contract_address()
    }

    /// Returns the result of the original contract call as a [Bytes] object.
    ///
    /// # Panics
    ///
    /// Panics if the result is an error.
    pub fn callee_contract_bytes(&self) -> Bytes {
        self.call_result.bytes()
    }

    /// Returns the result of the original contract call as a [OdraResult] object.
    pub fn callee_contract_result(&self) -> OdraResult<Bytes> {
        self.call_result.result()
    }

    /// Returns the error of the original contract call as an `OdraError` object.
    pub fn callee_contract_error(&self) -> OdraError {
        self.call_result.error()
    }

    /// Returns the address of the original contract caller.
    pub fn callee_contract_caller(&self) -> Address {
        self.call_result.caller()
    }

    /// Returns the amount of gas used in the original contract call.
    pub fn callee_contract_gas_used(&self) -> u64 {
        self.call_result.gas_used()
    }

    /// Returns the names of the events emitted by the contract call.
    ///
    /// # Returns
    ///
    /// A vector containing the names of the events emitted by the contract call.
    pub fn event_names(&self) -> Vec<String> {
        self.call_result.event_names(&self.contract_address)
    }

    /// Returns the names of the native events emitted by the contract call.
    ///
    /// # Returns
    ///
    /// A vector containing the names of the events emitted by the contract call.
    pub fn native_event_names(&self) -> Vec<String> {
        self.call_result.native_event_names(&self.contract_address)
    }

    /// Returns the events emitted by the contract call.
    ///
    /// # Returns
    ///
    /// A vector containing the events emitted by the contract call.
    pub fn events(&self) -> Vec<Bytes> {
        self.call_result.contract_events(&self.contract_address)
    }

    /// Returns the native events emitted by the contract call.
    ///
    /// # Returns
    ///
    /// A vector containing the events emitted by the contract call.
    pub fn native_events(&self) -> Vec<Bytes> {
        self.call_result
            .contract_native_events(&self.contract_address)
    }

    /// Checks if an event with the specified name was emitted by the contract call.
    ///
    /// # Arguments
    ///
    /// * `event_name` - The name of the event to check.
    ///
    /// # Returns
    ///
    /// `true` if the event was emitted, otherwise `false`.
    pub fn emitted(&self, event_name: &str) -> bool {
        self.call_result.emitted(&self.contract_address, event_name)
    }

    /// Checks if a native event with the specified name was emitted by the contract call.
    ///
    /// # Arguments
    ///
    /// * `event_name` - The name of the event to check.
    ///
    /// # Returns
    ///
    /// `true` if the event was emitted, otherwise `false`.
    pub fn emitted_native(&self, event_name: &str) -> bool {
        self.call_result
            .emitted_native(&self.contract_address, event_name)
    }
    /// Checks if the specified event instance was emitted by the contract call.
    ///
    /// # Arguments
    ///
    /// * `event` - The event instance to check.
    ///
    /// # Returns
    ///
    /// `true` if the event was emitted, otherwise `false`.
    pub fn emitted_event<T: ToBytes + EventInstance>(&self, event: T) -> bool {
        self.call_result
            .emitted_event(&self.contract_address, event)
    }

    /// Checks if the specified native event instance was emitted by the contract call.
    ///
    /// # Arguments
    ///
    /// * `event` - The event instance to check.
    ///
    /// # Returns
    ///
    /// `true` if the event was emitted, otherwise `false`.
    pub fn emitted_native_event<T: ToBytes + EventInstance>(&self, event: T) -> bool {
        self.call_result
            .emitted_native_event(&self.contract_address, event)
    }

    /// Returns the raw call result. Includes data from sub-calls to external contracts.
    pub fn raw_call_result(&self) -> CallResult {
        self.call_result.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_context::{account, bytes_of, contract, Burned, Minted};

    fn last_call(result: OdraResult<Bytes>) -> ContractCallResult {
        let c = contract(1);
        let events = BTreeMap::from([(c, vec![bytes_of(&Minted { amount: 1 })])]);
        let native_events = BTreeMap::from([(c, vec![bytes_of(&Burned { amount: 3 })])]);
        CallResult::new(c, account(2), 5, result, events, native_events).contract_last_call(c)
    }

    #[test]
    fn events_and_native_events_are_kept_apart() {
        let last = last_call(Ok(Bytes::from(vec![7])));

        assert_eq!(last.event_names(), vec!["Minted"]);
        assert_eq!(last.native_event_names(), vec!["Burned"]);
        assert_eq!(last.events(), vec![bytes_of(&Minted { amount: 1 })]);
        assert_eq!(last.native_events(), vec![bytes_of(&Burned { amount: 3 })]);
        assert!(last.emitted("Minted"));
        assert!(!last.emitted("Burned"));
        assert!(last.emitted_native("Burned"));
        assert!(!last.emitted_native("Minted"));
        assert!(last.emitted_event(Minted { amount: 1 }));
        assert!(!last.emitted_event(Burned { amount: 3 }));
        assert!(last.emitted_native_event(Burned { amount: 3 }));
        assert!(!last.emitted_native_event(Minted { amount: 1 }));
    }

    #[test]
    fn a_contract_without_events_has_none() {
        let last = last_call(Ok(Bytes::new()))
            .raw_call_result()
            .contract_last_call(contract(2));

        assert!(last.events().is_empty());
        assert!(last.native_event_names().is_empty());
        assert_eq!(last.callee_contract_address(), contract(1));
        assert_eq!(last.contract_address(), contract(2));
    }

    #[test]
    fn the_result_of_the_call() {
        let last = last_call(Ok(Bytes::from(vec![7])));
        assert_eq!(last.callee_contract_bytes(), Bytes::from(vec![7]));
        assert_eq!(last.callee_contract_result(), Ok(Bytes::from(vec![7])));
        assert_eq!(last.callee_contract_caller(), account(2));
        assert_eq!(last.callee_contract_gas_used(), 5);

        let error: OdraError = ExecutionError::UnwrapError.into();
        let last = last_call(Err(error.clone()));
        assert_eq!(last.callee_contract_error(), error);
    }

    #[test]
    #[should_panic(expected = "Last call result is not an error")]
    fn the_error_of_a_successful_call_panics() {
        last_call(Ok(Bytes::new())).callee_contract_error();
    }

    #[test]
    #[should_panic(expected = "Last call result is an error")]
    fn the_bytes_of_a_failed_call_panic() {
        last_call(Err(ExecutionError::UnwrapError.into())).callee_contract_bytes();
    }
}
