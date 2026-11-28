//! Tests against contract schema files (`*_schema.json`, as `odra-build` writes them) and node
//! responses captured from NCTL (`tests/fixtures`), so the expected values come from a real chain.

use std::collections::BTreeSet;

use casper_types::{
    bytesrepr::{Bytes, ToBytes},
    EntityAddr, EntityVersions, Groups, Package, PackageStatus, StoredValue, U256
};
use odra_schema::casper_contract_schema::{
    CustomType, EnumVariant, NamedCLType, StructMember, Type, TypeName
};
use odra_schema::readable_fields;
use odra_storage_reader::{current_contract_hash, Error, Location, StorageReader};
use serde_json::{json, Value};

const ACCOUNT: &str =
    "account-hash-9918c11ac0ccdd67942a143985499fc7c30c1ea10e7e8d049222ae1cdcdb39d3";

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn reader(name: &str) -> StorageReader {
    StorageReader::from_json(&fixture(name)).unwrap()
}

fn cl_value(name: &str) -> Value {
    fixture(name)["stored_value"]["CLValue"].clone()
}

fn keys(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| k.to_string()).collect()
}

fn dictionary(name: &str, key: &str, ty: NamedCLType) -> Location {
    Location::Dictionary {
        dictionary_name: name.to_string(),
        dictionary_item_key: key.to_string(),
        ty: Type(ty)
    }
}

#[test]
fn reads_erc20_balance_from_state() {
    let reader = reader("erc20_schema");
    assert_eq!(reader.contract(), "Erc20");

    let location = reader.locate("balances", &keys(&[ACCOUNT])).unwrap();
    // The key `odra-cli storage Erc20 balances --key ...` computed and NCTL returned.
    assert_eq!(
        location,
        dictionary(
            "state",
            "caebe967a9aa74246258b4583af2cf81dc5397df326a0d09c4830ee8c808c972",
            NamedCLType::U256
        )
    );

    // Stored as `List<U8>` (`03000000` + U256 `021027`).
    let value = cl_value("erc20_balance_item");
    assert_eq!(reader.decode(&value, &location).unwrap(), "10000");
    assert_eq!(reader.decode_raw(&value, &location).unwrap(), "021027");
}

#[test]
fn reads_cep18_named_key_and_dictionary() {
    let reader = reader("cep18_schema");

    let location = reader.locate("decimals", &[]).unwrap();
    assert_eq!(
        location,
        Location::NamedKey {
            name: "decimals".to_string(),
            ty: Type(NamedCLType::U8)
        }
    );
    assert_eq!(
        reader
            .decode(&cl_value("cep18_decimals"), &location)
            .unwrap(),
        "2"
    );

    // A CEP-18 dictionary stores plain values, not `List<U8>`.
    let location = reader.locate("balances", &keys(&[ACCOUNT])).unwrap();
    assert_eq!(
        location,
        dictionary(
            "balances",
            "AJkYwRrAzN1nlCoUOYVJn8fDDB6hDn6NBJIirhzc2znT",
            NamedCLType::U256
        )
    );
    assert_eq!(
        reader
            .decode(&cl_value("cep18_balance_item"), &location)
            .unwrap(),
        "10000"
    );
}

#[test]
fn decode_accepts_the_whole_stored_value() {
    let reader = reader("erc20_schema");
    let location = reader.locate("balances", &keys(&[ACCOUNT])).unwrap();
    let stored_value = fixture("erc20_balance_item")["stored_value"].clone();
    assert_eq!(reader.decode(&stored_value, &location).unwrap(), "10000");
}

#[test]
fn tuple_key_is_a_single_key() {
    let reader = reader("erc20_schema");
    let pair = format!("{ACCOUNT}:{ACCOUNT}");
    let location = reader.locate("allowances", &keys(&[&pair])).unwrap();
    assert!(
        matches!(location, Location::Dictionary { ref dictionary_name, .. } if dictionary_name == "state")
    );

    let err = reader
        .locate("allowances", &keys(&[ACCOUNT, ACCOUNT]))
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("expected tuple with 2 elements, found 1"),
        "{err}"
    );
}

