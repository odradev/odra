use clap::{builder::TypedValueParser, error::ErrorKind, Arg, Command, Error};
use odra::{
    casper_types::{CLType, CLValue, U512},
    schema::casper_contract_schema::NamedCLType
};

use crate::types;

#[derive(Clone)]
#[non_exhaustive]
pub struct CLTypedParser {
    ty: NamedCLType
}

impl CLTypedParser {
    /// Parse non-empty string values
    pub fn new(ty: NamedCLType) -> Self {
        Self { ty }
    }
}

impl TypedValueParser for CLTypedParser {
    type Value = CLValue;

    fn parse_ref(
        &self,
        cmd: &Command,
        arg: Option<&Arg>,
        value: &std::ffi::OsStr
    ) -> Result<Self::Value, Error> {
        let value = value
            .to_str()
            .ok_or_else(|| Error::new(ErrorKind::InvalidUtf8).with_cmd(cmd))?;
        let motes = cspr_amounts_to_motes(&self.ty, value)
            .ok_or_else(|| make_parse_error(cmd, arg, value, &self.ty))?;
        let bytes = odra_schema::codec::into_bytes(&self.ty, &motes).map_err(|e| match e {
            odra_schema::codec::Error::Other(msg) => {
                Error::raw(ErrorKind::InvalidValue, msg).with_cmd(cmd)
            }
            _ => make_parse_error(cmd, arg, value, &self.ty)
        })?;
        let cl_type = odra_schema::codec::named_cl_type_to_cl_type(&self.ty);
        Ok(CLValue::from_components(cl_type, bytes))
    }
}

#[derive(Clone)]
#[non_exhaustive]
pub struct CsprTokenAmountParser;

impl TypedValueParser for CsprTokenAmountParser {
    type Value = U512;

    fn parse_ref(
        &self,
        cmd: &Command,
        _arg: Option<&Arg>,
        value: &std::ffi::OsStr
    ) -> Result<Self::Value, Error> {
        let value = value
            .to_str()
            .ok_or_else(|| Error::new(ErrorKind::InvalidUtf8).with_cmd(cmd))?;

        parse_cspr_token_amount(value).map_err(|e| Error::raw(ErrorKind::InvalidValue, e))
    }
}

#[derive(Clone)]
#[non_exhaustive]
pub struct GasParser;

impl TypedValueParser for GasParser {
    type Value = u64;

    fn parse_ref(
        &self,
        cmd: &Command,
        arg: Option<&Arg>,
        value: &std::ffi::OsStr
    ) -> Result<Self::Value, Error> {
        let parsed_value = CsprTokenAmountParser.parse_ref(cmd, arg, value)?;
        if parsed_value < U512::from(2_500_000_000u64) {
            Err(Error::raw(
                ErrorKind::ValueValidation,
                "Gas must be at least 2.5 CSPR (2,500,000,000 motes).\n"
            ))
        } else if parsed_value > U512::from(u64::MAX) {
            Err(Error::raw(
                ErrorKind::ValueValidation,
                "Gas must be at most 18446744073.709551615 CSPR (u64::MAX motes).\n"
            ))
        } else {
            Ok(parsed_value.as_u64())
        }
    }
}

#[derive(Clone)]
pub struct EnumCLParser {
    variants: Vec<(String, u16)>
}

impl EnumCLParser {
    pub fn new(variants: Vec<(String, u16)>) -> Self {
        Self { variants }
    }
}

impl TypedValueParser for EnumCLParser {
    type Value = CLValue;

    fn parse_ref(
        &self,
        cmd: &Command,
        arg: Option<&Arg>,
        value: &std::ffi::OsStr
    ) -> Result<Self::Value, Error> {
        let name = value
            .to_str()
            .ok_or_else(|| Error::new(ErrorKind::InvalidUtf8).with_cmd(cmd))?;
        let discriminant = self
            .variants
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| *d)
            .ok_or_else(|| {
                Error::raw(
                    ErrorKind::InvalidValue,
                    format!(
                        "Unknown variant '{}' for --{}. Valid: {}\n",
                        name,
                        get_arg_long(arg),
                        types::format_variant_list(&self.variants)
                    )
                )
                .with_cmd(cmd)
            })?;
        Ok(CLValue::from_components(
            CLType::U8,
            vec![discriminant as u8]
        ))
    }
}

fn get_arg_long(arg: Option<&Arg>) -> &str {
    arg.and_then(|a| a.get_long()).unwrap_or("unknown")
}

