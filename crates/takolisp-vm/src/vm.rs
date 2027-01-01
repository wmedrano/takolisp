use std::mem::DropGuard;

use smol_str::SmolStr;

use crate::{
    Handle, Slab,
    ast::Ast,
    builtins,
    compiler::Compiler,
    error::{IoError, OptionExt, StackFrame, StackTrace, VmError, VmErrorKind},
    gc::GarbageCollector,
    heap::Heap,
    module::{LoadState, Module, ModuleSlot, ModuleSource},
    upvalue::{OpenUpvalues, Upvalue, UpvalueSource},
    val::{
        Symbol, Val, ValRepr,
        function::{BytecodeFunction, ClosureFunction, Instruction},
    },
};

/// The takolisp virtual machine.
///
/// Used to execute all code.
pub struct Vm {
    pub(crate) heap: Heap,
    pub(crate) stack: Vec<Val>,
    pub(crate) open_upvalues: OpenUpvalues,
}

#[derive(Copy, Clone, Debug)]
enum ReturnAddress {
    Stack(usize),
    Discard,
    Exit,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum FrameKind {
    Normal,
    ModuleImport,
}

#[derive(Debug)]
struct CallFrame {
    kind: FrameKind,
    return_address: ReturnAddress,
    module: Handle<Module>,
    instruction_idx: usize,
    stack_start: usize,
    open_upvalues_start: u32,
    func_val: Val,
}

impl Default for Vm {
    /// Create a new virtual machine that includes all the builtins.
    fn default() -> Vm {
        Vm::new()
    }
}

impl Vm {
    /// Create a new virtual machine that includes all the builtins.
    pub fn new() -> Vm {
        let mut vm = Vm::empty();
        let all_builtins = [
            builtins::fs::register,
            builtins::map::register,
            builtins::register,
            builtins::meta::register,
            builtins::string::register,
            builtins::vec::register,
        ];
        for register in all_builtins {
            let module = register(&mut vm.heap);
            vm.register_module(module);
        }
        vm
    }

    /// Create a minimal `Vm` without any builtins.
    pub fn empty() -> Vm {
        let heap = Heap::default();
        let stack = Vec::with_capacity(256);
        Vm {
            heap,
            stack,
            open_upvalues: OpenUpvalues::new(),
        }
    }

    /// Get a reference to the heap.
    pub fn heap(&self) -> &Heap {
        &self.heap
    }

    /// Get a mutable reference to the heap.
    pub fn heap_mut(&mut self) -> &mut Heap {
        &mut self.heap
    }

    /// Register a [`Module`] on the VM, replacing any existing module with the same source.
    pub fn register_module(&mut self, module: Module) {
        self.heap.modules.insert(module);
    }

    /// Look up the value bound to `name` in `module`.
    pub fn get(&self, module: &ModuleSource, name: &str) -> Option<Val> {
        let sym = self.heap.symbols.get(name)?;
        self.heap.modules.get_by_source(module)?.get(sym)
    }

    /// Define or overwrite a binding for `name` in `module`, creating the module if needed.
    ///
    /// Returns the previous value if `name` was already bound.
    pub fn define(&mut self, module: &ModuleSource, name: &str, val: Val) -> Option<Val> {
        let sym = self.heap.symbols.intern(name);
        let (_, module) = self.heap.modules.get_or_create(module);
        module.insert(sym, val)
    }

    /// Call the function `func_val` with the given `args`.
    ///
    /// `func_val` must be a valid callable value (native function, bytecode function,
    /// closure, or keyword).
    pub fn call(
        &mut self,
        func_val: Val,
        args: impl IntoIterator<Item = Val>,
    ) -> Result<Val, VmError> {
        self.stack.clear();
        self.stack.extend(args);
        let arg_count = self.stack.len();

        let bytecode_res: Result<&BytecodeFunction, Box<VmErrorKind>> = match func_val.repr() {
            ValRepr::NativeFunction(native_function) => {
                let res = native_function.eval(&mut self.heap, &self.stack);
                self.stack.clear();
                return res.map_err(|kind| VmError {
                    kind: *kind,
                    stack_trace: StackTrace::new(vec![StackFrame { func: func_val }]),
                });
            }
            ValRepr::Keyword(key) => {
                let res = eval_keyword(&self.heap, key, &self.stack);
                self.stack.clear();
                return res.map_err(|kind| VmError {
                    kind: *kind,
                    stack_trace: StackTrace::new(vec![StackFrame { func: func_val }]),
                });
            }
            ValRepr::BytecodeFunction(handle) => self
                .heap
                .bytecode_functions
                .get(handle)
                .map_err(Box::<VmErrorKind>::from),
            ValRepr::ClosureFunction(handle) => self
                .heap
                .closure_functions
                .get(handle)
                .and_then(|closure| self.heap.bytecode_functions.get(closure.bytecode))
                .map_err(Box::<VmErrorKind>::from),
            _ => Err(VmErrorKind::NotCallable(func_val).boxed()),
        };

        let (module, locals_count) = match bytecode_res.and_then(|bytecode| {
            bytecode.validate_arity(&func_val, arg_count)?;
            Ok((bytecode.module_handle(), bytecode.locals_count()))
        }) {
            Ok(info) => info,
            Err(err) => {
                self.stack.clear();
                return Err((*err).into());
            }
        };

        self.stack
            .extend(std::iter::repeat_n(Val::UNDEFINED, locals_count));
        let mut call_frames = Vec::with_capacity(64);
        call_frames.push(CallFrame {
            kind: FrameKind::Normal,
            return_address: ReturnAddress::Exit,
            module,
            instruction_idx: 0,
            stack_start: 0,
            open_upvalues_start: 0,
            func_val,
        });
        self.run(call_frames)
    }

    /// Compile `source` as takolisp code in [`ModuleSource::USER`] without executing it.
    ///
    /// Returns a callable bytecode function value that can be invoked with [`Vm::call`].
    pub fn compile(&mut self, source: &str) -> Result<Val, VmError> {
        self.compile_in(&ModuleSource::USER, source)
    }

    /// Compile `source` as takolisp code within `module` without executing it.
    ///
    /// Returns a callable bytecode function value that can be invoked with [`Vm::call`].
    pub fn compile_in(&mut self, module: &ModuleSource, source: &str) -> Result<Val, VmError> {
        let bytecode = self.compile_source_in(module, SmolStr::from(source), false)?;
        let handle = self
            .heap
            .bytecode_functions
            .insert(bytecode)
            .map_err(VmErrorKind::from)?;
        Ok(Val::bytecode_function(handle))
    }

    /// Evaluate `source` as takolisp code.
    ///
    /// Similar to [`Vm::eval_str_in`] but always evaluates in [`ModuleSource::USER`].
    pub fn eval_str(&mut self, source: &str) -> Result<Val, VmError> {
        self.eval_str_in(&ModuleSource::USER, source)
    }

    /// Evaluate `source` as takolisp code within `module`.
    pub fn eval_str_in(&mut self, module: &ModuleSource, source: &str) -> Result<Val, VmError> {
        self.eval_source_in(module, SmolStr::from(source), false)
    }

    /// Load and execute a file as a module.
    ///
    /// Always reads and evaluates the file, reloading it if it was already loaded.
    pub fn load_file(&mut self, path: impl AsRef<std::path::Path>) -> Result<Val, VmError> {
        let path = path.as_ref();
        let module_source = ModuleSource::file(path);
        let source = read_file_to_string(path).map_err(VmErrorKind::from)?;
        self.heap
            .modules
            .get_or_create(&module_source)
            .1
            .set_load_state(LoadState::Loading);
        let eval_res = self.eval_source_in(&module_source, source, true);
        if eval_res.is_err() {
            self.heap
                .modules
                .get_or_create(&module_source)
                .1
                .set_load_state(LoadState::Unloaded);
        }
        eval_res
    }

    /// Run a mark-and-sweep garbage collection cycle on the VM heap.
    ///
    /// Module bindings and values on the VM stack are rooted automatically.
    /// Use [`Vm::gc_with_roots`] if you hold external [`Val`]s that must survive collection.
    pub fn gc(&mut self) {
        self.gc_with_roots(std::iter::empty());
    }

    /// Run a mark-and-sweep garbage collection cycle on the VM heap, keeping `roots` alive.
    ///
    /// Module bindings and values on the VM stack are rooted automatically.
    /// Pass any externally held [`Val`]s that must survive collection in `roots`.
    pub fn gc_with_roots(&mut self, roots: impl IntoIterator<Item = Val>) {
        let mut gc = GarbageCollector::new(self);
        gc.mark_all(roots);
        gc.sweep();
    }
}

impl Vm {
    fn compile_source_in(
        &mut self,
        module_source: &ModuleSource,
        source: SmolStr,
        as_module: bool,
    ) -> Result<BytecodeFunction, VmErrorKind> {
        self.heap.modules.get_or_create(module_source);
        let ast = Ast::parse_in(module_source.clone(), &source, &mut self.heap)
            .map_err(|error| VmErrorKind::ParseError { source, error })?;
        let compiler = Compiler::for_module(module_source.clone(), &mut self.heap);
        let bytecode = if as_module {
            compiler.compile_module(&ast)?
        } else {
            compiler.compile(&ast)?
        };
        Ok(bytecode)
    }

    fn eval_source_in(
        &mut self,
        module_source: &ModuleSource,
        source: SmolStr,
        as_module: bool,
    ) -> Result<Val, VmError> {
        let bytecode = self.compile_source_in(module_source, source, as_module)?;
        let locals_count = bytecode.locals_count();
        let module = bytecode.module_handle();
        let func_val = Val::bytecode_function(
            self.heap
                .bytecode_functions
                .insert(bytecode)
                .map_err(VmErrorKind::from)?,
        );
        self.stack.clear();
        let mut call_frames = Vec::with_capacity(64);
        self.stack
            .extend(std::iter::repeat_n(Val::UNDEFINED, locals_count));
        call_frames.push(CallFrame {
            kind: FrameKind::Normal,
            return_address: ReturnAddress::Exit,
            module,
            instruction_idx: 0,
            stack_start: 0,
            open_upvalues_start: 0,
            func_val,
        });
        self.run(call_frames)
    }

