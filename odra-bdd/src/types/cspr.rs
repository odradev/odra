// TODO: CSPRParam

use crate::types::token_amount::TokenAmount;
use cucumber::Parameter;
use odra::casper_types::U512;
use std::fmt::Display;
use std::ops::Deref;
use std::str::FromStr;

pub const CSPR_DECIMALS: usize = 9;

#[derive(Parameter, Debug, Clone, Copy)]
#[param(
    regex = r"(?:roughly\s+)?\d+(?:\.\d+)?(?: Motes)?",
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

        // Use the minimum precision between the two amounts
        let min_precision = self.precision.min(other.precision);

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

        let amount = TokenAmount::<9>::from_str(s);
        // TODO: make from_str generic over U256 and U512
        Ok(CSPRAmount {
            amount: amount.clone()?.amount().as_u128().into(),
            precision: amount?.precision()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cspr(s: &str) -> CSPRAmount {
        CSPRAmount::from_str(s).unwrap()
    }

    #[test]
    fn roughly_compares_to_the_last_given_digit() {
        let rough = cspr("roughly 2.5");
        assert_eq!(rough.precision(), 1);
        assert_eq!(rough.amount(), U512::from(2_500_000_000u64));
        assert_eq!(rough, cspr("2.55"));
        assert_eq!(cspr("2.55"), rough);
        // A difference of exactly one unit of the last digit is not equal.
        assert_ne!(rough, cspr("2.6"));
        assert_ne!(cspr("2.5"), cspr("2.55"));
    }

    #[test]
    fn equal_amounts_are_equal_at_any_precision() {
        let amount = U512::from(7u64);
        assert_eq!(CSPRAmount::new(amount, 12), CSPRAmount::new(amount, 12));
    }

    #[test]
    fn new_keeps_the_precision() {
        let amount = CSPRAmount::new(U512::from(2_500_000_000u64), 1);
        assert_eq!(amount.precision(), 1);
        assert_eq!(amount, cspr("2.55"));
    }

    #[test]
    fn amounts_are_ordered_by_value() {
        assert!(cspr("1") < cspr("2"));
        assert!(cspr("2") > cspr("1.5"));
    }

    #[test]
    fn motes_are_read_as_motes_at_full_precision() {
        let motes = cspr("5 Motes");
        assert_eq!(motes.amount(), U512::from(5u64));
        assert_eq!(motes.precision(), CSPR_DECIMALS);
        assert_eq!(*motes, U512::from(5u64));
        assert!(CSPRAmount::from_str("5x Motes").is_err());
        assert!(CSPRAmount::from_str("five").is_err());
    }

    #[test]
    fn amounts_above_u64_motes_are_kept() {
        // 20 billion CSPR is 2 * 10^19 motes, more than u64::MAX.
        let amount = cspr("20000000000");
        assert_eq!(
            amount.amount(),
            U512::from(20_000_000_000u64) * U512::from(1_000_000_000u64)
        );
    }

    #[test]
    fn displays_the_amount_in_motes() {
        assert_eq!(cspr("1.5").to_string(), "1500000000");
    }
}
