//! Tests of the [CasperVm] parts that need no contract wasm: genesis, accounts, validators,
//! native transfers, block time, auctions, snapshots, signatures and the error mapping.
//! Contract calls, deploys, events and storage reads are covered by the CasperVM suites of
//! `examples` and `modules` (`cargo odra test -b casper`).
use super::*;
use casper_execution_engine::execution::ExecError;
use odra_core::casper_types::system::auction::{ARG_DELEGATOR, ARG_VALIDATOR, METHOD_DELEGATE};
use odra_core::casper_types::{CLValue, StoredValue};

impl CasperVm {
    /// For the host's tests, which live outside this module.
    pub(crate) fn removed_validators_for_test(&self) -> &[PublicKey] {
        &self.removed_validators
    }
}

fn vm() -> CasperVm {
    CasperVm::new_instance()
}

/// The time between two auctions of the default chainspec: one era of the auction delay.
const AUCTION_DELAY: u64 = 41_000;

fn user_error(error: ExecutionError) -> engine_state::Error {
    engine_state::Error::Exec(ExecError::Revert(ApiError::User(error.code())))
}

#[test]
fn genesis_has_twenty_accounts_and_the_last_five_are_validators() {
    let key_pairs = generate_key_pairs(ACCOUNTS_NUMBER);
    let (accounts, validators) = CasperVm::genesis_accounts(&key_pairs);
    assert_eq!(accounts.len(), 20);
    assert_eq!(validators.len(), 5);
    let keys: Vec<PublicKey> = key_pairs.values().map(|(_, pk)| pk.clone()).collect();
    for (account, key) in accounts.iter().zip(&keys) {
        assert_eq!(account.public_key(), key.clone());
    }
    for (validator, key) in validators.iter().zip(&keys[15..]) {
        assert_eq!(validator.public_key(), key.clone());
        assert_eq!(
            validator.validator().map(|v| v.bonded_amount()),
            Some(Motes::new(DEFAULT_BID_AMOUNT))
        );
    }
    assert!(accounts[..15].iter().all(|a| a.validator().is_none()));
    assert!(accounts[15..].iter().all(|a| a.validator().is_some()));
    assert!(accounts
        .iter()
        .all(|a| a.balance() == Motes::new(DEFAULT_BALANCE)));
}

#[test]
fn a_new_vm_starts_at_time_zero_with_the_first_account_as_caller() {
    let mut vm = vm();
    assert_eq!(vm.block_time(), 0);
    // Genesis is followed by the unbonding delay (7 eras) and the auction delay (1 era).
    assert_eq!(vm.context.get_era().value(), 8);
    assert_eq!(vm.get_caller(), vm.get_account(0));
    assert_eq!(vm.accounts.len(), 20);
    assert_ne!(vm.get_account(0), vm.get_account(1));
    assert!(vm.error().is_none());
    assert_eq!(vm.total_gas_used(vm.get_account(0)), U512::zero());
    assert!(vm.gas_report().iter().next().is_none());
    assert_eq!(
        vm.balance_of(&vm.get_account(0)),
        U512::from(DEFAULT_BALANCE)
    );
    // The validators keep their genesis balance minus the bid made in `new_instance`.
    for i in 0..5 {
        let validator = vm.get_validator(i);
        assert_eq!(validator, vm.validators[i].public_key());
        assert_eq!(
            Address::from(validator.to_account_hash()),
            vm.get_account(15 + i)
        );
    }
}

#[test]
fn every_validator_has_its_genesis_and_its_added_bid() {
    let mut vm = vm();
    for i in 0..5 {
        let validator = vm.get_validator(i);
        assert_eq!(
            vm.total_delegated_amount(validator),
            U512::from(DEFAULT_BID_AMOUNT) * 2
        );
    }
}

#[test]
#[should_panic(expected = "Not enough validators: 5")]
fn there_are_only_five_validators() {
    vm().get_validator(5);
}

#[test]
fn set_caller_changes_the_active_account() {
    let mut vm = vm();
    let other = vm.get_account(3);
    vm.set_caller(other);
    assert_eq!(vm.get_caller(), other);
    assert_eq!(vm.active_account_hash(), *other.as_account_hash().unwrap());
}

