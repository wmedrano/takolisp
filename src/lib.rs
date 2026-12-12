use std::collections::HashMap;

use smol_str::SmolStr;

use crate::{
    ast::Ast,
    compiler::{Compiler, CompilerError},
    module::LoadState,
    upvalue::{OpenUpvalues, Upvalue},
    val::{
        IoError, Shared, SharedMut, StackFrame, StackTrace, Symbol, Val, VmError, VmErrorKind,
        function::{BytecodeFunction, ClosureFunction, Instruction},
    },
};
/// Parse text into AST (abstract syntax tree).
pub mod ast;
/// A collection of builtin native functions.
mod builtins;
/// Compile Ast into bytecode.
pub mod compiler;
/// Module identity and global symbol storage.
pub mod module;
/// Parse text into datastructures.
pub mod reader;
/// Tokenize text into stream of Lisp tokens.
mod tokenizer;
/// Datastructures to manage closures.
pub mod upvalue;
/// Defines the value type that can hold an object of any type.
pub mod val;

pub use module::{Module, ModuleId};

impl From<CompilerError> for VmErrorKind {
    fn from(err: CompilerError) -> Self {
        match err {
            CompilerError::ModuleNotFound(id) => VmErrorKind::ModuleNotFound(id),
            CompilerError::ImportNotFound { module, alias } => {
                VmErrorKind::ImportNotFound { module, alias }
            }
            CompilerError::ImportNotAtTopLevel => VmErrorKind::ImportNotAtTopLevel,
            CompilerError::ImportAliasConflict {
                alias,
                existing,
                new,
            } => VmErrorKind::ImportAliasConflict {
                alias,
                existing,
                new,
            },
            CompilerError::NotImplemented(what) => VmErrorKind::NotImplemented(what),
        }
    }
}

fn read_file_to_string(path: &std::path::Path) -> Result<SmolStr, IoError> {
    std::fs::read_to_string(path)
        .map(SmolStr::from)
        .map_err(|err| IoError::ReadFile {
            path: path.to_path_buf(),
            kind: err.kind(),
        })
}

#[derive(Default)]
pub struct Vm {
    modules: HashMap<ModuleId, Module>,
    stack: Vec<Val>,
}

#[derive(Copy, Clone, Debug)]
enum ReturnAddress {
    Stack(usize),
    Discard,
    Exit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FrameKind {
    TopLevel,
    Function(Option<Symbol>),
    ModuleImport,
}

struct LoopError {
    kind: VmErrorKind,
    native_frame: Option<StackFrame>,
}

impl From<VmErrorKind> for LoopError {
    fn from(kind: VmErrorKind) -> Self {
        Self {
            kind,
            native_frame: None,
        }
    }
}

#[derive(Debug)]
struct CallFrame {
    kind: FrameKind,
    return_address: ReturnAddress,
    module_id: ModuleId,
    instructions: Shared<[Instruction]>,
    instruction_idx: usize,
    stack_start: usize,
    upvalues: Shared<[SharedMut<Upvalue>]>,
    open_upvalues: OpenUpvalues,
}

impl Vm {
    pub fn new() -> Vm {
        let mut vm = Vm::default();
        let mut global_module = Module::new(ModuleId::GLOBAL);
        builtins::register(&mut global_module);
        vm.modules.insert(ModuleId::GLOBAL, global_module);
        vm.module_or_init(&ModuleId::USER);
        vm
    }

    pub fn module(&self, id: &ModuleId) -> Option<&Module> {
        self.modules.get(id)
    }

    fn module_or_init(&mut self, id: &ModuleId) -> &mut Module {
        self.modules
            .entry(id.clone())
            .or_insert_with(|| Module::new(id.clone()))
    }

    pub fn eval(&mut self, func: Val, args: impl IntoIterator<Item = Val>) -> Result<Val, VmError> {
        // 1. Set up stack
        self.stack.clear();
        self.stack.extend(std::iter::once(func).chain(args));

        // 2. Set up call frame with synthesized instruction that evaluates function.
        let instructions = [Instruction::Eval(self.stack.len() - 1)].into();
        let mut call_frames = Vec::with_capacity(64);
        call_frames.push(CallFrame {
            kind: FrameKind::TopLevel,
            return_address: ReturnAddress::Exit,
            module_id: ModuleId::USER,
            instructions,
            instruction_idx: 0,
            stack_start: 0,
            upvalues: Shared::default(),
            open_upvalues: OpenUpvalues::default(),
        });

        // 3. Run VM to completion.
        self.run(call_frames)
    }

    pub fn eval_str(&mut self, source: &str) -> Result<Val, VmError> {
        self.eval_str_in(ModuleId::USER, source)
    }

    pub fn eval_str_in(&mut self, module: ModuleId, source: &str) -> Result<Val, VmError> {
        self.eval_source_in(module, SmolStr::from(source), false)
    }

    pub fn load_file(&mut self, path: impl AsRef<std::path::Path>) -> Result<Val, VmError> {
        let path = path.as_ref();
        let module_id = ModuleId::file(path);
        let source = read_file_to_string(path)?;
        self.module_or_init(&module_id)
            .set_load_state(LoadState::Loading);
        let eval_res = self.eval_source_in(module_id.clone(), source, true);
        if eval_res.is_err() {
            self.module_or_init(&module_id)
                .set_load_state(LoadState::Unloaded);
        }
        eval_res
    }

    fn compile_source_in(
        &mut self,
        module_id: ModuleId,
        source: SmolStr,
        as_module: bool,
    ) -> Result<BytecodeFunction, VmErrorKind> {
        self.module_or_init(&module_id);
        let ast = Ast::parse_in(module_id.clone(), &source)
            .map_err(|error| VmErrorKind::ParseError { source, error })?;
        let compiler = Compiler::for_module(module_id, &mut self.modules);
        let bytecode = if as_module {
            compiler.compile_module(&ast)?
        } else {
            compiler.compile(&ast)?
        };
        Ok(bytecode)
    }

