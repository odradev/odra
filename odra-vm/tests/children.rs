//! `Children`, the submodule of a factory with its own logic, on OdraVM: the factory and its
//! child are written by hand, as `#[odra::module(factory_of = ..)]` and
//! `#[odra::module(factory = ..)]` will generate them.

use odra_core::casper_types::bytesrepr::{Bytes, FromBytes, ToBytes};
use odra_core::casper_types::{runtime_args, CLTyped, RuntimeArgs};
use odra_core::entry_point_callback::{Argument, EntryPoint, EntryPointsCaller};
use odra_core::factory::{ChildCode, ChildDeployed, ChildUpgraded, Children, FactoryChild};
use odra_core::host::HostEnv;
use odra_core::module::{ModuleComponent, SubModule};
use odra_core::prelude::*;
use odra_core::{CallDef, ContractEnv};
use odra_vm::{OdraVm, OdraVmHost};

/// The child: `init(value)` stores the value and its caller, `upgrade(bonus)` adds the bonus
/// and stores its caller.
struct Counter;

struct CounterInitArgs {
    value: u32
}

impl From<CounterInitArgs> for RuntimeArgs {
    fn from(args: CounterInitArgs) -> Self {
        runtime_args! { "value" => args.value }
    }
}

struct CounterUpgradeArgs {
    bonus: u32
}

impl From<CounterUpgradeArgs> for RuntimeArgs {
    fn from(args: CounterUpgradeArgs) -> Self {
        runtime_args! { "bonus" => args.bonus }
    }
}

impl FactoryChild for Counter {
    const KIND: &'static str = "Counter";
    type InitArgs = CounterInitArgs;
    type UpgradeArgs = CounterUpgradeArgs;

    fn child_code() -> ChildCode {
        ChildCode::native(Self::KIND, counter, BTreeMap::new)
    }
}

const VALUE: &[u8] = b"value";
const INIT_CALLER: &[u8] = b"init_caller";
const UPGRADE_CALLER: &[u8] = b"upgrade_caller";

fn counter() -> EntryPointsCaller {
    let entry_points = vec![
        EntryPoint::new(String::from("init"), vec![arg::<u32>("value")]),
        EntryPoint::new(String::from("upgrade"), vec![arg::<u32>("bonus")]),
        EntryPoint::new(String::from("value"), vec![]),
    ];
    EntryPointsCaller::new(entry_points, |env: ContractEnv, call_def| {
        match call_def.entry_point() {
            "init" => {
                let value: u32 = call_def.get("value").unwrap();
                if value == 0 {
                    env.revert(OdraError::user(1, "zero"));
                }
                env.set_value(VALUE, value);
                env.set_value(INIT_CALLER, env.caller());
                unit()
            }
            "upgrade" => {
                let bonus: u32 = call_def.get("bonus").unwrap();
                let value: u32 = env.get_value(VALUE).unwrap_or_default();
                env.set_value(VALUE, value + bonus);
                env.set_value(UPGRADE_CALLER, env.caller());
                unit()
            }
            "value" => ret(env.get_value::<u32>(VALUE).unwrap_or_default()),
            _ => unit()
        }
    })
}

/// The factory: an entry point per `Children` function, checking no access, and a legacy
/// `new_contract` as `factory = on` generates it.
fn factory() -> EntryPointsCaller {
    let entry_points = [
        "create",
        "migrate",
        "child",
        "names",
        "len",
        "legacy_create"
    ]
    .into_iter()
    .map(|name| EntryPoint::new(String::from(name), vec![]))
    .collect();
    EntryPointsCaller::new(entry_points, |env: ContractEnv, call_def| {
        let mut children = SubModule::<Children<Counter>>::instance(Rc::new(env.clone()), 1);
        let name = || call_def.get::<String>("name").unwrap();
        match call_def.entry_point() {
            "create" => ret(children.deploy(
                &name(),
                CounterInitArgs {
                    value: call_def.get("value").unwrap()
                }
            )),
            "migrate" => ret(children.upgrade(
                &name(),
                CounterUpgradeArgs {
                    bonus: call_def.get("bonus").unwrap()
                }
            )),
            "child" => ret(children.get(&name())),
            "names" => ret(children.names(
                call_def.get("offset").unwrap(),
                call_def.get("limit").unwrap()
            )),
            "len" => ret(children.len()),
            "legacy_create" => {
                let args = runtime_args! { "value" => call_def.get::<u32>("value").unwrap() };
                ret(env.new_child_contract(&name(), args, counter)?.0)
            }
            _ => unit()
        }
    })
}

fn arg<T: odra_core::args::EntrypointArgument>(name: &str) -> Argument {
    Argument::new::<T>(String::from(name))
}

fn unit() -> OdraResult<Bytes> {
    ret(())
}

fn ret<T: ToBytes>(value: T) -> OdraResult<Bytes> {
    Ok(Bytes::from(value.to_bytes().unwrap()))
}

fn setup() -> (HostEnv, Address) {
    let env = HostEnv::new(OdraVmHost::new(OdraVm::new()));
    let factory = env
        .new_contract("Factory", RuntimeArgs::new(), factory())
        .unwrap();
    (env, factory)
}

fn call<T: FromBytes + CLTyped>(
    env: &HostEnv,
    address: Address,
    entry_point: &str,
    args: RuntimeArgs
) -> OdraResult<T> {
    env.call_contract(address, CallDef::new(entry_point, true, args))
}

