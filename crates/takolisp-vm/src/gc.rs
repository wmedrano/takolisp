use std::marker::PhantomData;

use smol_str::SmolStr;

use crate::{
    Handle, Map, Pair, Slab, Vm,
    collections::IntSet,
    heap::Heap,
    upvalue::Upvalue,
    val::{
        CustomVal, Val, ValRepr,
        function::{BytecodeFunction, ClosureFunction, Instruction},
    },
};

/// Handle passed to [`crate::Custom::trace`] to mark [`Val`]s held inside
/// custom heap values as reachable during garbage collection.
pub struct GcTracer<'a> {
    heap: &'a Heap,
    state: &'a mut MarkState,
}

impl<'a> GcTracer<'a> {
    /// Mark `val` as reachable so it and its transitive references survive
    /// garbage collection.
    pub fn trace(&mut self, val: Val) {
        self.state.mark(self.heap, val);
    }
}

pub(crate) struct GarbageCollector<'a> {
    heap: &'a mut Heap,
    state: MarkState,
}

impl<'a> GarbageCollector<'a> {
    #[must_use]
    pub(crate) fn new(vm: &'a mut Vm) -> Self {
        let heap = &mut vm.heap;
        let mut state = MarkState::new(heap);
        for (_, module) in heap.modules.iter() {
            for val in module.values() {
                state.mark(heap, val);
            }
        }
        for val in vm.stack.iter().copied() {
            state.mark(heap, val);
        }
        state.drain(heap);
        GarbageCollector { heap, state }
    }

    pub(crate) fn mark_all(&mut self, vals: impl IntoIterator<Item = Val>) {
        for val in vals {
            self.state.mark(self.heap, val);
        }
        self.state.drain(self.heap);
    }

    pub(crate) fn sweep(self) {
        self.heap
            .strings
            .retain(|handle| self.state.strings.is_marked(handle));
        self.heap
            .pairs
            .retain(|handle| self.state.pairs.is_marked(handle));
        self.heap
            .maps
            .retain(|handle| self.state.maps.is_marked(handle));
        self.heap
            .vecs
            .retain(|handle| self.state.vecs.is_marked(handle));
        self.heap
            .bytecode_functions
            .retain(|handle| self.state.bytecode_functions.is_marked(handle));
        self.heap
            .closure_functions
            .retain(|handle| self.state.closure_functions.is_marked(handle));
        self.heap
            .custom_vals
            .retain(|handle| self.state.custom_vals.is_marked(handle));
        self.heap
            .upvalues
            .retain(|handle| self.state.upvalues.is_marked(handle));
    }
}

struct MarkState {
    strings: SlabMarker<SmolStr>,
    pairs: SlabMarker<Pair>,
    maps: SlabMarker<Map>,
    vecs: SlabMarker<Vec<Val>>,
    bytecode_functions: SlabMarker<BytecodeFunction>,
    closure_functions: SlabMarker<ClosureFunction>,
    custom_vals: SlabMarker<CustomVal>,
    upvalues: SlabMarker<Upvalue>,
    work_list: Vec<WorkItem>,
}

#[derive(Copy, Clone)]
enum WorkItem {
    Pair(Handle<Pair>),
    Map(Handle<Map>),
    Vec(Handle<Vec<Val>>),
    BytecodeFunction(Handle<BytecodeFunction>),
    ClosureFunction(Handle<ClosureFunction>),
    Custom(Handle<CustomVal>),
}

impl MarkState {
    fn new(heap: &Heap) -> Self {
        Self {
            strings: SlabMarker::new(&heap.strings),
            pairs: SlabMarker::new(&heap.pairs),
            maps: SlabMarker::new(&heap.maps),
            vecs: SlabMarker::new(&heap.vecs),
            bytecode_functions: SlabMarker::new(&heap.bytecode_functions),
            closure_functions: SlabMarker::new(&heap.closure_functions),
            custom_vals: SlabMarker::new(&heap.custom_vals),
            upvalues: SlabMarker::new(&heap.upvalues),
            work_list: Vec::new(),
        }
    }

    fn mark(&mut self, heap: &Heap, val: Val) {
        match val.repr() {
            ValRepr::String(handle) => {
                self.strings.mark(&heap.strings, handle);
            }
            ValRepr::Pair(handle) => {
                if self.pairs.mark(&heap.pairs, handle).is_some() {
                    self.work_list.push(WorkItem::Pair(handle));
                }
            }
            ValRepr::Map(handle) => {
                if self.maps.mark(&heap.maps, handle).is_some() {
                    self.work_list.push(WorkItem::Map(handle));
                }
            }
            ValRepr::Vec(handle) => {
                if self.vecs.mark(&heap.vecs, handle).is_some() {
                    self.work_list.push(WorkItem::Vec(handle));
                }
            }
            ValRepr::BytecodeFunction(handle) => self.mark_bytecode(heap, handle),
            ValRepr::ClosureFunction(handle) => {
                if self
                    .closure_functions
                    .mark(&heap.closure_functions, handle)
                    .is_some()
                {
                    self.work_list.push(WorkItem::ClosureFunction(handle));
                }
            }
            ValRepr::Custom(handle) => {
                if self.custom_vals.mark(&heap.custom_vals, handle).is_some() {
                    self.work_list.push(WorkItem::Custom(handle));
                }
            }
            // Non garbage collected values.
            ValRepr::Nil
            | ValRepr::Undefined
            | ValRepr::Bool(_)
            | ValRepr::Int(_)
            | ValRepr::Float(_)
            | ValRepr::ShortString(_)
            | ValRepr::Symbol(_)
            | ValRepr::Keyword(_)
            | ValRepr::NativeFunction(_) => {}
        }
    }

