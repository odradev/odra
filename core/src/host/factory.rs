//! Entry points of a factory contract run natively by the host (OdraVM).
//!
//! A factory compiled to Wasm deploys and upgrades its children on its own; these functions are
//! what the entry points caller generated for a factory module runs instead.

use crate::entry_point_callback::EntryPointsCallerFn;
use crate::prelude::*;
use crate::{utils, CallDef, ContractEnv, ExecutionEnv, VmError};
use casper_event_standard::EventInstance;
use casper_types::bytesrepr::{Bytes, FromBytes, ToBytes};
use casper_types::RuntimeArgs;

const CONTRACT_NAME_ARG: &str = "contract_name";
const BATCH_ARGS_ARG: &str = "args";

/// Runs the `new_contract` entry point: deploys a child contract named by the `contract_name`
/// argument, initialized with the rest of the call arguments, and emits the event `event`
/// builds from the name and the address of the child.
///
/// Returns the serialized address and access URef of the child.
pub fn new_contract<E: ToBytes + EventInstance>(
    env: &ContractEnv,
    call_def: &CallDef,
    child: EntryPointsCallerFn,
    event: fn(String, Address) -> E
) -> OdraResult<Bytes> {
    let name: String = execution_env(env).get_named_arg(CONTRACT_NAME_ARG);
    let (address, access) = env.new_child_contract(&name, call_def.args().clone(), child)?;
    env.emit_event(event(name, address));
    utils::try_serialize(&(address, access))
}

/// Runs the `upgrade_child_contract` entry point: upgrades the child contract named by the
/// `contract_name` argument, passing it the rest of the call arguments, and emits the event
/// `event` builds from the name and the address of the child.
pub fn upgrade_child_contract<E: ToBytes + EventInstance>(
    env: &ContractEnv,
    call_def: &CallDef,
    child: EntryPointsCallerFn,
    event: fn(String, Address) -> E
) -> OdraResult<Bytes> {
    let name: String = execution_env(env).get_named_arg(CONTRACT_NAME_ARG);
    let address = env
        .upgrade_child_contract(&name, call_def.args().clone(), child)?
        .ok_or(OdraError::VmError(VmError::InvalidContractAddress))?;
    env.emit_event(event(name, address));
    utils::try_serialize(&())
}

/// Runs the `batch_upgrade_child_contract` entry point: upgrades every child contract named in
/// the `args` argument with its upgrade arguments. Names the factory does not know are skipped.
pub fn batch_upgrade_child_contract<E: ToBytes + EventInstance>(
    env: &ContractEnv,
    _call_def: &CallDef,
    child: EntryPointsCallerFn,
    event: fn(String, Address) -> E
) -> OdraResult<Bytes> {
    let args: BTreeMap<String, Bytes> = execution_env(env).get_named_arg(BATCH_ARGS_ARG);
    for (name, args_bytes) in args {
        let (upgrade_args, _) = RuntimeArgs::from_bytes(&args_bytes)
            .map_err(|err| OdraError::ExecutionError(err.into()))?;
        if let Some(address) = env.upgrade_child_contract(&name, upgrade_args, child)? {
            env.emit_event(event(name, address));
        }
    }
    utils::try_serialize(&())
}

