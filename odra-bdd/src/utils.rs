use crate::types::cspr::CSPR_DECIMALS;
use crate::types::token_amount::TokenAmount;
use odra::casper_types::U256;
use std::str::FromStr;

/// Reads an amount of CSPR (`1`, `0.5`, `1_000.25`) as motes, the same way `{cspr_amount}` does:
/// digits past the ninth decimal are cut off. Panics on text that is not an amount.
pub fn to_motes(amount: &str) -> U256 {
    if amount.matches('.').count() > 1 {
        panic!("Invalid number format: multiple decimal points");
    }
    let amount = amount.replace("_", "");
    TokenAmount::<CSPR_DECIMALS>::from_str(&amount)
        .unwrap_or_else(|error| panic!("Invalid amount {amount:?}: {error}"))
        .amount()
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use crate::types::cspr::CSPRAmount;

    use super::*;
    use odra::uints::ToU512;

    #[test]
    fn test_to_motes() {
        // Whole numbers
        assert_eq!(to_motes("1"), U256::from(1000000000));
        assert_eq!(to_motes("42"), U256::from(42000000000_u64));
        assert_eq!(to_motes("0"), U256::from(0));

        // Decimal numbers
        assert_eq!(to_motes("0.5"), U256::from(500000000));
        assert_eq!(to_motes("1.23"), U256::from(1230000000));
        assert_eq!(to_motes("0.000000001"), U256::from(1));

        // Numbers with trailing zeros
        assert_eq!(to_motes("1.500"), U256::from(1500000000));
        assert_eq!(to_motes("0.100000000"), U256::from(100000000));

        // Large numbers
        assert_eq!(to_motes("1000.123456789"), U256::from(1000123456789_u64));
    }

    #[test]
    fn to_motes_truncates_past_nine_decimals_like_cspr_amount() {
        assert_eq!(to_motes("0.1234567891"), U256::from(123_456_789u64));
        let cspr = CSPRAmount::from_str("0.1234567891").unwrap();
        assert_eq!(to_motes("0.1234567891").to_u512(), cspr.amount());
    }

    #[test]
    fn to_motes_reads_an_empty_whole_or_fraction() {
        assert_eq!(to_motes(".5"), U256::from(500_000_000u64));
        assert_eq!(to_motes("1."), U256::from(1_000_000_000u64));
    }

    #[test]
    fn to_motes_reads_a_whole_part_above_u64() {
        let whole = U256::from(u64::MAX) + 1;
        assert_eq!(
            to_motes("18446744073709551616"),
            whole * U256::from(1_000_000_000u64)
        );
    }

    #[test]
    #[should_panic]
    fn test_to_motes_invalid_input() {
        to_motes("invalid");
    }

    #[test]
    #[should_panic]
    fn test_to_motes_multiple_dots() {
        to_motes("1.2.3");
    }

    #[test]
    fn test_to_motes_matches_cspr_amount() {
        let test_values = [
            "0",
            "1",
            "0.5",
            "1.23",
            "42",
            "0.000000001",
            "1000.123456789",
            "0.100000000"
        ];

        for value in test_values {
            let our_motes = to_motes(value);
            let cspr_amount = CSPRAmount::from_str(value).unwrap();

            assert_eq!(
                our_motes.to_u512(),
                cspr_amount.amount(),
                "Mismatch for input: {}",
                value
            );
        }
    }
}
