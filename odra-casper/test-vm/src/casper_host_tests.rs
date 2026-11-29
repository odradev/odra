//! Tests of [CasperHost] that need no contract wasm: the offchain functions run on the host
//! against a contract registered with a hand-written entry points caller, and the host's
//! error handling around the VM.
use super::*;
use odra_core::casper_types::bytesrepr::FromBytes;
use odra_core::casper_types::contracts::ContractPackageHash;
use odra_core::casper_types::crypto;
use odra_core::casper_types::{CLValue, Digest};
use odra_core::entry_point_callback::EntryPoint;
use odra_core::{DeployReport, ExecutionEnv};

const FAKE: Address = Address::Contract(ContractPackageHash::new([7; 32]));
const OTHER: Address = Address::Contract(ContractPackageHash::new([8; 32]));

fn host() -> Rc<CasperHost> {
    CasperHost::new(CasperVm::new())
}

fn entry_points() -> Vec<EntryPoint> {
    let mut entry_points: Vec<EntryPoint> = [
        "whoami",
        "args",
        "fail",
        "fail_twice",
        "boom",
        "returns_err",
        "nested",
        "write",
        "nested_fail",
        "nested_mut",
        "nested_paid",
        "nested_then_whoami",
        "balance"
    ]
    .iter()
    .map(|name| EntryPoint::new_offchain(name.to_string(), vec![]))
    .collect();
    entry_points.push(EntryPoint::new("getter".to_string(), vec![]));
    entry_points.push(EntryPoint::new("onchain".to_string(), vec![]));
    entry_points
}

fn dispatch(env: ContractEnv, call_def: CallDef) -> OdraResult<Bytes> {
    let bytes = |value: Vec<u8>| Ok(Bytes::from(value));
    match call_def.entry_point() {
        "whoami" | "getter" => bytes(
            (
                env.caller(),
                env.self_address(),
                env.call_stack(),
                env.get_block_time(),
                env.attached_value()
            )
                .to_bytes()
                .unwrap()
        ),
        "args" => {
            let exec = ExecutionEnv::new(Rc::new(env));
            let x: u32 = exec.get_named_arg("x");
            let y: String = exec.get_named_arg("y");
            bytes((x, y).to_bytes().unwrap())
        }
        "fail" => env.revert(ExecutionError::NonPayable),
        "boom" => panic!("a plain panic"),
        "returns_err" => Err(OdraError::user(42, "returned")),
        "nested" => {
            let inner: WhoAmI =
                env.call_contract(OTHER, CallDef::new("getter", false, RuntimeArgs::new()));
            bytes(inner.to_bytes().unwrap())
        }
        "nested_fail" => {
            let _: Bytes = env.call_contract(
                OTHER,
                CallDef::new("returns_err", false, RuntimeArgs::new())
            );
            unreachable!()
        }
        "nested_mut" => {
            // A getter, but called as mutable: refused before it is looked up.
            let inner: WhoAmI =
                env.call_contract(OTHER, CallDef::new("getter", true, RuntimeArgs::new()));
            bytes(inner.to_bytes().unwrap())
        }
        "nested_paid" => {
            // A getter with tokens attached goes to the VM, which does not know OTHER.
            let call_def =
                CallDef::new("getter", false, RuntimeArgs::new()).with_amount(U512::one());
            let inner: WhoAmI = env.call_contract(OTHER, call_def);
            bytes(inner.to_bytes().unwrap())
        }
        "nested_then_whoami" => {
            let _: WhoAmI =
                env.call_contract(OTHER, CallDef::new("getter", false, RuntimeArgs::new()));
            dispatch(env, CallDef::new("whoami", false, RuntimeArgs::new()))
        }
        "balance" => bytes(env.self_balance().to_bytes().unwrap()),
        "write" => {
            env.set_value(b"key", 1u32);
            unreachable!()
        }
        "hash" => bytes(env.hash(b"odra").to_vec()),
        other => panic!("unexpected entry point {other}")
    }
}

