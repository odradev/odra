//! Decoding an enum: a one-byte tag (#846), then the fields of the variant (#850).
#![cfg(feature = "codec")]

use casper_contract_schema::{NamedCLType, Type};
use casper_types::bytesrepr::ToBytes;
use odra_schema::codec::{decode, CustomTypeSet, DecodeError};
use odra_schema::{
    custom_enum, custom_struct, enum_custom_type_variant, enum_typed_variant, enum_variant,
    struct_member
};
use serde_json::{json, Value};

fn types() -> CustomTypeSet {
    [
        custom_struct(
            "Point",
            vec![struct_member::<u8>("x"), struct_member::<u8>("y")]
        ),
        custom_struct("Shape::Dot", vec![struct_member::<u32>("size")]),
        // As `#[odra::odra_type]` describes an enum with data: the position is the discriminant.
        custom_enum(
            "Shape",
            vec![
                enum_variant("Square", 0),
                enum_typed_variant::<u32>("Circle", 1),
                enum_custom_type_variant("Dot", 2, "Shape::Dot"),
                enum_typed_variant::<(u8, String)>("Pair", 3),
            ]
        ),
        custom_enum(
            "Color",
            vec![enum_variant("Red", 1), enum_variant("Blue", 255)]
        ),
        custom_enum("Big", vec![enum_variant("A", 0), enum_variant("B", 300)]),
        custom_struct(
            "Drawing",
            vec![
                casper_contract_schema::StructMember {
                    name: "shape".to_string(),
                    description: None,
                    ty: NamedCLType::Custom("Shape".into()).into()
                },
                struct_member::<u8>("layer"),
            ]
        )
    ]
    .into_iter()
    .collect()
}

fn custom(name: &str) -> Type {
    Type(NamedCLType::Custom(name.into()))
}

/// Decodes `bytes` followed by a marker byte and checks the marker is all that remains.
fn decode_all(name: &str, bytes: &[u8]) -> String {
    let types = types();
    let input = [bytes, &[0xee]].concat();
    let (text, rest) = decode(&input, &custom(name), &types).unwrap();
    assert_eq!(rest, [0xee], "{text}");
    text
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn a_unit_variant_is_its_name() {
    assert_eq!(decode_all("Shape", &[0]), "Square");
    assert_eq!(decode_all("Color", &[1]), "Red");
    assert_eq!(decode_all("Color", &[255]), "Blue");
}

#[test]
fn the_fields_of_a_variant_are_decoded() {
    let circle = [vec![1], 7u32.to_bytes().unwrap()].concat();
    assert_eq!(
        json(&decode_all("Shape", &circle)),
        json!({ "Circle": "7" })
    );

    let dot = [vec![2], 9u32.to_bytes().unwrap()].concat();
    assert_eq!(
        json(&decode_all("Shape", &dot)),
        json!({ "Dot": { "size": "9" } })
    );

    let pair = [vec![3], (4u8, "x".to_string()).to_bytes().unwrap()].concat();
    assert_eq!(
        json(&decode_all("Shape", &pair)),
        json!({ "Pair": "(4, x)" })
    );
}

#[test]
fn the_members_after_a_variant_with_data_are_aligned() {
    let drawing = [vec![1], 7u32.to_bytes().unwrap(), vec![5]].concat();
    assert_eq!(
        json(&decode_all("Drawing", &drawing)),
        json!({ "shape": { "Circle": "7" }, "layer": "5" })
    );

    let list = [
        2u32.to_bytes().unwrap(),
        vec![1],
        7u32.to_bytes().unwrap(),
        vec![0]
    ]
    .concat();
    let types = types();
    let (text, rest) = decode(
        &list,
        &Type(NamedCLType::List(Box::new(NamedCLType::Custom(
            "Shape".into()
        )))),
        &types
    )
    .unwrap();
    assert!(rest.is_empty());
    assert_eq!(json(&text), json!([{ "Circle": "7" }, "Square"]));
}

#[test]
fn missing_variant_fields_are_an_error() {
    assert!(decode(&[1, 7, 0], &custom("Shape"), &types()).is_err());
}

#[test]
fn a_discriminant_over_255_is_rejected() {
    // The tag is one byte, so `B = 300` can never be on the wire: the schema is refused rather than
    // `B` reported as missing, or another variant matched by the low byte (300 as u8 is 44).
    for bytes in [&[0][..], &[44]] {
        assert!(
            matches!(
                decode(bytes, &custom("Big"), &types()),
                Err(DecodeError::Decoding(message))
                    if message == "Enum `Big`: the discriminant 300 of `B` does not fit the one-byte tag"
            ),
            "{bytes:?}"
        );
    }
}

#[test]
fn an_unknown_tag_is_an_error() {
    assert!(matches!(
        decode(&[4], &custom("Shape"), &types()),
        Err(DecodeError::Decoding(message)) if message == "Variant not found"
    ));
}
