use std::{
    cell::OnceCell,
    collections::HashMap,
    path::{Path, PathBuf}
};

use anyhow::Result;
use clap::ArgMatches;
use odra::{
    contract_def::HasIdent,
    entry_point_callback::EntryPointsCaller,
    host::{EntryPointsCallerProvider, HostEnv},
    schema::{SchemaCustomTypes, SchemaEntrypoints, SchemaEvents, SchemaStorageLayout},
    OdraContract
};

use crate::{
    cmd::{
        CompletionsCmd, ConfigCmd, ContractsCmd, DeployCmd, DeployScript, InspectCmd, MainCmd,
        MutableCommand, OdraCommand, PrintEventsCmd, Scenario, ScenarioMetadata, ScenariosCmd,
        StatusCmd, StorageCmd, TransferCmd, UpgradeChildrenCmd, UpgradeCmd, WhoamiCmd,
        COMPLETIONS_SUBCOMMAND, CONFIG_SUBCOMMAND, CONTRACTS_SUBCOMMAND, DEPLOY_SUBCOMMAND,
        INSPECT_SUBCOMMAND, PRINT_EVENTS_SUBCOMMAND, REPL_SUBCOMMAND, SCENARIOS_SUBCOMMAND,
        STATUS_SUBCOMMAND, STORAGE_SUBCOMMAND, TRANSFER_SUBCOMMAND, UPGRADE_CHILDREN_SUBCOMMAND,
        UPGRADE_SUBCOMMAND, WHOAMI_SUBCOMMAND
    },
    container::FileContractStorage,
    custom_types::CustomTypes,
    utils::get_default_contracts_file,
    ContractProvider, DeployedContractsContainer
};

mod completer;
mod env_setup;
mod repl;

/// Command line interface for Odra smart contracts.
pub struct OdraCli {
    main_cmd: MainCmd,
    deploy_cmd: Option<DeployCmd>,
    contracts_cmd: ContractsCmd,
    print_events_cmd: PrintEventsCmd,
    scenarios_cmd: ScenariosCmd,
    whoami_cmd: WhoamiCmd,
    status_cmd: StatusCmd,
    inspect_cmd: InspectCmd,
    storage_cmd: StorageCmd,
    config_cmd: ConfigCmd,
    transfer_cmd: TransferCmd,
    upgrade_cmd: UpgradeCmd,
    upgrade_children_cmd: UpgradeChildrenCmd,
    completions_cmd: CompletionsCmd,
    custom_types: CustomTypes,
    /// The livenet host environment, created on first use by a command that talks to the network
    /// (see [`OdraCli::host_env`]), so `--help`, `completions` and `config` work without one.
    host_env: OnceCell<HostEnv>,
    callers: HashMap<(String, String), EntryPointsCaller>,
    default_contract_path: Option<PathBuf>
}

impl Default for OdraCli {
    fn default() -> Self {
        Self::new()
    }
}

impl OdraCli {
    /// Creates a new empty instance of the Odra CLI.
    ///
    /// The livenet host environment is not created here: it is created lazily, after the
    /// arguments are parsed, and only for the commands that need it.
    pub fn new() -> Self {
        Self {
            main_cmd: MainCmd::default(),
            deploy_cmd: None,
            contracts_cmd: ContractsCmd::default(),
            print_events_cmd: PrintEventsCmd::default(),
            scenarios_cmd: ScenariosCmd::default(),
            whoami_cmd: WhoamiCmd::new(),
            status_cmd: StatusCmd::default(),
            inspect_cmd: InspectCmd::default(),
            storage_cmd: StorageCmd::default(),
            config_cmd: ConfigCmd,
            transfer_cmd: TransferCmd,
            upgrade_cmd: UpgradeCmd::default(),
            upgrade_children_cmd: UpgradeChildrenCmd::default(),
            completions_cmd: CompletionsCmd,
            host_env: OnceCell::new(),
            custom_types: CustomTypes::default(),
            callers: HashMap::default(),
            default_contract_path: None
        }
    }

