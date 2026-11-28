use gloo_utils::format::JsValueSerdeExt;
use std::{ops::Deref, str::FromStr};
use wasm_bindgen::prelude::*;

macro_rules! impl_big_int {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize)]
        #[wasm_bindgen(inspectable)]
        pub struct $name(casper_types::$name);

        #[wasm_bindgen]
        impl $name {
            #[wasm_bindgen(constructor)]
            pub fn from_dec_str(value: &str) -> Result<Self, JsError> {
                Ok($name(
                    casper_types::$name::from_dec_str(value)
                        .map_err(|e| JsError::new(&format!("{:?}", e)))?
                ))
            }

            #[wasm_bindgen(js_name = "fromNumber")]
            pub fn from_u32(value: u32) -> Self {
                $name(casper_types::$name::from(value))
            }

            #[wasm_bindgen(js_name = "fromHtmlInput")]
            pub fn from_input(input: web_sys::HtmlInputElement) -> Result<Self, JsError> {
                let value = input.value();
                Self::from_dec_str(value.trim())
            }

            #[wasm_bindgen(js_name = "fromBigInt")]
            pub fn from_js_big_int(value: &js_sys::BigInt) -> Result<Self, JsError> {
                let v = value
                    .to_string(10)
                    .map(|s| s.as_string())
                    .unwrap_or_default()
                    .unwrap_or_default();
                Self::from_dec_str(&v)
            }

            #[wasm_bindgen(js_name = "toString")]
            pub fn to_string_js_alias(&self) -> String {
                self.0.to_string()
            }

            #[wasm_bindgen(js_name = "toJson")]
            pub fn to_json(&self) -> JsValue {
                JsValue::from_serde(self).unwrap_or(JsValue::null())
            }

            #[wasm_bindgen(js_name = "formatter")]
            pub fn formatter(&self, decimals: usize) -> crate::utils::BalanceFormatter {
                crate::utils::BalanceFormatter::new(self, decimals)
            }

            #[wasm_bindgen(js_name = "mul")]
            pub fn mul(&self, other: &Self) -> Self {
                Self(self.0 * other.0)
            }

            #[wasm_bindgen(js_name = "mulBigInt")]
            pub fn mul_bigint(&self, other: &js_sys::BigInt) -> Result<Self, JsError> {
                let other = Self::from_js_big_int(other)?;
                Ok(Self(self.0 * other.0))
            }

            #[wasm_bindgen(js_name = "div")]
            pub fn div(&self, other: &Self) -> Self {
                Self(self.0 / other.0)
            }

            #[wasm_bindgen(js_name = "divBigInt")]
            pub fn div_bigint(&self, other: &js_sys::BigInt) -> Result<Self, JsError> {
                let other = Self::from_js_big_int(other)?;
                Ok(Self(self.0 / other.0))
            }

            #[wasm_bindgen(js_name = "add")]
            pub fn add(&self, other: &Self) -> Self {
                Self(self.0 + other.0)
            }

            #[wasm_bindgen(js_name = "addBigInt")]
            pub fn add_bigint(&self, other: &js_sys::BigInt) -> Result<Self, JsError> {
                let other = Self::from_js_big_int(other)?;
                Ok(Self(self.0 + other.0))
            }

            #[wasm_bindgen(js_name = "sub")]
            pub fn sub(&self, other: &Self) -> Self {
                Self(self.0 - other.0)
            }

            #[wasm_bindgen(js_name = "subBigInt")]
            pub fn sub_bigint(&self, other: &js_sys::BigInt) -> Result<Self, JsError> {
                let other = Self::from_js_big_int(other)?;
                Ok(Self(self.0 - other.0))
            }

            #[wasm_bindgen(js_name = "checkedMul")]
            pub fn checked_mul(&self, other: &Self) -> Option<Self> {
                self.0.checked_mul(other.0).map(Self)
            }

            #[wasm_bindgen(js_name = "checkedAdd")]
            pub fn checked_add(&self, other: &Self) -> Option<Self> {
                self.0.checked_add(other.0).map(Self)
            }

            #[wasm_bindgen(js_name = "checkedSub")]
            pub fn checked_sub(&self, other: &Self) -> Option<Self> {
                self.0.checked_sub(other.0).map(Self)
            }

            #[wasm_bindgen(js_name = "checkedDiv")]
            pub fn checked_div(&self, other: &Self) -> Option<Self> {
                self.0.checked_div(other.0).map(Self)
            }

            #[wasm_bindgen(js_name = "checkedRem")]
            pub fn checked_rem(&self, other: &Self) -> Option<Self> {
                self.0.checked_rem(other.0).map(Self)
            }

            #[wasm_bindgen(js_name = "checkedPow")]
            pub fn checked_pow(&self, exp: u32) -> Option<Self> {
                self.0.checked_pow(*Self::from_u32(exp)).map(Self)
            }

            #[wasm_bindgen(js_name = "toBigInt")]
            pub fn to_big_int(&self) -> js_sys::BigInt {
                js_sys::BigInt::from_str(&self.0.to_string())
                    .expect("decimal string must be valid BigInt")
            }

            #[wasm_bindgen(js_name = "lt")]
            pub fn lt(&self, other: &Self) -> bool {
                self.0 < other.0
            }

            #[wasm_bindgen(js_name = "le")]
            pub fn le(&self, other: &Self) -> bool {
                self.0 <= other.0
            }

            #[wasm_bindgen(js_name = "gt")]
            pub fn gt(&self, other: &Self) -> bool {
                self.0 > other.0
            }

            #[wasm_bindgen(js_name = "ge")]
            pub fn ge(&self, other: &Self) -> bool {
                self.0 >= other.0
            }

            #[wasm_bindgen(getter)]
            pub fn value(&self) -> String {
                self.to_string()
            }

            #[wasm_bindgen(js_name = "MAX")]
            pub fn max_value() -> Self {
                Self(casper_types::$name::MAX)
            }

            #[wasm_bindgen(js_name = "zero")]
            pub fn zero() -> Self {
                Self(casper_types::$name::zero())
            }
        }

        impl Deref for $name {
            type Target = casper_types::$name;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl From<$name> for casper_types::$name {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl From<casper_types::$name> for $name {
            fn from(value: casper_types::$name) -> Self {
                $name(value)
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                $name::from_dec_str(&value).unwrap_or_else(|_| $name(casper_types::$name::zero()))
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                $name::from_dec_str(value).unwrap_or_else(|_| $name(casper_types::$name::zero()))
            }
        }

        impl Default for $name {
            fn default() -> Self {
                $name(casper_types::$name::zero())
            }
        }

        impl core::fmt::Display for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                write!(f, "{:?}", self.0)
            }
        }
    };
}

