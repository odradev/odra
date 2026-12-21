//! Decoding a `ByteArray(n)` from fewer than `n` bytes is an error, not a panic (#844).
#![cfg(feature = "codec")]

use casper_contract_schema::{NamedCLType, Type};
use odra_schema::codec::{decode, CustomTypeSet, DecodeError, Error};

fn decode_byte_array(n: u32, bytes: &[u8]) -> Result<(String, Vec<u8>), DecodeError> {
    decode(
        bytes,
        &Type(NamedCLType::ByteArray(n)),
        &CustomTypeSet::new()
    )
    .map(|(text, rest)| (text, rest.to_vec()))
}

#[test]
fn short_input_is_an_error() {
    for bytes in [&[][..], &[1], &[1, 2, 3]] {
        assert!(
            matches!(
                decode_byte_array(4, bytes),
                Err(DecodeError::Value(Error::Deserialization))
            ),
            "{bytes:?}"
        );
    }
}

#[test]
fn exact_and_longer_input_is_decoded() {
    assert_eq!(
        decode_byte_array(2, &[1, 10]).unwrap(),
        ("0x010a (1, 10)".to_string(), vec![])
    );
    assert_eq!(
        decode_byte_array(2, &[1, 10, 7]).unwrap(),
        ("0x010a (1, 10)".to_string(), vec![7])
    );
    assert_eq!(
        decode_byte_array(0, &[7]).unwrap(),
        ("0x ()".to_string(), vec![7])
    );
}