    /// Sets the description of the CLI
    pub fn about(mut self, about: &'static str) -> Self {
        self.main_cmd = self.main_cmd.about(about);
        self
    }

    /// Sets the path to a file that stores the deployed contract addresses.
    ///
    /// The path is relative to the resources directory in the project root.
    pub fn contracts_file<P: AsRef<Path>>(mut self, path: P) -> Self {
        self.default_contract_path = Some(path.as_ref().to_path_buf());
        self
    }

    /// Adds a contract to the CLI.
    ///
    /// Generates a subcommand for the contract with all of its entry points except the `init` entry point.
    /// To call the constructor of the contract, implement and register the [DeployScript].
    pub fn contract<
        T: SchemaEntrypoints + SchemaCustomTypes + SchemaEvents + SchemaStorageLayout + OdraContract
    >(
        mut self
    ) -> Self {
        self.callers.insert(
            (T::HostRef::ident(), T::HostRef::ident()),
            T::HostRef::entry_points_caller()
        );
        self.custom_types.register::<T>();
        self.contracts_cmd.add_contract::<T>();
        self.print_events_cmd.add_contract::<T>();
        self.status_cmd.add_contract::<T>();
        self.inspect_cmd.add_contract::<T>();
        self.storage_cmd.add_contract::<T>();
        self.upgrade_cmd.add_contract::<T>();
        self.upgrade_children_cmd
            .add_contract::<T>(T::HostRef::ident());
        self
    }

    /// Adds a named contract to the CLI, in case of multiple instances of the same contract.
    ///
    /// Generates a subcommand for the contract with all of its entry points except the `init` entry point.
    /// To call the constructor of the contract, implement and register the [DeployScript].
    pub fn named_contract<
        T: SchemaEntrypoints + SchemaCustomTypes + SchemaEvents + SchemaStorageLayout + OdraContract
    >(
        mut self,
        name: String
    ) -> Self {
        self.callers.insert(
            (T::HostRef::ident(), name.clone()),
            T::HostRef::entry_points_caller()
        );
        self.custom_types.register::<T>();
        self.contracts_cmd.add_contract_named::<T>(name.clone());
        self.print_events_cmd.add_contract_named::<T>(name.clone());
        self.status_cmd.add_contract_named::<T>(name.clone());
        self.inspect_cmd.add_contract_named::<T>(name.clone());
        self.storage_cmd.add_contract_named::<T>(name.clone());
        self.upgrade_cmd.add_contract_named::<T>(name.clone());
        self.upgrade_children_cmd.add_contract::<T>(name);
        self
    }

    /// Adds a deploy script to the CLI.
    ///
    /// There is only one deploy script allowed in the CLI.
    pub fn deploy(mut self, script: impl DeployScript + 'static) -> Self {
        let cmd = DeployCmd::new(script);
        self.main_cmd = self.main_cmd.subcommand(&cmd);
        self.deploy_cmd = Some(cmd);
        self
    }

    /// Adds a scenario to the CLI.
    ///
    /// Scenarios are user-defined commands that can be run from the CLI. If there
    /// is a complex set of commands that need to be run in a specific order, a
    /// scenario can be used to group them together.
    pub fn scenario<S: ScenarioMetadata + Scenario>(mut self, scenario: S) -> Self {
        self.scenarios_cmd.add_scenario(scenario);
        self
    }

    /// Builds the CLI.
    pub fn build(mut self) -> Self {
        self.main_cmd = self.main_cmd.subcommand(&self.contracts_cmd);
        self.main_cmd = self.main_cmd.subcommand(&self.scenarios_cmd);
        self.main_cmd = self.main_cmd.subcommand(&self.print_events_cmd);
        self.main_cmd = self.main_cmd.subcommand(&self.whoami_cmd);
        self.main_cmd = self.main_cmd.subcommand(&self.status_cmd);
        self.main_cmd = self.main_cmd.subcommand(&self.inspect_cmd);
        self.main_cmd = self.main_cmd.subcommand(&self.storage_cmd);
        self.main_cmd = self.main_cmd.subcommand(&self.config_cmd);
        self.main_cmd = self.main_cmd.subcommand(&self.transfer_cmd);
        self.main_cmd = self.main_cmd.subcommand(&self.upgrade_cmd);
        if !self.upgrade_children_cmd.is_empty() {
            self.main_cmd = self.main_cmd.subcommand(&self.upgrade_children_cmd);
        }
        self.main_cmd = self.main_cmd.subcommand(&self.completions_cmd);
        self.main_cmd = self.main_cmd.subcommand(
            clap::Command::new(REPL_SUBCOMMAND)
                .about("Starts an interactive REPL session, keeping the host environment warm across commands.")
        );
        self
    }

