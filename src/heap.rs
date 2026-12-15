use std::{
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
};

use smol_str::SmolStr;

use crate::val::{
    Pair, SymbolTable, Val,
    function::{BytecodeFunction, ClosureFunction},
};

/// Managed storage for heap-allocated VM objects.
#[derive(Clone, Debug, Default)]
pub struct Heap {
    pub symbols: SymbolTable,
    pub strings: Slab<SmolStr>,
    pub pairs: Slab<Pair>,
    pub vecs: Slab<Vec<Val>>,
    pub bytecode_functions: Slab<BytecodeFunction>,
    pub closure_functions: Slab<ClosureFunction>,
}

/// Contiguous storage for objects addressed by [`Handle<T>`].
#[derive(Clone, Debug)]
pub struct Slab<T> {
    entries: Vec<Entry<T>>,
}

#[derive(Clone, Debug)]
struct Entry<T> {
    generation: u32,
    value: T,
}

/// Error returned by [`Slab::get`] and [`Slab::get_mut`] when a handle is invalid or stale.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct InvalidHandle;

/// Error returned by [`Slab::insert`] when the slab cannot hold any more entries.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SlabOverflow;

impl<T> Slab<T> {
    #[inline]
    pub fn insert(&mut self, obj: T) -> Result<Handle<T>, SlabOverflow> {
        let index = u32::try_from(self.entries.len()).map_err(|_| {
            std::hint::cold_path();
            SlabOverflow
        })?;
        let generation = 0;
        self.entries.push(Entry {
            generation,
            value: obj,
        });
        Ok(Handle::new(index, generation))
    }

    #[inline]
    pub fn get(&self, handle: Handle<T>) -> Result<&T, InvalidHandle> {
        if let Some(entry) = self.entries.get(handle.index as usize)
            && entry.generation == handle.generation
        {
            Ok(&entry.value)
        } else {
            std::hint::cold_path();
            Err(InvalidHandle)
        }
    }

    #[inline]
    pub fn get_mut(&mut self, handle: Handle<T>) -> Result<&mut T, InvalidHandle> {
        if let Some(entry) = self.entries.get_mut(handle.index as usize)
            && entry.generation == handle.generation
        {
            Ok(&mut entry.value)
        } else {
            std::hint::cold_path();
            Err(InvalidHandle)
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (Handle<T>, &T)> {
        self.entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (Handle::new(index as u32, entry.generation), &entry.value))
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
    fn slab_insert_get_get_mut_and_iter() {
        let mut slab: Slab<SmolStr> = Slab::default();
        assert_eq!(slab.iter().count(), 0);

        let a = slab.insert(SmolStr::new("alpha")).unwrap();
        let b = slab.insert(SmolStr::new("beta")).unwrap();
        assert_ne!(a, b);
        assert_eq!(slab.get(a).map(SmolStr::as_str), Ok("alpha"));
        assert_eq!(slab.get(b).map(SmolStr::as_str), Ok("beta"));

        *slab.get_mut(a).unwrap() = SmolStr::new("updated");
        assert_eq!(slab.get(a).map(SmolStr::as_str), Ok("updated"));

        let items: Vec<_> = slab.iter().map(|(h, s)| (h, s.as_str())).collect();
        assert_eq!(items, vec![(a, "updated"), (b, "beta")]);
    }

    #[test]
    fn slab_rejects_out_of_bounds_and_mismatched_generation() {
        let mut slab: Slab<u32> = Slab::default();
        let h = slab.insert(42).unwrap();
        let stale = Handle::new(h.index, h.generation + 1);
        let oob = Handle::new(99, 0);

        assert_eq!(slab.get(stale), Err(InvalidHandle));
        assert_eq!(slab.get_mut(stale), Err(InvalidHandle));
        assert_eq!(slab.get(oob), Err(InvalidHandle));
        assert_eq!(slab.get_mut(oob), Err(InvalidHandle));
        assert_eq!(SlabOverflow.to_string(), "slab overflow");
        assert_eq!(InvalidHandle.to_string(), "invalid handle");
    }
}