fn make_parse_error(cmd: &Command, arg: Option<&Arg>, value: &str, ty: &NamedCLType) -> Error {
    let message = format!(
        "Failed to parse --{}\n  Value:    '{}'\n  Expected: {}\n",
        get_arg_long(arg),
        value,
        arg_type_hint(ty),
    );
    Error::raw(ErrorKind::InvalidValue, message).with_cmd(cmd)
}

/// The suffix that makes a number an amount of CSPR, converted to motes: `2.5cspr` is
/// 2_500_000_000. Without it a number is taken as it is (motes for a CSPR amount).
const CSPR_SUFFIX: &str = "cspr";

/// The prefix of a present `Option` value in the codec's notation (`some:<value>`).
const OPTION_SOME: &str = "some:";

/// The CLI reads every amount the same way: a plain number is taken as it is, `X.Y cspr` is CSPR
/// in motes. That holds for every unsigned integer type from `U32` up (`U8` cannot hold even
/// one CSPR in motes), for `--gas` and for `--attached_value`.
fn takes_cspr(ty: &NamedCLType) -> bool {
    matches!(
        ty,
        NamedCLType::U32
            | NamedCLType::U64
            | NamedCLType::U128
            | NamedCLType::U256
            | NamedCLType::U512
    )
}

/// The text format of an argument of type `ty` as the CLI reads it: the codec's hint, plus the
/// `cspr` suffix where it is accepted.
pub(crate) fn arg_type_hint(ty: &NamedCLType) -> String {
    let hint = odra_schema::codec::format_type_hint(ty);
    if takes_cspr(ty) {
        format!("{hint}|<X.Y>{CSPR_SUFFIX}")
    } else {
        hint
    }
}

/// Rewrites a `cspr` amount in `value` (a value of type `ty` as typed on the command line) to
/// motes, the codec's notation; anything else is returned unchanged. `None` for a `cspr` amount
/// that is not one.
fn cspr_amounts_to_motes(ty: &NamedCLType, value: &str) -> Option<String> {
    match ty {
        ty if takes_cspr(ty) => match strip_cspr_suffix(value) {
            Some(cspr) => parse_cspr(cspr).ok().map(|motes| motes.to_string()),
            None => Some(value.to_string())
        },
        NamedCLType::Option(inner) => match value.strip_prefix(OPTION_SOME) {
            Some(some) => cspr_amounts_to_motes(inner, some).map(|v| format!("{OPTION_SOME}{v}")),
            None => Some(value.to_string())
        },
        _ => Some(value.to_string())
    }
}

/// The number before a `cspr` suffix (any case, spaces allowed), if `value` has one.
fn strip_cspr_suffix(value: &str) -> Option<&str> {
    let value = value.trim();
    let split = value.len().checked_sub(CSPR_SUFFIX.len())?;
    let (number, suffix) = (value.get(..split)?, value.get(split..)?);
    suffix
        .eq_ignore_ascii_case(CSPR_SUFFIX)
        .then(|| number.trim())
}

/// `--gas` and `--attached_value`, by the same rule as every amount argument: a plain whole
/// number is motes, `X.Y cspr` is CSPR.
fn parse_cspr_token_amount(value: &str) -> Result<U512, &'static str> {
    if let Some(cspr) = strip_cspr_suffix(value) {
        return parse_cspr(cspr);
    }
    let motes = value.trim();
    if motes.is_empty() || !motes.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Invalid amount: a whole number of motes, or CSPR with the suffix 'cspr' (e.g. 2.5cspr).");
    }
    U512::from_dec_str(motes).map_err(|_| "Invalid amount: too large.")
}

/// `X` or `X.Y` with up to nine decimals, in CSPR (the number before the `cspr` suffix).
fn parse_cspr(value: &str) -> Result<U512, &'static str> {
    let value = value.trim();
    if !value.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err("Invalid CSPR amount.");
    }

    let parts: Vec<_> = value.split('.').collect();
    if parts.len() > 2 {
        return Err("Invalid CSPR amount.");
    }

    let integer_part = parts[0]
        .parse::<u64>()
        .map(U512::from)
        .map(|v| v * 1_000_000_000)
        .map_err(|_| "Invalid CSPR amount.")?;

    if parts.len() == 1 {
        return Ok(integer_part);
    }

    let fractional_part_str = parts[1];
    if fractional_part_str.len() > 9 {
        return Err("Invalid CSPR amount: too many fractional digits.");
    }
    let fractional_part = fractional_part_str
        .parse::<u64>()
        .map(U512::from)
        .map_err(|_| "Invalid CSPR amount.")?;

    let fractional_part =
        fractional_part * U512::from(10).pow(U512::from(9 - fractional_part_str.len()));

    Ok(integer_part + fractional_part)
}

