//! A module providing functionality for defining the Casper Contract Schema.
//!
//! It includes traits for defining entrypoints, events, custom types, errors and the storage layout, as well
//! as functions for creating various schema elements such as arguments, entrypoints, struct members, enum
//! variants, custom types, events, and errors.
use std::{collections::BTreeSet, env, path::PathBuf};

pub use casper_contract_schema;
use casper_contract_schema::{
    Access, Argument, CallMethod, ContractSchema, CustomType, Entrypoint, EnumVariant, Event,
    NamedCLType, StructMember, Toolkit, UserError
};

use convert_case::{Boundary, Case, Casing};

use odra_core::args::EntrypointArgument;
use odra_core::module::SubModule;

/// The version of the [ContractSchema] format, bumped on breaking changes so readers (e.g.
/// `odra-storage-reader`) can reject schema files they cannot read.
pub const CONTRACT_SCHEMA_VERSION: u8 = 1;
/// The version of Odra the contract is built with (odra-schema is versioned together with odra).
const ODRA_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(feature = "codec")]
pub mod codec;
mod custom_type;
mod storage_layout;
mod ty;

pub use casper_contract_schema::{KeyEncoding, StorageField, StorageKind};
pub use storage_layout::{
    dictionary, named_key, readable_fields, resolve_storage, resolve_storage_with, FieldStorage,
    ReadableField, SchemaStorageLayout, StorageLayoutError, StorageLocation, StorageQuery
};
pub use ty::NamedCLTyped;

/// Trait representing schema entrypoints.
pub trait SchemaEntrypoints {
    /// Returns a vector of [Entrypoint]s.
    fn schema_entrypoints() -> Vec<Entrypoint>;

    /// The `#[odra(offchain)]` functions of the module: callable on the host (tests, scripts,
    /// odra-cli), never deployed, so not part of the contract schema.
    fn schema_offchain_entrypoints() -> Vec<Entrypoint> {
        Vec::new()
    }
}

/// Trait representing schema events.
pub trait SchemaEvents {
    /// Returns a vector of [Event]s.
    fn schema_events() -> Vec<Event> {
        vec![]
    }

    /// Returns a vector of [CustomType]s.
    ///
    /// This method is used to define custom types that are used in the events.
    /// An event itself is a [CustomType] and can have a custom type as its payload.
    fn custom_types() -> Vec<Option<CustomType>> {
        vec![]
    }
}

/// Trait for defining custom types in a schema.
pub trait SchemaCustomTypes {
    /// Returns a vector of optional [CustomType]s.
    fn schema_types() -> Vec<Option<CustomType>> {
        vec![]
    }
}

/// A trait for defining schema user errors.
pub trait SchemaErrors {
    /// Returns a vector of [UserError]s.
    fn schema_errors() -> Vec<UserError> {
        vec![]
    }
}

/// Represents a custom element in the schema.
pub trait SchemaCustomElement {}

impl<T: SchemaCustomElement> SchemaErrors for T {}
impl<T: SchemaCustomElement> SchemaEvents for T {}

/// Creates a new argument.
pub fn argument<T: NamedCLTyped + EntrypointArgument>(name: &str) -> Argument {
    if T::is_required() {
        Argument::new(name, "", <T as NamedCLTyped>::ty())
    } else {
        Argument::new_opt(name, "", <T as NamedCLTyped>::ty())
    }
}

/// Creates a new entrypoint.
pub fn entry_point<T: NamedCLTyped>(
    name: &str,
    description: &str,
    is_mutable: bool,
    is_payable: bool,
    arguments: Vec<Argument>
) -> Entrypoint {
    Entrypoint {
        name: name.into(),
        description: Some(description.to_string()),
        is_mutable,
        is_payable,
        arguments,
        return_ty: T::ty().into(),
        is_contract_context: true,
        access: Access::Public
    }
}

