use anyhow::Result;
use clap::{ArgAction, ArgMatches, Command};
use odra::contract_def::HasIdent;
use odra::host::{HostEnv, HostRef};
use odra::prelude::Address;
use odra::schema::{SchemaCustomTypes, SchemaEntrypoints, SchemaEvents};
use odra::OdraContract;
use odra_schema::codec::CustomTypeSet;

use super::contract::{CallCmd, CallResultReport};
use super::{OdraCommand, CHILD_SUBCOMMAND};
use crate::container::ContractProvider;
use crate::entry_point::CallError;
use crate::DeployedContractsContainer;

const ARG_NAME: &str = "name";

/// ChildCmd is a struct that represents the child command in the Odra CLI.
///
/// `child <Factory> <name> <entry point>` calls an entry point of the child the factory keeps
/// under `name`. The factory comes from the contracts file, the child's address from the
/// factory, so the children need no entries in the contracts file. Works for a factory with its
/// own logic (`Children`) and for one generated with `factory = on`.
#[derive(Default)]
pub(crate) struct ChildCmd {
    factories: Vec<FactoryChildCmd>
}

impl ChildCmd {
    /// Adds the children of type `C` of the factory stored under `factory` in the contracts
    /// file.
    pub fn add_factory<C>(&mut self, factory: String)
    where
        C: SchemaEntrypoints + OdraContract + SchemaCustomTypes + SchemaEvents
    {
        self.factories.push(FactoryChildCmd::new::<C>(factory));
    }

    /// Whether any factory was added: without one the command is not listed.
    pub fn is_empty(&self) -> bool {
        self.factories.is_empty()
    }
}

impl OdraCommand for ChildCmd {
    type Output = CallResultReport;

    fn exec(
        &self,
        env: &HostEnv,
        args: &ArgMatches,
        types: &CustomTypeSet,
        container: &DeployedContractsContainer
    ) -> Result<Self::Output> {
        let (factory_name, factory_args) = args
            .subcommand()
            .ok_or_else(|| anyhow::anyhow!("No factory found"))?;
        let factory = self
            .factories
            .iter()
            .find(|cmd| cmd.factory == factory_name)
            .ok_or_else(|| anyhow::anyhow!("No factory found"))?;
        factory.exec(env, factory_args, types, container)
    }
}

impl From<&ChildCmd> for Command {
    fn from(value: &ChildCmd) -> Self {
        Command::new(CHILD_SUBCOMMAND)
            .about("Calls an entry point of a child contract of a factory, found by its name")
            .subcommand_required(true)
            .arg_required_else_help(true)
            .subcommands(&value.factories)
    }
}

/// The children of a single factory.
struct FactoryChildCmd {
    /// The factory's name in the contracts file.
    factory: String,
    /// The child's type.
    child: String,
    entry_points: Vec<CallCmd>,
    /// Registers the child at the address in the host environment, as its host ref does: on
    /// livenet the calls that change nothing run on the host, with the child's code.
    register: fn(Address, &HostEnv)
}

impl FactoryChildCmd {
    fn new<C>(factory: String) -> Self
    where
        C: SchemaEntrypoints + OdraContract + SchemaCustomTypes + SchemaEvents
    {
        let child = C::HostRef::ident();
        let entry_points = C::schema_entrypoints()
            .into_iter()
            // The factory runs the child's `init` and `upgrade`.
            .filter(|entry_point| !matches!(entry_point.name.as_str(), "init" | "upgrade"))
            .map(|entry_point| CallCmd::new::<C>(entry_point, child.clone(), false, false))
            .chain(
                C::schema_offchain_entrypoints()
                    .into_iter()
                    .map(|entry_point| CallCmd::new::<C>(entry_point, child.clone(), true, false))
            )
            .collect();
        FactoryChildCmd {
            factory,
            child,
            entry_points,
            register: |address, env| {
                C::HostRef::new(address, env.clone());
            }
        }
    }
}

impl OdraCommand for FactoryChildCmd {
    type Output = CallResultReport;

    fn exec(
        &self,
        env: &HostEnv,
        args: &ArgMatches,
        types: &CustomTypeSet,
        container: &DeployedContractsContainer
    ) -> Result<Self::Output> {
        let name = args
            .get_one::<String>(ARG_NAME)
            .ok_or_else(|| anyhow::anyhow!("No child name given"))?;
        let (entry_point_name, entry_point_args) =
            args.subcommand()
                .ok_or_else(|| CallError::NoEntryPointFound {
                    contract_name: self.child.clone()
                })?;
        let entry_point = self
            .entry_points
            .iter()
            .find(|cmd| cmd.entry_point().name == entry_point_name)
            .ok_or_else(|| CallError::EntryPointNotFound {
                entry_point: entry_point_name.to_string(),
                contract_name: self.child.clone()
            })?;

        let factory = container.address_by_name(&self.factory).ok_or_else(|| {
            anyhow::anyhow!(
                "Contract `{}` not found in the contracts file. Deploy it first.",
                self.factory
            )
        })?;
        let address = env.child_address(&factory, name).ok_or_else(|| {
            anyhow::anyhow!("Factory {} has no child named `{name}`", self.factory)
        })?;
        (self.register)(address, env);
        entry_point.exec_at(
            env,
            address,
            &format!("{}/{name}", self.factory),
            entry_point_args,
            types,
            container
        )
    }
}

