use crate::casper_types::{
    bytesrepr::{FromBytes, ToBytes},
    CLTyped
};
use crate::contract_env::ContractEnv;
use crate::module::{ModuleComponent, ModulePrimitive};
use crate::prelude::*;

/// Data structure for storing a single value.
pub struct Var<T> {
    env: Rc<ContractEnv>,
    phantom: core::marker::PhantomData<T>,
    index: u8
}

impl<T> Revertible for Var<T> {
    fn revert<E: Into<OdraError>>(&self, e: E) -> ! {
        self.env.revert(e)
    }
}

impl<T> Var<T> {
    /// Returns the contract environment associated with the variable.
    pub fn env(&self) -> ContractEnv {
        self.env.child(self.index)
    }
}

/// Implements the `ModuleComponent` trait for the `Var` struct.
impl<T> ModuleComponent for Var<T> {
    /// Creates a new instance of `Var` with the given environment and index.
    fn instance(env: Rc<ContractEnv>, index: u8) -> Self {
        Self {
            env,
            phantom: core::marker::PhantomData,
            index
        }
    }
}

impl<T> ModulePrimitive for Var<T> {}

impl<T: FromBytes> Var<T> {
    /// Retrieves the value of the variable.
    ///
    /// Returns `Some(value)` if the variable has a value, or `None` if it is unset.
    pub fn get(&self) -> Option<T> {
        let env = self.env();
        env.get_value(&env.current_key())
    }

    /// Retrieves the value of the variable or reverts with an error.
    ///
    /// If the variable has a value, it is returned. Otherwise, the provided error is reverted.
    pub fn get_or_revert_with<E: Into<OdraError>>(&self, error: E) -> T {
        self.get().unwrap_or_revert_with(self, error)
    }
}

impl<T: FromBytes + Default> Var<T> {
    /// Returns the value of the variable, or the default value of the type if the variable is None.
    pub fn get_or_default(&self) -> T {
        self.get().unwrap_or_default()
    }
}

impl<T: ToBytes + CLTyped> Var<T> {
    /// Sets the value of the variable.
    pub fn set(&mut self, value: T) {
        let env = self.env();
        env.set_value(&env.current_key(), value);
    }
}

impl<V: ToBytes + FromBytes + CLTyped + OverflowingAdd + Default> Var<V> {
    /// Utility function that gets the current value and adds the passed `value`
    /// and sets the new value to the storage.
    ///
    /// If the operation fails due to overflow, the currently executing contract reverts.
    #[inline(always)]
    pub fn add(&mut self, value: V) {
        let env = self.env();
        let key = env.current_key();
        let current_value = env.get_value::<V>(&key).unwrap_or_default();
        let new_value = current_value.overflowing_add(value).unwrap_or_revert(self);
        env.set_value(&key, new_value);
    }
}

impl<V: ToBytes + FromBytes + CLTyped + OverflowingSub + Default> Var<V> {
    /// Utility function that gets the current value and subtracts the passed `value`
    /// and sets the new value to the storage.
    ///
    /// If the operation fails due to overflow, the currently executing contract reverts.
    #[inline(always)]
    pub fn subtract(&mut self, value: V) {
        let env = self.env();
        let key = env.current_key();
        let current_value = env.get_value::<V>(&key).unwrap_or_default();
        let new_value = current_value.overflowing_sub(value).unwrap_or_revert(self);
        env.set_value(&key, new_value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_context::{key_of, memory_env};

    #[test]
    fn set_then_get() {
        let (env, _) = memory_env();
        let mut var = Var::<u32>::instance(env, 2);
        assert_eq!(var.get(), None);
        assert_eq!(var.get_or_default(), 0);

        var.set(9);

        assert_eq!(var.get(), Some(9));
        assert_eq!(var.get_or_default(), 9);
        assert_eq!(var.get_or_revert_with(ExecutionError::UnwrapError), 9);
    }

    /// Storage layout: a var at field 2 of the root is stored under the hash of the
    /// packed path. Written out literally, so a layout change fails here.
    #[test]
    fn storage_layout_is_stable() {
        let (env, ctx) = memory_env();
        let mut var = Var::<u32>::instance(env, 2);
        var.set(9);

        let values = ctx.borrow().values.borrow().clone();
        assert_eq!(values.len(), 1);
        let stored = values.get(&key_of(&[0, 0, 0, 2])).unwrap();
        assert_eq!(stored.as_slice(), &9u32.to_le_bytes());
    }

    #[test]
    fn vars_at_different_indexes_do_not_share_a_value() {
        let (env, _) = memory_env();
        let mut first = Var::<u32>::instance(env.clone(), 1);
        let mut second = Var::<u32>::instance(env, 2);

        first.set(1);
        second.set(2);

        assert_eq!(first.get(), Some(1));
        assert_eq!(second.get(), Some(2));
    }

    #[test]
    fn add_accumulates() {
        let (env, _) = memory_env();
        let mut var = Var::<u32>::instance(env, 0);

        var.add(2);
        var.add(3);

        assert_eq!(var.get(), Some(5));
    }

    #[test]
    fn subtract_takes_the_value_from_the_current_one() {
        let (env, _) = memory_env();
        let mut var = Var::<u32>::instance(env, 0);
        var.set(10);

        var.subtract(3);

        assert_eq!(var.get(), Some(7));
    }

    #[test]
    #[should_panic(expected = "SubtractionOverflow")]
    fn subtract_below_zero_reverts() {
        let (env, _) = memory_env();
        let mut var = Var::<u32>::instance(env, 0);
        var.set(1);

        var.subtract(2);
    }
}