    /// Runs the CLI once, parsing the input from the process arguments and exiting on error.
    ///
    /// The arguments are parsed first, so help, version and usage errors never need a livenet
    /// connection. The host environment is created only for commands that use it.
    pub fn run(self) {
        let (cmd, args, contracts_path) = self.main_cmd.get_matches();

        // Commands that never touch the network run without a host environment or a container.
        if matches!(cmd.as_str(), COMPLETIONS_SUBCOMMAND | CONFIG_SUBCOMMAND) {
            let result = match cmd.as_str() {
                COMPLETIONS_SUBCOMMAND => self
                    .completions_cmd
                    .generate(&args, self.main_cmd.to_command(&[])),
                _ => self.run_config(&args)
            };
            if let Err(err) = result {
                prettycli::error(&format!("{err:#}"));
                std::process::exit(1);
            }
            return;
        }

        // Create the host environment before resolving the contracts file: it loads the `.env`
        // file, which may set the chain name the default contracts file is derived from.
        self.host_env();

        let contracts_path = match contracts_path {
            Some(path) => Some(path),
            None => self.default_contract_path.clone()
        };

        // Init contracts container with the provided path or default to the resources directory.
        let mut container = self
            .load_container(contracts_path.clone())
            .unwrap_or_else(|e| {
                prettycli::error(&format!("{e:#}"));
                std::process::exit(1);
            });

        // Register the contracts from the container in the host environment.
        if let Err(err) = self.register_deployed_contracts(&container, &contracts_path) {
            prettycli::error(&format!("{err:#}"));
            std::process::exit(1);
        }

        if let Err(err) = self.dispatch(&cmd, &args, &mut container) {
            prettycli::error(&format!("{err:#}"));
            std::process::exit(1);
        }
    }

    /// Builds the deployed-contracts container from the given path (or the default location).
    fn load_container(
        &self,
        contracts_path: Option<PathBuf>
    ) -> Result<DeployedContractsContainer> {
        let storage = FileContractStorage::new(contracts_path)
            .map_err(|e| anyhow::anyhow!("Failed to create contract storage: {e}"))?;
        Ok(DeployedContractsContainer::instance(storage))
    }

    /// Registers every deployed contract from the container in the host environment.
    ///
    /// Only contracts that have a matching caller (added via `.contract::<T>()` in the builder) can
    /// be registered. Returns an error naming the missing caller instead of exiting, so the REPL can
    /// report it without killing the session.
    fn register_deployed_contracts(
        &self,
        container: &DeployedContractsContainer,
        contracts_path: &Option<PathBuf>
    ) -> Result<()> {
        for deployed_contract in container.all_contracts() {
            let caller = self
                .callers
                .get(&(deployed_contract.name(), deployed_contract.key_name()))
                .ok_or_else(|| {
                    let path = match contracts_path {
                        Some(path) => path.to_str().map(|s| s.to_string()).unwrap_or_default(),
                        None => get_default_contracts_file()
                    };
                    anyhow::anyhow!(
                        "Caller for `{}` not found. The contract is registered in '{}' file, but not in the CLI builder. Make sure you have added it to the builder using `.contract::<{}>()`.",
                        deployed_contract.key_name(), path, deployed_contract.name()
                    )
                })?
                .clone();
            self.host_env().register_contract(
                deployed_contract.address(),
                deployed_contract.key_name(),
                caller
            );
        }
        Ok(())
    }

