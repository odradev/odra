//! Conversions between Casper values, their bytes and a human-readable text format, driven by the
//! [NamedCLType]s of a contract schema.
//!
//! - [into_bytes] parses a value written as text (e.g. `account-hash-...`, `some:5`, `a:b` for a
//!   tuple) into its serialized bytes.
//! - [decode] formats serialized bytes as text, structs and lists of them as JSON.
//! - [resolve_storage_from_text] resolves a storage path with keys written as text.
//!
//! Used by `odra-cli` and `odra-storage-reader`; enabled by the `codec` feature.
use std::{collections::BTreeSet, fmt::Debug, str::FromStr};

use casper_contract_schema::{CustomType, NamedCLType, Type};
use casper_types::{
    bytesrepr::{
        FromBytes, ToBytes, OPTION_NONE_TAG, OPTION_SOME_TAG, RESULT_ERR_TAG, RESULT_OK_TAG
    },
    AsymmetricType, CLType, PublicKey, URef, U128, U256, U512
};
use odra_core::prelude::Address;

use crate::{resolve_storage_with, StorageKind, StorageLayoutError, StorageQuery};

mod decoder;
mod error;

#[cfg(test)]
mod into_bytes;

pub use decoder::{decode, decode_event};
pub use error::{DecodeError, Error, Format};

/// The custom types (structs and enums) a value may refer to.
pub type CustomTypeSet = BTreeSet<CustomType>;

const PREFIX_ERROR: &str = "err:";
const PREFIX_OK: &str = "ok:";
const PREFIX_HEX: &str = "0x";
const PREFIX_BINARY: &str = "0b";
const PREFIX_SOME: &str = "some:";
const PREFIX_NONE: &str = "none";

type TypeResult<T> = Result<T, Error>;

macro_rules! call_to_bytes {
    ($ty:ty, $value:ident) => {
        parse_value::<$ty>($value)?
            .to_bytes()
            .map_err(|_| Error::Serialization)
    };
}

macro_rules! big_int_to_bytes {
    ($ty:ident, $value:ident) => {
        $ty::from_dec_str($value)
            .map_err(|e| Error::BigUint(e.to_string()))?
            .to_bytes()
            .map_err(|_| Error::Serialization)
    };
}

/// A short hint of the text format of a value of type `ty`, e.g. `hash-...|account-hash-...`.
pub fn format_type_hint(ty: &NamedCLType) -> String {
    match ty {
        NamedCLType::Bool => "true|false".into(),
        NamedCLType::I32 | NamedCLType::I64 => "INT".into(),
        NamedCLType::U8 => "0-255|0x00|0b00000000".into(),
        NamedCLType::U32 | NamedCLType::U64 => "UINT".into(),
        NamedCLType::U128 | NamedCLType::U256 | NamedCLType::U512 => "DECIMAL".into(),
        NamedCLType::String => "TEXT".into(),
        NamedCLType::Key => "hash-...|account-hash-...".into(),
        NamedCLType::URef => "uref-...-NNN".into(),
        NamedCLType::PublicKey => "HEX_PUBLIC_KEY".into(),
        NamedCLType::Option(t) => format!("none|some:{}", format_type_hint(t)),
        NamedCLType::Result { ok, err } => {
            format!("ok:{}|err:{}", format_type_hint(ok), format_type_hint(err))
        }
        NamedCLType::List(t) if **t == NamedCLType::U8 => "BYTE,BYTE,...".into(),
        NamedCLType::List(t) => format!("{} (repeatable)", format_type_hint(t)),
        NamedCLType::Map { key, value } => {
            let k = format_type_hint(key);
            let v = format_type_hint(value);
            format!("{}={}[,{}={}]", k, v, k, v)
        }
        NamedCLType::Tuple1(t) => format_type_hint(&t[0]),
        NamedCLType::Tuple2(t) => {
            format!("{}:{}", format_type_hint(&t[0]), format_type_hint(&t[1]))
        }
        NamedCLType::Tuple3(t) => format!(
            "{}:{}:{}",
            format_type_hint(&t[0]),
            format_type_hint(&t[1]),
            format_type_hint(&t[2])
        ),
        NamedCLType::ByteArray(_) => "0xHEX".into(),
        NamedCLType::Unit => "(empty)".into(),
        NamedCLType::Custom(name) => name.clone()
    }
}