/// Returns the description of the `name` entry point of the submodule a `delegate!` block
/// forwards to, or `fallback` if the submodule does not describe it.
///
/// The `#[odra::module]` macro cannot see the submodule's source, so the description is looked
/// up in the submodule's [SchemaEntrypoints] instead. The closure is never called: it only lets
/// the compiler infer the submodule type `M` from the delegation target, e.g. `|m| &m.metadata`.
pub fn delegated_description<P, M: SchemaEntrypoints>(
    _target: impl FnOnce(&P) -> &SubModule<M>,
    name: &str,
    fallback: &str
) -> String {
    M::schema_entrypoints()
        .into_iter()
        .find(|ep| ep.name == name)
        .and_then(|ep| ep.description)
        .filter(|description| !description.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

/// Creates a new struct member.
pub fn struct_member<T: NamedCLTyped>(name: &str) -> StructMember {
    StructMember {
        name: name.to_string(),
        description: None,
        ty: T::ty().into()
    }
}

/// Creates a new enum variant.
pub fn enum_typed_variant<T: NamedCLTyped>(name: &str, discriminant: u16) -> EnumVariant {
    EnumVariant {
        name: name.to_string(),
        description: None,
        discriminant,
        ty: T::ty().into()
    }
}

/// Creates a new enum variant of type [NamedCLType::Unit].
pub fn enum_variant(name: &str, discriminant: u16) -> EnumVariant {
    enum_typed_variant::<()>(name, discriminant)
}

/// Creates a new enum variant of type [NamedCLType::Custom].
pub fn enum_custom_type_variant(name: &str, discriminant: u16, custom_type: &str) -> EnumVariant {
    EnumVariant {
        name: name.to_string(),
        description: None,
        discriminant,
        ty: NamedCLType::Custom(custom_type.into()).into()
    }
}

/// Creates a new [CustomType] of type struct.
pub fn custom_struct(name: &str, members: Vec<StructMember>) -> CustomType {
    CustomType::Struct {
        name: name.into(),
        description: None,
        members
    }
}

/// Creates a new [CustomType] of type enum.
pub fn custom_enum(name: &str, variants: Vec<EnumVariant>) -> CustomType {
    CustomType::Enum {
        name: name.into(),
        description: None,
        variants
    }
}

/// Creates a new [Event].  
pub fn event(name: &str) -> Event {
    Event {
        name: name.into(),
        ty: name.into()
    }
}

/// Creates a new [UserError].
pub fn error(name: &str, description: &str, discriminant: u16) -> UserError {
    UserError {
        name: name.into(),
        description: Some(description.into()),
        discriminant
    }
}

/// Checks that no two errors of a contract share a code. The error names the code and the errors
/// that use it.
///
/// A contract reverts with a bare number (`User error: 1`), and the errors of all the modules it
/// is composed of share one range of codes. When two of them use the same code, neither a test
/// nor the livenet error decoding can tell which module reverted.
///
/// `errors` are the contract's, as [SchemaErrors::schema_errors] returns them: an error enum
/// reached through several modules is listed once there, so it does not collide with itself.
pub fn validate_error_codes(errors: &[UserError]) -> Result<(), String> {
    let mut by_code: std::collections::BTreeMap<u16, Vec<&UserError>> = Default::default();
    for error in errors {
        let same_code = by_code.entry(error.discriminant).or_default();
        if !same_code.contains(&error) {
            same_code.push(error);
        }
    }
    let collisions = by_code
        .into_iter()
        .filter(|(_, errors)| errors.len() > 1)
        .map(|(code, errors)| {
            let same_names = errors.iter().all(|error| error.name == errors[0].name);
            let names = errors
                .iter()
                .map(|error| match (&error.description, same_names) {
                    // Two enums may name a variant alike; the description tells them apart.
                    (Some(description), true) => format!("`{}` ({})", error.name, description),
                    _ => format!("`{}`", error.name)
                })
                .collect::<Vec<_>>();
            format!("error code {} is shared by {}", code, names.join(" and "))
        })
        .collect::<Vec<_>>();
    if collisions.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{}; a failed call reports only the code, so these errors cannot be told apart. The \
         errors of all the modules of a contract share one range of codes: give each error its \
         own discriminant",
        collisions.join("; ")
    ))
}