impl From<&FactoryChildCmd> for Command {
    fn from(value: &FactoryChildCmd) -> Self {
        Command::new(&value.factory)
            .about(format!(
                "Calls an entry point of a {} child of the {} factory",
                value.child, value.factory
            ))
            .arg(
                clap::Arg::new(ARG_NAME)
                    .help(
                        "The name the factory keeps the child under. A child named like one of \
                         its entry points can't be called this way: the name is read as the \
                         entry point"
                    )
                    .value_name("NAME")
                    .required(true)
                    .action(ArgAction::Set)
            )
            .subcommand_required(true)
            .arg_required_else_help(true)
            .subcommands(&value.entry_points)
    }
}

#[cfg(test)]
mod tests {
    use odra::prelude::Address;

    use super::*;
    use crate::cmd::OdraCommand;
    use crate::test_utils::{self, TestContract, TestCounter, TestCounterFactory};

    const FACTORY: &str = "hash-0202020202020202020202020202020202020202020202020202020202020202";

    fn cmd() -> ChildCmd {
        let mut cmd = ChildCmd::default();
        cmd.add_factory::<TestContract>("TestFactory".to_string());
        cmd.add_factory::<TestCounter>("TestCounterFactory".to_string());
        cmd
    }

    fn parse(argv: Vec<&str>) -> Result<ArgMatches, clap::Error> {
        Command::from(&cmd()).try_get_matches_from(argv)
    }

    #[test]
    fn lists_the_factories_and_the_child_entry_points() {
        let cmd = cmd();
        assert!(!cmd.is_empty());
        assert!(ChildCmd::default().is_empty());
        let clap_cmd = Command::from(&cmd);
        let factories = clap_cmd
            .get_subcommands()
            .map(|c| c.get_name().to_string())
            .collect::<Vec<_>>();
        assert_eq!(factories, vec!["TestFactory", "TestCounterFactory"]);

        let names = |factory: &str| {
            clap_cmd
                .find_subcommand(factory)
                .unwrap()
                .get_subcommands()
                .map(|c| c.get_name().to_string())
                .collect::<Vec<_>>()
        };
        // `init` and `upgrade` are run by the factory.
        assert!(names("TestCounterFactory").is_empty());
        let names = names("TestFactory");
        assert!(names.contains(&"add".to_string()));
        assert!(names.contains(&"sum_of".to_string()));
        assert!(!names.contains(&"upgrade".to_string()));
    }

    #[test]
    fn takes_the_name_before_the_entry_point() {
        let matches = parse(vec![
            "child",
            "TestFactory",
            "alice",
            "add",
            "--x",
            "1",
            "--y",
            "2",
        ])
        .unwrap();
        let (factory, args) = matches.subcommand().unwrap();
        assert_eq!(factory, "TestFactory");
        assert_eq!(args.get_one::<String>(ARG_NAME).unwrap(), "alice");
        assert_eq!(args.subcommand_name(), Some("add"));

        // A name that is also an entry point of the child is read as the entry point.
        assert!(parse(vec![
            "child",
            "TestFactory",
            "add",
            "add",
            "--x",
            "1",
            "--y",
            "2"
        ])
        .is_err());

        assert!(parse(vec!["child", "TestFactory", "alice"]).is_err());
        assert!(parse(vec!["child", "TestFactory", "alice", "upgrade"]).is_err());
        // A mutable entry point needs gas, as with `contract`.
        assert_eq!(
            parse(vec!["child", "TestFactory", "alice", "mutable"])
                .unwrap_err()
                .kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
    }

    fn run(argv: Vec<&str>, container: &DeployedContractsContainer) -> Result<CallResultReport> {
        let matches = parse(argv).unwrap();
        let env = test_utils::mock_host_env();
        cmd().exec(&env, &matches, &CustomTypeSet::new(), container)
    }

    #[test]
    fn calls_the_child_the_factory_has_under_the_name() {
        let factory = Address::new(FACTORY).unwrap();
        let container = test_utils::contracts_container_with::<TestCounterFactory>(
            factory,
            Some("TestFactory".to_string())
        );

        let report = run(
            vec![
                "child",
                "TestFactory",
                test_utils::CHILD_NAME,
                "add",
                "--x",
                "1",
                "--y",
                "2",
            ],
            &container
        )
        .unwrap();
        assert_eq!(
            report.contract(),
            format!("TestFactory/{}", test_utils::CHILD_NAME)
        );

        let err = run(
            vec!["child", "TestFactory", "bob", "add", "--x", "1", "--y", "2"],
            &container
        )
        .err()
        .unwrap();
        assert_eq!(
            err.to_string(),
            "Factory TestFactory has no child named `bob`"
        );

        let err = run(
            vec![
                "child",
                "TestFactory",
                "alice",
                "add",
                "--x",
                "1",
                "--y",
                "2",
            ],
            &test_utils::mock_contracts_container()
        )
        .err()
        .unwrap();
        assert!(err.to_string().contains("`TestFactory` not found"));
    }
}