fn register(host: &CasperHost, address: Address, name: &str) {
    host.register_contract(
        address,
        name.to_string(),
        EntryPointsCaller::new(entry_points(), dispatch)
    );
}

fn call(
    host: &CasperHost,
    address: Address,
    entry_point: &str,
    args: RuntimeArgs
) -> OdraResult<Bytes> {
    host.call_contract(&address, CallDef::new(entry_point, false, args), false)
}

type WhoAmI = (Address, Address, Vec<Address>, u64, U512);

fn whoami(bytes: &[u8]) -> WhoAmI {
    let (value, rest) = WhoAmI::from_bytes(bytes).unwrap();
    assert!(rest.is_empty());
    value
}

#[test]
fn an_offchain_function_runs_on_the_host_with_the_caller_on_the_stack() {
    let host = host();
    register(&host, FAKE, "Fake");
    let caller = host.get_account(3);
    host.set_caller(caller);
    host.advance_block_time(1234);

    let result = call(&host, FAKE, "whoami", RuntimeArgs::new()).unwrap();

    let (seen_caller, self_address, stack, time, attached) = whoami(&result);
    assert_eq!(seen_caller, caller);
    assert_eq!(self_address, FAKE);
    assert_eq!(stack, vec![caller, FAKE]);
    assert_eq!(time, 1234);
    assert_eq!(attached, U512::zero());
    // The stack is emptied after the call.
    assert!(host.callstack.borrow().addresses().is_empty());
}

#[test]
fn an_offchain_function_reads_its_arguments() {
    let host = host();
    register(&host, FAKE, "Fake");

    let args = runtime_args! { "x" => 5u32, "y" => "six".to_string() };
    let result = call(&host, FAKE, "args", args).unwrap();
    assert_eq!(
        <(u32, String)>::from_bytes(&result).unwrap().0,
        (5, "six".to_string())
    );

    assert_eq!(
        call(
            &host,
            FAKE,
            "args",
            runtime_args! { "y" => "six".to_string() }
        ),
        Err(OdraError::ExecutionError(ExecutionError::MissingArg))
    );
}

#[test]
fn a_revert_in_an_offchain_function_returns_its_error() {
    let host = host();
    register(&host, FAKE, "Fake");
    assert_eq!(
        call(&host, FAKE, "fail", RuntimeArgs::new()),
        Err(OdraError::ExecutionError(ExecutionError::NonPayable))
    );
    assert!(host.callstack.borrow().addresses().is_empty());
    // The error of one call does not leak into the next one.
    assert_eq!(
        call(&host, FAKE, "boom", RuntimeArgs::new()),
        Err(OdraError::VmError(VmError::Panic))
    );
    assert!(host.callstack.borrow().addresses().is_empty());
    assert!(call(&host, FAKE, "whoami", RuntimeArgs::new()).is_ok());
}

#[test]
fn an_error_returned_by_an_offchain_function_is_passed_on() {
    let host = host();
    register(&host, FAKE, "Fake");
    assert_eq!(
        call(&host, FAKE, "returns_err", RuntimeArgs::new()),
        Err(OdraError::user(42, "returned"))
    );
}

#[test]
fn an_offchain_function_cannot_write() {
    let host = host();
    register(&host, FAKE, "Fake");
    assert_eq!(
        call(&host, FAKE, "write", RuntimeArgs::new()),
        Err(OdraError::VmError(VmError::Panic))
    );
}

#[test]
fn a_nested_getter_runs_on_the_host_with_the_outer_contract_as_caller() {
    let host = host();
    register(&host, FAKE, "Fake");
    register(&host, OTHER, "Other");
    let caller = host.get_account(0);

    let result = call(&host, FAKE, "nested", RuntimeArgs::new()).unwrap();

    let (seen_caller, self_address, stack, _, _) = whoami(&result);
    assert_eq!(seen_caller, FAKE);
    assert_eq!(self_address, OTHER);
    assert_eq!(stack, vec![caller, FAKE, OTHER]);
}