    fn run(&mut self, mut call_frames: Vec<CallFrame>) -> Result<Val, VmError> {
        let loop_result = self.run_loop(&mut call_frames);
        self.open_upvalues
            .close(0, &self.stack, &mut self.heap.upvalues);
        let res = match loop_result {
            Ok(val) => Ok(val),
            Err(err) => {
                let mut err = *err;
                let mut trace_frames = Vec::with_capacity(call_frames.len());
                for frame in call_frames.drain(..).rev() {
                    trace_frames.push(StackFrame {
                        func: frame.func_val,
                    });
                    if frame.kind == FrameKind::ModuleImport
                        && let Some(module) = self.heap.modules.get_mut(frame.module)
                    {
                        module.set_load_state(LoadState::Unloaded);
                        if let ModuleSource::File(path) = module.source() {
                            err = VmErrorKind::ModuleLoadError {
                                path: path.clone(),
                                error: Box::new(err),
                            };
                        }
                    }
                }
                Err(VmError {
                    kind: err,
                    stack_trace: StackTrace::new(trace_frames),
                })
            }
        };
        self.stack.clear();
        res
    }
}

enum FrameAction {
    Eval(usize),
    EnsureLoaded(Handle<Module>),
    MakeClosure(Handle<BytecodeFunction>),
    Return,
}

impl Vm {
    #[inline(never)]
    fn run_loop(&mut self, call_frames: &mut Vec<CallFrame>) -> Result<Val, Box<VmErrorKind>> {
        let mut call_frame = call_frames.last_mut().ok_or_underflow()?;
        loop {
            let frame_action = self.run_loop_inner(call_frame);
            match frame_action? {
                FrameAction::Eval(arg_count) => {
                    call_frame = self.execute_eval(arg_count, call_frames)?;
                }
                FrameAction::Return => {
                    let Some(returning_frame) = call_frames.pop() else {
                        std::hint::cold_path();
                        return Err(VmErrorKind::stack_underflow());
                    };
                    let next_frame = call_frames.last_mut();
                    self.open_upvalues.close(
                        returning_frame.open_upvalues_start as usize,
                        &self.stack,
                        &mut self.heap.upvalues,
                    );
                    let Some((&mut return_val, rest)) = self.stack.split_last_mut() else {
                        std::hint::cold_path();
                        return Err(VmErrorKind::stack_underflow());
                    };
                    match returning_frame.return_address {
                        ReturnAddress::Stack(idx) => {
                            let Some(dst) = rest.get_mut(idx) else {
                                std::hint::cold_path();
                                return Err(VmErrorKind::stack_underflow());
                            };
                            *dst = return_val;
                        }
                        ReturnAddress::Discard => std::hint::cold_path(),
                        ReturnAddress::Exit => {
                            std::hint::cold_path();
                            return Ok(return_val);
                        }
                    }
                    let new_len = rest.len().min(returning_frame.stack_start);
                    self.stack.truncate(new_len);
                    let Some(next_frame) = next_frame else {
                        std::hint::cold_path();
                        return Err(VmErrorKind::stack_underflow());
                    };
                    call_frame = next_frame;
                }
                FrameAction::MakeClosure(bytecode_handle) => {
                    let closure = self.make_closure(
                        bytecode_handle,
                        call_frame.func_val,
                        call_frame.stack_start,
                        call_frame.open_upvalues_start as usize,
                    )?;
                    self.stack.push(closure);
                }
                FrameAction::EnsureLoaded(module_handle) => {
                    call_frame = self.ensure_loaded(call_frames, module_handle)?
                }
            }
        }
    }

    #[inline(always)]
    fn run_loop_inner(
        &mut self,
        call_frame: &mut CallFrame,
    ) -> Result<FrameAction, Box<VmErrorKind>> {
        let instructions: &[Instruction] = match call_frame.func_val.repr() {
            ValRepr::BytecodeFunction(handle) => {
                self.heap.bytecode_functions.get(handle)?.instructions()
            }
            ValRepr::ClosureFunction(handle) => {
                let closure = self.heap.closure_functions.get(handle)?;
                self.heap
                    .bytecode_functions
                    .get(closure.bytecode)?
                    .instructions()
            }
            _ => {
                std::hint::cold_path();
                return Err(VmErrorKind::InvalidBytecode.boxed());
            }
        };
        let mut instruction_idx = DropGuard::new(call_frame.instruction_idx, |instruction_idx| {
            call_frame.instruction_idx = instruction_idx;
        });
        loop {
            let Some(instruction) = instructions.get(*instruction_idx) else {
                std::hint::cold_path();
                return Ok(FrameAction::Return);
            };
            *instruction_idx += 1;
            match instruction {
                Instruction::PushConst(val) => self.stack.push(*val),
                Instruction::Define(slot) => {
                    std::hint::cold_path();
                    let module = self
                        .heap
                        .modules
                        .get_mut(call_frame.module)
                        .ok_or_cold(|| VmErrorKind::InvalidHandle.boxed())?;
                    let val = std::mem::take(self.stack.last_mut().ok_or_underflow()?);
                    let defined = module.define_slot(*slot, val);
                    if !defined {
                        return Err(VmErrorKind::InvalidBytecode.boxed());
                    }
                }
                Instruction::Set(slot) => {
                    let val = std::mem::take(self.stack.last_mut().ok_or_underflow()?);
                    let module = self
                        .heap
                        .modules
                        .get_mut(call_frame.module)
                        .ok_or_cold(|| VmErrorKind::InvalidHandle.boxed())?;
                    let Some(dst) = module.get_slot_mut(*slot) else {
                        return Err(missing_slot_error(module, *slot));
                    };
                    *dst = val;
                }
                Instruction::SetLocal(idx) => {
                    let val = self.stack.pop().ok_or_underflow()?;
                    let absolute_idx = idx + call_frame.stack_start;
                    *self.stack.get_mut(absolute_idx).ok_or_underflow()? = val;
                }
                Instruction::Lookup(module_handle, slot) => {
                    let module = self
                        .heap
                        .modules
                        .get(*module_handle)
                        .ok_or_cold(|| VmErrorKind::ModuleNotFound(None).boxed())?;
                    let Some(val) = module.get_slot(*slot) else {
                        return Err(missing_slot_error(module, *slot));
                    };
                    self.stack.push(val);
                }
                Instruction::LookupLocal(idx) => {
                    let absolute_idx = idx + call_frame.stack_start;
                    let val = self.stack.get(absolute_idx).ok_or_underflow()?;
                    self.stack.push(*val);
                }
                Instruction::LookupUpvalue(upvalue_idx) => {
                    let ValRepr::ClosureFunction(closure_handle) = call_frame.func_val.repr()
                    else {
                        std::hint::cold_path();
                        return Err(VmErrorKind::stack_underflow());
                    };
                    let closure = self.heap.closure_functions.get(closure_handle)?;
                    let upvalue_handle = *closure.upvalues.get(*upvalue_idx).ok_or_underflow()?;
                    let upvalue = self.heap.upvalues.get(upvalue_handle)?;
                    let val = match upvalue {
                        Upvalue::Open(stack_idx) => {
                            *self.stack.get(*stack_idx).ok_or_underflow()?
                        }
                        Upvalue::Closed(val) => *val,
                    };
                    self.stack.push(val);
                }
                Instruction::SetUpvalue(upvalue_idx) => {
                    let val = std::mem::take(self.stack.last_mut().ok_or_underflow()?);

                    let ValRepr::ClosureFunction(closure_handle) = call_frame.func_val.repr()
                    else {
                        std::hint::cold_path();
                        return Err(VmErrorKind::stack_underflow());
                    };
                    let closure = self.heap.closure_functions.get(closure_handle)?;
                    let upvalue_handle = *closure.upvalues.get(*upvalue_idx).ok_or_underflow()?;
                    let upvalue = self.heap.upvalues.get_mut(upvalue_handle)?;
                    match upvalue {
                        Upvalue::Open(stack_idx) => {
                            let dst = self.stack.get_mut(*stack_idx).ok_or_underflow()?;
                            *dst = val;
                        }
                        Upvalue::Closed(dst) => *dst = val,
                    };
                }
                Instruction::Eval(arg_count) => return Ok(FrameAction::Eval(*arg_count)),
                Instruction::Pop(count) => {
                    let new_len = self.stack.len().saturating_sub(*count);
                    self.stack.truncate(new_len);
                }
                Instruction::Jump(offset) => {
                    *instruction_idx = instruction_idx
                        .checked_add_signed(*offset)
                        .ok_or_cold(|| VmErrorKind::InvalidBytecode.boxed())?;
                }
                Instruction::JumpIfNot(offset) => {
                    let val = self.stack.pop().ok_or_underflow()?;
                    if val.is_falsey() {
                        *instruction_idx += *offset;
                    }
                }
                Instruction::JumpIfFalseOrPop(offset) => {
                    let val = self.stack.last().ok_or_underflow()?;
                    if val.is_falsey() {
                        *instruction_idx += *offset;
                    } else {
                        self.stack.pop();
                    }
                }
                Instruction::JumpIfTrueOrPop(offset) => {
                    let val = self.stack.last().ok_or_underflow()?;
                    if !val.is_falsey() {
                        *instruction_idx += *offset;
                    } else {
                        self.stack.pop();
                    }
                }
                Instruction::MakeClosure(bytecode_handle) => {
                    return Ok(FrameAction::MakeClosure(*bytecode_handle));
                }
                Instruction::MarkLoaded(module) => {
                    std::hint::cold_path();
                    self.heap
                        .modules
                        .get_mut(*module)
                        .ok_or_cold(|| VmErrorKind::ModuleNotFound(None).boxed())?
                        .set_load_state(LoadState::Ready);
                }
                Instruction::EnsureLoaded(module_handle) => {
                    std::hint::cold_path();
                    return Ok(FrameAction::EnsureLoaded(*module_handle));
                }
                Instruction::Return => return Ok(FrameAction::Return),
            }
        }
    }

    fn make_closure(
        &mut self,
        bytecode: Handle<BytecodeFunction>,
        enclosing_func: Val,
        stack_start: usize,
        upvalues_start: usize,
    ) -> Result<Val, Box<VmErrorKind>> {
        let capture_sources = self.heap.bytecode_functions.get(bytecode)?.captures();
        let enclosing_upvalues: &[Handle<Upvalue>] = match enclosing_func.repr() {
            ValRepr::ClosureFunction(handle) => self
                .heap
                .closure_functions
                .get(handle)
                .map(|closure| closure.upvalues.as_ref())
                .unwrap_or(&[]),
            _ => &[],
        };
        let upvalues = collect_upvalues(
            capture_sources,
            enclosing_upvalues,
            stack_start,
            self.stack.len(),
            upvalues_start,
            &mut self.open_upvalues,
            &mut self.heap.upvalues,
        )?;
        let handle = self
            .heap
            .closure_functions
            .insert(ClosureFunction::new(bytecode, upvalues))?;
        Ok(Val::closure_function(handle))
    }

    #[cold]
    fn ensure_loaded<'a>(
        &mut self,
        call_frames: &'a mut Vec<CallFrame>,
        module_handle: Handle<Module>,
    ) -> Result<&'a mut CallFrame, Box<VmErrorKind>> {
        let module = self
            .heap
            .modules
            .get(module_handle)
            .ok_or_cold(|| VmErrorKind::ModuleNotFound(None).boxed())?;
        let module_source = module.source().clone();
        let ModuleSource::File(ref path) = module_source else {
            return call_frames.last_mut().ok_or_underflow();
        };
        match module.load_state() {
            LoadState::Ready => return call_frames.last_mut().ok_or_underflow(),
            LoadState::Loading => {
                return Err(VmErrorKind::ModuleLoadError {
                    path: path.clone(),
                    error: Box::new(VmErrorKind::CircularImport(path.clone())),
                }
                .boxed());
            }
            LoadState::Unloaded => {}
        }
        let bytecode = read_file_to_string(path)
            .map_err(VmErrorKind::from)
            .and_then(|source| self.compile_source_in(&module_source, source, true))
            .map_err(|err| {
                VmErrorKind::ModuleLoadError {
                    path: path.clone(),
                    error: Box::new(err),
                }
                .boxed()
            })?;
        let locals_count = bytecode.locals_count();
        let module = bytecode.module_handle();
        let func_val = Val::bytecode_function(self.heap.bytecode_functions.insert(bytecode)?);
        self.heap
            .modules
            .get_mut(module_handle)
            .ok_or_cold(|| VmErrorKind::ModuleNotFound(None).boxed())?
            .set_load_state(LoadState::Loading);
        let stack_start = self.stack.len();
        self.stack
            .extend(std::iter::repeat_n(Val::UNDEFINED, locals_count));
        let open_upvalues_start = self.open_upvalues.len() as u32;
        let new_call_frame = CallFrame {
            kind: FrameKind::ModuleImport,
            return_address: ReturnAddress::Discard,
            module,
            instruction_idx: 0,
            stack_start,
            open_upvalues_start,
            func_val,
        };
        Ok(call_frames.push_mut(new_call_frame))
    }

    fn execute_eval<'a>(
        &mut self,
        arg_count: usize,
        call_frames: &'a mut Vec<CallFrame>,
    ) -> Result<&'a mut CallFrame, Box<VmErrorKind>> {
        let stack_start = self.stack.len().checked_sub(arg_count).ok_or_underflow()?;
        let func_idx = stack_start.checked_sub(1).ok_or_underflow()?;
        let func_val = self.stack[func_idx];
        let bytecode_function = match func_val.repr() {
            ValRepr::NativeFunction(native_function) => {
                let result = native_function.eval(&mut self.heap, &self.stack[stack_start..]);
                return self.finish_immediate_eval(
                    result,
                    func_idx,
                    stack_start,
                    func_val,
                    call_frames,
                );
            }
            ValRepr::Keyword(key) => {
                let result = eval_keyword(&self.heap, key, &self.stack[stack_start..]);
                return self.finish_immediate_eval(
                    result,
                    func_idx,
                    stack_start,
                    func_val,
                    call_frames,
                );
            }
            ValRepr::BytecodeFunction(bytecode_handle) => {
                self.heap.bytecode_functions.get(bytecode_handle)?
            }
            ValRepr::ClosureFunction(closure_handle) => {
                let closure_function = self.heap.closure_functions.get(closure_handle)?;
                self.heap
                    .bytecode_functions
                    .get(closure_function.bytecode)?
            }
            _ => {
                std::hint::cold_path();
                return Err(VmErrorKind::NotCallable(func_val).boxed());
            }
        };
        bytecode_function.validate_arity(&func_val, arg_count)?;
        self.stack.extend(std::iter::repeat_n(
            Val::UNDEFINED,
            bytecode_function.locals_count(),
        ));
        let open_upvalues_start = self.open_upvalues.len() as u32;
        let new_call_frame = CallFrame {
            kind: FrameKind::Normal,
            return_address: ReturnAddress::Stack(func_idx),
            module: bytecode_function.module_handle(),
            instruction_idx: 0,
            stack_start,
            open_upvalues_start,
            func_val,
        };
        Ok(call_frames.push_mut(new_call_frame))
    }

    #[inline]
    fn finish_immediate_eval<'a>(
        &mut self,
        result: Result<Val, Box<VmErrorKind>>,
        func_idx: usize,
        stack_start: usize,
        func_val: Val,
        call_frames: &'a mut Vec<CallFrame>,
    ) -> Result<&'a mut CallFrame, Box<VmErrorKind>> {
        let return_val = result.inspect_err(|_| {
            std::hint::cold_path();
            call_frames.push(CallFrame {
                kind: FrameKind::Normal,
                return_address: ReturnAddress::Stack(func_idx),
                module: self.heap.modules.global_module(),
                instruction_idx: 0,
                stack_start,
                open_upvalues_start: self.open_upvalues.len() as u32,
                func_val,
            });
        })?;
        if let Some(slot) = self.stack.get_mut(func_idx) {
            *slot = return_val;
        } else {
            std::hint::cold_path();
            return Err(VmErrorKind::stack_underflow());
        }
        self.stack.truncate(stack_start);
        call_frames.last_mut().ok_or_underflow()
    }
}