/// The [CLType] of a [NamedCLType]; custom types are [CLType::Any].
pub fn named_cl_type_to_cl_type(ty: &NamedCLType) -> CLType {
    match ty {
        NamedCLType::Bool => CLType::Bool,
        NamedCLType::I32 => CLType::I32,
        NamedCLType::I64 => CLType::I64,
        NamedCLType::U8 => CLType::U8,
        NamedCLType::U32 => CLType::U32,
        NamedCLType::U64 => CLType::U64,
        NamedCLType::U128 => CLType::U128,
        NamedCLType::U256 => CLType::U256,
        NamedCLType::U512 => CLType::U512,
        NamedCLType::String => CLType::String,
        NamedCLType::Key => CLType::Key,
        NamedCLType::URef => CLType::URef,
        NamedCLType::PublicKey => CLType::PublicKey,
        NamedCLType::Option(ty) => CLType::Option(Box::new(named_cl_type_to_cl_type(ty))),
        NamedCLType::List(ty) => CLType::List(Box::new(named_cl_type_to_cl_type(ty))),
        NamedCLType::ByteArray(n) => CLType::ByteArray(*n),
        NamedCLType::Result { ok, err } => CLType::Result {
            ok: Box::new(named_cl_type_to_cl_type(ok)),
            err: Box::new(named_cl_type_to_cl_type(err))
        },
        NamedCLType::Map { key, value } => CLType::Map {
            key: Box::new(named_cl_type_to_cl_type(key)),
            value: Box::new(named_cl_type_to_cl_type(value))
        },
        NamedCLType::Tuple1(ty) => CLType::Tuple1([Box::new(named_cl_type_to_cl_type(&ty[0]))]),
        NamedCLType::Tuple2(ty) => CLType::Tuple2([
            Box::new(named_cl_type_to_cl_type(&ty[0])),
            Box::new(named_cl_type_to_cl_type(&ty[1]))
        ]),
        NamedCLType::Tuple3(ty) => CLType::Tuple3([
            Box::new(named_cl_type_to_cl_type(&ty[0])),
            Box::new(named_cl_type_to_cl_type(&ty[1])),
            Box::new(named_cl_type_to_cl_type(&ty[2]))
        ]),
        NamedCLType::Custom(_) => CLType::Any,
        NamedCLType::Unit => CLType::Unit
    }
}