#[test]
fn after_a_nested_call_the_outer_frame_is_current_again() {
    let host = host();
    register(&host, FAKE, "Fake");
    register(&host, OTHER, "Other");
    let caller = host.get_account(0);

    let result = call(&host, FAKE, "nested_then_whoami", RuntimeArgs::new()).unwrap();

    let (seen_caller, self_address, stack, _, _) = whoami(&result);
    assert_eq!(seen_caller, caller);
    assert_eq!(self_address, FAKE);
    assert_eq!(stack, vec![caller, FAKE]);
}

#[test]
fn a_nested_call_with_tokens_goes_to_the_vm() {
    let host = host();
    register(&host, FAKE, "Fake");
    register(&host, OTHER, "Other");
    assert!(call(&host, FAKE, "nested_paid", RuntimeArgs::new()).is_err());
}

#[test]
fn self_balance_is_the_balance_of_the_running_contract() {
    let host = host();
    // An account address stands in for the contract: the VM can tell its balance.
    let (caller, contract) = (host.get_account(0), host.get_account(5));
    register(&host, contract, "Fake");
    host.set_caller(host.get_account(6));
    host.transfer(contract, U512::from(1_000_000_000u64))
        .unwrap();
    host.set_caller(caller);

    let result = call(&host, contract, "balance", RuntimeArgs::new()).unwrap();

    let (balance, _) = U512::from_bytes(&result).unwrap();
    assert_eq!(balance, host.balance_of(&contract));
    assert_ne!(balance, host.balance_of(&caller));
}

#[test]
fn a_nested_error_reverts_the_outer_call() {
    let host = host();
    register(&host, FAKE, "Fake");
    register(&host, OTHER, "Other");
    assert_eq!(
        call(&host, FAKE, "nested_fail", RuntimeArgs::new()),
        Err(OdraError::user(42, "returned"))
    );
    assert_eq!(
        call(&host, FAKE, "nested_mut", RuntimeArgs::new()),
        Err(OdraError::VmError(VmError::Panic))
    );
}

#[test]
fn the_offchain_env_hashes_with_blake2b_and_verifies_signatures() {
    let host = host();
    let env = host.contract_env();
    assert_eq!(env.hash(b"odra"), Digest::hash(b"odra").value());

    let (alice, bob) = (host.get_account(0), host.get_account(1));
    let message = Bytes::from(b"odra".to_vec());
    let signature = host.sign_message(&message, &alice);
    assert!(env.verify_signature(&message, &signature, &host.public_key(&alice)));
    assert!(!env.verify_signature(&message, &signature, &host.public_key(&bob)));
}

#[test]
fn an_onchain_entry_point_of_a_registered_contract_goes_to_the_vm() {
    let host = host();
    register(&host, FAKE, "Fake");
    // There is no such contract in the VM, so the call fails there instead of running here.
    let result = call(&host, FAKE, "onchain", RuntimeArgs::new());
    assert!(result.is_err());
    assert_ne!(result, Err(OdraError::VmError(VmError::Panic)));
    assert!(host.vm.borrow().error().is_some());
}

#[test]
fn registering_again_replaces_the_entry_points() {
    let host = host();
    register(&host, FAKE, "Fake");
    assert!(call(&host, FAKE, "whoami", RuntimeArgs::new()).is_ok());

    // The new version has no offchain functions, so the call goes to the VM.
    let onchain_only = vec![EntryPoint::new("whoami".to_string(), vec![])];
    host.register_contract(
        FAKE,
        "Fake".to_string(),
        EntryPointsCaller::new(onchain_only, dispatch)
    );
    let result = call(&host, FAKE, "whoami", RuntimeArgs::new());
    assert!(result.is_err());
    assert_ne!(result, Err(OdraError::VmError(VmError::Panic)));
}

