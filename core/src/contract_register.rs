use crate::call_def::CallDef;
use crate::prelude::*;
use crate::{casper_types::bytesrepr::Bytes, VmError};
use crate::{ContractContainer, ContractEnv};

/// The version of a contract at an address, counted from 0.
pub type ContractVersion = u32;

/// A struct representing a contract register that maps an address to a contract.
///
/// A register is a central place where all contracts are stored. It is used by the
/// host side to manage and/or call contracts.
///
/// The containers are shared ([Rc]): a backend takes the one it calls with
/// [get_shared](Self::get_shared) and releases the register for the call, during which the
/// contract may deploy or upgrade another one.
#[derive(Default)]
pub struct ContractRegister {
    contracts: BTreeMap<(Address, ContractVersion), Rc<ContractContainer>>,
    versions_count: BTreeMap<Address, ContractVersion>
}

impl ContractRegister {
    /// Adds a contract to the register.
    pub fn add(&mut self, addr: Address, container: ContractContainer) {
        let new_version = match self.versions_count.get(&addr) {
            Some(version_number) => version_number + 1,
            None => 0
        };
        self.contracts
            .insert((addr, new_version), Rc::new(container));
        self.versions_count.insert(addr, new_version);
    }

    /// Whether code named `name` is registered at `addr`, as any of its versions.
    pub fn is_registered(&self, addr: &Address, name: &str) -> bool {
        self.contracts
            .range((*addr, 0)..=(*addr, ContractVersion::MAX))
            .any(|(_, contract)| contract.name() == name)
    }

    /// Calls the entry point with the given call definition in the given contract environment.
    ///
    /// Returns bytes representing the result of the call or an error if the address
    /// is not present in the register.
    pub fn call(
        &self,
        addr: &Address,
        contract_env: ContractEnv,
        call_def: CallDef
    ) -> OdraResult<Bytes> {
        if let Some(contract) = self.get(addr) {
            return contract.call(contract_env, call_def);
        }
        Err(OdraError::VmError(VmError::InvalidContractAddress))
    }

    /// Returns the latest contract container for the given address.
    pub fn get(&self, addr: &Address) -> Option<&ContractContainer> {
        let latest_version = self.versions_count.get(addr).unwrap_or(&0);
        self.contracts
            .get(&(*addr, *latest_version))
            .map(|container| &**container)
    }

    /// Returns the latest contract container for the given address, shared, so that the
    /// register can be borrowed again, or changed, while the contract runs.
    pub fn get_shared(&self, addr: &Address) -> Option<Rc<ContractContainer>> {
        let latest_version = self.versions_count.get(addr).unwrap_or(&0);
        self.contracts.get(&(*addr, *latest_version)).cloned()
    }

    /// Returns the name of the contract at the given address.
    pub fn get_name(&self, addr: &Address) -> Option<&str> {
        let latest_version = self.versions_count.get(addr).unwrap_or(&0);
        match self.contracts.get(&(*addr, *latest_version)) {
            Some(contract) => Some(contract.name()),
            None => None
        }
    }

    /// Returns the address of the contract with the given name.
    pub fn get_address(&self, name: &str) -> Option<Address> {
        self.contracts
            .iter()
            .find(|contract| contract.1.name() == name)
            .map(|a| a.0 .0)
    }

    /// Returns the latest contract container for the given address, to change it. A container
    /// handed out by [get_shared](Self::get_shared) and still in use is not changed, it is replaced.
    pub fn get_mut(&mut self, addr: &Address) -> Option<&mut ContractContainer> {
        let latest_version = self.versions_count.get(addr).unwrap_or(&0);
        self.contracts
            .get_mut(&(*addr, *latest_version))
            .map(Rc::make_mut)
    }

    /// Returns the latest version of every contract, for [revert_to](Self::revert_to).
    pub fn versions(&self) -> BTreeMap<Address, ContractVersion> {
        self.versions_count.clone()
    }

