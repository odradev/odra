use core::ops::Range;

use alloc::rc::Rc;
use casper_types::{
    bytesrepr::{FromBytes, ToBytes},
    CLTyped
};

use crate::{
    module::{ModuleComponent, ModulePrimitive, Revertible},
    prelude::*,
    CollectionError, ContractEnv
};

/// Data structure for an indexed, iterable collection.
pub struct List<T> {
    env: Rc<ContractEnv>,
    index: u8,
    values: Mapping<u32, T>,
    current_index: Var<u32>
}

impl<T> List<T> {
    /// Returns the ContractEnv.
    pub fn env(&self) -> ContractEnv {
        self.env.child(self.index)
    }
}

impl<T> ModuleComponent for List<T> {
    fn instance(env: Rc<ContractEnv>, index: u8) -> Self {
        Self {
            env: env.clone(),
            index,
            values: Mapping::instance(env.child(index).into(), 0),
            current_index: Var::instance(env.child(index).into(), 1)
        }
    }
}

impl<T> Revertible for List<T> {
    fn revert<E: Into<OdraError>>(&self, e: E) -> ! {
        self.env.revert(e)
    }
}

impl<T> ModulePrimitive for List<T> {}

impl<T> List<T> {
    /// Checks if the collection is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Gets the collection length.
    pub fn len(&self) -> u32 {
        self.current_index.get_or_default()
    }
}

impl<T: FromBytes + CLTyped> List<T> {
    /// Reads collection's n-th value from the storage or returns `None`.
    ///
    /// An index at or past [`len`](Self::len) is `None`, also where [`pop`](Self::pop) left the
    /// popped value in the storage.
    pub fn get(&self, index: u32) -> Option<T> {
        if index < self.len() {
            self.values.get(&index)
        } else {
            None
        }
    }
}

impl<T: ToBytes + FromBytes + CLTyped> List<T> {
    /// Pushes the `value` to the storage.
    pub fn push(&mut self, value: T) {
        let next_index = self.len();
        self.values.set(&next_index, value);
        self.current_index.set(next_index + 1);
    }

    /// Replaces the current value with the `value` and returns it.
    pub fn replace(&mut self, index: u32, value: T) -> T {
        if index >= self.len() {
            self.env.revert(CollectionError::IndexOutOfBounds);
        }

        let prev_value = self.values.get(&index).unwrap_or_revert(self);
        self.values.set(&index, value);
        prev_value
    }

    /// Pops the last value from the storage or returns `None`.
    pub fn pop(&mut self) -> Option<T> {
        let next_index = self.len();
        if next_index == 0 {
            return None;
        }
        let last = next_index - 1;
        let value = self.values.get(&last).unwrap_or_revert(self);
        self.current_index.set(last);
        Some(value)
    }

    /// Returns an iterator.
    pub fn iter(&self) -> ListIter<'_, T> {
        ListIter::new(self)
    }
}

/// An iterator over the elements of a `List`.
///
/// This struct is created by the [`iter`] method on [`List`]. See its documentation for more.
///
/// [`iter`]: struct.List.html#method.iter
/// [`List`]: struct.List.html
pub struct ListIter<'a, T> {
    list: &'a List<T>,
    range: Range<u32>
}

impl<'a, T> ListIter<'a, T> {
    /// Returns a new instance of Iter.
    fn new(list: &'a List<T>) -> Self {
        Self {
            list,
            range: Range {
                start: 0,
                end: list.len()
            }
        }
    }

    /// Returns number of elements left to iterate.
    fn remaining(&self) -> usize {
        (self.range.end - self.range.start) as usize
    }
}

impl<T> core::iter::Iterator for ListIter<'_, T>
where
    T: ToBytes + FromBytes + CLTyped
{
    type Item = T;

    fn next(&mut self) -> Option<Self::Item> {
        <Self as Iterator>::nth(self, 0)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.remaining();
        (remaining, Some(remaining))
    }

    fn count(self) -> usize {
        self.remaining()
    }

    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        let index = self.range.nth(n)?;
        self.list.get(index)
    }
}

impl<T> core::iter::ExactSizeIterator for ListIter<'_, T> where T: ToBytes + FromBytes + CLTyped {}

impl<T> core::iter::FusedIterator for ListIter<'_, T> where T: ToBytes + FromBytes + CLTyped {}

impl<T> core::iter::DoubleEndedIterator for ListIter<'_, T>
where
    T: ToBytes + FromBytes + CLTyped
{
    fn next_back(&mut self) -> Option<Self::Item> {
        let index = self.range.nth_back(0)?;
        self.list.get(index)
    }
}

impl<T: ToBytes + FromBytes + CLTyped + Default> List<T> {
    /// Reads `key` from the storage or the default value is returned.
    pub fn get_or_default(&self, index: u32) -> T {
        self.get(index).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract_context::MockContractContext;
    use alloc::collections::BTreeMap;
    use casper_types::bytesrepr::Bytes;
    use core::cell::RefCell;
    use std::sync::{Arc, Mutex};

    /// A list on a mocked context that keeps the storage in memory.
    fn list() -> List<u32> {
        let storage: Arc<Mutex<BTreeMap<Vec<u8>, Bytes>>> = Default::default();
        let mut ctx = MockContractContext::new();
        ctx.expect_hash().returning(|input| {
            // Any injective-enough mixing does: the keys only have to differ.
            let mut result = [0u8; 32];
            for (i, byte) in input.iter().enumerate() {
                result[i % 32] = result[i % 32].wrapping_mul(31).wrapping_add(*byte);
            }
            result
        });
        let reads = storage.clone();
        ctx.expect_get_value()
            .returning(move |key| reads.lock().unwrap().get(key).cloned());
        ctx.expect_set_value().returning(move |key, value| {
            storage.lock().unwrap().insert(key.to_vec(), value);
        });
        ctx.expect_revert().returning(|error| panic!("{error:?}"));
        let env = Rc::new(ContractEnv::new(Rc::new(RefCell::new(ctx))));
        List::instance(env, 0)
    }

    #[test]
    fn get_reads_the_values_below_the_length() {
        let mut list = list();
        list.push(1);
        list.push(2);

        assert_eq!(list.get(0), Some(1));
        assert_eq!(list.get(1), Some(2));
        assert_eq!(list.get(2), None);
    }

    #[test]
    fn a_popped_value_is_gone() {
        let mut list = list();
        list.push(1);
        list.push(2);

        assert_eq!(list.pop(), Some(2));

        assert_eq!(list.len(), 1);
        assert_eq!(list.get(1), None);
        assert_eq!(list.get_or_default(1), 0);
        assert_eq!(list.iter().collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn a_push_after_a_pop_takes_the_freed_index() {
        let mut list = list();
        list.push(1);
        list.push(2);
        list.pop();

        list.push(3);

        assert_eq!(list.len(), 2);
        assert_eq!(list.get(1), Some(3));
    }
}
