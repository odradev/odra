use std::collections::BTreeMap;

use gloo_utils::format::JsValueSerdeExt;
use serde::Serialize;
use wasm_bindgen::{JsError, JsValue};

use crate::types::*;

pub trait IntoWasmValue<T> {
    fn to_wasm_value(self) -> T;
}

impl IntoWasmValue<PublicKey> for casper_types::PublicKey {
    fn to_wasm_value(self) -> PublicKey {
        PublicKey::from(self)
    }
}

impl IntoWasmValue<URef> for casper_types::URef {
    fn to_wasm_value(self) -> URef {
        URef::from(self)
    }
}

impl IntoWasmValue<Address> for odra_core::prelude::Address {
    fn to_wasm_value(self) -> Address {
        Address::from(self)
    }
}

impl IntoWasmValue<Bytes> for Vec<u8> {
    fn to_wasm_value(self) -> Bytes {
        Bytes::from(self)
    }
}

impl IntoWasmValue<U512> for casper_types::U512 {
    fn to_wasm_value(self) -> U512 {
        U512::from(self)
    }
}

impl IntoWasmValue<U256> for casper_types::U256 {
    fn to_wasm_value(self) -> U256 {
        U256::from(self)
    }
}
impl IntoWasmValue<U128> for casper_types::U128 {
    fn to_wasm_value(self) -> U128 {
        U128::from(self)
    }
}

impl IntoWasmValue<u8> for u8 {
    fn to_wasm_value(self) -> u8 {
        self
    }
}

impl IntoWasmValue<u32> for u32 {
    fn to_wasm_value(self) -> u32 {
        self
    }
}

impl IntoWasmValue<u64> for u64 {
    fn to_wasm_value(self) -> u64 {
        self
    }
}

impl IntoWasmValue<i32> for i32 {
    fn to_wasm_value(self) -> i32 {
        self
    }
}

impl IntoWasmValue<i64> for i64 {
    fn to_wasm_value(self) -> i64 {
        self
    }
}

impl IntoWasmValue<String> for String {
    fn to_wasm_value(self) -> String {
        self
    }
}

impl IntoWasmValue<bool> for bool {
    fn to_wasm_value(self) -> bool {
        self
    }
}

impl IntoWasmValue<()> for () {
    fn to_wasm_value(self) {}
}

impl<T, U> IntoWasmValue<Vec<U>> for Vec<T>
where
    T: IntoWasmValue<U>
{
    fn to_wasm_value(self) -> Vec<U> {
        self.into_iter().map(IntoWasmValue::to_wasm_value).collect()
    }
}

impl<T, U> IntoWasmValue<Option<U>> for Option<T>
where
    T: IntoWasmValue<U>
{
    fn to_wasm_value(self) -> Option<U> {
        self.map(IntoWasmValue::to_wasm_value)
    }
}

impl<T: Serialize> IntoWasmValue<JsValue> for Option<T> {
    fn to_wasm_value(self) -> JsValue {
        JsValue::from_serde(&self).unwrap()
    }
}

impl<T: Serialize, U: Serialize> IntoWasmValue<JsValue> for BTreeMap<T, U> {
    fn to_wasm_value(self) -> JsValue {
        JsValue::from_serde(&self).unwrap()
    }
}

impl<T: Serialize> IntoWasmValue<JsValue> for (T,) {
    fn to_wasm_value(self) -> JsValue {
        JsValue::from_serde(&self).unwrap()
    }
}

impl<T: Serialize, U: Serialize> IntoWasmValue<JsValue> for (T, U) {
    fn to_wasm_value(self) -> JsValue {
        JsValue::from_serde(&self).unwrap()
    }
}

impl<T: Serialize, U: Serialize, V: Serialize> IntoWasmValue<JsValue> for (T, U, V) {
    fn to_wasm_value(self) -> JsValue {
        JsValue::from_serde(&self).unwrap()
    }
}

impl<T: Serialize, U: Serialize> IntoWasmValue<JsValue> for Result<T, U> {
    fn to_wasm_value(self) -> JsValue {
        JsValue::from_serde(&self).unwrap()
    }
}

pub trait IntoOdraValue<T> {
    fn into_odra_value(self) -> Result<T, JsError>;
}

impl IntoOdraValue<casper_types::PublicKey> for PublicKey {
    fn into_odra_value(self) -> Result<casper_types::PublicKey, JsError> {
        Ok(self.into())
    }
}

impl IntoOdraValue<casper_types::PublicKey> for &PublicKey {
    fn into_odra_value(self) -> Result<casper_types::PublicKey, JsError> {
        Ok(self.clone().into())
    }
}

impl IntoOdraValue<casper_types::URef> for URef {
    fn into_odra_value(self) -> Result<casper_types::URef, JsError> {
        Ok(self.into())
    }
}

impl IntoOdraValue<casper_types::URef> for &URef {
    fn into_odra_value(self) -> Result<casper_types::URef, JsError> {
        Ok(self.clone().into())
    }
}

impl IntoOdraValue<odra_core::prelude::Address> for Address {
    fn into_odra_value(self) -> Result<odra_core::prelude::Address, JsError> {
        Ok(self.into())
    }
}