/// Parses a value of type `ty` written as text (see [format_type_hint]) into its serialized bytes.
pub fn into_bytes(ty: &NamedCLType, input: &str) -> TypeResult<Vec<u8>> {
    match ty {
        NamedCLType::Bool => call_to_bytes!(bool, input),
        NamedCLType::I32 => call_to_bytes!(i32, input),
        NamedCLType::I64 => call_to_bytes!(i64, input),
        NamedCLType::U8 => {
            if let Some(hex) = input.strip_prefix(PREFIX_HEX) {
                u8::from_str_radix(hex, 16)
                    .map_err(|_| Error::InvalidHexString)
                    .map(|byte| vec![byte])
            } else if let Some(bits) = input.strip_prefix(PREFIX_BINARY) {
                let byte = u8::from_str_radix(bits, 2).map_err(|_| Error::Serialization)?;
                Ok(vec![byte])
            } else {
                // Fallback to parsing as decimal
                if let Ok(byte) = input.parse::<u8>() {
                    Ok(vec![byte])
                } else {
                    Err(Error::Formatting(Format::U8))
                }
            }
        }
        NamedCLType::U32 => call_to_bytes!(u32, input),
        NamedCLType::U64 => call_to_bytes!(u64, input),
        NamedCLType::U128 => big_int_to_bytes!(U128, input),
        NamedCLType::U256 => big_int_to_bytes!(U256, input),
        NamedCLType::U512 => big_int_to_bytes!(U512, input),
        NamedCLType::String => call_to_bytes!(String, input),
        NamedCLType::Key => call_to_bytes!(Address, input),
        NamedCLType::URef => URef::from_formatted_str(input)
            .map_err(|_| Error::InvalidURef)?
            .to_bytes()
            .map_err(|_| Error::Serialization),
        NamedCLType::PublicKey => PublicKey::from_hex(input)
            .map_err(|_| Error::InvalidPublicKey)?
            .to_bytes()
            .map_err(|_| Error::Serialization),
        NamedCLType::Option(ty) => {
            if input == PREFIX_NONE {
                Ok(vec![OPTION_NONE_TAG])
            } else if input.starts_with(PREFIX_SOME) {
                let value = strip_prefix_or_err(input, PREFIX_SOME)?;
                let mut result = vec![OPTION_SOME_TAG];
                result.extend(into_bytes(ty, value)?);
                Ok(result)
            } else {
                Err(Error::Formatting(Format::Option))
            }
        }
        NamedCLType::Result { ok, err } => {
            let mut result = vec![];
            if input.starts_with(PREFIX_ERROR) {
                let value = strip_prefix_or_err(input, PREFIX_ERROR)?;
                result.push(RESULT_ERR_TAG);
                result.extend(into_bytes(err, value)?);
                Ok(result)
            } else if input.starts_with(PREFIX_OK) {
                let value = strip_prefix_or_err(input, PREFIX_OK)?;
                result.push(RESULT_OK_TAG);
                result.extend(into_bytes(ok, value)?);
                Ok(result)
            } else {
                Err(Error::Formatting(Format::Result))
            }
        }
        NamedCLType::Tuple1(ty) => into_bytes(&ty[0], input),
        NamedCLType::Tuple2(ty) => {
            let parts = input.split(':').collect::<Vec<_>>();
            if parts.len() != 2 {
                return Err(Error::Formatting(Format::Tuple {
                    actual: parts.len(),
                    expected: 2
                }));
            }
            let mut result = vec![];
            result.extend(into_bytes(&ty[0], parts[0])?);
            result.extend(into_bytes(&ty[1], parts[1])?);
            Ok(result)
        }
        NamedCLType::Tuple3(ty) => {
            let parts = input.split(':').collect::<Vec<_>>();
            if parts.len() != 3 {
                return Err(Error::Formatting(Format::Tuple {
                    actual: parts.len(),
                    expected: 3
                }));
            }
            let mut result = vec![];
            result.extend(into_bytes(&ty[0], parts[0])?);
            result.extend(into_bytes(&ty[1], parts[1])?);
            result.extend(into_bytes(&ty[2], parts[2])?);
            Ok(result)
        }
        NamedCLType::Unit => Ok(vec![]),
        NamedCLType::Map { key, value } => {
            let parts = input
                .split(',')
                .map(|part| {
                    let key_value = part.split('=').collect::<Vec<_>>();
                    if key_value.len() != 2 {
                        return Err(Error::Formatting(Format::Map));
                    }
                    Ok((key_value[0].trim(), key_value[1].trim()))
                })
                .collect::<Result<Vec<_>, _>>()?;

            let mut result = to_bytes_or_err(parts.len() as u32)?;
            for (k, v) in parts.iter() {
                result.extend(into_bytes(key, k)?);
                result.extend(into_bytes(value, v)?);
            }
            Ok(result)
        }
        NamedCLType::List(ty) => {
            let parts = input
                .split(',')
                .map(|part| into_bytes(ty, part))
                .collect::<Result<Vec<_>, _>>()?;
            let mut result = to_bytes_or_err(parts.len() as u32)?;
            for part in parts {
                result.extend(part);
            }
            Ok(result)
        }
        NamedCLType::ByteArray(n) => {
            let n = *n as usize;

            match parse_hex(input) {
                Ok(data) => {
                    let pattern_len = data.len();
                    if pattern_len == 0 {
                        return if n == 0 {
                            Ok(vec![])
                        } else {
                            Err(Error::Formatting(Format::ByteArray))
                        };
                    }

                    if !n.is_multiple_of(pattern_len) {
                        return Err(Error::Formatting(Format::PatternLength {
                            actual: pattern_len,
                            expected: n
                        }));
                    }

                    let count = n / pattern_len;
                    Ok(data.repeat(count))
                }
                Err(Error::InvalidHexString) => {
                    let parts = input.split(',').collect::<Vec<_>>();
                    validate_byte_array_size(n, parts.len())?;

                    if parts.iter().all(|s| s.starts_with(PREFIX_HEX)) {
                        let bytes = parts
                            .iter()
                            .map(|part| parse_hex(part))
                            .collect::<Result<Vec<_>, _>>()?;
                        Ok(bytes.concat())
                    } else {
                        parts
                            .iter()
                            .map(|part| part.parse::<u8>())
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|_| Error::Formatting(Format::ByteArray))
                    }
                }
                Err(e) => Err(e)
            }
        }
        NamedCLType::Custom(ty) => Err(Error::Other(format!("Unsupported type: {ty}")))
    }
}

