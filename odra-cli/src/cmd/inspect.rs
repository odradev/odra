use std::collections::BTreeSet;

use anyhow::Result;
use clap::{ArgMatches, Command};
use odra::schema::casper_contract_schema::{CustomType, Entrypoint};
use odra::schema::{
    SchemaCustomTypes, SchemaEntrypoints, SchemaEvents, SchemaStorageLayout, StorageKind
};
use odra::{contract_def::HasIdent, host::HostEnv, OdraContract};
use odra_schema::codec::CustomTypeSet;
use serde_derive::Serialize;

use crate::cmd::storage::print_fields;
use crate::cmd::CmdOutput;
use crate::log;
use crate::{cmd::INSPECT_SUBCOMMAND, DeployedContractsContainer};

use super::OdraCommand;

/// Prints a contract's entry points, their arguments and return types, plus its custom types and
/// events — read straight from the schema, so it works without anything being deployed.
#[derive(Default)]
pub(crate) struct InspectCmd {
    contracts: Vec<ContractSchema>
}

impl InspectCmd {
    pub fn add_contract<
        T: SchemaEntrypoints + SchemaCustomTypes + SchemaEvents + SchemaStorageLayout + OdraContract
    >(
        &mut self
    ) {
        self.contracts.push(ContractSchema::new::<T>(None));
    }

    pub fn add_contract_named<
        T: SchemaEntrypoints + SchemaCustomTypes + SchemaEvents + SchemaStorageLayout + OdraContract
    >(
        &mut self,
        key_name: String
    ) {
        self.contracts
            .push(ContractSchema::new::<T>(Some(key_name)));
    }

    fn available(&self) -> String {
        self.contracts
            .iter()
            .map(|c| c.key_name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl OdraCommand for InspectCmd {
    type Output = ContractsSchemaReport;

    fn exec(
        &self,
        _env: &HostEnv,
        args: &ArgMatches,
        _types: &CustomTypeSet,
        _container: &DeployedContractsContainer
    ) -> Result<Self::Output> {
        match args.subcommand() {
            // `inspect <Contract>` — show a single contract (a JSON object).
            Some((name, _)) => {
                let contract = self
                    .contracts
                    .iter()
                    .find(|c| c.key_name == name)
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "No contract '{name}' registered. Available: {}",
                            self.available()
                        )
                    })?;
                Ok(Self::Output {
                    contracts: vec![contract.report()]
                })
            }
            None => Ok(Self::Output {
                contracts: self.contracts.iter().map(|c| c.report()).collect()
            })
        }
    }
}

impl From<&InspectCmd> for Command {
    fn from(value: &InspectCmd) -> Self {
        let subcommands = value.contracts.iter().map(|c| {
            Command::new(&c.key_name).about(format!("Inspect the {} contract", c.key_name))
        });
        Command::new(INSPECT_SUBCOMMAND)
            .about("Prints the entry points, arguments and types of a contract")
            .subcommands(subcommands)
    }
}

/// The schema slice needed to describe a single contract.
struct ContractSchema {
    key_name: String,
    ident: String,
    entry_points: Vec<Entrypoint>,
    custom_types: BTreeSet<CustomType>,
    storage_layout: StorageKind
}

impl ContractSchema {
    fn new<
        T: SchemaEntrypoints + SchemaCustomTypes + SchemaEvents + SchemaStorageLayout + OdraContract
    >(
        key_name: Option<String>
    ) -> Self {
        let ident = T::HostRef::ident();
        let key_name = key_name.unwrap_or_else(|| ident.clone());

        let mut custom_types = BTreeSet::new();
        custom_types.extend(T::schema_types().into_iter().flatten());
        custom_types.extend(<T as SchemaEvents>::custom_types().into_iter().flatten());
        custom_types.extend(
            <T as SchemaStorageLayout>::custom_types()
                .into_iter()
                .flatten()
        );

        Self {
            key_name,
            ident,
            entry_points: T::schema_entrypoints(),
            custom_types,
            storage_layout: T::storage_kind()
        }
    }

    /// Builds the serializable view of this contract's schema, reusing the same type formatting as
    /// the human renderer so both outputs stay in sync.
    fn report(&self) -> ContractSchemaReport {
        let entry_points = self
            .entry_points
            .iter()
            .map(|ep| EntryPointReport {
                name: ep.name.clone(),
                mutability: if ep.is_mutable { "mutable" } else { "view" },
                arguments: ep
                    .arguments
                    .iter()
                    .map(|a| ArgReport {
                        name: a.name.clone(),
                        ty: odra_schema::codec::format_type_hint(&a.ty.0)
                    })
                    .collect(),
                return_type: odra_schema::codec::format_type_hint(&ep.return_ty.0),
                description: ep.description.clone().filter(|d| !d.is_empty())
            })
            .collect();

        ContractSchemaReport {
            key_name: self.key_name.clone(),
            ident: self.ident.clone(),
            entry_points,
            types: self
                .custom_types
                .iter()
                .map(|ct| ct.name().to_string())
                .collect(),
            storage_layout: self.storage_layout.clone()
        }
    }
}

/// Serializable view of a contract's schema for `--json` output.
#[derive(Serialize)]
struct ContractSchemaReport {
    key_name: String,
    ident: String,
    entry_points: Vec<EntryPointReport>,
    types: Vec<String>,
    storage_layout: StorageKind
}

#[derive(Serialize)]
pub(crate) struct ContractsSchemaReport {
    contracts: Vec<ContractSchemaReport>
}

