use crate::val::SymbolTable;

/// Managed storage for heap-allocated VM objects.
#[derive(Clone, Debug, Default)]
pub struct Heap {
    pub symbols: SymbolTable,
}
