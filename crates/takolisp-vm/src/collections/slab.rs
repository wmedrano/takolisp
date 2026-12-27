use std::{
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
};

/// Contiguous storage for objects addressed by [`Handle<T>`].
#[derive(Clone, Debug)]
pub struct Slab<T> {
    slots: Vec<Slot<T>>,
    free_idx: Option<u32>,
}

#[derive(Clone, Debug)]
struct Slot<T> {
    generation: u32,
    entry: Entry<T>,
}

#[derive(Clone, Debug)]
enum Entry<T> {
    Occupied(T),
    Empty(Option<u32>),
}

/// Error returned by [`Slab::get`] and [`Slab::get_mut`] when a handle is invalid or stale.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct InvalidHandle;

/// Error returned by [`Slab::insert`] when the slab cannot hold any more entries.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SlabOverflow;

impl<T> Slab<T> {
    /// Insert `value` onto the Slab and return its handle.
    #[inline]
    pub fn insert(&mut self, value: T) -> Result<Handle<T>, SlabOverflow> {
        if let Some(idx) = self.free_idx
            && let Some(slot) = self.slots.get_mut(idx as usize)
            && let Entry::Empty(next_idx) = slot.entry
        {
            self.free_idx = next_idx;
            let handle = Handle::new(idx, slot.generation);
            slot.entry = Entry::Occupied(value);
            return Ok(handle);
        }

        let idx = u32::try_from(self.slots.len()).map_err(|_| {
            std::hint::cold_path();
            SlabOverflow
        })?;
        let generation = 0;
        self.slots.push(Slot {
            generation,
            entry: Entry::Occupied(value),
        });
        Ok(Handle::new(idx, generation))
    }

    /// Get a value for the given handle.
    ///
    /// Returns an error if the handle has been removed.
    #[inline]
    pub fn get(&self, handle: Handle<T>) -> Result<&T, InvalidHandle> {
        if let Some(slot) = self.slots.get(handle.index as usize)
            && let Entry::Occupied(value) = &slot.entry
            && slot.generation == handle.generation
        {
            Ok(value)
        } else {
            std::hint::cold_path();
            Err(InvalidHandle)
        }
    }

    /// Get a mutable reference to a value for the given handle.
    ///
    /// Returns an error if the handle has been removed.
    #[inline]
    pub fn get_mut(&mut self, handle: Handle<T>) -> Result<&mut T, InvalidHandle> {
        if let Some(slot) = self.slots.get_mut(handle.index as usize)
            && let Entry::Occupied(value) = &mut slot.entry
            && slot.generation == handle.generation
        {
            Ok(value)
        } else {
            std::hint::cold_path();
            Err(InvalidHandle)
        }
    }

    /// Remove `handle` from the Slab.
    ///
    /// Returns `None` if the handle is no longer valid.
    pub fn remove(&mut self, handle: Handle<T>) -> Option<T> {
        let slot = self.slots.get_mut(handle.index as usize)?;
        if slot.generation != handle.generation {
            std::hint::cold_path();
            return None;
        }
        match std::mem::replace(&mut slot.entry, Entry::Empty(self.free_idx)) {
            Entry::Occupied(v) => {
                slot.generation = slot.generation.wrapping_add(1);
                self.free_idx = Some(handle.index);
                Some(v)
            }
            empty @ Entry::Empty(_) => {
                slot.entry = empty;
                std::hint::cold_path();
                None
            }
        }
    }

    /// Iterate over all elements by handle and value.
    pub fn iter(&self) -> impl Iterator<Item = (Handle<T>, &T)> {
        self.slots
            .iter()
            .enumerate()
            .flat_map(|(idx, slot)| match &slot.entry {
                Entry::Occupied(v) => Some((Handle::new(idx as u32, slot.generation), v)),
                Entry::Empty(_) => None,
            })
    }

    /// Get the number of slots in the Slab.
    ///
    /// This count is greater than or equal to the number of live elements in the Slab.
    pub fn slots_count(&self) -> usize {
        self.slots.len()
    }

    /// Keep all elements that pass `should_keep` predicate.
    ///
    /// Other elements will be removed.
    pub fn retain(&mut self, should_keep: impl Fn(Handle<T>) -> bool) {
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            if matches!(slot.entry, Entry::Empty(_)) {
                continue;
            }
            let handle = Handle::new(idx as u32, slot.generation);
            if !should_keep(handle) {
                slot.generation = slot.generation.wrapping_add(1);
                let removed = std::mem::replace(&mut slot.entry, Entry::Empty(self.free_idx));
                self.free_idx = Some(handle.index);
                drop(removed);
            }
        }
    }
}

impl<T> Default for Slab<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free_idx: None,
        }
    }
}

/// Compact, 8-byte [`Copy`] handle referencing an object stored in a [`Slab<T>`].
pub struct Handle<T> {
    index: u32,
    generation: u32,
    _marker: PhantomData<fn() -> T>,
}

impl<T> Handle<T> {
    const fn new(index: u32, generation: u32) -> Self {
        Self {
            index,
            generation,
            _marker: PhantomData,
        }
    }

