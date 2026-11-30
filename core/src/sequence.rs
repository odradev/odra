use crate::module::Revertible;
use crate::prelude::*;
use crate::{
    casper_types::{
        bytesrepr::{FromBytes, ToBytes},
        CLTyped
    },
    module::{ModuleComponent, ModulePrimitive},
    ContractEnv
};
use num_traits::{Num, One, Zero};

/// A module that stores a single value in the storage that can be read or incremented.
pub struct Sequence<T>
where
    T: Num + One + ToBytes + FromBytes + CLTyped
{
    env: Rc<ContractEnv>,
    index: u8,
    value: Var<T>
}

impl<T> Revertible for Sequence<T>
where
    T: Num + One + Zero + Default + Copy + ToBytes + FromBytes + CLTyped
{
    fn revert<E: Into<OdraError>>(&self, e: E) -> ! {
        self.env.revert(e)
    }
}

impl<T> Sequence<T>
where
    T: Num + One + Zero + Default + Copy + ToBytes + FromBytes + CLTyped
{
    /// Returns the current value of the sequence.
    pub fn get_current_value(&self) -> T {
        self.value.get().unwrap_or_default()
    }

    /// Increments the value of the sequence and returns the new value.
    pub fn next_value(&mut self) -> T {
        match self.value.get() {
            None => {
                self.value.set(T::zero());
                T::zero()
            }
            Some(value) => {
                let next = value + T::one();
                self.value.set(next);
                next
            }
        }
    }
}

impl<T: Num + One + Zero + Default + Copy + ToBytes + FromBytes + CLTyped> Sequence<T> {
    /// Returns the ContractEnv.
    pub fn env(&self) -> ContractEnv {
        self.env.child(self.index)
    }
}

/// Implements the `ModuleComponent` trait for the `Sequence` struct.
impl<T: Num + One + Zero + Default + Copy + ToBytes + FromBytes + CLTyped> ModuleComponent
    for Sequence<T>
{
    /// Creates a new instance of `Sequence` with the given environment and index.
    fn instance(env: Rc<ContractEnv>, index: u8) -> Self {
        Self {
            env: env.clone(),
            index,
            value: Var::instance(env.child(index).into(), 0)
        }
    }
}

impl<T: Num + One + Zero + Default + Copy + ToBytes + FromBytes + CLTyped> ModulePrimitive
    for Sequence<T>
{
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_context::{key_of, memory_env};

    #[test]
    fn counts_from_zero() {
        let (env, _) = memory_env();
        let mut seq = Sequence::<u32>::instance(env, 1);
        assert_eq!(seq.get_current_value(), 0);

        assert_eq!(seq.next_value(), 0);
        assert_eq!(seq.next_value(), 1);
        assert_eq!(seq.next_value(), 2);

        assert_eq!(seq.get_current_value(), 2);
    }

    #[test]
    fn the_env_of_a_sequence_is_its_own_field() {
        let (env, _) = memory_env();
        let seq = Sequence::<u32>::instance(env, 1);
        assert_eq!(seq.env().index_bytes(), vec![0, 0, 0, 1]);
    }

    /// Storage layout: the value is field 0 under the sequence's own path. Written out
    /// literally, so a layout change fails here.
    #[test]
    fn storage_layout_is_stable() {
        let (env, ctx) = memory_env();
        let mut seq = Sequence::<u32>::instance(env, 1);
        seq.next_value();

        let values = ctx.borrow().values.borrow().clone();
        // path [1, 0] packs to 0x10
        assert_eq!(
            values.keys().collect::<Vec<_>>(),
            vec![&key_of(&[0, 0, 0, 0x10])]
        );
    }
}
