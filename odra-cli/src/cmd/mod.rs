use anyhow::{Ok, Result};
use clap::ArgMatches;
use odra::host::HostEnv;

pub mod args;
mod completions;
mod config;
mod contract;
mod deploy;
mod events;
mod inspect;
mod main;
mod scenario;
mod status;
mod storage;
mod transfer;
mod upgrade;
mod upgrade_children;
mod whoami;

pub(crate) use completions::CompletionsCmd;
pub(crate) use config::ConfigCmd;
pub(crate) use contract::ContractsCmd;
pub(crate) use deploy::DeployCmd;
pub use deploy::{DeployError, DeployScript};
pub(crate) use events::PrintEventsCmd;
pub(crate) use inspect::InspectCmd;
pub(crate) use main::MainCmd;
use odra_schema::codec::CustomTypeSet;
pub(crate) use scenario::ScenariosCmd;
pub use scenario::{Scenario, ScenarioArgs, ScenarioError, ScenarioMetadata};
pub(crate) use status::StatusCmd;
pub(crate) use storage::StorageCmd;
pub(crate) use transfer::TransferCmd;
pub(crate) use upgrade::UpgradeCmd;
pub(crate) use upgrade_children::UpgradeChildrenCmd;
pub(crate) use whoami::WhoamiCmd;

use crate::{
    output::{print_json, OutputFormat},
    DeployedContractsContainer
};

pub(crate) const CONTRACTS_SUBCOMMAND: &str = "contract";
pub(crate) const SCENARIOS_SUBCOMMAND: &str = "scenario";
pub(crate) const DEPLOY_SUBCOMMAND: &str = "deploy";
pub(crate) const PRINT_EVENTS_SUBCOMMAND: &str = "print-events";
pub(crate) const WHOAMI_SUBCOMMAND: &str = "whoami";
pub(crate) const REPL_SUBCOMMAND: &str = "repl";
pub(crate) const STATUS_SUBCOMMAND: &str = "status";
pub(crate) const INSPECT_SUBCOMMAND: &str = "inspect";
pub(crate) const STORAGE_SUBCOMMAND: &str = "storage";
pub(crate) const CONFIG_SUBCOMMAND: &str = "config";
pub(crate) const TRANSFER_SUBCOMMAND: &str = "transfer";
pub(crate) const COMPLETIONS_SUBCOMMAND: &str = "completions";
pub(crate) const UPGRADE_SUBCOMMAND: &str = "upgrade";
pub(crate) const UPGRADE_CHILDREN_SUBCOMMAND: &str = "upgrade-children";

/// OdraCommand is a trait that represents a command that can be run in the Odra CLI.
pub(crate) trait OdraCommand {
    type Output: CmdOutput;

    fn run(
        &self,
        env: &HostEnv,
        args: &ArgMatches,
        types: &CustomTypeSet,
        container: &DeployedContractsContainer
    ) -> Result<()> {
        let result = self.exec(env, args, types, container)?;
        result.print(OutputFormat::from_args(args))?;
        Ok(())
    }

    fn exec(
        &self,
        env: &HostEnv,
        args: &ArgMatches,
        types: &CustomTypeSet,
        container: &DeployedContractsContainer
    ) -> Result<Self::Output>;
}

pub(crate) trait MutableCommand {
    fn run(
        &self,
        env: &HostEnv,
        args: &ArgMatches,
        types: &CustomTypeSet,
        container: &mut DeployedContractsContainer
    ) -> Result<()>;
}

pub trait CmdOutput: serde::Serialize + Sized {
    fn pretty_print(&self);

    fn print(&self, format: OutputFormat) -> Result<()> {
        match format {
            OutputFormat::Json => print_json(self),
            OutputFormat::Human => {
                self.pretty_print();
                Ok(())
            }
        }
    }
}

impl CmdOutput for () {
    fn pretty_print(&self) {}
}

#[cfg(test)]
mod tests {
    use clap::{Arg, ArgAction, Command};

    use super::*;
    use crate::cmd::args::ARG_JSON;
    use crate::test_utils::{self, stdout_of};

    fn run_status(argv: &[&str]) {
        let args = Command::new("status")
            .arg(Arg::new(ARG_JSON).long(ARG_JSON).action(ArgAction::SetTrue))
            .get_matches_from(argv);
        StatusCmd::default()
            .run(
                &test_utils::mock_host_env(),
                &args,
                &CustomTypeSet::new(),
                &test_utils::mock_contracts_container()
            )
            .unwrap();
    }

    #[test]
    fn run_prints_the_report_as_text() {
        let Some(out) = stdout_of(module_path!(), "run_prints_the_report_as_text", || {
            run_status(&["status"])
        }) else {
            return;
        };
        assert!(out.contains("Contracts file: Memory"), "{out}");
        assert!(!out.contains("\"contracts_file\""), "{out}");
    }

    #[test]
    fn run_prints_the_report_as_pretty_json() {
        let Some(out) = stdout_of(
            module_path!(),
            "run_prints_the_report_as_pretty_json",
            || run_status(&["status", "--json"])
        ) else {
            return;
        };
        assert!(
            out.contains("{\n  \"contracts_file\": \"Memory\",\n"),
            "{out}"
        );
        assert!(!out.contains("Contracts file:"), "{out}");
    }
}