#[test]
fn advance_block_time_adds_to_the_current_time() {
    let mut vm = vm();
    vm.advance_block_time(100);
    vm.advance_block_time(23);
    assert_eq!(vm.block_time(), 123);
}

#[test]
fn delays_are_whole_eras_in_millis() {
    let mut vm = vm();
    assert_eq!(vm.auction_delay(), AUCTION_DELAY);
    assert_eq!(vm.unbonding_delay(), 7 * AUCTION_DELAY);
}

#[test]
fn advance_with_auctions_moves_the_time_and_rewards_the_validators() {
    let mut vm = vm();
    let validator = vm.get_validator(0);
    let before = vm.total_delegated_amount(validator.clone());
    let era = vm.context.get_era();

    vm.advance_with_auctions(2 * AUCTION_DELAY + 5);

    assert_eq!(vm.block_time(), 2 * AUCTION_DELAY + 5);
    // At least one era per auction. (It is two today: `step` and `advance_era` both end an
    // era, reported in post 1576459301961072741, so this does not pin the exact count.)
    assert!(vm.context.get_era().value() >= era.value() + 2);
    let after = vm.total_delegated_amount(validator);
    assert!(after > before, "{after} should be more than {before}");
}

#[test]
fn advance_with_auctions_below_one_auction_only_moves_the_time() {
    let mut vm = vm();
    let validator = vm.get_validator(0);
    let before = vm.total_delegated_amount(validator.clone());
    let era = vm.context.get_era();

    vm.advance_with_auctions(AUCTION_DELAY - 1);

    assert_eq!(vm.block_time(), AUCTION_DELAY - 1);
    assert_eq!(vm.context.get_era(), era);
    assert_eq!(vm.total_delegated_amount(validator), before);
}

#[test]
fn remove_validator_withdraws_its_bid_and_stops_its_rewards() {
    let mut vm = vm();
    let removed = vm.get_validator(1);
    let kept = vm.get_validator(2);
    let kept_before = vm.total_delegated_amount(kept.clone());

    vm.remove_validator(removed.clone());
    assert_eq!(vm.removed_validators, vec![removed.clone()]);
    assert_eq!(vm.total_delegated_amount(removed.clone()), U512::zero());

    vm.advance_with_auctions(AUCTION_DELAY);
    assert_eq!(vm.total_delegated_amount(removed), U512::zero());
    assert!(vm.total_delegated_amount(kept) > kept_before);
}

fn delegate(vm: &mut CasperVm, delegator: Address, validator: PublicKey, amount: U512) {
    let delegator_key = vm.public_key(&delegator);
    let request = ExecuteRequestBuilder::contract_call_by_hash(
        *delegator.as_account_hash().unwrap(),
        vm.context.get_auction_contract_hash(),
        METHOD_DELEGATE,
        runtime_args! {
            ARG_DELEGATOR => delegator_key,
            ARG_VALIDATOR => validator,
            ARG_AMOUNT => amount,
        }
    )
    .build();
    vm.context.exec(request).commit().expect_success();
}

#[test]
fn delegated_amount_is_zero_without_a_delegation() {
    let mut vm = vm();
    let validator = vm.get_validator(0);
    let account = vm.get_account(0);
    assert_eq!(vm.delegated_amount(account, validator), U512::zero());
}

#[test]
fn delegated_amount_reads_the_delegation_to_that_validator() {
    let mut vm = vm();
    let validator = vm.get_validator(0);
    let other = vm.get_validator(1);
    let account = vm.get_account(0);
    let amount = U512::from(DEFAULT_MINIMUM_DELEGATION_AMOUNT) * 3;
    delegate(&mut vm, account, validator.clone(), amount);

    assert_eq!(vm.delegated_amount(account, validator.clone()), amount);
    assert_eq!(vm.delegated_amount(account, other), U512::zero());
    assert_eq!(
        vm.total_delegated_amount(validator),
        U512::from(DEFAULT_BID_AMOUNT) * 2 + amount
    );
}

