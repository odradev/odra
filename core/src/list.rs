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
    pub fn get(&self, index: u32) -> Option<T> {
        self.values.get(&index)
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
    use crate::test_context::{key_of, memory_env, MemoryContext};

    fn list() -> (List<u32>, Rc<RefCell<MemoryContext>>) {
        let (env, ctx) = memory_env();
        (List::instance(env, 3), ctx)
    }

    fn list_of(values: &[u32]) -> List<u32> {
        let (mut list, _) = list();
        for value in values {
            list.push(*value);
        }
        list
    }

    #[test]
    fn push_appends_and_counts() {
        let (mut list, _) = list();
        assert!(list.is_empty());
        assert_eq!(list.len(), 0);

        list.push(10);
        list.push(20);

        assert!(!list.is_empty());
        assert_eq!(list.len(), 2);
        assert_eq!(list.get(0), Some(10));
        assert_eq!(list.get(1), Some(20));
        assert_eq!(list.get(2), None);
        assert_eq!(list.get_or_default(2), 0);
        assert_eq!(list.get_or_default(1), 20);
    }

    /// Storage layout: the length is field 1 and the values field 0 of the list's own path,
    /// a value keyed by its `u32` index. Written out literally, so a layout change fails here.
    #[test]
    fn storage_layout_is_stable() {
        let (mut list, ctx) = list();
        list.push(7);

        let values = ctx.borrow().values.borrow().clone();
        // path [3, 1] packs to 0x31
        let len_key = key_of(&[0, 0, 0, 0x31]);
        // path [3, 0] packs to 0x30, then the index 0 as u32 little endian
        let value_key = key_of(&[0, 0, 0, 0x30, 0, 0, 0, 0]);
        assert_eq!(values.len(), 2);
        assert_eq!(
            values.get(&len_key).unwrap().as_slice(),
            &1u32.to_le_bytes()
        );
        assert_eq!(
            values.get(&value_key).unwrap().as_slice(),
            &7u32.to_le_bytes()
        );
    }

    #[test]
    fn replace_stores_the_new_value_and_returns_the_old_one() {
        let mut list = list_of(&[1, 2, 3]);

        assert_eq!(list.replace(1, 5), 2);

        assert_eq!(list.get(0), Some(1));
        assert_eq!(list.get(1), Some(5));
        assert_eq!(list.get(2), Some(3));
        assert_eq!(list.len(), 3);
    }

    #[test]
    #[should_panic(expected = "IndexOutOfBounds")]
    fn replace_at_len_reverts_with_index_out_of_bounds() {
        let mut list = list_of(&[1]);
        list.replace(1, 5);
    }

    #[test]
    fn pop_returns_the_last_value_and_shrinks() {
        let mut list = list_of(&[1, 2, 3]);

        assert_eq!(list.pop(), Some(3));
        assert_eq!(list.len(), 2);
        assert_eq!(list.pop(), Some(2));
        assert_eq!(list.pop(), Some(1));
        assert!(list.is_empty());
        assert_eq!(list.pop(), None);
    }

    #[test]
    fn iter_visits_every_value_in_order() {
        let list = list_of(&[1, 2, 3]);

        assert_eq!(list.iter().collect::<Vec<_>>(), vec![1, 2, 3]);
        assert_eq!(list.iter().rev().collect::<Vec<_>>(), vec![3, 2, 1]);
        assert_eq!(list.iter().count(), 3);
        assert_eq!(list.iter().len(), 3);
        assert_eq!(list.iter().size_hint(), (3, Some(3)));
        assert_eq!(list.iter().nth(1), Some(2));
    }

    #[test]
    fn iter_from_both_ends_meets_in_the_middle() {
        let list = list_of(&[1, 2, 3]);
        let mut iter = list.iter();

        assert_eq!(iter.next_back(), Some(3));
        assert_eq!(iter.next(), Some(1));
        assert_eq!(iter.size_hint(), (1, Some(1)));
        assert_eq!(iter.next_back(), Some(2));
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next_back(), None);
    }

    #[test]
    fn the_env_of_a_list_is_its_own_field() {
        let (list, _) = list();
        assert_eq!(list.env().index_bytes(), vec![0, 0, 0, 3]);
    }
}
