//! Unsigned integer utilities.
use casper_types::{U256, U512};

use crate::arithmetic::ArithmeticsError;

/// A trait for converting a value to a U256 type.
pub trait ToU256 {
    /// Converts the value to a U256 type.
    ///
    /// # Errors
    ///
    /// Returns an [ArithmeticsError] if the conversion fails.
    fn to_u256(self) -> Result<U256, ArithmeticsError>;
}

/// Trait for converting a value to U512.
pub trait ToU512 {
    /// Converts the value to U512.
    fn to_u512(self) -> U512;
}

impl ToU256 for U512 {
    fn to_u256(self) -> Result<U256, ArithmeticsError> {
        if exceeds_u256(self) {
            return Err(ArithmeticsError::AdditionOverflow);
        }

        let src = self.0;
        let mut words = [0u64; 4];
        words.copy_from_slice(&src[0..4]);

        Ok(U256(words))
    }
}

impl ToU512 for U256 {
    fn to_u512(self) -> U512 {
        let mut bytes = [0u8; 32];
        self.to_little_endian(&mut bytes);
        U512::from_little_endian(&bytes)
    }
}

fn exceeds_u256(value: U512) -> bool {
    let max_u256 = (U512::one() << 256) - 1;
    value > max_u256
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_u512_converts_to_u256_up_to_its_max() {
        let max = (U512::one() << 256) - 1;
        assert_eq!(max.to_u256(), Ok(U256::MAX));
        assert_eq!((U512::one() << 200).to_u256(), Ok(U256::one() << 200));
        assert!((max + 1).to_u256().is_err());
    }

    #[test]
    fn a_u256_converts_to_u512() {
        assert_eq!((U256::one() << 200).to_u512(), U512::one() << 200);
        assert_eq!(U256::from(5).to_u512(), U512::from(5));
    }
}