/// Converts an amount in motes to a human-readable CSPR string.
///
/// The integer part is the number of whole CSPR; any remainder is rendered as a
/// fractional part with trailing zeros stripped. E.g. `2_600_000_000` motes
/// becomes `"2.6"` and `1_000_000_000` becomes `"1"`.
pub(crate) fn motes_to_cspr(motes: U512) -> String {
    let divisor = U512::from(1_000_000_000u64);
    let integer_part = motes / divisor;
    let fractional_part = (motes % divisor).as_u64();

    if fractional_part == 0 {
        return integer_part.to_string();
    }

    let fractional_str = format!("{fractional_part:09}");
    let fractional_str = fractional_str.trim_end_matches('0');
    format!("{integer_part}.{fractional_str}")
}

#[cfg(test)]
mod tests {
    use odra::casper_types::U512;

    use odra::schema::casper_contract_schema::NamedCLType;

    use clap::{builder::TypedValueParser, Command};

    use super::{cspr_amounts_to_motes, motes_to_cspr, parse_cspr_token_amount, GasParser};

    const CSPR: u64 = 1_000_000_000;

    /// Reads `value` as the CLI reads an argument of type `ty`.
    fn read(ty: NamedCLType, value: &str) -> Result<odra::casper_types::CLValue, clap::Error> {
        clap::Command::new("cli")
            .arg(clap::Arg::from(crate::cmd::args::CommandArg::new(
                "x", "", ty
            )))
            .try_get_matches_from(["cli", "--x", value])
            .map(|m| {
                m.get_one::<odra::casper_types::CLValue>("x")
                    .unwrap()
                    .clone()
            })
    }

    #[test]
    fn a_plain_number_is_taken_as_it_is_for_every_type() {
        use odra::casper_types::U256;
        let u512 = |v: &str| {
            read(NamedCLType::U512, v)
                .unwrap()
                .into_t::<U512>()
                .unwrap()
        };
        assert_eq!(u512("20"), U512::from(20));
        assert_eq!(
            u512("100000000000000000000"),
            U512::from_dec_str("100000000000000000000").unwrap()
        );
        let u256 = |v: &str| {
            read(NamedCLType::U256, v)
                .unwrap()
                .into_t::<U256>()
                .unwrap()
        };
        assert_eq!(u256("20"), U256::from(20));
        assert_eq!(
            read(NamedCLType::U64, "20")
                .unwrap()
                .into_t::<u64>()
                .unwrap(),
            20
        );
        // A decimal without the suffix is not a number of motes.
        assert!(read(NamedCLType::U512, "2.5").is_err());
        assert_eq!(parse_cspr_token_amount("20").unwrap(), U512::from(20));
        assert!(parse_cspr_token_amount("2.5").is_err());
    }

    #[test]
    fn the_cspr_suffix_means_the_same_for_every_type() {
        use odra::casper_types::U256;
        let u512 = |v: &str| {
            read(NamedCLType::U512, v)
                .unwrap()
                .into_t::<U512>()
                .unwrap()
        };
        assert_eq!(u512("20cspr"), U512::from(20 * CSPR));
        assert_eq!(u512(" 2.5 CSPR "), U512::from(2_500_000_000u64));
        assert_eq!(u512("0.000000001cspr"), U512::one());
        let u256 = |v: &str| {
            read(NamedCLType::U256, v)
                .unwrap()
                .into_t::<U256>()
                .unwrap()
        };
        assert_eq!(u256("20cspr"), U256::from(20 * CSPR));
        let u128 = read(NamedCLType::U128, "1.5cspr").unwrap();
        assert_eq!(
            u128.into_t::<odra::casper_types::U128>().unwrap(),
            1_500_000_000u64.into()
        );
        assert_eq!(
            read(NamedCLType::U64, "3cspr")
                .unwrap()
                .into_t::<u64>()
                .unwrap(),
            3 * CSPR
        );
        assert_eq!(
            read(NamedCLType::U32, "4cspr")
                .unwrap()
                .into_t::<u32>()
                .unwrap(),
            4_000_000_000
        );
        // --gas and --attached_value read it the same way.
        assert_eq!(
            parse_cspr_token_amount("20cspr").unwrap(),
            U512::from(20 * CSPR)
        );
        assert_eq!(
            parse_cspr_token_amount("2.5 cspr").unwrap(),
            U512::from(2_500_000_000u64)
        );
    }

