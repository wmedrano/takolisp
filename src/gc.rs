use crate::{
    Handle, Vm,
    collections::IntSet,
    heap::Heap,
    upvalue::Upvalue,
    val::{
        Pair, Val,
        function::{BytecodeFunction, ClosureFunction, Instruction},
    },
};

pub struct GarbageCollector<'a> {
    heap: &'a mut Heap,
    strings: IntSet,
    pairs: IntSet,
    vecs: IntSet,
    bytecode_functions: IntSet,
    closure_functions: IntSet,
    upvalues: IntSet,
}

impl<'a> GarbageCollector<'a> {
    #[must_use]
    pub fn new(vm: &'a mut Vm) -> Self {
        let heap = &mut vm.heap;
        let strings = IntSet::with_capacity(heap.strings.slots_count());
        let pairs = IntSet::with_capacity(heap.pairs.slots_count());
        let vecs = IntSet::with_capacity(heap.vecs.slots_count());
        let bytecode_functions = IntSet::with_capacity(heap.bytecode_functions.slots_count());
        let closure_functions = IntSet::with_capacity(heap.closure_functions.slots_count());
        let upvalues = IntSet::with_capacity(heap.upvalues.slots_count());
        let mut gc = GarbageCollector {
            heap,
            strings,
            pairs,
            vecs,
            bytecode_functions,
            closure_functions,
            upvalues,
        };
        for module in vm.modules.values() {
            for val in module.values() {
                gc.mark(val);
            }
        }
        gc.mark_all(&vm.stack);
        gc
    }

    pub fn mark(&mut self, val: Val) {
        // TODO: Guard fn mark against deep recursion.
        match val {
            Val::String(handle) => {
                self.strings.insert(handle.index()).ok();
            }
            Val::Pair(handle) => self.mark_pair(handle),
            Val::Vec(handle) => self.mark_vec(handle),
            Val::BytecodeFunction(handle) => self.mark_bytecode(handle),
            Val::ClosureFunction(handle) => self.mark_closure(handle),
            // Non garbage collected values.
            Val::Nil
            | Val::Undefined
            | Val::Bool(_)
            | Val::Int(_)
            | Val::Float(_)
            | Val::Symbol(_)
            | Val::NativeFunction(_) => {}
        }
    }

    pub fn mark_all(&mut self, vals: &[Val]) {
        for val in vals {
            self.mark(*val);
        }
    }

    fn mark_pair(&mut self, handle: Handle<Pair>) {
        if self.pairs.insert(handle.index()) != Ok(true) {
            return;
        }
        let Ok(pair) = self.heap.pairs.get(handle).copied() else {
            std::hint::cold_path();
            return;
        };
        self.mark(pair.car);
        self.mark(pair.cdr);
    }

    fn mark_vec(&mut self, handle: Handle<Vec<Val>>) {
        if self.vecs.insert(handle.index()) != Ok(true) {
            return;
        }
        let count = {
            let Ok(vec) = self.heap.vecs.get(handle) else {
                std::hint::cold_path();
                return;
            };
            vec.len()
        };
        let mut idx = 0;
        while idx < count {
            let Ok(vec) = self.heap.vecs.get(handle) else {
                std::hint::cold_path();
                return;
            };
            const BATCH_SIZE: usize = 16;
            let mut batch = [Val::Undefined; BATCH_SIZE];
            let mut current_batch_len = 0;
            while idx < count && current_batch_len < batch.len() {
                let val = vec[idx];
                idx += 1;
                if has_gc(val) {
                    batch[current_batch_len] = val;
                    current_batch_len += 1;
                }
            }
            self.mark_all(&batch[..current_batch_len]);
        }
    }

    fn mark_bytecode(&mut self, handle: Handle<BytecodeFunction>) {
        if self.bytecode_functions.insert(handle.index()) != Ok(true) {
            return;
        }
        let Ok(bytecode_function) = self.heap.bytecode_functions.get(handle) else {
            std::hint::cold_path();
            return;
        };
        let instructions = bytecode_function.instructions().clone();
        for instruction in instructions.iter() {
            match instruction {
                Instruction::PushConst(val) => self.mark(*val),
                Instruction::MakeClosure(handle) => self.mark(Val::BytecodeFunction(*handle)),
                Instruction::Define(_)
                | Instruction::SetLocal(_)
                | Instruction::Lookup(_, _)
                | Instruction::LookupLocal(_)
                | Instruction::LookupUpvalue(_)
                | Instruction::Eval(_)
                | Instruction::Pop(_)
                | Instruction::Jump(_)
                | Instruction::JumpIfNot(_)
                | Instruction::JumpIfFalseOrPop(_)
                | Instruction::JumpIfTrueOrPop(_)
                | Instruction::MarkLoaded(_)
                | Instruction::EnsureLoaded(_)
                | Instruction::Return => {}
            }
        }
    }

    fn mark_closure(&mut self, handle: Handle<ClosureFunction>) {
        if self.closure_functions.insert(handle.index()) != Ok(true) {
            return;
        }
        let (function_handle, upvalue_count) = {
            let Ok(closure) = self.heap.closure_functions.get(handle) else {
                std::hint::cold_path();
                return;
            };
            (closure.bytecode, closure.upvalues.len())
        };
        let mut idx = 0;
        while idx < upvalue_count {
            let Ok(closure) = self.heap.closure_functions.get(handle) else {
                std::hint::cold_path();
                return;
            };
            const BATCH_SIZE: usize = 16;
            let mut batch = [Val::Undefined; BATCH_SIZE];
            let mut current_batch_len = 0;
            while idx < upvalue_count && current_batch_len < batch.len() {
                let upvalue_handle = closure.upvalues[idx];
                idx += 1;
                if self.upvalues.insert(upvalue_handle.index()) != Ok(true) {
                    continue;
                }
                let Ok(upvalue) = self.heap.upvalues.get(upvalue_handle) else {
                    std::hint::cold_path();
                    continue;
                };
                if let Upvalue::Closed(val) = upvalue
                    && has_gc(*val)
                {
                    batch[current_batch_len] = *val;
                    current_batch_len += 1;
                }
            }
            self.mark_all(&batch[..current_batch_len]);
        }
        self.mark_bytecode(function_handle);
    }

    pub fn sweep(self) {
        let heap = self.heap;
        heap.strings
            .retain(|handle| self.strings.contains(handle.index()));
        heap.pairs
            .retain(|handle| self.pairs.contains(handle.index()));
        heap.vecs
            .retain(|handle| self.vecs.contains(handle.index()));
        heap.bytecode_functions
            .retain(|handle| self.bytecode_functions.contains(handle.index()));
        heap.closure_functions
            .retain(|handle| self.closure_functions.contains(handle.index()));
        heap.upvalues
            .retain(|handle| self.upvalues.contains(handle.index()));
    }
}

fn has_gc(val: Val) -> bool {
    match val {
        Val::Nil
        | Val::Undefined
        | Val::Bool(_)
        | Val::Int(_)
        | Val::Float(_)
        | Val::Symbol(_)
        | Val::NativeFunction(_) => false,
        Val::String(_)
        | Val::Pair(_)
        | Val::Vec(_)
        | Val::BytecodeFunction(_)
        | Val::ClosureFunction(_) => true,
    }
}
