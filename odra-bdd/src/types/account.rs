use cucumber::Parameter;
use std::{fmt::Display, str::FromStr};

#[derive(Parameter, Debug, Clone, Copy, PartialEq, Eq)]
#[param(regex = r"[A-Za-z]+", name = "account")]
pub struct Account {
    account_id: usize
}

impl FromStr for Account {
    type Err = String;

    fn from_str(s: &str) -> core::result::Result<Self, Self::Err> {
        match s {
            "Owner" => Ok(Account { account_id: 0 }),
            "Alice" => Ok(Account { account_id: 1 }),
            "Bob" => Ok(Account { account_id: 2 }),
            "Charlie" => Ok(Account { account_id: 3 }),
            "Dave" => Ok(Account { account_id: 4 }),
            "Eve" => Ok(Account { account_id: 5 }),
            _ => Err(format!("Unknown account: {}", s))
        }
    }
}

impl Account {
    pub fn account_id(&self) -> usize {
        self.account_id
    }

    pub const ALICE: Account = Account { account_id: 1 };
    pub const BOB: Account = Account { account_id: 2 };
    pub const CHARLIE: Account = Account { account_id: 3 };
    pub const DAVE: Account = Account { account_id: 4 };
    pub const EVE: Account = Account { account_id: 5 };
    pub const OWNER: Account = Account { account_id: 0 };
}

impl Display for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self.account_id {
                0 => "Owner",
                1 => "Alice",
                2 => "Bob",
                3 => "Charlie",
                4 => "Dave",
                5 => "Eve",
                _ => "Unknown"
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_constants_and_ids_agree() {
        let accounts = [
            ("Owner", Account::OWNER, 0),
            ("Alice", Account::ALICE, 1),
            ("Bob", Account::BOB, 2),
            ("Charlie", Account::CHARLIE, 3),
            ("Dave", Account::DAVE, 4),
            ("Eve", Account::EVE, 5)
        ];
        for (name, constant, id) in accounts {
            let parsed = Account::from_str(name).unwrap();
            assert_eq!(parsed, constant, "{name}");
            assert_eq!(parsed.account_id(), id, "{name}");
            assert_eq!(parsed.to_string(), name);
        }
    }

    #[test]
    fn an_id_without_a_name_displays_as_unknown() {
        assert_eq!(Account { account_id: 6 }.to_string(), "Unknown");
    }

    #[test]
    fn an_unknown_name_is_an_error() {
        assert_eq!(
            Account::from_str("Mallory"),
            Err("Unknown account: Mallory".to_string())
        );
    }
}
