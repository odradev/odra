use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Error, Debug)]
pub enum Error {
    #[error("I/O error: {0}")]
    IoError(#[from] std::io::Error),
    #[error("Invalid schema path")]
    InvalidSchemaPath,
    #[error("Failed to deserialize schema JSON: {0}")]
    SchemaDeserializationError(#[from] serde_json::Error),
    #[error(
        "Enum `{enum_name}`: variant `{variant}` has discriminant {discriminant}, but a unit enum is encoded as one byte (0-255)"
    )]
    EnumDiscriminantOutOfRange {
        enum_name: String,
        variant: String,
        discriminant: u16
    }
}