    /// Dispatches a parsed subcommand to its handler.
    ///
    /// `deploy` mutates the container; the other subcommands are read-only. An unknown verb returns
    /// an error (recoverable in the REPL) rather than panicking.
    fn dispatch(
        &self,
        cmd: &str,
        args: &ArgMatches,
        container: &mut DeployedContractsContainer
    ) -> Result<()> {
        match cmd {
            DEPLOY_SUBCOMMAND => self
                .deploy_cmd
                .as_ref()
                .ok_or_else(|| {
                    anyhow::anyhow!("Deploy command not found. Did you forget to add it?")
                })?
                .run(self.host_env(), args, &self.custom_types, container),
            CONTRACTS_SUBCOMMAND => self.run_command(&self.contracts_cmd, args, container),
            PRINT_EVENTS_SUBCOMMAND => self.run_command(&self.print_events_cmd, args, container),
            SCENARIOS_SUBCOMMAND => self.run_command(&self.scenarios_cmd, args, container),
            WHOAMI_SUBCOMMAND => self.run_command(&self.whoami_cmd, args, container),
            STATUS_SUBCOMMAND => self.run_command(&self.status_cmd, args, container),
            INSPECT_SUBCOMMAND => self.run_command(&self.inspect_cmd, args, container),
            STORAGE_SUBCOMMAND => self.run_command(&self.storage_cmd, args, container),
            CONFIG_SUBCOMMAND => self.run_config(args),
            TRANSFER_SUBCOMMAND => self.run_command(&self.transfer_cmd, args, container),
            UPGRADE_SUBCOMMAND => self.run_command(&self.upgrade_cmd, args, container),
            UPGRADE_CHILDREN_SUBCOMMAND => {
                self.run_command(&self.upgrade_children_cmd, args, container)
            }
            COMPLETIONS_SUBCOMMAND => self
                .completions_cmd
                .generate(args, self.main_cmd.to_command(&[])),
            REPL_SUBCOMMAND => repl::run(self, container),
            _ => Err(anyhow::anyhow!("Unknown command: {cmd}"))
        }
    }

    fn run_command<T: OdraCommand>(
        &self,
        cmd: &T,
        args: &ArgMatches,
        container: &DeployedContractsContainer
    ) -> Result<()> {
        cmd.run(self.host_env(), args, &self.custom_types, container)
    }

    /// Prints the resolved livenet configuration without prompting for anything.
    ///
    /// Uses the host environment if it already exists (e.g. in the REPL), otherwise tries to build
    /// one non-interactively just to resolve the caller; a misconfiguration is reported, not fatal.
    fn run_config(&self, args: &ArgMatches) -> Result<()> {
        let caller = self.try_host_env().map(|env| env.caller().to_string());
        self.config_cmd.run(caller, args)
    }

    /// The livenet host environment, created on first use.
    ///
    /// Prompts for missing configuration on a TTY and exits the process when it can't be completed
    /// (see [`env_setup::create_host_env`]). Created at most once, so the REPL keeps it warm.
    fn host_env(&self) -> &HostEnv {
        self.host_env.get_or_init(|| {
            env_setup::apply_state_root_hash_arg(std::env::args());
            env_setup::create_host_env()
        })
    }

