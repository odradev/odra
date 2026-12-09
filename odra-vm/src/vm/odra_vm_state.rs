use super::balance::AccountBalance;
use super::storage::Storage;
use super::utils;
use anyhow::Result;
use odra_core::callstack::{Callstack, CallstackElement};
use odra_core::casper_types::account::AccountHash;
use odra_core::casper_types::bytesrepr::Error;
use odra_core::casper_types::system::auction::{Error as AuctionError, ValidatorBid};
use odra_core::casper_types::{
    bytesrepr::{Bytes, FromBytes, ToBytes},
    ApiError, PublicKey, SecretKey, U512
};
use odra_core::consts::{
    DEFAULT_BALANCE, DEFAULT_BID_AMOUNT, DEFAULT_MINIMUM_DELEGATION_AMOUNT, DEFAULT_REWARD_AMOUNT
};
use odra_core::crypto::generate_key_pairs;
use odra_core::prelude::*;
use odra_core::validator::ValidatorInfo;
use odra_core::{EventError, OdraContract, VmError};
use std::collections::BTreeMap;
use std::fmt::format;

// TODO: Set it to a value corresponding to the auction delay in the Casper VM
pub const ODRA_VM_AUCTION_DELAY: u64 = 41000;

/// The error of an undelegation without a delegation: the Casper auction's `DelegatorNotFound`,
/// as CasperVM reports it.
fn delegator_not_found() -> OdraError {
    let error = ApiError::from(AuctionError::DelegatorNotFound);
    OdraError::VmError(VmError::Other(format!("Casper ExecError: {error}")))
}

/// Struct holding the information about a transfer that is awaiting to be processed.
/// It should be executed when the block_time is greater than the block_time of the transfer.
#[derive(Clone)]
pub struct AwaitingTransfer {
    pub from: Address,
    pub to: Address,
    pub amount: U512,
    pub transfer_unlock: u64
}

/// The events emitted by each contract.
type Events = BTreeMap<Address, Vec<Bytes>>;

/// A copy of everything in [`OdraVmState`] that a contract call can change, taken by
/// [`OdraVmState::snapshot`] and brought back by [`OdraVmState::restore`].
///
/// The accounts and their keys never change, so they are not part of it.
#[derive(Clone)]
pub struct OdraVmSnapshot {
    storage: Storage,
    events: BTreeMap<Address, Vec<Bytes>>,
    native_events: BTreeMap<Address, Vec<Bytes>>,
    contract_counter: u32,
    block_time: u64,
    validators: BTreeMap<PublicKey, ValidatorInfo>,
    validator_account: BTreeMap<PublicKey, Address>,
    delegations: BTreeMap<PublicKey, BTreeMap<Address, U512>>,
    removed_validators: Vec<PublicKey>,
    awaiting_transfers: Vec<AwaitingTransfer>
}

/// Struct representing the state of the Odra VM.
pub struct OdraVmState {
    storage: Storage,
    callstack: Callstack,
    events: BTreeMap<Address, Vec<Bytes>>,
    native_events: BTreeMap<Address, Vec<Bytes>>,
    /// The events and native events before the outermost call, brought back if it reverts.
    events_snapshot: Option<(Events, Events)>,
    contract_counter: u32,
    pub error: Option<OdraError>,
    block_time: u64,
    pub accounts: Vec<Address>,
    pub validators: BTreeMap<PublicKey, ValidatorInfo>,
    pub validator_account: BTreeMap<PublicKey, Address>,
    pub delegations: BTreeMap<PublicKey, BTreeMap<Address, U512>>,
    pub removed_validators: Vec<PublicKey>,
    pub awaiting_transfers: Vec<AwaitingTransfer>,
    key_pairs: BTreeMap<Address, (SecretKey, PublicKey)>
}

impl OdraVmState {
    pub fn callee(&self) -> Address {
        *self.callstack.current().address()
    }

    pub fn caller(&self) -> Address {
        *self.callstack.previous().address()
    }

    pub fn call_stack(&self) -> Vec<Address> {
        self.callstack.addresses()
    }

