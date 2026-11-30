use crate::{
    cmd::{CmdOutput, WHOAMI_SUBCOMMAND},
    log,
    parser::motes_to_cspr,
    DeployedContractsContainer
};
use anyhow::{Ok, Result};
use clap::{ArgMatches, Command};
use odra::host::HostEnv;
use odra_schema::codec::CustomTypeSet;
use serde_derive::Serialize;

use super::OdraCommand;

/// WhoamiCmd is a struct that represents the whoami command in the Odra CLI.
pub(crate) struct WhoamiCmd;

impl WhoamiCmd {
    /// Creates a new instance of `WhoamiCmd`.
    pub fn new() -> Self {
        Self
    }
}

/// The caller identity and balance. U512 amounts are serialized as strings to stay precise for
/// JSON consumers (the values can exceed JSON's safe integer range).
#[derive(Serialize)]
pub(crate) struct WhoamiReport {
    address: String,
    public_key: String,
    balance_motes: String,
    balance_cspr: String
}

impl CmdOutput for WhoamiReport {
    fn pretty_print(&self) {
        log(format!("Address: {}", self.address));
        log(format!("Public key: {}", self.public_key));
        log(format!(
            "Balance: {} CSPR ({} motes)",
            self.balance_cspr, self.balance_motes
        ));
    }
}

impl OdraCommand for WhoamiCmd {
    type Output = WhoamiReport;

    fn exec(
        &self,
        env: &HostEnv,
        _args: &ArgMatches,
        _types: &CustomTypeSet,
        _container: &DeployedContractsContainer
    ) -> Result<WhoamiReport> {
        let caller = env.caller();
        let balance_motes = env.balance_of(&caller);

        Ok(WhoamiReport {
            address: caller.to_string(),
            public_key: env.public_key(&caller).to_hex_string(),
            balance_cspr: motes_to_cspr(balance_motes),
            balance_motes: balance_motes.to_string()
        })
    }
}

impl From<&WhoamiCmd> for Command {
    fn from(_value: &WhoamiCmd) -> Self {
        Command::new(WHOAMI_SUBCOMMAND).about("Prints the address of the current caller.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_the_caller() {
        let env = HostEnv::new(odra_vm::OdraVmHost::new(odra_vm::OdraVm::new()));
        let caller = env.caller();
        let report = WhoamiCmd::new()
            .exec(
                &env,
                &ArgMatches::default(),
                &CustomTypeSet::new(),
                &crate::test_utils::mock_contracts_container()
            )
            .unwrap();
        let balance = env.balance_of(&caller);
        assert_eq!(report.address, caller.to_string());
        assert_eq!(report.public_key, env.public_key(&caller).to_hex_string());
        assert_eq!(report.balance_motes, balance.to_string());
        assert_eq!(report.balance_cspr, motes_to_cspr(balance));
        assert_ne!(report.balance_cspr, report.balance_motes);
    }

    #[test]
    fn report_prints_the_balance_in_cspr_and_motes() {
        let Some(out) = crate::test_utils::stdout_of(
            module_path!(),
            "report_prints_the_balance_in_cspr_and_motes",
            || {
                WhoamiReport {
                    address: "account-hash-00".to_string(),
                    public_key: "01ab".to_string(),
                    balance_motes: "1500000000".to_string(),
                    balance_cspr: "1.5".to_string()
                }
                .pretty_print()
            }
        ) else {
            return;
        };
        assert!(out.contains("Address: account-hash-00"), "{out}");
        assert!(out.contains("Public key: 01ab"), "{out}");
        assert!(
            out.contains("Balance: 1.5 CSPR (1500000000 motes)"),
            "{out}"
        );
    }
}