    /// The livenet host environment, created on first use without prompting or exiting.
    ///
    /// Returns the configuration error instead, so `config` can report it.
    fn try_host_env(&self) -> Result<&HostEnv, String> {
        if let Some(env) = self.host_env.get() {
            return Ok(env);
        }
        env_setup::apply_state_root_hash_arg(std::env::args());
        let env = env_setup::try_create_host_env()?;
        Ok(self.host_env.get_or_init(|| env))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::ContractsData;
    use crate::test_utils::{self, RecordingHost, TestContract, TestCounterFactory};
    use odra::host::{Deployer, NoArgs};
    use odra::prelude::{Address, Addressable};

    fn with_env(cli: OdraCli, env: HostEnv) -> OdraCli {
        let _ = cli.host_env.set(env);
        cli
    }

    #[test]
    fn deployed_named_contract_is_registered_under_its_name() {
        let (host, env) = RecordingHost::env();
        let contract = TestContract::deploy(&env, NoArgs);
        let cli = with_env(
            OdraCli::new()
                .named_contract::<TestContract>("Second".to_string())
                .build(),
            env
        );
        let mut data = ContractsData::default();
        data.add_contract::<TestContract>(contract.address(), Some("Second".to_string()))
            .unwrap();
        let container = test_utils::container_with_data(data);
        host.registered.borrow_mut().clear();
        cli.register_deployed_contracts(&container, &None).unwrap();
        assert_eq!(
            *host.registered.borrow(),
            vec![(contract.address(), "Second".to_string())]
        );
    }

    #[test]
    fn contract_missing_from_the_builder_is_an_error() {
        let (_, env) = RecordingHost::env();
        let cli = with_env(OdraCli::new().contract::<TestContract>().build(), env);
        let mut data = ContractsData::default();
        data.add_contract::<TestCounterFactory>(
            Address::new("hash-0101010101010101010101010101010101010101010101010101010101010101")
                .unwrap(),
            None
        )
        .unwrap();
        let container = test_utils::container_with_data(data);
        let err = cli
            .register_deployed_contracts(&container, &Some(PathBuf::from("my.toml")))
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Caller for `TestCounterFactory` not found. The contract is registered in 'my.toml' file, but not in the CLI builder. Make sure you have added it to the builder using `.contract::<TestCounterFactory>()`."
        );
        let err = cli
            .register_deployed_contracts(&container, &None)
            .unwrap_err();
        assert!(
            err.to_string().contains(&format!(
                "registered in '{}' file",
                get_default_contracts_file()
            )),
            "{err}"
        );
    }

    #[test]
    fn upgrade_children_is_listed_only_with_a_factory() {
        let has_it = |cli: OdraCli| {
            cli.main_cmd
                .to_command(&[])
                .find_subcommand(UPGRADE_CHILDREN_SUBCOMMAND)
                .is_some()
        };
        assert!(!has_it(OdraCli::new().contract::<TestContract>().build()));
        assert!(has_it(
            OdraCli::new().contract::<TestCounterFactory>().build()
        ));
    }

