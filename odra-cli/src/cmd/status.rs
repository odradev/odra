use anyhow::Result;
use clap::{ArgMatches, Command};
use odra::{contract_def::HasIdent, host::HostEnv, OdraContract};
use odra_schema::codec::CustomTypeSet;
use serde_derive::Serialize;

use crate::{
    cmd::{CmdOutput, STATUS_SUBCOMMAND},
    container::{ContractProvider, ContractStorageSource},
    log, DeployedContractsContainer
};

use super::OdraCommand;

/// Lists the contracts recorded in the contracts file and cross-references them against the
/// contracts registered in the CLI builder, so the user can see what is deployed at a glance.
#[derive(Default)]
pub(crate) struct StatusCmd {
    registered: Vec<RegisteredContract>
}

/// A contract added to the builder via `.contract::<T>()` / `.named_contract::<T>()`.
struct RegisteredContract {
    ident: String,
    key_name: String
}

impl StatusCmd {
    pub fn add_contract<T: OdraContract>(&mut self) {
        let ident = T::HostRef::ident();
        self.registered.push(RegisteredContract {
            key_name: ident.clone(),
            ident
        });
    }

    pub fn add_contract_named<T: OdraContract>(&mut self, key_name: String) {
        self.registered.push(RegisteredContract {
            ident: T::HostRef::ident(),
            key_name
        });
    }
}

/// The deployment state of the contracts known to the CLI.
#[derive(Serialize)]
pub(crate) struct StatusReport {
    contracts_file: String,
    /// Whether the contracts file exists on disk (always `false` for a memory-backed container).
    file_exists: bool,
    /// Number of contract entries recorded in the file.
    entry_count: usize,
    last_updated: String,
    /// Contracts added to the builder, each flagged with whether it's deployed.
    registered: Vec<ContractStatus>,
    /// Contracts in the file that were never added to the builder (a stale-file symptom).
    unregistered: Vec<UnregisteredContract>
}

impl CmdOutput for StatusReport {
    fn pretty_print(&self) {
        log(format!("Contracts file: {}", self.contracts_file));
        if self.file_exists {
            let noun = if self.entry_count == 1 {
                "entry"
            } else {
                "entries"
            };
            log(format!(
                "File status:    exists ({} {})",
                self.entry_count, noun
            ));
        } else {
            log("File status:    not found");
        }
        log(format!("Last updated:   {}", self.last_updated));

        if self.registered.is_empty() && self.unregistered.is_empty() {
            log("No contracts registered or deployed yet — run `deploy`.");
            return;
        }

        log("Registered contracts:");
        for c in &self.registered {
            match &c.address {
                Some(address) => log(format!(
                    "  [deployed]     {} ({}) -> {}",
                    c.key_name, c.ident, address
                )),
                None => log(format!("  [not deployed] {} ({})", c.key_name, c.ident))
            }
        }

        if !self.unregistered.is_empty() {
            prettycli::warn("Deployed but not registered in the builder:");
            for d in &self.unregistered {
                prettycli::warn(&format!("  {} ({}) -> {}", d.key_name, d.name, d.address));
            }
        }
    }
}

#[derive(Serialize)]
struct ContractStatus {
    key_name: String,
    ident: String,
    deployed: bool,
    address: Option<String>
}

#[derive(Serialize)]
struct UnregisteredContract {
    key_name: String,
    name: String,
    address: String
}

