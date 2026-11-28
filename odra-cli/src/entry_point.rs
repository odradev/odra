#![allow(dead_code)]
use clap::ArgMatches;
use odra::prelude::{Address, OdraError};
use odra::schema::{
    casper_contract_schema::{Entrypoint, NamedCLType},
    codec::CustomTypeSet
};
use odra::VmError;
use odra::{casper_types::U512, host::HostEnv, CallDef};

use crate::cmd::args::{read_arg, Arg, ArgsError, ARG_PRINT_EVENTS};
use crate::container;
use crate::container::ContractProvider;

pub(crate) mod cmd_args;
pub(crate) mod factory;
pub(crate) mod runtime_args;
mod utils;

#[derive(Debug, thiserror::Error)]
pub enum CallError {
    #[error("Calling {package_name}::{method} failed with: {message}")]
    ExecutionError {
        package_name: String,
        method: String,
        message: String
    },
    #[error(transparent)]
    ArgsError(#[from] ArgsError),
    #[error(transparent)]
    TypesError(#[from] odra_schema::codec::Error),
    #[error("Contract not found")]
    ContractNotFound,
    #[error(transparent)]
    ContractError(#[from] container::ContractError),
    #[error("Entry point '{entry_point}' not found in contract '{contract_name}'")]
    EntryPointNotFound {
        entry_point: String,
        contract_name: String
    },
    #[error("No entry point found in contract '{contract_name}'")]
    NoEntryPointFound { contract_name: String },
    #[error("Invalid gas value: {0}")]
    InvalidGasValue(String),
    #[error("Decoding error: {0}")]
    DecodingError(#[from] odra_schema::codec::DecodeError),
    #[error("Invalid arg value: {0:?}")]
    CLValueError(odra::casper_types::CLValueError)
}

/// The outcome of a contract call: the decoded return value plus any events captured when
/// `--print-events` was set on a mutable call. Building this instead of printing inline keeps
/// `--json` output clean — rendering is left entirely to the command layer.
pub(crate) struct CallOutcome {
    /// The decoded return value, or an empty string when the entry point returns nothing.
    pub result: String,
    /// Events captured during the call, grouped by contract. Empty unless `--print-events` was set.
    pub events: Vec<ContractEvents>
}

/// Events emitted by a single contract during a `--print-events` mutable call.
#[derive(serde_derive::Serialize)]
pub(crate) struct ContractEvents {
    pub contract: String,
    pub events: Vec<String>
}

/// Calls `entry_point` of the contract `contract_name`. For a factory (`is_factory`) the call
/// carries the `odra_cfg_*` arguments its generated ref would add.
pub fn call<T: ContractProvider>(
    env: &HostEnv,
    contract_name: &str,
    entry_point: &Entrypoint,
    is_factory: bool,
    args: &ArgMatches,
    types: &CustomTypeSet,
    contract_provider: &T
) -> Result<CallOutcome, CallError> {
    let amount = read_arg::<U512>(args, Arg::AttachedValue).unwrap_or_default();

    let mut runtime_args = runtime_args::compose(entry_point, args, types)?;
    if is_factory {
        factory::insert_cfg_args(&entry_point.name, &mut runtime_args)
            .map_err(CallError::CLValueError)?;
    }
    let contract_address = contract_provider
        .address_by_name(contract_name)
        .ok_or(CallError::ContractNotFound)?;

    let method = &entry_point.name;
    let is_mut = entry_point.is_mutable;
    let ty = &entry_point.return_ty;
    let call_def = CallDef::new(method, is_mut, runtime_args).with_amount(amount);
    let use_proxy = ty.0 != NamedCLType::Unit || !call_def.amount().is_zero();

    if is_mut {
        let gas = read_arg(args, Arg::Gas).ok_or(CallError::InvalidGasValue(
            "Failed to read gas value. Use --gas <value> to specify it.".to_string()
        ))?;
        env.set_gas(gas);
    }

    let print_events = is_mut && args.get_flag(ARG_PRINT_EVENTS);
    env.set_captures_events(print_events);
    let bytes = env
        .raw_call_contract(contract_address, call_def, use_proxy)
        .map_err(|e| CallError::ExecutionError {
            package_name: contract_name.to_string(),
            method: method.to_string(),
            message: match e {
                OdraError::VmError(VmError::Other(msg)) => msg,
                _ => format!("{:?}", e)
            }
        })?;

    let events = if print_events {
        collect_events(env, contract_provider, types, contract_address)?
    } else {
        Vec::new()
    };

    let result = odra_schema::codec::decode(bytes.inner_bytes(), ty, types)?;
    Ok(CallOutcome {
        result: result.0,
        events
    })
}

/// Collects and decodes the events captured during the last call, grouped by contract.
fn collect_events<T: ContractProvider>(
    env: &HostEnv,
    contract_provider: &T,
    types: &CustomTypeSet,
    contract_address: Address
) -> Result<Vec<ContractEvents>, CallError> {
    let call_result = env.last_call_result(contract_address).raw_call_result();

    let mut grouped = Vec::new();
    for deployed_contract in contract_provider.all_contracts() {
        let events = call_result.contract_events(&deployed_contract.address());
        if events.is_empty() {
            continue;
        }
        let decoded = events
            .iter()
            .map(|event| odra_schema::codec::decode_event(event, types))
            .collect::<Result<Vec<_>, _>>()?;
        grouped.push(ContractEvents {
            contract: deployed_contract.key_name(),
            events: decoded
        });
    }
    Ok(grouped)
}

#[cfg(test)]
mod tests {
    use clap::Command;
    use odra::host::{Deployer, NoArgs};
    use odra::prelude::Addressable;
    use odra::schema::{SchemaCustomTypes, SchemaEntrypoints};

    use super::*;
    use crate::container::ContractsData;
    use crate::test_utils::{
        RecordingHost, TestContract, TestCounterFactory, TestEmitter, TestEmitterHostRef
    };
    use crate::DeployedContractsContainer;

    fn types<T: SchemaCustomTypes>() -> CustomTypeSet {
        T::schema_types().into_iter().flatten().collect()
    }

    /// Calls `entry_point` of the contract `T` registered as `contract_name` with `argv`, parsed
    /// like the `contract` command parses them.
    fn call_with<T: SchemaEntrypoints + SchemaCustomTypes>(
        env: &HostEnv,
        container: &DeployedContractsContainer,
        contract_name: &str,
        argv: &[&str]
    ) -> Result<CallOutcome, CallError> {
        let entry_point = T::schema_entrypoints()
            .into_iter()
            .find(|ep| ep.name == argv[0])
            .unwrap();
        let types = types::<T>();
        let mut cmd = Command::new(argv[0].to_string())
            .args(cmd_args::entry_point_args(&entry_point, &types))
            .arg(Arg::AttachedValue);
        if entry_point.is_mutable {
            cmd = cmd.arg(Arg::Gas).arg(Arg::PrintEvents);
        }
        let args = cmd.try_get_matches_from(argv).unwrap();
        let is_factory = factory::is_factory(&T::schema_entrypoints());
        call(
            env,
            contract_name,
            &entry_point,
            is_factory,
            &args,
            &types,
            container
        )
    }

    /// A container with a `TestContract` and a `TestEmitter` registered as `Emitter`.
    fn deployed(env: &HostEnv) -> (DeployedContractsContainer, TestEmitterHostRef) {
        let contract = TestContract::deploy(env, NoArgs);
        let emitter = TestEmitter::deploy(env, NoArgs);
        let mut data = ContractsData::default();
        data.add_contract::<TestContract>(contract.address(), None)
            .unwrap();
        data.add_contract::<TestEmitter>(emitter.address(), Some("Emitter".to_string()))
            .unwrap();
        (crate::test_utils::container_with_data(data), emitter)
    }

    #[test]
    fn view_call_returns_the_decoded_value_through_the_proxy() {
        let (host, env) = RecordingHost::env();
        let (container, _) = deployed(&env);
        let outcome = call_with::<TestContract>(
            &env,
            &container,
            "TestContract",
            &["add", "--x", "5", "--y", "10"]
        )
        .unwrap();
        assert_eq!(outcome.result, "15");
        assert!(outcome.events.is_empty());
        assert_eq!(*host.calls.borrow(), vec![("add".to_string(), true)]);
        assert!(host.gas.borrow().is_empty());
    }

    #[test]
    fn mutable_call_without_value_sets_the_gas_and_skips_the_proxy() {
        let (host, env) = RecordingHost::env();
        let (container, _) = deployed(&env);
        let outcome = call_with::<TestContract>(
            &env,
            &container,
            "TestContract",
            &["mutable", "--gas", "3 cspr"]
        )
        .unwrap();
        assert_eq!(outcome.result, "");
        assert_eq!(*host.calls.borrow(), vec![("mutable".to_string(), false)]);
        assert_eq!(*host.gas.borrow(), vec![3_000_000_000]);
    }

    #[test]
    fn attached_value_is_sent_through_the_proxy() {
        let (host, env) = RecordingHost::env();
        let (container, _) = deployed(&env);
        let address = container.address_by_name("TestContract").unwrap();
        call_with::<TestContract>(
            &env,
            &container,
            "TestContract",
            &["deposit", "--gas", "3 cspr", "--attached_value", "1000"]
        )
        .unwrap();
        assert_eq!(*host.calls.borrow(), vec![("deposit".to_string(), true)]);
        assert_eq!(env.balance_of(&address), U512::from(1000));
    }

    #[test]
    fn mutable_call_needs_the_gas() {
        let (_, env) = RecordingHost::env();
        let (container, _) = deployed(&env);
        let entry_point = TestContract::schema_entrypoints()
            .into_iter()
            .find(|ep| ep.name == "mutable")
            .unwrap();
        // Parsed without the `--gas` the command requires.
        let args = Command::new("mutable")
            .arg(Arg::AttachedValue)
            .arg(Arg::Gas)
            .mut_arg(crate::cmd::args::ARG_GAS, |gas| gas.required(false))
            .arg(Arg::PrintEvents)
            .get_matches_from(["mutable"]);
        let err = call(
            &env,
            "TestContract",
            &entry_point,
            false,
            &args,
            &CustomTypeSet::new(),
            &container
        )
        .err()
        .unwrap();
        assert!(matches!(err, CallError::InvalidGasValue(_)), "{err:?}");
    }

    #[test]
    fn events_are_printed_only_when_asked_for() {
        let (_, env) = RecordingHost::env();
        let (container, _) = deployed(&env);
        let outcome = call_with::<TestEmitter>(
            &env,
            &container,
            "Emitter",
            &["note", "--value", "7", "--gas", "3 cspr", "--print-events"]
        )
        .unwrap();
        assert_eq!(outcome.result, "14");
        assert_eq!(outcome.events.len(), 1);
        assert_eq!(outcome.events[0].contract, "Emitter");
        assert_eq!(outcome.events[0].events.len(), 1);
        assert_eq!(outcome.events[0].events, vec!["'Noted':\n  'value': 7\n"]);

        let outcome = call_with::<TestEmitter>(
            &env,
            &container,
            "Emitter",
            &["note", "--value", "7", "--gas", "3 cspr"]
        )
        .unwrap();
        assert!(outcome.events.is_empty());
    }

    #[test]
    fn failed_call_names_the_contract_the_method_and_the_error() {
        let (_, env) = RecordingHost::env();
        let (container, _) = deployed(&env);
        let err =
            call_with::<TestEmitter>(&env, &container, "Emitter", &["refuse", "--gas", "3 cspr"])
                .err()
                .unwrap();
        let CallError::ExecutionError {
            package_name,
            method,
            message
        } = err
        else {
            panic!("expected an execution error, got {err:?}")
        };
        assert_eq!(package_name, "Emitter");
        assert_eq!(method, "refuse");
        assert!(message.contains("7"), "{message}");
    }

    #[test]
    fn factory_call_carries_the_cfg_args() {
        let (host, env) = RecordingHost::env();
        let factory = TestCounterFactory::deploy(&env, NoArgs);
        let container = crate::test_utils::contracts_container_with::<TestCounterFactory>(
            factory.address(),
            None
        );
        let outcome = call_with::<TestCounterFactory>(
            &env,
            &container,
            "TestCounterFactory",
            &[
                "new_contract",
                "--contract_name",
                "FromTen",
                "--value",
                "10",
                "--gas",
                "3 cspr"
            ]
        );
        assert!(outcome.is_ok(), "{:?}", outcome.err());
        assert_eq!(host.calls.borrow()[0].0, "new_contract");
        let args = &host.call_args.borrow()[0];
        assert_eq!(
            args.get(odra::consts::PACKAGE_HASH_KEY_NAME_ARG).cloned(),
            Some(odra::casper_types::CLValue::from_t("FromTen".to_string()).unwrap())
        );
    }
}