    fn mark_bytecode(&mut self, heap: &Heap, handle: Handle<BytecodeFunction>) {
        if self
            .bytecode_functions
            .mark(&heap.bytecode_functions, handle)
            .is_some()
        {
            self.work_list.push(WorkItem::BytecodeFunction(handle));
        }
    }

    fn drain(&mut self, heap: &Heap) {
        while let Some(item) = self.work_list.pop() {
            match item {
                WorkItem::Pair(handle) => {
                    let Ok(pair) = heap.pairs.get(handle) else {
                        std::hint::cold_path();
                        continue;
                    };
                    self.mark(heap, pair.car);
                    self.mark(heap, pair.cdr);
                }
                WorkItem::Map(handle) => {
                    let Ok(map) = heap.maps.get(handle) else {
                        std::hint::cold_path();
                        continue;
                    };
                    for (_, val) in map.iter() {
                        self.mark(heap, val);
                    }
                }
                WorkItem::Vec(handle) => {
                    let Ok(vec) = heap.vecs.get(handle) else {
                        std::hint::cold_path();
                        continue;
                    };
                    for &val in vec {
                        self.mark(heap, val);
                    }
                }
                WorkItem::BytecodeFunction(handle) => {
                    let Ok(bytecode_function) = heap.bytecode_functions.get(handle) else {
                        std::hint::cold_path();
                        continue;
                    };
                    for instruction in bytecode_function.instructions().iter() {
                        match instruction {
                            Instruction::PushConst(val) => self.mark(heap, *val),
                            Instruction::MakeClosure(nested_bytecode) => {
                                self.mark_bytecode(heap, *nested_bytecode)
                            }
                            Instruction::Define(_)
                            | Instruction::Set(_)
                            | Instruction::SetLocal(_)
                            | Instruction::Lookup(_, _)
                            | Instruction::LookupLocal(_)
                            | Instruction::LookupUpvalue(_)
                            | Instruction::SetUpvalue(_)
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
                WorkItem::ClosureFunction(handle) => {
                    let Ok(closure) = heap.closure_functions.get(handle) else {
                        std::hint::cold_path();
                        continue;
                    };
                    for &upvalue_handle in &closure.upvalues {
                        if let Some(Upvalue::Closed(val)) =
                            self.upvalues.mark(&heap.upvalues, upvalue_handle)
                        {
                            self.mark(heap, *val);
                        }
                    }
                    self.mark_bytecode(heap, closure.bytecode);
                }
                WorkItem::Custom(handle) => {
                    let Ok(custom) = heap.custom_vals.get(handle) else {
                        std::hint::cold_path();
                        continue;
                    };
                    let mut gc_tracer = GcTracer { heap, state: self };
                    custom.trace(&mut gc_tracer);
                }
            }
        }
    }
}

struct SlabMarker<T> {
    marked: IntSet,
    _t: PhantomData<T>,
}

impl<T> SlabMarker<T> {
    fn new(slab: &Slab<T>) -> SlabMarker<T> {
        SlabMarker {
            marked: IntSet::with_capacity(slab.slots_count()),
            _t: PhantomData,
        }
    }

    fn is_marked(&self, handle: Handle<T>) -> bool {
        self.marked.contains(handle.index())
    }

    fn mark<'a>(&mut self, slab: &'a Slab<T>, handle: Handle<T>) -> Option<&'a T> {
        if self.marked.insert(handle.index()) != Ok(true) {
            return None;
        }
        let Ok(obj) = slab.get(handle) else {
            std::hint::cold_path();
            self.marked.remove(handle.index());
            return None;
        };
        Some(obj)
    }
}

#[cfg(test)]
mod tests {
    use smol_str::SmolStr;

    use super::*;
    use crate::{
        InvalidHandle, ModuleSlot, ModuleSource, symbol,
        val::function::{BytecodeFunctionBuilder, Instruction},
    };

    fn alloc_str(vm: &mut Vm, s: &str) -> Handle<SmolStr> {
        vm.heap.strings.insert(SmolStr::new(s)).unwrap()
    }

    fn alloc_bytecode(vm: &mut Vm, instructions: Vec<Instruction>) -> Handle<BytecodeFunction> {
        let func = BytecodeFunctionBuilder {
            instructions,
            ..BytecodeFunctionBuilder::new(vm.heap.modules.global_module())
        }
        .build();
        vm.heap.bytecode_functions.insert(func).unwrap()
    }

