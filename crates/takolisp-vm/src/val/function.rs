use std::sync::Arc;

use crate::{
    Handle, Heap, Module, ModuleSlot,
    error::VmErrorKind,
    upvalue::{Upvalue, UpvalueSource},
    val::{Symbol, Val},
};

pub struct NativeFunction {
    name: &'static str,
    func: fn(&mut Heap, &[Val]) -> Result<Val, Box<VmErrorKind>>,
    docstring: &'static str,
}

impl NativeFunction {
    pub const fn new(
        name: &'static str,
        func: fn(&mut Heap, &[Val]) -> Result<Val, Box<VmErrorKind>>,
        docstring: &'static str,
    ) -> NativeFunction {
        NativeFunction {
            name,
            func,
            docstring,
        }
    }

    pub const fn name(&self) -> &'static str {
        self.name
    }

    pub const fn docstring(&self) -> &'static str {
        self.docstring
    }

    pub fn eval(&self, heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
        (self.func)(heap, args)
    }
}

impl std::fmt::Debug for NativeFunction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeFunction")
            .field("name", &self.name)
            .field("docstring", &self.docstring)
            .finish_non_exhaustive()
    }
}

impl PartialEq for NativeFunction {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

/// A function made in native takolisp.
#[derive(Clone, Debug, PartialEq)]
pub struct BytecodeFunction {
    module_handle: Handle<Module>,
    name: Option<Symbol>,
    parameters: Vec<Symbol>,
    locals_count: usize,
    instructions: Arc<[Instruction]>,
    captures: Box<[UpvalueSource]>,
}

impl BytecodeFunction {
    /// The module the bytecode function is defined and run in.
    pub fn module_handle(&self) -> Handle<Module> {
        self.module_handle
    }

    /// THe name of the function or [`None`] for an anonymous function.
    pub fn name(&self) -> Option<Symbol> {
        self.name
    }

    /// The instructions associated with the function.
    pub fn instructions(&self) -> &Arc<[Instruction]> {
        &self.instructions
    }

    /// The number of locals variable slots reserved to run the function.
    pub fn locals_count(&self) -> usize {
        self.locals_count
    }

    /// The required captures for the bytecode function.
    ///
    /// If non-empty, then the function requires capturing a closure.
    pub fn captures(&self) -> &[UpvalueSource] {
        &self.captures
    }

    pub(crate) fn validate_arity(
        &self,
        func: &Val,
        arg_count: usize,
    ) -> Result<(), Box<VmErrorKind>> {
        if arg_count == self.parameters.len() {
            Ok(())
        } else {
            Err(VmErrorKind::ArityMismatch {
                func: *func,
                expected: self.parameters.len(),
                actual: arg_count,
            }
            .boxed())
        }
    }
}

/// A native takolisp closure function.
///
/// Similar to a [`BytecodeFunction`], but it may reference variables outside its scope.
#[derive(Clone, Debug)]
pub struct ClosureFunction {
    pub(crate) bytecode: Handle<BytecodeFunction>,
    pub(crate) upvalues: Box<[Handle<Upvalue>]>,
}

impl ClosureFunction {
    pub(crate) fn new(
        bytecode: Handle<BytecodeFunction>,
        upvalues: Box<[Handle<Upvalue>]>,
    ) -> Self {
        Self { bytecode, upvalues }
    }
}

impl PartialEq for ClosureFunction {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

pub(crate) struct BytecodeFunctionBuilder {
    pub(crate) module_handle: Handle<Module>,
    pub(crate) name: Option<Symbol>,
    pub(crate) parameters: Vec<Symbol>,
    pub(crate) locals_count: usize,
    pub(crate) instructions: Vec<Instruction>,
    pub(crate) captures: Box<[UpvalueSource]>,
}

impl BytecodeFunctionBuilder {
    #[cfg(test)]
    pub(crate) fn new(module_handle: Handle<Module>) -> Self {
        Self {
            module_handle,
            name: None,
            parameters: Vec::new(),
            locals_count: 0,
            instructions: Vec::new(),
            captures: Box::default(),
        }
    }
    pub(crate) fn build(self) -> BytecodeFunction {
        BytecodeFunction {
            module_handle: self.module_handle,
            name: self.name,
            parameters: self.parameters,
            locals_count: self.locals_count,
            instructions: self.instructions.into(),
            captures: self.captures,
        }
    }
}

/// Defines an instruction that can be executed by the takolisp [`crate::Vm`].
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Instruction {
    PushConst(Val),
    Define(ModuleSlot),
    Set(ModuleSlot),
    SetLocal(usize),
    Lookup(Handle<Module>, ModuleSlot),
    LookupLocal(usize),
    LookupUpvalue(usize),
    SetUpvalue(usize),
    Eval(usize),
    Pop(usize),
    Jump(isize),
    JumpIfNot(usize),
    JumpIfFalseOrPop(usize),
    JumpIfTrueOrPop(usize),
    MakeClosure(Handle<BytecodeFunction>),
    MarkLoaded(Handle<Module>),
    EnsureLoaded(Handle<Module>),
    Return,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instruction_is_small() {
        // Note: Be careful when optimizing this. Sharing a niche with `Val` may cause slower
        // `match` in the main loop.
        assert_eq!(std::mem::size_of::<Instruction>(), 24);
    }

    #[test]
    fn native_functions_compare_equal_only_by_identity() {
        fn noop(_: &mut Heap, _: &[Val]) -> Result<Val, Box<VmErrorKind>> {
            Ok(Val::NIL)
        }
        static FN_A: NativeFunction = NativeFunction::new("noop", noop, "noop doc");
        static FN_B: NativeFunction = NativeFunction::new("noop", noop, "noop doc");

        assert_eq!(FN_A, FN_A);
        assert_ne!(FN_A, FN_B);
    }
}