    /// Copies the mutable part of the state.
    pub fn snapshot(&self) -> OdraVmSnapshot {
        OdraVmSnapshot {
            storage: self.storage.clone(),
            events: self.events.clone(),
            native_events: self.native_events.clone(),
            contract_counter: self.contract_counter,
            block_time: self.block_time,
            validators: self.validators.clone(),
            validator_account: self.validator_account.clone(),
            delegations: self.delegations.clone(),
            removed_validators: self.removed_validators.clone(),
            awaiting_transfers: self.awaiting_transfers.clone()
        }
    }

    /// Brings back the state copied by [`snapshot`](Self::snapshot) and clears the error. The
    /// callstack is left alone: it only holds the caller account between calls.
    pub fn restore(&mut self, snapshot: &OdraVmSnapshot) {
        let snapshot = snapshot.clone();
        self.storage = snapshot.storage;
        self.events = snapshot.events;
        self.native_events = snapshot.native_events;
        self.contract_counter = snapshot.contract_counter;
        self.block_time = snapshot.block_time;
        self.validators = snapshot.validators;
        self.validator_account = snapshot.validator_account;
        self.delegations = snapshot.delegations;
        self.removed_validators = snapshot.removed_validators;
        self.awaiting_transfers = snapshot.awaiting_transfers;
        self.error = None;
    }

    pub fn callstack_tip(&self) -> &CallstackElement {
        self.callstack.current()
    }

    pub fn read_stack_record(&self) -> String {
        self.callstack.record_to_string()
    }

    pub fn set_caller(&mut self, address: Address) {
        self.pop_callstack_element();
        self.push_callstack_element(CallstackElement::new_account(address));
    }

    pub fn set_var(&mut self, key: &[u8], value: Bytes) {
        let ctx = self.callstack.current().address();
        if let Err(error) = self.storage.set_value(ctx, key, value) {
            self.set_error(Into::<ExecutionError>::into(error));
        }
    }

    pub fn get_var(&self, key: &[u8]) -> Result<Option<Bytes>, Error> {
        let ctx = self.callstack.current().address();
        self.storage.get_value(ctx, key)
    }

    pub fn set_dict_value(&mut self, dict: &[u8], key: &[u8], value: Bytes) {
        let ctx = self.callstack.current().address();
        if let Err(error) = self.storage.insert_dict_value(ctx, dict, key, value) {
            self.set_error(Into::<ExecutionError>::into(error));
        }
    }

    pub fn remove_dictionary(&mut self, dict: &[u8]) {
        let ctx = self.callstack.current().address();
        self.storage.remove_dict(ctx, dict);
    }

    pub fn get_dict_value(&self, dict: &[u8], key: &[u8]) -> Result<Option<Bytes>, Error> {
        let ctx = &self.callstack.current().address();
        self.storage.get_dict_value(ctx, dict, key)
    }

    pub fn get_var_of(&self, address: &Address, key: &[u8]) -> Result<Option<Bytes>, Error> {
        self.storage.get_value(address, key)
    }

    pub fn get_dict_value_of(
        &self,
        address: &Address,
        dict: &[u8],
        key: &[u8]
    ) -> Result<Option<Bytes>, Error> {
        self.storage.get_dict_value(address, dict, key)
    }

    pub fn emit_event(&mut self, event_data: &Bytes) {
        let contract_address = self.callstack.current().address();
        #[allow(clippy::manual_inspect)]
        let events = self.events.get_mut(contract_address).map(|events| {
            events.push(event_data.clone());
            events
        });
        if events.is_none() {
            self.events
                .insert(*contract_address, vec![event_data.clone()]);
        }
    }

    pub fn emit_native_event(&mut self, event_data: &Bytes) {
        let contract_address = self.callstack.current().address();
        #[allow(clippy::manual_inspect)]
        let events = self.native_events.get_mut(contract_address).map(|events| {
            events.push(event_data.clone());
            events
        });
        if events.is_none() {
            self.native_events
                .insert(*contract_address, vec![event_data.clone()]);
        }
    }