fn parse_value<T: FromStr>(value: &str) -> TypeResult<T>
where
    <T as FromStr>::Err: Debug
{
    <T as FromStr>::from_str(value).map_err(|err| {
        Error::Parse(format!(
            "Failed to parse value '{}' as {}: {:?}",
            value,
            std::any::type_name::<T>(),
            err
        ))
    })
}

fn parse_hex(input: &str) -> TypeResult<Vec<u8>> {
    if input.is_empty() || input.contains(',') {
        return Err(Error::InvalidHexString);
    }
    if !input.starts_with(PREFIX_HEX) {
        return Err(Error::InvalidHexString);
    }
    match input.strip_prefix(PREFIX_HEX) {
        Some(data) => {
            if data.is_empty() {
                return Err(Error::InvalidHexString);
            }
            if data.len() % 2 != 0 {
                hex::decode(format!("{}{}", data, data)).map_err(|_| Error::HexDecode)
            } else {
                hex::decode(data).map_err(|_| Error::HexDecode)
            }
        }
        None => Err(Error::InvalidHexString)
    }
}

/// Deserializes a `T`, mapping the error to [Error::Deserialization].
#[inline]
pub fn from_bytes_or_err<T: FromBytes>(input: &[u8]) -> TypeResult<(T, &[u8])> {
    T::from_bytes(input).map_err(|_| Error::Deserialization)
}

/// Serializes a `T`, mapping the error to [Error::Serialization].
#[inline]
pub fn to_bytes_or_err<T: ToBytes>(input: T) -> TypeResult<Vec<u8>> {
    input.to_bytes().map_err(|_| Error::Serialization)
}
#[inline]
fn strip_prefix_or_err<'a>(input: &'a str, prefix: &str) -> TypeResult<&'a str> {
    input.strip_prefix(prefix).ok_or(Error::Serialization)
}

fn validate_byte_array_size(expected: usize, actual: usize) -> TypeResult<()> {
    if actual != expected {
        return Err(Error::Formatting(Format::InvalidLength {
            actual,
            expected
        }));
    }
    Ok(())
}

/// Resolves a storage `path` like [crate::resolve_storage], with the keys of the `Mapping`s,
/// `List` items and dictionaries on the path written as text (see [into_bytes]), in path order.
pub fn resolve_storage_from_text(
    layout: &StorageKind,
    path: &str,
    keys: &[String]
) -> Result<StorageQuery, StorageLayoutError> {
    let mut pending_keys = keys.iter();
    let query = resolve_storage_with(layout, path, |ty: &Type| {
        let Some(key) = pending_keys.next() else {
            return Ok(None);
        };
        into_bytes(&ty.0, key)
            .map(Some)
            .map_err(|e| format!("cannot parse `{key}` as {}: {e}", format_type_hint(&ty.0)))
    })?;
    let unused = pending_keys.count();
    if unused > 0 {
        return Err(StorageLayoutError::UnusedKeys { count: unused });
    }
    Ok(query)
}

#[cfg(test)]
mod tests {
    use casper_types::U256;
    use odra_core::prelude::*;

    use super::*;
    use crate::{resolve_storage, SchemaStorageLayout, StorageField};

    const ACCOUNT: &str =
        "account-hash-9918c11ac0ccdd67942a143985499fc7c30c1ea10e7e8d049222ae1cdcdb39d3";

    fn layout() -> StorageKind {
        StorageKind::Module {
            fields: vec![
                StorageField::new("total_supply", 1, StorageKind::value(NamedCLType::U256)),
                StorageField::new(
                    "allowances",
                    2,
                    <Mapping<(Address, Address), U256> as SchemaStorageLayout>::storage_kind()
                ),
            ]
        }
    }