fn create(env: &HostEnv, factory: Address, name: &str, value: u32) -> OdraResult<Address> {
    call(
        env,
        factory,
        "create",
        runtime_args! { "name" => name, "value" => value }
    )
}

fn migrate(env: &HostEnv, factory: Address, name: &str, bonus: u32) -> OdraResult<Address> {
    call(
        env,
        factory,
        "migrate",
        runtime_args! { "name" => name, "bonus" => bonus }
    )
}

fn value(env: &HostEnv, counter: Address) -> u32 {
    call(env, counter, "value", RuntimeArgs::new()).unwrap()
}

fn stored<T: FromBytes>(env: &HostEnv, address: Address, key: &[u8]) -> Option<T> {
    env.get_storage_value(&address, key)
        .map(|bytes| T::from_bytes(&bytes).unwrap().0)
}

fn len(env: &HostEnv, factory: Address) -> u32 {
    call(env, factory, "len", RuntimeArgs::new()).unwrap()
}

#[test]
fn deploy_runs_init_as_the_factory() {
    let (env, factory) = setup();
    env.set_caller(env.get_account(1));

    let counter = create(&env, factory, "alice", 10).unwrap();

    assert!(env.last_call_result(factory).emitted_event(ChildDeployed {
        kind: String::from("Counter"),
        name: String::from("alice"),
        address: counter
    }));
    assert_eq!(value(&env, counter), 10);
    assert_eq!(stored::<Address>(&env, counter, INIT_CALLER), Some(factory));
    let child: Option<Address> =
        call(&env, factory, "child", runtime_args! { "name" => "alice" }).unwrap();
    assert_eq!(child, Some(counter));
    assert_eq!(len(&env, factory), 1);
}

#[test]
fn deploy_refuses_taken_invalid_and_reserved_names() {
    let (env, factory) = setup();
    create(&env, factory, "alice", 1).unwrap();

    let error = |code: ExecutionError| Err(OdraError::ExecutionError(code));
    assert_eq!(
        create(&env, factory, "alice", 2),
        error(ExecutionError::ChildNameTaken)
    );
    assert_eq!(
        create(&env, factory, "", 2),
        error(ExecutionError::InvalidChildName)
    );
    assert_eq!(
        create(&env, factory, &"a".repeat(65), 2),
        error(ExecutionError::InvalidChildName)
    );
    for reserved in ["state", "__events", "x_access_token"] {
        assert_eq!(
            create(&env, factory, reserved, 2),
            error(ExecutionError::CannotOverrideKeys)
        );
    }
    assert!(create(&env, factory, &"a".repeat(64), 2).is_ok());
    assert_eq!(len(&env, factory), 2);
}

#[test]
fn reverted_init_deploys_nothing() {
    let (env, factory) = setup();

    assert_eq!(
        create(&env, factory, "zero", 0),
        Err(OdraError::user(1, "zero"))
    );

    let child: Option<Address> =
        call(&env, factory, "child", runtime_args! { "name" => "zero" }).unwrap();
    assert_eq!(child, None);
    assert_eq!(len(&env, factory), 0);
    assert!(create(&env, factory, "zero", 1).is_ok());
}

#[test]
fn upgrade_runs_upgrade_as_the_factory_for_any_caller() {
    let (env, factory) = setup();
    let counter = create(&env, factory, "alice", 10).unwrap();

    // Not the account that deployed the factory: the factory decides who may migrate.
    env.set_caller(env.get_account(2));
    assert_eq!(migrate(&env, factory, "alice", 5), Ok(counter));

    assert!(env.last_call_result(factory).emitted_event(ChildUpgraded {
        kind: String::from("Counter"),
        name: String::from("alice"),
        address: counter
    }));
    assert_eq!(value(&env, counter), 15);
    assert_eq!(
        stored::<Address>(&env, counter, UPGRADE_CALLER),
        Some(factory)
    );
    assert_eq!(len(&env, factory), 1);
}

#[test]
fn upgrade_of_an_unknown_child_reverts() {
    let (env, factory) = setup();

    assert_eq!(
        migrate(&env, factory, "nobody", 1),
        Err(OdraError::ExecutionError(ExecutionError::UnknownChild))
    );
}

#[test]
fn upgrade_adopts_a_child_of_a_generated_factory() {
    let (env, factory) = setup();
    let legacy: Address = call(
        &env,
        factory,
        "legacy_create",
        runtime_args! { "name" => "old", "value" => 7u32 }
    )
    .unwrap();
    assert_eq!(len(&env, factory), 0);

    assert_eq!(migrate(&env, factory, "old", 3), Ok(legacy));

    assert_eq!(value(&env, legacy), 10);
    assert_eq!(len(&env, factory), 1);
    // A second upgrade does not count it twice.
    migrate(&env, factory, "old", 1).unwrap();
    assert_eq!(len(&env, factory), 1);
}

#[test]
fn names_come_in_deployment_order_and_batches() {
    let (env, factory) = setup();
    for name in ["a", "b", "c"] {
        create(&env, factory, name, 1).unwrap();
    }
    let names = |offset: u32, limit: u32| -> Vec<String> {
        call(
            &env,
            factory,
            "names",
            runtime_args! { "offset" => offset, "limit" => limit }
        )
        .unwrap()
    };

    assert_eq!(names(0, 2), vec!["a", "b"]);
    assert_eq!(names(2, 2), vec!["c"]);
    assert_eq!(names(3, 2), Vec::<String>::new());
    assert_eq!(names(1, u32::MAX), vec!["b", "c"]);
}