#[test]
fn location_json_matches_the_rpc_params() {
    let reader = reader("erc20_schema");
    let location = reader.locate("balances", &keys(&[ACCOUNT])).unwrap();
    assert_eq!(
        serde_json::to_value(&location).unwrap(),
        json!({
            "kind": "dictionary",
            "dictionaryName": "state",
            "dictionaryItemKey": "caebe967a9aa74246258b4583af2cf81dc5397df326a0d09c4830ee8c808c972",
            "type": "U256"
        })
    );
    // What the frontend passes back to `decode`.
    let back: Location = serde_json::from_value(serde_json::to_value(&location).unwrap()).unwrap();
    assert_eq!(back, location);

    let named_key = self::reader("cep18_schema")
        .locate("decimals", &[])
        .unwrap();
    assert_eq!(
        serde_json::to_value(&named_key).unwrap(),
        json!({ "kind": "named_key", "name": "decimals", "type": "U8" })
    );
}

#[test]
fn resolves_the_legacy_contract_package() {
    // NCTL (and Casper 2.0 without addressable entities) returns `ContractPackage`.
    assert_eq!(
        current_contract_hash(&fixture("erc20_package")["stored_value"]).unwrap(),
        "hash-61d26cde57d2dc2f848e20525899b669afea2a96fd5e9d674d22aa990a2196bd"
    );
    // The whole RPC result works too.
    assert_eq!(
        current_contract_hash(&fixture("erc20_package")).unwrap(),
        "hash-61d26cde57d2dc2f848e20525899b669afea2a96fd5e9d674d22aa990a2196bd"
    );
}

#[test]
fn resolves_the_smart_contract_package_skipping_disabled_versions() {
    let mut package = Package::new(
        EntityVersions::default(),
        BTreeSet::new(),
        Groups::default(),
        PackageStatus::Unlocked
    );
    package.insert_entity_version(2, EntityAddr::SmartContract([1; 32]));
    let newest = EntityAddr::SmartContract([2; 32]);
    package.insert_entity_version(2, newest);
    package.disable_entity_version(newest).unwrap();

    let stored_value = serde_json::to_value(StoredValue::SmartContract(package)).unwrap();
    assert_eq!(
        current_contract_hash(&stored_value).unwrap(),
        format!("hash-{}", "01".repeat(32))
    );
}

#[test]
fn rejects_a_value_that_is_not_a_package() {
    let err = current_contract_hash(&fixture("cep18_decimals")["stored_value"]).unwrap_err();
    assert!(
        err.to_string()
            .contains("expected a contract package, found CLValue"),
        "{err}"
    );
}

#[test]
fn reports_path_and_key_errors() {
    let reader = reader("erc20_schema");
    let message = |path: &str, k: &[&str]| reader.locate(path, &keys(k)).unwrap_err().to_string();

    assert_eq!(
        message("balance", &[]),
        "Cannot resolve `balance`: Unknown field `balance`. Available fields: decimals, symbol, name, total_supply, balances, allowances"
    );
    assert_eq!(
        message("balances", &[]),
        "Cannot resolve `balances`: `balances` requires a key of type Key"
    );
    assert_eq!(
        message("total_supply", &[ACCOUNT]),
        "Cannot resolve `total_supply`: 1 key(s) were given but not used"
    );
    assert!(message("balances", &["xyz"])
        .starts_with("Cannot resolve `balances`: Invalid key for `balances`: cannot parse `xyz` as hash-...|account-hash-..."));
    // The CLI's form with the key in the path.
    assert_eq!(
        message(&format!(".balances.{ACCOUNT}"), &[]),
        "Cannot resolve `.balances.account-hash-9918c11ac0ccdd67942a143985499fc7c30c1ea10e7e8d049222ae1cdcdb39d3`: `balances` requires a key of type Key"
    );
}

#[test]
fn checks_the_schema_version() {
    let mut schema = fixture("erc20_schema");
    schema
        .as_object_mut()
        .unwrap()
        .remove("casper_contract_schema_version");
    assert!(matches!(
        StorageReader::from_json(&schema),
        Err(Error::MissingVersion)
    ));

    schema["casper_contract_schema_version"] = json!(2);
    let err = StorageReader::from_json(&schema).unwrap_err();
    assert_eq!(
        err.to_string(),
        "Unsupported schema file version 2, expected 1"
    );
}

