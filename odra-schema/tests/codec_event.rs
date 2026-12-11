//! `decode_event` requires the `event_` prefix of an event name instead of cutting six bytes off
//! any name (#845).
#![cfg(feature = "codec")]

use casper_types::bytesrepr::ToBytes;
use odra_schema::codec::{decode_event, CustomTypeSet, DecodeError, Error};
use odra_schema::{custom_struct, struct_member};

fn types() -> CustomTypeSet {
    [custom_struct("Transfer", vec![struct_member::<u8>("memo")])]
        .into_iter()
        .collect()
}

fn event(name: &str) -> Vec<u8> {
    [name.to_string().to_bytes().unwrap(), vec![7]].concat()
}

fn invalid_event_type(name: &str) -> Option<String> {
    match decode_event(&event(name), &types()) {
        Err(DecodeError::Value(Error::InvalidEventType(name))) => Some(name),
        _ => None
    }
}

#[test]
fn decodes_an_event_after_its_prefix() {
    assert_eq!(
        decode_event(&event("event_Transfer"), &types()).unwrap(),
        "'Transfer':\n  'memo': 7\n"
    );
}

#[test]
fn a_name_without_the_prefix_is_an_invalid_event_type() {
    // Six characters are not cut off a name without the prefix.
    assert_eq!(
        invalid_event_type("xyzabcTransfer").as_deref(),
        Some("xyzabcTransfer")
    );
    assert_eq!(invalid_event_type("Transfer").as_deref(), Some("Transfer"));
    // Names shorter than the prefix, or with a multi-byte character across byte 6, used to panic.
    assert_eq!(invalid_event_type("abc").as_deref(), Some("abc"));
    assert_eq!(invalid_event_type("").as_deref(), Some(""));
    assert_eq!(invalid_event_type("event").as_deref(), Some("event"));
    assert_eq!(
        invalid_event_type("abcdeżTransfer").as_deref(),
        Some("abcdeżTransfer")
    );
}

#[test]
fn an_unknown_event_is_named_without_the_prefix() {
    assert_eq!(
        invalid_event_type("event_Missing").as_deref(),
        Some("Missing")
    );
    assert_eq!(invalid_event_type("event_").as_deref(), Some(""));
}