#[test]
fn an_unregistered_contract_goes_to_the_vm() {
    let host = host();
    let result = call(&host, FAKE, "whoami", RuntimeArgs::new());
    assert!(result.is_err());
    assert_ne!(result, Err(OdraError::VmError(VmError::Panic)));
}

#[test]
fn events_of_an_account_are_refused() {
    let host = host();
    let account = host.get_account(0);
    assert_eq!(
        host.get_event(&account, 0),
        Err(EventError::TriedToQueryEventForNonContract)
    );
    assert_eq!(
        host.get_native_event(&account, 0),
        Err(EventError::TriedToQueryEventForNonContract)
    );
    assert_eq!(
        host.get_events_count(&account),
        Err(EventError::TriedToQueryEventForNonContract)
    );
}

#[test]
fn a_deploy_with_a_missing_wasm_fails_without_registering() {
    let host = host();
    let args = runtime_args! { PACKAGE_HASH_KEY_NAME_ARG => "missing".to_string() };
    let result = host.new_contract(
        "NoSuchContract",
        args.clone(),
        EntryPointsCaller::new(entry_points(), dispatch)
    );
    assert_eq!(result, Err(OdraError::VmError(VmError::Panic)));
    assert!(host.contract_register.borrow().is_empty());

    let result = host.upgrade_contract(
        "NoSuchContract",
        FAKE,
        args,
        EntryPointsCaller::new(entry_points(), dispatch)
    );
    assert_eq!(result, Err(OdraError::VmError(VmError::Panic)));
    assert!(host.contract_register.borrow().is_empty());
}

#[test]
fn the_host_passes_through_to_the_vm() {
    let host = host();
    let (alice, bob) = (host.get_account(0), host.get_account(1));
    assert_eq!(host.caller(), alice);
    host.set_caller(bob);
    assert_eq!(host.caller(), bob);
    assert_eq!(host.vm.borrow().get_caller(), bob);
    assert_eq!(host.get_validator(2), host.vm.borrow().get_validator(2));

    host.advance_block_time(10);
    assert_eq!(host.block_time(), 10);
    assert_eq!(host.auction_delay(), host.vm.borrow_mut().auction_delay());
    assert_eq!(
        host.unbonding_delay(),
        host.vm.borrow_mut().unbonding_delay()
    );
    assert_ne!(host.auction_delay(), host.unbonding_delay());
    host.advance_with_auctions(host.auction_delay() + 1);
    assert_eq!(host.block_time(), 10 + host.auction_delay() + 1);

    let amount = U512::from(1_000_000_000u64);
    host.transfer(alice, amount).unwrap();
    assert_eq!(
        host.balance_of(&alice),
        U512::from(DEFAULT_BALANCE) + amount
    );
    assert_eq!(host.balance_of(&bob), U512::from(DEFAULT_BALANCE) - amount);

    host.take_snapshot();
    host.transfer(alice, amount).unwrap();
    host.restore_snapshot();
    assert_eq!(
        host.balance_of(&alice),
        U512::from(DEFAULT_BALANCE) + amount
    );

    let message = Bytes::from(b"odra".to_vec());
    assert_eq!(
        host.sign_message(&message, &bob),
        host.vm.borrow().sign_message(&message, &bob)
    );
    assert_eq!(host.public_key(&bob), host.vm.borrow().public_key(&bob));
    assert!(host.gas_report().iter().next().is_none());

    let validator = host.get_validator(0);
    assert_eq!(host.delegated_amount(alice, validator), U512::zero());
    host.remove_validator(0);
    assert_eq!(
        host.vm.borrow().removed_validators_for_test(),
        &[host.get_validator(0)]
    );
}

