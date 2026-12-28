use std::fmt;

/// Error returned by [`IntSet::insert`] when a value is at or above the set's
/// capacity.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct OutOfBounds;

impl fmt::Display for OutOfBounds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("value out of bounds for IntSet")
    }
}

impl std::error::Error for OutOfBounds {}

/// A compact set of `u32` values backed by a fixed-size `u64` bitset.
///
/// The backing storage is allocated up front via [`IntSet::with_capacity`] and
/// rounded up to a multiple of 64 bits. Using `u64` words lets membership
/// tests, insertions, bit counting (`popcnt`), and bulk clearing process 64
/// values per machine word.
#[derive(Clone, Default)]
pub(crate) struct IntSet {
    words: Box<[u64]>,
}

impl IntSet {
    /// Creates an empty set able to store at least all values in `0..capacity`.
    ///
    /// Actual capacity is rounded up to a multiple of 64 (and capped at the
    /// full `u32` range). Passing `0` does not allocate.
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        const MAX_WORDS: usize = ((u32::MAX as u64 + 1) / u64::BITS as u64) as usize;
        let num_words = capacity.div_ceil(u64::BITS as usize).min(MAX_WORDS);
        Self {
            words: vec![0u64; num_words].into_boxed_slice(),
        }
    }

    /// Returns the exclusive upper bound on values this set can store (always
    /// a multiple of 64, and at least the `capacity` passed to
    /// [`IntSet::with_capacity`]).
    #[cfg(test)]
    #[inline]
    fn capacity(&self) -> usize {
        self.words.len().saturating_mul(u64::BITS as usize)
    }

    /// Inserts `value` into the set.
    ///
    /// Returns `Ok(true)` if `value` was newly inserted, `Ok(false)` if it was
    /// already present, or `Err(OutOfBounds)` if `value >= self.capacity()`.
    #[inline]
    pub(crate) fn insert(&mut self, value: u32) -> Result<bool, OutOfBounds> {
        let Some(word) = self.words.get_mut((value / u64::BITS) as usize) else {
            std::hint::cold_path();
            return Err(OutOfBounds);
        };
        let mask = 1u64 << (value % u64::BITS);
        let is_new = (*word & mask) == 0;
        *word |= mask;
        Ok(is_new)
    }

    /// Returns `true` if `value` is present in the set.
    #[inline]
    pub(crate) fn contains(&self, value: u32) -> bool {
        let Some(&word) = self.words.get((value / u64::BITS) as usize) else {
            return false;
        };
        (word & (1u64 << (value % u64::BITS))) != 0
    }

    /// Removes `value` from the set.
    ///
    /// Returns `true` if `value` was previously present.
    #[inline]
    pub(crate) fn remove(&mut self, value: u32) -> bool {
        let (idx, mask) = (((value / u64::BITS) as usize), 1u64 << (value % u64::BITS));
        let Some(word) = self.words.get_mut(idx) else {
            std::hint::cold_path();
            return false;
        };
        let was_present = (*word & mask) != 0;
        *word &= !mask;
        was_present
    }

    /// Returns the number of values currently in the set.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }

    /// Returns `true` if the set contains no values.
    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.words.iter().all(|&w| w == 0)
    }
}

impl PartialEq for IntSet {
    fn eq(&self, other: &Self) -> bool {
        let common = self.words.len().min(other.words.len());
        self.words[..common] == other.words[..common]
            && self.words[common..].iter().all(|&w| w == 0)
            && other.words[common..].iter().all(|&w| w == 0)
    }
}

impl Eq for IntSet {}

