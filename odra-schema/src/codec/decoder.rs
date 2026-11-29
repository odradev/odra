use casper_contract_schema::{CustomType, NamedCLType, Type};
use casper_types::{
    bytesrepr::{FromBytes, RESULT_ERR_TAG, RESULT_OK_TAG},
    Key, PublicKey, URef, U128, U256, U512
};
use serde_json::{Map, Value};

use super::{CustomTypeSet, DecodeError, Error, TypeResult, PREFIX_HEX};

macro_rules! call_from_bytes {
    ($ty:ty, $value:ident) => {
        <$ty as FromBytes>::from_bytes($value)
            .map(|(v, rem)| (v.to_string(), rem))
            .map_err(|_| Error::Serialization)
    };
}

/// Decodes a value of type `ty` from `bytes`, returns it as text and the remaining bytes.
pub fn decode<'a>(
    bytes: &'a [u8],
    ty: &Type,
    types: &'a CustomTypeSet
) -> Result<(String, &'a [u8]), DecodeError> {
    match &ty.0 {
        NamedCLType::Custom(name) => decode_custom_type(bytes, name, types),
        NamedCLType::List(inner) => decode_list(bytes, inner, types),
        NamedCLType::Option(inner) => decode_option(bytes, inner, types),
        NamedCLType::Result { ok, err } => decode_result(bytes, ok, err, types),
        NamedCLType::Tuple1(ty) => decode_tuple1(bytes, ty, types),
        NamedCLType::Tuple2(ty) => decode_tuple2(bytes, ty, types),
        NamedCLType::Tuple3(ty) => decode_tuple3(bytes, ty, types),
        NamedCLType::Map { key, value } => decode_map(bytes, key, value, types),
        _ => Ok(decode_simple_type(&ty.0, bytes)?)
    }
}

/// Decodes an Odra event (its name followed by its members) as text.
pub fn decode_event(bytes: &[u8], types: &CustomTypeSet) -> Result<String, DecodeError> {
    // Event name is stored as the first element in the bytes
    let (mut name, rem): (String, _) =
        FromBytes::from_bytes(bytes).map_err(|_| Error::InvalidEventType("Unknown".to_string()))?;
    let mut bytes = rem;
    // Ignore the `event_` prefix
    let event_name = name.split_off(6);
    let members = types
        .iter()
        .find_map(|ty| match ty {
            CustomType::Struct { name, members, .. } if name.0 == event_name => Some(members),
            _ => None
        })
        .ok_or_else(|| Error::InvalidEventType(event_name.clone()))?;

    let mut output = format!("'{}':\n", event_name);
    for m in members {
        let (data, rem) = decode(bytes, &m.ty, types)?;
        bytes = rem;
        output.push_str(&format!("  '{}': {}\n", m.name, data));
    }
    Ok(output)
}

fn decode_custom_type<'a>(
    bytes: &'a [u8],
    ty_name: &str,
    types: &'a CustomTypeSet
) -> Result<(String, &'a [u8]), DecodeError> {
    let matching_type = types
        .iter()
        .find(|t| match t {
            CustomType::Struct { name, .. } => name.0 == ty_name,
            CustomType::Enum { name, .. } => name.0 == ty_name
        })
        .ok_or(DecodeError::UnknownType(ty_name.to_owned()))?;
    let mut bytes = bytes;

    match matching_type {
        CustomType::Struct { members, .. } => {
            let mut object = Map::new();
            for field in members {
                let (value, rem) = decode(bytes, &field.ty, types)?;
                object.insert(field.name.clone(), json_value(&field.ty.0, value));
                bytes = rem;
            }
            Ok((to_pretty_json(&Value::Object(object))?, bytes))
        }
        CustomType::Enum { variants, .. } => {
            let ty = Type(NamedCLType::U8);
            let (value, rem) = decode(bytes, &ty, types)?;
            let discriminant = super::parse_value::<u16>(&value)?;

            let variant = variants
                .iter()
                .find(|v| v.discriminant == discriminant)
                .ok_or(DecodeError::Decoding("Variant not found".to_string()))?;
            bytes = rem;
            Ok((variant.name.clone(), bytes))
        }
    }
}

