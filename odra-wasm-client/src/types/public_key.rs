use casper_types::{
    bytesrepr::{self, FromBytes, ToBytes},
    PublicKey as _PublicKey, ED25519_TAG, SECP256K1_TAG, SYSTEM_TAG
};
use gloo_utils::format::JsValueSerdeExt;
use serde::{Deserialize, Serialize};
use std::{
    fmt::{Display, Formatter, Result as FmtResult},
    ops::Deref
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
#[derive(Debug, Deserialize, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct PublicKey(_PublicKey);

impl PublicKey {
    pub fn new(public_key_hex_str: &str) -> Result<PublicKey, String> {
        let bytes = match hex::decode(public_key_hex_str) {
            Ok(bytes) => bytes,
            Err(err) => {
                return Err(format!("Failed to decode hex string: {err:?}"));
            }
        };

        // Convert the bytes to the public key
        let (public_key, _) = match _PublicKey::from_bytes(&bytes) {
            Ok(result) => result,
            Err(err) => {
                return Err(format!("Failed to parse public key bytes: {err:?}"));
            }
        };

        Ok(PublicKey(public_key))
    }

    pub fn tag(&self) -> Result<u8, String> {
        match self.0.clone() {
            _PublicKey::System => Ok(SYSTEM_TAG),
            _PublicKey::Ed25519(_) => Ok(ED25519_TAG),
            _PublicKey::Secp256k1(_) => Ok(SECP256K1_TAG),
            _ => Err("Unsupported PublicKey variant".to_string())
        }
    }
}

impl Deref for PublicKey {
    type Target = _PublicKey;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[wasm_bindgen]
impl PublicKey {
    #[wasm_bindgen(constructor)]
    pub fn new_js_alias(public_key_hex_str: &str) -> Result<PublicKey, JsError> {
        Self::new(public_key_hex_str).map_err(|err| {
            JsError::new(&format!(
                "Failed to parse PublicKey from hex string: {err:?}"
            ))
        })
    }

    #[wasm_bindgen(js_name = "fromUint8Array")]
    pub fn from_bytes_js_alias(bytes: Vec<u8>) -> Result<PublicKey, JsError> {
        Self::from_bytes(&bytes)
            .map(|(public_key, _)| public_key)
            .map_err(|err| JsError::new(&format!("Failed to parse PublicKey: {err:?}")))
    }

    #[wasm_bindgen(js_name = "toJson")]
    pub fn to_json(&self) -> Result<JsValue, JsError> {
        JsValue::from_serde(self)
            .map_err(|e| JsError::new(&format!("Failed to serialize PublicKey: {}", e)))
    }
}

impl Display for PublicKey {
    fn fmt(&self, f: &mut Formatter) -> FmtResult {
        let bytes = self
            .0
            .to_bytes()
            .expect("PublicKey serialization should never fail");
        let hex_string = hex::encode(bytes);
        write!(f, "{hex_string}")
    }
}

impl From<PublicKey> for _PublicKey {
    fn from(public_key: PublicKey) -> Self {
        public_key.0
    }
}

impl From<_PublicKey> for PublicKey {
    fn from(public_key: _PublicKey) -> Self {
        PublicKey(public_key)
    }
}

impl ToBytes for PublicKey {
    fn to_bytes(&self) -> Result<Vec<u8>, bytesrepr::Error> {
        self.0.to_bytes()
    }

    fn serialized_length(&self) -> usize {
        self.0.serialized_length()
    }

    fn write_bytes(&self, bytes: &mut Vec<u8>) -> Result<(), bytesrepr::Error> {
        self.0.write_bytes(bytes)
    }
}

impl FromBytes for PublicKey {
    fn from_bytes(bytes: &[u8]) -> Result<(Self, &[u8]), bytesrepr::Error> {
        let (public_key, remainder) = _PublicKey::from_bytes(bytes)?;
        Ok((PublicKey(public_key), remainder))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use casper_types::{AsymmetricType, SecretKey};

    fn ed25519() -> _PublicKey {
        _PublicKey::from(&SecretKey::ed25519_from_bytes([1u8; 32]).unwrap())
    }

    fn secp256k1() -> _PublicKey {
        _PublicKey::from(&SecretKey::secp256k1_from_bytes([1u8; 32]).unwrap())
    }

    #[test]
    fn tags() {
        assert_eq!(PublicKey::from(ed25519()).tag(), Ok(ED25519_TAG));
        assert_eq!(PublicKey::from(secp256k1()).tag(), Ok(SECP256K1_TAG));
        assert_eq!(PublicKey::from(_PublicKey::System).tag(), Ok(SYSTEM_TAG));
    }

    #[test]
    fn hex_round_trip() {
        for key in [ed25519(), secp256k1()] {
            let hex = PublicKey::from(key.clone()).to_string();
            assert_eq!(hex, key.to_hex());
            assert_eq!(PublicKey::new(&hex).unwrap(), PublicKey::from(key));
        }
    }

    #[test]
    fn new_reports_what_failed() {
        let err = PublicKey::new("zz").unwrap_err();
        assert!(err.starts_with("Failed to decode hex string"), "{err}");
        let err = PublicKey::new("01").unwrap_err();
        assert!(err.starts_with("Failed to parse public key bytes"), "{err}");
    }

    #[test]
    fn bytes_keep_the_remainder() {
        let key = PublicKey::from(ed25519());
        let mut bytes = key.to_bytes().unwrap();
        assert_eq!(bytes.len(), key.serialized_length());
        bytes.push(9);
        let (parsed, rest) = PublicKey::from_bytes(&bytes).unwrap();
        assert_eq!(parsed, key);
        assert_eq!(rest, &[9]);
    }
}