    fn alloc_closure(
        vm: &mut Vm,
        bytecode: Handle<BytecodeFunction>,
        upvalues: Vec<Handle<Upvalue>>,
    ) -> Handle<ClosureFunction> {
        vm.heap
            .closure_functions
            .insert(ClosureFunction {
                bytecode,
                upvalues: upvalues.into_boxed_slice(),
            })
            .unwrap()
    }

    #[test]
    fn unreachable_objects_are_collected() {
        let mut vm = Vm::empty();
        let str_handle = alloc_str(&mut vm, "dead");
        let pair_handle = vm
            .heap
            .pairs
            .insert(Pair::new(Val::int(1), Val::NIL))
            .unwrap();
        let map_handle = vm.heap.maps.insert(Map::new()).unwrap();
        let vec_handle = vm.heap.vecs.insert(vec![Val::int(2)]).unwrap();
        let bytecode_handle = alloc_bytecode(&mut vm, vec![Instruction::Return]);
        let upval_handle = vm
            .heap
            .upvalues
            .insert(Upvalue::Closed(Val::int(3)))
            .unwrap();
        let closure_handle = alloc_closure(&mut vm, bytecode_handle, vec![upval_handle]);

        GarbageCollector::new(&mut vm).sweep();

        assert_eq!(vm.heap.strings.get(str_handle), Err(InvalidHandle));
        assert_eq!(vm.heap.pairs.get(pair_handle), Err(InvalidHandle));
        assert!(vm.heap.maps.get(map_handle).is_err());
        assert_eq!(vm.heap.vecs.get(vec_handle), Err(InvalidHandle));
        assert_eq!(
            vm.heap.bytecode_functions.get(bytecode_handle),
            Err(InvalidHandle)
        );
        assert_eq!(
            vm.heap.closure_functions.get(closure_handle),
            Err(InvalidHandle)
        );
        assert!(vm.heap.upvalues.get(upval_handle).is_err());
    }

    #[test]
    fn module_globals_are_retained() {
        let mut vm = Vm::new();
        let user_str = alloc_str(&mut vm, "user");
        let extra_str = alloc_str(&mut vm, "extra");
        let dead_str = alloc_str(&mut vm, "dead");

        vm.heap
            .modules
            .get_or_create(&ModuleSource::USER)
            .1
            .insert(symbol!("a"), Val::string(user_str));
        vm.heap
            .modules
            .get_or_create(&ModuleSource::internal(symbol!("extra")))
            .1
            .insert(symbol!("b"), Val::string(extra_str));

        GarbageCollector::new(&mut vm).sweep();

        assert_eq!(
            vm.heap.strings.get(user_str).map(SmolStr::as_str),
            Ok("user")
        );
        assert_eq!(
            vm.heap.strings.get(extra_str).map(SmolStr::as_str),
            Ok("extra")
        );
        assert_eq!(vm.heap.strings.get(dead_str), Err(InvalidHandle));
    }

    #[test]
    fn stack_values_are_retained() {
        let mut vm = Vm::empty();
        let live_str = alloc_str(&mut vm, "on-stack");
        let dead_str = alloc_str(&mut vm, "unreferenced");

        vm.stack.extend([
            Val::NIL,
            Val::UNDEFINED,
            Val::TRUE,
            Val::int(42),
            Val::float(3.5),
            Val::symbol(symbol!("sym")),
            Val::string(live_str),
        ]);

        GarbageCollector::new(&mut vm).sweep();

        assert_eq!(
            vm.heap.strings.get(live_str).map(SmolStr::as_str),
            Ok("on-stack")
        );
        assert_eq!(vm.heap.strings.get(dead_str), Err(InvalidHandle));
    }

    #[test]
    fn explicitly_marked_value_retains_transitive_references() {
        let mut vm = Vm::empty();
        let inner_str = alloc_str(&mut vm, "inner");
        let marked_pair = vm
            .heap
            .pairs
            .insert(Pair::new(Val::string(inner_str), Val::NIL))
            .unwrap();
        let unmarked = alloc_str(&mut vm, "unmarked");

        let mut gc = GarbageCollector::new(&mut vm);
        gc.mark_all([Val::pair(marked_pair)]);
        gc.sweep();

        assert!(vm.heap.pairs.get(marked_pair).is_ok());
        assert_eq!(
            vm.heap.strings.get(inner_str).map(SmolStr::as_str),
            Ok("inner")
        );
        assert_eq!(vm.heap.strings.get(unmarked), Err(InvalidHandle));
    }

    #[test]
    fn bulk_marked_values_are_retained() {
        let mut vm = Vm::empty();
        let bulk_a = alloc_str(&mut vm, "bulk-a");
        let bulk_b = alloc_str(&mut vm, "bulk-b");
        let unmarked = alloc_str(&mut vm, "unmarked");

        let mut gc = GarbageCollector::new(&mut vm);
        gc.mark_all([Val::string(bulk_a), Val::int(1), Val::string(bulk_b)]);
        gc.sweep();

        assert_eq!(
            vm.heap.strings.get(bulk_a).map(SmolStr::as_str),
            Ok("bulk-a")
        );
        assert_eq!(
            vm.heap.strings.get(bulk_b).map(SmolStr::as_str),
            Ok("bulk-b")
        );
        assert_eq!(vm.heap.strings.get(unmarked), Err(InvalidHandle));
    }