#[test]
fn transfer_moves_tokens_between_accounts() {
    let mut vm = vm();
    let (from, to) = (vm.get_account(0), vm.get_account(1));
    let amount = U512::from(1_000_000_000u64);

    assert_eq!(vm.transfer(to, amount), Ok(()));

    assert_eq!(vm.balance_of(&from), U512::from(DEFAULT_BALANCE) - amount);
    assert_eq!(vm.balance_of(&to), U512::from(DEFAULT_BALANCE) + amount);
    // A native transfer goes to the mint directly: no payment, no gas recorded.
    assert_eq!(vm.total_gas_used(from), U512::zero());
    // Every transfer takes the next id of the call counter, shared with the deploy hashes.
    assert_eq!(vm.next_hash()[0], 1);
}

#[test]
fn transfer_sends_from_the_active_account() {
    let mut vm = vm();
    let (sender, to) = (vm.get_account(2), vm.get_account(1));
    let amount = U512::from(5_000_000_000u64);
    vm.set_caller(sender);

    vm.transfer(to, amount).unwrap();

    assert_eq!(vm.balance_of(&sender), U512::from(DEFAULT_BALANCE) - amount);
    assert_eq!(
        vm.balance_of(&vm.get_account(0)),
        U512::from(DEFAULT_BALANCE)
    );
}

#[test]
fn consecutive_transfers_all_go_through() {
    let mut vm = vm();
    let to = vm.get_account(1);
    let amount = U512::from(3_000_000_000u64);
    for _ in 0..3 {
        vm.transfer(to, amount).unwrap();
    }
    assert_eq!(vm.balance_of(&to), U512::from(DEFAULT_BALANCE) + amount * 3);
}

#[test]
fn transfer_above_the_balance_fails_and_moves_nothing() {
    let mut vm = vm();
    let (from, to) = (vm.get_account(0), vm.get_account(1));

    let result = vm.transfer(to, U512::from(DEFAULT_BALANCE) + 1);

    assert!(result.is_err(), "{result:?}");
    assert_eq!(vm.balance_of(&from), U512::from(DEFAULT_BALANCE));
    assert_eq!(vm.balance_of(&to), U512::from(DEFAULT_BALANCE));
    // A failed transfer does not poison the next one.
    assert_eq!(vm.transfer(to, U512::one()), Ok(()));
}

#[test]
#[should_panic(expected = "Native transfers go to accounts only")]
fn transfer_to_a_contract_panics() {
    let mut vm = vm();
    vm.transfer(
        Address::Contract(ContractPackageHash::new([7; 32])),
        U512::one()
    )
    .unwrap();
}

#[test]
fn a_snapshot_brings_back_balances_time_and_bookkeeping() {
    let mut vm = vm();
    let to = vm.get_account(1);
    vm.advance_block_time(10);
    vm.take_snapshot();

    vm.transfer(to, U512::from(1_000_000_000u64)).unwrap();
    vm.advance_block_time(500);
    let validator = vm.get_validator(0);
    vm.remove_validator(validator);
    vm.collect_gas();
    vm.error = Some(OdraError::VmError(VmError::Panic));
    vm.messages.insert(
        EntityAddr::new_smart_contract([3; 32]),
        vec![MessagePayload::Bytes(Bytes::from(vec![1u8]))]
    );

    vm.restore_snapshot();

    assert_eq!(vm.balance_of(&to), U512::from(DEFAULT_BALANCE));
    assert_eq!(vm.block_time(), 10);
    assert!(vm.removed_validators.is_empty());
    assert_eq!(vm.total_gas_used(vm.get_account(0)), U512::zero());
    assert!(vm.error().is_none());
    assert!(vm.messages.is_empty());
    assert_eq!(
        vm.total_delegated_amount(vm.get_validator(0)),
        U512::from(DEFAULT_BID_AMOUNT) * 2
    );
}

#[test]
fn a_snapshot_keeps_what_was_there_before_it() {
    let mut vm = vm();
    let removed = vm.get_validator(3);
    vm.remove_validator(removed.clone());
    vm.collect_gas();
    let entity = EntityAddr::new_smart_contract([3; 32]);
    let message = MessagePayload::Bytes(Bytes::from(vec![1u8]));
    vm.messages.insert(entity, vec![message.clone()]);
    vm.take_snapshot();

    vm.collect_gas();
    vm.messages.entry(entity).or_default().push(message.clone());
    vm.restore_snapshot();

    assert_eq!(vm.removed_validators, vec![removed]);
    assert_eq!(vm.total_gas_used(vm.get_account(0)), *DEFAULT_PAYMENT);
    assert_eq!(vm.messages.get(&entity), Some(&vec![message]));
}