#[inline]
fn eval_keyword(heap: &Heap, key: Symbol, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let (map_val, default_val) = match args {
        [map_val] => (map_val, Val::NIL),
        [map_val, default_val] => (map_val, *default_val),
        [] => {
            std::hint::cold_path();
            return Err(VmErrorKind::MissingArgument.boxed());
        }
        _ => {
            std::hint::cold_path();
            return Err(VmErrorKind::TooManyArguments.boxed());
        }
    };
    let map = map_val.try_as_map(heap)?;
    Ok(map.get(key).unwrap_or(default_val))
}

enum CaptureError {
    StackUnderflow,
    SlabOverflow,
}

impl From<CaptureError> for Box<VmErrorKind> {
    #[cold]
    #[inline(never)]
    fn from(err: CaptureError) -> Self {
        Box::new(match err {
            CaptureError::StackUnderflow => VmErrorKind::StackUnderflow,
            CaptureError::SlabOverflow => VmErrorKind::HeapOverflow,
        })
    }
}

#[inline(never)]
fn collect_upvalues(
    capture_sources: &[UpvalueSource],
    enclosing_upvalues: &[Handle<Upvalue>],
    stack_start: usize,
    stack_len: usize,
    upvalues_start: usize,
    open_upvalues: &mut OpenUpvalues,
    upvalue_slab: &mut Slab<Upvalue>,
) -> Result<Box<[Handle<Upvalue>]>, CaptureError> {
    let mut upvalues = Vec::with_capacity(capture_sources.len());
    for source in capture_sources {
        let upvalue = match source {
            UpvalueSource::Local(idx) => {
                let absolute_idx = idx
                    .checked_add(stack_start)
                    .filter(|&i| i < stack_len)
                    .ok_or_cold(|| CaptureError::StackUnderflow)?;
                open_upvalues
                    .open(upvalues_start, absolute_idx, upvalue_slab)
                    .map_err(|_| CaptureError::SlabOverflow)?
            }
            UpvalueSource::Capture(idx) => enclosing_upvalues
                .get(*idx)
                .copied()
                .ok_or_cold(|| CaptureError::StackUnderflow)?,
        };
        upvalues.push(upvalue);
    }
    Ok(upvalues.into_boxed_slice())
}

fn read_file_to_string(path: &std::path::Path) -> Result<SmolStr, IoError> {
    std::fs::read_to_string(path)
        .map(SmolStr::from)
        .map_err(|err| IoError::ReadFile {
            path: path.to_path_buf(),
            kind: err.kind(),
        })
}

