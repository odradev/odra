#![allow(missing_docs)]

mod storage;

use odra::prelude::*;

use crate::cep96::storage::{
    Cep96DescriptionStorage, Cep96IconUriStorage, Cep96NameStorage, Cep96ProjectUriStorage
};
pub trait Cep96ContractMetadata {
    /// Contract's human-readable name.
    fn contract_name(&self) -> Option<String>;

    /// Brief description of the contract.
    fn contract_description(&self) -> Option<String>;

    /// URI pointing to the contract's icon image.
    fn contract_icon_uri(&self) -> Option<String>;

    /// URI pointing to the project's website or documentation.
    fn contract_project_uri(&self) -> Option<String>;
}

#[odra::module]
pub struct Cep96 {
    pub contract_name: SubModule<Cep96NameStorage>,
    pub contract_description: SubModule<Cep96DescriptionStorage>,
    pub contract_icon_uri: SubModule<Cep96IconUriStorage>,
    pub contract_project_uri: SubModule<Cep96ProjectUriStorage>
}

#[odra::module]
impl Cep96ContractMetadata for Cep96 {
    fn contract_name(&self) -> Option<String> {
        self.contract_name.get()
    }

    fn contract_description(&self) -> Option<String> {
        self.contract_description.get()
    }

    fn contract_icon_uri(&self) -> Option<String> {
        self.contract_icon_uri.get()
    }

    fn contract_project_uri(&self) -> Option<String> {
        self.contract_project_uri.get()
    }
}

impl Cep96 {
    pub fn init(
        &self,
        name: Option<String>,
        description: Option<String>,
        icon_uri: Option<String>,
        project_uri: Option<String>
    ) {
        if let Some(name) = name {
            self.contract_name.set(name);
        }
        if let Some(description) = description {
            self.contract_description.set(description);
        }
        if let Some(icon_uri) = icon_uri {
            self.contract_icon_uri.set(icon_uri);
        }
        if let Some(project_uri) = project_uri {
            self.contract_project_uri.set(project_uri);
        }
    }
}

/// Contracts the tests deploy. They are outside `cfg(test)` and listed in `Odra.toml`, so
/// `cargo odra test -b casper` builds them to wasm and the tests run on both backends.
mod utils {
    #![allow(missing_docs)]
    #![allow(dead_code)]
    use super::*;

    #[odra::module]
    pub struct Cep96Contract {
        metadata: SubModule<Cep96>
    }

    #[odra::module]
    impl Cep96Contract {
        pub fn init(
            &mut self,
            name: Option<String>,
            description: Option<String>,
            icon_uri: Option<String>,
            project_uri: Option<String>
        ) {
            self.metadata.init(name, description, icon_uri, project_uri);
        }

        delegate! {
            to self.metadata {
                fn contract_name(&self) -> Option<String>;
                fn contract_description(&self) -> Option<String>;
                fn contract_icon_uri(&self) -> Option<String>;
                fn contract_project_uri(&self) -> Option<String>;
            }
        }

        pub fn set_all(&mut self, value: String) {
            self.metadata.contract_name.set(value.clone());
            self.metadata.contract_description.set(value.clone());
            self.metadata.contract_icon_uri.set(value.clone());
            self.metadata.contract_project_uri.set(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::utils::*;
    use super::*;
    use odra::host::{Deployer, HostEnv};
    use odra::prelude::Addressable;

    fn deploy(env: &HostEnv, values: [Option<&str>; 4]) -> Cep96ContractHostRef {
        let [name, description, icon_uri, project_uri] = values.map(|v| v.map(String::from));
        Cep96Contract::deploy(
            env,
            Cep96ContractInitArgs {
                name,
                description,
                icon_uri,
                project_uri
            }
        )
    }

    #[test]
    fn init_stores_each_value_under_its_named_key() {
        let env = odra_test::env();
        let contract = deploy(&env, [Some("n"), Some("d"), Some("i"), Some("p")]);

        assert_eq!(contract.contract_name(), Some("n".to_string()));
        assert_eq!(contract.contract_description(), Some("d".to_string()));
        assert_eq!(contract.contract_icon_uri(), Some("i".to_string()));
        assert_eq!(contract.contract_project_uri(), Some("p".to_string()));

        for key in [
            "contract_name",
            "contract_description",
            "contract_icon_uri",
            "contract_project_uri"
        ] {
            assert!(
                env.get_named_value(&contract.address(), key).is_some(),
                "{key} not set"
            );
        }
    }

    #[test]
    fn values_not_given_stay_unset() {
        let env = odra_test::env();
        let contract = deploy(&env, [None, None, None, None]);

        assert_eq!(contract.contract_name(), None);
        assert_eq!(contract.contract_description(), None);
        assert_eq!(contract.contract_icon_uri(), None);
        assert_eq!(contract.contract_project_uri(), None);
    }

    /// The storage `set` writes a value only once; this records that a later `set` keeps the first one.
    #[test]
    fn a_value_once_set_is_kept() {
        let env = odra_test::env();
        let mut contract = deploy(&env, [Some("n"), Some("d"), Some("i"), Some("p")]);

        contract.set_all("other".to_string());

        assert_eq!(contract.contract_name(), Some("n".to_string()));
        assert_eq!(contract.contract_description(), Some("d".to_string()));
        assert_eq!(contract.contract_icon_uri(), Some("i".to_string()));
        assert_eq!(contract.contract_project_uri(), Some("p".to_string()));
    }

    #[test]
    fn a_value_not_given_at_init_can_be_set_later() {
        let env = odra_test::env();
        let mut contract = deploy(&env, [None, None, None, None]);

        contract.set_all("later".to_string());

        assert_eq!(contract.contract_name(), Some("later".to_string()));
        assert_eq!(contract.contract_project_uri(), Some("later".to_string()));
    }
}
