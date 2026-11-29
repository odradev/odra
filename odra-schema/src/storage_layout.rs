//! Storage layout of Odra modules.
//!
//! Every `#[odra::module]` gets a generated [SchemaStorageLayout] implementation that describes
//! where each field lives in the contract storage: the index of the field, the kind of storage
//! primitive and the types involved. The layout is a tree, because a module can be composed of
//! other modules.
//!
//! [resolve_storage] walks the tree for a dotted field path (e.g. `erc20.balances`) and produces
//! the exact location the value is stored under, so the state of a deployed contract can be read
//! without calling any entry point. That is what `odra-cli storage` does under the hood.

use std::fmt::{self, Display, Formatter};
use std::io::Write;

use base64::prelude::{Engine, BASE64_STANDARD};
use blake2::digest::VariableOutput;
use blake2::Blake2bVar;
use casper_contract_schema::{CustomType, KeyEncoding, NamedCLType, StorageKind, Type};
use casper_types::bytesrepr::{FromBytes, ToBytes};
use casper_types::CLTyped;
use num_traits::{Num, One};
use odra_core::prelude::*;
use odra_core::{utils, ContractRef};
use serde::{Deserialize, Serialize};

use crate::{NamedCLTyped, SchemaCustomTypes};

/// Every value that can be read from a `layout`: its path and the types of the keys it needs,
/// as [resolve_storage] takes them.
///
/// A `Mapping` is not a value itself, its key is added to the values under it. A `List` gives
/// its items and, unless it is the value of a `Mapping`, its `len`.
pub fn readable_fields(layout: &StorageKind) -> Vec<ReadableField> {
    let mut fields = Vec::new();
    collect_readable_fields(layout, "", &[], true, &mut fields);
    fields
}

/// How a [ReadableField] is stored.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FieldStorage {
    /// A single value (`Var`, `External`, or the value of a `Mapping`).
    Value,
    /// An item of a `List`, its index is the last key.
    ListItem,
    /// The number of items of a `List`.
    ListLength,
    /// The value of a `Sequence`.
    Sequence,
    /// A named key of the contract.
    NamedKey {
        /// The name of the named key.
        name: String
    },
    /// An item of a Casper dictionary, its key is the last key.
    Dictionary {
        /// The name of the dictionary.
        name: String
    }
}

/// A value that can be read from a storage layout, see [StorageKind::readable_fields].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReadableField {
    /// The dotted path, e.g. `erc20.balances`.
    pub path: String,
    /// The types of the keys the path needs, in path order.
    pub keys: Vec<Type>,
    /// The type of the value.
    #[serde(rename = "type")]
    pub ty: Type,
    /// How the value is stored.
    pub storage: FieldStorage
}

/// `parent.name`, or `name` at the root.
fn child_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}.{name}")
    }
}

/// Walks the layout like [Resolver] does. `direct` is false for the value of a `Mapping`, whose
/// `List` has no `len` (the resolver unwraps the mapping before it sees the list).
fn collect_readable_fields(
    kind: &StorageKind,
    path: &str,
    keys: &[Type],
    direct: bool,
    out: &mut Vec<ReadableField>
) {
    let mut push = |path: String, keys: Vec<Type>, ty: &Type, storage: FieldStorage| {
        out.push(ReadableField {
            path,
            keys,
            ty: ty.clone(),
            storage
        })
    };
    let with_key = |key: &Type| [keys, std::slice::from_ref(key)].concat();
    match kind {
        StorageKind::Module { fields } => {
            for field in fields {
                collect_readable_fields(
                    &field.kind,
                    &child_path(path, &field.name),
                    keys,
                    true,
                    out
                );
            }
        }
        StorageKind::Mapping { key, value } => {
            collect_readable_fields(value, path, &with_key(key), false, out)
        }
        StorageKind::Value { ty } => push(path.to_string(), keys.to_vec(), ty, FieldStorage::Value),
        StorageKind::List { item } => {
            let index = Type(NamedCLType::U32);
            push(
                path.to_string(),
                with_key(&index),
                item,
                FieldStorage::ListItem
            );
            if direct {
                push(
                    child_path(path, LIST_LENGTH_FIELD),
                    keys.to_vec(),
                    &index,
                    FieldStorage::ListLength
                );
            }
        }
        StorageKind::Sequence { ty } => {
            push(path.to_string(), keys.to_vec(), ty, FieldStorage::Sequence)
        }
        StorageKind::NamedKey { name, ty } => push(
            path.to_string(),
            keys.to_vec(),
            ty,
            FieldStorage::NamedKey { name: name.clone() }
        ),
        StorageKind::Dictionary {
            name, key, value, ..
        } => push(
            path.to_string(),
            with_key(key),
            value,
            FieldStorage::Dictionary { name: name.clone() }
        )
    }
}

/// Describes the storage layout of a module element.
///
/// Implemented by every storage primitive, every `#[odra::module]` (generated)
/// and, as a plain value, every type that has a [NamedCLTyped] representation.
pub trait SchemaStorageLayout {
    /// Returns the layout of the element.
    fn storage_kind() -> StorageKind;