    #[test]
    fn rooted_pair_retains_car_and_cdr() {
        let mut vm = Vm::empty();
        let car_str = alloc_str(&mut vm, "car");
        let nested_car = alloc_str(&mut vm, "nested-car");
        let nested_cdr = alloc_str(&mut vm, "nested-cdr");
        let inner_pair = vm
            .heap
            .pairs
            .insert(Pair::new(Val::string(nested_car), Val::string(nested_cdr)))
            .unwrap();
        let outer_pair = vm
            .heap
            .pairs
            .insert(Pair::new(Val::string(car_str), Val::pair(inner_pair)))
            .unwrap();

        let dead_str = alloc_str(&mut vm, "dead");
        let dead_pair = vm
            .heap
            .pairs
            .insert(Pair::new(Val::string(dead_str), Val::NIL))
            .unwrap();

        vm.stack.push(Val::pair(outer_pair));

        GarbageCollector::new(&mut vm).sweep();

        assert!(vm.heap.pairs.get(outer_pair).is_ok());
        assert!(vm.heap.pairs.get(inner_pair).is_ok());
        assert!(vm.heap.strings.get(car_str).is_ok());
        assert!(vm.heap.strings.get(nested_car).is_ok());
        assert!(vm.heap.strings.get(nested_cdr).is_ok());
        assert_eq!(vm.heap.pairs.get(dead_pair), Err(InvalidHandle));
        assert_eq!(vm.heap.strings.get(dead_str), Err(InvalidHandle));
    }

    #[test]
    fn large_vec_retains_all_elements() {
        let mut vm = Vm::empty();
        let mut elements = Vec::new();
        let mut live_strings = Vec::new();

        for i in 0..25 {
            elements.push(Val::int(i));
            let item_str = alloc_str(&mut vm, &format!("item-{i}"));
            live_strings.push(item_str);
            elements.push(Val::string(item_str));
        }
        let nested_str = alloc_str(&mut vm, "nested");
        let nested_pair = vm
            .heap
            .pairs
            .insert(Pair::new(Val::string(nested_str), Val::NIL))
            .unwrap();
        elements.push(Val::pair(nested_pair));

        let live_vec = vm.heap.vecs.insert(elements).unwrap();

        let dead_elem = alloc_str(&mut vm, "dead-elem");
        let dead_vec = vm.heap.vecs.insert(vec![Val::string(dead_elem)]).unwrap();

        vm.stack.push(Val::vec(live_vec));

        GarbageCollector::new(&mut vm).sweep();

        assert!(vm.heap.vecs.get(live_vec).is_ok());
        for item_str in live_strings {
            assert!(vm.heap.strings.get(item_str).is_ok());
        }
        assert!(vm.heap.pairs.get(nested_pair).is_ok());
        assert!(vm.heap.strings.get(nested_str).is_ok());
        assert_eq!(vm.heap.vecs.get(dead_vec), Err(InvalidHandle));
        assert_eq!(vm.heap.strings.get(dead_elem), Err(InvalidHandle));
    }

    #[test]
    fn bytecode_retains_constants_and_nested_functions() {
        let mut vm = Vm::empty();
        let inner_const = alloc_str(&mut vm, "inner-const");
        let inner_bc = alloc_bytecode(
            &mut vm,
            vec![
                Instruction::PushConst(Val::string(inner_const)),
                Instruction::Return,
            ],
        );

        let outer_const = alloc_str(&mut vm, "outer-const");
        let outer_bc = alloc_bytecode(
            &mut vm,
            vec![
                Instruction::PushConst(Val::string(outer_const)),
                Instruction::Define(ModuleSlot::new(0)),
                Instruction::MakeClosure(inner_bc),
                Instruction::Eval(0),
                Instruction::Return,
            ],
        );

        let dead_const = alloc_str(&mut vm, "dead-const");
        let dead_bc = alloc_bytecode(
            &mut vm,
            vec![
                Instruction::PushConst(Val::string(dead_const)),
                Instruction::Return,
            ],
        );

        vm.stack.push(Val::bytecode_function(outer_bc));

        GarbageCollector::new(&mut vm).sweep();

        assert!(vm.heap.bytecode_functions.get(outer_bc).is_ok());
        assert!(vm.heap.strings.get(outer_const).is_ok());
        assert!(vm.heap.bytecode_functions.get(inner_bc).is_ok());
        assert!(vm.heap.strings.get(inner_const).is_ok());
        assert_eq!(vm.heap.bytecode_functions.get(dead_bc), Err(InvalidHandle));
        assert_eq!(vm.heap.strings.get(dead_const), Err(InvalidHandle));
    }