#[test]
fn reports_a_type_missing_from_the_schema_file() {
    let schema = json!({
        "casper_contract_schema_version": 1,
        "contract_name": "Vault",
        "storage": {
            "kind": "module",
            "fields": [{ "name": "config", "index": 1, "kind": "value", "ty": { "Custom": "Config" } }]
        },
        "types": []
    });
    let reader = StorageReader::from_json(&schema).unwrap();
    let location = reader.locate("config", &[]).unwrap();
    let value = json!({ "cl_type": { "List": "U8" }, "bytes": "020000000102", "parsed": [1, 2] });

    let err = reader.decode(&value, &location).unwrap_err();
    assert_eq!(
        err.to_string(),
        "Cannot decode the stored value: type `Config` is not defined in the schema file (raw: 0x0102)"
    );
    assert_eq!(reader.decode_raw(&value, &location).unwrap(), "0102");
}

#[test]
fn rejects_an_invalid_cl_value() {
    let reader = reader("erc20_schema");
    let location = reader.locate("total_supply", &[]).unwrap();
    let err = reader
        .decode(&json!({ "bytes": "00" }), &location)
        .unwrap_err();
    assert!(matches!(err, Error::InvalidClValue(_)), "{err}");
}

#[test]
fn decodes_a_struct_to_json() {
    let custom = |name: &str| NamedCLType::Custom(name.to_string());
    let types = vec![
        // Fields deliberately not in alphabetical order.
        CustomType::Struct {
            name: TypeName("Config".to_string()),
            description: None,
            members: vec![
                StructMember::new("name", "", NamedCLType::String),
                StructMember::new("limits", "", custom("Limits")),
                StructMember::new("kind", "", custom("Kind")),
                StructMember::new("tiers", "", NamedCLType::List(Box::new(custom("Limits")))),
                StructMember::new("kinds", "", NamedCLType::List(Box::new(custom("Kind")))),
            ]
        },
        CustomType::Struct {
            name: TypeName("Limits".to_string()),
            description: None,
            members: vec![StructMember::new("max", "", NamedCLType::U256)]
        },
        CustomType::Enum {
            name: TypeName("Kind".to_string()),
            description: None,
            variants: ["Free", "Pro"]
                .iter()
                .zip(0..)
                .map(|(name, discriminant)| EnumVariant {
                    name: name.to_string(),
                    description: None,
                    discriminant,
                    ty: Type(NamedCLType::Unit)
                })
                .collect()
        },
    ];
    let schema = json!({
        "casper_contract_schema_version": 1,
        "contract_name": "Vault",
        "storage": {
            "kind": "module",
            "fields": [{ "name": "config", "index": 1, "kind": "value", "ty": { "Custom": "Config" } }]
        },
        "types": types
    });
    let reader = StorageReader::from_json(&schema).unwrap();
    let location = reader.locate("config", &[]).unwrap();

    let mut bytes = "say \"hi\"".to_bytes().unwrap();
    bytes.extend(U256::from(5).to_bytes().unwrap());
    bytes.push(1); // Kind::Pro
    bytes.extend(2u32.to_bytes().unwrap());
    bytes.extend(U256::from(1).to_bytes().unwrap());
    bytes.extend(U256::from(2).to_bytes().unwrap());
    bytes.extend(2u32.to_bytes().unwrap());
    bytes.extend([0, 1]); // [Kind::Free, Kind::Pro]
    let value = json!({
        "cl_type": { "List": "U8" },
        "bytes": hex::encode(Bytes::from(bytes).to_bytes().unwrap())
    });

    let expected = json!({
        "name": "say \"hi\"",
        "limits": { "max": "5" },
        "kind": "Pro",
        "tiers": [{ "max": "1" }, { "max": "2" }],
        "kinds": ["Free", "Pro"]
    });
    assert_eq!(
        reader.decode(&value, &location).unwrap(),
        serde_json::to_string_pretty(&expected).unwrap()
    );
}

#[test]
fn every_readable_field_locates() {
    // A key in the odra-cli text format for each key type of the fixtures.
    let text_key = |ty: &Type| match &ty.0 {
        NamedCLType::Key => ACCOUNT.to_string(),
        NamedCLType::U32 => "0".to_string(),
        NamedCLType::Tuple2(_) => format!("{ACCOUNT}:{ACCOUNT}"),
        other => panic!("no sample key for {other:?}")
    };
    for name in ["erc20_schema", "cep18_schema", "nested_odra_types_schema"] {
        let reader = reader(name);
        let fields = readable_fields(reader.layout());
        assert!(!fields.is_empty(), "{name}");
        for field in fields {
            let keys: Vec<_> = field.keys.iter().map(text_key).collect();
            let location = reader
                .locate(&field.path, &keys)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(location.ty(), &field.ty, "{name}: {}", field.path);
        }
    }
}

