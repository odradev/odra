//! This module provides types and traits for working with entrypoint arguments.

use crate::{contract_def::Argument, prelude::*, ContractEnv};
use casper_types::{
    bytesrepr::{FromBytes, ToBytes},
    CLType, CLTyped, Parameter, RuntimeArgs
};

/// A type that represents an entrypoint arg that may or may not be present.
#[derive(Default, Debug, Clone)]
pub enum Maybe<T> {
    /// A value is present.
    Some(T),
    /// No value is present.
    #[default]
    None
}

impl<T> Maybe<T> {
    /// Returns `true` if the value is present.
    pub fn is_some(&self) -> bool {
        matches!(self, Maybe::Some(_))
    }

    /// Returns `true` if the value is not present.
    pub fn is_none(&self) -> bool {
        matches!(self, Maybe::None)
    }

    /// Unwraps the value.
    /// If the value is not present, the contract reverts with an `ExecutionError::UnwrapError`.
    pub fn unwrap(self, env: &ContractEnv) -> T {
        match self {
            Maybe::Some(value) => value,
            Maybe::None => env.revert(ExecutionError::UnwrapError)
        }
    }

    /// Unwraps the value or returns the default value.
    pub fn unwrap_or(self, default: T) -> T {
        match self {
            Maybe::Some(value) => value,
            Maybe::None => default
        }
    }
}

impl<T: Default> Maybe<T> {
    /// Unwraps the value or returns the default value.
    pub fn unwrap_or_default(self) -> T {
        match self {
            Maybe::Some(value) => value,
            Maybe::None => T::default()
        }
    }
}

impl<T: ToBytes> ToBytes for Maybe<T> {
    fn to_bytes(&self) -> Result<Vec<u8>, casper_types::bytesrepr::Error> {
        match self {
            Maybe::Some(value) => value.to_bytes(),
            Maybe::None => Ok(Vec::new())
        }
    }

    fn serialized_length(&self) -> usize {
        match self {
            Maybe::Some(value) => value.serialized_length(),
            Maybe::None => 0
        }
    }
}

impl<T: FromBytes> FromBytes for Maybe<T> {
    fn from_bytes(bytes: &[u8]) -> Result<(Self, &[u8]), casper_types::bytesrepr::Error> {
        let res = T::from_bytes(bytes);
        if let Ok((value, rem)) = res {
            Ok((Maybe::Some(value), rem))
        } else {
            Ok((Maybe::None, bytes))
        }
    }

    fn from_vec(bytes: Vec<u8>) -> Result<(Self, Vec<u8>), casper_types::bytesrepr::Error> {
        Self::from_bytes(bytes.as_slice()).map(|(x, remainder)| (x, Vec::from(remainder)))
    }
}

/// A trait for types that can be used as entrypoint arguments.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be an entry point argument",
    label = "not an entry point argument type",
    note = "an argument type is serializable and has a `CLType`: a Casper type, a type from `odra::prelude`, or a struct or enum with `#[odra::odra_type]`"
)]
pub trait EntrypointArgument: Sized {
    /// Returns `true` if the argument is required.
    fn is_required() -> bool;
    /// Returns the CLType of the argument.
    fn cl_type() -> CLType;
    /// Inserts the argument into the runtime args.
    fn insert_runtime_arg(self, name: &str, args: &mut RuntimeArgs);
    /// Unwraps the argument from an Option.
    fn unwrap(value: Option<Self>, env: &ContractEnv) -> Self;
}

impl<T: CLTyped + ToBytes> EntrypointArgument for Maybe<T> {
    fn is_required() -> bool {
        false
    }

    fn cl_type() -> CLType {
        T::cl_type()
    }

    fn insert_runtime_arg(self, name: &str, args: &mut RuntimeArgs) {
        if let Maybe::Some(v) = self {
            let _ = args.insert(name, v);
        }
    }

    fn unwrap(value: Option<Self>, _env: &ContractEnv) -> Self {
        match value {
            Some(v) => v,
            None => Maybe::None
        }
    }
}