    #[test]
    fn closure_retains_bytecode_and_upvalues() {
        let mut vm = Vm::empty();
        let bc_const = alloc_str(&mut vm, "bc-const");
        let bytecode_handle = alloc_bytecode(
            &mut vm,
            vec![
                Instruction::PushConst(Val::string(bc_const)),
                Instruction::Return,
            ],
        );

        let stack_str = alloc_str(&mut vm, "open-slot");
        vm.stack.push(Val::string(stack_str));
        let open_upval = vm.heap.upvalues.insert(Upvalue::Open(0)).unwrap();
        let primitive_upval = vm
            .heap
            .upvalues
            .insert(Upvalue::Closed(Val::int(9)))
            .unwrap();

        let mut upvalues = vec![open_upval, primitive_upval];
        let mut closed_upvalues = Vec::new();
        let mut closed_strings = Vec::new();
        for i in 0..20 {
            let captured_str = alloc_str(&mut vm, &format!("cap-{i}"));
            let upval = vm
                .heap
                .upvalues
                .insert(Upvalue::Closed(Val::string(captured_str)))
                .unwrap();
            closed_strings.push(captured_str);
            closed_upvalues.push(upval);
            upvalues.push(upval);
        }

        let live_closure = alloc_closure(&mut vm, bytecode_handle, upvalues);

        let dead_bc = alloc_bytecode(&mut vm, vec![Instruction::Return]);
        let dead_str = alloc_str(&mut vm, "dead-cap");
        let dead_upval = vm
            .heap
            .upvalues
            .insert(Upvalue::Closed(Val::string(dead_str)))
            .unwrap();
        let dead_closure = alloc_closure(&mut vm, dead_bc, vec![dead_upval]);

        vm.stack.push(Val::closure_function(live_closure));

        GarbageCollector::new(&mut vm).sweep();

        assert!(vm.heap.closure_functions.get(live_closure).is_ok());
        assert!(vm.heap.bytecode_functions.get(bytecode_handle).is_ok());
        assert!(vm.heap.strings.get(bc_const).is_ok());
        assert!(vm.heap.upvalues.get(open_upval).is_ok());
        assert!(vm.heap.strings.get(stack_str).is_ok());
        assert!(vm.heap.upvalues.get(primitive_upval).is_ok());
        for (upval, captured_str) in closed_upvalues.into_iter().zip(closed_strings) {
            assert!(vm.heap.upvalues.get(upval).is_ok());
            assert!(vm.heap.strings.get(captured_str).is_ok());
        }

        assert_eq!(
            vm.heap.closure_functions.get(dead_closure),
            Err(InvalidHandle)
        );
        assert_eq!(vm.heap.bytecode_functions.get(dead_bc), Err(InvalidHandle));
        assert!(vm.heap.upvalues.get(dead_upval).is_err());
        assert_eq!(vm.heap.strings.get(dead_str), Err(InvalidHandle));
    }

    #[test]
    fn reachable_cycles_are_retained() {
        let mut vm = Vm::empty();

        // Cyclic pair
        let pair_str = alloc_str(&mut vm, "pair-cycle");
        let pair_handle = vm
            .heap
            .pairs
            .insert(Pair::new(Val::string(pair_str), Val::NIL))
            .unwrap();
        vm.heap.pairs.get_mut(pair_handle).unwrap().cdr = Val::pair(pair_handle);

        // Cyclic vec
        let vec_str = alloc_str(&mut vm, "vec-cycle");
        let vec_handle = vm.heap.vecs.insert(vec![Val::string(vec_str)]).unwrap();
        vm.heap
            .vecs
            .get_mut(vec_handle)
            .unwrap()
            .push(Val::vec(vec_handle));

        // Cyclic closure via closed upvalue
        let closure_bc = alloc_bytecode(&mut vm, vec![Instruction::Return]);
        let closure_upval = vm.heap.upvalues.insert(Upvalue::Closed(Val::NIL)).unwrap();
        let closure_handle = alloc_closure(&mut vm, closure_bc, vec![closure_upval]);
        *vm.heap.upvalues.get_mut(closure_upval).unwrap() =
            Upvalue::Closed(Val::closure_function(closure_handle));

        // Self-referencing bytecode
        let bytecode_handle = alloc_bytecode(&mut vm, vec![]);
        *vm.heap.bytecode_functions.get_mut(bytecode_handle).unwrap() = BytecodeFunctionBuilder {
            instructions: vec![Instruction::MakeClosure(bytecode_handle)],
            ..BytecodeFunctionBuilder::new(vm.heap.modules.global_module())
        }
        .build();

        vm.stack.extend([
            Val::pair(pair_handle),
            Val::vec(vec_handle),
            Val::closure_function(closure_handle),
            Val::bytecode_function(bytecode_handle),
        ]);

        GarbageCollector::new(&mut vm).sweep();

        assert!(vm.heap.pairs.get(pair_handle).is_ok());
        assert!(vm.heap.strings.get(pair_str).is_ok());
        assert!(vm.heap.vecs.get(vec_handle).is_ok());
        assert!(vm.heap.strings.get(vec_str).is_ok());
        assert!(vm.heap.closure_functions.get(closure_handle).is_ok());
        assert!(vm.heap.upvalues.get(closure_upval).is_ok());
        assert!(vm.heap.bytecode_functions.get(closure_bc).is_ok());
        assert!(vm.heap.bytecode_functions.get(bytecode_handle).is_ok());
    }