/// A decoded struct member or list item as a JSON value.
///
/// Nested structs (and lists of them) are already decoded to JSON, so they are embedded as
/// objects. Everything else stays a string, e.g. a `String` member `"123"` is not a number.
fn json_value(ty: &NamedCLType, value: String) -> Value {
    match ty {
        NamedCLType::Custom(_) => from_json_or_string(value),
        NamedCLType::List(item) if matches!(**item, NamedCLType::Custom(_)) => {
            from_json_or_string(value)
        }
        _ => Value::String(value)
    }
}

// An enum decodes to its variant name, which is not JSON.
fn from_json_or_string(value: String) -> Value {
    serde_json::from_str(&value).unwrap_or(Value::String(value))
}

fn decode_list<'a>(
    bytes: &'a [u8],
    inner: &NamedCLType,
    types: &'a CustomTypeSet
) -> Result<(String, &'a [u8]), DecodeError> {
    let ty = Type(inner.clone());
    let (len, mut bytes) = super::from_bytes_or_err::<u32>(bytes)?;
    let mut items = Vec::with_capacity(len as usize);
    for _ in 0..len {
        let (value, rem) = decode(bytes, &ty, types)?;
        bytes = rem;
        items.push(value);
    }
    match inner {
        NamedCLType::Custom(_) => {
            let items = items
                .into_iter()
                .map(|item| json_value(inner, item))
                .collect();
            Ok((to_pretty_json(&Value::Array(items))?, bytes))
        }
        _ => Ok((format!("[{}]", items.join(",")), bytes))
    }
}

fn decode_option<'a>(
    bytes: &'a [u8],
    ty: &NamedCLType,
    types: &'a CustomTypeSet
) -> Result<(String, &'a [u8]), DecodeError> {
    let (is_some, rem) = super::from_bytes_or_err::<bool>(bytes)?;
    if is_some {
        let ty = Type(ty.clone());
        let (value, rem) = decode(rem, &ty, types)?;
        Ok((value, rem))
    } else {
        Ok(("None".to_string(), rem))
    }
}

fn decode_result<'a>(
    bytes: &'a [u8],
    ok: &NamedCLType,
    err: &NamedCLType,
    types: &'a CustomTypeSet
) -> Result<(String, &'a [u8]), DecodeError> {
    let (variant, rem) = super::from_bytes_or_err::<u8>(bytes)?;
    match variant {
        RESULT_ERR_TAG => {
            let ty = Type(err.clone());
            let (value, rem) = decode(rem, &ty, types)?;
            Ok((format!("Err({})", value), rem))
        }
        RESULT_OK_TAG => {
            let ty = Type(ok.clone());
            let (value, rem) = decode(rem, &ty, types)?;
            Ok((format!("Ok({})", value), rem))
        }
        _ => Err(DecodeError::Decoding("Invalid result variant".to_string()))
    }
}

fn decode_tuple1<'a>(
    bytes: &'a [u8],
    types: &[Box<NamedCLType>],
    types_set: &'a CustomTypeSet
) -> Result<(String, &'a [u8]), DecodeError> {
    if types.len() != 1 {
        return Err(DecodeError::Decoding("Invalid tuple length".to_string()));
    }
    let ty = Type(*types[0].clone());
    let (value, rem) = decode(bytes, &ty, types_set)?;
    Ok((format!("({})", value), rem))
}

fn decode_tuple2<'a>(
    bytes: &'a [u8],
    types: &[Box<NamedCLType>],
    types_set: &'a CustomTypeSet
) -> Result<(String, &'a [u8]), DecodeError> {
    if types.len() != 2 {
        return Err(DecodeError::Decoding("Invalid tuple length".to_string()));
    }
    let ty1 = Type(*types[0].clone());
    let ty2 = Type(*types[1].clone());
    let (v1, rem) = decode(bytes, &ty1, types_set)?;
    let (v2, rem) = decode(rem, &ty2, types_set)?;
    Ok((format!("({}, {})", v1, v2), rem))
}

