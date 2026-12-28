use smol_str::SmolStr;

use crate::{
    Map, Pair,
    collections::{Slab, SlabOverflow},
    module::ModuleRegistry,
    upvalue::Upvalue,
    val::{
        Custom, CustomVal, ShortStr, SymbolTable, Val,
        function::{BytecodeFunction, ClosureFunction},
    },
};

/// Managed storage for heap-allocated VM objects.
#[derive(Debug, Default)]
pub struct Heap {
    pub symbols: SymbolTable,
    pub strings: Slab<SmolStr>,
    pub pairs: Slab<Pair>,
    pub maps: Slab<Map>,
    pub vecs: Slab<Vec<Val>>,
    pub bytecode_functions: Slab<BytecodeFunction>,
    pub closure_functions: Slab<ClosureFunction>,
    pub custom_vals: Slab<CustomVal>,
    pub modules: ModuleRegistry,
    pub(crate) upvalues: Slab<Upvalue>,
}

impl Heap {
    /// Allocate a string value on the heap (or inline as a short string).
    pub fn alloc_string(&mut self, s: impl Into<SmolStr>) -> Result<Val, SlabOverflow> {
        let s = s.into();
        if let Some(short) = ShortStr::try_new(s.as_str()) {
            Ok(Val::short_string(short))
        } else {
            Ok(Val::string(self.strings.insert(s)?))
        }
    }

    /// Allocate a pair on the heap.
    pub fn alloc_pair(&mut self, car: Val, cdr: Val) -> Result<Val, SlabOverflow> {
        Ok(Val::pair(self.pairs.insert(Pair::new(car, cdr))?))
    }

    /// Allocate a proper list from `items` on the heap.
    pub fn alloc_list<I>(&mut self, items: I) -> Result<Val, SlabOverflow>
    where
        I: IntoIterator<Item = Val>,
        I::IntoIter: DoubleEndedIterator,
    {
        items
            .into_iter()
            .rev()
            .try_fold(Val::NIL, |cdr, car| self.alloc_pair(car, cdr))
    }

    /// Allocate a vector on the heap.
    pub fn alloc_vec(&mut self, items: impl Into<Vec<Val>>) -> Result<Val, SlabOverflow> {
        Ok(Val::vec(self.vecs.insert(items.into())?))
    }

    /// Allocate a map on the heap.
    pub fn alloc_map(&mut self, map: Map) -> Result<Val, SlabOverflow> {
        Ok(Val::map(self.maps.insert(map)?))
    }

    /// Move `value` onto the heap's custom values.
    pub fn alloc_custom<T: Custom>(&mut self, value: T) -> Result<Val, SlabOverflow> {
        Ok(Val::custom(self.custom_vals.insert(CustomVal::new(value))?))
    }
}
