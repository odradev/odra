use crate::arithmetic::{OverflowingAdd, OverflowingSub};
use crate::casper_types::{
    bytesrepr::{FromBytes, ToBytes},
    CLTyped
};
use crate::list::List;
use crate::module::{ModuleComponent, ModulePrimitive};
use crate::prelude::*;
use crate::ContractEnv;
use core::fmt::Debug;

/// Data structure for storing key-value pairs.
pub struct Mapping<K, V> {
    parent_env: Rc<ContractEnv>,
    phantom: core::marker::PhantomData<(K, V)>,
    index: u8
}

impl<K: ToBytes, V> ModuleComponent for Mapping<K, V> {
    /// Creates a new instance of `Mapping` with the given environment and index.
    fn instance(env: Rc<ContractEnv>, index: u8) -> Self {
        Self {
            parent_env: env,
            phantom: core::marker::PhantomData,
            index
        }
    }
}

impl<K: ToBytes, V> Revertible for Mapping<K, V> {
    fn revert<E: Into<OdraError>>(&self, e: E) -> ! {
        self.parent_env.revert(e)
    }
}

impl<K: ToBytes, V> ModulePrimitive for Mapping<K, V> {}

impl<K: ToBytes, V> Mapping<K, V> {
    fn env_for_key(&self, key: &K) -> ContractEnv {
        let mut env = (*self.parent_env).clone();
        let key = key.to_bytes().unwrap_or_default();
        env.add_to_mapping_data(&key);
        env
    }
}

impl<K: ToBytes, V: FromBytes + CLTyped> Mapping<K, V> {
    /// Retrieves the value associated with the given key.
    ///
    /// Returns an `Option<V>` representing the value associated with the key, or `None` if the key is not found.
    pub fn get(&self, key: &K) -> Option<V> {
        let env = self.env_for_key(key);
        Var::<V>::instance(Rc::new(env), self.index).get()
    }
}

impl<K: ToBytes, V: FromBytes + CLTyped + Default> Mapping<K, V> {
    /// Retrieves the value associated with the given key from the mapping.
    /// If the key does not exist, returns the default value of type `V`.
    pub fn get_or_default(&self, key: &K) -> V {
        let env = self.env_for_key(key);
        Var::<V>::instance(Rc::new(env), self.index).get_or_default()
    }
}

impl<K: ToBytes, V: ToBytes + CLTyped> Mapping<K, V> {
    /// Sets the value associated with the given key in the mapping.
    pub fn set(&mut self, key: &K, value: V) {
        let env = self.env_for_key(key);
        Var::<V>::instance(Rc::new(env), self.index).set(value)
    }
}

impl<K: ToBytes, V: Module> Mapping<K, V> {
    /// Retrieves the module associated with the given key.
    ///
    /// A [`SubModule`] instance containing the module associated with the key.
    pub fn module(&self, key: &K) -> SubModule<V> {
        let env = self.env_for_key(key);
        SubModule::instance(Rc::new(env), self.index)
    }
}

impl<K: ToBytes, T> Mapping<K, List<T>> {
    /// Retrieves the [`List`] associated with the given key.
    ///
    /// Each key gets its own, independently-stored `List`: the key is folded into the
    /// storage namespace (the same way `Mapping::env_for_key` namespaces any other
    /// value), so two different keys never share the underlying storage, even though
    /// both lists are addressed using the same `index`.
    ///
    /// `List` cannot itself be a mapping KEY: every accessor here requires
    /// `K: ToBytes`, and `List` is a storage component that deliberately implements
    /// no serialization, so `Mapping<List<T>, V>` fails to compile with
    /// `trait bound List<u32>: ToBytes was not satisfied`.
    pub fn list(&self, key: &K) -> List<T> {
        let env = self.env_for_key(key);
        List::instance(Rc::new(env), self.index)
    }
}

impl<K: ToBytes, V: ToBytes + FromBytes + CLTyped + OverflowingAdd + Default> Mapping<K, V> {
    /// Utility function that gets the current value and adds the passed `value`
    /// and sets the new value to the storage.
    ///
    /// If the operation fails due to overflow, the currently executing contract reverts.
    pub fn add(&mut self, key: &K, value: V) {
        let env = self.env_for_key(key);
        let mut var = Var::<V>::instance(Rc::new(env), self.index);
        var.add(value);
    }
}