fn decode_tuple3<'a>(
    bytes: &'a [u8],
    types: &[Box<NamedCLType>],
    types_set: &'a CustomTypeSet
) -> Result<(String, &'a [u8]), DecodeError> {
    if types.len() != 3 {
        return Err(DecodeError::Decoding("Invalid tuple length".to_string()));
    }
    let ty1 = Type(*types[0].clone());
    let ty2 = Type(*types[1].clone());
    let ty3 = Type(*types[2].clone());
    let (v1, rem) = decode(bytes, &ty1, types_set)?;
    let (v2, rem) = decode(rem, &ty2, types_set)?;
    let (v3, rem) = decode(rem, &ty3, types_set)?;
    Ok((format!("({}, {}, {})", v1, v2, v3), rem))
}

fn decode_map<'a>(
    bytes: &'a [u8],
    key: &NamedCLType,
    value: &NamedCLType,
    types: &'a CustomTypeSet
) -> Result<(String, &'a [u8]), DecodeError> {
    let (num_keys, mut stream) = super::from_bytes_or_err::<u32>(bytes)?;
    let mut result = String::new();
    for _ in 0..num_keys {
        let k_ty = Type(key.clone());
        let v_ty = Type(value.clone());
        let (k, rem) = decode(stream, &k_ty, types)?;
        let (v, rem) = decode(rem, &v_ty, types)?;
        result.push_str(&format!("{}:{}, ", k, v));
        stream = rem;
    }
    // remove trailing comma
    if num_keys > 0 {
        result.pop();
        result.pop();
    }
    Ok((result, stream))
}

fn to_pretty_json(json: &Value) -> Result<String, DecodeError> {
    serde_json::to_string_pretty(json).map_err(|e| DecodeError::Decoding(e.to_string()))
}

fn decode_simple_type<'a>(ty: &NamedCLType, input: &'a [u8]) -> TypeResult<(String, &'a [u8])> {
    match ty {
        NamedCLType::Bool => call_from_bytes!(bool, input),
        NamedCLType::I32 => call_from_bytes!(i32, input),
        NamedCLType::I64 => call_from_bytes!(i64, input),
        NamedCLType::U8 => call_from_bytes!(u8, input),
        NamedCLType::U32 => call_from_bytes!(u32, input),
        NamedCLType::U64 => call_from_bytes!(u64, input),
        NamedCLType::U128 => call_from_bytes!(U128, input),
        NamedCLType::U256 => call_from_bytes!(U256, input),
        NamedCLType::U512 => call_from_bytes!(U512, input),
        NamedCLType::String => call_from_bytes!(String, input),
        NamedCLType::Key => call_from_bytes!(Key, input),
        NamedCLType::URef => call_from_bytes!(URef, input),
        NamedCLType::PublicKey => call_from_bytes!(PublicKey, input),
        NamedCLType::Unit => <() as FromBytes>::from_bytes(input)
            .map(|(_, rem)| ("".to_string(), rem))
            .map_err(|_| Error::Deserialization),
        NamedCLType::ByteArray(n) => {
            let size = *n as usize;
            let mut hex = PREFIX_HEX.to_string();
            let mut dec = "".to_string();
            for val in input.iter().take(size) {
                dec.push_str(&format!("{}, ", val));
                hex.push_str(&format!("{:02x}", val));
            }

            // remove trailing comma
            if size > 0 {
                dec.pop();
                dec.pop();
            }

            Ok((format!("{} ({})", hex, dec), &input[size..]))
        }
        _ => Err(Error::UnexpectedType)
    }
}

#[cfg(test)]
mod tests {
    use casper_contract_schema::{CustomType, NamedCLType, Type};
    use casper_types::{
        account::AccountHash, bytesrepr::ToBytes, AccessRights, AsymmetricType, Key, PublicKey,
        URef, U128, U256, U512
    };
    use serde_json::json;

    use super::{decode, decode_event};
    use crate::codec::{CustomTypeSet, DecodeError, Error};
    use crate::{custom_enum, custom_struct, enum_variant, struct_member};

    fn b(ty: NamedCLType) -> Box<NamedCLType> {
        Box::new(ty)
    }

    fn custom(name: &str) -> NamedCLType {
        NamedCLType::Custom(name.into())
    }