    #[test]
    fn unreachable_cycles_are_collected() {
        let mut vm = Vm::empty();

        // Cyclic pair
        let pair_handle = vm.heap.pairs.insert(Pair::new(Val::NIL, Val::NIL)).unwrap();
        vm.heap.pairs.get_mut(pair_handle).unwrap().cdr = Val::pair(pair_handle);

        // Cyclic vec
        let vec_handle = vm.heap.vecs.insert(vec![]).unwrap();
        vm.heap
            .vecs
            .get_mut(vec_handle)
            .unwrap()
            .push(Val::vec(vec_handle));

        // Cyclic closure via closed upvalue
        let closure_bc = alloc_bytecode(&mut vm, vec![Instruction::Return]);
        let closure_upval = vm.heap.upvalues.insert(Upvalue::Closed(Val::NIL)).unwrap();
        let closure_handle = alloc_closure(&mut vm, closure_bc, vec![closure_upval]);
        *vm.heap.upvalues.get_mut(closure_upval).unwrap() =
            Upvalue::Closed(Val::closure_function(closure_handle));

        // Self-referencing bytecode
        let bytecode_handle = alloc_bytecode(&mut vm, vec![]);
        *vm.heap.bytecode_functions.get_mut(bytecode_handle).unwrap() = BytecodeFunctionBuilder {
            instructions: vec![Instruction::MakeClosure(bytecode_handle)],
            ..BytecodeFunctionBuilder::new(vm.heap.modules.global_module())
        }
        .build();

        GarbageCollector::new(&mut vm).sweep();

        assert_eq!(vm.heap.pairs.get(pair_handle), Err(InvalidHandle));
        assert_eq!(vm.heap.vecs.get(vec_handle), Err(InvalidHandle));
        assert_eq!(
            vm.heap.closure_functions.get(closure_handle),
            Err(InvalidHandle)
        );
        assert!(vm.heap.upvalues.get(closure_upval).is_err());
        assert_eq!(
            vm.heap.bytecode_functions.get(closure_bc),
            Err(InvalidHandle)
        );
        assert_eq!(
            vm.heap.bytecode_functions.get(bytecode_handle),
            Err(InvalidHandle)
        );
    }

    #[test]
    fn shared_objects_survive_partial_collection() {
        let mut vm = Vm::empty();

        let shared_str = alloc_str(&mut vm, "shared");
        let live_pair = vm
            .heap
            .pairs
            .insert(Pair::new(Val::string(shared_str), Val::NIL))
            .unwrap();
        let dead_pair = vm
            .heap
            .pairs
            .insert(Pair::new(Val::string(shared_str), Val::NIL))
            .unwrap();

        let shared_bc = alloc_bytecode(&mut vm, vec![Instruction::Return]);
        let captured_str = alloc_str(&mut vm, "captured");
        let shared_upval = vm
            .heap
            .upvalues
            .insert(Upvalue::Closed(Val::string(captured_str)))
            .unwrap();
        let live_closure = alloc_closure(&mut vm, shared_bc, vec![shared_upval]);
        let dead_closure = alloc_closure(&mut vm, shared_bc, vec![shared_upval]);

        vm.stack
            .extend([Val::pair(live_pair), Val::closure_function(live_closure)]);

        GarbageCollector::new(&mut vm).sweep();

        assert!(vm.heap.pairs.get(live_pair).is_ok());
        assert_eq!(vm.heap.pairs.get(dead_pair), Err(InvalidHandle));
        assert!(vm.heap.strings.get(shared_str).is_ok());

        assert!(vm.heap.closure_functions.get(live_closure).is_ok());
        assert_eq!(
            vm.heap.closure_functions.get(dead_closure),
            Err(InvalidHandle)
        );
        assert!(vm.heap.bytecode_functions.get(shared_bc).is_ok());
        assert!(vm.heap.upvalues.get(shared_upval).is_ok());
        assert!(vm.heap.strings.get(captured_str).is_ok());
    }