/// Panics if two errors of contract `contract` share a code, see [validate_error_codes].
///
/// Called when the schema of a contract is generated, so `cargo odra schema` and
/// `cargo odra build` stop on it before the contract is built.
pub fn assert_error_codes_are_unique(contract: &str, errors: &[UserError]) {
    if let Err(error) = validate_error_codes(errors) {
        panic!("Contract `{}`: {}", contract, error);
    }
}

/// Creates an instance of [ContractSchema].
///
/// A contract schema is a representation of a smart contract's schema. It includes information about
/// the contract's metadata, entrypoints, events, custom types, errors and the storage layout.
///
/// The custom types are collected from the entrypoints, the events and the storage, so a type that
/// is only stored and never passed to or returned from an entrypoint is described as well.
pub fn schema<T>(
    module_name: &str,
    contract_name: &str,
    contract_version: &str,
    authors: Vec<String>,
    repository: &str,
    homepage: &str
) -> ContractSchema
where
    T: SchemaEntrypoints + SchemaEvents + SchemaCustomTypes + SchemaErrors + SchemaStorageLayout
{
    let entry_points = T::schema_entrypoints();
    let events = T::schema_events();
    let errors = T::schema_errors();
    assert_error_codes_are_unique(contract_name, &errors);
    let types = T::schema_types()
        .into_iter()
        .chain(<T as SchemaStorageLayout>::custom_types())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .flatten()
        .collect();

    let init_ep = entry_points.iter().find(|e| e.name == "init");

    let init_args = init_ep.map(|e| e.arguments.clone()).unwrap_or_default();

    let init_description = init_ep.and_then(|e| e.description.clone());

    let entry_points = entry_points
        .into_iter()
        .filter(|e| e.name != "init" && e.name != "upgrade")
        .collect();

    let wasm_file_name = format!("{}.wasm", module_name);

    let repository = match repository {
        "" => None,
        _ => Some(repository.to_string())
    };

    let homepage = match homepage {
        "" => None,
        _ => Some(homepage.to_string())
    };

    ContractSchema {
        casper_contract_schema_version: CONTRACT_SCHEMA_VERSION,
        toolchain: env!("RUSTC_VERSION").to_string(),
        toolkit: Toolkit {
            name: "Odra".to_string(),
            version: ODRA_VERSION.to_string()
        },
        contract_name: contract_name.to_string(),
        contract_version: contract_version.to_string(),
        types,
        entry_points,
        events,
        call: Some(call_method(wasm_file_name, init_description, &init_args)),
        authors,
        repository,
        homepage,
        errors,
        storage: T::storage_kind()
    }
}

/// Finds the path to the schema file for the given contract name.
pub fn find_schema_file_path(
    contract_name: &str,
    root_path: PathBuf
) -> Result<PathBuf, &'static str> {
    let mut path = root_path
        .join(format!("{}_schema.json", camel_to_snake(contract_name)))
        .with_extension("json");

    let mut checked_paths = vec![];
    for _ in 0..2 {
        if path.exists() && path.is_file() {
            return Ok(path);
        } else {
            checked_paths.push(path.clone());
            path = path.parent().unwrap().to_path_buf();
        }
    }
    Err("Schema not found")
}

/// Finds all schema file paths in the given directory.
pub fn find_schemas_file_paths(root_path: PathBuf) -> Result<Vec<PathBuf>, &'static str> {
    let path = root_path;
    if path.exists() && path.is_dir() {
        let mut paths = vec![];
        for entry in path.read_dir().map_err(|_| "Failed to read directory")? {
            let entry = entry.map_err(|_| "Failed to read directory entry")?;
            if entry.path().is_file() && entry.path().extension() == Some("json".as_ref()) {
                paths.push(entry.path());
            }
        }
        return Ok(paths);
    }
    Err("Schemas not found")
}