    fn keys(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn resolves_text_keys_like_serialized_keys() {
        let owner = ACCOUNT.parse::<Address>().unwrap();
        let bytes = (owner, owner).to_bytes().unwrap();
        let pair = format!("{ACCOUNT}:{ACCOUNT}");

        assert_eq!(
            resolve_storage_from_text(&layout(), "allowances", &keys(&[&pair])).unwrap(),
            resolve_storage(&layout(), "allowances", &[bytes]).unwrap()
        );
    }

    #[test]
    fn reports_invalid_and_unused_keys() {
        let err =
            resolve_storage_from_text(&layout(), "allowances", &keys(&[ACCOUNT])).unwrap_err();
        assert!(
            err.to_string().starts_with(
                "Invalid key for `allowances`: cannot parse `account-hash-9918c11ac0ccdd67942a143985499fc7c30c1ea10e7e8d049222ae1cdcdb39d3` as hash-...|account-hash-...:hash-...|account-hash-..."
            ),
            "{err}"
        );
        // The reason of the parser follows.
        assert!(
            err.to_string().ends_with(
                ": Formatting error:\nexpected formats\nexpected tuple with 2 elements, found 1"
            ),
            "{err}"
        );

        let err =
            resolve_storage_from_text(&layout(), "total_supply", &keys(&[ACCOUNT])).unwrap_err();
        assert_eq!(err, StorageLayoutError::UnusedKeys { count: 1 });

        let err = resolve_storage_from_text(&layout(), "allowances", &[]).unwrap_err();
        assert_eq!(
            err,
            StorageLayoutError::MissingKey {
                path: "allowances".to_string(),
                ty: Type(<(Address, Address) as crate::NamedCLTyped>::ty())
            }
        );
    }

    #[test]
    fn hints_the_text_format_of_a_type() {
        let b = |ty: NamedCLType| Box::new(ty);
        let cases = [
            (NamedCLType::Bool, "true|false"),
            (NamedCLType::I32, "INT"),
            (NamedCLType::U8, "0-255|0x00|0b00000000"),
            (NamedCLType::U32, "UINT"),
            (NamedCLType::I64, "INT"),
            (NamedCLType::U64, "UINT"),
            (NamedCLType::U128, "DECIMAL"),
            (NamedCLType::U256, "DECIMAL"),
            (NamedCLType::U512, "DECIMAL"),
            (NamedCLType::String, "TEXT"),
            (NamedCLType::Key, "hash-...|account-hash-..."),
            (NamedCLType::URef, "uref-...-NNN"),
            (NamedCLType::PublicKey, "HEX_PUBLIC_KEY"),
            (NamedCLType::ByteArray(32), "0xHEX"),
            (NamedCLType::Unit, "(empty)"),
            (
                NamedCLType::Tuple2([b(NamedCLType::U8), b(NamedCLType::Bool)]),
                "0-255|0x00|0b00000000:true|false"
            ),
            (NamedCLType::List(b(NamedCLType::U8)), "BYTE,BYTE,..."),
            (NamedCLType::List(b(NamedCLType::U32)), "UINT (repeatable)"),
            (
                NamedCLType::Option(b(NamedCLType::Bool)),
                "none|some:true|false"
            ),
            (
                NamedCLType::Result {
                    ok: b(NamedCLType::U32),
                    err: b(NamedCLType::String)
                },
                "ok:UINT|err:TEXT"
            ),
            (
                NamedCLType::Map {
                    key: b(NamedCLType::String),
                    value: b(NamedCLType::U32)
                },
                "TEXT=UINT[,TEXT=UINT]"
            ),
            (NamedCLType::Tuple1([b(NamedCLType::U32)]), "UINT"),
            (
                NamedCLType::Tuple3([
                    b(NamedCLType::U32),
                    b(NamedCLType::String),
                    b(NamedCLType::Bool)
                ]),
                "UINT:TEXT:true|false"
            ),
            (NamedCLType::Custom("Point".into()), "Point")
        ];
        for (ty, hint) in cases {
            assert_eq!(format_type_hint(&ty), hint, "{ty:?}");
        }
    }

    #[test]
    fn maps_named_types_to_cl_types() {
        let b = |ty: NamedCLType| Box::new(ty);
        let c = |ty: CLType| Box::new(ty);
        let cases = [
            (NamedCLType::Bool, CLType::Bool),
            (NamedCLType::I32, CLType::I32),
            (NamedCLType::I64, CLType::I64),
            (NamedCLType::U8, CLType::U8),
            (NamedCLType::U32, CLType::U32),
            (NamedCLType::U64, CLType::U64),
            (NamedCLType::U128, CLType::U128),
            (NamedCLType::U256, CLType::U256),
            (NamedCLType::U512, CLType::U512),
            (NamedCLType::String, CLType::String),
            (NamedCLType::Key, CLType::Key),
            (NamedCLType::URef, CLType::URef),
            (NamedCLType::PublicKey, CLType::PublicKey),
            (NamedCLType::Unit, CLType::Unit),
            (NamedCLType::ByteArray(32), CLType::ByteArray(32)),
            (
                NamedCLType::List(b(NamedCLType::U8)),
                CLType::List(c(CLType::U8))
            ),
            (
                NamedCLType::Tuple1([b(NamedCLType::U8)]),
                CLType::Tuple1([c(CLType::U8)])
            ),
            (
                NamedCLType::Tuple2([b(NamedCLType::U8), b(NamedCLType::String)]),
                CLType::Tuple2([c(CLType::U8), c(CLType::String)])
            ),
            (NamedCLType::Custom("Point".into()), CLType::Any),
            (
                NamedCLType::Option(b(NamedCLType::U8)),
                CLType::Option(c(CLType::U8))
            ),
            (
                NamedCLType::Result {
                    ok: b(NamedCLType::U32),
                    err: b(NamedCLType::String)
                },
                CLType::Result {
                    ok: c(CLType::U32),
                    err: c(CLType::String)
                }
            ),
            (
                NamedCLType::Map {
                    key: b(NamedCLType::String),
                    value: b(NamedCLType::U32)
                },
                CLType::Map {
                    key: c(CLType::String),
                    value: c(CLType::U32)
                }
            ),
            (
                NamedCLType::Tuple3([
                    b(NamedCLType::U32),
                    b(NamedCLType::String),
                    b(NamedCLType::Bool)
                ]),
                CLType::Tuple3([c(CLType::U32), c(CLType::String), c(CLType::Bool)])
            )
        ];
        for (ty, cl_type) in cases {
            assert_eq!(named_cl_type_to_cl_type(&ty), cl_type, "{ty:?}");
        }
    }

    #[test]
    fn displays_errors() {
        let cases = [
            (Error::InvalidHexString, "Invalid hex string"),
            (Error::InvalidBinaryString, "Invalid binary string"),
            (Error::HexDecode, "Hex decode error"),
            (Error::Parse("bad".into()), "bad"),
            (Error::BigUint("big".into()), "big"),
            (Error::Serialization, "Serialization error"),
            (Error::Deserialization, "Deserialization error"),
            (Error::InvalidURef, "Invalid URef"),
            (Error::InvalidPublicKey, "Invalid public key"),
            (Error::InvalidMap, "Invalid map"),
            (
                Error::InvalidEventMemberType("X".into()),
                "Invalid event member type X"
            ),
            (Error::InvalidEventType("X".into()), "Invalid event type X"),
            (Error::UnexpectedType, "Unexpected type while decoding"),
            (Error::Other("x".into()), "Unexpected error: x")
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
        assert_eq!(
            DecodeError::Value(Error::HexDecode).to_string(),
            "Hex decode error"
        );
        assert_eq!(
            DecodeError::Decoding("short".into()).to_string(),
            "Decoding error: short"
        );
        assert_eq!(
            DecodeError::UnknownType("Point".into()).to_string(),
            "Unknown type `Point`"
        );
    }

    #[test]
    fn describes_the_expected_formats() {
        let text = |format: Format| (format.to_string(), format!("{format:?}"));
        let lines = |s: &str| (s.to_string(), s.to_string());
        assert_eq!(
            text(Format::Tuple {
                actual: 3,
                expected: 2
            }),
            lines("expected tuple with 2 elements, found 3")
        );
        assert_eq!(
            text(Format::InvalidLength {
                actual: 3,
                expected: 4
            }),
            lines("expected length 4, found 3")
        );
        assert_eq!(
            text(Format::PatternLength {
                actual: 3,
                expected: 16
            }),
            lines("pattern length 3 does not divide expected length 16")
        );
        assert_eq!(text(Format::U8), lines("'0x00'\n'0b00000001'\n'1'\n'255'"));
        assert_eq!(text(Format::Result), lines("'ok:{value}'\n'err:{value}'"));
        assert_eq!(text(Format::Option), lines("'none'\n'some:{value}'"));
        assert_eq!(text(Format::Map), lines("'key1=value1,key2=value2,...'"));
        assert_eq!(
            text(Format::ByteArray),
            lines("'0x000102...'\n'0x00,0x01,...'\n'0,1,...'")
        );
        assert_eq!(
            Error::Formatting(Format::Option).to_string(),
            "Formatting error:\nexpected formats\n'none'\n'some:{value}'"
        );
    }
}