impl_big_int!(U128);
impl_big_int!(U256);
impl_big_int!(U512);

#[wasm_bindgen]
pub struct OverflowingResultU128 {
    #[wasm_bindgen(readonly)]
    pub result: U128,
    #[wasm_bindgen(readonly)]
    pub overflow: bool
}

#[wasm_bindgen]
pub struct OverflowingResultU256 {
    #[wasm_bindgen(readonly)]
    pub result: U256,
    #[wasm_bindgen(readonly)]
    pub overflow: bool
}

#[wasm_bindgen]
pub struct OverflowingResultU512 {
    #[wasm_bindgen(readonly)]
    pub result: U512,
    #[wasm_bindgen(readonly)]
    pub overflow: bool
}

#[wasm_bindgen]
impl U128 {
    #[wasm_bindgen(js_name = "overflowingMul")]
    pub fn overflowing_mul(&self, other: &Self) -> OverflowingResultU128 {
        let (res, overflow) = self.0.overflowing_mul(other.0);
        OverflowingResultU128 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "overflowingAdd")]
    pub fn overflowing_add(&self, other: &Self) -> OverflowingResultU128 {
        let (res, overflow) = self.0.overflowing_add(other.0);
        OverflowingResultU128 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "overflowingSub")]
    pub fn overflowing_sub(&self, other: &Self) -> OverflowingResultU128 {
        let (res, overflow) = self.0.overflowing_sub(other.0);
        OverflowingResultU128 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "overflowingPow")]
    pub fn overflowing_pow(&self, exp: u32) -> OverflowingResultU128 {
        let (res, overflow) = self.0.overflowing_pow(*Self::from_u32(exp));
        OverflowingResultU128 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "fromU512")]
    pub fn from_u512(value: U512) -> Result<Self, JsError> {
        let max_u128 = (casper_types::U512::one() << 128) - 1;
        if value.0 > max_u128 {
            return Err(JsError::new("Value exceeds U128 maximum"));
        }
        let src = value.0 .0;
        let mut words = [0u64; 2];
        words.copy_from_slice(&src[0..2]);
        Ok(casper_types::U128(words).into())
    }

    #[wasm_bindgen(js_name = "toU512")]
    pub fn to_u512(&self) -> U512 {
        let mut bytes = [0u8; 16];
        self.to_little_endian(&mut bytes);
        casper_types::U512::from_little_endian(&bytes).into()
    }

    #[wasm_bindgen(js_name = "fromU256")]
    pub fn from_u256(value: U256) -> Result<Self, JsError> {
        let max_u128 = (casper_types::U256::one() << 128) - 1;
        if value.0 > max_u128 {
            return Err(JsError::new("Value exceeds U128 maximum"));
        }
        let src = value.0 .0;
        let mut words = [0u64; 2];
        words.copy_from_slice(&src[0..2]);
        Ok(casper_types::U128(words).into())
    }

    #[wasm_bindgen(js_name = "toU256")]
    pub fn to_u256(&self) -> U256 {
        let mut bytes = [0u8; 16];
        self.to_little_endian(&mut bytes);
        casper_types::U256::from_little_endian(&bytes).into()
    }
}