/// The error of each part of the schema file that is missing or malformed.
#[test]
fn reports_an_invalid_schema_file() {
    let message = |schema: &Value| StorageReader::from_json(schema).unwrap_err().to_string();
    let schema = fixture("erc20_schema");

    let mut version_text = schema.clone();
    version_text["casper_contract_schema_version"] = json!("1");
    assert_eq!(
        message(&version_text),
        "Invalid schema file: `casper_contract_schema_version` is not a number"
    );

    for (field, expected) in [
        (
            "contract_name",
            "Invalid schema file: missing `contract_name`"
        ),
        ("storage", "Invalid schema file: missing `storage`"),
        ("types", "Invalid schema file: missing `types`")
    ] {
        let mut missing = schema.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert_eq!(message(&missing), expected);
    }

    for field in ["storage", "types"] {
        let mut malformed = schema.clone();
        malformed[field] = json!(5);
        let err = StorageReader::from_json(&malformed).unwrap_err();
        assert!(matches!(err, Error::InvalidSchema(_)), "{field}: {err}");
        assert!(
            err.to_string().starts_with("Invalid schema file: "),
            "{field}: {err}"
        );
    }
}

/// Records the current behaviour, not a requirement: bytes left over after the value are
/// ignored (reported as a bug candidate in the Discord post of this PR).
#[test]
fn decode_ignores_trailing_bytes() {
    let reader = reader("cep18_schema");
    let location = reader.locate("decimals", &[]).unwrap();
    let value = json!({ "cl_type": "U8", "bytes": "0203" });
    assert_eq!(reader.decode(&value, &location).unwrap(), "2");
}

#[test]
fn rejects_a_cl_value_with_bad_bytes() {
    let reader = reader("erc20_schema");
    let location = reader.locate("balances", &keys(&[ACCOUNT])).unwrap();

    let err = reader
        .decode(&json!({ "cl_type": "U8", "bytes": "zz" }), &location)
        .unwrap_err();
    assert!(matches!(err, Error::InvalidClValue(_)), "{err}");
    assert!(err.to_string().starts_with("Invalid CLValue: "), "{err}");

    // The node sends plain hex, without a `0x` prefix.
    let err = reader
        .decode_raw(&json!({ "cl_type": "U8", "bytes": "0x02" }), &location)
        .unwrap_err();
    assert!(matches!(err, Error::InvalidClValue(_)), "{err}");

    // A `List<U8>` whose length says more bytes than there are.
    let short = json!({ "cl_type": { "List": "U8" }, "bytes": "05000000" });
    let err = reader.decode_raw(&short, &location).unwrap_err();
    assert!(matches!(err, Error::InvalidClValue(_)), "{err}");
}

/// Only dictionary items are unwrapped from `Bytes`: a named key holding a `List<U8>` keeps
/// its length prefix.
#[test]
fn a_named_key_list_of_bytes_is_not_unwrapped() {
    let reader = reader("cep18_schema");
    let location = Location::NamedKey {
        name: "blob".to_string(),
        ty: Type(NamedCLType::List(Box::new(NamedCLType::U8)))
    };
    let value = json!({ "cl_type": { "List": "U8" }, "bytes": "020000000102" });
    assert_eq!(
        reader.decode_raw(&value, &location).unwrap(),
        "020000000102"
    );
}

#[test]
fn rejects_a_package_without_a_current_version() {
    let message = |value: &Value| current_contract_hash(value).unwrap_err().to_string();
    assert_eq!(
        message(&json!(5)),
        "Invalid contract package: expected a stored value"
    );
    assert_eq!(
        message(&json!({})),
        "Invalid contract package: expected a stored value"
    );

    let package = Package::new(
        EntityVersions::default(),
        BTreeSet::new(),
        Groups::default(),
        PackageStatus::Unlocked
    );
    let stored_value = serde_json::to_value(StoredValue::SmartContract(package)).unwrap();
    assert_eq!(
        message(&stored_value),
        "Invalid contract package: the package has no current entity"
    );

    let mut legacy = fixture("erc20_package");
    legacy["stored_value"]["ContractPackage"]["versions"] = json!([]);
    assert_eq!(
        message(&legacy),
        "Invalid contract package: the package has no current contract"
    );
}

#[test]
fn error_messages() {
    assert_eq!(
        Error::InvalidLocation("missing field `kind`".to_string()).to_string(),
        "Invalid location: missing field `kind`"
    );
}

