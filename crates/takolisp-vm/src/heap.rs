use smol_str::SmolStr;

use crate::{
    Map, Pair,
    collections::Slab,
    module::ModuleRegistry,
    upvalue::Upvalue,
    val::{
        CustomVal, SymbolTable, Val,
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