    fn types() -> CustomTypeSet {
        let member = |name: &str, ty: NamedCLType| casper_contract_schema::StructMember {
            name: name.to_string(),
            description: None,
            ty: ty.into()
        };
        [
            custom_struct(
                "Point",
                vec![struct_member::<u8>("x"), struct_member::<String>("label")]
            ),
            custom_struct(
                "Line",
                vec![
                    member("points", NamedCLType::List(b(custom("Point")))),
                    member("color", custom("Color")),
                    member("start", custom("Point")),
                ]
            ),
            custom_struct(
                "Transfer",
                vec![struct_member::<U256>("amount"), struct_member::<u8>("memo")]
            ),
            custom_enum(
                "Color",
                vec![enum_variant("Red", 0), enum_variant("Green", 1)]
            ),
            custom_enum(
                "Size",
                vec![enum_variant("Small", 0), enum_variant("Large", 1)]
            )
        ]
        .into_iter()
        .collect::<std::collections::BTreeSet<CustomType>>()
    }

    /// Decodes `bytes` followed by a marker byte, and checks the marker is what remains.
    fn text(ty: NamedCLType, bytes: &[u8]) -> String {
        let types = types();
        let input = [bytes, &[0xee]].concat();
        let (value, rest) = decode(&input, &Type(ty), &types).unwrap();
        assert_eq!(rest, [0xee], "{value}");
        value
    }

    fn to_bytes<T: ToBytes>(value: T) -> Vec<u8> {
        value.to_bytes().unwrap()
    }

    #[test]
    fn decodes_simple_values() {
        assert_eq!(text(NamedCLType::U8, &[7]), "7");
        assert_eq!(text(NamedCLType::Unit, &[]), "");
        assert_eq!(
            text(NamedCLType::ByteArray(3), &[1, 2, 10]),
            "0x01020a (1, 2, 10)"
        );
        let key = Key::Account(AccountHash::new([3; 32]));
        assert_eq!(text(NamedCLType::Key, &to_bytes(key)), key.to_string());

        assert_eq!(text(NamedCLType::Bool, &to_bytes(true)), "true");
        assert_eq!(text(NamedCLType::I32, &to_bytes(-1i32)), "-1");
        assert_eq!(text(NamedCLType::I64, &to_bytes(-1i64)), "-1");
        assert_eq!(text(NamedCLType::U32, &to_bytes(70_000u32)), "70000");
        assert_eq!(
            text(NamedCLType::U64, &to_bytes(1u64 << 40)),
            "1099511627776"
        );
        let big = U512::from(u128::MAX) * U512::from(4);
        assert_eq!(text(NamedCLType::U512, &to_bytes(big)), big.to_string());
        let big = U256::from(u128::MAX) * U256::from(4);
        assert_eq!(text(NamedCLType::U256, &to_bytes(big)), big.to_string());
        assert_eq!(
            text(NamedCLType::U128, &to_bytes(U128::from(u128::MAX))),
            u128::MAX.to_string()
        );
        let uref = URef::new([5; 32], AccessRights::READ_ADD_WRITE);
        assert_eq!(text(NamedCLType::URef, &to_bytes(uref)), uref.to_string());
        let public_key = PublicKey::ed25519_from_bytes([0; 32]).unwrap();
        assert_eq!(
            text(NamedCLType::PublicKey, &to_bytes(public_key.clone())),
            public_key.to_string()
        );
    }

