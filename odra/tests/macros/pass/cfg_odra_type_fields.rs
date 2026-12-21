//! `#[cfg]` on a named field of an Odra type applies to its serialization and its schema: with
//! the cfg off, the field is neither written nor read, and the type still builds. With the cfg on,
//! the bytes are the same as without any cfg. `cfg(false)` is never set, `cfg(true)` always is.
#![deny(warnings)]

use odra::casper_types::bytesrepr::{FromBytes, ToBytes};
use odra::schema::SchemaCustomTypes;

/// Exists only with the cfg on, like the fields of that type.
#[cfg(false)]
#[odra::odra_type]
pub struct Hidden {
    value: u32
}

#[odra::odra_type]
pub struct Point {
    #[cfg(false)]
    hidden: Hidden,
    x: u32,
    #[cfg(true)]
    y: u32
}

#[odra::odra_type]
pub enum Shape {
    Dot,
    Line {
        #[cfg(false)]
        hidden: Hidden,
        from: Point,
        #[cfg(true)]
        to: Point
    }
}

/// The same layout as [Point] with no cfg at all.
#[odra::odra_type]
pub struct PlainPoint {
    x: u32,
    y: u32
}

fn main() {
    let point = Point { x: 1, y: 2 };
    let bytes = point.to_bytes().unwrap();
    assert_eq!(bytes, PlainPoint { x: 1, y: 2 }.to_bytes().unwrap());
    assert_eq!(bytes.len(), point.serialized_length());
    assert_eq!(Point::from_bytes(&bytes).unwrap(), (point.clone(), &[][..]));

    let line = Shape::Line {
        from: point.clone(),
        to: Point { x: 3, y: 4 }
    };
    let bytes = line.to_bytes().unwrap();
    assert_eq!(bytes.len(), line.serialized_length());
    assert_eq!(bytes.len(), 1 + 8 + 8);
    assert_eq!(Shape::from_bytes(&bytes).unwrap(), (line, &[][..]));

    let types = format!("{:?}", <Point as SchemaCustomTypes>::schema_types());
    assert!(types.contains("\"x\"") && types.contains("\"y\""), "{types}");
    assert!(!types.contains("hidden"), "{types}");
    let types = format!("{:?}", <Shape as SchemaCustomTypes>::schema_types());
    assert!(types.contains("\"from\"") && types.contains("\"to\""), "{types}");
    assert!(!types.contains("hidden"), "{types}");
}