/// The proxy caller session wasm of this crate, by absolute path: the wasm lookup joins the
/// name to `wasm/`, and an absolute name replaces the whole path. As an install it runs and
/// fails, as it misses its arguments, which is all a deploy test without a contract needs.
fn proxy_caller_as_contract() -> String {
    format!(
        "{}/resources/proxy_caller_with_return",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn deploy_args() -> RuntimeArgs {
    runtime_args! { PACKAGE_HASH_KEY_NAME_ARG => "proxy".to_string() }
}

#[test]
fn a_failed_install_reports_the_vm_error_and_charges_the_caller() {
    let host = host();
    let caller = host.get_account(2);
    host.set_caller(caller);
    let name = proxy_caller_as_contract();

    let result = host.new_contract(
        &name,
        deploy_args(),
        EntryPointsCaller::new(entry_points(), dispatch)
    );

    assert_eq!(
        result,
        Err(OdraError::ExecutionError(ExecutionError::MissingArg))
    );
    assert!(host.contract_register.borrow().is_empty());
    assert_eq!(host.vm.borrow().total_gas_used(caller), *DEFAULT_PAYMENT);
    let report: Vec<_> = host.gas_report().into_iter().collect();
    assert_eq!(report.len(), 1);
    assert!(
        matches!(&report[0], DeployReport::WasmDeploy { file_name, gas }
            if *file_name == format!("{name}.wasm") && !gas.is_zero()),
        "{report:?}"
    );
    // The cost is what the install consumed, less than the payment made for it.
    let cost = host.last_call_gas_cost();
    assert!(cost > 0);
    assert!(U512::from(cost) < *DEFAULT_PAYMENT, "{cost}");
    assert!(matches!(&report[0], DeployReport::WasmDeploy { gas, .. } if *gas == U512::from(cost)));
}

#[test]
fn a_failed_upgrade_reports_the_vm_error() {
    let host = host();
    let result = host.upgrade_contract(
        &proxy_caller_as_contract(),
        FAKE,
        deploy_args(),
        EntryPointsCaller::new(entry_points(), dispatch)
    );
    assert_eq!(
        result,
        Err(OdraError::ExecutionError(ExecutionError::MissingArg))
    );
    assert!(host.contract_register.borrow().is_empty());
    assert_eq!(
        host.vm.borrow().total_gas_used(host.get_account(0)),
        *DEFAULT_PAYMENT
    );
}

#[test]
fn a_failed_call_is_charged_and_reported() {
    let host = host();
    let caller = host.get_account(4);
    host.set_caller(caller);
    let call_def = CallDef::new("anything", true, RuntimeArgs::new());

    assert!(host.call_contract(&FAKE, call_def.clone(), false).is_err());
    assert!(host.call_contract(&FAKE, call_def, true).is_err());

    assert_eq!(
        host.vm.borrow().total_gas_used(caller),
        *DEFAULT_PAYMENT * 2
    );
    let report: Vec<_> = host.gas_report().into_iter().collect();
    assert_eq!(report.len(), 2);
    // The direct call fails at once, the proxy runs its session code first and costs more.
    let gas = |entry: &DeployReport| match entry {
        DeployReport::ContractCall { gas, .. } => *gas,
        other => panic!("{other:?}")
    };
    assert!(gas(&report[0]) < gas(&report[1]), "{report:?}");
    assert!(report.iter().all(|entry| matches!(entry,
        DeployReport::ContractCall { contract_address, call_def, .. }
            if *contract_address == FAKE && call_def.entry_point() == "anything")));
}

#[test]
fn an_error_of_an_earlier_call_does_not_leak_into_a_later_panic() {
    let host = host();
    let call_def = CallDef::new("anything", true, RuntimeArgs::new());
    assert!(host.call_contract(&FAKE, call_def.clone(), false).is_err());
    assert!(host.vm.borrow().error().is_some());

    // An account is not callable: the VM panics before it executes anything.
    let account = host.get_account(1);
    assert_eq!(
        host.call_contract(&account, call_def.clone(), false),
        Err(OdraError::VmError(VmError::Panic))
    );

    assert!(host.call_contract(&FAKE, call_def, false).is_err());
    // A missing wasm file panics before the deploy executes.
    let result = host.new_contract(
        "NoSuchContract",
        deploy_args(),
        EntryPointsCaller::new(entry_points(), dispatch)
    );
    assert_eq!(result, Err(OdraError::VmError(VmError::Panic)));
}

fn offchain_env() -> Rc<RefCell<CasperOffchainContractEnv>> {
    CasperOffchainContractEnv::new(
        CasperVm::new(),
        Default::default(),
        Default::default(),
        Default::default()
    )
}

type Refusal = Box<dyn FnOnce(&CasperOffchainContractEnv)>;

fn refusal(f: impl FnOnce(&CasperOffchainContractEnv)) -> String {
    let env = offchain_env();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&env.borrow())));
    let payload = result.expect_err("an offchain write must panic");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}

