use std::{
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
};

/// Contiguous storage for objects addressed by [`Handle<T>`].
#[derive(Clone, Debug)]
pub struct Slab<T> {
    entries: Vec<Entry<T>>,
}

#[derive(Clone, Debug)]
struct Entry<T> {
    generation: u32,
    value: Option<T>,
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
        let idx = u32::try_from(self.entries.len()).map_err(|_| {
            std::hint::cold_path();
            SlabOverflow
        })?;
        let generation = 0;
        self.entries.push(Entry {
            generation,
            value: Some(value),
        });
        Ok(Handle::new(idx, generation))
    }

    /// Get a value for the given handle.
    ///
    /// Returns an error if the handle has been removed.
    #[inline]
    pub fn get(&self, handle: Handle<T>) -> Result<&T, InvalidHandle> {
        if let Some(entry) = self.entries.get(handle.index as usize)
            && let Some(value) = entry.value.as_ref()
            && entry.generation == handle.generation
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
        if let Some(entry) = self.entries.get_mut(handle.index as usize)
            && let Some(value) = entry.value.as_mut()
            && entry.generation == handle.generation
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
        let entry = self.entries.get_mut(handle.index as usize)?;
        if entry.generation != handle.generation {
            std::hint::cold_path();
            return None;
        }
        let value = entry.value.take()?;
        entry.generation = entry.generation.wrapping_add(1);
        Some(value)
    }

    /// Iterate over all elements by handle and value.
    pub fn iter(&self) -> impl Iterator<Item = (Handle<T>, &T)> {
        self.entries.iter().enumerate().flat_map(|(idx, entry)| {
            entry
                .value
                .as_ref()
                .map(|value| (Handle::new(idx as u32, entry.generation), value))
        })
    }

    /// Get the number of elements in the slab.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns true if the slab is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Keep all elements that pass `should_keep` predicate.
    ///
    /// Other elements will be removed.
    pub fn retain(&mut self, should_keep: impl Fn(Handle<T>) -> bool) {
        for (idx, entry) in self.entries.iter_mut().enumerate() {
            if entry.value.is_some() {
                let handle = Handle::new(idx as u32, entry.generation);
                if !should_keep(handle) {
                    entry.value.take();
                    entry.generation = entry.generation.wrapping_add(1);
                }
            }
        }
    }
}

impl<T> Default for Slab<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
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
}