impl<
        K: ToBytes,
        V: ToBytes + FromBytes + CLTyped + OverflowingSub + Default + Debug + PartialOrd
    > Mapping<K, V>
{
    /// Utility function that gets the current value and subtracts the passed `value`
    /// and sets the new value to the storage.
    ///
    /// If the operation fails due to overflow, the currently executing contract reverts.
    pub fn subtract(&mut self, key: &K, value: V) {
        let env = self.env_for_key(key);
        let mut var = Var::<V>::instance(Rc::new(env), self.index);
        var.subtract(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_context::{key_of, memory_env};

    struct Counter {
        env: Rc<ContractEnv>,
        value: Var<u32>
    }

    impl Module for Counter {
        fn new(env: Rc<ContractEnv>) -> Self {
            let value = Var::instance(env.clone(), 0);
            Self { env, value }
        }

        fn env(&self) -> Rc<ContractEnv> {
            self.env.clone()
        }
    }

    #[test]
    fn keys_hold_their_own_values() {
        let (env, _) = memory_env();
        let mut mapping = Mapping::<u32, u32>::instance(env, 4);

        mapping.set(&1, 10);
        mapping.set(&2, 20);

        assert_eq!(mapping.get(&1), Some(10));
        assert_eq!(mapping.get(&2), Some(20));
        assert_eq!(mapping.get(&3), None);
        assert_eq!(mapping.get_or_default(&1), 10);
        assert_eq!(mapping.get_or_default(&3), 0);
    }

    /// Storage layout: the packed path of the mapping, then the key's bytes. Written out
    /// literally, so a layout change fails here.
    #[test]
    fn storage_layout_is_stable() {
        let (env, ctx) = memory_env();
        let mut mapping = Mapping::<u32, u32>::instance(env, 4);
        mapping.set(&1, 10);

        let values = ctx.borrow().values.borrow().clone();
        assert_eq!(values.len(), 1);
        let stored = values.get(&key_of(&[0, 0, 0, 4, 1, 0, 0, 0])).unwrap();
        assert_eq!(stored.as_slice(), &10u32.to_le_bytes());
    }

    #[test]
    fn add_and_subtract_per_key() {
        let (env, _) = memory_env();
        let mut mapping = Mapping::<u32, u32>::instance(env, 4);

        mapping.add(&1, 5);
        mapping.add(&1, 2);
        mapping.add(&2, 1);
        mapping.subtract(&1, 3);

        assert_eq!(mapping.get(&1), Some(4));
        assert_eq!(mapping.get(&2), Some(1));
    }

    #[test]
    fn modules_per_key_are_separate_and_stored_under_the_mapping() {
        let (env, ctx) = memory_env();
        let mapping = Mapping::<u32, Counter>::instance(env, 4);

        mapping.module(&1).value.set(7);

        assert_eq!(mapping.module(&1).value.get(), Some(7));
        assert_eq!(mapping.module(&2).value.get(), None);
        // path [4, 0] packs to 0x40, then the key
        let values = ctx.borrow().values.borrow().clone();
        assert!(values.contains_key(&key_of(&[0, 0, 0, 0x40, 1, 0, 0, 0])));
    }

    #[test]
    fn lists_per_key_are_separate_and_stored_under_the_mapping() {
        let (env, ctx) = memory_env();
        let mapping = Mapping::<u32, List<u32>>::instance(env, 4);

        mapping.list(&1).push(7);
        mapping.list(&1).push(8);
        mapping.list(&2).push(9);

        assert_eq!(mapping.list(&1).iter().collect::<Vec<_>>(), vec![7, 8]);
        assert_eq!(mapping.list(&2).iter().collect::<Vec<_>>(), vec![9]);
        // the length of the list under key 1: path [4, 1] packs to 0x41, then the key
        let values = ctx.borrow().values.borrow().clone();
        let len = values.get(&key_of(&[0, 0, 0, 0x41, 1, 0, 0, 0])).unwrap();
        assert_eq!(len.as_slice(), &2u32.to_le_bytes());
    }
}
