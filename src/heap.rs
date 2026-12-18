use std::collections::HashMap;

use smol_str::SmolStr;

use crate::{
    Module, ModuleId,
    collections::Slab,
    upvalue::Upvalue,
    val::{
        Pair, SymbolTable, Val,
        function::{BytecodeFunction, ClosureFunction},
    },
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
    pub(crate) upvalues: Slab<Upvalue>,
    pub modules: HashMap<ModuleId, Module>,
}