#[test]
fn a_snapshot_can_be_restored_twice_and_a_new_one_replaces_it() {
    let mut vm = vm();
    let to = vm.get_account(1);
    let amount = U512::from(1_000_000_000u64);
    vm.take_snapshot();

    vm.transfer(to, amount).unwrap();
    vm.restore_snapshot();
    vm.transfer(to, amount).unwrap();
    vm.restore_snapshot();
    assert_eq!(vm.balance_of(&to), U512::from(DEFAULT_BALANCE));

    vm.transfer(to, amount).unwrap();
    vm.advance_block_time(7);
    vm.take_snapshot();
    vm.transfer(to, amount).unwrap();
    vm.advance_block_time(7);
    vm.restore_snapshot();
    assert_eq!(vm.balance_of(&to), U512::from(DEFAULT_BALANCE) + amount);
    assert_eq!(vm.block_time(), 7);
}

#[test]
#[should_panic(expected = "No snapshot to restore")]
fn restoring_without_a_snapshot_panics() {
    vm().restore_snapshot();
}

#[test]
fn gas_is_charged_to_the_active_account_per_call() {
    let mut vm = vm();
    let (first, second) = (vm.get_account(0), vm.get_account(1));
    vm.collect_gas();
    vm.collect_gas();
    vm.set_caller(second);
    vm.collect_gas();
    assert_eq!(vm.total_gas_used(first), *DEFAULT_PAYMENT * 2);
    assert_eq!(vm.total_gas_used(second), *DEFAULT_PAYMENT);
    assert_eq!(vm.total_gas_used(vm.get_account(2)), U512::zero());
    assert_eq!(vm.last_call_contract_gas_used(), *DEFAULT_PAYMENT);
}

#[test]
#[should_panic(expected = "can't burn gas")]
fn a_contract_has_no_gas_used() {
    vm().total_gas_used(Address::Contract(ContractPackageHash::new([1; 32])));
}

#[test]
fn next_hash_counts_the_calls_little_endian() {
    let mut vm = vm();
    vm.calls_counter = 0x0102;
    let hash = vm.next_hash();
    assert_eq!(hash[0], 0x02);
    assert_eq!(hash[1], 0x01);
    assert!(hash[2..].iter().all(|b| *b == 0));
    assert_eq!(vm.calls_counter, 0x0103);
    assert_eq!(vm.next_hash()[0], 0x03);
}

#[test]
fn signatures_verify_with_the_signers_public_key() {
    let vm = vm();
    let (alice, bob) = (vm.get_account(0), vm.get_account(1));
    let message = Bytes::from(b"odra".to_vec());

    let signature = vm.sign_message(&message, &alice);

    let (signature, _) =
        odra_core::casper_types::crypto::Signature::from_bytes(&signature).unwrap();
    let alice_key = vm.public_key(&alice);
    assert_eq!(Address::from(alice_key.to_account_hash()), alice);
    assert!(odra_core::casper_types::crypto::verify(&message, &signature, &alice_key).is_ok());
    assert!(
        odra_core::casper_types::crypto::verify(&message, &signature, &vm.public_key(&bob))
            .is_err()
    );
    assert_ne!(
        vm.sign_message(&message, &alice),
        vm.sign_message(&message, &bob)
    );
}

#[test]
fn queries_about_unknown_contracts_and_accounts() {
    let vm = vm();
    let account = vm.get_account(0);
    assert!(!vm.has_contract(&account));
    assert_eq!(
        vm.get_events_count(&account),
        Err(EventError::TriedToQueryEventForNonContract)
    );
    assert!(vm.get_storage_value(&account, b"key").is_none());
    assert!(vm.get_named_value(&account, "name").is_none());
    assert!(vm.get_dictionary_value(&account, "dict", b"key").is_none());
    assert!(vm
        .get_account_value::<Bytes>(*account.as_account_hash().unwrap(), "missing")
        .is_err());
    assert_eq!(vm.get_active_account_result(), Bytes::new());
}

