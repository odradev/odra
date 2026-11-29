use anyhow::Result;
use clap::{Arg, ArgAction, ArgMatches, Command};
use odra::{
    casper_types::U512, host::HostEnv, prelude::Address,
    schema::casper_contract_schema::NamedCLType
};
use odra_schema::codec::CustomTypeSet;
use serde::Serialize;

use crate::{
    cmd::{CmdOutput, TRANSFER_SUBCOMMAND},
    log,
    parser::{self, CLTypedParser, CsprTokenAmountParser},
    scenario::Args,
    DeployedContractsContainer
};

use super::OdraCommand;

const ARG_TO: &str = "to";
const ARG_AMOUNT: &str = "amount";

#[derive(Serialize)]
pub(crate) struct TransferReport {
    from: Address,
    to: Address,
    amount_motes: String,
    amount_cspr: String
}

impl CmdOutput for TransferReport {
    fn pretty_print(&self) {
        log(format!(
            "Transfer completed successfully.\n {} motes ({} cspr) from\n{} -> {}",
            self.amount_motes,
            self.amount_cspr,
            self.from.to_string(),
            self.to.to_string()
        ));
    }
}

/// Transfers native CSPR from the configured caller to an account or contract address.
pub(crate) struct TransferCmd;

impl OdraCommand for TransferCmd {
    type Output = TransferReport;

    fn exec(
        &self,
        env: &HostEnv,
        args: &ArgMatches,
        _types: &CustomTypeSet,
        _container: &DeployedContractsContainer
    ) -> Result<Self::Output> {
        let amount = args
            .get_one::<U512>(ARG_AMOUNT)
            .map(ToOwned::to_owned)
            .unwrap_or_default();

        let args = Args::new(args);
        let to = args.get_single::<Address>(ARG_TO)?;
        env.transfer(to, amount)
            .map_err(|e| anyhow::anyhow!("Transfer failed: {e:?}"))?;

        Ok(TransferReport {
            from: env.caller(),
            to,
            amount_cspr: parser::motes_to_cspr(amount),
            amount_motes: amount.to_string()
        })
    }
}

impl From<&TransferCmd> for Command {
    fn from(_value: &TransferCmd) -> Self {
        Command::new(TRANSFER_SUBCOMMAND)
            .about("Transfers native CSPR from the caller to an account or contract")
            .arg(
                Arg::new(ARG_TO)
                    .long(ARG_TO)
                    .required(true)
                    .value_name("ADDRESS")
                    .help("Recipient address (hash-... or account-hash-...)")
                    .value_parser(CLTypedParser::new(NamedCLType::Key))
                    .action(ArgAction::Set)
            )
            .arg(
                Arg::new(ARG_AMOUNT)
                    .long(ARG_AMOUNT)
                    .required(true)
                    .value_name("AMOUNT (motes, or 'X.Y cspr')")
                    .help("Amount of CSPR to transfer")
                    .value_parser(CsprTokenAmountParser)
                    .action(ArgAction::Set)
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_transfer_command() {
        let clap_cmd: Command = (&TransferCmd).into();
        assert_eq!(clap_cmd.get_name(), TRANSFER_SUBCOMMAND);
    }

    #[test]
    fn requires_to_and_amount() {
        let clap_cmd: Command = (&TransferCmd).into();
        let result = clap_cmd.try_get_matches_from(vec!["transfer"]);
        assert_eq!(
            result.unwrap_err().kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn parses_to_and_amount() {
        let clap_cmd: Command = (&TransferCmd).into();
        let result = clap_cmd.try_get_matches_from(vec![
            "transfer",
            "--to",
            "account-hash-5e3725bec4389ea63151903f5c9005233d19a569c5e593e5bbd83b05714f7364",
            "--amount",
            "1000",
        ]);
        assert!(result.is_ok());
    }

    #[test]
    fn transfers_from_the_caller() {
        let env = HostEnv::new(odra_vm::OdraVmHost::new(odra_vm::OdraVm::new()));
        let caller = env.caller();
        let to = env.get_account(1);
        let before = env.balance_of(&to);
        let args = Command::from(&TransferCmd)
            .try_get_matches_from(vec![
                "transfer",
                "--to",
                &to.to_string(),
                "--amount",
                "1000",
            ])
            .unwrap();
        let report = TransferCmd
            .exec(
                &env,
                &args,
                &CustomTypeSet::new(),
                &crate::test_utils::mock_contracts_container()
            )
            .unwrap();
        assert_eq!(env.balance_of(&to), before + U512::from(1000));
        assert_eq!(report.from, caller);
        assert_eq!(report.to, to);
        assert_eq!(report.amount_motes, "1000");
        assert_eq!(report.amount_cspr, "0.000001");
    }

    #[test]
    fn report_prints_the_amount_in_motes_and_cspr() {
        let Some(out) = crate::test_utils::stdout_of(
            module_path!(),
            "report_prints_the_amount_in_motes_and_cspr",
            || {
                let from = Address::new(
                    "hash-0101010101010101010101010101010101010101010101010101010101010101"
                )
                .unwrap();
                TransferReport {
                    from,
                    to: from,
                    amount_motes: "1500000000".to_string(),
                    amount_cspr: "1.5".to_string()
                }
                .pretty_print()
            }
        ) else {
            return;
        };
        assert!(out.contains("1500000000 motes (1.5 cspr) from"), "{out}");
    }
}
