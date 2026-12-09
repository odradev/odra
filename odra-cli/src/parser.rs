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
        let value = cspr_amounts_to_motes(&self.ty, value)
            .ok_or_else(|| make_amount_error(cmd, arg, value))?;
        let value = value.as_str();
        let bytes = odra_schema::codec::into_bytes(&self.ty, value).map_err(|e| match e {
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
        odra_schema::codec::format_type_hint(ty),
    );
    Error::raw(ErrorKind::InvalidValue, message).with_cmd(cmd)
}

/// The hint shown for a `U512` value, which the CLI reads as CSPR (see [parse_u512_amount]).
const U512_HINT: &str = "CSPR|<N>motes";

/// The text format of an argument of type `ty` as the CLI reads it: the codec's hint, except that
/// a `U512` is an amount of CSPR.
pub(crate) fn arg_type_hint(ty: &NamedCLType) -> String {
    match ty {
        NamedCLType::U512 => U512_HINT.to_string(),
        _ => odra_schema::codec::format_type_hint(ty)
    }
}

fn make_amount_error(cmd: &Command, arg: Option<&Arg>, value: &str) -> Error {
    let message = format!(
        "Failed to parse --{}\n  Value:    '{}'\n  Expected: an amount of CSPR ('2.5', '2.5cspr') \
         or of motes ('2500000000motes')\n",
        get_arg_long(arg),
        value,
    );
    Error::raw(ErrorKind::InvalidValue, message).with_cmd(cmd)
}

/// Rewrites every `U512` in `value` (a value of type `ty` as typed on the command line) from
/// the CLI's notation to motes, the codec's notation; other types are returned unchanged.
/// `None` if a `U512` is not an amount.
fn cspr_amounts_to_motes(ty: &NamedCLType, value: &str) -> Option<String> {
    match ty {
        NamedCLType::U512 => parse_u512_amount(value).map(|motes| motes.to_string()),
        NamedCLType::Option(inner) => match value.strip_prefix(OPTION_SOME) {
            Some(some) => cspr_amounts_to_motes(inner, some).map(|v| format!("{OPTION_SOME}{v}")),
            None => Some(value.to_string())
        },
        _ => Some(value.to_string())
    }
}

/// The prefix of a present `Option` value in the codec's notation (`some:<value>`).
const OPTION_SOME: &str = "some:";

/// A `U512` argument is an amount of CSPR: `20`, `2.5` and `2.5cspr` are CSPR, `20000motes` is
/// motes. Unlike `--gas` and `--attached_value`, a plain number is CSPR, not motes.
fn parse_u512_amount(value: &str) -> Option<U512> {
    let value = value.trim().to_lowercase();
    match value.strip_suffix("motes") {
        // `from_dec_str("")` is zero, so an empty number is checked first.
        Some(motes) => {
            let motes = motes.trim();
            if motes.is_empty() || !motes.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            U512::from_dec_str(motes).ok()
        }
        None => parse_cspr(&value).ok()
    }
}

fn parse_cspr_token_amount(value: &str) -> Result<U512, &'static str> {
    if let Ok(motes) = value.parse::<u64>() {
        return Ok(U512::from(motes));
    }
    parse_cspr(value)
}

/// `X`, `X.Y` with up to nine decimals, either with a `cspr` suffix or without, in CSPR.
fn parse_cspr(value: &str) -> Result<U512, &'static str> {
    let value = value.trim().to_lowercase();
    let value = value.strip_suffix("cspr").unwrap_or(&value).trim();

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

    use super::{cspr_amounts_to_motes, motes_to_cspr, parse_cspr_token_amount, parse_u512_amount};

    const CSPR: u64 = 1_000_000_000;

    #[test]
    fn a_u512_argument_is_cspr_unless_it_says_motes() {
        let amount = |s: &str| parse_u512_amount(s);
        assert_eq!(amount("20"), Some(U512::from(20 * CSPR)));
        assert_eq!(amount("20cspr"), Some(U512::from(20 * CSPR)));
        assert_eq!(amount(" 2.5 CSPR "), Some(U512::from(2_500_000_000u64)));
        assert_eq!(amount("0.000000001"), Some(U512::one()));
        assert_eq!(amount("0"), Some(U512::zero()));
        assert_eq!(amount("20000motes"), Some(U512::from(20_000)));
        assert_eq!(amount("20000 motes"), Some(U512::from(20_000)));
        // Beyond u64 motes: a U512 argument may hold more than --gas.
        assert_eq!(
            amount("100000000000000000000motes"),
            Some(U512::from_dec_str("100000000000000000000").unwrap())
        );
        for wrong in [
            "",
            "motes",
            "2.5motes",
            "-1",
            "1.2.3",
            "0.0000000001",
            "abc",
            "1e9"
        ] {
            assert_eq!(amount(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn a_u512_command_line_argument_is_read_as_cspr() {
        use odra::casper_types::CLValue;
        let command = || {
            clap::Command::new("cli").arg(clap::Arg::from(crate::cmd::args::CommandArg::new(
                "amount",
                "",
                NamedCLType::U512
            )))
        };
        let read = |value: &str| {
            command()
                .try_get_matches_from(["cli", "--amount", value])
                .map(|m| {
                    m.get_one::<CLValue>("amount")
                        .unwrap()
                        .clone()
                        .into_t::<U512>()
                        .unwrap()
                })
        };
        assert_eq!(read("20").unwrap(), U512::from(20 * CSPR));
        assert_eq!(read("2.5cspr").unwrap(), U512::from(2_500_000_000u64));
        assert_eq!(read("20000motes").unwrap(), U512::from(20_000));
        let error = read("twenty").unwrap_err().to_string();
        assert!(error.contains("2500000000motes"), "{error}");
        let help = command().render_help().to_string();
        assert!(help.contains("CSPR|<N>motes"), "{help}");
    }

    #[test]
    fn only_u512_values_are_rewritten() {
        let rewrite = |ty: NamedCLType, s: &str| cspr_amounts_to_motes(&ty, s);
        assert_eq!(rewrite(NamedCLType::U512, "1.5"), Some("1500000000".into()));
        assert_eq!(rewrite(NamedCLType::U512, "7motes"), Some("7".into()));
        assert_eq!(rewrite(NamedCLType::U512, "x"), None);
        let option = || NamedCLType::Option(Box::new(NamedCLType::U512));
        assert_eq!(rewrite(option(), "some:2"), Some("some:2000000000".into()));
        assert_eq!(rewrite(option(), "none"), Some("none".into()));
        assert_eq!(rewrite(NamedCLType::U256, "20"), Some("20".into()));
        assert_eq!(rewrite(NamedCLType::U64, "2.5"), Some("2.5".into()));
        assert_eq!(
            rewrite(NamedCLType::String, "20cspr"),
            Some("20cspr".into())
        );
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
