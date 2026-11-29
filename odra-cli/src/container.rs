use std::{fs::File, io::Write, path::PathBuf, str::FromStr};

use odra::{
    contract_def::HasIdent,
    host::{HostEnv, HostRef, HostRefLoader},
    prelude::{Address, Addressable},
    OdraContract
};
use serde_derive::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    cmd::args::{DEPLOY_MODE_ARCHIVE, DEPLOY_MODE_OVERRIDE},
    log,
    utils::get_default_contracts_file
};

#[derive(Error, Debug)]
pub enum ContractError {
    #[error("TOML serialization error")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("TOML deserialization error")]
    TomlDeserialize(#[from] toml::de::Error),
    #[error("Couldn't read file")]
    Io(#[from] std::io::Error),
    #[error("Couldn't find contract `{0}`")]
    NotFound(String),
    #[error("Couldn't find schema file for contract `{0}`")]
    SchemaFileNotFound(String),
    #[error("Contract `{0}` already exists")]
    ContractExists(String)
}

#[derive(Debug)]
pub(crate) enum ContractStorageSource {
    #[cfg_attr(not(test), allow(dead_code))]
    Memory,
    File {
        path: PathBuf
    }
}

impl std::fmt::Display for ContractStorageSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Memory => f.write_str("Memory"),
            Self::File { path } => f.write_str(&path.to_string_lossy())
        }
    }
}

/// Represents storage for deployed contracts.
/// This trait defines the methods for reading and writing contract data.
pub(crate) trait ContractStorage {
    /// Reads the contract data from the storage.
    fn read(&self) -> Result<ContractsData, ContractError>;
    /// Writes the contract data to the storage.
    fn write(&mut self, data: &ContractsData) -> Result<(), ContractError>;
    /// Creates a backup copy of the contract data.
    fn backup(&self) -> Result<(), ContractError>;
    fn source(&self) -> ContractStorageSource;
}

/// Represents the data structure for storing deployed contracts in a TOML file.
pub(crate) struct FileContractStorage {
    file_path: PathBuf
}

impl FileContractStorage {
    pub fn new(custom_path: Option<PathBuf>) -> Result<Self, ContractError> {
        let mut path = project_root::get_project_root().unwrap_or_default();
        match &custom_path {
            Some(path_str) if !path_str.to_str().unwrap_or_default().is_empty() => {
                path.push(path_str);
            }
            _ => {
                let default_file = get_default_contracts_file();
                path.push(&default_file);
            }
        }
        if !path.exists() {
            let parent_path = path.parent().ok_or_else(|| {
                ContractError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "Parent directory not found"
                ))
            })?;
            std::fs::create_dir_all(parent_path)?;
        }

        Ok(Self { file_path: path })
    }
}

impl ContractStorage for FileContractStorage {
    fn read(&self) -> Result<ContractsData, ContractError> {
        let file = std::fs::read_to_string(&self.file_path).map_err(ContractError::Io)?;
        toml::from_str(&file).map_err(ContractError::TomlDeserialize)
    }

    fn write(&mut self, data: &ContractsData) -> Result<(), ContractError> {
        let content = toml::to_string_pretty(&data).map_err(ContractError::TomlSerialize)?;
        let mut file = File::create(&self.file_path).map_err(ContractError::Io)?;
        file.write_all(content.as_bytes())
            .map_err(ContractError::Io)?;
        Ok(())
    }

    fn backup(&self) -> Result<(), ContractError> {
        let mut new_path = self.file_path.with_extension("old");
        while new_path.exists() {
            new_path = new_path.with_added_extension("old");
        }
        std::fs::copy(&self.file_path, new_path).map_err(ContractError::Io)?;
        Ok(())
    }

    fn source(&self) -> ContractStorageSource {
        ContractStorageSource::File {
            path: self.file_path.clone()
        }
    }
}

/// This trait defines the methods for providing access to deployed contracts.
pub trait ContractProvider {
    /// Gets a reference to the contract.
    ///
    /// Returns a reference to the contract if it is found, otherwise returns an error.
    fn contract_ref<T: OdraContract + 'static>(
        &self,
        env: &HostEnv
    ) -> Result<T::HostRef, ContractError>;

    /// Gets a reference to the named contract.
    ///
    /// Returns a reference to the contract if it is found, otherwise returns an error.
    fn contract_ref_named<T: OdraContract + 'static>(
        &self,
        env: &HostEnv,
        name: Option<String>
    ) -> Result<T::HostRef, ContractError>;

    /// Returns a list of all deployed contracts with their names and addresses.
    fn all_contracts(&self) -> Vec<DeployedContract>;

    /// Returns the contract address.
    fn address_by_name(&self, name: &str) -> Option<Address>;
}

