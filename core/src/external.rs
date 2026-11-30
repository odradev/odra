use core::{
    cell::OnceCell,
    ops::{Deref, DerefMut}
};

use crate::{contract_env::ContractRef, prelude::*};
use crate::{
    module::{ModuleComponent, ModulePrimitive},
    ContractEnv
};
use alloc::rc::Rc;

/// A module component that is a reference to an external contract.
///
/// # Example
///
/// ```ignore
/// use core::ops::DerefMut;
/// use odra::{Address, External, prelude::*};
///
/// #[odra::module]
/// pub struct Contract {
///     ext: odra::External<SetterGetterContractRef>
/// }
///
/// #[odra::module]
/// impl Contract {
///     pub fn init(&mut self, address: Address) {
///         self.ext.set(address);
///     }
///
///     /// If a contract implements the set() method, you can't use
///     /// the deref coercion mechanism, so you call the `External::set()` method.
///     /// In this case you need to dereference the contract explicitly:
///     pub fn set(&mut self, value: bool) {
///         self.ext.deref_mut().set(value);
///         // or
///         // DerefMut::deref_mut(&mut self.ext).set(value);
///     }
///
///     /// For any other method, you can use the deref coercion mechanism, and call
///     /// the method directly on the external instance:
///     pub fn get(&self) -> bool {
///         self.ext.get()
///     }
/// }
///
/// #[odra::external_contract]
/// pub trait SetterGetter {
///     fn set(&mut self, value: bool);
///     fn get(&self) -> bool;
/// }
/// ```
pub struct External<T: ContractRef> {
    env: Rc<ContractEnv>,
    value: Var<Address>,
    contract_ref: OnceCell<T>
}

impl<T: ContractRef> ModuleComponent for External<T> {
    /// Creates a new instance of `External` with the given environment and index.
    fn instance(env: Rc<ContractEnv>, index: u8) -> Self {
        Self {
            env: env.clone(),
            value: Var::instance(env, index),
            contract_ref: OnceCell::new()
        }
    }
}

impl<T: ContractRef> ModulePrimitive for External<T> {}

impl<T: ContractRef> External<T> {
    /// Sets the address of the external contract.
    pub fn set(&mut self, address: Address) {
        self.value.set(address);
    }

    fn contract_ref_mut(&mut self) -> &mut T {
        if self.contract_ref.get().is_none() {
            let _ = self.contract_ref();
        }
        self.contract_ref
            .get_mut()
            .expect("initialized by contract_ref() above")
    }

    fn contract_ref(&self) -> &T {
        self.contract_ref.get_or_init(|| {
            let address = self
                .value
                .get_or_revert_with(ExecutionError::MissingAddress);
            T::new(self.env.clone(), address)
        })
    }
}

impl<T: ContractRef> Deref for External<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.contract_ref()
    }
}

impl<T: ContractRef> DerefMut for External<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.contract_ref_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::casper_types::U512;
    use crate::test_context::{contract, key_of, memory_env};

    struct Ref {
        address: Address
    }

    impl ContractRef for Ref {
        fn new(_env: Rc<ContractEnv>, address: Address) -> Self {
            Self { address }
        }

        fn address(&self) -> &Address {
            &self.address
        }

        fn with_tokens(&self, _tokens: U512) -> Self {
            Self {
                address: self.address
            }
        }
    }

    #[test]
    fn set_stores_the_address_of_the_contract_ref() {
        let (env, _) = memory_env();
        let mut external = External::<Ref>::instance(env.clone(), 1);
        external.set(contract(4));

        assert_eq!(*external.address(), contract(4));
        let stored = External::<Ref>::instance(env, 1);
        assert_eq!(*stored.address(), contract(4));
    }

    #[test]
    #[should_panic(expected = "MissingAddress")]
    fn an_unset_external_reverts_with_missing_address() {
        let (env, _) = memory_env();
        let external = External::<Ref>::instance(env, 1);
        let _ = external.address();
    }

    #[test]
    fn the_first_access_can_be_mutable() {
        let (env, _) = memory_env();
        let mut external = External::<Ref>::instance(env, 1);
        external.set(contract(4));

        let contract_ref: &mut Ref = &mut external;

        assert_eq!(*contract_ref.address(), contract(4));
    }

    /// Storage layout: the address is stored like a Var at the field's own index.
    #[test]
    fn storage_layout_is_stable() {
        let (env, ctx) = memory_env();
        let mut external = External::<Ref>::instance(env, 1);
        external.set(contract(4));

        let values = ctx.borrow().values.borrow().clone();
        assert_eq!(
            values.keys().collect::<Vec<_>>(),
            vec![&key_of(&[0, 0, 0, 1])]
        );
    }
}