fn call_method(
    file_name: String,
    description: Option<String>,
    constructor_args: &[Argument]
) -> CallMethod {
    CallMethod {
        wasm_file_name: file_name.to_string(),
        description,
        arguments: [
            Argument {
                name: odra_core::consts::PACKAGE_HASH_KEY_NAME_ARG.to_string(),
                description: Some("The arg name for the package hash key name.".to_string()),
                ty: NamedCLType::String.into(),
                optional: false
            },
            Argument {
                name: odra_core::consts::ALLOW_KEY_OVERRIDE_ARG.to_string(),
                description: Some("If true and the key specified in odra_cfg_package_hash_key_name already exists, it will be overwritten.".to_string()),
                ty: NamedCLType::Bool.into(),
                optional: false
            },
            Argument {
                name: odra_core::consts::IS_UPGRADABLE_ARG.to_string(),
                description: Some(
                    "The arg name for the contract upgradeability setting.".to_string()
                ),
                ty: NamedCLType::Bool.into(),
                optional: false
            },
            Argument {
                name: odra_core::consts::IS_UPGRADE_ARG.to_string(),
                description: Some(
                    "The arg name for telling the installer that the contract is being upgraded.".to_string()
                ),
                ty: NamedCLType::Bool.into(),
                optional: false
            },
        ]
        .iter()
        .chain(constructor_args.iter())
        .cloned()
        .collect()
    }
}

/// Converts a string from camel case to snake case.
pub fn camel_to_snake<T: ToString>(text: T) -> String {
    text.to_string()
        .from_case(Case::UpperCamel)
        .without_boundaries(&[Boundary::UpperDigit, Boundary::LowerDigit])
        .to_case(Case::Snake)
}

#[cfg(test)]
mod test {
    use odra_core::args::Maybe;
    use odra_core::prelude::Address;

    use super::*;

    #[test]
    fn test_argument() {
        let arg = super::argument::<u32>("arg1");
        assert_eq!(arg.name, "arg1");
        assert_eq!(arg.ty, casper_contract_schema::NamedCLType::U32.into());
        assert!(!arg.optional);
    }

    #[test]
    fn test_opt_argument() {
        let arg = super::argument::<Maybe<u32>>("arg1");
        assert_eq!(arg.name, "arg1");
        assert_eq!(arg.ty, casper_contract_schema::NamedCLType::U32.into());
        assert!(arg.optional);
    }

    #[test]
    fn test_entry_point() {
        let arg = super::argument::<u32>("arg1");
        let entry_point =
            super::entry_point::<u32>("entry1", "description", true, false, vec![arg]);
        assert_eq!(entry_point.name, "entry1");
        assert_eq!(entry_point.description, Some("description".to_string()));
        assert!(entry_point.is_mutable);
        assert!(!entry_point.is_payable);
        assert!(entry_point.is_contract_context);
        assert!(matches!(entry_point.access, Access::Public));
        assert_eq!(entry_point.arguments.len(), 1);
        assert_eq!(
            entry_point.return_ty,
            casper_contract_schema::NamedCLType::U32.into()
        );
    }

    #[test]
    fn test_struct_member() {
        let member = super::struct_member::<u32>("member1");
        assert_eq!(member.name, "member1");
        assert_eq!(member.ty, casper_contract_schema::NamedCLType::U32.into());
    }

    #[test]
    fn test_enum_typed_variant() {
        let variant = super::enum_typed_variant::<Address>("variant1", 1);
        assert_eq!(variant.name, "variant1");
        assert_eq!(variant.discriminant, 1);
        assert_eq!(variant.ty, casper_contract_schema::NamedCLType::Key.into());
    }

    #[test]
    fn test_enum_variant() {
        let variant = super::enum_variant("variant1", 1);
        assert_eq!(variant.name, "variant1");
        assert_eq!(variant.discriminant, 1);
        assert_eq!(variant.ty, casper_contract_schema::NamedCLType::Unit.into());
    }

    #[test]
    fn test_custom_struct() {
        let member = super::struct_member::<u32>("member1");
        let custom_struct = super::custom_struct("struct1", vec![member]);
        match custom_struct {
            casper_contract_schema::CustomType::Struct { name, members, .. } => {
                assert_eq!(name, "struct1".into());
                assert_eq!(members.len(), 1);
            }
            _ => panic!("Expected CustomType::Struct")
        }
    }