impl IntoOdraValue<Vec<u8>> for Bytes {
    fn into_odra_value(self) -> Result<Vec<u8>, JsError> {
        Ok(self.into())
    }
}

impl IntoOdraValue<casper_types::U512> for U512 {
    fn into_odra_value(self) -> Result<casper_types::U512, JsError> {
        Ok(casper_types::U512::from(self))
    }
}

impl IntoOdraValue<casper_types::U256> for U256 {
    fn into_odra_value(self) -> Result<casper_types::U256, JsError> {
        Ok(casper_types::U256::from(self))
    }
}

impl IntoOdraValue<casper_types::U128> for U128 {
    fn into_odra_value(self) -> Result<casper_types::U128, JsError> {
        Ok(casper_types::U128::from(self))
    }
}

impl IntoOdraValue<u8> for u8 {
    fn into_odra_value(self) -> Result<u8, JsError> {
        Ok(self)
    }
}

impl IntoOdraValue<u32> for u32 {
    fn into_odra_value(self) -> Result<u32, JsError> {
        Ok(self)
    }
}

impl IntoOdraValue<u64> for u64 {
    fn into_odra_value(self) -> Result<u64, JsError> {
        Ok(self)
    }
}

impl IntoOdraValue<i32> for i32 {
    fn into_odra_value(self) -> Result<i32, JsError> {
        Ok(self)
    }
}

impl IntoOdraValue<i64> for i64 {
    fn into_odra_value(self) -> Result<i64, JsError> {
        Ok(self)
    }
}

impl IntoOdraValue<String> for String {
    fn into_odra_value(self) -> Result<String, JsError> {
        Ok(self)
    }
}

impl IntoOdraValue<bool> for bool {
    fn into_odra_value(self) -> Result<bool, JsError> {
        Ok(self)
    }
}

impl IntoOdraValue<()> for () {
    fn into_odra_value(self) -> Result<(), JsError> {
        Ok(())
    }
}

impl<T: IntoOdraValue<U>, U> IntoOdraValue<Option<U>> for Option<T> {
    fn into_odra_value(self) -> Result<Option<U>, JsError> {
        match self {
            Some(value) => Ok(Some(value.into_odra_value()?)),
            None => Ok(None)
        }
    }
}

impl<T: IntoOdraValue<U>, U> IntoOdraValue<Vec<U>> for Vec<T> {
    fn into_odra_value(self) -> Result<Vec<U>, JsError> {
        self.into_iter()
            .map(|item| item.into_odra_value())
            .collect::<Result<_, _>>()
    }
}

impl<T: for<'de> serde::Deserialize<'de> + Serialize> IntoOdraValue<T> for JsValue {
    fn into_odra_value(self) -> Result<T, JsError> {
        self.into_serde()
            .map_err(|err| JsError::new(&format!("{:?}", err)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_keep_order() {
        let values = vec![casper_types::U512::from(1), casper_types::U512::from(2)];
        let wasm: Vec<U512> = values.clone().to_wasm_value();
        assert_eq!(wasm.iter().map(|v| **v).collect::<Vec<_>>(), values);
        let back: Vec<casper_types::U512> = wasm.into_odra_value().unwrap();
        assert_eq!(back, values);
    }

    #[test]
    fn options_keep_the_value() {
        let some: Option<casper_types::U512> = Some(U512::from_u32(7)).into_odra_value().unwrap();
        assert_eq!(some, Some(casper_types::U512::from(7)));
        let none: Option<casper_types::U512> = None::<U512>.into_odra_value().unwrap();
        assert_eq!(none, None);
        let wasm: Option<U512> = Some(casper_types::U512::from(8)).to_wasm_value();
        assert_eq!(wasm.map(|v| *v), Some(casper_types::U512::from(8)));
    }

    #[test]
    fn keys_and_bytes_into_odra() {
        let key = casper_types::PublicKey::from(
            &casper_types::SecretKey::ed25519_from_bytes([1u8; 32]).unwrap()
        );
        let wasm_key = PublicKey::from(key.clone());
        let by_ref: casper_types::PublicKey = (&wasm_key).into_odra_value().unwrap();
        assert_eq!(by_ref, key);
        let by_value: casper_types::PublicKey = wasm_key.into_odra_value().unwrap();
        assert_eq!(by_value, key);
        let bytes: Vec<u8> = Bytes::from(vec![1, 2]).into_odra_value().unwrap();
        assert_eq!(bytes, vec![1, 2]);
    }

    #[test]
    fn big_ints_both_ways() {
        let u256: casper_types::U256 = U256::from_u32(9).into_odra_value().unwrap();
        assert_eq!(u256, casper_types::U256::from(9));
        let u128: casper_types::U128 = U128::from_u32(8).into_odra_value().unwrap();
        assert_eq!(u128, casper_types::U128::from(8));
        let wasm: U128 = casper_types::U128::from(7).to_wasm_value();
        assert_eq!(*wasm, casper_types::U128::from(7));
        let wasm: U256 = casper_types::U256::from(6).to_wasm_value();
        assert_eq!(*wasm, casper_types::U256::from(6));
        let wasm: U512 = casper_types::U512::from(5).to_wasm_value();
        assert_eq!(*wasm, casper_types::U512::from(5));
    }
}
