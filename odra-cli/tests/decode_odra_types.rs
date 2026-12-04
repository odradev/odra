//! The values of `#[odra::odra_type]` enums decode with their own schema: the tag selects the
//! variant and its fields follow (#846, #850).
use odra::casper_types::bytesrepr::ToBytes;
use odra::prelude::*;
use odra::schema::casper_contract_schema::{NamedCLType, Type};
use odra::schema::SchemaCustomTypes;
use odra_schema::codec::{decode, CustomTypeSet};
use serde_json::{json, Value};

#[odra::odra_type]
pub struct Point {
    pub x: u32,
    pub y: u32
}

#[odra::odra_type]
pub enum Color {
    Red = 1,
    Green = 200
}

#[odra::odra_type]
#[repr(u8)]
pub enum Shape {
    Square = 3,
    Circle(u32) = 5,
    Dot { at: Point } = 9,
    Painted(Color, u8)
}

#[odra::odra_type]
pub struct Drawing {
    pub shape: Shape,
    pub layer: u8
}

fn types() -> CustomTypeSet {
    Drawing::schema_types().into_iter().flatten().collect()
}

/// Decodes the bytes of `value` as the custom type `name`, and checks no byte remains.
fn decode_value<T: ToBytes>(name: &str, value: T) -> String {
    let types = types();
    let bytes = value.to_bytes().unwrap();
    let (text, rest) = decode(&bytes, &Type(NamedCLType::Custom(name.into())), &types).unwrap();
    assert!(rest.is_empty(), "{text}: {rest:?} left");
    text
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn unit_enum() {
    assert_eq!(decode_value("Color", Color::Red), "Red");
    assert_eq!(decode_value("Color", Color::Green), "Green");
}

#[test]
fn enum_with_data() {
    assert_eq!(decode_value("Shape", Shape::Square), "Square");
    assert_eq!(
        json(&decode_value("Shape", Shape::Circle(7))),
        json!({ "Circle": "7" })
    );
    assert_eq!(
        json(&decode_value(
            "Shape",
            Shape::Dot {
                at: Point { x: 1, y: 2 }
            }
        )),
        json!({ "Dot": { "at": { "x": "1", "y": "2" } } })
    );
    assert_eq!(
        json(&decode_value("Shape", Shape::Painted(Color::Green, 4))),
        json!({ "Painted": "(Green, 4)" })
    );
}

#[test]
fn struct_with_an_enum_with_data() {
    let drawing = Drawing {
        shape: Shape::Circle(7),
        layer: 3
    };
    assert_eq!(
        json(&decode_value("Drawing", drawing)),
        json!({ "shape": { "Circle": "7" }, "layer": "3" })
    );
}
