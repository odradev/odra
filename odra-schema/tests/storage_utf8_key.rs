//! A UTF-8 dictionary key is one serialized string, with nothing after it (#847).

use casper_contract_schema::{KeyEncoding, StorageField, StorageKind};
use casper_types::bytesrepr::ToBytes;
use odra_schema::{dictionary, resolve_storage, StorageLayoutError, StorageLocation};

fn layout() -> StorageKind {
    StorageKind::Module {
        fields: vec![StorageField::new(
            "d",
            1,
            dictionary::<String, u8>("d", KeyEncoding::Utf8)
        )]
    }
}

fn string(value: &str) -> Vec<u8> {
    value.to_string().to_bytes().unwrap()
}

#[test]
fn a_string_key_resolves_to_its_dictionary_item() {
    let query = resolve_storage(&layout(), "d", &[string("a")]).unwrap();
    assert_eq!(
        query.location,
        StorageLocation::Dictionary {
            name: "d".to_string(),
            key: "a".to_string()
        }
    );
}

#[test]
fn a_key_with_bytes_after_the_string_is_invalid() {
    for trailing in [&[9, 9][..], &[0]] {
        let key = [string("a"), trailing.to_vec()].concat();
        assert_eq!(
            resolve_storage(&layout(), "d", &[key]),
            Err(StorageLayoutError::InvalidKey {
                path: "d".to_string(),
                reason: "expected a string".to_string()
            }),
            "trailing {trailing:?}"
        );
    }
}

#[test]
fn a_key_that_is_not_a_string_is_invalid() {
    assert_eq!(
        resolve_storage(&layout(), "d", &[vec![0xff]]),
        Err(StorageLayoutError::InvalidKey {
            path: "d".to_string(),
            reason: "expected a string".to_string()
        })
    );
}
