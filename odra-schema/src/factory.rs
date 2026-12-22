//! The schema of [Children], the submodule of a factory, and of its events.

use casper_contract_schema::{
    CustomType, Event, NamedCLType, StorageField, StorageKind, UserError
};
use casper_event_standard::EventInstance;
use odra_core::factory::{ChildDeployed, ChildUpgraded, Children};
use odra_core::prelude::*;

use crate::{
    custom_struct, struct_member, NamedCLTyped, SchemaCustomTypes, SchemaErrors, SchemaEvents,
    SchemaStorageLayout
};

impl NamedCLTyped for ChildDeployed {
    fn ty() -> NamedCLType {
        NamedCLType::Custom(ChildDeployed::name())
    }
}

impl NamedCLTyped for ChildUpgraded {
    fn ty() -> NamedCLType {
        NamedCLType::Custom(ChildUpgraded::name())
    }
}

impl SchemaCustomTypes for ChildDeployed {
    fn schema_types() -> Vec<Option<CustomType>> {
        vec![Some(child_event_type(&ChildDeployed::name()))]
    }
}

impl SchemaCustomTypes for ChildUpgraded {
    fn schema_types() -> Vec<Option<CustomType>> {
        vec![Some(child_event_type(&ChildUpgraded::name()))]
    }
}

fn child_event_type(name: &str) -> CustomType {
    custom_struct(
        name,
        vec![
            struct_member::<String>("kind"),
            struct_member::<String>("name"),
            struct_member::<Address>("address"),
        ]
    )
}

impl<T> SchemaEvents for Children<T> {
    fn schema_events() -> Vec<Event> {
        vec![
            crate::event(&ChildDeployed::name()),
            crate::event(&ChildUpgraded::name()),
        ]
    }

    fn custom_types() -> Vec<Option<CustomType>> {
        ChildDeployed::schema_types()
            .into_iter()
            .chain(ChildUpgraded::schema_types())
            .collect()
    }
}

/// `Children` has no entry points; a factory exposes its reads with `delegate!`.
impl<T> crate::SchemaEntrypoints for Children<T> {
    fn schema_entrypoints() -> Vec<casper_contract_schema::Entrypoint> {
        Vec::new()
    }
}

impl<T> SchemaErrors for Children<T> {
    fn schema_errors() -> Vec<UserError> {
        Vec::new()
    }
}

impl<T> SchemaStorageLayout for Children<T> {
    fn storage_kind() -> StorageKind {
        StorageKind::Module {
            fields: vec![
                StorageField::new(
                    "names",
                    1,
                    <List<String> as SchemaStorageLayout>::storage_kind()
                ),
                StorageField::new(
                    "names_by_address",
                    2,
                    <Mapping<Address, String> as SchemaStorageLayout>::storage_kind()
                ),
            ]
        }
    }

    fn custom_types() -> Vec<Option<CustomType>> {
        Vec::new()
    }
}