/// Struct representing the deployed contracts.
///
/// This struct is used to store the contracts name and address at the deploy
/// time and to retrieve a reference to the contract at runtime.
///
/// The data is stored in a TOML file `deployed_contracts.toml` in the
/// `{project_root}/resources` directory.
pub struct DeployedContractsContainer {
    data: std::cell::RefCell<ContractsData>,
    storage: std::cell::RefCell<Box<dyn ContractStorage>>
}

impl DeployedContractsContainer {
    /// Wraps already read data and the storage it came from.
    pub(crate) fn with_data(data: ContractsData, storage: impl ContractStorage + 'static) -> Self {
        Self {
            data: std::cell::RefCell::new(data),
            storage: std::cell::RefCell::new(Box::new(storage))
        }
    }

    /// Creates a new instance.
    pub(crate) fn instance(storage: impl ContractStorage + 'static) -> Self {
        match storage.read() {
            Ok(data) => Self {
                data: std::cell::RefCell::new(data),
                storage: std::cell::RefCell::new(Box::new(storage))
            },
            Err(_) => Self {
                data: std::cell::RefCell::new(Default::default()),
                storage: std::cell::RefCell::new(Box::new(storage))
            }
        }
    }

    pub fn apply_deploy_mode(&self, mode: String) -> Result<(), ContractError> {
        match mode.as_str() {
            DEPLOY_MODE_OVERRIDE => {
                self.data.borrow_mut().contracts.clear();
                let data = self.data.borrow();
                let mut storage = self.storage.borrow_mut();
                storage.write(&data)?;
                log("Contracts configuration has been overridden");
            }
            DEPLOY_MODE_ARCHIVE => {
                self.storage.borrow().backup()?;
                self.data.borrow_mut().contracts.clear();
                let data = self.data.borrow();
                let mut storage = self.storage.borrow_mut();
                storage.write(&data)?;
                log("Starting fresh deployment. Previous contracts configuration has been backed up.");
            }
            _ => {} // default mode does nothing
        }
        Ok(())
    }

    /// Adds a contract to the container.
    pub fn add_contract_named<T: HostRef + HasIdent>(
        &self,
        contract: &T,
        package_name: Option<String>
    ) -> Result<(), ContractError> {
        // Try to add the contract - will fail if package_name already exists
        self.data
            .borrow_mut()
            .add_contract::<T>(contract.address(), package_name)?;

        // Save to storage
        let data = self.data.borrow();
        let mut storage = self.storage.borrow_mut();
        storage.write(&data)
    }

    /// Adds a contract to the container.
    pub fn add_contract<T: HostRef + HasIdent>(&self, contract: &T) -> Result<(), ContractError> {
        self.add_contract_named(contract, None)
    }

    /// Returns the timestamp of the last write to the contracts file (RFC 3339).
    pub fn last_updated(&self) -> String {
        self.data.borrow().last_updated.clone()
    }

    pub(crate) fn source(&self) -> ContractStorageSource {
        self.storage.borrow().source()
    }
}

impl ContractProvider for DeployedContractsContainer {
    fn contract_ref<T: OdraContract + 'static>(
        &self,
        env: &HostEnv
    ) -> Result<T::HostRef, ContractError> {
        self.contract_ref_named::<T>(env, None)
    }

    fn contract_ref_named<T: OdraContract + 'static>(
        &self,
        env: &HostEnv,
        package_name: Option<String>
    ) -> Result<T::HostRef, ContractError> {
        let name = package_name.unwrap_or(T::HostRef::ident());
        self.data
            .borrow()
            .contracts()
            .iter()
            .find(|c| c.key_name() == name)
            .map(|c| Address::from_str(&c.package_hash).ok())
            .and_then(|opt| opt.map(|addr| <T as HostRefLoader<T::HostRef>>::load(env, addr)))
            .ok_or(ContractError::NotFound(T::HostRef::ident()))
    }

    fn all_contracts(&self) -> Vec<DeployedContract> {
        self.data.borrow().contracts().clone()
    }

    fn address_by_name(&self, package_name: &str) -> Option<Address> {
        self.data
            .borrow()
            .contracts()
            .iter()
            .find(|c| c.key_name() == package_name)
            .and_then(|c| Address::from_str(&c.package_hash).ok())
    }
}

/// This struct represents a contract in the `deployed_contracts.toml` file.
#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct DeployedContract {
    name: String,
    #[serde(default)]
    package_name: String,
    package_hash: String
}

impl DeployedContract {
    fn new<T: HasIdent>(address: Address, name: Option<String>) -> Self {
        let contract_name = name.unwrap_or_else(|| T::ident());
        Self {
            name: T::ident(),
            package_name: contract_name,
            package_hash: address.to_string()
        }
    }

    pub fn key_name(&self) -> String {
        if self.package_name.is_empty() {
            self.name.clone()
        } else {
            self.package_name.clone()
        }
    }