    pub fn get_event(&self, address: &Address, index: u32) -> Result<Bytes, EventError> {
        if !address.is_contract() {
            return Err(EventError::ContractDoesntSupportEvents);
        }
        let events = self.events.get(address);
        if events.is_none() {
            return Err(EventError::IndexOutOfBounds);
        }
        let events = events.unwrap();
        let event = events
            .get(index as usize)
            .ok_or(EventError::IndexOutOfBounds)?;
        Ok(event.clone())
    }

    pub fn get_native_event(&self, address: &Address, index: u32) -> Result<Bytes, EventError> {
        if !address.is_contract() {
            return Err(EventError::ContractDoesntSupportEvents);
        }
        let events = self.native_events.get(address);
        if events.is_none() {
            return Err(EventError::IndexOutOfBounds);
        }
        let events = events.unwrap();
        let event = events
            .get(index as usize)
            .ok_or(EventError::IndexOutOfBounds)?;
        Ok(event.clone())
    }

    pub fn get_events_count(&self, address: &Address) -> Result<u32, EventError> {
        if !address.is_contract() {
            return Err(EventError::ContractDoesntSupportEvents);
        }
        let events = self.events.get(address);
        if events.is_none() {
            return Err(EventError::CouldntExtractEventData);
        }
        Ok(events.unwrap().len() as u32)
    }

    pub fn get_native_events_count(&self, address: &Address) -> Result<u32, EventError> {
        if !address.is_contract() {
            return Err(EventError::ContractDoesntSupportEvents);
        }
        let events = self.native_events.get(address);
        if events.is_none() {
            return Err(EventError::CouldntExtractEventData);
        }
        Ok(events.unwrap().len() as u32)
    }

    pub fn delegated_amount(&self, validator: PublicKey, delegator: Address) -> U512 {
        if self.removed_validators.contains(&validator) {
            return U512::zero();
        }
        let validators_delegations = self.delegations.get(&validator);
        if let Some(vd) = validators_delegations {
            vd.get(&delegator).cloned().unwrap_or_default()
        } else {
            U512::zero()
        }
    }

    pub fn remove_validator(&mut self, validator: PublicKey) {
        if !self.validators.contains_key(&validator) {
            return;
        }

        // Collect the delegations to avoid borrowing issues
        let delegations_to_remove: Vec<(Address, U512)> =
            if let Some(delegations) = self.delegations.get(&validator) {
                delegations
                    .iter()
                    .map(|(delegator, amount)| (*delegator, *amount))
                    .collect()
            } else {
                Vec::new()
            };

        // Process the collected delegations
        for (delegator, amount) in delegations_to_remove {
            self.undelegate(validator.clone(), delegator, amount)
                .expect("the delegation exists");
        }

        self.removed_validators.push(validator.clone());
    }

    pub fn delegate(&mut self, validator: PublicKey, delegator: Address, amount: U512) {
        if self.removed_validators.contains(&validator) {
            panic!("Validator is disabled");
        }
        let validators_delegations = self.delegations.entry(validator.clone()).or_default();
        let delegation = validators_delegations
            .get(&delegator)
            .cloned()
            .unwrap_or_default();
        validators_delegations.insert(delegator, delegation + amount);

        // As on Casper, a delegation is a bid of its own: the validator's stake stays as it is.
        let validator_account = self.validator_account.get(&validator).cloned().unwrap();

        self.transfer(&delegator, &validator_account, &amount)
            .unwrap();
    }

    pub fn undelegate(
        &mut self,
        validator: PublicKey,
        delegator: Address,
        amount: U512
    ) -> Result<(), OdraError> {
        if self.removed_validators.contains(&validator) {
            panic!("Validator is disabled");
        }

        let transfer_unlock = self.block_time + self.unbonding_period();
        let minimum_delegation_amount = self
            .validators
            .get(&validator)
            .map(|validator_info| validator_info.minimum_delegation_amount)
            .unwrap_or(DEFAULT_MINIMUM_DELEGATION_AMOUNT);
        // As in the Casper auction, there is nothing to undelegate without a delegation.
        let Some(validators_delegations) = self.delegations.get_mut(&validator) else {
            return Err(delegator_not_found());
        };
        let Some(delegation) = validators_delegations.get(&delegator).cloned() else {
            return Err(delegator_not_found());
        };
        // The Casper auction cannot unbond more than the delegation, so it caps the amount.
        let new_delegation = delegation - amount.min(delegation);

        // As in the Casper auction, a rest below the minimum delegation amount is unbonded too:
        // the whole delegation comes back in one transfer.
        let amount = if new_delegation < minimum_delegation_amount.into() {
            validators_delegations.remove(&delegator);
            delegation
        } else {
            validators_delegations.insert(delegator, new_delegation);
            delegation - new_delegation
        };

        let transfer = AwaitingTransfer {
            from: self.validator_account[&validator],
            to: delegator,
            amount,
            transfer_unlock
        };
        self.awaiting_transfers.push(transfer);
        Ok(())
    }