    #[test]
    fn stale_handles_preserve_valid_siblings() {
        let mut vm = Vm::empty();

        // Allocate and sweep objects to produce stale handles.
        let stale_str = alloc_str(&mut vm, "stale");
        let stale_pair = vm.heap.pairs.insert(Pair::new(Val::NIL, Val::NIL)).unwrap();
        let stale_vec = vm.heap.vecs.insert(vec![]).unwrap();
        let stale_bc = alloc_bytecode(&mut vm, vec![]);
        let stale_upval = vm.heap.upvalues.insert(Upvalue::Closed(Val::NIL)).unwrap();
        let stale_closure = alloc_closure(&mut vm, stale_bc, vec![]);

        GarbageCollector::new(&mut vm).sweep();

        // Build live containers that mix stale handles with valid siblings.
        let pair_sibling = alloc_str(&mut vm, "pair-sibling");
        let live_pair = vm
            .heap
            .pairs
            .insert(Pair::new(Val::pair(stale_pair), Val::string(pair_sibling)))
            .unwrap();

        let vec_sibling = alloc_str(&mut vm, "vec-sibling");
        let live_vec = vm
            .heap
            .vecs
            .insert(vec![Val::vec(stale_vec), Val::string(vec_sibling)])
            .unwrap();

        let live_bc = alloc_bytecode(&mut vm, vec![Instruction::Return]);
        let closure_sibling = alloc_str(&mut vm, "closure-sibling");
        let live_upval = vm
            .heap
            .upvalues
            .insert(Upvalue::Closed(Val::string(closure_sibling)))
            .unwrap();
        let live_closure = alloc_closure(&mut vm, live_bc, vec![stale_upval, live_upval]);

        vm.stack.extend([
            Val::pair(live_pair),
            Val::vec(live_vec),
            Val::closure_function(live_closure),
        ]);

        let mut gc = GarbageCollector::new(&mut vm);
        gc.mark_all([
            Val::string(stale_str),
            Val::pair(stale_pair),
            Val::vec(stale_vec),
            Val::bytecode_function(stale_bc),
            Val::closure_function(stale_closure),
        ]);
        gc.sweep();

        assert!(vm.heap.strings.get(pair_sibling).is_ok());
        assert!(vm.heap.strings.get(vec_sibling).is_ok());
        assert!(vm.heap.bytecode_functions.get(live_bc).is_ok());
        assert!(vm.heap.upvalues.get(live_upval).is_ok());
        assert!(vm.heap.strings.get(closure_sibling).is_ok());
    }

    #[test]
    fn unrooted_objects_are_collected_on_next_cycle() {
        let mut vm = Vm::empty();
        let kept = alloc_str(&mut vm, "kept");
        let dropped = alloc_str(&mut vm, "dropped");

        vm.stack.extend([Val::string(kept), Val::string(dropped)]);

        GarbageCollector::new(&mut vm).sweep();
        assert!(vm.heap.strings.get(kept).is_ok());
        assert!(vm.heap.strings.get(dropped).is_ok());

        vm.stack.pop();
        GarbageCollector::new(&mut vm).sweep();

        assert!(vm.heap.strings.get(kept).is_ok());
        assert_eq!(vm.heap.strings.get(dropped), Err(InvalidHandle));
    }

    #[test]
    fn deeply_nested_pairs_do_not_overflow_stack() {
        const DEPTH: usize = 100_000;
        let mut vm = Vm::empty();
        let leaf = alloc_str(&mut vm, "deep-leaf");
        let dead = alloc_str(&mut vm, "dead");

        let mut head = Val::string(leaf);
        for _ in 0..DEPTH {
            let pair = vm.heap.pairs.insert(Pair::new(Val::NIL, head)).unwrap();
            head = Val::pair(pair);
        }

        vm.stack.push(head);
        GarbageCollector::new(&mut vm).sweep();

        assert_eq!(
            vm.heap.strings.get(leaf).map(SmolStr::as_str),
            Ok("deep-leaf")
        );
        assert_eq!(vm.heap.strings.get(dead), Err(InvalidHandle));
    }

    #[test]
    fn deeply_nested_vecs_do_not_overflow_stack() {
        const DEPTH: usize = 50_000;
        let mut vm = Vm::empty();
        let leaf = alloc_str(&mut vm, "deep-vec-leaf");
        let dead = alloc_str(&mut vm, "dead");

        let mut head = Val::string(leaf);
        for _ in 0..DEPTH {
            let vec_handle = vm.heap.vecs.insert(vec![head]).unwrap();
            head = Val::vec(vec_handle);
        }

        vm.stack.push(head);
        GarbageCollector::new(&mut vm).sweep();

        assert_eq!(
            vm.heap.strings.get(leaf).map(SmolStr::as_str),
            Ok("deep-vec-leaf")
        );
        assert_eq!(vm.heap.strings.get(dead), Err(InvalidHandle));
    }

    #[test]
    fn deeply_nested_bytecode_does_not_overflow_stack() {
        const DEPTH: usize = 25_000;
        let mut vm = Vm::empty();
        let leaf = alloc_str(&mut vm, "deep-bytecode-leaf");
        let dead = alloc_str(&mut vm, "dead");

        let mut bc = alloc_bytecode(
            &mut vm,
            vec![
                Instruction::PushConst(Val::string(leaf)),
                Instruction::Return,
            ],
        );
        for _ in 0..DEPTH {
            bc = alloc_bytecode(&mut vm, vec![Instruction::MakeClosure(bc)]);
        }

        vm.stack.push(Val::bytecode_function(bc));
        GarbageCollector::new(&mut vm).sweep();

        assert_eq!(
            vm.heap.strings.get(leaf).map(SmolStr::as_str),
            Ok("deep-bytecode-leaf")
        );
        assert!(vm.heap.bytecode_functions.get(bc).is_ok());
        assert_eq!(vm.heap.strings.get(dead), Err(InvalidHandle));
    }