    #[test]
    fn unknown_and_missing_commands_are_errors() {
        let (_, env) = RecordingHost::env();
        let cli = with_env(OdraCli::new().build(), env);
        let mut container = test_utils::mock_contracts_container();
        let err = cli
            .dispatch("bogus", &ArgMatches::default(), &mut container)
            .unwrap_err();
        assert_eq!(err.to_string(), "Unknown command: bogus");
        let err = cli
            .dispatch(DEPLOY_SUBCOMMAND, &ArgMatches::default(), &mut container)
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Deploy command not found. Did you forget to add it?"
        );
    }

    #[test]
    fn status_is_dispatched_to_the_status_command() {
        let Some(out) = test_utils::stdout_of(
            module_path!(),
            "status_is_dispatched_to_the_status_command",
            || {
                let (_, env) = RecordingHost::env();
                let cli = with_env(OdraCli::new().contract::<TestContract>().build(), env);
                let mut container = test_utils::mock_contracts_container();
                cli.dispatch(STATUS_SUBCOMMAND, &ArgMatches::default(), &mut container)
                    .unwrap();
            }
        ) else {
            return;
        };
        assert!(out.contains("Contracts file: Memory"), "{out}");
        assert!(!out.contains("Entry points:"), "{out}");
    }

    struct NoopScript(std::rc::Rc<std::cell::Cell<bool>>);

    impl DeployScript for NoopScript {
        fn deploy(
            &self,
            _env: &HostEnv,
            _container: &mut DeployedContractsContainer
        ) -> core::result::Result<(), crate::deploy::Error> {
            self.0.set(true);
            Ok(())
        }
    }

    fn names(cmd: &clap::Command) -> Vec<String> {
        cmd.get_subcommands()
            .map(|c| c.get_name().to_string())
            .collect()
    }

    #[test]
    fn builder_lists_the_commands_of_every_contract() {
        use crate::test_utils::TestEmitter;

        let ran = std::rc::Rc::new(std::cell::Cell::new(false));
        let cli = OdraCli::new()
            .deploy(NoopScript(ran))
            .contract::<TestEmitter>()
            .named_contract::<TestContract>("Second".to_string())
            .contracts_file("my-contracts.toml")
            .build();
        assert_eq!(
            cli.default_contract_path,
            Some(PathBuf::from("my-contracts.toml"))
        );
        assert!(cli.custom_types.iter().any(|ty| ty.name() == "Noted"));
        let cmd = cli.main_cmd.to_command(&[]);
        assert_eq!(
            names(&cmd),
            vec![
                DEPLOY_SUBCOMMAND,
                CONTRACTS_SUBCOMMAND,
                SCENARIOS_SUBCOMMAND,
                PRINT_EVENTS_SUBCOMMAND,
                WHOAMI_SUBCOMMAND,
                STATUS_SUBCOMMAND,
                INSPECT_SUBCOMMAND,
                STORAGE_SUBCOMMAND,
                CONFIG_SUBCOMMAND,
                TRANSFER_SUBCOMMAND,
                UPGRADE_SUBCOMMAND,
                COMPLETIONS_SUBCOMMAND,
                REPL_SUBCOMMAND
            ]
        );
        for sub in [
            CONTRACTS_SUBCOMMAND,
            PRINT_EVENTS_SUBCOMMAND,
            INSPECT_SUBCOMMAND,
            STORAGE_SUBCOMMAND,
            UPGRADE_SUBCOMMAND
        ] {
            assert_eq!(
                names(cmd.find_subcommand(sub).unwrap()),
                vec!["TestEmitter", "Second"],
                "{sub}"
            );
        }
    }

    #[test]
    fn deploy_runs_the_script() {
        let ran = std::rc::Rc::new(std::cell::Cell::new(false));
        let (_, env) = RecordingHost::env();
        let cli = with_env(OdraCli::new().deploy(NoopScript(ran.clone())).build(), env);
        let (cmd, args, _) = cli
            .main_cmd
            .try_get_matches_from(vec!["odra-cli".to_string(), "deploy".to_string()])
            .unwrap();
        let mut container = test_utils::mock_contracts_container();
        cli.dispatch(&cmd, &args, &mut container).unwrap();
        assert!(ran.get());
    }

    #[test]
    fn contract_print_events_and_config_are_dispatched() {
        let Some(out) = test_utils::stdout_of(
            module_path!(),
            "contract_print_events_and_config_are_dispatched",
            || {
                use crate::test_utils::TestEmitter;

                let (_, env) = RecordingHost::env();
                let caller = env.caller();
                let mut emitter = TestEmitter::deploy(&env, NoArgs);
                emitter.note(1);
                let cli = with_env(
                    OdraCli::new()
                        .contract::<TestEmitter>()
                        .contract::<TestContract>()
                        .build(),
                    env
                );
                let mut data = ContractsData::default();
                data.add_contract::<TestEmitter>(emitter.address(), None)
                    .unwrap();
                let mut container = test_utils::container_with_data(data);
                for argv in [
                    "contract TestContract add --x 1 --y 2",
                    "print-events TestEmitter",
                    "config"
                ] {
                    let mut line = vec!["odra-cli".to_string()];
                    line.extend(argv.split(' ').map(String::from));
                    let (cmd, args, _) = cli.main_cmd.try_get_matches_from(line).unwrap();
                    cli.dispatch(&cmd, &args, &mut container).unwrap();
                }
                println!("caller={}", caller.to_string());
            }
        ) else {
            return;
        };
        // In unit tests a contract call only checks its args.
        assert!(
            out.contains("Call executed successfully, but no result was returned."),
            "{out}"
        );
        assert!(
            out.contains("Printing 1 most recent events for contract 'TestEmitter'"),
            "{out}"
        );
        let caller = out.split("caller=").nth(1).unwrap().lines().next().unwrap();
        assert!(out.contains(&format!("Caller address:  {caller}")), "{out}");
    }
}