    /// The validator's own stake plus the delegations to it: its weight in the auction.
    fn total_stake(&self, validator: &PublicKey, validator_info: &ValidatorInfo) -> U512 {
        self.delegations
            .get(validator)
            .into_iter()
            .flat_map(|delegations| delegations.values())
            .fold(validator_info.staked_amount, |acc, delegation| {
                acc + *delegation
            })
    }

    pub fn attach_value(&mut self, amount: U512) {
        self.callstack.attach_value(amount);
    }

    pub fn push_callstack_element(&mut self, element: CallstackElement) {
        self.callstack.push(element);
    }

    pub fn pop_callstack_element(&mut self) {
        self.callstack.pop();
    }

    pub fn clear_callstack(&mut self) {
        self.callstack.record();
        let mut element = self.callstack.pop();
        while element.is_some() {
            let new_element = self.callstack.pop();
            if new_element.is_none() {
                self.callstack.push(element.unwrap());
                return;
            }
            element = new_element;
        }
    }

    pub fn next_contract_address(&mut self) -> Address {
        self.contract_counter += 1;
        utils::contract_address_from_u32(self.contract_counter)
    }

    pub fn get_contract_namespace(&self) -> String {
        self.contract_counter.to_string()
    }

    pub fn set_error<E>(&mut self, error: E)
    where
        E: Into<OdraError>
    {
        if self.error.is_none() {
            self.error = Some(error.into());
        }
    }

    pub fn attached_value(&self) -> U512 {
        self.callstack.attached_value()
    }

    pub fn clear_error(&mut self) {
        self.error = None;
    }

    pub fn error(&self) -> Option<OdraError> {
        self.error.clone()
    }

    pub fn is_in_caller_context(&self) -> bool {
        self.callstack.size() == 1
    }

    pub fn take_snapshot(&mut self) {
        self.storage.take_snapshot();
        self.events_snapshot = Some((self.events.clone(), self.native_events.clone()));
    }

    pub fn drop_snapshot(&mut self) {
        self.storage.drop_snapshot();
        self.events_snapshot = None;
    }

    pub fn restore_snapshot(&mut self) {
        self.storage.restore_snapshot();
        if let Some((events, native_events)) = self.events_snapshot.take() {
            self.events = events;
            self.native_events = native_events;
        }
    }

    pub fn block_time(&self) -> u64 {
        self.block_time
    }

    pub fn advance_block_time_by(&mut self, milliseconds: u64) {
        self.block_time += milliseconds;
    }

