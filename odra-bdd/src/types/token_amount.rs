use odra::casper_types::U256;
use std::fmt::Display;
use std::marker::PhantomData;
use std::ops::Deref;
use std::str::FromStr;

#[derive(Debug, Clone, Copy)]
pub struct TokenAmount<const DECIMALS: usize> {
    amount: U256,
    precision: usize,
    _phantom: PhantomData<[(); DECIMALS]>
}

impl<const DECIMALS: usize> PartialEq for TokenAmount<DECIMALS> {
    fn eq(&self, other: &Self) -> bool {
        // If amounts are exactly equal, they are always equal
        if self.amount == other.amount {
            return true;
        }

        // Use the minimum precision between the two amounts
        let min_precision = self.precision.min(other.precision);

        if min_precision == DECIMALS {
            return self.amount == other.amount;
        }

        // Calculate the maximum difference allowed based on precision
        let max_diff = U256::from(10u64).pow(U256::from(DECIMALS - min_precision));

        let diff = if self.amount > other.amount {
            self.amount - other.amount
        } else {
            other.amount - self.amount
        };

        diff < max_diff
    }
}

impl<const DECIMALS: usize> PartialOrd for TokenAmount<DECIMALS> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        self.amount.partial_cmp(&other.amount)
    }
}

impl<const DECIMALS: usize> TokenAmount<DECIMALS> {
    pub fn new(amount: U256, precision: usize) -> Self {
        TokenAmount {
            amount,
            precision,
            _phantom: PhantomData
        }
    }

    pub fn amount(&self) -> U256 {
        self.amount
    }

    pub fn precision(&self) -> usize {
        self.precision
    }

    fn multiplier() -> U256 {
        U256::from(10u64).pow(U256::from(DECIMALS))
    }
}

impl<const DECIMALS: usize> Deref for TokenAmount<DECIMALS> {
    type Target = U256;

    fn deref(&self) -> &Self::Target {
        &self.amount
    }
}

impl<const DECIMALS: usize> Display for TokenAmount<DECIMALS> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.amount)
    }
}

impl<const DECIMALS: usize> FromStr for TokenAmount<DECIMALS> {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Check if string starts with "roughly" and extract the numeric part
        let (is_rough, s) = if let Some(stripped) = s.strip_prefix("roughly ") {
            (true, stripped.trim())
        } else {
            (false, s)
        };

        let parts: Vec<&str> = s.split('.').collect();
        match parts.len() {
            1 => {
                // No decimal point
                let amount = U256::from_dec_str(parts[0]).map_err(|e| e.to_string())?;
                Ok(TokenAmount {
                    amount: amount * Self::multiplier(),
                    // If "roughly" is present, use lower precision, otherwise use full decimal precision
                    precision: if is_rough { 0 } else { DECIMALS },
                    _phantom: PhantomData
                })
            }
            2 => {
                // Has decimal point
                let whole = U256::from_dec_str(parts[0]).map_err(|e| e.to_string())?;
                let mut decimal = parts[1].to_string();

                // Set precision to the number of decimal digits provided if "roughly" is present
                // otherwise use full decimal precision
                let precision = if is_rough {
                    decimal.len().min(DECIMALS)
                } else {
                    DECIMALS
                };

                // Pad with zeros if less than DECIMALS decimal places
                while decimal.len() < DECIMALS {
                    decimal.push('0');
                }
                // Truncate if more than DECIMALS decimal places
                decimal.truncate(DECIMALS);
                let fractional = U256::from_dec_str(&decimal).map_err(|e| e.to_string())?;

                Ok(TokenAmount {
                    amount: (whole * Self::multiplier()) + fractional,
                    precision,
                    _phantom: PhantomData
                })
            }
            _ => Err("Invalid token amount format".to_string())
        }
    }
}

impl<const DECIMALS: usize> From<U256> for TokenAmount<DECIMALS> {
    fn from(amount: U256) -> Self {
        TokenAmount {
            amount,
            precision: DECIMALS,
            _phantom: PhantomData
        }
    }
}

impl<const DECIMALS: usize> From<&U256> for TokenAmount<DECIMALS> {
    fn from(amount: &U256) -> Self {
        TokenAmount {
            amount: *amount,
            precision: DECIMALS,
            _phantom: PhantomData
        }
    }
}

/// The regex of a token amount parameter: `2`, `2.5`, `roughly 2.5`. It has no capturing group, so
/// the parameters after it in a step get their own text.
#[doc(hidden)]
pub const TOKEN_AMOUNT_REGEX: &str = r"(?:roughly\s+)?\d+(?:\.\d+)?";

