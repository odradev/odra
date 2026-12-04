//! A list or map whose length prefix is larger than the rest of the input is an error, decoded
//! without reserving memory for the declared length.
#![cfg(feature = "codec")]

use casper_contract_schema::{NamedCLType, Type};
use odra_schema::codec::{decode, CustomTypeSet, DecodeError};

fn list(item: NamedCLType) -> Type {
    Type(NamedCLType::List(Box::new(item)))
}

fn map(key: NamedCLType, value: NamedCLType) -> Type {
    Type(NamedCLType::Map {
        key: Box::new(key),
        value: Box::new(value)
    })
}

fn decode_all(bytes: &[u8], ty: &Type) -> Result<(String, Vec<u8>), DecodeError> {
    decode(bytes, ty, &CustomTypeSet::new()).map(|(text, rest)| (text, rest.to_vec()))
}

fn with_len(len: u32, rest: &[u8]) -> Vec<u8> {
    let mut bytes = len.to_le_bytes().to_vec();
    bytes.extend_from_slice(rest);
    bytes
}

fn assert_too_long(bytes: &[u8], ty: &Type) {
    assert!(
        matches!(decode_all(bytes, ty), Err(DecodeError::Decoding(_))),
        "{ty:?} {bytes:?}"
    );
}

#[test]
fn list_with_a_huge_length_is_an_error() {
    for item in [
        NamedCLType::String,
        NamedCLType::U8,
        NamedCLType::U512,
        NamedCLType::Key
    ] {
        assert_too_long(&with_len(u32::MAX, &[]), &list(item.clone()));
        assert_too_long(&with_len(u32::MAX, &[1, 2, 3]), &list(item));
    }
}

#[test]
fn list_longer_than_the_input_is_an_error() {
    assert_too_long(&with_len(4, &[1, 2, 3]), &list(NamedCLType::U8));
}

#[test]
fn nested_list_with_a_huge_length_is_an_error() {
    let bytes = with_len(1, &with_len(u32::MAX, &[7]));
    assert_too_long(&bytes, &list(NamedCLType::List(Box::new(NamedCLType::U8))));
}

#[test]
fn list_of_zero_byte_items_with_a_huge_length_is_an_error() {
    // A `()` item takes no bytes, so the length is the only bound on the number of items.
    assert_too_long(&with_len(u32::MAX, &[]), &list(NamedCLType::Unit));
}

#[test]
fn map_with_a_huge_length_is_an_error() {
    assert_too_long(
        &with_len(u32::MAX, &[1, 2]),
        &map(NamedCLType::U8, NamedCLType::String)
    );
    assert_too_long(
        &with_len(u32::MAX, &[]),
        &map(NamedCLType::Unit, NamedCLType::Unit)
    );
}

#[test]
fn list_and_map_within_the_input_are_decoded() {
    assert_eq!(
        decode_all(&with_len(3, &[1, 2, 3, 9]), &list(NamedCLType::U8)).unwrap(),
        ("[1,2,3]".to_string(), vec![9])
    );
    assert_eq!(
        decode_all(&with_len(0, &[]), &list(NamedCLType::String)).unwrap(),
        ("[]".to_string(), vec![])
    );
    assert_eq!(
        decode_all(&with_len(2, &[0, 9]), &list(NamedCLType::Unit)).unwrap(),
        ("[,]".to_string(), vec![0, 9])
    );
    assert_eq!(
        decode_all(
            &with_len(2, &[1, 10, 2, 20]),
            &map(NamedCLType::U8, NamedCLType::U8)
        )
        .unwrap(),
        ("1:10, 2:20".to_string(), vec![])
    );
    assert_eq!(
        decode_all(&with_len(0, &[5]), &map(NamedCLType::U8, NamedCLType::U8)).unwrap(),
        ("".to_string(), vec![5])
    );
}
