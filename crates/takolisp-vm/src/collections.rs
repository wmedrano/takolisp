/// Compact bitset-backed set of `u32` values.
mod int_set;
/// Generational arena slab and typed handles.
mod slab;

pub(crate) use int_set::IntSet;
pub use slab::{Handle, InvalidHandle, Slab, SlabOverflow};