    /// Returns the custom types of the values stored in the element, nested modules included.
    ///
    /// They go to the `types` section of the contract schema, so a type that is only stored and
    /// never passed to or returned from an entry point is described too.
    fn custom_types() -> Vec<Option<CustomType>>;
}

impl<T: NamedCLTyped + SchemaCustomTypes> SchemaStorageLayout for T {
    fn storage_kind() -> StorageKind {
        StorageKind::value(T::ty())
    }

    fn custom_types() -> Vec<Option<CustomType>> {
        T::schema_types()
    }
}

impl<T: NamedCLTyped + SchemaCustomTypes> SchemaStorageLayout for Var<T> {
    fn storage_kind() -> StorageKind {
        StorageKind::value(T::ty())
    }

    fn custom_types() -> Vec<Option<CustomType>> {
        T::schema_types()
    }
}

impl<K, V> SchemaStorageLayout for Mapping<K, V>
where
    K: NamedCLTyped + SchemaCustomTypes + ToBytes,
    V: SchemaStorageLayout
{
    fn storage_kind() -> StorageKind {
        StorageKind::Mapping {
            key: Type(K::ty()),
            value: Box::new(V::storage_kind())
        }
    }

    fn custom_types() -> Vec<Option<CustomType>> {
        K::schema_types()
            .into_iter()
            .chain(V::custom_types())
            .collect()
    }
}

impl<T: NamedCLTyped + SchemaCustomTypes> SchemaStorageLayout for List<T> {
    fn storage_kind() -> StorageKind {
        StorageKind::List {
            item: Type(T::ty())
        }
    }

    fn custom_types() -> Vec<Option<CustomType>> {
        T::schema_types()
    }
}

impl<T> SchemaStorageLayout for Sequence<T>
where
    T: NamedCLTyped + SchemaCustomTypes + Num + One + ToBytes + FromBytes + CLTyped
{
    fn storage_kind() -> StorageKind {
        StorageKind::Sequence { ty: Type(T::ty()) }
    }

    fn custom_types() -> Vec<Option<CustomType>> {
        T::schema_types()
    }
}

impl<T: ContractRef> SchemaStorageLayout for External<T> {
    fn storage_kind() -> StorageKind {
        StorageKind::value(Address::ty())
    }

    fn custom_types() -> Vec<Option<CustomType>> {
        Vec::new()
    }
}

impl<M: SchemaStorageLayout> SchemaStorageLayout for SubModule<M> {
    fn storage_kind() -> StorageKind {
        M::storage_kind()
    }

    fn custom_types() -> Vec<Option<CustomType>> {
        M::custom_types()
    }
}

/// The layout of a value of type `T` stored under the named key `name`.
///
/// Meant for the `layout` argument of `#[odra::module]`:
/// `#[odra::module(layout = odra::schema::named_key::<u8>("decimals"))]`.
pub fn named_key<T: NamedCLTyped>(name: &str) -> StorageKind {
    StorageKind::named_key(name, T::ty())
}

/// The layout of a value of type `V` stored in the dictionary `name` under a key of type `K`.
///
/// Meant for the `layout` argument of `#[odra::module]`:
/// `#[odra::module(layout = odra::schema::dictionary::<String, U256>("balances", KeyEncoding::Utf8))]`.
pub fn dictionary<K: NamedCLTyped, V: NamedCLTyped>(
    name: &str,
    key_encoding: KeyEncoding
) -> StorageKind {
    StorageKind::dictionary(name, K::ty(), key_encoding, V::ty())
}

/// Where a value is stored in the contract storage.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "location", rename_all = "snake_case")]
pub enum StorageLocation {
    /// An item of the Odra `state` dictionary.
    State {
        /// The dictionary item key (hex-encoded hash).
        key: String
    },
    /// A named key of the contract.
    NamedKey {
        /// The name of the named key.
        name: String
    },
    /// An item of a named dictionary of the contract.
    Dictionary {
        /// The name of the dictionary.
        name: String,
        /// The dictionary item key.
        key: String
    }
}

/// The result of resolving a field path against a storage layout.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct StorageQuery {
    /// The type of the stored value.
    pub ty: Type,
    /// Where the value is stored.
    #[serde(flatten)]
    pub location: StorageLocation
}

/// An error that can occur while resolving a field path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageLayoutError {
    /// A path segment does not name a field of the module.
    UnknownField {
        /// The unknown segment.
        name: String,
        /// The fields of the module.
        available: Vec<String>
    },
    /// The element requires a key (a `Mapping`, a `List` item, a dictionary) but none was given.
    MissingKey {
        /// The path of the element.
        path: String,
        /// The type of the expected key.
        ty: Type
    },
    /// More keys were given than the path consumes.
    UnusedKeys {
        /// The number of keys that were not used.
        count: usize
    },
    /// The path continues past a leaf value.
    NotAModule {
        /// The path of the leaf.
        path: String
    },
    /// The path ends on a module, which has no single value.
    NotAValue {
        /// The path of the module.
        path: String,
        /// The fields of the module.
        available: Vec<String>
    },
    /// A key could not be encoded as required by the storage.
    InvalidKey {
        /// The path of the element.
        path: String,
        /// The reason.
        reason: String
    },
    /// The path is deeper than the storage supports.
    PathTooDeep
}

