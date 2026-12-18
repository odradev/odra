// TODO: CSPRParam

use crate::types::token_amount::TokenAmount;
use cucumber::Parameter;
use odra::casper_types::U512;
use odra::uints::ToU512;
use std::fmt::Display;
use std::ops::Deref;
use std::str::FromStr;

pub const CSPR_DECIMALS: usize = 9;

#[derive(Parameter, Debug, Clone, Copy)]
#[param(
    regex = r"(?:\d+ Motes|(?:roughly\s+)?\d+(?:\.\d+)?)",
    name = "cspr_amount"
)]
pub struct CSPRAmount {
    amount: U512,
    precision: usize
}

impl PartialEq for CSPRAmount {
    fn eq(&self, other: &Self) -> bool {
        // If amounts are exactly equal, they are always equal
        if self.amount == other.amount {
            return true;
        }

        // Use the minimum precision between the two amounts. A precision above the decimals
        // (`new` accepts any) means full precision.
        let min_precision = self.precision.min(other.precision).min(CSPR_DECIMALS);

        // Calculate the maximum difference allowed based on precision
        let max_diff = U512::from(10u64).pow(U512::from(CSPR_DECIMALS - min_precision));

        let diff = if self.amount > other.amount {
            self.amount - other.amount
        } else {
            other.amount - self.amount
        };

        diff < max_diff
    }
}

impl PartialOrd for CSPRAmount {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        self.amount.partial_cmp(&other.amount)
    }
}

impl CSPRAmount {
    pub fn new(amount: U512, precision: usize) -> Self {
        CSPRAmount { amount, precision }
    }

    pub fn amount(&self) -> U512 {
        self.amount
    }

    pub fn precision(&self) -> usize {
        self.precision
    }
}

impl Deref for CSPRAmount {
    type Target = U512;

    fn deref(&self) -> &Self::Target {
        &self.amount
    }
}

impl Display for CSPRAmount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.amount)
    }
}

impl FromStr for CSPRAmount {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Some(motes_str) = s.strip_suffix(" Motes") {
            let amount = U512::from_dec_str(motes_str).map_err(|e| e.to_string())?;
            return Ok(CSPRAmount {
                amount,
                precision: 9
            });
        }

        let amount = TokenAmount::<9>::from_str(s)?;
        // TODO: make from_str generic over U256 and U512
        Ok(CSPRAmount {
            // Every U256 fits in a U512; going through u128 panicked above u128::MAX motes.
            amount: amount.amount().to_u512(),
            precision: amount.precision()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_above_u128_motes_are_kept() {
        // 4 * 10^29 CSPR is 4 * 10^38 motes, more than u128::MAX (about 3.4 * 10^38).
        let amount = CSPRAmount::from_str("400000000000000000000000000000").unwrap();
        let expected = U512::from(4u64) * U512::from(10u64).pow(U512::from(38u64));
        assert_eq!(amount.amount(), expected);
        assert_eq!(amount.precision(), CSPR_DECIMALS);
    }

    #[test]
    fn an_amount_above_u256_is_an_error() {
        // U256::MAX is about 1.16 * 10^77; with 9 decimals, 10^69 CSPR is already too much.
        let too_big = format!("1{}", "0".repeat(69));
        assert!(CSPRAmount::from_str(&too_big).is_err());
        assert!(CSPRAmount::from_str(&format!("{too_big}.5")).is_err());
    }

    #[test]
    fn a_precision_above_the_decimals_is_full_precision() {
        let one = U512::from(1_000_000_000u64);
        let above = CSPRAmount::new(one, CSPR_DECIMALS + 3);
        assert_ne!(above, CSPRAmount::new(one + 1, CSPR_DECIMALS + 3));
        assert_ne!(above, CSPRAmount::new(one + 1, CSPR_DECIMALS));
        assert_eq!(above, CSPRAmount::new(one, CSPR_DECIMALS));
        // The other side's lower precision still applies.
        assert_eq!(above, CSPRAmount::new(one + 1, 0));
    }
}