/// Defines a step parameter for an amount of a token with the given number of decimals.
///
/// ```
/// odra_bdd::token_amount!(
///     /// An amount of the project's token, 18 decimals.
///     pub Tokens, "tokens", 18
/// );
/// ```
///
/// A step then reads the amount as `{tokens}`: `#[when("{account} sends {tokens} to {account}")]`
/// matches `Alice sends 2.5 to Bob` and passes 2.5 × 10¹⁸, a `U256` through `Deref`. `roughly 2.5`
/// compares equal to every amount that rounds to 2.5. `Tokens::from(U256)` turns a balance read
/// from a contract into a value to compare with the one from the step.
#[macro_export]
macro_rules! token_amount {
    ($(#[$meta:meta])* $vis:vis $name:ident, $param:literal, $decimals:literal) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
        $vis struct $name($crate::types::token_amount::TokenAmount<$decimals>);

        impl $crate::__private::cucumber::Parameter for $name {
            const REGEX: &'static str = $crate::types::token_amount::TOKEN_AMOUNT_REGEX;
            const NAME: &'static str = $param;
        }

        impl ::core::ops::Deref for $name {
            type Target = $crate::types::token_amount::TokenAmount<$decimals>;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl ::core::str::FromStr for $name {
            type Err = ::std::string::String;

            fn from_str(s: &str) -> ::core::result::Result<Self, Self::Err> {
                ::core::str::FromStr::from_str(s).map($name)
            }
        }

        impl ::core::convert::From<$crate::__private::U256> for $name {
            fn from(amount: $crate::__private::U256) -> Self {
                $name(amount.into())
            }
        }

        impl ::core::convert::From<&$crate::__private::U256> for $name {
            fn from(amount: &$crate::__private::U256) -> Self {
                $name(amount.into())
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::token_amount!(Tokens, "tokens", 18);
    crate::token_amount!(USDCAmount, "usdc", 6);

    #[test]
    fn token_amount_macro_defines_a_parameter() {
        use cucumber::Parameter;
        assert_eq!(Tokens::NAME, "tokens");
        assert_eq!(Tokens::REGEX, TOKEN_AMOUNT_REGEX);
        let expected = U256::from(25u64) * U256::from(10u64).pow(U256::from(17u64));
        assert_eq!(Tokens::from_str("2.5").unwrap().amount(), expected);
        assert_eq!(
            Tokens::from_str("roughly 2.5").unwrap(),
            Tokens::from(expected + 1)
        );
        assert_ne!(Tokens::from_str("2.5").unwrap(), Tokens::from(expected + 1));
    }

    #[test]
    fn test_precision_parsing() {
        let amount1 = USDCAmount::from_str("123.456").unwrap();
        assert_eq!(amount1.0.precision, 6);
        let amount2 = USDCAmount::from_str("123").unwrap();
        assert_eq!(amount2.0.precision, 6);

        let amount3 = USDCAmount::from_str("123.4567890").unwrap();
        assert_eq!(amount3.0.precision, 6);

        let amount0 = USDCAmount::from_str("roughly 123.456").unwrap();
        assert_eq!(amount0.0.precision, 3);
    }

    #[test]
    fn test_usdc_amount_exact_equality() {
        let amount1 = USDCAmount::from_str("123.456").unwrap();
        let amount2 = USDCAmount::from_str("123.456").unwrap();
        assert_eq!(amount1, amount2);
    }

    #[test]
    fn test_usdc_amount_equality_with_different_precision() {
        // Same value but different string representation
        let amount1 = USDCAmount::from_str("123.4560").unwrap();
        let amount2 = USDCAmount::from_str("123.456").unwrap();
        assert_eq!(amount1, amount2);

        let amount3 = USDCAmount::from_str("123.45").unwrap();
        let amount4 = USDCAmount::from_str("123.450000").unwrap();
        assert_eq!(amount3, amount4);
    }

    #[test]
    fn test_usdc_amount_inequality() {
        let amount3 = USDCAmount::from_str("123.000").unwrap();
        let amount4 = USDCAmount::from_str("123.001").unwrap();
        assert_ne!(amount3, amount4);
    }

    #[test]
    fn test_usdc_amount_parsing_whole_numbers() {
        let amount = USDCAmount::from_str("123").unwrap();
        let expected = USDCAmount::from(U256::from(123_000_000u64)); // 123 * 10^6
        assert_eq!(amount, expected);
    }

    #[test]
    fn test_usdc_amount_parsing_with_decimals() {
        let amount = USDCAmount::from_str("123.456").unwrap();
        // 123.456 = 123_456_000 / 10^6
        let expected = USDCAmount::from(U256::from(123_456_000u64));
        assert_eq!(amount, expected);
    }

    #[test]
    fn test_usdc_amount_parsing_with_fewer_decimals() {
        let amount = USDCAmount::from_str("123.45").unwrap();
        // 123.45 = 123_450_000 / 10^6
        let expected = USDCAmount::from(U256::from(123_450_000u64));
        assert_eq!(amount, expected);
    }

    #[test]
    fn test_usdc_amount_parsing_with_more_decimals() {
        let amount = USDCAmount::from_str("123.4567890").unwrap();
        // For 6 decimal precision, should truncate to 6 decimal places (123.456789)
        let expected = USDCAmount::from(U256::from(123_456_789u64));

        // Since we're using USDCAmount::from to create expected, we're not doing string parsing
        // So amount and expected should have the exact same U256 values inside
        assert_eq!(amount.0.amount, expected.0.amount);
    }

    #[test]
    fn test_usdc_amount_parsing_invalid_format() {
        let result = USDCAmount::from_str("123.456.789");
        assert!(result.is_err());

        let result = USDCAmount::from_str("abc");
        assert!(result.is_err());

        let result = USDCAmount::from_str("123abc");
        assert!(result.is_err());

        let result = USDCAmount::from_str("123.4x");
        assert!(result.is_err());

        let result = USDCAmount::from_str("x.5");
        assert!(result.is_err());
    }

    #[test]
    fn test_usdc_amount_from_u256() {
        let u256_value = U256::from(123_456_789u64);
        let amount = USDCAmount::from(u256_value);

        // When creating from U256, the value is used directly with precision=DECIMALS
        // For USDC (6 decimals), 123_456_789 should be 123.456789
        // But this would be represented as 123_456_789 internally
        assert_eq!(amount.amount(), u256_value);
    }

    #[test]
    fn test_usdc_amount_comparison() {
        let amount1 = USDCAmount::from_str("100.0").unwrap();
        let amount2 = USDCAmount::from_str("200.0").unwrap();

        assert!(amount1 < amount2);
        assert!(amount2 > amount1);
    }

    #[test]
    fn test_usdc_amount_zero() {
        let amount = USDCAmount::from_str("0").unwrap();
        let expected = USDCAmount::from(U256::from(0u64));
        assert_eq!(amount, expected);

        let amount = USDCAmount::from_str("0.0").unwrap();
        assert_eq!(amount, expected);

        let amount = USDCAmount::from_str("0.000000").unwrap();
        assert_eq!(amount, expected);
    }

    // Add a test for the overflow case that's causing issues
    #[test]
    fn test_parsing_with_longer_than_decimal_precision() {
        // USDC has 6 decimal places, but we provide more
        let result = USDCAmount::from_str("0.1234567890");
        assert!(
            result.is_ok(),
            "Should be able to parse values with more decimal places"
        );

        let amount = result.unwrap();
        // Should truncate to 0.123456
        assert_eq!(amount.amount(), U256::from(123_456u64));
    }

    #[test]
    fn roughly_is_one_unit_of_the_last_digit() {
        let rough = USDCAmount::from_str("roughly 2.5").unwrap();
        assert_eq!(rough, USDCAmount::from_str("2.55").unwrap());
        assert_eq!(USDCAmount::from_str("2.55").unwrap(), rough);
        assert_ne!(rough, USDCAmount::from_str("2.6").unwrap());

        let rough = USDCAmount::from_str("roughly 50").unwrap();
        assert_eq!(rough.0.precision, 0);
        assert_eq!(rough, USDCAmount::from_str("49.5").unwrap());
    }

    #[test]
    fn roughly_may_be_followed_by_more_spaces() {
        let rough = USDCAmount::from_str("roughly  2.5").unwrap();
        assert_eq!(rough.amount(), U256::from(2_500_000u64));
        assert_eq!(rough.0.precision, 1);
    }

    #[test]
    fn roughly_with_more_digits_than_the_decimals_is_full_precision() {
        let rough = USDCAmount::from_str("roughly 1.1234567").unwrap();
        assert_eq!(rough.0.precision, 6);
        assert_ne!(rough, USDCAmount::from_str("1.123457").unwrap());
    }

    #[test]
    fn new_keeps_the_precision() {
        let amount = TokenAmount::<6>::new(U256::from(2_500_000u64), 1);
        assert_eq!(amount.precision(), 1);
        assert_eq!(amount, TokenAmount::<6>::from_str("2.55").unwrap());
    }

    #[test]
    fn equal_amounts_are_equal_at_any_precision() {
        let amount = U256::from(7u64);
        assert_eq!(
            TokenAmount::<6>::new(amount, 20),
            TokenAmount::<6>::new(amount, 20)
        );
    }

    #[test]
    fn roughly_with_an_empty_fraction_is_like_a_whole_number() {
        let rough = TokenAmount::<6>::from_str("roughly 2.").unwrap();
        assert_eq!(rough.amount(), U256::from(2_000_000u64));
        assert_eq!(rough.precision(), 0);
    }

    #[test]
    fn from_a_u256_reference_is_exact() {
        let value = U256::from(1_500_000u64);
        let amount = USDCAmount::from(&value);
        assert_eq!(amount.amount(), value);
        assert_eq!(amount.0.precision, 6);
        assert_eq!(TokenAmount::<6>::from(&value).precision(), 6);
    }

    #[test]
    fn displays_the_amount_in_base_units() {
        assert_eq!(
            USDCAmount::from_str("1.5").unwrap().0.to_string(),
            "1500000"
        );
    }

    #[test]
    fn test_one_decimal_place_difference() {
        let amount1 = USDCAmount::from_str("50.00000").unwrap();
        assert_eq!(amount1.0.precision, 6);
        let amount2 = USDCAmount::from_str("49.999999").unwrap();
        assert_eq!(amount2.0.precision, 6);

        assert_ne!(amount1, amount2);

        let amount1 = USDCAmount::from_str("roughly 50").unwrap();
        assert_eq!(amount1, amount2);
    }
}