impl Display for StorageLayoutError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownField { name, available } => write!(
                f,
                "Unknown field `{name}`. Available fields: {}",
                available.join(", ")
            ),
            Self::MissingKey { path, ty } => {
                write!(f, "`{path}` requires a key of type {:?}", ty.0)
            }
            Self::UnusedKeys { count } => write!(f, "{count} key(s) were given but not used"),
            Self::NotAModule { path } => write!(f, "`{path}` is a value, it has no fields"),
            Self::NotAValue { path, available } => write!(
                f,
                "`{path}` is a module, choose one of its fields: {}",
                available.join(", ")
            ),
            Self::InvalidKey { path, reason } => write!(f, "Invalid key for `{path}`: {reason}"),
            Self::PathTooDeep => write!(f, "The path is deeper than the storage supports")
        }
    }
}

impl std::error::Error for StorageLayoutError {}

/// The length of the `List` sub-path that stores the items.
const LIST_ITEMS_INDEX: u8 = 0;
/// The length of the `List` sub-path that stores the number of items.
const LIST_LENGTH_INDEX: u8 = 1;
/// The sub-path of the `Sequence` value.
const SEQUENCE_VALUE_INDEX: u8 = 0;
/// The field name that resolves to the number of items of a `List`.
const LIST_LENGTH_FIELD: &str = "len";
/// The maximum depth of a storage path, mirrors `ContractEnv`.
const MAX_PATH_LEN: usize = 8;

/// Resolves a dotted field `path` (e.g. `erc20.balances`) against the `layout` of a contract
/// and returns the storage location and the type of the value.
///
/// `keys` are consumed in order every time the path goes through a `Mapping`, a `List` item or a
/// dictionary. They must be serialized with `ToBytes` (the same way a contract serializes them).
/// The number of items of a `List` is available under the `len` pseudo-field.
pub fn resolve_storage(
    layout: &StorageKind,
    path: &str,
    keys: &[Vec<u8>]
) -> Result<StorageQuery, StorageLayoutError> {
    let mut keys = keys.iter();
    let query = resolve_storage_with(layout, path, |_| Ok(keys.next().cloned()))?;
    let unused = keys.len();
    if unused > 0 {
        return Err(StorageLayoutError::UnusedKeys { count: unused });
    }
    Ok(query)
}

/// Resolves a dotted field `path` like [resolve_storage], but the keys are produced on demand.
///
/// `next_key` is called with the expected key type every time the path goes through a
/// `Mapping`, a `List` item or a dictionary. It returns the serialized key, `None` if there are no
/// more keys, or an error message if the key cannot be produced for the given type.
pub fn resolve_storage_with<F>(
    layout: &StorageKind,
    path: &str,
    next_key: F
) -> Result<StorageQuery, StorageLayoutError>
where
    F: FnMut(&Type) -> Result<Option<Vec<u8>>, String>
{
    let mut resolver = Resolver {
        next_key,
        path: Vec::new(),
        mapping_data: Vec::new(),
        visited: Vec::new()
    };
    let segments = path.split('.').filter(|s| !s.is_empty());
    let mut current = layout.clone();
    for segment in segments {
        current = resolver.descend(current, segment)?;
    }
    resolver.finish(current)
}

struct Resolver<F> {
    next_key: F,
    path: Vec<u8>,
    mapping_data: Vec<u8>,
    visited: Vec<String>
}