    #[test]
    fn test_custom_enum() {
        let variant1 = super::enum_variant("variant1", 1);
        let variant2 = super::enum_typed_variant::<String>("v2", 2);
        let variant3 = super::enum_custom_type_variant("v3", 3, "Type1");
        let custom_enum = super::custom_enum("enum1", vec![variant1, variant2, variant3]);
        match custom_enum {
            casper_contract_schema::CustomType::Enum { name, variants, .. } => {
                assert_eq!(name, "enum1".into());
                assert_eq!(variants.len(), 3);
                assert_eq!(variants[0].ty, NamedCLType::Unit.into());
                assert_eq!(variants[1].ty, NamedCLType::String.into());
                assert_eq!(variants[2].ty, NamedCLType::Custom("Type1".into()).into());
            }
            _ => panic!("Expected CustomType::Enum")
        }
    }

    #[test]
    fn test_event() {
        let event = super::event("event1");
        assert_eq!(event.name, "event1");
        // The event's payload is the custom type of the same name.
        assert_eq!(event.ty, "event1".into());
    }

    #[test]
    fn test_error() {
        let error = super::error("error1", "description", 1);
        assert_eq!(error.name, "error1");
        assert_eq!(error.description, Some("description".to_string()));
        assert_eq!(error.discriminant, 1);
    }

    #[test]
    fn error_codes_of_a_contract_must_differ() {
        use super::{error, validate_error_codes};

        let not_an_owner = || error("NotAnOwner", "The caller is not the owner", 1);
        let paused = || error("Paused", "The contract is paused", 2);
        assert_eq!(validate_error_codes(&[]), Ok(()));
        assert_eq!(validate_error_codes(&[not_an_owner(), paused()]), Ok(()));
        // The same error listed twice is one error.
        assert_eq!(
            validate_error_codes(&[not_an_owner(), not_an_owner()]),
            Ok(())
        );

        let message = validate_error_codes(&[
            not_an_owner(),
            paused(),
            error("InsufficientBalance", "Not enough tokens", 1),
            error("Expired", "Too late", 2),
            error("Fine", "Its own code", 3)
        ])
        .unwrap_err();
        assert!(
            message.starts_with(
                "error code 1 is shared by `NotAnOwner` and `InsufficientBalance`; \
                 error code 2 is shared by `Paused` and `Expired`; a failed call"
            ),
            "{message}"
        );

        // Variants of the same name in two enums are told apart by their descriptions.
        let message = validate_error_codes(&[
            not_an_owner(),
            error("NotAnOwner", "Only the owner may pause", 1)
        ])
        .unwrap_err();
        assert!(
            message.starts_with(
                "error code 1 is shared by `NotAnOwner` (The caller is not the owner) and \
                 `NotAnOwner` (Only the owner may pause);"
            ),
            "{message}"
        );
    }

