use std::{collections::BTreeMap, str::FromStr};

use casper_contract_schema::NamedCLType;
use casper_types::{bytesrepr::ToBytes, U256};
use odra_core::prelude::Address;

use crate::codec::{into_bytes, Error, Format};

#[test]
fn test_bool() {
    let ty = NamedCLType::Bool;
    assert_eq!(into_bytes(&ty, "true").unwrap(), vec![1]);
    assert_eq!(into_bytes(&ty, "false").unwrap(), vec![0]);
    assert!(into_bytes(&ty, "a").is_err());
}

#[test]
fn test_i32() {
    let ty = NamedCLType::I32;
    assert_eq!(into_bytes(&ty, "0").unwrap(), vec![0, 0, 0, 0]);
    assert_eq!(into_bytes(&ty, "1").unwrap(), vec![1, 0, 0, 0]);
    assert_eq!(into_bytes(&ty, "-1").unwrap(), vec![255, 255, 255, 255]);
    assert!(into_bytes(&ty, "a").is_err());
}

#[test]
fn test_i64() {
    let ty = NamedCLType::I64;
    assert_eq!(into_bytes(&ty, "0").unwrap(), vec![0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(into_bytes(&ty, "1").unwrap(), vec![1, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        into_bytes(&ty, "-1").unwrap(),
        vec![255, 255, 255, 255, 255, 255, 255, 255]
    );
    assert!(into_bytes(&ty, "a").is_err());
}

#[test]
fn test_u8() {
    let ty = NamedCLType::U8;
    assert_eq!(into_bytes(&ty, "0").unwrap(), vec![0]);
    assert_eq!(into_bytes(&ty, "1").unwrap(), vec![1]);
    assert_eq!(into_bytes(&ty, "255").unwrap(), vec![255]);
    assert_eq!(into_bytes(&ty, "0x0f").unwrap(), vec![15]);
    assert_eq!(into_bytes(&ty, "0b1111").unwrap(), vec![15]);
    assert_eq!(into_bytes(&ty, "a"), Err(Error::Formatting(Format::U8)));
}

#[test]
fn test_u32() {
    let ty = NamedCLType::U32;
    assert_eq!(into_bytes(&ty, "0").unwrap(), vec![0, 0, 0, 0]);
    assert_eq!(into_bytes(&ty, "1").unwrap(), vec![1, 0, 0, 0]);
    assert_eq!(
        into_bytes(&ty, "4294967295").unwrap(),
        vec![255, 255, 255, 255]
    );
    assert!(into_bytes(&ty, "a").is_err());
}

#[test]
fn test_u64() {
    let ty = NamedCLType::U64;
    assert_eq!(into_bytes(&ty, "0").unwrap(), vec![0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(into_bytes(&ty, "1").unwrap(), vec![1, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        into_bytes(&ty, "18446744073709551615").unwrap(),
        vec![255, 255, 255, 255, 255, 255, 255, 255]
    );
    assert!(into_bytes(&ty, "a").is_err());
}

#[test]
fn test_u128() {
    let ty = NamedCLType::U128;
    assert_eq!(into_bytes(&ty, "0").unwrap(), vec![0]);
    assert_eq!(into_bytes(&ty, "1").unwrap(), vec![1, 1]);
    assert_eq!(
        into_bytes(&ty, "340282366920938463463374607431768211455").unwrap(),
        vec![16, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255]
    );
    assert!(into_bytes(&ty, "a").is_err());
}

#[test]
fn test_u256() {
    let ty = NamedCLType::U256;
    assert_eq!(into_bytes(&ty, "0").unwrap(), vec![0]);
    assert_eq!(into_bytes(&ty, "1").unwrap(), vec![1, 1]);
    assert!(into_bytes(&ty, "a").is_err());
}

#[test]
fn test_u512() {
    let ty = NamedCLType::U512;
    assert_eq!(into_bytes(&ty, "0").unwrap(), vec![0]);
    assert_eq!(into_bytes(&ty, "1").unwrap(), vec![1, 1]);
    assert!(into_bytes(&ty, "a").is_err());
}

#[test]
fn test_string() {
    let ty = NamedCLType::String;
    assert_eq!(into_bytes(&ty, "a").unwrap(), vec![1, 0, 0, 0, 97]);
    assert_eq!(
        into_bytes(&ty, "abc").unwrap(),
        vec![3, 0, 0, 0, 97, 98, 99]
    );
}

#[test]
fn test_key() {
    let ty = NamedCLType::Key;
    let value = "hash-000102030405060708090a0b0c0d0e0f000102030405060708090a0b0c0d0e0f";
    let expected = vec![
        1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10,
        11, 12, 13, 14, 15,
    ];
    assert_eq!(into_bytes(&ty, value).unwrap(), expected);

    let value = "account-hash-000102030405060708090a0b0c0d0e0f000102030405060708090a0b0c0d0e0f";
    let expected = vec![
        0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10,
        11, 12, 13, 14, 15,
    ];
    assert_eq!(into_bytes(&ty, value).unwrap(), expected);
}

#[test]
fn test_uref() {
    let ty = NamedCLType::URef;
    let value = "uref-000102030405060708090a0b0c0d0e0f000102030405060708090a0b0c0d0e0f-007";
    let expected = vec![
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11,
        12, 13, 14, 15, 7,
    ];
    assert_eq!(into_bytes(&ty, value).unwrap(), expected);
}

#[test]
fn test_public_key() {
    let ty = NamedCLType::PublicKey;
    // Use a valid Ed25519 public key hex string (01 tag + 32 zero bytes)
    let value = "010000000000000000000000000000000000000000000000000000000000000000";
    // Expected bytes: 0x01 tag followed by 32 zero bytes
    let expected = vec![
        1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0,
    ];
    assert_eq!(into_bytes(&ty, value).unwrap(), expected);
}

#[test]
fn test_option() {
    let ty = NamedCLType::Option(Box::new(NamedCLType::U8));
    assert_eq!(into_bytes(&ty, "none").unwrap(), vec![0]);
    assert_eq!(into_bytes(&ty, "some:1").unwrap(), vec![1, 1]);
    assert_eq!(into_bytes(&ty, "a"), Err(Error::Formatting(Format::Option)));
}

#[test]
fn test_result() {
    let ty = NamedCLType::Result {
        ok: Box::new(NamedCLType::U8),
        err: Box::new(NamedCLType::String)
    };
    assert_eq!(into_bytes(&ty, "ok:1").unwrap(), vec![1, 1]);
    assert_eq!(
        into_bytes(&ty, r#"err:a"#).unwrap(),
        vec![0, 1, 0, 0, 0, 97]
    );
    assert_eq!(into_bytes(&ty, "a"), Err(Error::Formatting(Format::Result)));
}

#[test]
fn test_tuple1() {
    let ty = NamedCLType::Tuple1([Box::new(NamedCLType::U8)]);
    assert_eq!(into_bytes(&ty, "1").unwrap(), vec![1]);
}

#[test]
fn test_tuple2() {
    let ty = NamedCLType::Tuple2([Box::new(NamedCLType::U8), Box::new(NamedCLType::String)]);
    assert_eq!(into_bytes(&ty, r#"1:a"#).unwrap(), vec![1, 1, 0, 0, 0, 97]);
}

#[test]
fn test_tuple3() {
    let ty = NamedCLType::Tuple3([
        Box::new(NamedCLType::U8),
        Box::new(NamedCLType::String),
        Box::new(NamedCLType::Bool)
    ]);
    assert_eq!(
        into_bytes(&ty, r#"1:a:true"#).unwrap(),
        vec![1, 1, 0, 0, 0, 97, 1]
    );
}

#[test]
fn test_unit() {
    let ty = NamedCLType::Unit;
    assert_eq!(into_bytes(&ty, "").unwrap(), Vec::<u8>::new());
}

#[test]
fn test_map() {
    let ty = NamedCLType::Map {
        key: Box::new(NamedCLType::U8),
        value: Box::new(NamedCLType::String)
    };
    assert_eq!(
        into_bytes(&ty, r#"1=a,2=b"#).unwrap(),
        vec![2, 0, 0, 0, 1, 1, 0, 0, 0, 97, 2, 1, 0, 0, 0, 98]
    );
}

fn map_of(key: NamedCLType, value: NamedCLType) -> NamedCLType {
    NamedCLType::Map {
        key: Box::new(key),
        value: Box::new(value)
    }
}

#[test]
fn test_map_is_sorted_like_a_btree_map() {
    let ty = map_of(NamedCLType::U8, NamedCLType::U8);
    let expected = BTreeMap::from([(2u8, 5u8), (1, 6)]).to_bytes().unwrap();
    assert_eq!(into_bytes(&ty, "2=5,1=6").unwrap(), expected);
    assert_eq!(into_bytes(&ty, "1=6,2=5").unwrap(), expected);

    // Sorted by the keys' `Ord`, not their bytes: these orders differ for each type below.
    let ty = map_of(NamedCLType::U32, NamedCLType::U8);
    let expected = BTreeMap::from([(256u32, 1u8), (1, 2), (2, 3)]);
    assert_eq!(
        into_bytes(&ty, "256=1,1=2,2=3").unwrap(),
        expected.to_bytes().unwrap()
    );

    let ty = map_of(NamedCLType::I64, NamedCLType::U8);
    let expected = BTreeMap::from([(1i64, 1u8), (-1, 2), (0, 3)]);
    assert_eq!(
        into_bytes(&ty, "1=1,-1=2,0=3").unwrap(),
        expected.to_bytes().unwrap()
    );

    let ty = map_of(NamedCLType::U256, NamedCLType::U8);
    let expected = BTreeMap::from([
        (U256::from(256), 1u8),
        (U256::from(1), 2),
        (U256::zero(), 3)
    ]);
    assert_eq!(
        into_bytes(&ty, "256=1,1=2,0=3").unwrap(),
        expected.to_bytes().unwrap()
    );

    let ty = map_of(NamedCLType::String, NamedCLType::U8);
    let expected = BTreeMap::from([("b".to_string(), 1u8), ("aa".to_string(), 2)]);
    assert_eq!(
        into_bytes(&ty, "b=1,aa=2").unwrap(),
        expected.to_bytes().unwrap()
    );

    let ty = map_of(
        NamedCLType::Option(Box::new(NamedCLType::U8)),
        NamedCLType::U8
    );
    let expected = BTreeMap::from([(Some(1u8), 1u8), (None, 2), (Some(0), 3)]);
    assert_eq!(
        into_bytes(&ty, "some:1=1,none=2,some:0=3").unwrap(),
        expected.to_bytes().unwrap()
    );

    let ty = map_of(
        NamedCLType::Result {
            ok: Box::new(NamedCLType::U8),
            err: Box::new(NamedCLType::U8)
        },
        NamedCLType::U8
    );
    let expected = BTreeMap::from([(Err::<u8, u8>(0), 1u8), (Ok(5), 2), (Ok(4), 3)]);
    assert_eq!(
        into_bytes(&ty, "err:0=1,ok:5=2,ok:4=3").unwrap(),
        expected.to_bytes().unwrap()
    );

    let ty = map_of(
        NamedCLType::Tuple2([Box::new(NamedCLType::U32), Box::new(NamedCLType::String)]),
        NamedCLType::U8
    );
    let expected = BTreeMap::from([
        ((256u32, "a".to_string()), 1u8),
        ((1, "b".to_string()), 2),
        ((1, "a".to_string()), 3)
    ]);
    assert_eq!(
        into_bytes(&ty, "256:a=1,1:b=2,1:a=3").unwrap(),
        expected.to_bytes().unwrap()
    );

    let ty = map_of(NamedCLType::ByteArray(2), NamedCLType::U8);
    let expected = BTreeMap::from([([2u8, 1u8], 1u8), ([1, 2], 2)]);
    assert_eq!(
        into_bytes(&ty, "0x0201=1,0x0102=2").unwrap(),
        expected.to_bytes().unwrap()
    );

    let account = "account-hash-0000000000000000000000000000000000000000000000000000000000000002";
    let contract = "hash-0000000000000000000000000000000000000000000000000000000000000001";
    let ty = map_of(NamedCLType::Key, NamedCLType::U8);
    let expected = BTreeMap::from([
        (Address::from_str(contract).unwrap(), 1u8),
        (Address::from_str(account).unwrap(), 2)
    ]);
    assert_eq!(
        into_bytes(&ty, &format!("{contract}=1,{account}=2")).unwrap(),
        expected.to_bytes().unwrap()
    );
}

#[test]
fn test_map_duplicate_key() {
    let ty = map_of(NamedCLType::U8, NamedCLType::U8);
    assert_eq!(into_bytes(&ty, "1=5,1=6"), Err(Error::InvalidMap));
    assert_eq!(into_bytes(&ty, "1=5,2=6, 1 =5"), Err(Error::InvalidMap));
    // The same key written two ways.
    assert_eq!(into_bytes(&ty, "1=5,0x01=6"), Err(Error::InvalidMap));
    let ty = map_of(NamedCLType::U256, NamedCLType::U8);
    assert_eq!(into_bytes(&ty, "1=5,01=6"), Err(Error::InvalidMap));
}

#[test]
fn test_cmp_value_of_lists_and_maps() {
    use std::cmp::Ordering::*;

    let cmp = |ty: &NamedCLType, a: Vec<u8>, b: Vec<u8>| super::cmp_value(ty, &a, &b).unwrap();
    let list = NamedCLType::List(Box::new(NamedCLType::U32));
    let bytes = |v: Vec<u32>| v.to_bytes().unwrap();
    assert_eq!(cmp(&list, bytes(vec![256]), bytes(vec![1])), Greater);
    assert_eq!(cmp(&list, bytes(vec![1]), bytes(vec![1, 0])), Less);
    assert_eq!(cmp(&list, bytes(vec![2]), bytes(vec![1, 3])), Greater);
    assert_eq!(cmp(&list, bytes(vec![1, 3]), bytes(vec![1, 3])), Equal);
    assert_eq!(cmp(&list, bytes(vec![]), bytes(vec![])), Equal);

    let map = map_of(NamedCLType::String, NamedCLType::U32);
    let bytes = |v: &[(&str, u32)]| {
        v.iter()
            .map(|(k, v)| (k.to_string(), *v))
            .collect::<BTreeMap<_, _>>()
            .to_bytes()
            .unwrap()
    };
    assert_eq!(cmp(&map, bytes(&[("aa", 1)]), bytes(&[("b", 1)])), Less);
    assert_eq!(cmp(&map, bytes(&[("a", 256)]), bytes(&[("a", 1)])), Greater);
    assert_eq!(
        cmp(&map, bytes(&[("a", 1)]), bytes(&[("a", 1), ("b", 0)])),
        Less
    );
    assert_eq!(
        cmp(
            &map,
            bytes(&[("a", 1), ("b", 2)]),
            bytes(&[("a", 1), ("b", 2)])
        ),
        Equal
    );

    let unit = NamedCLType::Unit;
    assert_eq!(cmp(&unit, vec![], vec![]), Equal);
    let custom = NamedCLType::Custom("Point".into());
    assert!(super::cmp_value(&custom, &[], &[]).is_err());
    // Bytes that are not a value of the type are an error.
    assert_eq!(
        super::cmp_value(&list, &[1], &[1]),
        Err(Error::Deserialization)
    );
    let option = NamedCLType::Option(Box::new(NamedCLType::U8));
    assert_eq!(
        super::cmp_value(&option, &[2], &[0]),
        Err(Error::Deserialization)
    );
    let array = NamedCLType::ByteArray(2);
    assert_eq!(
        super::cmp_value(&array, &[1], &[1, 2]),
        Err(Error::Deserialization)
    );
}

#[test]
fn test_list() {
    let ty = NamedCLType::List(Box::new(NamedCLType::U8));
    assert_eq!(into_bytes(&ty, "1").unwrap(), vec![1, 0, 0, 0, 1]);

    let ty = NamedCLType::List(Box::new(NamedCLType::U8));
    assert_eq!(into_bytes(&ty, "1,2,3").unwrap(), vec![3, 0, 0, 0, 1, 2, 3]);
}

#[test]
fn test_byte_array() {
    let ty = NamedCLType::ByteArray(4);
    assert_eq!(into_bytes(&ty, "0x01020304").unwrap(), vec![1, 2, 3, 4]);
    assert_eq!(into_bytes(&ty, "0x01").unwrap(), vec![1, 1, 1, 1]);
    assert_eq!(into_bytes(&ty, "0x0").unwrap(), vec![0, 0, 0, 0]);
    assert_eq!(into_bytes(&ty, "1,2,3,4").unwrap(), vec![1, 2, 3, 4]);
    assert_eq!(
        into_bytes(&ty, "0x01,0x02,0x03,0x04").unwrap(),
        vec![1, 2, 3, 4]
    );
    let ty = NamedCLType::ByteArray(16);
    assert_eq!(
        into_bytes(&ty, "0x010203"),
        Err(Error::Formatting(Format::PatternLength {
            actual: 3,
            expected: 16
        }))
    );
}

#[test]
fn test_byte_array_odd_hex_is_zero_padded() {
    // An odd number of hex digits has a leading zero, as for a `u8`: `0x1` is `0x01`.
    assert_eq!(
        into_bytes(&NamedCLType::ByteArray(4), "0x1").unwrap(),
        vec![1, 1, 1, 1]
    );
    assert_eq!(
        into_bytes(&NamedCLType::ByteArray(2), "0xabc").unwrap(),
        vec![0x0a, 0xbc]
    );
    // `0xabc` is two bytes, not the three bytes of `0xabcabc`.
    assert_eq!(
        into_bytes(&NamedCLType::ByteArray(3), "0xabc"),
        Err(Error::Formatting(Format::PatternLength {
            actual: 2,
            expected: 3
        }))
    );
    assert_eq!(super::parse_hex("0x1").unwrap(), vec![0x01]);
    assert_eq!(super::parse_hex("0xabc").unwrap(), vec![0x0a, 0xbc]);
    assert_eq!(super::parse_hex("0x12345").unwrap(), vec![0x01, 0x23, 0x45]);
}

#[test]
fn test_byte_array_hex_items_are_length_checked() {
    let ty = NamedCLType::ByteArray(4);
    // Four items, five bytes.
    assert_eq!(
        into_bytes(&ty, "0x0102,0x03,0x04,0x05"),
        Err(Error::Formatting(Format::InvalidLength {
            actual: 5,
            expected: 4
        }))
    );
    assert_eq!(
        into_bytes(&ty, "0x01,0x0203,0x04,0x0506"),
        Err(Error::Formatting(Format::InvalidLength {
            actual: 6,
            expected: 4
        }))
    );
    assert_eq!(
        into_bytes(&ty, "0x01,0x02,0x03,0xff").unwrap(),
        vec![1, 2, 3, 255]
    );
    // A pattern is never empty: `0x` without digits is no hex value.
    assert_eq!(
        into_bytes(&NamedCLType::ByteArray(1), "0x"),
        Err(Error::InvalidHexString)
    );
}

#[test]
fn test_parse_hex_isolated() {
    assert_eq!(super::parse_hex("0x01").unwrap(), vec![1]);
    assert_eq!(
        super::parse_hex("0xdeadbeef").unwrap(),
        vec![0xde, 0xad, 0xbe, 0xef]
    );
    assert!(super::parse_hex("0x").is_err()); // Empty hex string after prefix
    assert!(super::parse_hex("0xG").is_err()); // Invalid hex char
    assert!(super::parse_hex("01").is_err()); // No 0x prefix
}