impl<F> Resolver<F>
where
    F: FnMut(&Type) -> Result<Option<Vec<u8>>, String>
{
    fn location(&self) -> String {
        self.visited.join(".")
    }

    fn push_index(&mut self, index: u8) -> Result<(), StorageLayoutError> {
        if self.path.len() >= MAX_PATH_LEN {
            return Err(StorageLayoutError::PathTooDeep);
        }
        self.path.push(index);
        Ok(())
    }

    fn next_key(&mut self, ty: &Type) -> Result<Vec<u8>, StorageLayoutError> {
        let key = (self.next_key)(ty).map_err(|reason| StorageLayoutError::InvalidKey {
            path: self.location(),
            reason
        })?;
        key.ok_or_else(|| StorageLayoutError::MissingKey {
            path: self.location(),
            ty: ty.clone()
        })
    }

    /// Unwraps keyed containers until a module or a leaf value is reached.
    fn unwrap(&mut self, kind: StorageKind) -> Result<StorageKind, StorageLayoutError> {
        match kind {
            StorageKind::Mapping { key, value } => {
                let key_bytes = self.next_key(&key)?;
                self.mapping_data.extend_from_slice(&key_bytes);
                self.unwrap(*value)
            }
            StorageKind::List { item } => {
                let key_bytes = self.next_key(&Type(NamedCLType::U32))?;
                self.push_index(LIST_ITEMS_INDEX)?;
                self.mapping_data.extend_from_slice(&key_bytes);
                Ok(StorageKind::Value { ty: item })
            }
            StorageKind::Sequence { ty } => {
                self.push_index(SEQUENCE_VALUE_INDEX)?;
                Ok(StorageKind::Value { ty })
            }
            other => Ok(other)
        }
    }

    fn descend(
        &mut self,
        kind: StorageKind,
        segment: &str
    ) -> Result<StorageKind, StorageLayoutError> {
        if let StorageKind::List { .. } = &kind {
            if segment == LIST_LENGTH_FIELD {
                self.push_index(LIST_LENGTH_INDEX)?;
                self.visited.push(segment.to_string());
                return Ok(StorageKind::Value {
                    ty: Type(NamedCLType::U32)
                });
            }
        }
        let kind = self.unwrap(kind)?;
        let StorageKind::Module { fields } = kind else {
            return Err(StorageLayoutError::NotAModule {
                path: self.location()
            });
        };
        let field = fields.iter().find(|f| f.name == segment).ok_or_else(|| {
            StorageLayoutError::UnknownField {
                name: segment.to_string(),
                available: fields.iter().map(|f| f.name.clone()).collect()
            }
        })?;
        self.push_index(field.index)?;
        self.visited.push(segment.to_string());
        Ok(field.kind.clone())
    }

    fn finish(&mut self, kind: StorageKind) -> Result<StorageQuery, StorageLayoutError> {
        let kind = self.unwrap(kind)?;
        match kind {
            StorageKind::Value { ty } => Ok(StorageQuery {
                ty,
                location: StorageLocation::State {
                    key: state_key(&self.path, &self.mapping_data)
                }
            }),
            StorageKind::NamedKey { name, ty } => Ok(StorageQuery {
                ty,
                location: StorageLocation::NamedKey { name }
            }),
            StorageKind::Dictionary {
                name,
                key,
                key_encoding,
                value
            } => {
                let key_bytes = self.next_key(&key)?;
                let key = encode_dictionary_key(&key_bytes, key_encoding).map_err(|reason| {
                    StorageLayoutError::InvalidKey {
                        path: self.location(),
                        reason
                    }
                })?;
                Ok(StorageQuery {
                    ty: value,
                    location: StorageLocation::Dictionary { name, key }
                })
            }
            StorageKind::Module { fields } => Err(StorageLayoutError::NotAValue {
                path: self.location(),
                available: fields.iter().map(|f| f.name.clone()).collect()
            }),
            StorageKind::Mapping { .. }
            | StorageKind::List { .. }
            | StorageKind::Sequence { .. } => {
                unreachable!("keyed containers are unwrapped before")
            }
        }
    }
}

/// Computes the `state` dictionary item key for a storage path and mapping data,
/// exactly the way `ContractEnv` does.
pub fn state_key(path: &[u8], mapping_data: &[u8]) -> String {
    let preimage = utils::storage_key_preimage(path, mapping_data);
    hex::encode(blake2b(&preimage))
}

fn encode_dictionary_key(key: &[u8], encoding: KeyEncoding) -> Result<String, String> {
    match encoding {
        KeyEncoding::Utf8 => String::from_bytes(key)
            .map(|(s, _)| s)
            .map_err(|_| "expected a string".to_string()),
        KeyEncoding::Base64 => Ok(BASE64_STANDARD.encode(key)),
        KeyEncoding::HexHash => Ok(hex::encode(blake2b(key)))
    }
}