impl CmdOutput for ContractsSchemaReport {
    fn pretty_print(&self) {
        if self.contracts.is_empty() {
            log("No contracts registered in the CLI builder.");
            return;
        }

        for c in &self.contracts {
            log(format!("Contract: {} ({})", c.key_name, c.ident));

            log("Entry points:");
            for ep in &c.entry_points {
                let kind = ep.mutability;
                let args = ep
                    .arguments
                    .iter()
                    .map(|a| format!("{}: {}", a.name, a.ty))
                    .collect::<Vec<_>>()
                    .join(", ");
                let ret = &ep.return_type;
                log(format!("  [{kind}] {}({args}) -> {ret}", ep.name));
                if let Some(desc) = ep.description.as_deref().filter(|d| !d.is_empty()) {
                    log(format!("           {desc}"));
                }
            }

            if !c.types.is_empty() {
                log("Types & events:");
                for ct in &c.types {
                    log(format!("  {}", ct));
                }
            }

            if !c.storage_layout.fields().is_empty() {
                log("Storage layout:");
                print_fields(c.storage_layout.fields(), 1);
            }
        }
    }
}

#[derive(Serialize)]
struct EntryPointReport {
    name: String,
    mutability: &'static str,
    arguments: Vec<ArgReport>,
    return_type: String,
    description: Option<String>
}

#[derive(Serialize)]
struct ArgReport {
    name: String,
    #[serde(rename = "type")]
    ty: String
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::TestContract;

    #[test]
    fn builds_inspect_command_with_subcommands() {
        let mut cmd = InspectCmd::default();
        cmd.add_contract::<TestContract>();

        let clap_cmd: Command = (&cmd).into();
        assert_eq!(clap_cmd.get_name(), INSPECT_SUBCOMMAND);
        assert!(clap_cmd
            .get_subcommands()
            .any(|c| c.get_name() == "TestContract"));
    }

    #[test]
    fn report_describes_entry_points() {
        let mut cmd = InspectCmd::default();
        cmd.add_contract::<TestContract>();

        let report = cmd.contracts[0].report();
        assert_eq!(report.key_name, "TestContract");
        assert!(!report.entry_points.is_empty());
        assert!(report
            .entry_points
            .iter()
            .all(|e| e.mutability == "mutable" || e.mutability == "view"));
    }

    #[test]
    fn registers_contract_schema() {
        let mut cmd = InspectCmd::default();
        cmd.add_contract::<TestContract>();
        assert_eq!(cmd.contracts.len(), 1);
        assert_eq!(cmd.contracts[0].key_name, "TestContract");
        assert!(!cmd.contracts[0].entry_points.is_empty());
    }

    use crate::test_utils::TestStore;

    fn inspect(argv: &[&str]) -> ContractsSchemaReport {
        let mut cmd = InspectCmd::default();
        cmd.add_contract::<TestContract>();
        cmd.add_contract_named::<TestStore>("Store".to_string());
        let args = Command::from(&cmd).try_get_matches_from(argv).unwrap();
        cmd.exec(
            &crate::test_utils::mock_host_env(),
            &args,
            &CustomTypeSet::new(),
            &crate::test_utils::mock_contracts_container()
        )
        .unwrap()
    }

    #[test]
    fn inspects_the_named_contract_or_all() {
        let report = inspect(&[INSPECT_SUBCOMMAND, "Store"]);
        assert_eq!(report.contracts.len(), 1);
        assert_eq!(report.contracts[0].key_name, "Store");
        assert_eq!(report.contracts[0].ident, "TestStore");
        // `Status` is only used by the storage of `TestStore`.
        assert_eq!(report.contracts[0].types, vec!["Status"]);
        let report = inspect(&[INSPECT_SUBCOMMAND]);
        let names = report
            .contracts
            .iter()
            .map(|c| c.key_name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["TestContract", "Store"]);
    }

    #[test]
    fn entry_point_report_has_the_kind_args_and_return_type() {
        let report = &inspect(&[INSPECT_SUBCOMMAND, "TestContract"]).contracts[0];
        let ep = |name: &str| report.entry_points.iter().find(|e| e.name == name).unwrap();
        let add = ep("add");
        assert_eq!(add.mutability, "view");
        let args = add
            .arguments
            .iter()
            .map(|a| (a.name.as_str(), a.ty.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(args, vec![("x", "UINT"), ("y", "UINT")]);
        assert_eq!(add.return_type, "UINT");
        assert_eq!(ep("mutable").mutability, "mutable");
    }

    #[test]
    fn report_prints_entry_points_types_and_storage() {
        let Some(out) = crate::test_utils::stdout_of(
            module_path!(),
            "report_prints_entry_points_types_and_storage",
            || {
                inspect(&[INSPECT_SUBCOMMAND, "TestContract"]).pretty_print();
                inspect(&[INSPECT_SUBCOMMAND, "Store"]).pretty_print();
                println!("--");
                ContractsSchemaReport { contracts: vec![] }.pretty_print();
            }
        ) else {
            return;
        };
        let (reports, empty) = out.split_once("--").unwrap();
        assert!(
            reports.contains("Contract: TestContract (TestContract)"),
            "{out}"
        );
        assert!(
            reports.contains("[view] add(x: UINT, y: UINT) -> UINT"),
            "{out}"
        );
        assert!(reports.contains("Contract: Store (TestStore)"), "{out}");
        assert!(reports.contains("           Sets the count."), "{out}");
        assert!(reports.contains("Types & events:"), "{out}");
        assert!(reports.contains("  Status"), "{out}");
        assert!(reports.contains("Storage layout:"), "{out}");
        assert!(reports.contains("count [2]"), "{out}");
        assert!(!reports.contains("No contracts registered"), "{out}");
        assert!(
            empty.contains("No contracts registered in the CLI builder."),
            "{out}"
        );
    }
}