#[test]
fn schema_version_must_match_exactly() {
    let mut schema = fixture("erc20_schema");
    schema["casper_contract_schema_version"] = json!(0);
    assert!(matches!(
        StorageReader::from_json(&schema),
        Err(Error::UnsupportedVersion(0))
    ));

    schema
        .as_object_mut()
        .unwrap()
        .remove("casper_contract_schema_version");
    assert_eq!(
        StorageReader::from_json(&schema).unwrap_err().to_string(),
        "The schema file has no `casper_contract_schema_version`, rebuild the contract to get an up to date schema file"
    );
}

#[test]
fn reports_every_unused_key() {
    let reader = reader("erc20_schema");
    assert_eq!(
        reader
            .locate("total_supply", &keys(&[ACCOUNT, ACCOUNT]))
            .unwrap_err()
            .to_string(),
        "Cannot resolve `total_supply`: 2 key(s) were given but not used"
    );
}

/// The variant is the first key of the stored value.
#[test]
fn checks_the_first_variant_of_the_stored_value() {
    let mut stored_value = fixture("cep18_decimals")["stored_value"].clone();
    stored_value["ContractPackage"] =
        fixture("erc20_package")["stored_value"]["ContractPackage"].clone();
    assert_eq!(
        current_contract_hash(&stored_value)
            .unwrap_err()
            .to_string(),
        "Invalid contract package: expected a contract package, found CLValue"
    );
}

/// The current version of a legacy package is the newest enabled one, not the first.
#[test]
fn resolves_the_newest_version_of_a_legacy_package() {
    let mut package = fixture("erc20_package");
    let versions = package["stored_value"]["ContractPackage"]["versions"]
        .as_array_mut()
        .unwrap();
    versions.push(json!({
        "protocol_version_major": 2,
        "contract_version": 2,
        "contract_hash": format!("contract-{}", "02".repeat(32))
    }));
    assert_eq!(
        current_contract_hash(&package).unwrap(),
        format!("hash-{}", "02".repeat(32))
    );
}

#[test]
fn reports_bytes_that_do_not_decode() {
    let reader = reader("erc20_schema");
    let location = reader.locate("total_supply", &[]).unwrap();
    // `Bytes` holding a U256 that says 250 bytes follow.
    let value = json!({ "cl_type": { "List": "U8" }, "bytes": "01000000fa" });
    let err = reader.decode(&value, &location).unwrap_err();
    // The codec's own message, whatever it says (see odra-schema).
    let codec_error = odra_schema::codec::decode(
        &[0xfa],
        &Type(NamedCLType::U256),
        &odra_schema::codec::CustomTypeSet::default()
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        format!("Cannot decode the stored value: {codec_error} (raw: 0xfa)")
    );
}

#[test]
fn contract_name_must_be_a_string() {
    let mut schema = fixture("erc20_schema");
    schema["contract_name"] = json!(5);
    assert_eq!(
        StorageReader::from_json(&schema).unwrap_err().to_string(),
        "Invalid schema file: missing `contract_name`"
    );
}

#[test]
fn schema_version_must_be_an_integer() {
    let mut schema = fixture("erc20_schema");
    schema["casper_contract_schema_version"] = json!(1.5);
    assert!(matches!(
        StorageReader::from_json(&schema),
        Err(Error::InvalidSchema(_))
    ));
}

#[test]
fn raw_bytes_are_lowercase_hex() {
    let reader = reader("cep18_schema");
    let location = reader.locate("decimals", &[]).unwrap();
    let value = json!({ "cl_type": "U8", "bytes": "AB" });
    assert_eq!(reader.decode_raw(&value, &location).unwrap(), "ab");
}

/// The named key is the one the layout gives, as is.
#[test]
fn named_key_keeps_its_name() {
    let schema = json!({
        "casper_contract_schema_version": 1,
        "contract_name": "Vault",
        "storage": {
            "kind": "module",
            "fields": [{ "name": "owner", "index": 1, "kind": "named_key", "named_key": "Vault_Owner", "ty": "Key" }]
        },
        "types": []
    });
    let reader = StorageReader::from_json(&schema).unwrap();
    assert_eq!(
        reader.locate("owner", &[]).unwrap(),
        Location::NamedKey {
            name: "Vault_Owner".to_string(),
            ty: Type(NamedCLType::Key)
        }
    );
}