/// The execution environment of the factory's call, which reads the named arguments of the call
/// the way a generated entry point does: a missing or malformed one reverts.
fn execution_env(env: &ContractEnv) -> ExecutionEnv {
    ExecutionEnv::new(Rc::new(env.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry_point_callback::EntryPointsCaller;
    use crate::test_context::{bytes_of, contract, with_context, MemoryContext};
    use casper_types::URef;

    #[derive(Debug, PartialEq, casper_event_standard::Event)]
    struct ChildChanged {
        name: String,
        address: Address
    }

    fn changed(name: String, address: Address) -> ChildChanged {
        ChildChanged { name, address }
    }

    fn child() -> EntryPointsCaller {
        EntryPointsCaller::new(vec![], |_, _| Ok(Bytes::new()))
    }

    fn args(name: &str, x: u32) -> RuntimeArgs {
        let mut args = RuntimeArgs::new();
        args.insert(CONTRACT_NAME_ARG, String::from(name)).unwrap();
        args.insert("x", x).unwrap();
        args
    }

    /// A factory called with `contract_name` set to `name`, whose child `a` lives at contract 5.
    fn factory(
        named_args: BTreeMap<String, Bytes>
    ) -> (Rc<ContractEnv>, Rc<RefCell<MemoryContext>>) {
        with_context(MemoryContext {
            named_args,
            child_addresses: BTreeMap::from([(String::from("a"), contract(5))]),
            ..Default::default()
        })
    }

    fn named_name(name: &str) -> BTreeMap<String, Bytes> {
        BTreeMap::from([(
            String::from("contract_name"),
            Bytes::from(String::from(name).to_bytes().unwrap())
        )])
    }

    #[test]
    fn new_contract_deploys_the_named_child_and_emits_the_event() {
        let (env, ctx) = factory(named_name("a"));
        let call_def = CallDef::new("new_contract", true, args("a", 1));

        let bytes = new_contract(&env, &call_def, child, changed).unwrap();

        let (address, _): (Address, URef) =
            casper_types::bytesrepr::deserialize_from_slice(bytes).unwrap();
        assert_eq!(address, contract(5));
        let ctx = ctx.borrow();
        assert_eq!(
            ctx.children.borrow().clone(),
            vec![(String::from("a"), args("a", 1))]
        );
        assert_eq!(
            ctx.events.borrow().clone(),
            vec![bytes_of(&changed(String::from("a"), contract(5)))]
        );
    }

    #[test]
    fn upgrade_child_contract_upgrades_the_named_child_and_emits_the_event() {
        let (env, ctx) = factory(named_name("a"));
        let call_def = CallDef::new("upgrade_child_contract", true, args("a", 2));

        let bytes = upgrade_child_contract(&env, &call_def, child, changed).unwrap();

        assert_eq!(bytes, utils::serialize(&()));
        let ctx = ctx.borrow();
        assert_eq!(
            ctx.upgraded.borrow().clone(),
            vec![(String::from("a"), args("a", 2))]
        );
        assert_eq!(
            ctx.events.borrow().clone(),
            vec![bytes_of(&changed(String::from("a"), contract(5)))]
        );
    }

    #[test]
    fn upgrading_an_unknown_child_fails() {
        let (env, ctx) = factory(named_name("b"));
        let call_def = CallDef::new("upgrade_child_contract", true, args("b", 2));

        let result = upgrade_child_contract(&env, &call_def, child, changed);

        assert_eq!(
            result,
            Err(OdraError::VmError(VmError::InvalidContractAddress))
        );
        assert!(ctx.borrow().events.borrow().is_empty());
    }

    #[test]
    fn batch_upgrade_upgrades_every_child_with_its_args_and_emits_for_the_known_ones() {
        let batch: BTreeMap<String, Bytes> = BTreeMap::from([
            (
                String::from("a"),
                Bytes::from(args("a", 3).to_bytes().unwrap())
            ),
            (
                String::from("b"),
                Bytes::from(args("b", 4).to_bytes().unwrap())
            )
        ]);
        let named =
            BTreeMap::from([(String::from("args"), Bytes::from(batch.to_bytes().unwrap()))]);
        let (env, ctx) = factory(named);
        let call_def = CallDef::new("batch_upgrade_child_contract", true, RuntimeArgs::new());

        batch_upgrade_child_contract(&env, &call_def, child, changed).unwrap();

        let ctx = ctx.borrow();
        assert_eq!(
            ctx.upgraded.borrow().clone(),
            vec![
                (String::from("a"), args("a", 3)),
                (String::from("b"), args("b", 4)),
            ]
        );
        assert_eq!(
            ctx.events.borrow().clone(),
            vec![bytes_of(&changed(String::from("a"), contract(5)))]
        );
    }
}