    #[test]
    fn a_cspr_amount_that_does_not_fit_or_parse_is_an_error() {
        // u32 holds 4.29 CSPR in motes.
        let error = read(NamedCLType::U32, "5cspr").unwrap_err().to_string();
        assert!(error.contains("<X.Y>cspr"), "{error}");
        // u8 does not take the suffix at all.
        assert!(read(NamedCLType::U8, "1cspr").is_err());
        for wrong in [
            "cspr",
            "1.2.3cspr",
            "0.0000000001cspr",
            "-1cspr",
            "+1cspr",
            "1e9cspr"
        ] {
            assert!(read(NamedCLType::U512, wrong).is_err(), "{wrong:?}");
            assert!(parse_cspr_token_amount(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn an_option_takes_the_suffix_inside_some() {
        let option = || NamedCLType::Option(Box::new(NamedCLType::U512));
        let rewrite = |s: &str| cspr_amounts_to_motes(&option(), s);
        assert_eq!(rewrite("some:2cspr"), Some("some:2000000000".into()));
        assert_eq!(rewrite("some:2"), Some("some:2".into()));
        assert_eq!(rewrite("none"), Some("none".into()));
        // Other types are left to the codec as they are.
        assert_eq!(
            cspr_amounts_to_motes(&NamedCLType::String, "20cspr"),
            Some("20cspr".into())
        );
        assert_eq!(
            cspr_amounts_to_motes(&NamedCLType::U8, "1cspr"),
            Some("1cspr".into())
        );
    }

    #[test]
    fn the_help_shows_the_suffix() {
        let help = clap::Command::new("cli")
            .arg(clap::Arg::from(crate::cmd::args::CommandArg::new(
                "amount",
                "",
                NamedCLType::U512
            )))
            .render_help()
            .to_string();
        assert!(help.contains("DECIMAL|<X.Y>cspr"), "{help}");
    }

    #[test]
    fn test_motes_to_cspr() {
        assert_eq!(motes_to_cspr(U512::zero()), "0");
        assert_eq!(motes_to_cspr(U512::from(1_000_000_000u64)), "1");
        assert_eq!(motes_to_cspr(U512::from(2_600_000_000u64)), "2.6");
        assert_eq!(motes_to_cspr(U512::from(123_456_789u64)), "0.123456789");
        assert_eq!(motes_to_cspr(U512::from(123_000_000u64)), "0.123");
        assert_eq!(motes_to_cspr(U512::from(1u64)), "0.000000001");
        assert_eq!(motes_to_cspr(U512::from(1_000_000_000_000u64)), "1000");
    }

    #[test]
    fn gas_parser_rejects_amount_over_u64_max_motes() {
        // 20,000,000,000 CSPR is 2e19 motes, more than u64::MAX (about 1.8e19).
        let result = GasParser.parse_ref(&Command::new("t"), None, "20000000000 cspr".as_ref());
        assert!(result.is_err());
        let max = GasParser.parse_ref(
            &Command::new("t"),
            None,
            "18446744073.709551615 cspr".as_ref()
        );
        assert_eq!(max.unwrap(), u64::MAX);
    }

    #[test]
    fn test_parse_cspr_token_amount() {
        assert_eq!(parse_cspr_token_amount("1000").unwrap(), U512::from(1000));
        assert_eq!(
            parse_cspr_token_amount("1000cspr").unwrap(),
            U512::from(1_000_000_000_000u64)
        );
        assert_eq!(
            parse_cspr_token_amount("1000 cspr").unwrap(),
            U512::from(1_000_000_000_000u64)
        );
        assert_eq!(
            parse_cspr_token_amount("2.6 cspr").unwrap(),
            U512::from(2_600_000_000u64)
        );
        assert_eq!(
            parse_cspr_token_amount("0.123456789 cspr").unwrap(),
            U512::from(123_456_789)
        );
        assert_eq!(
            parse_cspr_token_amount("0.123 cspr").unwrap(),
            U512::from(123_000_000)
        );
        assert!(
            parse_cspr_token_amount("0.1234567890 cspr").is_err(),
            "Too many fractional digits should be an error."
        );
        assert!(
            parse_cspr_token_amount("1.2.3 cspr").is_err(),
            "Multiple dots should be an error."
        );
        assert!(
            parse_cspr_token_amount("cspr").is_err(),
            "Empty amount should be an error."
        );
    }
}