#[wasm_bindgen]
impl U256 {
    #[wasm_bindgen(js_name = "overflowingMul")]
    pub fn overflowing_mul(&self, other: &Self) -> OverflowingResultU256 {
        let (res, overflow) = self.0.overflowing_mul(other.0);
        OverflowingResultU256 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "overflowingAdd")]
    pub fn overflowing_add(&self, other: &Self) -> OverflowingResultU256 {
        let (res, overflow) = self.0.overflowing_add(other.0);
        OverflowingResultU256 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "overflowingSub")]
    pub fn overflowing_sub(&self, other: &Self) -> OverflowingResultU256 {
        let (res, overflow) = self.0.overflowing_sub(other.0);
        OverflowingResultU256 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "overflowingPow")]
    pub fn overflowing_pow(&self, exp: u32) -> OverflowingResultU256 {
        let (res, overflow) = self.0.overflowing_pow(*Self::from_u32(exp));
        OverflowingResultU256 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "fromU512")]
    pub fn from_u512(value: U512) -> Result<Self, JsError> {
        let max_u256 = (casper_types::U512::one() << 256) - 1;
        if value.0 > max_u256 {
            return Err(JsError::new("Value exceeds U256 maximum"));
        }
        let src = value.0 .0;
        let mut words = [0u64; 4];
        words.copy_from_slice(&src[0..4]);
        Ok(U256(casper_types::U256(words)))
    }

    #[wasm_bindgen(js_name = "toU512")]
    pub fn to_u512(&self) -> U512 {
        let mut bytes = [0u8; 32];
        self.to_little_endian(&mut bytes);
        casper_types::U512::from_little_endian(&bytes).into()
    }
}