    fn push_call_frame<'a>(
        &mut self,
        call_frames: &'a mut Vec<CallFrame>,
        bytecode: &BytecodeFunction,
        upvalues: Shared<[SharedMut<Upvalue>]>,
        kind: FrameKind,
        return_address: ReturnAddress,
        stack_start: usize,
    ) -> &'a mut CallFrame {
        self.stack
            .extend(std::iter::repeat_n(Val::Undefined, bytecode.locals_count()));
        call_frames.push(CallFrame {
            kind,
            return_address,
            module_id: bytecode.module().clone(),
            instructions: bytecode.instructions().clone(),
            instruction_idx: 0,
            stack_start,
            upvalues,
            open_upvalues: OpenUpvalues::default(),
        });
        call_frames.last_mut().expect("just pushed a call frame")
    }

    fn eval_source_in(
        &mut self,
        module_id: ModuleId,
        source: SmolStr,
        as_module: bool,
    ) -> Result<Val, VmError> {
        let bytecode = self.compile_source_in(module_id, source, as_module)?;
        self.stack.clear();
        let mut call_frames = Vec::with_capacity(64);
        self.push_call_frame(
            &mut call_frames,
            &bytecode,
            Shared::default(), // no upvalues
            FrameKind::TopLevel,
            ReturnAddress::Exit,
            0,
        );
        self.run(call_frames)
    }

    fn run(&mut self, mut call_frames: Vec<CallFrame>) -> Result<Val, VmError> {
        let res = self.run_loop(&mut call_frames);
        for call_frame in call_frames.iter_mut() {
            std::mem::take(&mut call_frame.open_upvalues).close(&self.stack);
        }
        match res {
            Ok(val) => Ok(val),
            Err(LoopError {
                mut kind,
                native_frame,
            }) => {
                let mut frames = Vec::new();
                if let Some(frame) = native_frame {
                    frames.push(frame);
                }
                for frame in call_frames.drain(..).rev() {
                    match frame.kind {
                        FrameKind::Function(name) => {
                            frames.push(StackFrame::new(name));
                        }
                        FrameKind::TopLevel => {}
                        FrameKind::ModuleImport => {
                            self.module_or_init(&frame.module_id)
                                .set_load_state(LoadState::Unloaded);
                            if let ModuleId::File(path) = frame.module_id {
                                kind = VmErrorKind::ModuleLoadError {
                                    path,
                                    error: Box::new(kind),
                                };
                            }
                        }
                    }
                }
                Err(VmError::with_stack_trace(kind, StackTrace::new(frames)))
            }
        }
    }

    fn run_loop(&mut self, call_frames: &mut Vec<CallFrame>) -> Result<Val, LoopError> {
        let Some(mut call_frame) = call_frames.last_mut() else {
            return Err(VmErrorKind::StackUnderflow.into());
        };
        loop {
            let instruction = call_frame
                .instructions
                .get(call_frame.instruction_idx)
                .unwrap_or(&Instruction::Return);
            call_frame.instruction_idx += 1;
            match instruction {
                Instruction::PushConst(val) => self.stack.push(val.clone()),
                Instruction::Define(sym) => {
                    let val =
                        std::mem::take(self.stack.last_mut().ok_or(VmErrorKind::StackUnderflow)?);
                    self.modules
                        .get_mut(&call_frame.module_id)
                        .ok_or_else(|| VmErrorKind::ModuleNotFound(call_frame.module_id.clone()))?
                        .insert(sym.clone(), val);
                }
                Instruction::SetLocal(idx) => {
                    let val = self.stack.pop().ok_or(VmErrorKind::StackUnderflow)?;
                    let absolute_idx = idx + call_frame.stack_start;
                    *self
                        .stack
                        .get_mut(absolute_idx)
                        .ok_or(VmErrorKind::StackUnderflow)? = val;
                }
                Instruction::Lookup(module, sym) => {
                    let mod_ref = self
                        .modules
                        .get(module)
                        .ok_or_else(|| VmErrorKind::ModuleNotFound(module.clone()))?;
                    let val = mod_ref
                        .get(sym)
                        .filter(|v| !matches!(v, Val::Undefined))
                        .ok_or_else(|| VmErrorKind::SymbolNotFound {
                            module: module.clone(),
                            name: sym.clone(),
                        })?
                        .clone();
                    self.stack.push(val);
                }
                Instruction::LookupLocal(idx) => {
                    let absolute_idx = idx + call_frame.stack_start;
                    let val = self
                        .stack
                        .get(absolute_idx)
                        .ok_or(VmErrorKind::StackUnderflow)?;
                    self.stack.push(val.clone());
                }
                Instruction::LookupUpvalue(idx) => {
                    let upvalue = &*call_frame
                        .upvalues
                        .get(*idx)
                        .ok_or(VmErrorKind::StackUnderflow)?
                        .borrow();
                    let val = match upvalue {
                        Upvalue::Open(idx) => self
                            .stack
                            .get(*idx)
                            .ok_or(VmErrorKind::StackUnderflow)?
                            .clone(),
                        Upvalue::Closed(val) => val.clone(),
                    };
                    self.stack.push(val);
                }
                Instruction::Eval(n) => {
                    let n = *n;
                    call_frame = self.execute_eval(n, call_frames)?;
                }
                Instruction::Pop(n) => {
                    let new_len = self.stack.len().saturating_sub(*n);
                    self.stack.truncate(new_len);
                }
                Instruction::Jump(n) => call_frame.instruction_idx += *n,
                Instruction::JumpIfNot(n) => {
                    let val = self.stack.pop().ok_or(VmErrorKind::StackUnderflow)?;
                    if val.is_falsey() {
                        call_frame.instruction_idx += *n;
                    }
                }
                Instruction::JumpIfFalseOrPop(n) => {
                    let val = self.stack.last().ok_or(VmErrorKind::StackUnderflow)?;
                    if val.is_falsey() {
                        call_frame.instruction_idx += *n;
                    } else {
                        self.stack.pop();
                    }
                }
                Instruction::JumpIfTrueOrPop(n) => {
                    let val = self.stack.last().ok_or(VmErrorKind::StackUnderflow)?;
                    if !val.is_falsey() {
                        call_frame.instruction_idx += *n;
                    } else {
                        self.stack.pop();
                    }
                }
                Instruction::MakeClosure(bytecode_function) => {
                    let closure = ClosureFunction::new(
                        bytecode_function.clone(),
                        call_frame,
                        self.stack.len(),
                    )?;
                    self.stack.push(Val::ClosureFunction(Shared::new(closure)));
                }
                Instruction::MarkLoaded(module) => {
                    self.modules
                        .get_mut(module)
                        .ok_or_else(|| VmErrorKind::ModuleNotFound(module.clone()))?
                        .set_load_state(LoadState::Loaded);
                }
                Instruction::EnsureLoaded(module_id) => {
                    let module_id = module_id.clone();
                    let ModuleId::File(ref path) = module_id else {
                        continue;
                    };
                    if let Some(m) = self.module(&module_id) {
                        match m.load_state() {
                            LoadState::Loaded => continue,
                            LoadState::Loading => {
                                return Err(VmErrorKind::ModuleLoadError {
                                    path: path.clone(),
                                    error: Box::new(VmErrorKind::CircularImport(path.clone())),
                                }
                                .into());
                            }
                            LoadState::Unloaded => {}
                        }
                    }
                    let bytecode = read_file_to_string(path)
                        .map_err(VmErrorKind::from)
                        .and_then(|source| self.compile_source_in(module_id.clone(), source, true))
                        .map_err(|err| VmErrorKind::ModuleLoadError {
                            path: path.clone(),
                            error: Box::new(err),
                        })?;
                    self.module_or_init(&module_id)
                        .set_load_state(LoadState::Loading);
                    let stack_start = self.stack.len();
                    call_frame = self.push_call_frame(
                        call_frames,
                        &bytecode,
                        Shared::default(), // no upvalues
                        FrameKind::ModuleImport,
                        ReturnAddress::Discard,
                        stack_start,
                    );
                }
                Instruction::Return => {
                    let returning_frame = call_frames.pop().ok_or(VmErrorKind::StackUnderflow)?;
                    returning_frame.open_upvalues.close(&self.stack);
                    let return_val = self.stack.pop().ok_or(VmErrorKind::StackUnderflow)?;
                    match returning_frame.return_address {
                        ReturnAddress::Stack(idx) => self.stack[idx] = return_val,
                        ReturnAddress::Discard => {}
                        ReturnAddress::Exit => return Ok(return_val),
                    }
                    self.stack.truncate(returning_frame.stack_start);
                    call_frame = call_frames.last_mut().ok_or(VmErrorKind::StackUnderflow)?;
                }
            }
        }
    }

    fn execute_eval<'a>(
        &mut self,
        n: usize,
        call_frames: &'a mut Vec<CallFrame>,
    ) -> Result<&'a mut CallFrame, LoopError> {
        let stack_start = self
            .stack
            .len()
            .checked_sub(n)
            .ok_or(VmErrorKind::StackUnderflow)?;
        let func_idx = stack_start
            .checked_sub(1)
            .ok_or(VmErrorKind::StackUnderflow)?;
        let func_val = &self.stack[func_idx];
        match func_val {
            Val::NativeFunction(native_function) => {
                let native_function = *native_function;
                let args = &self.stack[stack_start..];
                let ret = native_function.eval(args).map_err(|kind| LoopError {
                    kind,
                    native_frame: Some(native_function.stack_frame()),
                })?;
                self.stack[func_idx] = ret;
                self.stack.truncate(stack_start);
                call_frames
                    .last_mut()
                    .ok_or_else(|| VmErrorKind::StackUnderflow.into())
            }
            Val::BytecodeFunction(bytecode_function) => {
                bytecode_function.validate_arity(func_val, n)?;
                let bytecode_function = bytecode_function.clone();
                let name = bytecode_function.name().cloned();
                Ok(self.push_call_frame(
                    call_frames,
                    &bytecode_function,
                    Shared::default(), // no upvalues
                    FrameKind::Function(name),
                    ReturnAddress::Stack(func_idx),
                    stack_start,
                ))
            }
            Val::ClosureFunction(closure_function) => {
                closure_function.bytecode.validate_arity(func_val, n)?;
                let bytecode_function = closure_function.bytecode.clone();
                let name = bytecode_function.name().cloned();
                Ok(self.push_call_frame(
                    call_frames,
                    &bytecode_function,
                    closure_function.upvalues.clone(),
                    FrameKind::Function(name),
                    ReturnAddress::Stack(func_idx),
                    stack_start,
                ))
            }
            other => Err(VmErrorKind::NotCallable(other.clone()).into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::val::{Symbol, function::BytecodeFunctionBuilder};

    #[test]
    fn function_is_called() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(+ 1 2 (+ 3 4))"), Ok(Val::Int(10)));
    }

    #[test]
    fn begin_evaluates_expressions_in_order_and_returns_last() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(begin)"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("(begin 42)"), Ok(Val::Int(42)));
        assert_eq!(vm.eval_str("(begin 1 2 3)"), Ok(Val::Int(3)));
        assert_eq!(
            vm.eval_str("(begin (define x 10) (+ x 5))"),
            Ok(Val::Int(15))
        );
        assert_eq!(vm.eval_str("(+ (begin 1 2) (begin 3 4))"), Ok(Val::Int(6)));
        assert_eq!(vm.eval_str("(if #true (begin) 2)"), Ok(Val::Nil));
    }

    #[test]
    fn and_short_circuits_and_returns_value() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(and)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(and #false)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(and 42)"), Ok(Val::Int(42)));
        assert_eq!(vm.eval_str("(and 1 2 3)"), Ok(Val::Int(3)));
        assert_eq!(
            vm.eval_str(r#"(and 0 "")"#),
            Ok(Val::String(Shared::default()))
        );
        assert_eq!(vm.eval_str("(and #false (1))"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(and 1 #false (1))"), Ok(Val::Bool(false)));
        assert_eq!(
            vm.eval_str("(if #true (and #false (if #true 1 2)) 99)"),
            Ok(Val::Bool(false))
        );
        assert_eq!(
            vm.eval_str("(if #true (and #true (if #false 1 2)) 99)"),
            Ok(Val::Int(2))
        );
        assert_eq!(vm.eval_str("(+ (and #true 1 2) 10)"), Ok(Val::Int(12)));
        assert_eq!(
            vm.eval_str("(not (and #true #false (1)))"),
            Ok(Val::Bool(true))
        );
        assert_eq!(vm.eval_str("(and #true (define x 5) x)"), Ok(Val::Int(5)));
        assert_eq!(
            vm.eval_str("(and #false (define y 5)) y")
                .unwrap_err()
                .kind(),
            &VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: Symbol::from("y"),
            }
        );
    }

    #[test]
    fn or_short_circuits_and_returns_value() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(or)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(or #false)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(or 42)"), Ok(Val::Int(42)));
        assert_eq!(vm.eval_str("(or #false #false)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(or 0 1)"), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str("(or 42 (1))"), Ok(Val::Int(42)));
        assert_eq!(vm.eval_str("(or #false 42 (1))"), Ok(Val::Int(42)));
        assert_eq!(
            vm.eval_str("(if #true (or 42 (if #true 1 2)) 99)"),
            Ok(Val::Int(42))
        );
        assert_eq!(
            vm.eval_str("(if #true (or #false (if #false 1 2)) 99)"),
            Ok(Val::Int(2))
        );
        assert_eq!(vm.eval_str("(+ (or #false 5 (1)) 10)"), Ok(Val::Int(15)));
        assert_eq!(vm.eval_str("(or #false (define x 5) (1))"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("x"), Ok(Val::Int(5)));
        assert_eq!(
            vm.eval_str("(or #true (define y 5)) y").unwrap_err().kind(),
            &VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: Symbol::from("y"),
            }
        );
    }

    #[test]
    fn if_returns_correct_branch() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(if #true (if #false 1 2) 3)"), Ok(Val::Int(2)));
    }

    #[test]
    fn lambda_is_called() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (a) (+ 1 2 a) (+ 1 2 3 4 a)) 10)"),
            Ok(Val::Int(20))
        );
    }

    #[test]
    fn evaluating_native_function_directly_returns_result() {
        let mut vm = Vm::new();
        let result = vm.eval(
            Val::NativeFunction(&builtins::PLUS_FN),
            [Val::Int(2), Val::Int(3), Val::Int(4)],
        );
        assert_eq!(result, Ok(Val::Int(9)));
    }

    #[test]
    fn evaluating_bytecode_function_directly_binds_args_and_returns_result() {
        let mut vm = Vm::new();
        let func = vm.eval_str("(lambda (a b) (+ a b))").unwrap();
        assert_eq!(vm.eval(func, [Val::Int(5), Val::Int(7)]), Ok(Val::Int(12)));
    }

    #[test]
    fn bytecode_function_checks_arity_on_eval() {
        let mut vm = Vm::new();
        let zero_arg_fn = vm.eval_str("(lambda () 1)").unwrap();
        assert_eq!(
            vm.eval_str("((lambda () 1) 2)").unwrap_err().kind(),
            &VmErrorKind::ArityMismatch {
                func: zero_arg_fn,
                expected: 0,
                actual: 1,
            }
        );
        let two_arg_fn = vm.eval_str("(lambda (a b) a)").unwrap();
        assert_eq!(
            vm.eval_str("((lambda (a b) a) 1)").unwrap_err().kind(),
            &VmErrorKind::ArityMismatch {
                func: two_arg_fn,
                expected: 2,
                actual: 1,
            }
        );
        let add_lambda = vm.eval_str("(lambda (a b) (+ a b))").unwrap();
        assert_eq!(
            vm.eval_str("((lambda (a b) (+ a b)) 1 2 3)")
                .unwrap_err()
                .kind(),
            &VmErrorKind::ArityMismatch {
                func: add_lambda,
                expected: 2,
                actual: 3,
            }
        );

        vm.eval_str("(define (add a b) (+ a b))").unwrap();
        let add_fn = vm.eval_str("add").unwrap();
        assert_eq!(
            vm.eval_str("(add 1)").unwrap_err().kind(),
            &VmErrorKind::ArityMismatch {
                func: add_fn,
                expected: 2,
                actual: 1,
            }
        );
        assert_eq!(vm.eval_str("(add 1 2)"), Ok(Val::Int(3)));

        let func = vm.eval_str("(lambda (x) x)").unwrap();
        assert_eq!(
            vm.eval(func.clone(), []).unwrap_err().kind(),
            &VmErrorKind::ArityMismatch {
                func: func.clone(),
                expected: 1,
                actual: 0,
            }
        );
        assert_eq!(
            vm.eval(func.clone(), [Val::Int(1), Val::Int(2)])
                .unwrap_err()
                .kind(),
            &VmErrorKind::ArityMismatch {
                func: func.clone(),
                expected: 1,
                actual: 2,
            }
        );
        assert_eq!(vm.eval(func, [Val::Int(42)]), Ok(Val::Int(42)));
    }

    #[test]
    fn eval_with_insufficient_stack_returns_stack_underflow() {
        let mut vm = Vm::new();
        let func = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                instructions: vec![Instruction::Eval(1), Instruction::Return],
                ..Default::default()
            }
            .build()
            .into(),
        );
        assert_eq!(
            vm.eval(func, []).unwrap_err().kind(),
            &VmErrorKind::StackUnderflow
        );
    }

    #[test]
    fn evaluating_non_callable_value_returns_not_callable_error() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval(Val::Int(42), []).unwrap_err().kind(),
            &VmErrorKind::NotCallable(Val::Int(42))
        );
        assert_eq!(
            vm.eval_str("(1 2)").unwrap_err().kind(),
            &VmErrorKind::NotCallable(Val::Int(1))
        );
    }

    #[test]
    fn if_without_else_returns_nil_when_predicate_is_false() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(if #false 1)"), Ok(Val::Nil));
    }

    #[test]
    fn if_treats_non_false_values_as_truthy() {
        let mut vm = Vm::new();
        for pred in ["#true", "0", "\"\"", "(if #false 1)"] {
            assert_eq!(
                vm.eval_str(&format!("(if {pred} 1 2)")),
                Ok(Val::Int(1)),
                "predicate {pred} should be truthy"
            );
        }
    }

    #[test]
    fn if_skips_evaluating_untaken_branch() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(if #true 1 (1))"), Ok(Val::Int(1)));
        assert_eq!(vm.eval_str("(if #false (1) 2)"), Ok(Val::Int(2)));
    }

    #[test]
    fn lambda_with_multiple_parameters_binds_positional_arguments() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (a b c) (+ a b)) 10 20 30)"),
            Ok(Val::Int(30))
        );
    }

    #[test]
    fn lambda_with_duplicate_parameter_uses_last_argument() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("((lambda (a a) a) 1 2)"), Ok(Val::Int(2)));
    }

    #[test]
    fn nested_calls_preserve_caller_locals() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (x) (+ x ((lambda (y) (+ y 1)) 10) x)) 5)"),
            Ok(Val::Int(21))
        );
    }

    #[test]
    fn closure_invoked_within_enclosing_frame_reads_open_upvalues() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (x) ((lambda (y) (+ x y)) 10)) 5)"),
            Ok(Val::Int(15))
        );
        assert_eq!(
            vm.eval_str("((lambda (x y z) ((lambda () (+ z x z)))) 1 2 3)"),
            Ok(Val::Int(7))
        );
        assert_eq!(
            vm.eval_str("(let ((x 10)) ((lambda (y) (+ x y)) 5))"),
            Ok(Val::Int(15))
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
            Ok(Val::Int(131))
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
            Ok(Val::Int(42))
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
            Ok(Val::Int(321))
        );
        assert_eq!(
            vm.eval_str(
                "
                (define deep (lambda (a) (lambda () (lambda () (lambda () a)))))
                ((((deep 99))))
                "
            ),
            Ok(Val::Int(99))
        );
        assert_eq!(
            vm.eval_str(
                "
                (define f (lambda (a) (lambda (b) (+ a ((lambda (c) (+ a b c)) 1)))))
                ((f 10) 5)
                "
            ),
            Ok(Val::Int(26))
        );
    }

    #[test]
    fn sibling_closures_sharing_mutable_capture_observe_mutations() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (define (make-counter start)
                  (let ((state (vec start)))
                    (list
                      (lambda ()
                        (vec-set! state 0 (+ (nth state 0) 1))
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
                "
            ),
            Ok(Val::list([Val::Int(2), Val::Int(11)]))
        );
    }

    #[test]
    fn closure_lexical_shadowing_resolves_innermost_binding() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("((lambda (x) ((lambda (x) (+ x 1)) 10)) 5)"),
            Ok(Val::Int(11))
        );
        assert_eq!(
            vm.eval_str("((((lambda (x) (lambda (x) (lambda () x))) 1) 2))"),
            Ok(Val::Int(2))
        );
        assert_eq!(
            vm.eval_str("(((lambda (x) (let ((y x) (x 20)) (lambda () (+ x y)))) 5))"),
            Ok(Val::Int(25))
        );
        assert_eq!(
            vm.eval_str("(((lambda (x) (let ((x 20) (y x)) (lambda () (+ x y)))) 5))"),
            Ok(Val::Int(40))
        );
        assert_eq!(
            vm.eval_str("(define x 100) (((lambda (x) (lambda () x)) 7))"),
            Ok(Val::Int(7))
        );
        assert_eq!(
            vm.eval_str("(((lambda (x x) (lambda () x)) 1 2))"),
            Ok(Val::Int(2))
        );
    }

    #[test]
    fn closure_called_via_vm_eval_executes_and_validates_arity() {
        let mut vm = Vm::new();
        let add5 = vm
            .eval_str("((lambda (x) (lambda (y) (+ x y))) 5)")
            .unwrap();

        assert_eq!(vm.eval(add5.clone(), [Val::Int(7)]), Ok(Val::Int(12)));
        assert_eq!(
            vm.eval(add5.clone(), []).unwrap_err().kind(),
            &VmErrorKind::ArityMismatch {
                func: add5,
                expected: 1,
                actual: 0,
            }
        );
    }

    #[test]
    fn escaping_closure_preserves_upvalues_after_enclosing_frame_errors() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (define saved (begin))
                ((lambda (x)
                   (define saved (lambda () x))
                   (/ 1 0))
                 42)
                "
            )
            .unwrap_err()
            .kind(),
            &VmErrorKind::DivisionByZero
        );
        assert_eq!(vm.eval_str("(saved)"), Ok(Val::Int(42)));
    }

    #[test]
    fn invalid_make_closure_and_lookup_upvalue_return_stack_underflow() {
        use crate::upvalue::UpvalueSource;

        let mut vm = Vm::new();

        // Out-of-bounds local capture in MakeClosure
        let bad_local_inner = Shared::new(
            BytecodeFunctionBuilder {
                captures: vec![UpvalueSource::Local(10)].into(),
                instructions: vec![Instruction::LookupUpvalue(0), Instruction::Return],
                ..Default::default()
            }
            .build(),
        );
        let bad_local_outer = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                instructions: vec![
                    Instruction::MakeClosure(bad_local_inner),
                    Instruction::Return,
                ],
                ..Default::default()
            }
            .build()
            .into(),
        );
        assert_eq!(
            vm.eval(bad_local_outer, []).unwrap_err().kind(),
            &VmErrorKind::StackUnderflow
        );

        // Out-of-bounds parent capture in MakeClosure
        let bad_capture_inner = Shared::new(
            BytecodeFunctionBuilder {
                captures: vec![UpvalueSource::Capture(0)].into(),
                instructions: vec![Instruction::LookupUpvalue(0), Instruction::Return],
                ..Default::default()
            }
            .build(),
        );
        let bad_capture_outer = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                instructions: vec![
                    Instruction::MakeClosure(bad_capture_inner),
                    Instruction::Return,
                ],
                ..Default::default()
            }
            .build()
            .into(),
        );
        assert_eq!(
            vm.eval(bad_capture_outer, []).unwrap_err().kind(),
            &VmErrorKind::StackUnderflow
        );

        // Out-of-bounds LookupUpvalue
        let bad_lookup = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                instructions: vec![Instruction::LookupUpvalue(0), Instruction::Return],
                ..Default::default()
            }
            .build()
            .into(),
        );
        assert_eq!(
            vm.eval(bad_lookup, []).unwrap_err().kind(),
            &VmErrorKind::StackUnderflow
        );

        // Popping below an open upvalue before Return closes safely without panicking
        let inner = Shared::new(
            BytecodeFunctionBuilder {
                captures: vec![UpvalueSource::Local(0)].into(),
                instructions: vec![Instruction::LookupUpvalue(0), Instruction::Return],
                ..Default::default()
            }
            .build(),
        );
        let pop_below_upvalue = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                parameters: vec!["x".into()],
                instructions: vec![
                    Instruction::MakeClosure(inner),
                    Instruction::Pop(10),
                    Instruction::Return,
                ],
                ..Default::default()
            }
            .build()
            .into(),
        );
        assert_eq!(
            vm.eval(pop_below_upvalue, [Val::Int(1)])
                .unwrap_err()
                .kind(),
            &VmErrorKind::StackUnderflow
        );
    }

    #[test]
    fn let_binds_locals_at_top_level_and_in_lambdas() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(let ((x 1)) x)"), Ok(Val::Int(1)));
        assert_eq!(
            vm.eval_str("(let ((x 1) (y (+ x 2))) (+ x y))"),
            Ok(Val::Int(4))
        );
        assert_eq!(
            vm.eval_str("(+ 1 (let ((x 2)) x) (let ((y 3)) y))"),
            Ok(Val::Int(6))
        );
        assert_eq!(vm.eval_str("(let () 42)"), Ok(Val::Int(42)));
        assert_eq!(vm.eval_str("(let ((x 1)))"), Ok(Val::Nil));
        assert_eq!(
            vm.eval_str("(let ((x 10)) (+ x 1) (+ x 2))"),
            Ok(Val::Int(12))
        );
        assert_eq!(
            vm.eval_str("((lambda (a) (let ((b (+ a 1))) (+ a b))) 10)"),
            Ok(Val::Int(21))
        );
        assert_eq!(
            vm.eval_str("((lambda (x) (+ (let ((x (+ x 10))) (let ((x (+ x 1))) x)) x)) 5)"),
            Ok(Val::Int(21))
        );
    }

    #[test]
    fn sequential_evaluations_isolate_vm_stack() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(+ 1 2)"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str("(+ 4 5)"), Ok(Val::Int(9)));
    }

    #[test]
    fn define_sets_global_and_returns_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(define x 42)"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("x"), Ok(Val::Int(42)));
    }

    #[test]
    fn define_followed_by_expression_uses_defined_value() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(define x 10) (+ x 5)"), Ok(Val::Int(15)));
    }

    #[test]
    fn define_function_shorthand_binds_callable_lambda() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(define (add-and-inc a b) (+ a b) (+ a b 1)) (add-and-inc 3 4)"),
            Ok(Val::Int(8))
        );
        assert_eq!(vm.eval_str("(define (noop)) (noop)"), Ok(Val::Nil));

        let Val::BytecodeFunction(named_fn) = vm.eval_str("add-and-inc").unwrap() else {
            panic!("expected bytecode function");
        };
        assert_eq!(named_fn.name(), Some(&Symbol::from("add-and-inc")));

        let Val::BytecodeFunction(anon_fn) = vm.eval_str("(lambda () 1)").unwrap() else {
            panic!("expected bytecode function");
        };
        assert_eq!(anon_fn.name(), None);
    }

    #[test]
    fn eval_str_defaults_to_user_internal_module() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(define x 42)"), Ok(Val::Nil));
        let user_module = vm.module(&ModuleId::internal("user")).unwrap();
        assert_eq!(user_module.get(&Symbol::from("x")), Some(&Val::Int(42)));
    }

    #[test]
    fn eval_str_in_isolates_definitions_per_module() {
        let mut vm = Vm::new();
        let mod_a = ModuleId::internal("mod_a");
        let mod_b = ModuleId::file("examples/mod_b.tl");

        assert_eq!(vm.eval_str_in(mod_a.clone(), "(define x 10)"), Ok(Val::Nil));
        assert_eq!(vm.eval_str_in(mod_b.clone(), "(define x 20)"), Ok(Val::Nil));

        assert_eq!(vm.eval_str_in(mod_a.clone(), "(+ x 1)"), Ok(Val::Int(11)));
        assert_eq!(vm.eval_str_in(mod_b.clone(), "(+ x 1)"), Ok(Val::Int(21)));
        assert_eq!(
            vm.module(&ModuleId::internal("user"))
                .unwrap()
                .get(&Symbol::from("x")),
            None
        );
    }

    #[test]
    fn bytecode_function_records_originating_module() {
        let mut vm = Vm::new();
        let Val::BytecodeFunction(user_fn) = vm.eval_str("(lambda (x) x)").unwrap() else {
            panic!("expected bytecode function");
        };
        assert_eq!(user_fn.module(), &ModuleId::internal("user"));

        let custom_mod = ModuleId::file("lib/math.tl");
        let Val::BytecodeFunction(custom_fn) = vm
            .eval_str_in(custom_mod.clone(), "(lambda (x) x)")
            .unwrap()
        else {
            panic!("expected bytecode function");
        };
        assert_eq!(custom_fn.module(), &custom_mod);
    }

    #[test]
    fn bytecode_function_defines_and_looks_up_in_its_own_module() {
        let mut vm = Vm::new();
        let math_mod = ModuleId::internal("math");

        vm.eval_str_in(math_mod.clone(), "(define base 100)")
            .unwrap();
        let setter_and_adder = vm
            .eval_str_in(
                math_mod.clone(),
                "(lambda (v) (define saved (+ base v)) saved)",
            )
            .unwrap();

        assert_eq!(
            vm.eval(setter_and_adder.clone(), [Val::Int(23)]),
            Ok(Val::Int(123))
        );
        assert_eq!(
            vm.module(&math_mod).unwrap().get(&Symbol::from("saved")),
            Some(&Val::Int(123))
        );
        assert_eq!(
            vm.module(&ModuleId::internal("user"))
                .unwrap()
                .get(&Symbol::from("saved")),
            None
        );

        // Also verify calling from another module preserves both modules' scopes.
        vm.module_or_init(&ModuleId::internal("user"))
            .insert("run-math", setter_and_adder);
        assert_eq!(
            vm.eval_str("(define base 1) (define after (run-math 5)) (+ base after)"),
            Ok(Val::Int(106))
        );
        assert_eq!(
            vm.module(&math_mod).unwrap().get(&Symbol::from("saved")),
            Some(&Val::Int(105))
        );
        assert_eq!(
            vm.module(&ModuleId::internal("user"))
                .unwrap()
                .get(&Symbol::from("after")),
            Some(&Val::Int(105))
        );
    }

    #[test]
    fn lookup_falls_back_to_global_module_and_allows_module_shadowing() {
        let mut vm = Vm::new();
        assert!(matches!(
            vm.module(&ModuleId::GLOBAL)
                .unwrap()
                .get(&Symbol::from("+")),
            Some(Val::NativeFunction(_))
        ));
        assert_eq!(
            vm.module(&ModuleId::internal("user"))
                .unwrap()
                .get(&Symbol::from("+")),
            None
        );

        vm.eval_str_in(ModuleId::GLOBAL, "(define shared 7)")
            .unwrap();
        assert_eq!(vm.eval_str("(+ shared 3)"), Ok(Val::Int(10)));

        let custom_mod = ModuleId::internal("custom");
        assert_eq!(
            vm.eval_str_in(custom_mod.clone(), "(define shared 100) (+ shared 3)"),
            Ok(Val::Int(103))
        );
        assert_eq!(vm.eval_str("shared"), Ok(Val::Int(7)));
    }

    #[test]
    fn define_in_missing_module_returns_module_not_found_error() {
        let mut vm = Vm::new();
        let missing_mod = ModuleId::internal("missing");
        let func = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                module: missing_mod.clone(),
                instructions: vec![
                    Instruction::PushConst(Val::Int(42)),
                    Instruction::Define(crate::val::Symbol::from("x")),
                    Instruction::PushConst(Val::Nil),
                    Instruction::Return,
                ],
                ..Default::default()
            }
            .build()
            .into(),
        );

        assert_eq!(
            vm.eval(func, []).unwrap_err().kind(),
            &VmErrorKind::ModuleNotFound(missing_mod)
        );
    }

    #[test]
    fn import_allows_qualified_lookup_across_modules() {
        let mut vm = Vm::new();
        let math_mod = ModuleId::file("lib/math.tl");
        assert_eq!(
            vm.eval_str_in(math_mod.clone(), "(define inc (lambda (x) (+ x 1)))"),
            Ok(Val::Nil)
        );
        vm.modules
            .get_mut(&math_mod)
            .unwrap()
            .set_load_state(LoadState::Loaded);

        assert_eq!(
            vm.eval_str(r#"(import "lib/math.tl" as m) (m.inc 41)"#),
            Ok(Val::Int(42))
        );
    }

    fn vm_with_loaded_modules(paths: &[&str]) -> Vm {
        let mut vm = Vm::new();
        for path in paths {
            let id = ModuleId::file(*path);
            vm.eval_str_in(id.clone(), "(define inc (lambda (x) (+ x 1)))")
                .unwrap();
            vm.modules
                .get_mut(&id)
                .unwrap()
                .set_load_state(LoadState::Loaded);
        }
        vm
    }

    #[test]
    fn reimporting_same_module_under_same_alias_is_allowed() {
        let mut vm = vm_with_loaded_modules(&["lib/math.tl"]);
        assert_eq!(vm.eval_str(r#"(import "lib/math.tl" as m)"#), Ok(Val::Nil));
        assert_eq!(
            vm.eval_str(r#"(import "./lib/math.tl" as m) (m.inc 1)"#),
            Ok(Val::Int(2))
        );
    }

    #[test]
    fn importing_different_module_under_existing_alias_is_error() {
        let mut vm = vm_with_loaded_modules(&["lib/math.tl", "lib/other.tl"]);
        vm.eval_str(r#"(import "lib/math.tl" as m)"#).unwrap();
        assert_eq!(
            vm.eval_str(r#"(import "lib/other.tl" as m)"#)
                .unwrap_err()
                .kind(),
            &VmErrorKind::ImportAliasConflict {
                alias: "m".into(),
                existing: ModuleId::file("lib/math.tl"),
                new: ModuleId::file("lib/other.tl"),
            }
        );
        assert_eq!(
            vm.eval_str("(m.inc 1)"),
            Ok(Val::Int(2)),
            "original alias is preserved"
        );
    }

    #[test]
    fn eval_str_returns_parse_error_instead_of_panicking() {
        let mut vm = Vm::new();
        assert!(matches!(
            vm.eval_str(".foo").unwrap_err().kind(),
            VmErrorKind::ParseError { .. }
        ));
        assert!(matches!(
            vm.eval_str("(import)").unwrap_err().kind(),
            VmErrorKind::ParseError { .. }
        ));
    }

    #[test]
    fn lookup_of_uninitialized_define_returns_symbol_not_found() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(define (f) g) (f) (define g 42)")
                .unwrap_err()
                .kind(),
            &VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: Symbol::from("g"),
            }
        );
    }

    #[test]
    fn mark_loaded_sets_module_loaded_state() {
        let mut vm = Vm::new();
        let file_mod = ModuleId::file("lib/math.tl");
        vm.module_or_init(&file_mod);
        assert!(!vm.module(&file_mod).unwrap().is_loaded());

        let func = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                instructions: vec![
                    Instruction::MarkLoaded(file_mod.clone()),
                    Instruction::PushConst(Val::Nil),
                    Instruction::Return,
                ],
                ..Default::default()
            }
            .build()
            .into(),
        );

        assert_eq!(vm.eval(func, []), Ok(Val::Nil));
        assert!(vm.module(&file_mod).unwrap().is_loaded());
    }

    #[test]
    fn mark_loaded_missing_module_returns_module_not_found_error() {
        let mut vm = Vm::new();
        let missing_mod = ModuleId::file("lib/missing.tl");
        let func = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                instructions: vec![
                    Instruction::MarkLoaded(missing_mod.clone()),
                    Instruction::PushConst(Val::Nil),
                    Instruction::Return,
                ],
                ..Default::default()
            }
            .build()
            .into(),
        );

        assert_eq!(
            vm.eval(func, []).unwrap_err().kind(),
            &VmErrorKind::ModuleNotFound(missing_mod)
        );
    }

    #[test]
    fn eval_str_in_file_module_does_not_mark_module_loaded() {
        let mut vm = Vm::new();
        let file_mod = ModuleId::file("lib/branch.tl");
        vm.module_or_init(&file_mod);
        assert!(!vm.module(&file_mod).unwrap().is_loaded());

        assert_eq!(
            vm.eval_str_in(file_mod.clone(), "(if #true 1 2)"),
            Ok(Val::Int(1))
        );
        assert!(!vm.module(&file_mod).unwrap().is_loaded());
    }

    #[test]
    fn load_file_evaluates_file_and_marks_module_loaded() {
        let mut path = std::env::temp_dir();
        path.push(format!("takolisp_load_file_test_{}.tl", std::process::id()));
        std::fs::write(&path, "(define answer 42) (if #true answer 0)").unwrap();

        let mut vm = Vm::new();
        let file_mod = ModuleId::file(&path);
        let res = vm.load_file(&path);
        let _ = std::fs::remove_file(&path);

        assert_eq!(res, Ok(Val::Int(42)));
        let module = vm.module(&file_mod).unwrap();
        assert!(module.is_loaded());
        assert_eq!(module.get(&"answer".into()), Some(&Val::Int(42)));
    }

    #[test]
    fn load_file_missing_file_returns_io_error() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "takolisp_missing_file_test_{}.tl",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);

        let mut vm = Vm::new();
        assert_eq!(
            vm.load_file(&path).unwrap_err().kind(),
            &VmErrorKind::IoError(IoError::ReadFile {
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
        let file_mod = ModuleId::file(&path);
        let func = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                instructions: vec![Instruction::EnsureLoaded(file_mod), Instruction::Return],
                ..Default::default()
            }
            .build()
            .into(),
        );
        assert_eq!(
            vm.eval(func, []).unwrap_err().kind(),
            &VmErrorKind::ModuleLoadError {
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
        assert_eq!(result, Ok(Val::Int(42)));
        assert!(vm.module(&ModuleId::file(&path)).unwrap().is_loaded());
    }

    #[test]
    fn import_loads_file_module_with_top_level_let() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "takolisp_import_let_test_{}.tl",
            std::process::id()
        ));
        std::fs::write(&path, "(let ((base 40)) (define answer (+ base 2)))").unwrap();

        let mut vm = Vm::new();
        let import_src = format!(
            r#"(import "{}" as m) (+ 10 m.answer)"#,
            path.to_string_lossy().replace('\\', "\\\\")
        );
        let result = vm.eval_str(&import_src);

        let _ = std::fs::remove_file(&path);
        assert_eq!(result, Ok(Val::Int(52)));
        assert!(vm.module(&ModuleId::file(&path)).unwrap().is_loaded());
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
        assert_eq!(
            result.unwrap_err().kind(),
            &VmErrorKind::ModuleLoadError {
                path: path.clone(),
                error: Box::new(VmErrorKind::CircularImport(path.clone())),
            }
        );
        assert_eq!(
            vm.module(&ModuleId::file(&path)).unwrap().load_state(),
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
        assert_eq!(
            result.unwrap_err().kind(),
            &VmErrorKind::ModuleLoadError {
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
            vm.module(&ModuleId::file(&path_a)).unwrap().load_state(),
            LoadState::Unloaded
        );
        assert_eq!(
            vm.module(&ModuleId::file(&path_b)).unwrap().load_state(),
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
        assert!(matches!(
            result.unwrap_err().kind(),
            VmErrorKind::ModuleLoadError { .. }
        ));
        assert_eq!(
            vm.module(&ModuleId::file(&path)).unwrap().load_state(),
            LoadState::Unloaded
        );
    }

    #[test]
    fn nested_function_error_captures_innermost_to_outermost_stack_trace() {
        let mut vm = Vm::new();
        let err = vm
            .eval_str(
                "
                (define (outer x) (middle x))
                (define (middle x) (inner x))
                (define (inner x) (/ 1 x))
                (outer 0)
                ",
            )
            .unwrap_err();

        assert_eq!(err.kind(), &VmErrorKind::DivisionByZero);
        assert_eq!(
            err.stack_trace().frames(),
            &[
                StackFrame::named("/"),
                StackFrame::named("inner"),
                StackFrame::named("middle"),
                StackFrame::named("outer"),
            ]
        );
        assert_eq!(
            err.stack_trace().to_string(),
            "stack trace:\n  at /\n  at inner\n  at middle\n  at outer"
        );
    }

    #[test]
    fn anonymous_lambda_and_closure_errors_record_active_stack_frames() {
        let mut vm = Vm::new();

        let lambda_err = vm
            .eval_str(
                "
                (define (run f) (f 0))
                (run (lambda (x) (/ 1 x)))
                ",
            )
            .unwrap_err();
        assert_eq!(lambda_err.kind(), &VmErrorKind::DivisionByZero);
        assert_eq!(
            lambda_err.stack_trace().frames(),
            &[
                StackFrame::named("/"),
                StackFrame::anonymous(),
                StackFrame::named("run"),
            ]
        );
        assert_eq!(
            lambda_err.stack_trace().to_string(),
            "stack trace:\n  at /\n  at <lambda>\n  at run"
        );

        let named_closure_err = vm
            .eval_str(
                "
                (define (make-divider num)
                  (define (div denom) (/ num denom))
                  div)
                ((make-divider 10) 0)
                ",
            )
            .unwrap_err();
        assert_eq!(named_closure_err.kind(), &VmErrorKind::DivisionByZero);
        assert_eq!(
            named_closure_err.stack_trace().frames(),
            &[StackFrame::named("/"), StackFrame::named("div")]
        );

        let anon_closure_err = vm
            .eval_str("((let ((n 10)) (lambda (d) (/ n d))) 0)")
            .unwrap_err();
        assert_eq!(anon_closure_err.kind(), &VmErrorKind::DivisionByZero);
        assert_eq!(
            anon_closure_err.stack_trace().frames(),
            &[StackFrame::named("/"), StackFrame::anonymous()]
        );
    }

    #[test]
    fn recursive_function_error_records_each_active_call() {
        let mut vm = Vm::new();
        let err = vm
            .eval_str(
                "
                (define (countdown n)
                  (if (= n 0) (/ 1 0) (countdown (- n 1))))
                (countdown 2)
                ",
            )
            .unwrap_err();

        assert_eq!(err.kind(), &VmErrorKind::DivisionByZero);
        assert_eq!(
            err.stack_trace().frames(),
            &[
                StackFrame::named("/"),
                StackFrame::named("countdown"),
                StackFrame::named("countdown"),
                StackFrame::named("countdown"),
            ]
        );
    }

    #[test]
    fn completed_calls_before_error_are_omitted_from_stack_trace() {
        let mut vm = Vm::new();
        let err = vm
            .eval_str(
                "
                (define (ok) 1)
                (define (fail) (/ 1 0))
                (ok)
                (fail)
                ",
            )
            .unwrap_err();

        assert_eq!(err.kind(), &VmErrorKind::DivisionByZero);
        assert_eq!(
            err.stack_trace().frames(),
            &[StackFrame::named("/"), StackFrame::named("fail")]
        );
    }

    #[test]
    fn non_builtin_runtime_errors_record_calling_functions_in_stack_trace() {
        let mut vm = Vm::new();

        let sym_err = vm
            .eval_str(
                "
                (define (outer) (inner))
                (define (inner) unknown_symbol)
                (outer)
                ",
            )
            .unwrap_err();
        assert_eq!(
            sym_err.kind(),
            &VmErrorKind::SymbolNotFound {
                module: ModuleId::GLOBAL,
                name: Symbol::from("unknown_symbol"),
            }
        );
        assert_eq!(
            sym_err.stack_trace().frames(),
            &[StackFrame::named("inner"), StackFrame::named("outer")]
        );

        let arity_err = vm
            .eval_str(
                "
                (define (add a b) (+ a b))
                (define (caller) (add 1))
                (caller)
                ",
            )
            .unwrap_err();
        assert!(matches!(
            arity_err.kind(),
            VmErrorKind::ArityMismatch { .. }
        ));
        assert_eq!(
            arity_err.stack_trace().frames(),
            &[StackFrame::named("caller")]
        );

        let not_callable_err = vm
            .eval_str(
                "
                (define (caller) (42))
                (caller)
                ",
            )
            .unwrap_err();
        assert_eq!(
            not_callable_err.kind(),
            &VmErrorKind::NotCallable(Val::Int(42))
        );
        assert_eq!(
            not_callable_err.stack_trace().frames(),
            &[StackFrame::named("caller")]
        );
    }

    #[test]
    fn top_level_and_parse_errors_have_empty_stack_trace() {
        let mut vm = Vm::new();

        let parse_err = vm.eval_str("(define m.x 1)").unwrap_err();
        assert!(parse_err.stack_trace().is_empty());
        assert_eq!(parse_err.stack_trace().to_string(), "");

        let sym_err = vm.eval_str("unknown_top_level").unwrap_err();
        assert!(sym_err.stack_trace().is_empty());

        let call_err = vm.eval_str("(1 2)").unwrap_err();
        assert!(call_err.stack_trace().is_empty());
    }

    #[test]
    fn direct_vm_eval_error_excludes_synthetic_entry_frame() {
        let mut vm = Vm::new();
        let func = vm
            .eval_str("(define (reciprocal x) (/ 1 x)) reciprocal")
            .unwrap();

        let err = vm.eval(func, [Val::Int(0)]).unwrap_err();
        assert_eq!(err.kind(), &VmErrorKind::DivisionByZero);
        assert_eq!(
            err.stack_trace().frames(),
            &[StackFrame::named("/"), StackFrame::named("reciprocal")]
        );

        let divide = vm.eval_str("/").unwrap();
        let native_err = vm.eval(divide, [Val::Int(1), Val::Int(0)]).unwrap_err();
        assert_eq!(native_err.kind(), &VmErrorKind::DivisionByZero);
        assert_eq!(native_err.stack_trace().frames(), &[StackFrame::named("/")]);
    }

    #[test]
    fn imported_module_errors_preserve_function_stack_trace() {
        let pid = std::process::id();
        let mut init_fail_path = std::env::temp_dir();
        init_fail_path.push(format!("takolisp_stack_trace_init_fail_{pid}.tl"));
        std::fs::write(&init_fail_path, "(define (boom) (/ 1 0)) (boom)").unwrap();

        let mut vm = Vm::new();
        let escaped_init = init_fail_path.to_string_lossy().replace('\\', "\\\\");
        let init_err = vm
            .eval_str(&format!(r#"(import "{escaped_init}" as bad)"#))
            .unwrap_err();
        let _ = std::fs::remove_file(&init_fail_path);

        assert_eq!(
            init_err.kind(),
            &VmErrorKind::ModuleLoadError {
                path: init_fail_path,
                error: Box::new(VmErrorKind::DivisionByZero),
            }
        );
        assert_eq!(
            init_err.stack_trace().frames(),
            &[StackFrame::named("/"), StackFrame::named("boom")]
        );

        let mut mod_path = std::env::temp_dir();
        mod_path.push(format!("takolisp_stack_trace_mod_{pid}.tl"));
        std::fs::write(&mod_path, "(define (boom) (/ 1 0))").unwrap();

        let escaped_mod = mod_path.to_string_lossy().replace('\\', "\\\\");
        let call_err = vm
            .eval_str(&format!(
                r#"(import "{escaped_mod}" as m) (define (caller) (m.boom)) (caller)"#
            ))
            .unwrap_err();
        let _ = std::fs::remove_file(&mod_path);

        assert_eq!(call_err.kind(), &VmErrorKind::DivisionByZero);
        assert_eq!(
            call_err.stack_trace().frames(),
            &[
                StackFrame::named("/"),
                StackFrame::named("boom"),
                StackFrame::named("caller"),
            ]
        );
    }
}
