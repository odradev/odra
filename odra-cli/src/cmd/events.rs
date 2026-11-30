use crate::{
    cmd::{
        args::{read_arg, Arg, ArgsError},
        CmdOutput, OdraCommand, PRINT_EVENTS_SUBCOMMAND
    },
    container::{self, ContractProvider},
    log, DeployedContractsContainer
};
use anyhow::Result;
use clap::{ArgMatches, Command};
use odra::{contract_def::HasIdent, host::HostEnv, OdraContract};
use odra_schema::codec::CustomTypeSet;
use serde_derive::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum EventError {
    #[error(transparent)]
    ArgsError(#[from] ArgsError),
    #[error(transparent)]
    TypesError(#[from] odra_schema::codec::Error),
    #[error("Contract not found")]
    ContractNotFound,
    #[error("Event at {index} not found for contract '{contract_name}'")]
    EventNotFound { index: u32, contract_name: String },
    #[error(transparent)]
    ContractError(#[from] container::ContractError)
}

#[derive(Default)]
pub(crate) struct PrintEventsCmd {
    subcommands: Vec<PrintContractEventsCmd>
}

impl PrintEventsCmd {
    pub fn add_contract<T: OdraContract>(&mut self) {
        self.subcommands
            .push(PrintContractEventsCmd::new::<T>(None));
    }

    pub fn add_contract_named<T: OdraContract>(&mut self, package_name: String) {
        self.subcommands
            .push(PrintContractEventsCmd::new::<T>(Some(package_name)));
    }
}

impl OdraCommand for PrintEventsCmd {
    type Output = EventsReport;

    fn exec(
        &self,
        env: &HostEnv,
        args: &ArgMatches,
        types: &CustomTypeSet,
        container: &DeployedContractsContainer
    ) -> Result<Self::Output> {
        let (subcmd, args) = args.subcommand().ok_or(EventError::ContractNotFound)?;
        if let Some(cmd) = self.subcommands.iter().find(|c| c.contract_name == subcmd) {
            cmd.exec(env, args, types, container)
        } else {
            Err(EventError::ContractNotFound.into())
        }
    }
}

impl From<&PrintEventsCmd> for Command {
    fn from(value: &PrintEventsCmd) -> Self {
        Command::new(PRINT_EVENTS_SUBCOMMAND)
            .about("Prints the most recent events emitted by a contract")
            .arg_required_else_help(true)
            .subcommand_required(true)
            .subcommands(&value.subcommands)
    }
}

struct PrintContractEventsCmd {
    contract_name: String
}

impl PrintContractEventsCmd {
    fn new<T: OdraContract>(package_name: Option<String>) -> Self {
        let contract_name = package_name.unwrap_or_else(T::HostRef::ident);
        Self { contract_name }
    }
}

impl OdraCommand for PrintContractEventsCmd {
    type Output = EventsReport;

    fn exec(
        &self,
        env: &HostEnv,
        args: &ArgMatches,
        types: &CustomTypeSet,
        container: &DeployedContractsContainer
    ) -> Result<Self::Output> {
        // Ensure the host environment is set up to capture events.
        env.set_captures_events(true);
        let contract_address = container
            .address_by_name(&self.contract_name)
            .ok_or(EventError::ContractNotFound)?;
        // Get the number of events emitted by the contract.
        let events_count = env.events_count(&contract_address);
        // Max number of events to print is read from the arguments, defaulting to 10.
        // If the number exceeds the total number of events, it is capped.
        // If no number is provided, it defaults to the total number of events.
        let max_events = read_arg(args, Arg::EventsNumber)
            .unwrap_or(events_count)
            .min(events_count);

        let mut events = Vec::new();
        for i in 0..max_events {
            // Read events in reverse order, starting from the most recent.
            let idx = events_count - i - 1;
            let bytes = env.get_event_bytes(&contract_address, idx).map_err(|_| {
                EventError::EventNotFound {
                    index: i,
                    contract_name: self.contract_name.clone()
                }
            })?;
            events.push(EventEntry {
                index: idx,
                data: odra_schema::codec::decode_event(&bytes, types)?
            });
        }

        Ok(EventsReport {
            contract: self.contract_name.clone(),
            count: max_events,
            events
        })
    }
}

/// The most recent events emitted by a contract, newest first.
#[derive(Serialize)]
pub(crate) struct EventsReport {
    contract: String,
    /// Number of events included (capped at the total emitted).
    count: u32,
    events: Vec<EventEntry>
}

#[derive(Serialize)]
struct EventEntry {
    /// The event's index in the contract's on-chain event log.
    index: u32,
    data: String
}

impl CmdOutput for EventsReport {
    fn pretty_print(&self) {
        log(format!(
            "Printing {} most recent events for contract '{}'",
            self.count, self.contract
        ));
        for (i, event) in self.events.iter().enumerate() {
            log(format!("Event {}: {}", i + 1, event.data));
        }
    }
}

impl From<&PrintContractEventsCmd> for Command {
    fn from(value: &PrintContractEventsCmd) -> Self {
        Command::new(&value.contract_name)
            .about(format!(
                "Print events of the {} contract",
                &value.contract_name
            ))
            .arg(Arg::EventsNumber)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cmd::args::ARG_NUMBER, test_utils::TestContract};

    #[test]
    fn test_print_events_cmd() {
        let mut cmd = PrintEventsCmd::default();
        let command: Command = (&cmd).into();
        assert_eq!(command.get_name(), PRINT_EVENTS_SUBCOMMAND);
        assert_eq!(command.get_subcommands().count(), 0);

        cmd.add_contract::<TestContract>();
        let command: Command = (&cmd).into();
        assert_eq!(command.get_subcommands().count(), 1);
    }

    #[test]
    fn test_match_print_events_cmd() {
        let mut cmd = PrintEventsCmd::default();
        cmd.add_contract::<TestContract>();
        let command: Command = (&cmd).into();
        let matches = command
            .try_get_matches_from(vec![PRINT_EVENTS_SUBCOMMAND, &TestContract::ident()])
            .unwrap();
        let (subcommand, _) = matches.subcommand().expect("Subcommand should be present");
        assert_eq!(subcommand, TestContract::ident());
    }

    #[test]
    fn parsing_print_events_cmd_invalid_contract() {
        // This test checks that an invalid contract name results in an error.
        let mut cmd = PrintEventsCmd::default();
        cmd.add_contract::<TestContract>();

        let command: Command = (&cmd).into();
        let matches = command.try_get_matches_from(vec![PRINT_EVENTS_SUBCOMMAND, "TestContract2"]);

        assert_eq!(
            matches.unwrap_err().kind(),
            clap::error::ErrorKind::InvalidSubcommand
        );
    }

    #[test]
    fn parsing_number_of_events() {
        let cmd = PrintContractEventsCmd::new::<TestContract>(None);
        let command: Command = (&cmd).into();
        let matches = command.get_matches_from(vec!["TestContract", "--number", "5"]);
        assert_eq!(*matches.get_one::<u32>(ARG_NUMBER).unwrap(), 5);
    }

    #[test]
    fn parsing_default_number_of_events() {
        let cmd = PrintContractEventsCmd::new::<TestContract>(None);
        let command: Command = (&cmd).into();
        let matches = command.try_get_matches_from(vec!["TestContract"]);
        assert!(matches.is_ok());
        let matches = matches.unwrap();
        assert!(matches.contains_id(ARG_NUMBER));
        assert_eq!(*matches.get_one::<u32>(ARG_NUMBER).unwrap(), 10);
    }

    #[test]
    fn parsing_default_number_of_events_with_invalid_value() {
        let cmd = PrintContractEventsCmd::new::<TestContract>(None);
        let command: Command = (&cmd).into();
        let matches = command.try_get_matches_from(vec!["TestContract", "--number", "invalid"]);
        assert!(matches.is_err());
        assert_eq!(
            matches.unwrap_err().kind(),
            clap::error::ErrorKind::ValueValidation
        );
    }

    fn print_events(argv: &[&str]) -> EventsReport {
        use crate::container::ContractsData;
        use crate::test_utils::{TestEmitter, TestEmitterHostRef};
        use odra::host::{Deployer, NoArgs};
        use odra::prelude::Addressable;
        use odra::schema::SchemaCustomTypes;

        let env = HostEnv::new(odra_vm::OdraVmHost::new(odra_vm::OdraVm::new()));
        let mut emitter: TestEmitterHostRef = TestEmitter::deploy(&env, NoArgs);
        for value in [1, 2, 3] {
            emitter.note(value);
        }
        let mut data = ContractsData::default();
        data.add_contract::<TestEmitter>(emitter.address(), Some("Emitter".to_string()))
            .unwrap();
        let container = crate::test_utils::container_with_data(data);

        let mut cmd = PrintEventsCmd::default();
        cmd.add_contract::<TestContract>();
        cmd.add_contract_named::<TestEmitter>("Emitter".to_string());
        let args = Command::from(&cmd).try_get_matches_from(argv).unwrap();
        let types = TestEmitter::schema_types().into_iter().flatten().collect();
        cmd.exec(&env, &args, &types, &container).unwrap()
    }

    #[test]
    fn prints_the_most_recent_events_first() {
        let report = print_events(&[PRINT_EVENTS_SUBCOMMAND, "Emitter", "-n", "2"]);
        assert_eq!(report.contract, "Emitter");
        assert_eq!(report.count, 2);
        let indexes = report.events.iter().map(|e| e.index).collect::<Vec<_>>();
        assert_eq!(indexes, vec![2, 1]);
        assert!(
            report.events[0].data.contains("'value': 3"),
            "{}",
            report.events[0].data
        );
        assert!(
            report.events[1].data.contains("'value': 2"),
            "{}",
            report.events[1].data
        );
    }

    #[test]
    fn number_of_events_is_capped_at_the_total() {
        let report = print_events(&[PRINT_EVENTS_SUBCOMMAND, "Emitter"]);
        assert_eq!(report.count, 3);
        let indexes = report.events.iter().map(|e| e.index).collect::<Vec<_>>();
        assert_eq!(indexes, vec![2, 1, 0]);
    }

    #[test]
    fn events_report_numbers_the_events_from_one() {
        let Some(out) = crate::test_utils::stdout_of(
            module_path!(),
            "events_report_numbers_the_events_from_one",
            || {
                EventsReport {
                    contract: "Emitter".to_string(),
                    count: 2,
                    events: vec![
                        EventEntry {
                            index: 5,
                            data: "newest".to_string()
                        },
                        EventEntry {
                            index: 4,
                            data: "older".to_string()
                        },
                    ]
                }
                .pretty_print()
            }
        ) else {
            return;
        };
        assert!(
            out.contains("Printing 2 most recent events for contract 'Emitter'"),
            "{out}"
        );
        assert!(out.contains("Event 1: newest"), "{out}");
        assert!(out.contains("Event 2: older"), "{out}");
    }
}