#[test]
fn stored_value_bytes_unwraps_byte_vectors_only() {
    let bytes = Bytes::from(vec![1u8, 2, 3]);
    let stored = StoredValue::CLValue(CLValue::from_t(bytes.clone()).unwrap());
    assert_eq!(CasperVm::stored_value_bytes(stored), Some(bytes));

    let stored = StoredValue::CLValue(CLValue::from_t(0x0102_0304u32).unwrap());
    assert_eq!(
        CasperVm::stored_value_bytes(stored),
        Some(Bytes::from(vec![4u8, 3, 2, 1]))
    );

    let stored = StoredValue::CLValue(CLValue::from_t("ab".to_string()).unwrap());
    assert_eq!(
        CasperVm::stored_value_bytes(stored),
        Some(Bytes::from(vec![2u8, 0, 0, 0, b'a', b'b']))
    );

    let account = Account::create(AccountHash::new([1; 32]), NamedKeys::new(), URef::default());
    assert_eq!(
        CasperVm::stored_value_bytes(StoredValue::Account(account)),
        None
    );
}

#[test]
fn parse_error_maps_the_odra_execution_errors() {
    let errors = [
        ExecutionError::UnwrapError,
        ExecutionError::AdditionOverflow,
        ExecutionError::SubtractionOverflow,
        ExecutionError::NonPayable,
        ExecutionError::TransferToContract,
        ExecutionError::ReentrantCall,
        ExecutionError::CannotOverrideKeys,
        ExecutionError::UnknownConstructor,
        ExecutionError::NativeTransferError,
        ExecutionError::IndexOutOfBounds,
        ExecutionError::ZeroAddress,
        ExecutionError::AddressCreationFailed,
        ExecutionError::EarlyEndOfStream,
        ExecutionError::Formatting,
        ExecutionError::LeftOverBytes,
        ExecutionError::OutOfMemory,
        ExecutionError::NotRepresentable,
        ExecutionError::ExceededRecursionDepth,
        ExecutionError::KeyNotFound,
        ExecutionError::CouldNotDeserializeSignature,
        ExecutionError::TypeMismatch,
        ExecutionError::CouldNotSignMessage,
        ExecutionError::EmptyDictionaryName,
        ExecutionError::MissingArg
    ];
    for error in errors {
        assert_eq!(
            parse_error(user_error(error.clone())),
            OdraError::ExecutionError(error)
        );
    }
}

#[test]
fn parse_error_maps_other_user_codes_to_a_generic_user_error() {
    assert_eq!(
        parse_error(engine_state::Error::Exec(ExecError::Revert(
            ApiError::User(7)
        ))),
        OdraError::user(7, CASPER_ERROR_GENERIC_NAME)
    );
    assert_eq!(
        parse_error(user_error(ExecutionError::MissingAddress)),
        OdraError::user(
            ExecutionError::MissingAddress.code(),
            CASPER_ERROR_GENERIC_NAME
        )
    );
}

#[test]
fn parse_error_maps_the_engine_errors() {
    use engine_state::Error;
    assert_eq!(
        parse_error(Error::Exec(ExecError::Revert(ApiError::MissingArgument))),
        OdraError::ExecutionError(ExecutionError::MissingArg)
    );
    assert_eq!(
        parse_error(Error::Exec(ExecError::Revert(ApiError::Mint(0)))),
        OdraError::VmError(VmError::BalanceExceeded)
    );
    assert_eq!(
        parse_error(Error::Exec(ExecError::Revert(ApiError::Mint(1)))),
        OdraError::VmError(VmError::Other(format!(
            "Casper ExecError: {}",
            ExecError::Revert(ApiError::Mint(1))
        )))
    );
    assert_eq!(
        parse_error(Error::Exec(ExecError::InvalidContext)),
        OdraError::VmError(VmError::InvalidContext)
    );
    assert_eq!(
        parse_error(Error::Exec(ExecError::NoSuchMethod("flip".to_string()))),
        OdraError::VmError(VmError::NoSuchMethod("flip".to_string()))
    );
    assert_eq!(
        parse_error(Error::Exec(ExecError::MissingArgument {
            name: "value".to_string()
        })),
        OdraError::ExecutionError(ExecutionError::MissingArg)
    );
    assert_eq!(
        parse_error(Error::RuntimeStackOverflow),
        OdraError::VmError(VmError::Other(format!(
            "Casper EngineStateError: {}",
            Error::RuntimeStackOverflow
        )))
    );
}