#[test]
fn an_offchain_function_cannot_change_anything() {
    use odra_core::ContractContext;
    let value = || CLValue::from_t(1u32).unwrap();
    let validator = || host().get_validator(0);
    let to = Address::Contract(ContractPackageHash::new([1; 32]));
    let cases: Vec<(&str, Refusal)> = vec![
        (
            "write the state",
            Box::new(|e| e.set_value(b"k", Bytes::new()))
        ),
        (
            "write a named key",
            Box::new(move |e| e.set_named_value("n", value()))
        ),
        (
            "write a dictionary",
            Box::new(move |e| e.set_dictionary_value("d", b"k", value()))
        ),
        (
            "remove a dictionary",
            Box::new(|e| e.remove_dictionary("d"))
        ),
        ("create a dictionary", Box::new(|e| e.init_dictionary("d"))),
        ("emit an event", Box::new(|e| e.emit_event(&Bytes::new()))),
        (
            "emit a native event",
            Box::new(|e| e.emit_native_event(&Bytes::new()))
        ),
        (
            "transfer tokens",
            Box::new(move |e| e.transfer_tokens(&to, &U512::one()))
        ),
        (
            "cannot delegate",
            Box::new(move |e| e.delegate(validator(), U512::one()))
        ),
        (
            "cannot undelegate",
            Box::new(move |e| e.undelegate(validator(), U512::one()))
        ),
        (
            "no transaction to seed it",
            Box::new(|e| {
                e.pseudorandom_bytes();
            })
        ),
    ];
    for (expected, case) in cases {
        let message = refusal(case);
        assert!(
            message.contains(expected),
            "{message:?} should say {expected:?}"
        );
    }
}

#[test]
fn an_offchain_function_sees_no_validator_info() {
    use odra_core::ContractContext;
    let env = offchain_env();
    let validator = host().get_validator(0);
    assert!(env.borrow().get_validator_info(validator).is_none());
}

#[test]
fn an_offchain_revert_names_the_error_and_the_entry_point() {
    use odra_core::ContractContext;
    let callstack: Rc<RefCell<Callstack>> = Default::default();
    let error: Rc<RefCell<Option<OdraError>>> = Default::default();
    let env = CasperOffchainContractEnv::new(
        CasperVm::new(),
        callstack.clone(),
        Default::default(),
        error.clone()
    );
    callstack
        .borrow_mut()
        .push(CallstackElement::new_contract_call(
            "Fake".to_string(),
            FAKE,
            CallDef::new("spend", false, RuntimeArgs::new())
        ));

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        env.borrow()
            .revert(OdraError::ExecutionError(ExecutionError::NonPayable))
    }));

    let payload = result.unwrap_err();
    let message = payload.downcast_ref::<String>().unwrap();
    assert!(message.contains("NonPayable"), "{message}");
    assert!(message.ends_with("::spend"), "{message}");
    assert_eq!(
        *error.borrow(),
        Some(OdraError::ExecutionError(ExecutionError::NonPayable))
    );
}