    pub fn advance_with_auctions(&mut self, milliseconds: u64) {
        let time_between_auctions = self.auction_delay();
        // Calculate how many auctions we can run based on time_diff
        let num_auctions = milliseconds / time_between_auctions;

        let auction_total_reward = DEFAULT_REWARD_AMOUNT;

        // Run auctions and distribute rewards one at a time
        // to each validator which has a delegation
        for _ in 0..num_auctions {
            let stakes: BTreeMap<PublicKey, U512> = self
                .validators
                .iter()
                .map(|(validator, validator_info)| {
                    (
                        validator.clone(),
                        self.total_stake(validator, validator_info)
                    )
                })
                .collect();
            let total_staked = stakes
                .values()
                .fold(U512::zero(), |acc, stake| acc + *stake);
            for (validator, validator_info) in self.validators.iter_mut() {
                let stake = stakes[validator];
                if stake.is_zero() {
                    continue;
                }

                let validator_reward = (stake * auction_total_reward) / total_staked;

                let mut delegators_reward = U512::zero();
                if let Some(delegations) = self.delegations.get_mut(validator) {
                    for delegator_amount in delegations.values_mut() {
                        let delegator_reward = (*delegator_amount * validator_reward) / stake;
                        *delegator_amount += delegator_reward;
                        delegators_reward += delegator_reward;
                    }
                }

                // The rest of the reward goes to the validator's own stake.
                validator_info.staked_amount += validator_reward - delegators_reward;
            }
        }

        // Update the block time
        self.block_time += milliseconds;

        // Process awaiting transfers
        self.awaiting_transfers
            .clone()
            .into_iter()
            .for_each(|transfer| {
                if self.block_time >= transfer.transfer_unlock {
                    self.transfer(&transfer.from, &transfer.to, &transfer.amount)
                        .unwrap();
                }
            });

        // Remove the processed transfers from the list
        self.awaiting_transfers
            .retain(|transfer| self.block_time < transfer.transfer_unlock);
    }

    pub fn auction_delay(&self) -> u64 {
        ODRA_VM_AUCTION_DELAY
    }

    pub fn unbonding_period(&self) -> u64 {
        self.auction_delay() * 7
    }

    pub fn balance_of(&self, address: &Address) -> U512 {
        self.storage
            .balance_of(address)
            .map(|b| b.value())
            .unwrap_or_default()
    }

    pub fn all_balances(&self) -> Vec<AccountBalance> {
        self.storage
            .balances
            .iter()
            .fold(Vec::new(), |mut acc, (_, balance)| {
                acc.push(balance.clone());
                acc
            })
    }

    pub fn set_balance(&mut self, address: Address, amount: U512) {
        self.storage
            .set_balance(address, AccountBalance::new(amount));
    }

    pub fn transfer(
        &mut self,
        from: &Address,
        to: &Address,
        amount: &U512
    ) -> core::result::Result<(), VmError> {
        self.storage.transfer(from, to, amount)
    }

    pub fn public_key(&self, address: &Address) -> PublicKey {
        let (_, public_key) = self.key_pairs.get(address).unwrap();
        public_key.clone()
    }

    pub fn secret_key(&self, address: &Address) -> &SecretKey {
        let (secret_key, _) = self.key_pairs.get(address).unwrap();
        secret_key
    }
}

impl Default for OdraVmState {
    fn default() -> Self {
        let accounts: Vec<Address> = Vec::new();
        let key_pairs = generate_key_pairs(20);
        let accounts: Vec<Address> = key_pairs.keys().copied().collect();
        let mut balances = BTreeMap::<Address, AccountBalance>::new();
        for address in accounts.clone() {
            balances.insert(address, DEFAULT_BALANCE.into());
        }

        // last 5 key pairs are validators
        let validators = key_pairs
            .iter()
            .clone()
            .rev()
            .take(5)
            .map(|(_, pk)| {
                (
                    pk.1.clone(),
                    ValidatorInfo::new(
                        U512::from(DEFAULT_BID_AMOUNT),
                        DEFAULT_MINIMUM_DELEGATION_AMOUNT
                    )
                )
            })
            .collect::<BTreeMap<PublicKey, ValidatorInfo>>();

        let validator_accounts = key_pairs
            .iter()
            .clone()
            .rev()
            .take(5)
            .map(|(address, pk)| (pk.1.clone(), *address))
            .collect::<BTreeMap<PublicKey, Address>>();

        let mut backend = OdraVmState {
            storage: Storage::new(balances),
            callstack: Default::default(),
            events: Default::default(),
            native_events: Default::default(),
            events_snapshot: None,
            contract_counter: 0,
            error: None,
            block_time: 0,
            accounts: accounts.clone(),
            validators,
            validator_account: validator_accounts,
            delegations: Default::default(),
            removed_validators: Default::default(),
            awaiting_transfers: Default::default(),
            key_pairs
        };
        backend.push_callstack_element(CallstackElement::Account(*accounts.first().unwrap()));
        backend
    }
}