    pub(crate) const fn index(self) -> u32 {
        self.index
    }
}

impl<T> Copy for Handle<T> {}

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && self.generation == other.generation
    }
}

impl<T> Eq for Handle<T> {}

impl<T> Hash for Handle<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.index.hash(state);
        self.generation.hash(state);
    }
}

impl<T> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Handle(#{}:{})", self.index, self.generation)
    }
}

impl fmt::Display for SlabOverflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("slab overflow")
    }
}

impl std::error::Error for SlabOverflow {}

impl fmt::Display for InvalidHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid handle")
    }
}

impl std::error::Error for InvalidHandle {}

#[cfg(test)]
mod tests {
    use smol_str::SmolStr;

    use super::*;

    #[test]
    fn handle_is_8_bytes_and_copy() {
        fn assert_copy<T: Copy>() {}
        assert_copy::<Handle<SmolStr>>();
        assert_copy::<Handle<String>>();
        assert_eq!(std::mem::size_of::<Handle<SmolStr>>(), 8);
        assert_eq!(std::mem::size_of::<Handle<String>>(), 8);
    }

    #[test]
    fn empty_slab_iterates_over_no_items() {
        let slab: Slab<SmolStr> = Slab::default();
        assert_eq!(slab.iter().count(), 0);
    }

    #[test]
    fn inserted_items_can_be_retrieved_by_unique_handles() {
        let mut slab: Slab<SmolStr> = Slab::default();
        let a = slab.insert(SmolStr::new("alpha")).unwrap();
        let b = slab.insert(SmolStr::new("beta")).unwrap();
        assert_ne!(a, b);
        assert_eq!(slab.get(a).map(SmolStr::as_str), Ok("alpha"));
        assert_eq!(slab.get(b).map(SmolStr::as_str), Ok("beta"));
    }

    #[test]
    fn mutable_handle_access_updates_stored_value() {
        let mut slab: Slab<SmolStr> = Slab::default();
        let a = slab.insert(SmolStr::new("alpha")).unwrap();
        *slab.get_mut(a).unwrap() = SmolStr::new("updated");
        assert_eq!(slab.get(a).map(SmolStr::as_str), Ok("updated"));
    }

    #[test]
    fn populated_slab_iterates_over_all_handles_and_values() {
        let mut slab: Slab<SmolStr> = Slab::default();
        let a = slab.insert(SmolStr::new("alpha")).unwrap();
        let b = slab.insert(SmolStr::new("beta")).unwrap();
        let items: Vec<_> = slab.iter().map(|(h, s)| (h, s.as_str())).collect();
        assert_eq!(items, vec![(a, "alpha"), (b, "beta")]);
    }

    #[test]
    fn mismatched_generation_handle_returns_invalid_handle_error() {
        let mut slab: Slab<u32> = Slab::default();
        let handle = slab.insert(42).unwrap();
        let stale = Handle::new(handle.index, handle.generation + 1);

        assert_eq!(slab.get(stale), Err(InvalidHandle));
        assert_eq!(slab.get_mut(stale), Err(InvalidHandle));
    }

    #[test]
    fn out_of_bounds_handle_returns_invalid_handle_error() {
        let mut slab: Slab<u32> = Slab::default();
        let oob = Handle::new(99, 0);

        assert_eq!(slab.get(oob), Err(InvalidHandle));
        assert_eq!(slab.get_mut(oob), Err(InvalidHandle));
    }

    #[test]
    fn removing_valid_handle_returns_value_and_invalidates_handle() {
        let mut slab: Slab<SmolStr> = Slab::default();
        let handle = slab.insert(SmolStr::new("alpha")).unwrap();

        assert_eq!(slab.remove(handle), Some(SmolStr::new("alpha")));
        assert_eq!(slab.remove(handle), None);
        assert_eq!(slab.get(handle), Err(InvalidHandle));
        assert_eq!(slab.get_mut(handle), Err(InvalidHandle));
        assert_eq!(slab.iter().count(), 0);
    }

    #[test]
    fn insert_after_remove_reuses_freed_slot_with_incremented_generation() {
        let mut slab: Slab<SmolStr> = Slab::default();
        let first = slab.insert(SmolStr::new("alpha")).unwrap();
        assert_eq!(slab.remove(first), Some(SmolStr::new("alpha")));

        let second = slab.insert(SmolStr::new("beta")).unwrap();
        assert_eq!(slab.slots_count(), 1);
        assert_eq!(second.index, first.index);
        assert_eq!(second.generation, first.generation + 1);
        assert_eq!(slab.get(first), Err(InvalidHandle));
        assert_eq!(slab.get(second).map(SmolStr::as_str), Ok("beta"));
    }