    /// Forgets the contracts and versions added since `versions` was taken by
    /// [versions](Self::versions).
    pub fn revert_to(&mut self, versions: &BTreeMap<Address, ContractVersion>) {
        self.contracts.retain(|(addr, version), _| {
            versions.get(addr).is_some_and(|latest| version <= latest)
        });
        self.versions_count = versions.clone();
    }

    /// Post install hook.
    pub fn post_install(&mut self, addr: &Address) {
        if let Some(contract) = self.get_mut(addr) {
            contract.post_install();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry_point_callback::{EntryPoint, EntryPointsCaller};
    use crate::test_context::{contract, memory_env};
    use casper_types::RuntimeArgs;

    /// A contract with the entry points `init` and `ep`; `ep` tells the versions apart.
    fn container(name: &str, ep: &str) -> ContractContainer {
        let entry_points = vec![
            EntryPoint::new(String::from("init"), vec![]),
            EntryPoint::new(String::from(ep), vec![]),
        ];
        let caller = EntryPointsCaller::new(entry_points, |_, _| Ok(Bytes::new()));
        ContractContainer::new(name, caller)
    }

    fn call(register: &ContractRegister, addr: Address, ep: &str) -> OdraResult<Bytes> {
        let (env, _) = memory_env();
        let call_def = CallDef::new(ep, true, RuntimeArgs::new());
        register.call(&addr, (*env).clone(), call_def)
    }

    fn has(container: Option<&ContractContainer>, ep: &str) -> bool {
        container.unwrap().entry_points_caller().has_entry_point(ep)
    }

    #[test]
    fn the_latest_version_answers() {
        let mut register = ContractRegister::default();
        register.add(contract(1), container("A", "v0"));
        register.add(contract(1), container("A2", "v1"));

        assert_eq!(register.versions().get(&contract(1)), Some(&1));
        assert!(has(register.get(&contract(1)), "v1"));
        assert!(has(register.get_mut(&contract(1)).map(|c| &*c), "v1"));
        assert!(has(register.get_shared(&contract(1)).as_deref(), "v1"));
        assert_eq!(register.get_name(&contract(1)), Some("A2"));
        assert!(call(&register, contract(1), "v1").is_ok());
        assert!(call(&register, contract(1), "v0").is_err());
    }

    #[test]
    fn every_version_and_address_is_found_by_name() {
        let mut register = ContractRegister::default();
        register.add(contract(1), container("A", "v0"));
        register.add(contract(1), container("A2", "v1"));
        register.add(contract(2), container("B", "v0"));

        assert!(register.is_registered(&contract(1), "A"));
        assert!(register.is_registered(&contract(1), "A2"));
        assert!(!register.is_registered(&contract(1), "B"));
        assert_eq!(register.get_address("A2"), Some(contract(1)));
        assert_eq!(register.get_address("B"), Some(contract(2)));
        assert_eq!(register.get_address("C"), None);
    }

    #[test]
    fn a_call_to_an_unknown_address_fails() {
        let register = ContractRegister::default();
        assert_eq!(
            call(&register, contract(1), "v0"),
            Err(OdraError::VmError(VmError::InvalidContractAddress))
        );
    }

    #[test]
    fn revert_to_goes_back_to_the_versions_given() {
        let mut register = ContractRegister::default();
        register.add(contract(1), container("A", "v0"));
        let versions = register.versions();
        register.add(contract(1), container("A", "v1"));
        register.add(contract(2), container("B", "v0"));

        register.revert_to(&versions);

        assert_eq!(register.versions(), versions);
        assert!(has(register.get(&contract(1)), "v0"));
        assert!(register.get(&contract(2)).is_none());
        register.add(contract(1), container("A", "v2"));
        assert_eq!(register.versions().get(&contract(1)), Some(&1));
        assert!(has(register.get(&contract(1)), "v2"));
    }

    #[test]
    fn post_install_ends_the_installation_of_the_latest_version() {
        let mut register = ContractRegister::default();
        register.add(contract(1), container("A", "v0"));
        register.add(contract(1), container("A", "v1"));

        register.post_install(&contract(1));

        assert_eq!(
            call(&register, contract(1), "init"),
            Err(OdraError::VmError(VmError::InvalidContext))
        );
    }
}