    pub fn name(&self) -> String {
        self.name.clone()
    }

    pub fn address(&self) -> Address {
        Address::from_str(&self.package_hash).unwrap()
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
pub(crate) struct ContractsData {
    #[serde(alias = "time")]
    last_updated: String,
    contracts: Vec<DeployedContract>
}

/// The current UTC time as RFC 3339 with whole seconds, e.g. `2026-11-17T15:34:25Z`.
fn now_rfc3339() -> String {
    jiff::Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

impl Default for ContractsData {
    fn default() -> Self {
        Self {
            last_updated: now_rfc3339(),
            contracts: Vec::new()
        }
    }
}

impl ContractsData {
    pub fn add_contract<T: HasIdent>(
        &mut self,
        address: Address,
        package_name: Option<String>
    ) -> Result<(), ContractError> {
        let contract = DeployedContract::new::<T>(address, package_name);

        // Check if a contract with this package_name already exists
        if self
            .contracts
            .iter()
            .any(|c| c.package_name == contract.package_name)
        {
            return Err(ContractError::ContractExists(contract.package_name));
        }

        self.contracts.push(contract);
        self.last_updated = now_rfc3339();
        Ok(())
    }

    fn contracts(&self) -> &Vec<DeployedContract> {
        &self.contracts
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use odra::host::{Deployer, NoArgs};

    use super::*;
    use crate::test_utils::TestContract;

    /// A memory storage that records what is done to it.
    #[derive(Clone, Default)]
    struct RecordingStorage {
        data: ContractsData,
        log: Rc<RefCell<Vec<String>>>
    }

    impl ContractStorage for RecordingStorage {
        fn read(&self) -> Result<ContractsData, ContractError> {
            Ok(self.data.clone())
        }

        fn write(&mut self, data: &ContractsData) -> Result<(), ContractError> {
            let names = data
                .contracts()
                .iter()
                .map(DeployedContract::key_name)
                .collect::<Vec<_>>();
            self.log
                .borrow_mut()
                .push(format!("write [{}]", names.join(", ")));
            Ok(())
        }

        fn backup(&self) -> Result<(), ContractError> {
            self.log.borrow_mut().push("backup".to_string());
            Ok(())
        }

        fn source(&self) -> ContractStorageSource {
            ContractStorageSource::Memory
        }
    }

    const ADDRESS: &str = "hash-0101010101010101010101010101010101010101010101010101010101010101";

    fn data_with(entries: &[(&str, &str)]) -> ContractsData {
        let mut data = ContractsData::default();
        for (name, package_name) in entries {
            data.contracts.push(DeployedContract {
                name: name.to_string(),
                package_name: package_name.to_string(),
                package_hash: ADDRESS.to_string()
            });
        }
        data
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("odra-cli-container-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn odra_vm_env() -> HostEnv {
        HostEnv::new(odra_vm::OdraVmHost::new(odra_vm::OdraVm::new()))
    }

    #[test]
    fn file_storage_creates_the_missing_directories() {
        let dir = temp_dir("parent");
        let path = dir.join("a").join("contracts.toml");
        let storage = FileContractStorage::new(Some(path.clone())).unwrap();
        assert!(dir.join("a").is_dir());
        assert!(!path.exists());
        assert_eq!(storage.source().to_string(), path.to_string_lossy());
    }

    #[test]
    fn file_storage_defaults_to_the_default_file() {
        let expected = project_root::get_project_root()
            .unwrap_or_default()
            .join(get_default_contracts_file());
        for custom_path in [None, Some(PathBuf::new())] {
            let storage = FileContractStorage::new(custom_path).unwrap();
            assert_eq!(storage.source().to_string(), expected.to_string_lossy());
        }
    }

    #[test]
    fn file_storage_reads_what_it_wrote() {
        let path = temp_dir("roundtrip").join("contracts.toml");
        let mut storage = FileContractStorage::new(Some(path.clone())).unwrap();
        let data = data_with(&[("TestContract", "Second")]);
        storage.write(&data).unwrap();
        let read = storage.read().unwrap();
        assert_eq!(read.last_updated, data.last_updated);
        assert_eq!(read.contracts().len(), 1);
        assert_eq!(read.contracts()[0].key_name(), "Second");
        assert_eq!(read.contracts()[0].name(), "TestContract");
        assert_eq!(read.contracts()[0].address().to_string(), ADDRESS);
    }

    #[test]
    fn backup_keeps_every_older_copy() {
        let dir = temp_dir("backup");
        let path = dir.join("contracts.toml");
        let mut storage = FileContractStorage::new(Some(path.clone())).unwrap();
        storage.write(&data_with(&[("A", "A")])).unwrap();
        storage.backup().unwrap();
        storage.write(&data_with(&[("B", "B")])).unwrap();
        storage.backup().unwrap();
        storage.write(&data_with(&[("C", "C")])).unwrap();
        storage.backup().unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        assert!(read("contracts.old").contains("name = \"A\""));
        assert!(read("contracts.old.old").contains("name = \"B\""));
        assert!(read("contracts.old.old.old").contains("name = \"C\""));
    }

    #[test]
    fn instance_reads_the_stored_contracts() {
        let storage = RecordingStorage {
            data: data_with(&[("TestContract", "Second")]),
            ..Default::default()
        };
        let container = DeployedContractsContainer::instance(storage);
        assert_eq!(
            container.address_by_name("Second").map(|a| a.to_string()),
            Some(ADDRESS.to_string())
        );
    }

    fn container_with_one_contract() -> (DeployedContractsContainer, Rc<RefCell<Vec<String>>>) {
        let storage = RecordingStorage::default();
        let log = storage.log.clone();
        let container =
            DeployedContractsContainer::with_data(data_with(&[("TestContract", "First")]), storage);
        (container, log)
    }

    #[test]
    fn override_mode_clears_and_writes_the_contracts() {
        let (container, log) = container_with_one_contract();
        container
            .apply_deploy_mode(DEPLOY_MODE_OVERRIDE.to_string())
            .unwrap();
        assert!(container.all_contracts().is_empty());
        assert_eq!(*log.borrow(), vec!["write []"]);
    }

    #[test]
    fn archive_mode_backs_up_then_clears_and_writes() {
        let (container, log) = container_with_one_contract();
        container
            .apply_deploy_mode(DEPLOY_MODE_ARCHIVE.to_string())
            .unwrap();
        assert!(container.all_contracts().is_empty());
        assert_eq!(*log.borrow(), vec!["backup", "write []"]);
    }

    #[test]
    fn default_mode_keeps_the_contracts() {
        let (container, log) = container_with_one_contract();
        container.apply_deploy_mode("default".to_string()).unwrap();
        assert_eq!(container.all_contracts().len(), 1);
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn added_contract_is_written_and_found_by_its_package_name() {
        let env = odra_vm_env();
        let contract = TestContract::deploy(&env, NoArgs);
        let (container, log) = container_with_one_contract();
        container
            .add_contract_named(&contract, Some("Second".to_string()))
            .unwrap();
        assert_eq!(*log.borrow(), vec!["write [First, Second]"]);

        let added = &container.all_contracts()[1];
        assert_eq!(added.name(), "TestContract");
        assert_eq!(added.key_name(), "Second");
        assert_eq!(
            container.address_by_name("Second"),
            Some(contract.address())
        );
        assert_eq!(container.address_by_name("TestContract"), None);
        let loaded = container
            .contract_ref_named::<TestContract>(&env, Some("Second".to_string()))
            .unwrap();
        assert_eq!(loaded.address(), contract.address());
        assert!(matches!(
            container.contract_ref::<TestContract>(&env),
            Err(ContractError::NotFound(_))
        ));
    }

    #[test]
    fn package_names_are_unique_but_types_are_not() {
        let env = odra_vm_env();
        let contract = TestContract::deploy(&env, NoArgs);
        let (container, _) = container_with_one_contract();
        let err = container
            .add_contract_named(&contract, Some("First".to_string()))
            .unwrap_err();
        assert!(
            matches!(&err, ContractError::ContractExists(name) if name == "First"),
            "{err:?}"
        );
        container.add_contract(&contract).unwrap();
        assert_eq!(
            container.address_by_name("TestContract"),
            Some(contract.address())
        );
    }

    #[test]
    fn adding_a_contract_updates_the_timestamp() {
        let mut data: ContractsData =
            toml::from_str("time = \"2026-09-17\"\ncontracts = []\n").unwrap();
        data.add_contract::<TestContract>(Address::from_str(ADDRESS).unwrap(), None)
            .unwrap();
        let container = DeployedContractsContainer::with_data(data, RecordingStorage::default());
        let updated = container.last_updated();
        // e.g. 2026-11-17T15:34:25Z
        assert_eq!(updated.len(), 20, "{updated}");
        assert_eq!(&updated[10..11], "T", "{updated}");
        assert!(updated.ends_with('Z'), "{updated}");
        assert!(updated.as_str() > "2026-09-17", "{updated}");
    }

    #[test]
    fn entry_without_a_package_name_is_found_by_its_name() {
        let data: ContractsData = toml::from_str(&format!(
            "last_updated = \"x\"\n[[contracts]]\nname = \"Token\"\npackage_hash = \"{ADDRESS}\"\n"
        ))
        .unwrap();
        let container = DeployedContractsContainer::with_data(data, RecordingStorage::default());
        assert_eq!(container.all_contracts()[0].key_name(), "Token");
        assert!(container.address_by_name("Token").is_some());
    }
}