impl fmt::Debug for IntSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut set = f.debug_set();
        for (word_idx, &word) in self.words.iter().enumerate() {
            let base = (word_idx as u32) * u64::BITS;
            let mut remaining = word;
            while remaining != 0 {
                let bit = remaining.trailing_zeros();
                remaining &= remaining - 1;
                set.entry(&(base + bit));
            }
        }
        set.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_set_starts_empty() {
        let default_set = IntSet::default();
        assert!(default_set.is_empty());
        assert_eq!(default_set.len(), 0);
        assert_eq!(default_set.capacity(), 0);
        assert!(!default_set.contains(0));

        let sized = IntSet::with_capacity(100);
        assert!(sized.is_empty());
        assert_eq!(sized.len(), 0);
        assert!(!sized.contains(0));
        assert!(!sized.contains(99));
    }

    #[test]
    fn new_set_meets_requested_capacity() {
        for requested in [0, 1, 63, 64, 65, 200] {
            let mut set = IntSet::with_capacity(requested);
            assert!(set.capacity() >= requested);
            for value in 0..requested as u32 {
                assert_eq!(set.insert(value), Ok(true));
            }
            assert_eq!(set.len(), requested);
        }
    }

    #[test]
    fn inserting_values_updates_membership_and_len() {
        let mut set = IntSet::with_capacity(200);

        assert_eq!(set.insert(0), Ok(true));
        assert_eq!(set.len(), 1);
        assert!(!set.is_empty());

        assert_eq!(set.insert(42), Ok(true));
        assert_eq!(set.insert(150), Ok(true));
        assert_eq!(set.len(), 3);

        assert!(set.contains(0));
        assert!(set.contains(42));
        assert!(set.contains(150));
        assert!(!set.contains(1));
        assert!(!set.contains(199));
    }

    #[test]
    fn inserting_duplicate_leaves_set_unchanged() {
        let mut set = IntSet::with_capacity(128);
        assert_eq!(set.insert(7), Ok(true));

        assert_eq!(set.insert(7), Ok(false));
        assert!(set.contains(7));
        assert_eq!(set.len(), 1);
        assert!(!set.is_empty());
    }

    #[test]
    fn out_of_bounds_insert_returns_error() {
        let mut empty = IntSet::default();
        assert_eq!(empty.insert(0), Err(OutOfBounds));
        assert!(empty.is_empty());

        let mut set = IntSet::with_capacity(10);
        assert_eq!(set.insert(3), Ok(true));

        let cap = set.capacity() as u32;
        assert_eq!(set.insert(cap - 1), Ok(true));
        assert_eq!(set.insert(cap), Err(OutOfBounds));
        assert_eq!(set.insert(cap + 1), Err(OutOfBounds));
        assert_eq!(set.insert(u32::MAX), Err(OutOfBounds));

        assert_eq!(set.len(), 2);
        assert!(set.contains(3));
        assert!(set.contains(cap - 1));
        assert!(!set.contains(cap));
    }

    #[test]
    fn out_of_bounds_lookup_returns_false() {
        let empty = IntSet::default();
        assert!(!empty.contains(0));
        assert!(!empty.contains(u32::MAX));

        let mut set = IntSet::with_capacity(10);
        set.insert(5).unwrap();
        let cap = set.capacity() as u32;

        assert!(!set.contains(cap));
        assert!(!set.contains(u32::MAX));
    }

    #[test]
    fn out_of_bounds_remove_returns_false() {
        let mut empty = IntSet::default();
        assert!(!empty.remove(0));
        assert!(!empty.remove(u32::MAX));

        let mut set = IntSet::with_capacity(10);
        set.insert(5).unwrap();
        let cap = set.capacity() as u32;

        assert!(!set.remove(cap));
        assert!(!set.remove(u32::MAX));
        assert_eq!(set.len(), 1);
        assert!(set.contains(5));
    }

    #[test]
    fn word_boundary_values_are_independent() {
        let mut set = IntSet::with_capacity(192);
        let first_group = [0, 63, 64, 127, 128];
        let neighbors = [1, 62, 65, 126, 129];

        for v in first_group {
            assert_eq!(set.insert(v), Ok(true));
        }
        assert_eq!(set.len(), first_group.len());
        for v in first_group {
            assert!(set.contains(v));
        }
        for v in neighbors {
            assert!(!set.contains(v));
        }

        for v in neighbors {
            assert_eq!(set.insert(v), Ok(true));
        }
        assert_eq!(set.len(), first_group.len() + neighbors.len());

        assert!(set.remove(63));
        assert!(set.remove(64));
        assert!(!set.contains(63));
        assert!(!set.contains(64));
        assert!(set.contains(62));
        assert!(set.contains(65));
        assert_eq!(set.len(), 8);
    }

    #[test]
    fn removing_present_value_clears_only_target() {
        let mut set = IntSet::with_capacity(150);
        set.insert(10).unwrap();
        set.insert(70).unwrap();
        set.insert(130).unwrap();

        assert!(set.remove(70));
        assert!(!set.contains(70));
        assert!(set.contains(10));
        assert!(set.contains(130));
        assert_eq!(set.len(), 2);
        assert!(!set.is_empty());

        assert!(set.remove(10));
        assert!(set.remove(130));
        assert_eq!(set.len(), 0);
        assert!(set.is_empty());
    }

    #[test]
    fn removing_absent_value_returns_false() {
        let mut set = IntSet::with_capacity(128);
        set.insert(5).unwrap();
        set.insert(70).unwrap();

        assert!(!set.remove(0));
        assert!(!set.remove(6));
        assert!(!set.remove(69));
        assert!(!set.remove(127));
        assert_eq!(set.len(), 2);
        assert!(set.contains(5));
        assert!(set.contains(70));

        assert!(set.remove(5));
        assert!(!set.remove(5));
        assert_eq!(set.len(), 1);
        assert!(set.contains(70));
    }

    #[test]
    fn removed_value_can_be_reinserted() {
        let mut set = IntSet::with_capacity(128);
        assert_eq!(set.insert(64), Ok(true));
        assert!(set.remove(64));
        assert!(!set.contains(64));

        assert_eq!(set.insert(64), Ok(true));
        assert!(set.contains(64));
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn same_elements_different_capacities_are_equal() {
        assert_eq!(IntSet::default(), IntSet::with_capacity(200));
        assert_eq!(IntSet::with_capacity(200), IntSet::default());

        let mut small = IntSet::with_capacity(64);
        let mut large = IntSet::with_capacity(256);
        for v in [0, 42, 63] {
            small.insert(v).unwrap();
            large.insert(v).unwrap();
        }
        large.insert(200).unwrap();
        large.remove(200);

        assert_eq!(small, large);
        assert_eq!(large, small);
    }

    #[test]
    fn different_elements_are_not_equal() {
        let mut a = IntSet::with_capacity(64);
        let mut b = IntSet::with_capacity(64);
        a.insert(1).unwrap();
        a.insert(10).unwrap();
        b.insert(1).unwrap();
        b.insert(11).unwrap();
        assert_ne!(a, b);

        let mut small = IntSet::with_capacity(64);
        let mut large = IntSet::with_capacity(256);
        small.insert(1).unwrap();
        large.insert(1).unwrap();
        large.insert(200).unwrap();
        assert_ne!(small, large);
        assert_ne!(large, small);
    }

    #[test]
    fn debug_format_lists_values_sorted() {
        assert_eq!(format!("{:?}", IntSet::with_capacity(64)), "{}");

        let mut set = IntSet::with_capacity(200);
        for v in [130, 0, 64, 63] {
            set.insert(v).unwrap();
        }
        assert_eq!(format!("{set:?}"), "{0, 63, 64, 130}");
    }
}
