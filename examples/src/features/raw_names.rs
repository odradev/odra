//! An entry point or an argument may be named with a raw identifier (`r#type`, `r#in`), to use a
//! Rust keyword as its name. Outside Rust the name has no `r#`: the wasm export of `fn r#type` is
//! `type`, so the entry point, its arguments, the schema and the refs are all named `type`, `in`.
use odra::prelude::*;
use odra::ContractRef;

/// A contract whose entry points and arguments are Rust keywords.
#[odra::module]
pub struct RawNames {
    value: Var<u32>
}

#[odra::module]
impl RawNames {
    /// Stores `in` as the value.
    pub fn r#init(&mut self, r#in: u32) {
        self.value.set(r#in);
    }

    /// The stored value.
    pub fn r#type(&self) -> u32 {
        self.value.get_or_default()
    }

    /// Adds `in` to the value, `as` times, and returns it.
    pub fn r#match(&mut self, r#in: u32, r#as: Option<u32>) -> u32 {
        let value = self.r#type() + r#in * r#as.unwrap_or(1);
        self.value.set(value);
        value
    }

    /// Calls [RawNamesExt::r#match] of the contract at `ref`.
    pub fn r#loop(&self, r#ref: Address, r#in: u32) -> u32 {
        RawNamesExtContractRef::new(self.env(), r#ref).r#match(r#in, None)
    }
}

/// The interface of [RawNames] seen as an external contract.
#[odra::external_contract]
pub trait RawNamesExt {
    /// See [RawNames::r#type].
    fn r#type(&self) -> u32;
    /// See [RawNames::r#match].
    fn r#match(&mut self, r#in: u32, r#as: Option<u32>) -> u32;
}

#[cfg(test)]
mod tests {
    use super::{RawNames, RawNamesExtHostRef, RawNamesInitArgs};
    use odra::casper_types::runtime_args;
    use odra::contract_def::HasEntrypoints;
    use odra::host::{Deployer, HostRef};
    use odra::prelude::*;
    use odra::CallDef;

    #[test]
    fn raw_names_are_called_without_the_prefix() {
        let env = odra_test::env();
        let mut contract = RawNames::deploy(&env, RawNamesInitArgs { r#in: 5 });
        assert_eq!(contract.r#type(), 5);
        assert_eq!(contract.r#match(2, Some(3)), 11);
        assert_eq!(contract.r#match(1, None), 12);

        // The entry point and its arguments, as a caller outside Rust names them.
        let call = CallDef::new(
            "match",
            true,
            runtime_args! { "in" => 10u32, "as" => Some(2u32) }
        );
        assert_eq!(env.call_contract::<u32>(contract.address(), call), Ok(32));
    }

    #[test]
    fn the_entry_points_are_named_without_the_prefix() {
        let entry_points = RawNames::entrypoints();
        let names = entry_points
            .iter()
            .map(|ep| ep.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["init", "type", "match", "loop"]);
        let args = entry_points[2]
            .args
            .iter()
            .map(|arg| arg.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(args, vec!["in", "as"]);
    }

    #[test]
    fn raw_names_of_an_external_contract_are_called_without_the_prefix() {
        let env = odra_test::env();
        let caller = RawNames::deploy(&env, RawNamesInitArgs { r#in: 0 });
        let callee = RawNames::deploy(&env, RawNamesInitArgs { r#in: 1 });

        assert_eq!(caller.r#loop(callee.address(), 4), 5);

        let mut external = RawNamesExtHostRef::new(callee.address(), env.clone());
        assert_eq!(external.r#match(2, Some(2)), 9);
        assert_eq!(external.r#type(), 9);
    }
}
