use std::any::Any;

use crate::{
    parser::{CLTypedParser, CsprTokenAmountParser, EnumCLParser, GasParser},
    types
};
use clap::{builder::PathBufValueParser, ArgAction, ArgMatches};
use odra::schema::casper_contract_schema::NamedCLType;

pub const ARG_ATTACHED_VALUE: &str = "attached_value";
pub const ARG_GAS: &str = "gas";
pub const ARG_CONTRACTS: &str = "contracts-toml";
pub const ARG_STATE_ROOT_HASH: &str = "state-root-hash";
pub const ARG_PRINT_EVENTS: &str = "print-events";
pub const ARG_NUMBER: &str = "number";
pub const ARG_JSON: &str = "json";
pub const ARG_DEPLOY_MODE: &str = "deploy_mode";
const ARG_DEPLOY_MODE_LONG: &str = "deploy-mode";

pub const DEPLOY_MODE_OVERRIDE: &str = "override";
pub const DEPLOY_MODE_ARCHIVE: &str = "archive";

#[derive(Debug, thiserror::Error)]
pub enum ArgsError {
    #[error("Invalid arg value: {0}")]
    TypesError(#[from] odra_schema::codec::Error),
    #[error("Decoding error: {0}")]
    DecodingError(String),
    #[error("Arg not found: {0}")]
    ArgNotFound(String),
    #[error("Arg type not found: {0}")]
    ArgTypeNotFound(String),
    #[error(transparent)]
    DecodeError(#[from] odra_schema::codec::DecodeError)
}

/// A typed command argument.
#[derive(Debug, PartialEq)]
pub struct CommandArg {
    pub name: String,
    pub required: bool,
    pub description: String,
    pub ty: NamedCLType,
    pub is_list_element: bool,
    pub enum_variants: Option<Vec<(String, u16)>>
}

impl CommandArg {
    pub fn new(name: &str, description: &str, ty: NamedCLType) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            ty,
            required: false,
            is_list_element: false,
            enum_variants: None
        }
    }

    pub fn required(self) -> Self {
        Self {
            required: true,
            ..self
        }
    }

    pub fn list(self) -> Self {
        Self {
            is_list_element: true,
            ..self
        }
    }

    pub fn with_enum_variants(self, variants: Vec<(String, u16)>) -> Self {
        Self {
            enum_variants: Some(variants),
            ..self
        }
    }

    pub(crate) fn split_name(&self) -> Vec<String> {
        self.name
            .split('.')
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
    }
}

impl From<CommandArg> for clap::Arg {
    fn from(arg: CommandArg) -> Self {
        let CommandArg {
            name,
            required,
            description,
            ty,
            is_list_element,
            enum_variants
        } = arg;

        let value_hint = if let Some(ref variants) = enum_variants {
            types::format_variant_list(variants)
        } else {
            odra_schema::codec::format_type_hint(&ty)
        };

        let base = clap::Arg::new(&name)
            .long(name)
            .value_name(value_hint)
            .required(required)
            .help(description);

        let base = if let Some(variants) = enum_variants {
            base.value_parser(EnumCLParser::new(variants))
        } else {
            base.value_parser(CLTypedParser::new(ty))
        };

        match is_list_element {
            true => base.action(ArgAction::Append),
            false => base.action(ArgAction::Set)
        }
    }
}

pub enum Arg {
    AttachedValue,
    Gas,
    Contracts,
    EventsNumber,
    PrintEvents,
    DeployMode,
    Json,
    StateRootHash
}

impl Arg {
    pub fn name(&self) -> &str {
        match self {
            Arg::AttachedValue => ARG_ATTACHED_VALUE,
            Arg::Gas => ARG_GAS,
            Arg::Contracts => ARG_CONTRACTS,
            Arg::EventsNumber => ARG_NUMBER,
            Arg::PrintEvents => ARG_PRINT_EVENTS,
            Arg::DeployMode => ARG_DEPLOY_MODE,
            Arg::Json => ARG_JSON,
            Arg::StateRootHash => ARG_STATE_ROOT_HASH
        }
    }
}

impl From<Arg> for clap::Arg {
    fn from(arg: Arg) -> Self {
        match arg {
            Arg::AttachedValue => arg_attached_value(),
            Arg::Gas => arg_gas(),
            Arg::Contracts => arg_contracts(),
            Arg::EventsNumber => arg_number("Number of events to print"),
            Arg::PrintEvents => arg_print_events(),
            Arg::DeployMode => arg_deploy_mode(),
            Arg::Json => arg_json(),
            Arg::StateRootHash => arg_state_root_hash()
        }
    }
}

fn arg_attached_value() -> clap::Arg {
    clap::Arg::new(ARG_ATTACHED_VALUE)
        .help("The amount of CSPRs attached to the call")
        .long(ARG_ATTACHED_VALUE)
        .required(false)
        .value_name("AMOUNT (motes, or 'X.Y cspr')")
        .value_parser(CsprTokenAmountParser)
        .action(ArgAction::Set)
}

fn arg_gas() -> clap::Arg {
    clap::Arg::new(ARG_GAS)
        .help("The amount of gas to attach to the call")
        .long(ARG_GAS)
        .required(true)
        .value_name("AMOUNT (motes, or 'X.Y cspr')")
        .value_parser(GasParser)
        .action(ArgAction::Set)
}

fn arg_state_root_hash() -> clap::Arg {
    clap::Arg::new(ARG_STATE_ROOT_HASH)
        .help(
            "Read the chain state as of this state root hash (hex) instead of the latest one. \
             Commands that send transactions fail while it is set."
        )
        .long(ARG_STATE_ROOT_HASH)
        .required(false)
        .global(true)
        .value_name("HEX")
        .action(ArgAction::Set)
}

