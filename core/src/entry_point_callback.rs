//! A module that contains structs representing entry points and entry point callers.

use casper_types::CLType;

use crate::args::EntrypointArgument;
use crate::call_def::CallDef;
use crate::casper_types::bytesrepr::Bytes;
use crate::{prelude::*, ContractEnv};

/// A function building the [EntryPointsCaller] of a contract, see
/// [EntryPointsCallerProvider::entry_points_caller](crate::host::EntryPointsCallerProvider::entry_points_caller).
pub type EntryPointsCallerFn = fn() -> EntryPointsCaller;

/// A struct representing an entry point caller.
///
/// The caller is used by the host environment to call entry points of a contract.
///
/// It holds a list of entry points and a function pointer that takes a contract environment and
/// a call definition as arguments and returns a result in the form of bytes. The contract
/// environment is supplied by the backend on every call: the caller keeps nothing of the
/// backend, so a backend can store it without owning itself.
#[derive(Clone)]
pub struct EntryPointsCaller {
    f: fn(contract_env: ContractEnv, call_def: CallDef) -> OdraResult<Bytes>,
    entry_points: Vec<EntryPoint>
}

impl EntryPointsCaller {
    /// Creates a new instance of `EntryPointsCaller`.
    ///
    /// # Arguments
    ///
    /// * `entry_points` - A collection of available entry points.
    /// * `f` - A function pointer that performs a call using a given contract environment and a call definition
    ///   and returns a result in the form of bytes.
    ///
    /// # Returns
    ///
    /// A new instance of `EntryPointsCaller`.
    pub fn new(
        entry_points: Vec<EntryPoint>,
        f: fn(contract_env: ContractEnv, call_def: CallDef) -> OdraResult<Bytes>
    ) -> Self {
        EntryPointsCaller { f, entry_points }
    }

    /// Calls the entry point with the given call definition in the given contract environment.
    /// Returns the result of the entry point call in the form of bytes.
    pub fn call(&self, contract_env: ContractEnv, call_def: CallDef) -> OdraResult<Bytes> {
        (self.f)(contract_env, call_def)
    }

    /// The function that runs an entry point in a given contract environment.
    pub fn callback(
        &self
    ) -> fn(contract_env: ContractEnv, call_def: CallDef) -> OdraResult<Bytes> {
        self.f
    }

    /// Returns a reference to the list of entry points.
    pub fn entry_points(&self) -> &[EntryPoint] {
        self.entry_points.as_ref()
    }

    /// Removes an entry point by its name.
    pub fn remove_entry_point(&mut self, name: &str) {
        self.entry_points.retain(|ep| ep.name != name);
    }

    /// Whether the contract has an entry point named `name` (`init`, `upgrade`, `new_contract`...).
    pub fn has_entry_point(&self, name: &str) -> bool {
        self.entry_points.iter().any(|ep| ep.name == name)
    }
}

/// A struct representing an entry point.
#[derive(Clone)]
pub struct EntryPoint {
    /// The name of the entry point.
    pub name: String,
    /// The collection of arguments to the entry point.
    pub args: Vec<Argument>,
    /// A flag indicating whether the entry point is payable.
    pub is_payable: bool,
    /// A flag indicating that the function is `#[odra(offchain)]`: it is not deployed, the host
    /// runs it against the contract's state.
    pub is_offchain: bool
}

impl EntryPoint {
    /// Creates a new instance of `EntryPoint`.
    pub fn new(name: String, args: Vec<Argument>) -> Self {
        Self {
            name,
            args,
            is_payable: false,
            is_offchain: false
        }
    }

    /// Creates a new instance of payable `EntryPoint`.
    pub fn new_payable(name: String, args: Vec<Argument>) -> Self {
        Self {
            name,
            args,
            is_payable: true,
            is_offchain: false
        }
    }

    /// Creates a new instance of an offchain `EntryPoint`, see [EntryPoint::is_offchain].
    pub fn new_offchain(name: String, args: Vec<Argument>) -> Self {
        Self {
            name,
            args,
            is_payable: false,
            is_offchain: true
        }
    }
}

/// A struct representing an argument to entry point.
#[derive(Clone)]
pub struct Argument {
    /// The name of the argument.
    pub name: String,
    /// The type of the argument.
    pub ty: CLType
}

impl Argument {
    /// Creates a new instance of `Argument`.
    pub fn new<T: EntrypointArgument>(name: String) -> Self {
        Self {
            name,
            ty: T::cl_type()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caller() -> EntryPointsCaller {
        EntryPointsCaller::new(
            vec![
                EntryPoint::new(String::from("a"), vec![]),
                EntryPoint::new_payable(String::from("b"), vec![]),
                EntryPoint::new_offchain(String::from("c"), vec![]),
            ],
            |_, _| Ok(Bytes::new())
        )
    }

    #[test]
    fn entry_points_are_found_and_removed_by_name() {
        let mut caller = caller();
        assert!(caller.has_entry_point("b"));
        assert!(!caller.has_entry_point("x"));

        caller.remove_entry_point("b");

        let names: Vec<&str> = caller
            .entry_points()
            .iter()
            .map(|ep| ep.name.as_str())
            .collect();
        assert_eq!(names, vec!["a", "c"]);
        assert!(!caller.has_entry_point("b"));
    }

    #[test]
    fn the_kinds_of_entry_points() {
        let caller = caller();
        let kinds: Vec<(bool, bool)> = caller
            .entry_points()
            .iter()
            .map(|ep| (ep.is_payable, ep.is_offchain))
            .collect();
        assert_eq!(kinds, vec![(false, false), (true, false), (false, true)]);
    }

    #[test]
    fn an_argument_has_the_cl_type_of_its_rust_type() {
        assert_eq!(Argument::new::<u32>(String::from("a")).ty, CLType::U32);
    }
}