impl<T: CLTyped + ToBytes> EntrypointArgument for T {
    fn is_required() -> bool {
        true
    }

    fn cl_type() -> CLType {
        T::cl_type()
    }

    fn insert_runtime_arg(self, name: &str, args: &mut RuntimeArgs) {
        let _ = args.insert(name, self);
    }

    fn unwrap(value: Option<Self>, env: &ContractEnv) -> Self {
        match value {
            Some(v) => v,
            None => env.revert(ExecutionError::UnwrapError)
        }
    }
}

/// A type representing arguments for batch upgrading child contracts.
pub struct BatchUpgradeArgs<T: Into<casper_types::RuntimeArgs>>(BTreeMap<String, T>);

impl<T: Into<casper_types::RuntimeArgs>> From<BTreeMap<String, T>> for BatchUpgradeArgs<T> {
    fn from(val: BTreeMap<String, T>) -> Self {
        BatchUpgradeArgs(val)
    }
}

impl<T: Into<casper_types::RuntimeArgs>> EntrypointArgument for BatchUpgradeArgs<T> {
    fn is_required() -> bool {
        true
    }

    fn cl_type() -> CLType {
        CLType::Map {
            key: Box::new(CLType::String),
            value: Box::new(CLType::List(Box::new(CLType::U8)))
        }
    }

    fn insert_runtime_arg(self, name: &str, args: &mut RuntimeArgs) {
        let mut args_map: BTreeMap<String, casper_types::bytesrepr::Bytes> = Default::default();
        for (contract, v) in self.0 {
            let rt: RuntimeArgs = v.into();
            let bytes = ToBytes::to_bytes(&rt)
                .expect("serializing RuntimeArgs can only fail when out of memory");
            args_map.insert(
                contract.to_string(),
                casper_types::bytesrepr::Bytes::from(bytes)
            );
        }
        let _ = args.insert(name, args_map);
    }

    fn unwrap(value: Option<Self>, env: &ContractEnv) -> Self {
        match value {
            Some(v) => v,
            None => env.revert(ExecutionError::UnwrapError)
        }
    }
}

/// Returns a Casper entrypoint argument representation.
/// If the parameter is not required, it returns `None`.
pub fn parameter<T: EntrypointArgument>(name: &str) -> Option<Parameter> {
    match T::is_required() {
        true => Some(Parameter::new(name, T::cl_type())),
        false => None
    }
}