impl StatusCmd {
    /// Builds the deployment-state report by cross-referencing the registered contracts against the
    /// deployed-contracts container.
    fn report(&self, container: &DeployedContractsContainer) -> StatusReport {
        let deployed = container.all_contracts();

        let source = container.source();
        let file_exists = match &source {
            ContractStorageSource::File { path } => path.exists(),
            ContractStorageSource::Memory => false
        };

        let registered = self
            .registered
            .iter()
            .map(|reg| {
                let address = deployed
                    .iter()
                    .find(|d| d.key_name() == reg.key_name)
                    .map(|d| d.address().to_string());
                ContractStatus {
                    key_name: reg.key_name.clone(),
                    ident: reg.ident.clone(),
                    deployed: address.is_some(),
                    address
                }
            })
            .collect();

        // Recorded in the file but never added to the builder. Such contracts cannot be called and
        // normally abort startup; surfacing them here helps diagnose a stale contracts file.
        let unregistered = deployed
            .iter()
            .filter(|d| !self.registered.iter().any(|r| r.key_name == d.key_name()))
            .map(|d| UnregisteredContract {
                key_name: d.key_name(),
                name: d.name(),
                address: d.address().to_string()
            })
            .collect();

        StatusReport {
            contracts_file: source.to_string(),
            file_exists,
            entry_count: deployed.len(),
            last_updated: container.last_updated(),
            registered,
            unregistered
        }
    }
}

impl OdraCommand for StatusCmd {
    type Output = StatusReport;

    fn exec(
        &self,
        _env: &HostEnv,
        _args: &ArgMatches,
        _types: &CustomTypeSet,
        container: &DeployedContractsContainer
    ) -> Result<Self::Output> {
        Ok(self.report(container))
    }
}

