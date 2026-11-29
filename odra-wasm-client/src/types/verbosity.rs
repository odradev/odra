use casper_client::Verbosity as _Verbosity;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq)]
#[wasm_bindgen]
pub enum Verbosity {
    Low = 0,
    Medium = 1,
    High = 2
}

impl From<Verbosity> for u64 {
    fn from(verbosity: Verbosity) -> Self {
        match verbosity {
            Verbosity::Low => 0,
            Verbosity::Medium => 1,
            Verbosity::High => 2
        }
    }
}

impl From<u64> for Verbosity {
    fn from(value: u64) -> Self {
        match value {
            0 => Verbosity::Low,
            1 => Verbosity::Medium,
            2 => Verbosity::High,
            _ => Verbosity::Low // Default to Low for invalid values
        }
    }
}

impl From<Verbosity> for _Verbosity {
    fn from(verbosity: Verbosity) -> Self {
        match verbosity {
            Verbosity::Low => _Verbosity::Low,
            Verbosity::Medium => _Verbosity::Medium,
            Verbosity::High => _Verbosity::High
        }
    }
}

impl From<_Verbosity> for Verbosity {
    fn from(verbosity: _Verbosity) -> Self {
        match verbosity {
            _Verbosity::Low => Verbosity::Low,
            _Verbosity::Medium => Verbosity::Medium,
            _Verbosity::High => Verbosity::High
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbosity_as_number() {
        for (verbosity, number) in [
            (Verbosity::Low, 0u64),
            (Verbosity::Medium, 1),
            (Verbosity::High, 2)
        ] {
            assert_eq!(u64::from(verbosity), number);
            assert_eq!(Verbosity::from(number), verbosity);
        }
        assert_eq!(Verbosity::from(7u64), Verbosity::Low);
    }

    #[test]
    fn verbosity_of_the_casper_client() {
        for (verbosity, client) in [
            (Verbosity::Low, _Verbosity::Low),
            (Verbosity::Medium, _Verbosity::Medium),
            (Verbosity::High, _Verbosity::High)
        ] {
            assert_eq!(
                format!("{:?}", _Verbosity::from(verbosity)),
                format!("{client:?}")
            );
            assert_eq!(Verbosity::from(client), verbosity);
        }
    }
}