fn blake2b(bytes: &[u8]) -> [u8; 32] {
    let mut result = [0u8; 32];
    let mut hasher = <Blake2bVar as VariableOutput>::new(32).expect("should create hasher");
    let _ = hasher.write(bytes);
    hasher
        .finalize_variable(&mut result)
        .expect("should copy hash to the result array");
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use casper_contract_schema::StorageField;
    use casper_types::U256;

    fn token() -> StorageKind {
        StorageKind::Module {
            fields: vec![
                StorageField::new("name", 1, StorageKind::value(String::ty())),
                StorageField::new(
                    "balances",
                    2,
                    <Mapping<Address, U256> as SchemaStorageLayout>::storage_kind()
                ),
                StorageField::new(
                    "holders",
                    3,
                    <List<Address> as SchemaStorageLayout>::storage_kind()
                ),
                StorageField::new(
                    "ids",
                    4,
                    <Sequence<u32> as SchemaStorageLayout>::storage_kind()
                ),
            ]
        }
    }

    fn loans() -> StorageKind {
        StorageKind::Module {
            fields: vec![
                StorageField::new("lenders", 1, token()),
                StorageField::new("borrowers", 2, token()),
                StorageField::new("decimals", 3, named_key::<u8>("decimals")),
                StorageField::new(
                    "allowances",
                    4,
                    dictionary::<String, U256>("allowances", KeyEncoding::Utf8)
                ),
            ]
        }
    }

    fn state(path: &[u8], mapping_data: &[u8]) -> StorageLocation {
        StorageLocation::State {
            key: state_key(path, mapping_data)
        }
    }

    #[test]
    fn resolves_var_in_submodule() {
        let query = resolve_storage(&loans(), "borrowers.name", &[]).unwrap();
        assert_eq!(query.ty, Type(NamedCLType::String));
        assert_eq!(query.location, state(&[2, 1], &[]));
    }

    #[test]
    fn resolves_mapping_with_key() {
        let key = 7u8.to_bytes().unwrap();
        let query =
            resolve_storage(&loans(), "lenders.balances", std::slice::from_ref(&key)).unwrap();
        assert_eq!(query.ty, Type(NamedCLType::U256));
        assert_eq!(query.location, state(&[1, 2], &key));
    }

    #[test]
    fn resolves_list_item_and_length() {
        let key = 3u32.to_bytes().unwrap();
        let item =
            resolve_storage(&loans(), "lenders.holders", std::slice::from_ref(&key)).unwrap();
        assert_eq!(item.ty, Type(NamedCLType::Key));
        assert_eq!(item.location, state(&[1, 3, 0], &key));

        let len = resolve_storage(&loans(), "lenders.holders.len", &[]).unwrap();
        assert_eq!(len.ty, Type(NamedCLType::U32));
        assert_eq!(len.location, state(&[1, 3, 1], &[]));
    }

    #[test]
    fn resolves_sequence() {
        let query = resolve_storage(&loans(), "lenders.ids", &[]).unwrap();
        assert_eq!(query.ty, Type(NamedCLType::U32));
        assert_eq!(query.location, state(&[1, 4, 0], &[]));
    }

    #[test]
    fn resolves_named_key_and_dictionary() {
        let query = resolve_storage(&loans(), "decimals", &[]).unwrap();
        assert_eq!(query.ty, Type(NamedCLType::U8));
        assert_eq!(
            query.location,
            StorageLocation::NamedKey {
                name: "decimals".to_string()
            }
        );

        let key = "alice".to_string().to_bytes().unwrap();
        let query = resolve_storage(&loans(), "allowances", &[key]).unwrap();
        assert_eq!(
            query.location,
            StorageLocation::Dictionary {
                name: "allowances".to_string(),
                key: "alice".to_string()
            }
        );
    }

    #[test]
    fn reports_errors() {
        assert!(matches!(
            resolve_storage(&loans(), "lenders.missing", &[]),
            Err(StorageLayoutError::UnknownField { .. })
        ));
        assert!(matches!(
            resolve_storage(&loans(), "lenders.balances", &[]),
            Err(StorageLayoutError::MissingKey { .. })
        ));
        assert!(matches!(
            resolve_storage(&loans(), "lenders", &[]),
            Err(StorageLayoutError::NotAValue { .. })
        ));
        assert!(matches!(
            resolve_storage(&loans(), "lenders.name.x", &[]),
            Err(StorageLayoutError::NotAModule { .. })
        ));
        assert!(matches!(
            resolve_storage(&loans(), "lenders.name", &[vec![1]]),
            Err(StorageLayoutError::UnusedKeys { count: 1 })
        ));
    }

    #[test]
    fn state_key_matches_legacy_encoding() {
        // Path [1, 2] packs into 0x00000012 in the legacy (nibble) encoding.
        let preimage = utils::storage_key_preimage(&[1, 2], &[9]);
        assert_eq!(preimage, vec![0, 0, 0, 0x12, 9]);
        assert_eq!(state_key(&[1, 2], &[9]).len(), 64);
    }

    #[test]
    fn serializes_layout() {
        let json = serde_json::to_value(loans()).unwrap();
        assert_eq!(json["kind"], "module");
        assert_eq!(json["fields"][0]["name"], "lenders");
        assert_eq!(json["fields"][0]["fields"][1]["kind"], "mapping");
        assert_eq!(json["fields"][0]["fields"][1]["key"], "Key");
        assert_eq!(json["fields"][3]["key_encoding"], "utf8");
        assert_eq!(json["fields"][2]["name"], "decimals");
        assert_eq!(json["fields"][2]["named_key"], "decimals");
        assert_eq!(json["fields"][3]["dictionary"], "allowances");
    }

    fn nested() -> StorageKind {
        let account = StorageKind::Module {
            fields: vec![
                StorageField::new("owner", 1, StorageKind::value(Address::ty())),
                StorageField::new(
                    "history",
                    2,
                    <List<U256> as SchemaStorageLayout>::storage_kind()
                ),
                StorageField::new(
                    "nonce",
                    3,
                    <Sequence<u32> as SchemaStorageLayout>::storage_kind()
                ),
                StorageField::new(
                    "notes",
                    4,
                    dictionary::<String, u8>("notes", KeyEncoding::Utf8)
                ),
            ]
        };
        StorageKind::Module {
            fields: vec![
                StorageField::new(
                    "accounts",
                    1,
                    StorageKind::Mapping {
                        key: Type(NamedCLType::Key),
                        value: Box::new(account)
                    }
                ),
                StorageField::new(
                    "scores",
                    2,
                    StorageKind::Mapping {
                        key: Type(NamedCLType::U8),
                        value: Box::new(<List<u32> as SchemaStorageLayout>::storage_kind())
                    }
                ),
            ]
        }
    }

    #[test]
    fn lists_readable_fields() {
        let listed = |layout: StorageKind| {
            readable_fields(&layout)
                .into_iter()
                .map(|f| {
                    let keys: Vec<_> = f.keys.iter().map(|k| format!("{:?}", k.0)).collect();
                    format!(
                        "{} [{}] {:?} {:?}",
                        f.path,
                        keys.join(", "),
                        f.ty.0,
                        f.storage
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            listed(token()),
            vec![
                "name [] String Value",
                "balances [Key] U256 Value",
                "holders [U32] Key ListItem",
                "holders.len [] U32 ListLength",
                "ids [] U32 Sequence",
            ]
        );
        let loans = listed(loans());
        assert_eq!(loans[0], "lenders.name [] String Value");
        assert_eq!(loans[5], "borrowers.name [] String Value");
        assert_eq!(
            loans[10..],
            [
                r#"decimals [] U8 NamedKey { name: "decimals" }"#,
                r#"allowances [String] U256 Dictionary { name: "allowances" }"#
            ]
        );
        assert_eq!(
            listed(nested()),
            vec![
                "accounts.owner [Key] Key Value",
                "accounts.history [Key, U32] U256 ListItem",
                "accounts.history.len [Key] U32 ListLength",
                "accounts.nonce [Key] U32 Sequence",
                r#"accounts.notes [Key, String] U8 Dictionary { name: "notes" }"#,
                // No `scores.len`: the list is the value of a mapping.
                "scores [U8, U32] U32 ListItem",
            ]
        );
    }

    #[test]
    fn every_readable_field_resolves() {
        for layout in [token(), loans(), nested()] {
            for field in readable_fields(&layout) {
                // Any key of the right type: a UTF-8 dictionary needs a serialized string.
                let keys: Vec<Vec<u8>> = field
                    .keys
                    .iter()
                    .map(|key| match key.0 {
                        NamedCLType::String => String::new().to_bytes().unwrap(),
                        _ => vec![0]
                    })
                    .collect();
                let query = resolve_storage(&layout, &field.path, &keys)
                    .unwrap_or_else(|e| panic!("`{}` does not resolve: {e}", field.path));
                assert_eq!(query.ty, field.ty, "{}", field.path);
            }
        }
        // Why there is no `scores.len`.
        assert!(resolve_storage(&nested(), "scores.len", &[vec![0]]).is_err());
    }

    #[test]
    fn serializes_query() {
        let query =
            |path: &str| serde_json::to_value(resolve_storage(&loans(), path, &[]).unwrap());
        assert_eq!(
            query("decimals").unwrap(),
            serde_json::json!({ "ty": "U8", "location": "named_key", "name": "decimals" })
        );
        assert_eq!(
            query("lenders.name").unwrap(),
            serde_json::json!({ "ty": "String", "location": "state", "key": state_key(&[1, 1], &[]) })
        );
    }

    #[test]
    fn serializes_readable_field() {
        let field = &readable_fields(&loans())[10];
        assert_eq!(
            serde_json::to_value(field).unwrap(),
            serde_json::json!({
                "path": "decimals",
                "keys": [],
                "type": "U8",
                "storage": { "kind": "named_key", "name": "decimals" }
            })
        );
    }

    #[test]
    fn deserializes_layout() {
        let json = serde_json::to_string(&loans()).unwrap();
        let layout: StorageKind = serde_json::from_str(&json).unwrap();
        assert_eq!(layout, loans());
    }

    /// A stored type that brings its own custom type, like a `#[odra::odra_type]` struct.
    struct Custom;

    fn custom() -> Option<CustomType> {
        Some(crate::custom_struct("Custom", vec![]))
    }

    impl NamedCLTyped for Custom {
        fn ty() -> NamedCLType {
            NamedCLType::Custom("Custom".into())
        }
    }

    impl SchemaCustomTypes for Custom {
        fn schema_types() -> Vec<Option<CustomType>> {
            vec![custom()]
        }
    }

    /// A counter type of its own with a custom type, so a `Sequence` of it has one.
    #[derive(Clone, Copy, PartialEq, Default)]
    struct Counter(u32);

    macro_rules! counter_op {
        ($trait:ident, $fn:ident, $op:tt) => {
            impl std::ops::$trait for Counter {
                type Output = Counter;
                fn $fn(self, rhs: Counter) -> Counter {
                    Counter(self.0 $op rhs.0)
                }
            }
        };
    }
    counter_op!(Add, add, +);
    counter_op!(Sub, sub, -);
    counter_op!(Mul, mul, *);
    counter_op!(Div, div, /);
    counter_op!(Rem, rem, %);

    impl num_traits::Zero for Counter {
        fn zero() -> Self {
            Counter(0)
        }
        fn is_zero(&self) -> bool {
            self.0 == 0
        }
    }

    impl One for Counter {
        fn one() -> Self {
            Counter(1)
        }
    }

    impl Num for Counter {
        type FromStrRadixErr = std::num::ParseIntError;
        fn from_str_radix(s: &str, radix: u32) -> Result<Self, Self::FromStrRadixErr> {
            u32::from_str_radix(s, radix).map(Counter)
        }
    }

    impl ToBytes for Counter {
        fn to_bytes(&self) -> Result<Vec<u8>, casper_types::bytesrepr::Error> {
            self.0.to_bytes()
        }
        fn serialized_length(&self) -> usize {
            self.0.serialized_length()
        }
    }

    impl FromBytes for Counter {
        fn from_bytes(bytes: &[u8]) -> Result<(Self, &[u8]), casper_types::bytesrepr::Error> {
            u32::from_bytes(bytes).map(|(v, rem)| (Counter(v), rem))
        }
    }

    impl CLTyped for Counter {
        fn cl_type() -> casper_types::CLType {
            u32::cl_type()
        }
    }

    impl NamedCLTyped for Counter {
        fn ty() -> NamedCLType {
            NamedCLType::Custom("Counter".into())
        }
    }

    impl SchemaCustomTypes for Counter {
        fn schema_types() -> Vec<Option<CustomType>> {
            vec![Some(crate::custom_struct("Counter", vec![]))]
        }
    }

    struct Key2;

    impl NamedCLTyped for Key2 {
        fn ty() -> NamedCLType {
            NamedCLType::Custom("Key2".into())
        }
    }

    impl SchemaCustomTypes for Key2 {
        fn schema_types() -> Vec<Option<CustomType>> {
            vec![Some(crate::custom_struct("Key2", vec![]))]
        }
    }

    impl ToBytes for Key2 {
        fn to_bytes(&self) -> Result<Vec<u8>, casper_types::bytesrepr::Error> {
            Ok(vec![])
        }
        fn serialized_length(&self) -> usize {
            0
        }
    }

    #[test]
    fn primitives_pass_on_the_custom_types_they_store() {
        // A Var is a single value, like the type itself.
        assert_eq!(
            <Var<Custom> as SchemaStorageLayout>::storage_kind(),
            StorageKind::value(Custom::ty())
        );
        assert_eq!(
            <Custom as SchemaStorageLayout>::storage_kind(),
            StorageKind::value(Custom::ty())
        );
        assert_eq!(
            <Custom as SchemaStorageLayout>::custom_types(),
            vec![custom()]
        );
        assert_eq!(
            <Var<Custom> as SchemaStorageLayout>::custom_types(),
            vec![custom()]
        );
        assert_eq!(
            <List<Custom> as SchemaStorageLayout>::custom_types(),
            vec![custom()]
        );
        assert_eq!(
            <Sequence<Counter> as SchemaStorageLayout>::custom_types(),
            Counter::schema_types()
        );
        // The key type first, then the value type.
        assert_eq!(
            <Mapping<Key2, Custom> as SchemaStorageLayout>::custom_types(),
            [Key2::schema_types(), vec![custom()]].concat()
        );
    }

    struct Child;

    impl SchemaStorageLayout for Child {
        fn storage_kind() -> StorageKind {
            StorageKind::module(vec![StorageField::new(
                "value",
                1,
                StorageKind::value(Custom::ty())
            )])
        }

        fn custom_types() -> Vec<Option<CustomType>> {
            vec![custom()]
        }
    }

    #[test]
    fn a_submodule_has_the_layout_of_its_module() {
        assert_eq!(
            <SubModule<Child> as SchemaStorageLayout>::storage_kind(),
            Child::storage_kind()
        );
        assert_eq!(
            <SubModule<Child> as SchemaStorageLayout>::custom_types(),
            vec![custom()]
        );
    }

    struct TokenRef;

    impl ContractRef for TokenRef {
        fn new(_env: Rc<odra_core::ContractEnv>, _address: Address) -> Self {
            unimplemented!("never called")
        }
        fn address(&self) -> &Address {
            unimplemented!("never called")
        }
        fn with_tokens(&self, _tokens: casper_types::U512) -> Self {
            unimplemented!("never called")
        }
    }

    #[test]
    fn an_external_contract_is_stored_as_its_address() {
        assert_eq!(
            <External<TokenRef> as SchemaStorageLayout>::storage_kind(),
            StorageKind::value(NamedCLType::Key)
        );
        assert_eq!(
            <External<TokenRef> as SchemaStorageLayout>::custom_types(),
            vec![]
        );
    }

    #[test]
    fn the_root_is_a_module() {
        // An empty path, and empty segments, are skipped.
        assert_eq!(
            resolve_storage(&loans(), "", &[]),
            Err(StorageLayoutError::NotAValue {
                path: String::new(),
                available: vec![
                    "lenders".to_string(),
                    "borrowers".to_string(),
                    "decimals".to_string(),
                    "allowances".to_string()
                ]
            })
        );
        assert_eq!(
            resolve_storage(&loans(), "lenders..name", &[]),
            resolve_storage(&loans(), "lenders.name", &[])
        );
    }

    #[test]
    fn errors_name_the_path_and_the_choices() {
        assert_eq!(
            resolve_storage(&loans(), "lenders.missing", &[]),
            Err(StorageLayoutError::UnknownField {
                name: "missing".to_string(),
                available: vec![
                    "name".to_string(),
                    "balances".to_string(),
                    "holders".to_string(),
                    "ids".to_string()
                ]
            })
        );
        assert_eq!(
            resolve_storage(&loans(), "lenders.balances", &[]),
            Err(StorageLayoutError::MissingKey {
                path: "lenders.balances".to_string(),
                ty: Type(NamedCLType::Key)
            })
        );
        assert_eq!(
            resolve_storage(&loans(), "lenders.holders.len.x", &[]),
            Err(StorageLayoutError::NotAModule {
                path: "lenders.holders.len".to_string()
            })
        );
        // A UTF-8 dictionary key must be a serialized string.
        assert_eq!(
            resolve_storage(&loans(), "allowances", &[vec![0xff]]),
            Err(StorageLayoutError::InvalidKey {
                path: "allowances".to_string(),
                reason: "expected a string".to_string()
            })
        );
    }

    #[test]
    fn asks_for_keys_of_the_expected_types() {
        let mut asked = vec![];
        resolve_storage_with(&loans(), "lenders.holders", |ty| {
            asked.push(ty.clone());
            Ok(Some(vec![0, 0, 0, 0]))
        })
        .unwrap();
        resolve_storage_with(&loans(), "lenders.balances", |ty| {
            asked.push(ty.clone());
            Ok(Some(vec![0]))
        })
        .unwrap();
        resolve_storage_with(&loans(), "allowances", |ty| {
            asked.push(ty.clone());
            Ok(Some(String::new().to_bytes().unwrap()))
        })
        .unwrap();
        assert_eq!(
            asked,
            vec![
                Type(NamedCLType::U32),
                Type(NamedCLType::Key),
                Type(NamedCLType::String)
            ]
        );
    }

    /// `depth` modules nested in each other, the innermost holds `value` and a `List`.
    fn deep(depth: usize) -> StorageKind {
        let mut kind = StorageKind::module(vec![
            StorageField::new("value", 1, StorageKind::value(NamedCLType::U8)),
            StorageField::new("list", 2, <List<u8> as SchemaStorageLayout>::storage_kind()),
        ]);
        for _ in 0..depth {
            kind = StorageKind::module(vec![StorageField::new("m", 1, kind)]);
        }
        kind
    }

    #[test]
    fn a_path_has_at_most_eight_indices() {
        assert_eq!(
            resolve_storage(&deep(7), "m.m.m.m.m.m.m.value", &[])
                .unwrap()
                .location,
            state(&[1; 8], &[])
        );
        assert_eq!(
            resolve_storage(&deep(8), "m.m.m.m.m.m.m.m.value", &[]),
            Err(StorageLayoutError::PathTooDeep)
        );
        // The items of a list take one more index.
        assert_eq!(
            resolve_storage(&deep(6), "m.m.m.m.m.m.list", &[vec![0, 0, 0, 0]])
                .unwrap()
                .location,
            state(&[1, 1, 1, 1, 1, 1, 2, 0], &[0, 0, 0, 0])
        );
        assert_eq!(
            resolve_storage(&deep(7), "m.m.m.m.m.m.m.list", &[vec![0, 0, 0, 0]]),
            Err(StorageLayoutError::PathTooDeep)
        );
    }

    #[test]
    fn encodes_dictionary_keys() {
        let layout = StorageKind::module(vec![
            StorageField::new(
                "b64",
                1,
                dictionary::<Vec<u8>, u8>("b64", KeyEncoding::Base64)
            ),
            StorageField::new(
                "hashed",
                2,
                dictionary::<Vec<u8>, u8>("hashed", KeyEncoding::HexHash)
            ),
        ]);
        let key = || vec![vec![1, 2, 3]];
        assert_eq!(
            resolve_storage(&layout, "b64", &key()).unwrap().location,
            StorageLocation::Dictionary {
                name: "b64".to_string(),
                key: "AQID".to_string()
            }
        );
        // blake2b-256 of [1, 2, 3], computed outside Odra (Python's hashlib).
        assert_eq!(
            resolve_storage(&layout, "hashed", &key()).unwrap().location,
            StorageLocation::Dictionary {
                name: "hashed".to_string(),
                key: "11c0e79b71c3976ccd0c02d1310e2516c08edc9d8b6f57ccd680d63a4d8e72da".to_string()
            }
        );
    }

    #[test]
    fn state_key_is_the_blake2b_of_the_preimage() {
        // blake2b-256 of [0, 0, 0, 0x12, 9], computed outside Odra (Python's hashlib).
        assert_eq!(
            state_key(&[1, 2], &[9]),
            "213aaec0b46a8755ae0ba4d208e06ef03166d998a6e31c1d45bc6788b7a98925"
        );
    }

    #[test]
    fn displays_errors() {
        let fields = || vec!["a".to_string(), "b".to_string()];
        let cases = [
            (
                StorageLayoutError::UnknownField {
                    name: "x".to_string(),
                    available: fields()
                },
                "Unknown field `x`. Available fields: a, b"
            ),
            (
                StorageLayoutError::MissingKey {
                    path: "m".to_string(),
                    ty: Type(NamedCLType::Key)
                },
                "`m` requires a key of type Key"
            ),
            (
                StorageLayoutError::UnusedKeys { count: 2 },
                "2 key(s) were given but not used"
            ),
            (
                StorageLayoutError::NotAModule {
                    path: "v".to_string()
                },
                "`v` is a value, it has no fields"
            ),
            (
                StorageLayoutError::NotAValue {
                    path: "m".to_string(),
                    available: fields()
                },
                "`m` is a module, choose one of its fields: a, b"
            ),
            (
                StorageLayoutError::InvalidKey {
                    path: "d".to_string(),
                    reason: "bad".to_string()
                },
                "Invalid key for `d`: bad"
            ),
            (
                StorageLayoutError::PathTooDeep,
                "The path is deeper than the storage supports"
            )
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
    }
}