impl From<&StatusCmd> for Command {
    fn from(_value: &StatusCmd) -> Self {
        Command::new(STATUS_SUBCOMMAND)
            .about("Lists deployed contracts and their registration status")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::{self, TestContract};

    #[test]
    fn builds_status_command() {
        let cmd = StatusCmd::default();
        let clap_cmd: Command = (&cmd).into();
        assert_eq!(clap_cmd.get_name(), STATUS_SUBCOMMAND);
    }

    #[test]
    fn registers_contracts() {
        let mut cmd = StatusCmd::default();
        cmd.add_contract::<TestContract>();
        assert_eq!(cmd.registered.len(), 1);
        assert_eq!(cmd.registered[0].key_name, "TestContract");
        assert_eq!(cmd.registered[0].ident, "TestContract");
    }

    #[test]
    fn report_marks_registered_contract_not_deployed() {
        let mut cmd = StatusCmd::default();
        cmd.add_contract::<TestContract>();

        let report = cmd.report(&test_utils::mock_contracts_container());
        assert_eq!(report.registered.len(), 1);
        assert!(!report.registered[0].deployed);
        assert!(report.registered[0].address.is_none());
        assert!(report.unregistered.is_empty());
    }

    #[test]
    fn report_includes_file_metadata() {
        let cmd = StatusCmd::default();
        let report = cmd.report(&test_utils::mock_contracts_container());
        // The mock container is memory-backed and empty: no file, no entries.
        assert!(!report.file_exists);
        assert_eq!(report.entry_count, 0);
    }

    #[test]
    fn runs_against_empty_container() {
        let mut cmd = StatusCmd::default();
        cmd.add_contract::<TestContract>();

        let env = test_utils::mock_host_env();
        let container = test_utils::mock_contracts_container();
        let result = cmd.run(
            &env,
            &ArgMatches::default(),
            &CustomTypeSet::new(),
            &container
        );
        assert!(result.is_ok());
    }

    #[test]
    fn report_cross_references_the_contracts_file() {
        use crate::container::{ContractStorage, FileContractStorage};

        let dir = std::env::temp_dir().join(format!("odra-cli-status-{}", std::process::id()));
        let path = dir.join("contracts.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            &path,
            r#"
time = "2026-09-17"

[[contracts]]
name = "TestContract"
package_name = "Second"
package_hash = "hash-0101010101010101010101010101010101010101010101010101010101010101"

[[contracts]]
name = "Ghost"
package_name = "Ghost"
package_hash = "hash-0202020202020202020202020202020202020202020202020202020202020202"
"#
        )
        .unwrap();
        let storage = FileContractStorage::new(Some(path.clone())).unwrap();
        assert!(storage.read().is_ok());
        let container = DeployedContractsContainer::instance(storage);

        let mut cmd = StatusCmd::default();
        cmd.add_contract_named::<TestContract>("Second".to_string());
        cmd.add_contract::<TestContract>();
        let report = cmd.report(&container);

        assert_eq!(report.contracts_file, path.to_string_lossy());
        assert!(report.file_exists);
        assert_eq!(report.entry_count, 2);
        assert_eq!(report.last_updated, "2026-09-17");
        let second = &report.registered[0];
        assert_eq!(
            (
                second.key_name.as_str(),
                second.ident.as_str(),
                second.deployed
            ),
            ("Second", "TestContract", true)
        );
        assert_eq!(
            second.address.as_deref(),
            Some("hash-0101010101010101010101010101010101010101010101010101010101010101")
        );
        let unnamed = &report.registered[1];
        assert_eq!(
            (unnamed.key_name.as_str(), unnamed.deployed),
            ("TestContract", false)
        );
        assert_eq!(report.unregistered.len(), 1);
        assert_eq!(report.unregistered[0].key_name, "Ghost");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn status(key_name: &str, address: Option<&str>) -> ContractStatus {
        ContractStatus {
            key_name: key_name.to_string(),
            ident: "TestContract".to_string(),
            deployed: address.is_some(),
            address: address.map(str::to_string)
        }
    }

    fn report(
        file_exists: bool,
        entry_count: usize,
        registered: Vec<ContractStatus>,
        unregistered: Vec<UnregisteredContract>
    ) -> StatusReport {
        StatusReport {
            contracts_file: "resources/contracts.toml".to_string(),
            file_exists,
            entry_count,
            last_updated: "2026-09-17".to_string(),
            registered,
            unregistered
        }
    }

    #[test]
    fn report_prints_the_file_and_the_contracts() {
        let Some(out) = test_utils::stdout_of(
            module_path!(),
            "report_prints_the_file_and_the_contracts",
            || {
                report(
                    true,
                    1,
                    vec![status("Second", Some("hash-01")), status("Third", None)],
                    vec![]
                )
                .pretty_print();
                println!("--");
                report(
                    true,
                    2,
                    vec![],
                    vec![UnregisteredContract {
                        key_name: "Ghost".to_string(),
                        name: "Ghost".to_string(),
                        address: "hash-02".to_string()
                    }]
                )
                .pretty_print();
                println!("--");
                report(false, 0, vec![], vec![]).pretty_print();
                println!("--");
                report(true, 0, vec![], vec![]).pretty_print();
            }
        ) else {
            return;
        };
        let parts = out.split("--").collect::<Vec<_>>();
        let (one, two, empty) = (parts[0], parts[1], parts[2]);
        assert!(
            one.contains("Contracts file: resources/contracts.toml"),
            "{out}"
        );
        assert!(one.contains("File status:    exists (1 entry)"), "{out}");
        assert!(one.contains("Last updated:   2026-09-17"), "{out}");
        assert!(one.contains("Registered contracts:"), "{out}");
        assert!(
            one.contains("[deployed]     Second (TestContract) -> hash-01"),
            "{out}"
        );
        assert!(one.contains("[not deployed] Third (TestContract)"), "{out}");
        assert!(!one.contains("not registered"), "{out}");
        assert!(two.contains("File status:    exists (2 entries)"), "{out}");
        assert!(
            two.contains("Deployed but not registered in the builder:"),
            "{out}"
        );
        assert!(two.contains("Ghost (Ghost) -> hash-02"), "{out}");
        assert!(empty.contains("File status:    not found"), "{out}");
        assert!(
            empty.contains("No contracts registered or deployed yet"),
            "{out}"
        );
        assert!(!empty.contains("Registered contracts:"), "{out}");
        assert!(
            parts[3].contains("File status:    exists (0 entries)"),
            "{out}"
        );
    }
}