#[wasm_bindgen]
impl U512 {
    #[wasm_bindgen(js_name = "overflowingMul")]
    pub fn overflowing_mul(&self, other: &Self) -> OverflowingResultU512 {
        let (res, overflow) = self.0.overflowing_mul(other.0);
        OverflowingResultU512 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "overflowingAdd")]
    pub fn overflowing_add(&self, other: &Self) -> OverflowingResultU512 {
        let (res, overflow) = self.0.overflowing_add(other.0);
        OverflowingResultU512 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "overflowingSub")]
    pub fn overflowing_sub(&self, other: &Self) -> OverflowingResultU512 {
        let (res, overflow) = self.0.overflowing_sub(other.0);
        OverflowingResultU512 {
            result: Self(res),
            overflow
        }
    }

    #[wasm_bindgen(js_name = "overflowingPow")]
    pub fn overflowing_pow(&self, exp: u32) -> OverflowingResultU512 {
        let (res, overflow) = self.0.overflowing_pow(*Self::from_u32(exp));
        OverflowingResultU512 {
            result: Self(res),
            overflow
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u256(v: u64) -> U256 {
        U256::from(casper_types::U256::from(v))
    }

    #[test]
    fn arithmetic() {
        assert_eq!(*U256::from_u32(5), casper_types::U256::from(5));
        assert_eq!(*u256(6).mul(&u256(7)), casper_types::U256::from(42));
        assert_eq!(*u256(42).div(&u256(6)), casper_types::U256::from(7));
        assert_eq!(*u256(2).add(&u256(3)), casper_types::U256::from(5));
        assert_eq!(*u256(5).sub(&u256(3)), casper_types::U256::from(2));
        // Plain sub panics on underflow, it does not saturate.
        assert!(std::panic::catch_unwind(|| u256(3).sub(&u256(5))).is_err());
    }

    #[test]
    fn checked_arithmetic() {
        let max = U256::max_value();
        assert!(max.checked_mul(&u256(2)).is_none());
        assert!(max.checked_add(&u256(1)).is_none());
        assert!(u256(0).checked_sub(&u256(1)).is_none());
        assert!(u256(7).checked_div(&u256(0)).is_none());
        assert_eq!(
            *u256(7).checked_rem(&u256(3)).unwrap(),
            casper_types::U256::from(1)
        );
        assert_eq!(
            *u256(2).checked_pow(3).unwrap(),
            casper_types::U256::from(8)
        );
    }

    #[test]
    fn comparisons() {
        let (one, two) = (u256(1), u256(2));
        assert!(one.lt(&two) && !two.lt(&one) && !one.lt(&one));
        assert!(one.le(&two) && one.le(&one) && !two.le(&one));
        assert!(two.gt(&one) && !one.gt(&two) && !one.gt(&one));
        assert!(two.ge(&one) && one.ge(&one) && !one.ge(&two));
    }

    #[test]
    fn constants_and_strings() {
        assert_eq!(*U256::max_value(), casper_types::U256::MAX);
        assert_eq!(*U512::zero(), casper_types::U512::zero());
        assert_eq!(*U128::from("12"), casper_types::U128::from(12));
        assert_eq!(
            *U128::from(String::from("34")),
            casper_types::U128::from(34)
        );
        assert_eq!(u256(255).to_string(), "255");
        assert_eq!(u256(255).value(), "255");
        assert_eq!(u256(255).to_string_js_alias(), "255");
    }

    #[test]
    fn conversions_between_widths() {
        let max_u128 = casper_types::U128::MAX;
        let as_u512 = U512::from(casper_types::U512::from(max_u128.as_u128()));
        assert_eq!(*U128::from_u512(as_u512).unwrap(), max_u128);
        let two_words = (casper_types::U512::one() << 64) + 5;
        assert_eq!(
            *U128::from_u512(U512::from(two_words)).unwrap(),
            (casper_types::U128::one() << 64) + 5
        );
        let as_u256 = U256::from(casper_types::U256::from(max_u128.as_u128()));
        assert_eq!(*U128::from_u256(as_u256).unwrap(), max_u128);
        let max_u256 = casper_types::U256::MAX;
        let mut bytes = [0u8; 32];
        max_u256.to_little_endian(&mut bytes);
        let wide = U512::from(casper_types::U512::from_little_endian(&bytes));
        assert_eq!(*U256::from_u512(wide).unwrap(), max_u256);

        let small = U128::from(casper_types::U128::from(1));
        assert_eq!(*small.to_u256(), casper_types::U256::from(1));
        assert_eq!(*small.to_u512(), casper_types::U512::from(1));
        assert_eq!(
            *U256::from(max_u256).to_u512(),
            casper_types::U512::from_little_endian(&bytes)
        );
    }

    #[test]
    fn overflowing_arithmetic() {
        let added = U128::max_value().overflowing_add(&U128::from_u32(1));
        assert!(added.overflow);
        assert_eq!(*added.result, casper_types::U128::zero());
        let subtracted = U512::zero().overflowing_sub(&U512::from_u32(1));
        assert!(subtracted.overflow);
        assert_eq!(*subtracted.result, casper_types::U512::MAX);
        let not_overflowing = U512::from_u32(3).overflowing_sub(&U512::from_u32(1));
        assert!(!not_overflowing.overflow);
        assert_eq!(*not_overflowing.result, casper_types::U512::from(2));
    }

    #[test]
    fn overflowing_arithmetic_of_u256() {
        let max = U256::max_value();
        let two = U256::from_u32(2);
        let mul = max.overflowing_mul(&two);
        assert!(mul.overflow);
        assert_eq!(*mul.result, casper_types::U256::MAX - 1);
        let small = two.overflowing_mul(&two);
        assert!(!small.overflow);
        assert_eq!(*small.result, casper_types::U256::from(4));
        let add = max.overflowing_add(&two);
        assert!(add.overflow);
        assert_eq!(*add.result, casper_types::U256::one());
        let sub = U256::zero().overflowing_sub(&two);
        assert!(sub.overflow);
        assert_eq!(*sub.result, casper_types::U256::MAX - 1);
        let pow = two.overflowing_pow(256);
        assert!(pow.overflow);
        let pow = two.overflowing_pow(3);
        assert!(!pow.overflow);
        assert_eq!(*pow.result, casper_types::U256::from(8));
    }
}