    #[test]
    fn multiple_removals_reuse_all_freed_slots_before_growing() {
        let mut slab: Slab<u32> = Slab::default();
        let a = slab.insert(1).unwrap();
        let b = slab.insert(2).unwrap();
        let c = slab.insert(3).unwrap();
        assert_eq!(slab.slots_count(), 3);

        assert_eq!(slab.remove(a), Some(1));
        assert_eq!(slab.remove(c), Some(3));

        let d = slab.insert(4).unwrap();
        let e = slab.insert(5).unwrap();
        assert_eq!(slab.slots_count(), 3);
        assert_eq!(slab.get(a), Err(InvalidHandle));
        assert_eq!(slab.get(c), Err(InvalidHandle));
        assert_eq!(slab.get(b), Ok(&2));
        assert_eq!(slab.get(d), Ok(&4));
        assert_eq!(slab.get(e), Ok(&5));

        let f = slab.insert(6).unwrap();
        assert_eq!(slab.slots_count(), 4);
        assert_eq!(slab.get(f), Ok(&6));
    }

    #[test]
    fn retain_recycles_removed_slots_and_preserves_existing_free_list() {
        let mut slab: Slab<u32> = Slab::default();
        let a = slab.insert(1).unwrap();
        let b = slab.insert(2).unwrap();
        let c = slab.insert(3).unwrap();
        let d = slab.insert(4).unwrap();

        assert_eq!(slab.remove(a), Some(1));
        slab.retain(|h| h == c);

        assert_eq!(slab.get(b), Err(InvalidHandle));
        assert_eq!(slab.get(d), Err(InvalidHandle));
        assert_eq!(slab.get(c), Ok(&3));
        assert_eq!(slab.iter().count(), 1);

        let e = slab.insert(5).unwrap();
        let f = slab.insert(6).unwrap();
        let g = slab.insert(7).unwrap();
        assert_eq!(slab.slots_count(), 4);
        assert_eq!(slab.get(c), Ok(&3));
        assert_eq!(slab.get(e), Ok(&5));
        assert_eq!(slab.get(f), Ok(&6));
        assert_eq!(slab.get(g), Ok(&7));

        let h = slab.insert(8).unwrap();
        assert_eq!(slab.slots_count(), 5);
        assert_eq!(slab.get(h), Ok(&8));
    }

    #[test]
    fn removing_empty_slot_with_matching_generation_does_not_corrupt_free_list() {
        let mut slab: Slab<u32> = Slab::default();
        let a = slab.insert(1).unwrap();
        let b = slab.insert(2).unwrap();
        let c = slab.insert(3).unwrap();

        assert_eq!(slab.remove(a), Some(1));
        assert_eq!(slab.remove(b), Some(2));

        let forged_head = Handle::new(b.index, b.generation + 1);
        let forged_tail = Handle::new(a.index, a.generation + 1);
        assert_eq!(slab.remove(forged_head), None);
        assert_eq!(slab.remove(forged_tail), None);

        let d = slab.insert(4).unwrap();
        let e = slab.insert(5).unwrap();
        assert_eq!(slab.slots_count(), 3);
        assert_eq!(d, forged_head);
        assert_eq!(e, forged_tail);
        assert_eq!(slab.get(c), Ok(&3));
        assert_eq!(slab.get(d), Ok(&4));
        assert_eq!(slab.get(e), Ok(&5));

        let f = slab.insert(6).unwrap();
        assert_eq!(slab.slots_count(), 4);
        assert_eq!(slab.get(f), Ok(&6));
    }

    #[test]
    fn retain_preserves_free_list_when_predicate_panics() {
        let mut slab: Slab<u32> = Slab::default();
        let a = slab.insert(1).unwrap();
        let b = slab.insert(2).unwrap();
        let c = slab.insert(3).unwrap();

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            slab.retain(|h| {
                if h == b {
                    panic!("predicate panic");
                }
                h != a
            });
        }));
        assert!(result.is_err());
        assert_eq!(slab.get(a), Err(InvalidHandle));
        assert_eq!(slab.get(b), Ok(&2));
        assert_eq!(slab.get(c), Ok(&3));

        let reused = slab.insert(4).unwrap();
        assert_eq!(slab.slots_count(), 3);
        assert_eq!(reused.index, a.index);
        assert_eq!(reused.generation, a.generation + 1);
        assert_eq!(slab.get(reused), Ok(&4));
    }

    #[test]
    fn retain_preserves_free_list_when_drop_panics() {
        struct PanicOnDrop(bool);

        impl Drop for PanicOnDrop {
            fn drop(&mut self) {
                if self.0 {
                    panic!("drop panic");
                }
            }
        }

        let mut slab: Slab<PanicOnDrop> = Slab::default();
        let x = slab.insert(PanicOnDrop(false)).unwrap();
        let y = slab.insert(PanicOnDrop(true)).unwrap();
        let z = slab.insert(PanicOnDrop(false)).unwrap();

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            slab.retain(|h| h == z);
        }));
        assert!(result.is_err());
        assert!(slab.get(x).is_err());
        assert!(slab.get(y).is_err());
        assert!(slab.get(z).is_ok());

        let r1 = slab.insert(PanicOnDrop(false)).unwrap();
        let r2 = slab.insert(PanicOnDrop(false)).unwrap();
        assert_eq!(slab.slots_count(), 3);
        assert_eq!(r1.index, y.index);
        assert_eq!(r1.generation, y.generation + 1);
        assert_eq!(r2.index, x.index);
        assert_eq!(r2.generation, x.generation + 1);
    }
}
