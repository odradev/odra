use std::{fs, path::Path};

use casper_types::Transaction;
use serde_json::Value;

use crate::Error;

/// Reads a transaction file and checks its hash and every signature in it. A transaction
/// without approvals yet is accepted.
pub fn read_transaction(path: &Path) -> Result<Transaction, Error> {
    let json = fs::read_to_string(path).map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source
    })?;
    let not_a_transaction = |error: serde_json::Error| Error::NotATransaction {
        path: path.to_path_buf(),
        reason: error.to_string()
    };
    let mut value: Value = serde_json::from_str(&json).map_err(not_a_transaction)?;
    without_parsed(&mut value);
    let transaction: Transaction = serde_json::from_value(value).map_err(not_a_transaction)?;
    crate::signature::verify_transaction(&transaction)?;
    Ok(transaction)
}

/// Drops the `parsed` field of every `CLValue` (an object with `cl_type` and `bytes`) in `value`.
///
/// casper-types writes `parsed`, a readable copy of `bytes`, only when its `json-schema` feature
/// is on, and without that feature it refuses a `CLValue` that has one. Whether the feature is on
/// depends on the other crates in a build (odra-cli has it through casper-client, cargo-odra does
/// not), so transactions are written without `parsed` and read with or without it. The field
/// is not part of the hash.
pub(crate) fn without_parsed(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if map.contains_key("cl_type") && map.contains_key("bytes") {
                map.remove("parsed");
            }
            map.values_mut().for_each(without_parsed);
        }
        Value::Array(items) => items.iter_mut().for_each(without_parsed),
        _ => {}
    }
}

/// Writes the transaction as pretty-printed JSON. The file is written next to its final place
/// and renamed, so a reader never sees half of it.
pub fn write_transaction(path: &Path, transaction: &Transaction) -> Result<(), Error> {
    let not_a_transaction = |error: serde_json::Error| Error::NotATransaction {
        path: path.to_path_buf(),
        reason: error.to_string()
    };
    let mut value = serde_json::to_value(transaction).map_err(not_a_transaction)?;
    without_parsed(&mut value);
    let json = serde_json::to_string_pretty(&value).map_err(not_a_transaction)?;
    let io = |source| Error::Io {
        path: path.to_path_buf(),
        source
    };
    let temp = path.with_extension("tmp");
    fs::write(&temp, json).map_err(io)?;
    fs::rename(&temp, path).map_err(io)
}