    #[test]
    fn decodes_containers() {
        assert_eq!(
            text(
                NamedCLType::List(b(NamedCLType::U8)),
                &[3, 0, 0, 0, 1, 2, 3]
            ),
            "[1,2,3]"
        );
        let option = || NamedCLType::Option(b(NamedCLType::U8));
        assert_eq!(text(option(), &to_bytes(Some(5u8))), "5");
        assert_eq!(text(option(), &to_bytes(None::<u8>)), "None");

        let result = || NamedCLType::Result {
            ok: b(NamedCLType::U8),
            err: b(NamedCLType::String)
        };
        assert_eq!(text(result(), &to_bytes(Ok::<u8, String>(1))), "Ok(1)");
        assert_eq!(
            text(result(), &to_bytes(Err::<u8, String>("no".into()))),
            "Err(no)"
        );
        assert!(matches!(
            decode(&[2, 1], &Type(result()), &types()),
            Err(DecodeError::Decoding(message)) if message == "Invalid result variant"
        ));

        assert_eq!(text(NamedCLType::Tuple1([b(NamedCLType::U8)]), &[1]), "(1)");
        assert_eq!(
            text(
                NamedCLType::Tuple2([b(NamedCLType::U8), b(NamedCLType::U8)]),
                &[1, 2]
            ),
            "(1, 2)"
        );
        assert_eq!(
            text(
                NamedCLType::Tuple3([b(NamedCLType::U8), b(NamedCLType::U8), b(NamedCLType::U8)]),
                &[1, 2, 3]
            ),
            "(1, 2, 3)"
        );

        let map = || NamedCLType::Map {
            key: b(NamedCLType::U8),
            value: b(NamedCLType::U8)
        };
        let entries: std::collections::BTreeMap<u8, u8> = [(1, 2), (3, 4)].into();
        assert_eq!(text(map(), &to_bytes(entries)), "1:2, 3:4");
        assert_eq!(
            text(
                map(),
                &to_bytes(std::collections::BTreeMap::<u8, u8>::new())
            ),
            ""
        );
        // Keys and values of different types.
        let names: std::collections::BTreeMap<String, u8> = [("a".to_string(), 1)].into();
        assert_eq!(
            text(
                NamedCLType::Map {
                    key: b(NamedCLType::String),
                    value: b(NamedCLType::U8)
                },
                &to_bytes(names)
            ),
            "a:1"
        );
    }

    fn point(x: u8, label: &str) -> Vec<u8> {
        [to_bytes(x), to_bytes(label.to_string())].concat()
    }

    #[test]
    fn decodes_enums_by_discriminant() {
        assert_eq!(text(custom("Color"), &[1]), "Green");
        // The right enum, not the first one.
        assert_eq!(text(custom("Size"), &[1]), "Large");
        assert!(matches!(
            decode(&[7], &Type(custom("Color")), &types()),
            Err(DecodeError::Decoding(message)) if message == "Variant not found"
        ));
        assert!(matches!(
            decode(&[0], &Type(custom("Nope")), &types()),
            Err(DecodeError::UnknownType(name)) if name == "Nope"
        ));
    }

    #[test]
    fn decodes_structs_as_json() {
        let points = [to_bytes(2u32), point(1, "a"), point(2, "b")].concat();
        let line = [points.clone(), vec![1], point(9, "start")].concat();
        let decoded = text(custom("Line"), &line);
        assert!(decoded.contains('\n'), "pretty-printed: {decoded}");
        // Nested structs and lists of them are objects; other values, numbers too, are strings.
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&decoded).unwrap(),
            json!({
                "points": [{ "x": "1", "label": "a" }, { "x": "2", "label": "b" }],
                "color": "Green",
                "start": { "x": "9", "label": "start" }
            })
        );

        let list = text(NamedCLType::List(b(custom("Point"))), &points);
        // The members keep the order of the struct, they are not sorted.
        assert_eq!(
            list,
            r#"[
  {
    "x": "1",
    "label": "a"
  },
  {
    "x": "2",
    "label": "b"
  }
]"#
        );
    }

    #[test]
    fn decodes_events() {
        let event = |name: &str| {
            [
                to_bytes(name.to_string()),
                to_bytes(U256::from(5)),
                to_bytes(7u8)
            ]
            .concat()
        };
        assert_eq!(
            decode_event(&event("event_Transfer"), &types()).unwrap(),
            "'Transfer':\n  'amount': 5\n  'memo': 7\n"
        );
        assert!(matches!(
            decode_event(&event("event_Missing"), &types()),
            Err(DecodeError::Value(Error::InvalidEventType(name))) if name == "Missing"
        ));
        // Bytes that do not start with a name.
        assert!(matches!(
            decode_event(&[1], &types()),
            Err(DecodeError::Value(Error::InvalidEventType(name))) if name == "Unknown"
        ));
    }
}