fn arg_contracts() -> clap::Arg {
    clap::Arg::new(ARG_CONTRACTS)
        .help("The path to the file with the deployed contracts. Relative to the project root.")
        .long(ARG_CONTRACTS)
        .short('c')
        .required(false)
        .value_name("PathBuf")
        .value_parser(PathBufValueParser::new())
        .action(ArgAction::Set)
}

fn arg_number(description: &'static str) -> clap::Arg {
    clap::Arg::new(ARG_NUMBER)
        .short('n')
        .long(ARG_NUMBER)
        .value_name("N")
        .default_value("10")
        .value_parser(clap::value_parser!(u32).range(1..50))
        .help(description)
}

fn arg_print_events() -> clap::Arg {
    clap::Arg::new(ARG_PRINT_EVENTS)
        .long(ARG_PRINT_EVENTS)
        .short('p')
        .help("Print events emitted by the contract")
        .action(ArgAction::SetTrue)
}

fn arg_deploy_mode() -> clap::Arg {
    clap::Arg::new(ARG_DEPLOY_MODE)
        .long(ARG_DEPLOY_MODE_LONG)
        .help("Deployment mode strategy.")
        .long_help(
            "Deployment mode strategy:\n\
             - default: Use existing contract if available, otherwise deploy a new one\n\
             - override: Force redeploy, overwrite the existing contract configuration\n\
             - archive: Redeploy contracts, archive the existing contract configuration and create a new one."
        )
        .value_name("MODE")
        .required(false)
        .default_value("default")
        .value_parser(["default", DEPLOY_MODE_OVERRIDE, DEPLOY_MODE_ARCHIVE])
        .action(ArgAction::Set)
}

/// The global `--json` flag. Declared once on the root command and marked `global`, so it is
/// accepted in any position (`odra-cli --json status` or `odra-cli status --json`) and is readable
/// from every subcommand's matches. Commands that don't support JSON simply ignore it.
fn arg_json() -> clap::Arg {
    clap::Arg::new(ARG_JSON)
        .long(ARG_JSON)
        .help("Emit machine-readable JSON instead of human-readable text (read commands only)")
        .global(true)
        .action(ArgAction::SetTrue)
}

pub fn read_arg<T: ToOwned<Owned = T> + Any + Clone + Send + Sync + 'static>(
    matches: &ArgMatches,
    arg: Arg
) -> Option<T> {
    matches.get_one::<T>(arg.name()).map(ToOwned::to_owned)
}

#[cfg(test)]
mod tests {
    use clap::Command;

    use super::*;
    use crate::cmd::MainCmd;

    #[test]
    fn enum_arg_shows_its_variants_and_help() {
        let arg: clap::Arg = CommandArg::new("status", "The new status", NamedCLType::U8)
            .with_enum_variants(vec![("Active".to_string(), 0), ("Paused".to_string(), 1)])
            .into();
        let value_names = arg.get_value_names().unwrap();
        assert_eq!(value_names[0].as_str(), "Active|Paused");
        assert_eq!(arg.get_help().unwrap().to_string(), "The new status");
    }

    fn main_cmd() -> MainCmd {
        MainCmd::default().subcommand(Command::new("status"))
    }

    #[test]
    fn global_flags_are_accepted_after_the_subcommand() {
        let (_, args, _) = main_cmd()
            .try_get_matches_from(
                ["odra-cli", "status", "--state-root-hash", "ab", "--json"]
                    .map(String::from)
                    .to_vec()
            )
            .unwrap();
        assert_eq!(
            args.get_one::<String>(ARG_STATE_ROOT_HASH)
                .map(String::as_str),
            Some("ab")
        );
        assert!(args.get_flag(ARG_JSON));
    }

    #[test]
    fn contracts_file_has_a_short_flag() {
        let (_, _, path) = main_cmd()
            .try_get_matches_from(
                ["odra-cli", "-c", "a.toml", "status"]
                    .map(String::from)
                    .to_vec()
            )
            .unwrap();
        assert_eq!(path, Some(std::path::PathBuf::from("a.toml")));
    }

    #[test]
    fn number_of_events_is_between_1_and_49() {
        let parse = |n: &str| {
            Command::new("events")
                .arg(Arg::EventsNumber)
                .try_get_matches_from(["events", "--number", n])
        };
        assert_eq!(
            parse("1").unwrap().get_one::<u32>(ARG_NUMBER).copied(),
            Some(1)
        );
        assert_eq!(
            parse("49").unwrap().get_one::<u32>(ARG_NUMBER).copied(),
            Some(49)
        );
        assert_eq!(
            parse("0").unwrap_err().kind(),
            clap::error::ErrorKind::ValueValidation
        );
    }

    #[test]
    fn print_events_is_a_short_flag() {
        let cmd = || Command::new("call").arg(Arg::PrintEvents);
        assert!(cmd()
            .try_get_matches_from(["call", "-p"])
            .unwrap()
            .get_flag(ARG_PRINT_EVENTS));
        assert!(!cmd()
            .try_get_matches_from(["call"])
            .unwrap()
            .get_flag(ARG_PRINT_EVENTS));
    }

    #[test]
    fn deploy_mode_defaults_to_default() {
        let matches = Command::new("deploy")
            .arg(Arg::DeployMode)
            .try_get_matches_from(["deploy"])
            .unwrap();
        assert_eq!(
            read_arg::<String>(&matches, Arg::DeployMode).as_deref(),
            Some("default")
        );
    }
}