    #[test]
    fn deeply_nested_closures_do_not_overflow_stack() {
        const DEPTH: usize = 25_000;
        let mut vm = Vm::empty();
        let leaf = alloc_str(&mut vm, "deep-closure-leaf");
        let dead = alloc_str(&mut vm, "dead");

        let shared_bc = alloc_bytecode(&mut vm, vec![Instruction::Return]);
        let mut head = Val::string(leaf);
        for _ in 0..DEPTH {
            let upval = vm.heap.upvalues.insert(Upvalue::Closed(head)).unwrap();
            let closure = alloc_closure(&mut vm, shared_bc, vec![upval]);
            head = Val::closure_function(closure);
        }

        vm.stack.push(head);
        GarbageCollector::new(&mut vm).sweep();

        assert_eq!(
            vm.heap.strings.get(leaf).map(SmolStr::as_str),
            Ok("deep-closure-leaf")
        );
        assert!(vm.heap.bytecode_functions.get(shared_bc).is_ok());
        assert_eq!(vm.heap.strings.get(dead), Err(InvalidHandle));
    }

    #[test]
    fn custom_vals_are_kept_when_reachable_and_swept_when_unreachable() {
        #[derive(Debug)]
        struct Token;
        impl crate::val::custom::Custom for Token {
            const NAME: &'static str = "token";
        }

        let mut vm = Vm::empty();
        let live = vm.heap.custom_vals.insert(CustomVal::new(Token)).unwrap();
        let dead = vm.heap.custom_vals.insert(CustomVal::new(Token)).unwrap();
        vm.stack.push(Val::custom(live));

        GarbageCollector::new(&mut vm).sweep();

        assert!(vm.heap.custom_vals.get(live).is_ok());
        assert!(vm.heap.custom_vals.get(dead).is_err());
    }

    #[test]
    fn rooted_map_retains_values_and_unrooted_map_is_collected() {
        let mut vm = Vm::empty();
        let live_val = alloc_str(&mut vm, "live-map-val");
        let dead_val = alloc_str(&mut vm, "dead-map-val");

        let mut live_map = Map::new();
        live_map.set(symbol!("k"), Val::string(live_val));
        let live_map_handle = vm.heap.maps.insert(live_map).unwrap();

        let mut dead_map = Map::new();
        dead_map.set(symbol!("k"), Val::string(dead_val));
        let dead_map_handle = vm.heap.maps.insert(dead_map).unwrap();

        vm.gc_with_roots([Val::map(live_map_handle)]);

        assert!(vm.heap.maps.get(live_map_handle).is_ok());
        assert_eq!(
            vm.heap.strings.get(live_val).map(SmolStr::as_str),
            Ok("live-map-val")
        );
        assert!(vm.heap.maps.get(dead_map_handle).is_err());
        assert_eq!(vm.heap.strings.get(dead_val), Err(InvalidHandle));
    }

    #[test]
    fn custom_val_trace_retains_transitive_references_and_cycles() {
        #[derive(Debug)]
        struct BoxedVals(Vec<Val>);
        impl crate::Custom for BoxedVals {
            const NAME: &'static str = "boxed-vals";

            fn trace(&self, tracer: &mut GcTracer<'_>) {
                for &val in &self.0 {
                    tracer.trace(val);
                }
            }
        }

        let mut vm = Vm::empty();
        let nested_str = alloc_str(&mut vm, "custom-nested");
        let nested_pair = vm
            .heap
            .pairs
            .insert(Pair::new(Val::string(nested_str), Val::NIL))
            .unwrap();
        let live_custom = vm
            .heap
            .custom_vals
            .insert(CustomVal::new(BoxedVals(vec![Val::pair(nested_pair)])))
            .unwrap();
        // Form a cycle: live_custom -> live_custom.
        vm.heap
            .custom_vals
            .get_mut(live_custom)
            .unwrap()
            .get_mut::<BoxedVals>()
            .unwrap()
            .0
            .push(Val::custom(live_custom));

        let dead_str = alloc_str(&mut vm, "custom-dead");
        let dead_custom = vm
            .heap
            .custom_vals
            .insert(CustomVal::new(BoxedVals(vec![Val::string(dead_str)])))
            .unwrap();

        vm.gc_with_roots([Val::custom(live_custom)]);

        assert!(vm.heap.custom_vals.get(live_custom).is_ok());
        assert!(vm.heap.pairs.get(nested_pair).is_ok());
        assert_eq!(
            vm.heap.strings.get(nested_str).map(SmolStr::as_str),
            Ok("custom-nested")
        );
        assert!(vm.heap.custom_vals.get(dead_custom).is_err());
        assert_eq!(vm.heap.strings.get(dead_str), Err(InvalidHandle));
    }
}