    #[test]
    #[should_panic(
        expected = "Contract `contract_name`: error code 7 is shared by `First` and `Second`"
    )]
    fn schema_of_a_contract_with_a_shared_error_code_is_refused() {
        struct Colliding;
        impl SchemaEntrypoints for Colliding {
            fn schema_entrypoints() -> Vec<Entrypoint> {
                vec![]
            }
        }
        impl SchemaEvents for Colliding {}
        impl SchemaCustomTypes for Colliding {}
        impl SchemaErrors for Colliding {
            fn schema_errors() -> Vec<UserError> {
                vec![super::error("First", "", 7), super::error("Second", "", 7)]
            }
        }
        impl SchemaStorageLayout for Colliding {
            fn storage_kind() -> StorageKind {
                StorageKind::module(vec![])
            }

            fn custom_types() -> Vec<Option<CustomType>> {
                vec![]
            }
        }
        super::schema::<Colliding>("module", "contract_name", "1", vec![], "", "");
    }

    #[test]
    fn test_schema() {
        struct TestSchema;

        impl SchemaEntrypoints for TestSchema {
            fn schema_entrypoints() -> Vec<Entrypoint> {
                vec![entry_point::<u32>(
                    "entry1",
                    "description",
                    true,
                    false,
                    vec![super::argument::<u32>("arg1")]
                )]
            }
        }

        impl SchemaEvents for TestSchema {
            fn schema_events() -> Vec<Event> {
                vec![event("event1")]
            }
        }

        impl SchemaCustomTypes for TestSchema {
            fn schema_types() -> Vec<Option<CustomType>> {
                vec![
                    Some(custom_struct(
                        "struct1",
                        vec![struct_member::<u32>("member1")]
                    )),
                    Some(custom_enum("struct1", vec![enum_variant("variant1", 1)])),
                ]
            }
        }

        impl SchemaErrors for TestSchema {
            fn schema_errors() -> Vec<UserError> {
                vec![]
            }
        }

        // `Stored` lives only in the storage, no entrypoint takes or returns it.
        impl SchemaStorageLayout for TestSchema {
            fn storage_kind() -> StorageKind {
                StorageKind::module(vec![StorageField::new(
                    "stored",
                    1,
                    StorageKind::value(NamedCLType::Custom("Stored".into()))
                )])
            }

            fn custom_types() -> Vec<Option<CustomType>> {
                vec![Some(custom_struct(
                    "Stored",
                    vec![struct_member::<u32>("value")]
                ))]
            }
        }

        let schema = super::schema::<TestSchema>(
            "module_name",
            "contract_name",
            "contract_version",
            vec!["author".to_string()],
            "repository",
            "homepage"
        );

        assert_eq!(schema.contract_name, "contract_name");
        assert_eq!(schema.contract_version, "contract_version");
        assert_eq!(schema.toolkit.name, "Odra");
        assert_eq!(schema.toolkit.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(schema.authors, vec!["author".to_string()]);
        assert_eq!(schema.repository, Some("repository".to_string()));
        assert_eq!(schema.homepage, Some("homepage".to_string()));
        assert_eq!(schema.entry_points.len(), 1);
        assert_eq!(schema.types.len(), 3);
        assert!(schema.types.iter().any(|t| t.name() == "Stored"));
        assert_eq!(schema.errors.len(), 0);
        assert_eq!(schema.events.len(), 1);
        assert_eq!(schema.storage, TestSchema::storage_kind());
    }

    /// A module with a constructor, an upgrader, one plain entry point, and a custom type
    /// listed by both an entry point and the storage.
    struct Installable;

    fn installable_type() -> CustomType {
        custom_struct("Shared", vec![struct_member::<u32>("value")])
    }

    impl SchemaEntrypoints for Installable {
        fn schema_entrypoints() -> Vec<Entrypoint> {
            vec![
                entry_point::<()>(
                    "init",
                    "Sets the owner",
                    true,
                    false,
                    vec![super::argument::<Address>("owner")]
                ),
                entry_point::<()>(
                    "upgrade",
                    "Migrates the state",
                    true,
                    false,
                    vec![super::argument::<u8>("version")]
                ),
                entry_point::<u32>("get", "Reads the value", false, false, vec![]),
            ]
        }
    }
    impl SchemaEvents for Installable {}
    impl SchemaErrors for Installable {
        fn schema_errors() -> Vec<UserError> {
            vec![super::error("NotOwner", "The caller is not the owner", 1)]
        }
    }
    impl SchemaCustomTypes for Installable {
        fn schema_types() -> Vec<Option<CustomType>> {
            vec![Some(installable_type()), None]
        }
    }
    impl SchemaStorageLayout for Installable {
        fn storage_kind() -> StorageKind {
            StorageKind::module(vec![])
        }

        fn custom_types() -> Vec<Option<CustomType>> {
            vec![Some(installable_type())]
        }
    }

    fn installable_schema(repository: &str, homepage: &str) -> ContractSchema {
        super::schema::<Installable>(
            "installable",
            "Installable",
            "0.1.0",
            vec![],
            repository,
            homepage
        )
    }

    #[test]
    fn schema_header() {
        let schema = installable_schema("", "");
        assert_eq!(
            schema.casper_contract_schema_version,
            CONTRACT_SCHEMA_VERSION
        );
        assert_eq!(schema.casper_contract_schema_version, 1);
        assert_eq!(schema.toolchain, env!("RUSTC_VERSION"));
        assert!(
            schema.toolchain.starts_with("rustc "),
            "{}",
            schema.toolchain
        );
        // An empty link is left out, not written as "".
        assert_eq!(schema.repository, None);
        assert_eq!(schema.homepage, None);
        assert_eq!(schema.errors, Installable::schema_errors());
    }

    #[test]
    fn schema_lists_a_type_once() {
        // `Shared` comes from an entry point and from the storage; `None` is a type without a
        // custom type (e.g. `u32`).
        let schema = installable_schema("", "");
        assert_eq!(schema.types, vec![installable_type()]);
    }

    #[test]
    fn schema_moves_init_to_the_call_method() {
        let schema = installable_schema("", "");
        // `init` and `upgrade` are not callable entry points of the deployed contract.
        let names: Vec<_> = schema
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, vec!["get"]);

        let call = schema.call.expect("the call method");
        assert_eq!(call.wasm_file_name, "installable.wasm");
        assert_eq!(call.description, Some("Sets the owner".to_string()));
        let arguments: Vec<_> = call
            .arguments
            .iter()
            .map(|a| (a.name.as_str(), a.ty.clone(), a.optional))
            .collect();
        assert_eq!(
            arguments,
            vec![
                (
                    odra_core::consts::PACKAGE_HASH_KEY_NAME_ARG,
                    NamedCLType::String.into(),
                    false
                ),
                (
                    odra_core::consts::ALLOW_KEY_OVERRIDE_ARG,
                    NamedCLType::Bool.into(),
                    false
                ),
                (
                    odra_core::consts::IS_UPGRADABLE_ARG,
                    NamedCLType::Bool.into(),
                    false
                ),
                (
                    odra_core::consts::IS_UPGRADE_ARG,
                    NamedCLType::Bool.into(),
                    false
                ),
                ("owner", NamedCLType::Key.into(), false),
            ]
        );
    }

    #[test]
    fn delegated_description_comes_from_the_submodule() {
        struct Metadata;
        impl SchemaEntrypoints for Metadata {
            fn schema_entrypoints() -> Vec<Entrypoint> {
                vec![
                    entry_point::<String>("name", "Returns the name", false, false, vec![]),
                    entry_point::<String>("symbol", "", false, false, vec![]),
                ]
            }
        }
        struct Token {
            metadata: SubModule<Metadata>
        }
        let describe =
            |name: &str| delegated_description(|t: &Token| &t.metadata, name, "fallback");

        assert_eq!(describe("name"), "Returns the name");
        // An empty description and an unknown entry point fall back.
        assert_eq!(describe("symbol"), "fallback");
        assert_eq!(describe("decimals"), "fallback");
    }

    /// A fresh, empty directory under the system temp dir.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("odra-schema-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn camel_to_snake_keeps_digits_in_words() {
        assert_eq!(camel_to_snake("MyContract"), "my_contract");
        assert_eq!(camel_to_snake("Erc20Token"), "erc20_token");
        assert_eq!(camel_to_snake("Cep78"), "cep78");
    }

    #[test]
    fn finds_the_schema_file_of_a_contract() {
        let dir = temp_dir("find-schema");
        let file = dir.join("erc20_token_schema.json");
        std::fs::write(&file, "{}").unwrap();
        std::fs::write(dir.join("erc20_token.json"), "{}").unwrap();

        assert_eq!(find_schema_file_path("Erc20Token", dir.clone()), Ok(file));
        assert_eq!(
            find_schema_file_path("Missing", dir.clone()),
            Err("Schema not found")
        );
        // A directory of that name is not a schema file.
        std::fs::create_dir(dir.join("folder_schema.json")).unwrap();
        assert_eq!(
            find_schema_file_path("Folder", dir.clone()),
            Err("Schema not found")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn finds_the_json_files_of_a_directory() {
        let dir = temp_dir("find-schemas");
        std::fs::write(dir.join("a_schema.json"), "{}").unwrap();
        std::fs::write(dir.join("notes.txt"), "").unwrap();
        std::fs::create_dir(dir.join("nested.json")).unwrap();

        assert_eq!(
            find_schemas_file_paths(dir.clone()),
            Ok(vec![dir.join("a_schema.json")])
        );
        assert_eq!(
            find_schemas_file_paths(dir.join("missing")),
            Err("Schemas not found")
        );
        // A file is not a directory of schemas.
        assert_eq!(
            find_schemas_file_paths(dir.join("a_schema.json")),
            Err("Schemas not found")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