#[cold]
#[inline(never)]
fn missing_slot_error(module: &Module, slot: ModuleSlot) -> Box<VmErrorKind> {
    Box::new(match module.symbol_for_slot(slot) {
        Some(name) => VmErrorKind::SymbolNotFound {
            module: module.source().clone(),
            name,
        },
        None => VmErrorKind::InvalidBytecode,
    })
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;
    use crate::{ModuleSlot, error::assert_vm_err, symbol, val::function::BytecodeFunctionBuilder};

    #[test]
    fn call_frame_fits_in_cache_line() {
        assert_eq!(std::mem::size_of::<CallFrame>(), 64);
    }

    #[test]
    fn nested_function_calls_return_evaluated_result() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(+ 1 2 (+ 3 4))"), Ok(Val::int(10)));
    }

    #[test]
    fn empty_begin_returns_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(begin)"), Ok(Val::NIL));
        assert_eq!(vm.eval_str("(if #true (begin) 2)"), Ok(Val::NIL));
    }

    #[test]
    fn begin_evaluates_expressions_in_order_and_returns_last() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(begin 42)"), Ok(Val::int(42)));
        assert_eq!(vm.eval_str("(begin 1 2 3)"), Ok(Val::int(3)));
        assert_eq!(
            vm.eval_str("(define x 0) (begin (set! x 10) (+ x 5))"),
            Ok(Val::int(15))
        );
    }

    #[test]
    fn non_tail_begin_returns_last_value_to_enclosing_expression() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(+ (begin 1 2) (begin 3 4))"), Ok(Val::int(6)));
    }

    #[test]
    fn empty_and_returns_true() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(and)"), Ok(Val::TRUE));
    }

    #[test]
    fn and_returns_last_truthy_value() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(and 42)"), Ok(Val::int(42)));
        assert_eq!(vm.eval_str("(and 1 2 3)"), Ok(Val::int(3)));
        let empty_str = vm.eval_str(r#"(and 0 "")"#).unwrap();
        assert_eq!(empty_str.formatted(vm.heap()).to_string(), r#""""#);
    }

    #[test]
    fn and_short_circuits_on_false_without_evaluating_remaining_args() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(and #false)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(and #false (1))"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(and 1 #false (1))"), Ok(Val::FALSE));
        assert_eq!(
            vm.eval_str("(define x 0) (and #true (set! x 5) x)"),
            Ok(Val::int(5))
        );
        assert_eq!(
            vm.eval_str("(define y 0) (and #false (set! y 5)) y"),
            Ok(Val::int(0))
        );
    }

    #[test]
    fn and_in_non_tail_and_branch_positions_preserves_result() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(if #true (and #false (if #true 1 2)) 99)"),
            Ok(Val::FALSE)
        );
        assert_eq!(
            vm.eval_str("(if #true (and #true (if #false 1 2)) 99)"),
            Ok(Val::int(2))
        );
        assert_eq!(vm.eval_str("(+ (and #true 1 2) 10)"), Ok(Val::int(12)));
        assert_eq!(vm.eval_str("(not (and #true #false (1)))"), Ok(Val::TRUE));
    }

    #[test]
    fn empty_or_returns_false() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(or)"), Ok(Val::FALSE));
    }

    #[test]
    fn or_returns_first_truthy_value_or_last_false() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(or #false)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(or 42)"), Ok(Val::int(42)));
        assert_eq!(vm.eval_str("(or #false #false)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(or 0 1)"), Ok(Val::int(0)));
    }

    #[test]
    fn or_short_circuits_on_truthy_without_evaluating_remaining_args() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(or 42 (1))"), Ok(Val::int(42)));
        assert_eq!(vm.eval_str("(or #false 42 (1))"), Ok(Val::int(42)));
        assert_eq!(
            vm.eval_str("(define x 0) (or #false (set! x 5) (1))"),
            Ok(Val::UNDEFINED)
        );
        assert_eq!(vm.eval_str("x"), Ok(Val::int(5)));
        assert_eq!(
            vm.eval_str("(define y 0) (or #true (set! y 5)) y"),
            Ok(Val::int(0))
        );
    }

    #[test]
    fn or_in_non_tail_and_branch_positions_preserves_result() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(if #true (or 42 (if #true 1 2)) 99)"),
            Ok(Val::int(42))
        );
        assert_eq!(
            vm.eval_str("(if #true (or #false (if #false 1 2)) 99)"),
            Ok(Val::int(2))
        );
        assert_eq!(vm.eval_str("(+ (or #false 5 (1)) 10)"), Ok(Val::int(15)));
    }

    #[test]
    fn if_returns_correct_branch() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(if #true (if #false 1 2) 3)"), Ok(Val::int(2)));
    }

    #[test]
    fn while_loops_until_condition_is_met() {
        let mut vm = Vm::new();
        vm.eval_str(
            "
            (import vec)
            (define x (vec))
            ",
        )
        .unwrap();
        assert_eq!(
            vm.eval_str(
                "
                (while (< (len x) 10)
                  1
                  2
                  (vec.push! x (len x))
                  3)
                ",
            ),
            Ok(Val::NIL)
        );
        assert_eq!(vm.eval_str("(len x)"), Ok(Val::int(10)));
    }

    #[test]
    fn while_loops_with_empty_body_only_evaluates_pred() {
        let mut vm = Vm::new();
        vm.eval_str(
            "
            (import vec)
            (define x (vec))
            (define (push!)
              (if (< (len x) 10)
                  (begin
                    (vec.push! x 0)
                    #true)
                  #false))
            ",
        )
        .unwrap();
        assert_eq!(vm.eval_str("(while (push!))"), Ok(Val::NIL));
        assert_eq!(vm.eval_str("(len x)"), Ok(Val::int(10)));
    }

    #[test]
    fn multi_expression_lambda_returns_last_expression_with_bound_arg() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                ((lambda (a)
                  (+ 1 2 a)
                  (+ 1 2 3 4 a))
                10)
                "
            ),
            Ok(Val::int(20))
        );
    }

    #[test]
    fn evaluating_native_function_directly_returns_result() {
        let mut vm = Vm::new();
        let result = vm.call(
            Val::native_function(&builtins::PLUS_FN),
            [Val::int(2), Val::int(3), Val::int(4)],
        );
        assert_eq!(result, Ok(Val::int(9)));
    }

    #[test]
    fn evaluating_bytecode_function_directly_binds_args_and_returns_result() {
        let mut vm = Vm::new();
        let func = vm.eval_str("(lambda (a b) (+ a b))").unwrap();
        assert_eq!(vm.call(func, [Val::int(5), Val::int(7)]), Ok(Val::int(12)));
    }

    #[test]
    fn calling_lambda_with_too_few_args_returns_arity_mismatch() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("((lambda (a b) a) 1)"),
            matches VmErrorKind::ArityMismatch {
                func: Val(ValRepr::BytecodeFunction(_)),
                expected: 2,
                actual: 1,
            }
        );
    }

    #[test]
    fn calling_lambda_with_too_many_args_returns_arity_mismatch() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("((lambda () 1) 2)"),
            matches VmErrorKind::ArityMismatch {
                func: Val(ValRepr::BytecodeFunction(_)),
                expected: 0,
                actual: 1,
            }
        );
        assert_vm_err!(
            vm.eval_str("((lambda (a b) (+ a b)) 1 2 3)"),
            matches VmErrorKind::ArityMismatch {
                func: Val(ValRepr::BytecodeFunction(_)),
                expected: 2,
                actual: 3,
            }
        );
    }

    #[test]
    fn calling_named_function_with_wrong_arity_includes_function_in_error() {
        let mut vm = Vm::new();
        vm.eval_str("(define (add a b) (+ a b))").unwrap();
        let add_fn = vm.eval_str("add").unwrap();
        assert_vm_err!(
            vm.eval_str("(add 1)"),
            VmErrorKind::ArityMismatch {
                func: add_fn,
                expected: 2,
                actual: 1,
            }
        );
        assert_eq!(vm.eval_str("(add 1 2)"), Ok(Val::int(3)));
    }

    #[test]
    fn direct_eval_with_wrong_arity_returns_arity_mismatch() {
        let mut vm = Vm::new();
        let func = vm.eval_str("(lambda (x) x)").unwrap();
        assert_vm_err!(
            vm.call(func, []),
            VmErrorKind::ArityMismatch {
                func,
                expected: 1,
                actual: 0,
            }
        );
        assert_vm_err!(
            vm.call(func, [Val::int(1), Val::int(2)]),
            VmErrorKind::ArityMismatch {
                func,
                expected: 1,
                actual: 2,
            }
        );
        assert_eq!(vm.call(func, [Val::int(42)]), Ok(Val::int(42)));
    }

    #[test]
    fn eval_with_insufficient_stack_returns_stack_underflow() {
        let mut vm = Vm::new();
        let global_module = vm.heap.modules.global_module();
        let func = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        instructions: vec![Instruction::Eval(1), Instruction::Return],
                        ..BytecodeFunctionBuilder::new(global_module)
                    }
                    .build(),
                )
                .unwrap(),
        );
        assert_vm_err!(vm.call(func, []), VmErrorKind::StackUnderflow);
    }

    #[test]
    fn calling_keyword_on_map_returns_value_or_nil_when_missing() {
        let mut vm = Vm::new();
        let long_key = vm.heap_mut().symbols.intern("very-long-map-key-name");
        let mut inner_map = crate::Map::new();
        inner_map.set(symbol!("x"), Val::int(10));
        let inner = Val::map(vm.heap_mut().maps.insert(inner_map).unwrap());

        let mut map = crate::Map::new();
        map.set(symbol!("a"), Val::int(2));
        map.set(long_key, Val::int(40));
        map.set(symbol!("inner"), inner);
        let map_val = Val::map(vm.heap_mut().maps.insert(map).unwrap());
        vm.heap
            .modules
            .get_or_create(&ModuleSource::USER)
            .1
            .insert(symbol!("m"), map_val);

        assert_eq!(vm.eval_str("(#:a m)"), Ok(Val::int(2)));
        assert_eq!(
            vm.eval_str("(#:very-long-map-key-name m)"),
            Ok(Val::int(40))
        );
        assert_eq!(vm.eval_str("(#:missing m)"), Ok(Val::NIL));
        assert_eq!(
            vm.eval_str("(+ (#:a m) (#:very-long-map-key-name m))"),
            Ok(Val::int(42))
        );
        assert_eq!(vm.eval_str("(#:x (#:inner m))"), Ok(Val::int(10)));
        assert_eq!(
            vm.call(Val::keyword(symbol!("a")), [map_val]),
            Ok(Val::int(2))
        );
        assert_eq!(
            vm.call(Val::keyword(symbol!("missing")), [map_val]),
            Ok(Val::NIL)
        );
    }

    #[test]
    fn calling_keyword_on_map_with_default_returns_value_or_default_when_missing() {
        let mut vm = Vm::new();
        let long_key = vm.heap_mut().symbols.intern("very-long-map-key-name");

        let mut map = crate::Map::new();
        map.set(symbol!("a"), Val::int(2));
        map.set(symbol!("nil-val"), Val::NIL);
        map.set(symbol!("falsy"), Val::FALSE);
        map.set(long_key, Val::int(40));
        let map_val = Val::map(vm.heap_mut().maps.insert(map).unwrap());
        vm.heap
            .modules
            .get_or_create(&ModuleSource::USER)
            .1
            .insert(symbol!("m"), map_val);

        assert_eq!(vm.eval_str("(#:a m 99)"), Ok(Val::int(2)));
        assert_eq!(vm.eval_str("(#:nil-val m 99)"), Ok(Val::NIL));
        assert_eq!(vm.eval_str("(#:falsy m 99)"), Ok(Val::FALSE));
        assert_eq!(
            vm.eval_str("(#:very-long-map-key-name m 99)"),
            Ok(Val::int(40))
        );
        assert_eq!(vm.eval_str("(#:missing m 99)"), Ok(Val::int(99)));
        assert_eq!(
            vm.eval_str("(#:missing-very-long-key m #false)"),
            Ok(Val::FALSE)
        );
        assert_eq!(vm.eval_str("(#:missing m '())"), Ok(Val::NIL));
        assert_eq!(vm.eval_str("(#:missing m (+ 40 2))"), Ok(Val::int(42)));
        let fallback = vm.eval_str(r#"(#:missing m "fallback")"#).unwrap();
        assert_eq!(fallback.formatted(vm.heap()).to_string(), r#""fallback""#);
        assert_eq!(
            vm.eval_str("((#:missing m (lambda (x) (+ x 1))) 41)"),
            Ok(Val::int(42))
        );
        assert_eq!(
            vm.eval_str("(+ (#:missing m 10) (#:a m 99))"),
            Ok(Val::int(12))
        );
        assert_eq!(
            vm.eval_str("((lambda (k) (k m 99)) #:missing)"),
            Ok(Val::int(99))
        );
        assert_eq!(
            vm.eval_str("(define evals 0) (#:a m (begin (set! evals (+ evals 1)) 99))"),
            Ok(Val::int(2))
        );
        assert_eq!(vm.eval_str("evals"), Ok(Val::int(1)));
        assert_eq!(
            vm.call(Val::keyword(symbol!("a")), [map_val, Val::int(99)]),
            Ok(Val::int(2))
        );
        assert_eq!(
            vm.call(Val::keyword(symbol!("nil-val")), [map_val, Val::int(99)]),
            Ok(Val::NIL)
        );
        assert_eq!(
            vm.call(Val::keyword(symbol!("missing")), [map_val, Val::int(99)]),
            Ok(Val::int(99))
        );
    }

    #[test]
    fn calling_keyword_with_wrong_arity_returns_argument_count_error() {
        let mut vm = Vm::new();
        let map_val = Val::map(vm.heap_mut().maps.insert(crate::Map::new()).unwrap());
        vm.heap
            .modules
            .get_or_create(&ModuleSource::USER)
            .1
            .insert(symbol!("m"), map_val);

        let missing_err = vm.eval_str("(#:foo)").unwrap_err();
        assert_eq!(missing_err.kind, VmErrorKind::MissingArgument);
        assert_eq!(
            missing_err.stack_trace.frames().first(),
            Some(&StackFrame {
                func: Val::keyword(symbol!("foo")),
            })
        );
        assert_eq!(
            missing_err.formatted(&vm).to_string(),
            "missing argument\nstack trace:\n  0: #:foo\n  1: #<fn> (user)"
        );

        for src in ["(#:foo m 1 2)", "(#:foo 123 1 2)"] {
            let too_many_err = vm.eval_str(src).unwrap_err();
            assert_eq!(too_many_err.kind, VmErrorKind::TooManyArguments);
            assert_eq!(
                too_many_err.stack_trace.frames().first(),
                Some(&StackFrame {
                    func: Val::keyword(symbol!("foo")),
                })
            );
        }
    }

    #[test]
    fn calling_keyword_on_non_map_returns_type_error_with_stack_frame() {
        let mut vm = Vm::new();
        for (src, actual) in [
            ("(#:foo 123)", Val::int(123)),
            ("(#:foo 123 99)", Val::int(123)),
            ("(#:foo '() 99)", Val::NIL),
        ] {
            let err = vm.eval_str(src).unwrap_err();
            assert_eq!(
                err.kind,
                VmErrorKind::InvalidType {
                    expected: "map",
                    actual,
                }
            );
            assert_eq!(
                err.stack_trace.frames().first(),
                Some(&StackFrame {
                    func: Val::keyword(symbol!("foo")),
                })
            );
        }
    }

    #[test]
    fn calling_keyword_on_invalid_map_handle_returns_invalid_handle() {
        let mut other = Vm::new();
        let foreign_map = Val::map(other.heap_mut().maps.insert(crate::Map::new()).unwrap());
        let mut vm = Vm::new();

        assert_vm_err!(
            vm.call(Val::keyword(symbol!("foo")), [foreign_map]),
            VmErrorKind::InvalidHandle
        );
        assert_vm_err!(
            vm.call(Val::keyword(symbol!("foo")), [foreign_map, Val::int(99)]),
            VmErrorKind::InvalidHandle
        );
    }

    #[test]
    fn evaluating_non_callable_value_returns_not_callable_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.call(Val::int(42), []),
            VmErrorKind::NotCallable(Val::int(42))
        );
        assert_vm_err!(vm.eval_str("(1 2)"), VmErrorKind::NotCallable(Val::int(1)));
    }

    #[test]
    fn evaluating_invalid_bytecode_function_handle_returns_error() {
        let mut other = Vm::new();
        let foreign_fn = other.eval_str("(lambda () 1)").unwrap();
        let mut vm = Vm::new();

        assert_vm_err!(vm.call(foreign_fn, []), VmErrorKind::InvalidHandle);
    }

    #[test]
    fn evaluating_invalid_closure_function_handle_returns_error() {
        let mut other = Vm::new();
        let foreign_closure = other.eval_str("((lambda (x) (lambda () x)) 1)").unwrap();
        let mut vm = Vm::new();

        assert_vm_err!(vm.call(foreign_closure, []), VmErrorKind::InvalidHandle);
    }

    #[test]
    fn if_without_else_returns_nil_when_predicate_is_false() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(if #false 1)"), Ok(Val::NIL));
    }

    #[test]
    fn if_treats_non_false_values_as_truthy() {
        let mut vm = Vm::new();
        for pred in ["#true", "0", "\"\"", "(if #false 1)"] {
            assert_eq!(
                vm.eval_str(&format!("(if {pred} 1 2)")),
                Ok(Val::int(1)),
                "predicate {pred} should be truthy"
            );
        }
    }

    #[test]
    fn if_skips_evaluating_untaken_branch() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(if #true 1 (1))"), Ok(Val::int(1)));
        assert_eq!(vm.eval_str("(if #false (1) 2)"), Ok(Val::int(2)));
    }

    #[test]
    fn lambda_with_multiple_parameters_binds_positional_arguments() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (a b c) (+ a b)) 10 20 30)"),
            Ok(Val::int(30))
        );
    }

    #[test]
    fn lambda_with_duplicate_parameter_uses_last_argument() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("((lambda (a a) a) 1 2)"), Ok(Val::int(2)));
    }

    #[test]
    fn nested_calls_preserve_caller_locals() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (x) (+ x ((lambda (y) (+ y 1)) 10) x)) 5)"),
            Ok(Val::int(21))
        );
    }

    #[test]
    fn closure_invoked_within_enclosing_frame_reads_open_upvalues() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (x) ((lambda (y) (+ x y)) 10)) 5)"),
            Ok(Val::int(15))
        );
        assert_eq!(
            vm.eval_str("((lambda (x y z) ((lambda () (+ z x z)))) 1 2 3)"),
            Ok(Val::int(7))
        );
        assert_eq!(
            vm.eval_str("(let ((x 10)) ((lambda (y) (+ x y)) 5))"),
            Ok(Val::int(15))
        );
    }

    #[test]
    fn escaping_closure_retains_closed_upvalues_after_enclosing_frame_returns() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (define (make-adder x)
                  (lambda (y) (+ x y)))
                (define add10 (make-adder 10))
                (define add100 (make-adder 100))
                (+ (add10 5) (add100 5) (add10 1))
                "
            ),
            Ok(Val::int(131))
        );
        assert_eq!(
            vm.eval_str(
                "
                (define get-x (let ((x 42)) (lambda () x)))
                (define (churn a b c) (+ a b c))
                (churn 1 2 3)
                (get-x)
                "
            ),
            Ok(Val::int(42))
        );
    }

    #[test]
    fn nested_closures_capture_values_across_multiple_scopes() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (define f (lambda (a) (lambda (b) (lambda (c) (+ a b c)))))
                (((f 1) 20) 300)
                "
            ),
            Ok(Val::int(321))
        );
        assert_eq!(
            vm.eval_str(
                "
                (define deep (lambda (a) (lambda () (lambda () (lambda () a)))))
                ((((deep 99))))
                "
            ),
            Ok(Val::int(99))
        );
        assert_eq!(
            vm.eval_str(
                "
                (define f (lambda (a) (lambda (b) (+ a ((lambda (c) (+ a b c)) 1)))))
                ((f 10) 5)
                "
            ),
            Ok(Val::int(26))
        );
    }

    #[test]
    fn sibling_closures_sharing_mutable_capture_observe_mutations() {
        let mut vm = Vm::new();
        let res = vm
            .eval_str(
                "
                (import vec)
                (define (make-counter start)
                  (let ((state (vec start)))
                    (list
                      (lambda ()
                        (vec.set! state 0 (+ (nth state 0) 1))
                        (nth state 0))
                      (lambda ()
                        (nth state 0)))))
                (define c1 (make-counter 0))
                (define inc1 (first c1))
                (define get1 (nth c1 1))
                (define c2 (make-counter 10))
                (define inc2 (first c2))
                (define get2 (nth c2 1))
                (inc1)
                (inc1)
                (inc2)
                (list (get1) (get2))
                ",
            )
            .unwrap();
        assert_eq!(res.formatted(vm.heap()).to_string(), "(2 11)");
    }

    #[test]
    fn closure_lexical_shadowing_resolves_innermost_binding() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (x) ((lambda (x) (+ x 1)) 10)) 5)"),
            Ok(Val::int(11))
        );
        assert_eq!(
            vm.eval_str("((((lambda (x) (lambda (x) (lambda () x))) 1) 2))"),
            Ok(Val::int(2))
        );
        assert_eq!(
            vm.eval_str("(((lambda (x) (let ((y x) (x 20)) (lambda () (+ x y)))) 5))"),
            Ok(Val::int(25))
        );
        assert_eq!(
            vm.eval_str("(((lambda (x) (let ((x 20) (y x)) (lambda () (+ x y)))) 5))"),
            Ok(Val::int(40))
        );
        assert_eq!(
            vm.eval_str("(define x 100) (((lambda (x) (lambda () x)) 7))"),
            Ok(Val::int(7))
        );
        assert_eq!(
            vm.eval_str("(((lambda (x x) (lambda () x)) 1 2))"),
            Ok(Val::int(2))
        );
    }

    #[test]
    fn direct_eval_of_closure_executes_with_captured_upvalues() {
        let mut vm = Vm::new();
        let add5 = vm
            .eval_str("((lambda (x) (lambda (y) (+ x y))) 5)")
            .unwrap();

        assert_eq!(vm.call(add5, [Val::int(7)]), Ok(Val::int(12)));
    }

    #[test]
    fn direct_eval_of_closure_with_wrong_arity_returns_arity_mismatch() {
        let mut vm = Vm::new();
        let add5 = vm
            .eval_str("((lambda (x) (lambda (y) (+ x y))) 5)")
            .unwrap();

        assert_vm_err!(
            vm.call(add5, []),
            VmErrorKind::ArityMismatch {
                func: add5,
                expected: 1,
                actual: 0,
            }
        );
    }

    #[test]
    fn escaping_closure_preserves_upvalues_after_enclosing_frame_errors() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str(
                "
                (define saved (begin))
                ((lambda (x)
                   (set! saved (lambda () x))
                   (/ 1 0))
                 42)
                "
            ),
            VmErrorKind::DivisionByZero
        );
        assert_eq!(vm.eval_str("(saved)"), Ok(Val::int(42)));
    }

    #[test]
    fn make_closure_with_oob_local_capture_returns_stack_underflow() {
        use crate::upvalue::UpvalueSource;

        let mut vm = Vm::new();
        let global_module = vm.heap.modules.global_module();
        let bad_local_inner = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    captures: vec![UpvalueSource::Local(10)].into(),
                    instructions: vec![Instruction::LookupUpvalue(0), Instruction::Return],
                    ..BytecodeFunctionBuilder::new(global_module)
                }
                .build(),
            )
            .unwrap();
        let bad_local_outer = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        instructions: vec![
                            Instruction::MakeClosure(bad_local_inner),
                            Instruction::Return,
                        ],
                        ..BytecodeFunctionBuilder::new(global_module)
                    }
                    .build(),
                )
                .unwrap(),
        );
        assert_vm_err!(vm.call(bad_local_outer, []), VmErrorKind::StackUnderflow);
    }

    #[test]
    fn make_closure_with_oob_parent_capture_returns_stack_underflow() {
        use crate::upvalue::UpvalueSource;

        let mut vm = Vm::new();
        let global_module = vm.heap.modules.global_module();

        let bad_capture_inner = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    captures: vec![UpvalueSource::Capture(0)].into(),
                    instructions: vec![Instruction::LookupUpvalue(0), Instruction::Return],
                    ..BytecodeFunctionBuilder::new(global_module)
                }
                .build(),
            )
            .unwrap();
        let bad_capture_outer = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        instructions: vec![
                            Instruction::MakeClosure(bad_capture_inner),
                            Instruction::Return,
                        ],
                        ..BytecodeFunctionBuilder::new(global_module)
                    }
                    .build(),
                )
                .unwrap(),
        );
        assert_vm_err!(vm.call(bad_capture_outer, []), VmErrorKind::StackUnderflow);
    }

    #[test]
    fn lookup_upvalue_out_of_bounds_returns_stack_underflow() {
        let mut vm = Vm::new();
        let global_module = vm.heap.modules.global_module();

        let bad_lookup = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        instructions: vec![Instruction::LookupUpvalue(0), Instruction::Return],
                        ..BytecodeFunctionBuilder::new(global_module)
                    }
                    .build(),
                )
                .unwrap(),
        );
        assert_vm_err!(vm.call(bad_lookup, []), VmErrorKind::StackUnderflow);
    }

    #[test]
    fn pop_below_open_upvalue_returns_stack_underflow_without_panicking() {
        use crate::upvalue::UpvalueSource;

        let mut vm = Vm::new();
        let global_module = vm.heap.modules.global_module();

        let inner = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    captures: vec![UpvalueSource::Local(0)].into(),
                    instructions: vec![Instruction::LookupUpvalue(0), Instruction::Return],
                    ..BytecodeFunctionBuilder::new(global_module)
                }
                .build(),
            )
            .unwrap();
        let pop_below_upvalue = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        parameters: vec![symbol!("x")],
                        instructions: vec![
                            Instruction::MakeClosure(inner),
                            Instruction::Pop(10),
                            Instruction::Return,
                        ],
                        ..BytecodeFunctionBuilder::new(global_module)
                    }
                    .build(),
                )
                .unwrap(),
        );
        assert_vm_err!(
            vm.call(pop_below_upvalue, [Val::int(1)]),
            VmErrorKind::StackUnderflow
        );
    }

    #[test]
    fn let_binds_locals_sequentially() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(let ((x 1)) x)"), Ok(Val::int(1)));
        assert_eq!(
            vm.eval_str("(let ((x 1) (y (+ x 2))) (+ x y))"),
            Ok(Val::int(4))
        );
    }

    #[test]
    fn empty_let_evaluates_body() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(let () 42)"), Ok(Val::int(42)));
    }

    #[test]
    fn let_with_empty_body_returns_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(let ((x 1)))"), Ok(Val::NIL));
    }

    #[test]
    fn let_with_multiple_body_expressions_returns_last() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(let ((x 10)) (+ x 1) (+ x 2))"),
            Ok(Val::int(12))
        );
    }

    #[test]
    fn let_in_non_tail_position_returns_result_to_enclosing_call() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(+ 1 (let ((x 2)) x) (let ((y 3)) y))"),
            Ok(Val::int(6))
        );
    }

    #[test]
    fn let_inside_lambda_accesses_and_shadows_enclosing_locals() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (a) (let ((b (+ a 1))) (+ a b))) 10)"),
            Ok(Val::int(21))
        );
        assert_eq!(
            vm.eval_str("((lambda (x) (+ (let ((x (+ x 10))) (let ((x (+ x 1))) x)) x)) 5)"),
            Ok(Val::int(21))
        );
    }

    #[test]
    fn sequential_evaluations_isolate_vm_stack() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(+ 1 2)"), Ok(Val::int(3)));
        assert_eq!(vm.eval_str("(+ 4 5)"), Ok(Val::int(9)));
    }

    #[test]
    fn define_sets_global_and_returns_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(define x 42)"), Ok(Val::UNDEFINED));
        assert_eq!(vm.eval_str("x"), Ok(Val::int(42)));
    }

    #[test]
    fn define_followed_by_expression_uses_defined_value() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(define x 10) (+ x 5)"), Ok(Val::int(15)));
    }

    #[test]
    fn define_function_shorthand_binds_callable_function() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(define (add-and-inc a b) (+ a b) (+ a b 1)) (add-and-inc 3 4)"),
            Ok(Val::int(8))
        );
    }

    #[test]
    fn define_function_shorthand_with_empty_body_returns_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(define (noop)) (noop)"), Ok(Val::NIL));
    }

    #[test]
    fn define_function_shorthand_records_function_name() {
        let mut vm = Vm::new();
        vm.eval_str("(define (add-and-inc a b) (+ a b))").unwrap();
        let ValRepr::BytecodeFunction(named_fn) = vm.eval_str("add-and-inc").unwrap().repr() else {
            panic!("expected bytecode function");
        };
        let add_and_inc = vm.heap_mut().symbols.intern("add-and-inc");
        assert_eq!(
            vm.heap().bytecode_functions.get(named_fn).unwrap().name(),
            Some(add_and_inc)
        );
    }

    #[test]
    fn anonymous_lambda_has_no_function_name() {
        let mut vm = Vm::new();
        let ValRepr::BytecodeFunction(anon_fn) = vm.eval_str("(lambda () 1)").unwrap().repr()
        else {
            panic!("expected bytecode function");
        };
        assert_eq!(
            vm.heap().bytecode_functions.get(anon_fn).unwrap().name(),
            None
        );
    }

    #[test]
    fn evaluating_source_defaults_to_user_module() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(define x 42)"), Ok(Val::UNDEFINED));
        let user_module = vm
            .heap()
            .modules
            .get_by_source(&ModuleSource::internal(symbol!("user")))
            .unwrap();
        assert_eq!(user_module.get(symbol!("x")), Some(Val::int(42)));
    }

    #[test]
    fn evaluating_in_distinct_modules_isolates_definitions() {
        let mut vm = Vm::new();
        let mod_a = ModuleSource::internal(symbol!("mod_a"));
        let mod_b = ModuleSource::file("examples/mod_b.tl");

        assert_eq!(vm.eval_str_in(&mod_a, "(define x 10)"), Ok(Val::UNDEFINED));
        assert_eq!(vm.eval_str_in(&mod_b, "(define x 20)"), Ok(Val::UNDEFINED));

        assert_eq!(vm.eval_str_in(&mod_a, "(+ x 1)"), Ok(Val::int(11)));
        assert_eq!(vm.eval_str_in(&mod_b, "(+ x 1)"), Ok(Val::int(21)));
        assert_eq!(
            vm.heap()
                .modules
                .get_by_source(&ModuleSource::internal(symbol!("user")))
                .unwrap()
                .get(symbol!("x")),
            None
        );
    }

    #[test]
    fn bytecode_function_records_originating_module() {
        let mut vm = Vm::new();
        let ValRepr::BytecodeFunction(user_fn) = vm.eval_str("(lambda (x) x)").unwrap().repr()
        else {
            panic!("expected bytecode function");
        };
        let user_handle = vm
            .heap()
            .modules
            .source_to_id(&ModuleSource::internal(symbol!("user")))
            .unwrap();
        assert_eq!(
            vm.heap()
                .bytecode_functions
                .get(user_fn)
                .unwrap()
                .module_handle(),
            user_handle
        );

        let custom_mod = ModuleSource::file("lib/math.tl");
        let ValRepr::BytecodeFunction(custom_fn) = vm
            .eval_str_in(&custom_mod, "(lambda (x) x)")
            .unwrap()
            .repr()
        else {
            panic!("expected bytecode function");
        };
        let custom_handle = vm.heap().modules.source_to_id(&custom_mod).unwrap();
        assert_eq!(
            vm.heap()
                .bytecode_functions
                .get(custom_fn)
                .unwrap()
                .module_handle(),
            custom_handle
        );
    }

    #[test]
    fn bytecode_function_looks_up_in_its_own_module() {
        let mut vm = Vm::new();
        let math_mod = ModuleSource::internal(symbol!("math"));

        vm.eval_str_in(&math_mod, "(define base 100)").unwrap();
        let adder = vm
            .eval_str_in(&math_mod, "(lambda (v) (+ base v))")
            .unwrap();

        assert_eq!(vm.call(adder, [Val::int(23)]), Ok(Val::int(123)));

        // Also verify calling from another module preserves both modules' scopes.
        let run_math = vm.heap_mut().symbols.intern("run-math");
        vm.heap
            .modules
            .get_or_create(&ModuleSource::internal(symbol!("user")))
            .1
            .insert(run_math, adder);
        assert_eq!(
            vm.eval_str("(define base 1) (+ base (run-math 5))"),
            Ok(Val::int(106))
        );
    }

    #[test]
    fn lookup_falls_back_to_global_module() {
        let mut vm = Vm::new();
        assert!(matches!(
            vm.heap()
                .modules
                .get_by_source(&ModuleSource::GLOBAL)
                .unwrap()
                .get(symbol!("+")),
            Some(Val(ValRepr::NativeFunction(_)))
        ));
        assert_eq!(
            vm.heap()
                .modules
                .get_by_source(&ModuleSource::internal(symbol!("user")))
                .unwrap()
                .get(symbol!("+")),
            None
        );

        vm.eval_str_in(&ModuleSource::GLOBAL, "(define shared 7)")
            .unwrap();
        assert_eq!(vm.eval_str("(+ shared 3)"), Ok(Val::int(10)));
    }

    #[test]
    fn module_definition_shadows_global_symbol_without_mutating_global() {
        let mut vm = Vm::new();
        vm.eval_str_in(&ModuleSource::GLOBAL, "(define shared 7)")
            .unwrap();

        let custom_mod = ModuleSource::internal(symbol!("custom"));
        assert_eq!(
            vm.eval_str_in(&custom_mod, "(define shared 100) (+ shared 3)"),
            Ok(Val::int(103))
        );
        assert_eq!(vm.eval_str("shared"), Ok(Val::int(7)));
    }

    #[test]
    fn define_in_missing_module_returns_invalid_handle_error() {
        let mut vm = Vm::new();
        let missing_mod = ModuleSource::internal(symbol!("missing"));
        let (missing_handle, _) = vm.heap.modules.get_or_create(&missing_mod);
        vm.heap.modules.remove(missing_handle);
        let func = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        instructions: vec![
                            Instruction::PushConst(Val::int(42)),
                            Instruction::Define(ModuleSlot::new(0)),
                            Instruction::PushConst(Val::NIL),
                            Instruction::Return,
                        ],
                        ..BytecodeFunctionBuilder::new(missing_handle)
                    }
                    .build(),
                )
                .unwrap(),
        );

        assert_vm_err!(vm.call(func, []), VmErrorKind::InvalidHandle);
    }

    #[test]
    fn import_allows_qualified_lookup_across_modules() {
        let mut vm = Vm::new();
        let math_mod = ModuleSource::file("lib/math.tl");
        assert_eq!(
            vm.eval_str_in(&math_mod, "(define inc (lambda (x) (+ x 1)))"),
            Ok(Val::UNDEFINED)
        );
        let math_id = vm.heap.modules.source_to_id(&math_mod).unwrap();
        vm.heap
            .modules
            .get_mut(math_id)
            .unwrap()
            .set_load_state(LoadState::Ready);

        assert_eq!(
            vm.eval_str(r#"(import "lib/math.tl" as m) (m.inc 41)"#),
            Ok(Val::int(42))
        );
    }

    fn vm_with_loaded_modules(paths: &[&str]) -> Vm {
        let mut vm = Vm::new();
        for path in paths {
            let source = ModuleSource::file(*path);
            vm.eval_str_in(&source, "(define inc (lambda (x) (+ x 1)))")
                .unwrap();
            let source_id = vm.heap.modules.source_to_id(&source).unwrap();
            vm.heap
                .modules
                .get_mut(source_id)
                .unwrap()
                .set_load_state(LoadState::Ready);
        }
        vm
    }

    #[test]
    fn reimporting_same_module_under_same_alias_is_allowed() {
        let mut vm = vm_with_loaded_modules(&["lib/math.tl"]);
        assert_eq!(vm.eval_str(r#"(import "lib/math.tl" as m)"#), Ok(Val::NIL));
        assert_eq!(
            vm.eval_str(r#"(import "./lib/math.tl" as m) (m.inc 1)"#),
            Ok(Val::int(2))
        );
    }

    #[test]
    fn importing_different_module_under_existing_alias_is_error() {
        let mut vm = vm_with_loaded_modules(&["lib/math.tl", "lib/other.tl"]);
        vm.eval_str(r#"(import "lib/math.tl" as m)"#).unwrap();
        assert_vm_err!(
            vm.eval_str(r#"(import "lib/other.tl" as m)"#),
            VmErrorKind::ImportAliasConflict {
                alias: symbol!("m"),
                existing: ModuleSource::file("lib/math.tl"),
                new: ModuleSource::file("lib/other.tl"),
            }
        );
        assert_eq!(
            vm.eval_str("(m.inc 1)"),
            Ok(Val::int(2)),
            "original alias is preserved"
        );
    }

    #[test]
    fn internal_import_allows_qualified_lookup_with_default_alias() {
        let mut vm = Vm::new();
        let math_mod = ModuleSource::internal(symbol!("math"));
        vm.eval_str_in(&math_mod, "(define inc (lambda (x) (+ x 1)))")
            .unwrap();

        assert_eq!(vm.eval_str("(import math) (math.inc 41)"), Ok(Val::int(42)));
    }

    #[test]
    fn internal_import_allows_qualified_lookup_with_explicit_alias() {
        let mut vm = Vm::new();
        let math_mod = ModuleSource::internal(symbol!("math"));
        vm.eval_str_in(&math_mod, "(define inc (lambda (x) (+ x 1)))")
            .unwrap();

        assert_eq!(
            vm.eval_str("(import math as m) (m.inc 41)"),
            Ok(Val::int(42))
        );
    }

    #[test]
    fn internal_import_allows_importing_global_module() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(import global as g) (define + 10) (g.+ + 5)"),
            Ok(Val::int(15))
        );
    }

    #[test]
    fn internal_import_of_missing_module_returns_module_not_found() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(import missing)"),
            VmErrorKind::ModuleNotFound(Some(ModuleSource::internal(symbol!("missing"))))
        );

        let err = vm.eval_str("(import nonexistent_module)").unwrap_err();
        assert_eq!(
            err.formatted(&vm).to_string(),
            "module not found: nonexistent_module"
        );
    }

    #[test]
    fn reimporting_same_internal_module_under_same_alias_is_allowed() {
        let mut vm = Vm::new();
        let math_mod = ModuleSource::internal(symbol!("math"));
        vm.eval_str_in(&math_mod, "(define inc (lambda (x) (+ x 1)))")
            .unwrap();

        assert_eq!(vm.eval_str("(import math as m)"), Ok(Val::NIL));
        assert_eq!(vm.eval_str("(import math as m) (m.inc 1)"), Ok(Val::int(2)));
    }

    #[test]
    fn importing_different_internal_module_under_existing_alias_is_error() {
        let mut vm = Vm::new();
        let math_mod = ModuleSource::internal(symbol!("math"));
        let other_mod = ModuleSource::internal(symbol!("other"));
        vm.eval_str_in(&math_mod, "(define inc (lambda (x) (+ x 1)))")
            .unwrap();
        vm.eval_str_in(&other_mod, "(define inc (lambda (x) (+ x 2)))")
            .unwrap();

        vm.eval_str("(import math as m)").unwrap();
        assert_vm_err!(
            vm.eval_str("(import other as m)"),
            VmErrorKind::ImportAliasConflict {
                alias: symbol!("m"),
                existing: math_mod,
                new: other_mod,
            }
        );
        assert_eq!(
            vm.eval_str("(m.inc 1)"),
            Ok(Val::int(2)),
            "original alias is preserved"
        );
    }

    #[test]
    fn file_module_can_import_internal_module() {
        let mut vm = Vm::new();
        let math_mod = ModuleSource::internal(symbol!("math"));
        vm.eval_str_in(&math_mod, "(define inc (lambda (x) (+ x 1)))")
            .unwrap();

        let path = std::env::temp_dir().join(format!(
            "takolisp_file_imports_internal_test_{}.tl",
            std::process::id()
        ));
        std::fs::write(&path, "(import math as m) (define res (m.inc 41))").unwrap();
        let import_src = format!(
            r#"(import "{}" as app) app.res"#,
            path.display().to_string().replace('\\', "\\\\")
        );
        let result = vm.eval_str(&import_src);
        let _ = std::fs::remove_file(&path);
        assert_eq!(result, Ok(Val::int(42)));
    }

    #[test]
    fn evaluating_invalid_syntax_returns_parse_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str(".foo"), matches VmErrorKind::ParseError { .. });
        assert_vm_err!(
            vm.eval_str("(import)"),
            matches VmErrorKind::ParseError { .. }
        );
    }

    #[test]
    fn lookup_of_uninitialized_define_returns_symbol_not_found() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(define (f) g) (f) (define g 42)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleSource::USER,
                name: symbol!("g"),
            }
        );

        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(define a b) (define b 1)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleSource::USER,
                name: symbol!("b"),
            }
        );
    }

    #[test]
    fn calling_function_with_undefined_symbol_returns_local_module_not_found() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(define (foo) x)"), Ok(Val::UNDEFINED));
        assert_vm_err!(
            vm.eval_str("(foo)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleSource::USER,
                name: symbol!("x"),
            }
        );
    }

    #[test]
    fn defining_symbol_after_function_resolves_on_later_call() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(define (foo) x)"), Ok(Val::UNDEFINED));
        assert_eq!(vm.eval_str("(define x 12)"), Ok(Val::UNDEFINED));
        assert_eq!(vm.eval_str("(foo)"), Ok(Val::int(12)));
    }

    #[test]
    fn mark_loaded_sets_module_loaded_state() {
        let mut vm = Vm::new();
        let global_module = vm.heap.modules.global_module();
        let file_mod = ModuleSource::file("lib/math.tl");
        let file_handle = vm.heap.modules.get_or_create(&file_mod).0;
        assert!(
            !vm.heap()
                .modules
                .get_by_source(&file_mod)
                .unwrap()
                .is_ready()
        );

        let func = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        instructions: vec![
                            Instruction::MarkLoaded(file_handle),
                            Instruction::PushConst(Val::NIL),
                            Instruction::Return,
                        ],
                        ..BytecodeFunctionBuilder::new(global_module)
                    }
                    .build(),
                )
                .unwrap(),
        );

        assert_eq!(vm.call(func, []), Ok(Val::NIL));
        assert!(
            vm.heap()
                .modules
                .get_by_source(&file_mod)
                .unwrap()
                .is_ready()
        );
    }

    #[test]
    fn mark_loaded_missing_module_returns_module_not_found_error() {
        let mut vm = Vm::new();
        let global_module = vm.heap.modules.global_module();
        let missing_mod = ModuleSource::file("lib/missing.tl");
        let missing_handle = vm.heap.modules.get_or_create(&missing_mod).0;
        vm.heap.modules.remove(missing_handle);
        let func = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        instructions: vec![
                            Instruction::MarkLoaded(missing_handle),
                            Instruction::PushConst(Val::NIL),
                            Instruction::Return,
                        ],
                        ..BytecodeFunctionBuilder::new(global_module)
                    }
                    .build(),
                )
                .unwrap(),
        );

        assert_vm_err!(vm.call(func, []), VmErrorKind::ModuleNotFound(None));
    }

    #[test]
    fn evaluating_source_in_file_module_leaves_module_unloaded() {
        let mut vm = Vm::new();
        let file_mod = ModuleSource::file("lib/branch.tl");
        vm.heap.modules.get_or_create(&file_mod);
        assert!(
            !vm.heap()
                .modules
                .get_by_source(&file_mod)
                .unwrap()
                .is_ready()
        );

        assert_eq!(vm.eval_str_in(&file_mod, "(if #true 1 2)"), Ok(Val::int(1)));
        assert!(
            !vm.heap()
                .modules
                .get_by_source(&file_mod)
                .unwrap()
                .is_ready()
        );
    }

    #[test]
    fn loading_file_evaluates_definitions_and_marks_module_loaded() {
        let mut path = std::env::temp_dir();
        path.push(format!("takolisp_load_file_test_{}.tl", std::process::id()));
        std::fs::write(&path, "(define answer 42) (if #true answer 0)").unwrap();

        let mut vm = Vm::new();
        let file_mod = ModuleSource::file(&path);
        let res = vm.load_file(&path);
        let _ = std::fs::remove_file(&path);

        assert_eq!(res, Ok(Val::int(42)));
        let module = vm.heap().modules.get_by_source(&file_mod).unwrap();
        assert!(module.is_ready());
        assert_eq!(module.get(symbol!("answer")), Some(Val::int(42)));
    }

    #[test]
    fn loading_missing_file_returns_io_error() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "takolisp_missing_file_test_{}.tl",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);

        let mut vm = Vm::new();
        assert_vm_err!(
            vm.load_file(&path),
            VmErrorKind::IoError(IoError::ReadFile {
                path,
                kind: std::io::ErrorKind::NotFound,
            })
        );
    }

    #[test]
    fn ensure_loaded_missing_file_returns_io_error() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "takolisp_ensure_loaded_missing_file_test_{}.tl",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);

        let mut vm = Vm::new();
        let global_module = vm.heap.modules.global_module();
        let file_mod = ModuleSource::file(&path);
        let file_handle = vm.heap.modules.get_or_create(&file_mod).0;
        let func = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        instructions: vec![
                            Instruction::EnsureLoaded(file_handle),
                            Instruction::Return,
                        ],
                        ..BytecodeFunctionBuilder::new(global_module)
                    }
                    .build(),
                )
                .unwrap(),
        );
        assert_vm_err!(
            vm.call(func, []),
            VmErrorKind::ModuleLoadError {
                path: path.clone(),
                error: Box::new(VmErrorKind::IoError(IoError::ReadFile {
                    path,
                    kind: std::io::ErrorKind::NotFound,
                })),
            }
        );
    }

    #[test]
    fn import_loads_file_module_from_disk() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "takolisp_import_loads_file_test_{}.tl",
            std::process::id()
        ));
        std::fs::write(&path, "(define inc (lambda (x) (+ x 1)))").unwrap();

        let mut vm = Vm::new();
        let import_src = format!(
            r#"(import "{}" as m) (m.inc 41)"#,
            path.to_string_lossy().replace('\\', "\\\\")
        );
        let result = vm.eval_str(&import_src);

        let _ = std::fs::remove_file(&path);
        assert_eq!(result, Ok(Val::int(42)));
        assert!(
            vm.heap()
                .modules
                .get_by_source(&ModuleSource::file(&path))
                .unwrap()
                .is_ready()
        );
    }

    #[test]
    fn import_loads_file_module_with_top_level_let() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "takolisp_import_let_test_{}.tl",
            std::process::id()
        ));
        std::fs::write(
            &path,
            "(define answer 0) (let ((base 40)) (set! answer (+ base 2)))",
        )
        .unwrap();

        let mut vm = Vm::new();
        let import_src = format!(
            r#"(import "{}" as m) (+ 10 m.answer)"#,
            path.to_string_lossy().replace('\\', "\\\\")
        );
        let result = vm.eval_str(&import_src);

        let _ = std::fs::remove_file(&path);
        assert_eq!(result, Ok(Val::int(52)));
        assert!(
            vm.heap()
                .modules
                .get_by_source(&ModuleSource::file(&path))
                .unwrap()
                .is_ready()
        );
    }

    #[test]
    fn direct_self_import_returns_circular_import_error() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "takolisp_self_import_test_{}.tl",
            std::process::id()
        ));
        let escaped_path = path.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(&path, format!(r#"(import "{escaped_path}" as self_mod)"#)).unwrap();

        let mut vm = Vm::new();
        let result = vm.load_file(&path);

        let _ = std::fs::remove_file(&path);
        assert_vm_err!(
            result,
            VmErrorKind::ModuleLoadError {
                path: path.clone(),
                error: Box::new(VmErrorKind::CircularImport(path.clone())),
            }
        );
        assert_eq!(
            vm.heap()
                .modules
                .get_by_source(&ModuleSource::file(&path))
                .unwrap()
                .load_state(),
            LoadState::Unloaded
        );
    }

    #[test]
    fn mutual_circular_import_returns_circular_import_error() {
        let pid = std::process::id();
        let mut path_a = std::env::temp_dir();
        path_a.push(format!("takolisp_mutual_a_{pid}.tl"));
        let mut path_b = std::env::temp_dir();
        path_b.push(format!("takolisp_mutual_b_{pid}.tl"));

        let escaped_a = path_a.to_string_lossy().replace('\\', "\\\\");
        let escaped_b = path_b.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(&path_a, format!(r#"(import "{escaped_b}" as b)"#)).unwrap();
        std::fs::write(&path_b, format!(r#"(import "{escaped_a}" as a)"#)).unwrap();

        let mut vm = Vm::new();
        let result = vm.eval_str(&format!(r#"(import "{escaped_a}" as a)"#));

        let _ = std::fs::remove_file(&path_a);
        let _ = std::fs::remove_file(&path_b);
        assert_vm_err!(
            result,
            VmErrorKind::ModuleLoadError {
                path: path_a.clone(),
                error: Box::new(VmErrorKind::ModuleLoadError {
                    path: path_b.clone(),
                    error: Box::new(VmErrorKind::ModuleLoadError {
                        path: path_a.clone(),
                        error: Box::new(VmErrorKind::CircularImport(path_a.clone())),
                    }),
                }),
            }
        );
        assert_eq!(
            vm.heap()
                .modules
                .get_by_source(&ModuleSource::file(&path_a))
                .unwrap()
                .load_state(),
            LoadState::Unloaded
        );
        assert_eq!(
            vm.heap()
                .modules
                .get_by_source(&ModuleSource::file(&path_b))
                .unwrap()
                .load_state(),
            LoadState::Unloaded
        );
    }

    #[test]
    fn failed_import_resets_load_state_to_unloaded() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "takolisp_failed_import_test_{}.tl",
            std::process::id()
        ));
        std::fs::write(&path, "(unknown_symbol)").unwrap();

        let mut vm = Vm::new();
        let escaped_path = path.to_string_lossy().replace('\\', "\\\\");
        let result = vm.eval_str(&format!(r#"(import "{escaped_path}" as bad)"#));

        let _ = std::fs::remove_file(&path);
        assert_vm_err!(result, matches VmErrorKind::ModuleLoadError { .. });
        assert_eq!(
            vm.heap()
                .modules
                .get_by_source(&ModuleSource::file(&path))
                .unwrap()
                .load_state(),
            LoadState::Unloaded
        );
    }

    #[test]
    fn nested_calls_error_captures_stack_trace_innermost_first() {
        let mut vm = Vm::new();
        let other_mod = ModuleSource::internal(symbol!("other"));
        vm.eval_str_in(&other_mod, "(define (boom) (/ 1 0))")
            .unwrap();
        let boom = vm
            .heap()
            .modules
            .get_by_source(&other_mod)
            .unwrap()
            .get(symbol!("boom"))
            .unwrap();
        vm.heap
            .modules
            .get_or_create(&ModuleSource::USER)
            .1
            .insert(symbol!("boom"), boom);

        let err = vm
            .eval_str(
                "
                (define (outer) ((lambda () (boom))))
                (outer)
                ",
            )
            .unwrap_err();
        assert_eq!(err.kind, VmErrorKind::DivisionByZero);
        let [div, boom, anon, outer, top] = err.stack_trace.frames() else {
            panic!(
                "expected 5 stack frames, got: {:?}",
                err.stack_trace.frames()
            );
        };
        assert_eq!(
            *div,
            StackFrame {
                func: vm.eval_str("/").unwrap(),
            }
        );
        assert_eq!(
            *boom,
            StackFrame {
                func: vm.eval_str("boom").unwrap(),
            }
        );
        assert_matches!(
            anon,
            StackFrame {
                func: Val(ValRepr::BytecodeFunction(_)),
            }
        );
        assert_eq!(
            *outer,
            StackFrame {
                func: vm.eval_str("outer").unwrap(),
            }
        );
        assert_matches!(
            top,
            StackFrame {
                func: Val(ValRepr::BytecodeFunction(_)),
            }
        );
    }

    #[test]
    fn direct_eval_error_captures_called_function_frames() {
        let mut vm = Vm::new();
        vm.eval_str(
            "
            (define (inner) (/ 1 0))
            (define (outer) (inner))
            ",
        )
        .unwrap();
        let outer = vm.eval_str("outer").unwrap();
        let err = vm.call(outer, []).unwrap_err();
        assert_eq!(err.kind, VmErrorKind::DivisionByZero);
        assert_eq!(
            err.stack_trace.frames(),
            &[
                StackFrame {
                    func: vm.eval_str("/").unwrap(),
                },
                StackFrame {
                    func: vm.eval_str("inner").unwrap(),
                },
                StackFrame {
                    func: vm.eval_str("outer").unwrap(),
                },
            ]
        );
    }

    #[test]
    fn quote_returns_unevaluated_symbol() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("'foo"), Ok(Val::symbol(symbol!("foo"))));
        assert_eq!(vm.eval_str("(quote foo)"), Ok(Val::symbol(symbol!("foo"))));
        assert_eq!(vm.eval_str("(= (type-of 1) 'int)"), Ok(Val::TRUE));
    }

    #[test]
    fn quote_returns_unevaluated_list() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("'()"), Ok(Val::NIL));
        let list = vm.eval_str("'(+ 1 2)").unwrap();
        assert_eq!(list.formatted(vm.heap()).to_string(), "(+ 1 2)");
        assert_eq!(vm.eval_str("(car '(a b c))"), Ok(Val::symbol(symbol!("a"))));
        assert_eq!(vm.eval_str("(= '(1 2 3) (list 1 2 3))"), Ok(Val::TRUE));
    }

    #[test]
    fn nested_quote_returns_quote_form() {
        let mut vm = Vm::new();
        let nested = vm.eval_str("''x").unwrap();
        assert_eq!(nested.formatted(vm.heap()).to_string(), "(quote x)");
        let inner = vm.eval_str("'(a 'b)").unwrap();
        assert_eq!(inner.formatted(vm.heap()).to_string(), "(a (quote b))");
    }

    #[test]
    fn set_updates_existing_module_binding_and_returns_nil() {
        let mut vm = Vm::new();
        vm.eval_str("(define x 1)").unwrap();
        assert_eq!(vm.eval_str("(set! x 2)"), Ok(Val::UNDEFINED));
        assert_eq!(vm.eval_str("x"), Ok(Val::int(2)));
    }

    #[test]
    fn set_on_undefined_symbol_returns_symbol_not_found() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(set! missing 1)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleSource::USER,
                name: symbol!("missing"),
            }
        );
    }

    #[test]
    fn set_on_uninitialized_define_returns_symbol_not_found() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(set! x 1) (define x 2)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleSource::USER,
                name: symbol!("x"),
            }
        );
    }

    #[test]
    fn set_on_global_builtin_returns_symbol_not_found_without_mutating_global() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(set! + 1)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleSource::USER,
                name: symbol!("+"),
            }
        );
        assert_eq!(vm.eval_str("(+ 1 2)"), Ok(Val::int(3)));
    }

    #[test]
    fn set_inside_function_mutates_defining_module_not_caller_module() {
        let mut vm = Vm::new();
        let mod_a = ModuleSource::internal(symbol!("mod_a"));
        vm.eval_str_in(&mod_a, "(define x 1)").unwrap();
        let set_x = vm.eval_str_in(&mod_a, "(lambda (v) (set! x v))").unwrap();
        let set_x_sym = vm.heap_mut().symbols.intern("set-x");
        vm.heap
            .modules
            .get_or_create(&ModuleSource::USER)
            .1
            .insert(set_x_sym, set_x);

        assert_eq!(
            vm.eval_str("(define x 100) (set-x 42) x"),
            Ok(Val::int(100))
        );
        assert_eq!(
            vm.heap()
                .modules
                .get_by_source(&mod_a)
                .unwrap()
                .get(symbol!("x")),
            Some(Val::int(42))
        );
    }

    #[test]
    fn set_updates_local_parameter() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (x) (set! x 10) x) 1)"),
            Ok(Val::int(10))
        );
    }

    #[test]
    fn set_in_while_loop_mutates_local_without_corrupting_stack() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (let ((i 0) (sum 0))
                  (while (< i 5)
                    (set! i (+ i 1))
                    (set! sum (+ sum i)))
                  sum)
                "
            ),
            Ok(Val::int(15))
        );
    }

    #[test]
    fn set_on_local_in_tail_position_returns_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("((lambda (x) (set! x 42)) 1)"), Ok(Val::NIL));
    }

    #[test]
    fn set_on_open_upvalue_mutates_enclosing_local() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (x) ((lambda () (set! x 99))) x) 1)"),
            Ok(Val::int(99))
        );
    }

    #[test]
    fn set_on_closed_upvalue_persists_across_closure_calls() {
        let mut vm = Vm::new();
        let res = vm
            .eval_str(
                "
                (define (make-counter start)
                  (let ((n start))
                    (lambda ()
                      (set! n (+ n 1))
                      n)))
                (define c (make-counter 10))
                (list (c) (c) (c))
                ",
            )
            .unwrap();
        assert_eq!(res.formatted(vm.heap()).to_string(), "(11 12 13)");
    }

    #[test]
    fn set_on_shared_upvalue_is_visible_to_sibling_closures() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (define (make-cell init)
                  (let ((val init))
                    (list (lambda () val)
                          (lambda (v) (set! val v)))))
                (define cell (make-cell 1))
                (define get (car cell))
                (define put (car (cdr cell)))
                (put 42)
                (get)
                "
            ),
            Ok(Val::int(42))
        );
    }

    #[test]
    fn returning_inner_frame_closes_only_inner_upvalues() {
        let mut vm = Vm::new();
        let res = vm
            .eval_str(
                "
                (define (make-inner y)
                  (let ((get-y (lambda () y)))
                    (set! y (+ y 1))
                    get-y))
                (define (churn a b c d) (+ a b c d))
                (define (outer x)
                  (let ((get-x (lambda () x))
                        (get-y (make-inner 10)))
                    (churn 1 2 3 4)
                    (set! x 20)
                    (let ((inc-x (lambda () (set! x (+ x 1)))))
                      (inc-x)
                      (list x (get-x) (get-y)))))
                (outer 5)
                ",
            )
            .unwrap();
        assert_eq!(res.formatted(vm.heap()).to_string(), "(21 21 11)");
    }

    #[test]
    fn when_with_truthy_pred_evaluates_body_in_order_and_returns_last() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (define log '())
                (define res
                  (when #true
                    (set! log (cons 1 log))
                    (set! log (cons 2 log))
                    42))
                (list res log)
                "
            )
            .unwrap()
            .formatted(vm.heap())
            .to_string(),
            "(42 (2 1))"
        );
        assert_eq!(vm.eval_str("(when 0 1)"), Ok(Val::int(1)));
        assert_eq!(vm.eval_str("(when '() 1)"), Ok(Val::int(1)));
    }

    #[test]
    fn when_with_false_pred_skips_body_and_returns_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(when #false (1))"), Ok(Val::NIL));
        assert_eq!(
            vm.eval_str(
                "
                (define x 1)
                (define res (when #false (set! x 2) 99))
                (list res x)
                "
            )
            .unwrap()
            .formatted(vm.heap())
            .to_string(),
            "(nil 1)"
        );
    }

    #[test]
    fn when_with_empty_body_evaluates_pred_and_returns_nil() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (define ran #false)
                (define res (when (begin (set! ran #true) #true)))
                (list res ran)
                "
            )
            .unwrap()
            .formatted(vm.heap())
            .to_string(),
            "(nil #true)"
        );
    }

    #[test]
    fn when_in_non_tail_position_preserves_result() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(+ (when #true 1 2) 10)"), Ok(Val::int(12)));
        assert_eq!(
            vm.eval_str("(list (when #false 1) (when #true 2))")
                .unwrap()
                .formatted(vm.heap())
                .to_string(),
            "(nil 2)"
        );
    }

    #[test]
    fn global_bound_to_undefined_can_be_looked_up() {
        let mut vm = Vm::new();
        vm.heap
            .modules
            .get_or_create(&ModuleSource::USER)
            .1
            .insert(symbol!("x"), Val::UNDEFINED);
        assert_eq!(vm.eval_str("x"), Ok(Val::UNDEFINED));
    }

    #[test]
    fn global_bound_to_undefined_can_be_mutated_with_set() {
        let mut vm = Vm::new();
        vm.heap
            .modules
            .get_or_create(&ModuleSource::USER)
            .1
            .insert(symbol!("x"), Val::UNDEFINED);
        assert_eq!(vm.eval_str("(set! x 42) x"), Ok(Val::int(42)));
    }

    #[test]
    fn global_bound_to_undefined_is_visible_in_meta_bindings_and_docstring() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();
        vm.heap
            .modules
            .get_or_create(&ModuleSource::USER)
            .1
            .insert(symbol!("x"), Val::UNDEFINED);
        let bindings = vm.eval_str("(meta.bindings 'user)").unwrap();
        assert_eq!(bindings.formatted(vm.heap()).to_string(), "(x)");
        let doc = vm.eval_str("(meta.docstring 'user 'x)").unwrap();
        assert_eq!(doc.formatted(vm.heap()).to_string(), r#""""#);
    }

    #[test]
    fn out_of_bounds_slot_in_define_set_and_lookup_returns_invalid_bytecode() {
        let mut vm = Vm::new();
        let global_module = vm.heap.modules.global_module();
        let oob = ModuleSlot::new(99);
        let cases = [
            vec![
                Instruction::PushConst(Val::int(1)),
                Instruction::Define(oob),
                Instruction::Return,
            ],
            vec![
                Instruction::PushConst(Val::int(1)),
                Instruction::Set(oob),
                Instruction::Return,
            ],
            vec![
                Instruction::Lookup(vm.heap.modules.user_module(), oob),
                Instruction::Return,
            ],
        ];
        for instructions in cases {
            let func = Val::bytecode_function(
                vm.heap_mut()
                    .bytecode_functions
                    .insert(
                        BytecodeFunctionBuilder {
                            instructions,
                            ..BytecodeFunctionBuilder::new(global_module)
                        }
                        .build(),
                    )
                    .unwrap(),
            );
            assert_vm_err!(vm.call(func, []), VmErrorKind::InvalidBytecode);
        }
    }

    #[test]
    fn default_vm_includes_builtins_while_empty_vm_does_not() {
        let mut default_vm = Vm::default();
        assert_eq!(default_vm.eval_str("(+ 1 2)"), Ok(Val::int(3)));

        let mut empty_vm = Vm::empty();
        assert_vm_err!(
            empty_vm.eval_str("(+ 1 2)"),
            matches VmErrorKind::SymbolNotFound { .. }
        );
    }

    #[test]
    fn define_and_get_manage_inline_and_interned_bindings() {
        let mut vm = Vm::new();
        let custom_mod = ModuleSource::internal(symbol!("custom"));
        let long_name = "a-very-long-binding-name";

        assert_eq!(vm.get(&custom_mod, "x"), None);
        assert_eq!(vm.get(&custom_mod, long_name), None);

        assert_eq!(vm.define(&custom_mod, "x", Val::int(10)), None);
        assert_eq!(vm.define(&custom_mod, long_name, Val::int(20)), None);
        assert_eq!(vm.get(&custom_mod, "x"), Some(Val::int(10)));
        assert_eq!(vm.get(&custom_mod, long_name), Some(Val::int(20)));
        assert_eq!(
            vm.define(&custom_mod, "x", Val::int(99)),
            Some(Val::int(10))
        );
        assert_eq!(
            vm.eval_str_in(&custom_mod, "(+ x a-very-long-binding-name)"),
            Ok(Val::int(119))
        );
    }

    #[test]
    fn register_module_makes_custom_module_importable_and_replaces_existing() {
        let mut vm = Vm::new();
        let source = ModuleSource::internal(symbol!("host"));
        let sym = vm.heap_mut().symbols.intern("version");
        vm.register_module(Module::new(source.clone()).with_values([(sym, Val::int(1))]));

        assert_eq!(vm.eval_str("(import host) host.version"), Ok(Val::int(1)));

        vm.register_module(Module::new(source).with_values([(sym, Val::int(2))]));
        assert_eq!(vm.eval_str("host.version"), Ok(Val::int(2)));
    }

    #[test]
    fn compile_and_compile_in_defer_execution_until_called() {
        let mut vm = Vm::new();
        vm.eval_str("(define counter 0)").unwrap();

        let compiled = vm.compile("(set! counter (+ counter 1)) counter").unwrap();
        assert_eq!(vm.get(&ModuleSource::USER, "counter"), Some(Val::int(0)));
        assert_eq!(vm.call(compiled, []), Ok(Val::int(1)));
        assert_eq!(vm.call(compiled, []), Ok(Val::int(2)));

        let custom_mod = ModuleSource::internal(symbol!("mod"));
        vm.define(&custom_mod, "base", Val::int(40));
        let compiled_in = vm.compile_in(&custom_mod, "(+ base 2)").unwrap();
        assert_eq!(vm.call(compiled_in, []), Ok(Val::int(42)));

        assert_vm_err!(
            vm.compile("(define 123 456)"),
            matches VmErrorKind::ParseError { .. }
        );
    }
}