/// Returns an Odra's entrypoint argument representation.
pub fn odra_argument<T: EntrypointArgument>(name: &str) -> Argument {
    Argument {
        name: name.to_string(),
        ty: T::cl_type(),
        is_ref: false,
        is_slice: false,
        is_required: T::is_required()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract_context::MockContractContext;
    use casper_types::U256;

    #[test]
    fn test_maybe() {
        let some = Maybe::Some(1);
        let none: Maybe<u32> = Maybe::None;

        let ctx = MockContractContext::new();
        let env = ContractEnv::new(Rc::new(RefCell::new(ctx)));

        assert!(some.is_some());
        assert!(!some.is_none());
        assert_eq!(some.clone().unwrap(&env), 1);
        assert_eq!(some.unwrap_or_default(), 1);

        assert!(!none.is_some());
        assert!(none.is_none());
        assert_eq!(none.unwrap_or_default(), 0);
    }

    #[test]
    #[should_panic(expected = "revert")]
    fn unwrap_on_none() {
        let none: Maybe<u32> = Maybe::None;
        let mut ctx = MockContractContext::new();
        ctx.expect_revert().returning(|_| panic!("revert"));
        let env = ContractEnv::new(Rc::new(RefCell::new(ctx)));

        none.unwrap(&env);
    }

    #[test]
    fn test_into_args() {
        let args = [
            odra_argument::<Maybe<u32>>("arg1"),
            odra_argument::<U256>("arg2"),
            odra_argument::<Option<String>>("arg3")
        ];

        assert_eq!(args.len(), 3);
    }

    #[test]
    fn test_into_casper_parameters() {
        let params = [
            parameter::<Maybe<u32>>("arg1"),
            parameter::<Option<u32>>("arg2"),
            parameter::<Maybe<Option<u32>>>("arg3"),
            parameter::<Address>("arg4")
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();

        assert_eq!(params.len(), 2);
    }

    #[test]
    fn maybe_none_is_no_bytes_at_all() {
        let none: Maybe<u32> = Maybe::None;
        assert_eq!(none.to_bytes().unwrap(), Vec::<u8>::new());
        assert_eq!(none.serialized_length(), 0);

        let some = Maybe::Some(5u32);
        assert_eq!(some.to_bytes().unwrap(), 5u32.to_bytes().unwrap());
        assert_eq!(some.serialized_length(), 4);
    }

    #[test]
    fn maybe_from_bytes_that_do_not_parse_is_none_and_keeps_the_bytes() {
        let (value, rest) = Maybe::<u32>::from_bytes(&[1]).unwrap();
        assert!(value.is_none());
        assert_eq!(rest, &[1]);

        let (value, rest) = Maybe::<u32>::from_bytes(&[5, 0, 0, 0, 9]).unwrap();
        assert_eq!(value.unwrap_or(0), 5);
        assert_eq!(rest, &[9]);
    }

    #[test]
    fn maybe_unwrap_or() {
        assert_eq!(Maybe::Some(1).unwrap_or(2), 1);
        assert_eq!(Maybe::None.unwrap_or(2), 2);
    }

    #[test]
    fn a_maybe_argument_is_optional() {
        assert!(!<Maybe<u32> as EntrypointArgument>::is_required());
        assert!(!odra_argument::<Maybe<u32>>("a").is_required);
        assert!(odra_argument::<u32>("b").is_required);
        assert_eq!(odra_argument::<u32>("b").ty, CLType::U32);
        assert_eq!(
            parameter::<u32>("b"),
            Some(Parameter::new("b", CLType::U32))
        );
        assert_eq!(parameter::<Maybe<u32>>("a"), None);
    }

    #[test]
    #[should_panic(expected = "UnwrapError")]
    fn unwrapping_maybe_none_reverts_with_unwrap_error() {
        let (env, _) = crate::test_context::memory_env();
        Maybe::<u32>::None.unwrap(&env);
    }

    #[test]
    fn batch_upgrade_args_are_the_runtime_args_of_each_contract_by_name() {
        let mut child_args = RuntimeArgs::new();
        child_args.insert("x", 1u32).unwrap();
        let batch =
            BatchUpgradeArgs::from(BTreeMap::from([(String::from("a"), child_args.clone())]));

        let mut args = RuntimeArgs::new();
        batch.insert_runtime_arg("args", &mut args);

        let map: BTreeMap<String, casper_types::bytesrepr::Bytes> =
            args.get("args").unwrap().clone().into_t().unwrap();
        assert_eq!(
            map,
            BTreeMap::from([(
                String::from("a"),
                casper_types::bytesrepr::Bytes::from(child_args.to_bytes().unwrap())
            )])
        );
    }

    #[test]
    fn only_maybe_some_becomes_a_runtime_arg() {
        let mut args = RuntimeArgs::new();
        Maybe::Some(5u32).insert_runtime_arg("a", &mut args);
        Maybe::<u32>::None.insert_runtime_arg("b", &mut args);

        assert_eq!(args.get("a").unwrap().clone().into_t::<u32>().unwrap(), 5);
        assert!(args.get("b").is_none());
    }

    #[test]
    fn batch_upgrade_args_are_a_map_of_bytes_by_name() {
        assert_eq!(
            <BatchUpgradeArgs<RuntimeArgs> as EntrypointArgument>::cl_type(),
            CLType::Map {
                key: Box::new(CLType::String),
                value: Box::new(CLType::List(Box::new(CLType::U8)))
            }
        );
    }

    #[test]
    fn maybe_from_vec_keeps_the_rest() {
        let (value, rest) = Maybe::<u32>::from_vec(vec![5, 0, 0, 0, 9]).unwrap();
        assert_eq!(value.unwrap_or(0), 5);
        assert_eq!(rest, vec![9]);
    }
}
