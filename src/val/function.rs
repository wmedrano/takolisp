use crate::{
    ModuleId,
    val::{Shared, Symbol, Val, VmError},
};

pub struct NativeFunction {
    func: fn(&[Val]) -> Result<Val, VmError>,
    docstring: &'static str,
}

impl NativeFunction {
    pub const fn new(
        func: fn(&[Val]) -> Result<Val, VmError>,
        docstring: &'static str,
    ) -> NativeFunction {
        NativeFunction { func, docstring }
    }

    pub const fn docstring(&self) -> &'static str {
        self.docstring
    }

    pub fn eval(&self, args: &[Val]) -> Result<Val, VmError> {
        (self.func)(args)
    }
}

impl std::fmt::Debug for NativeFunction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeFunction")
            .field("docstring", &self.docstring)
            .finish_non_exhaustive()
    }
}

impl PartialEq for NativeFunction {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BytecodeFunction {
    pub(crate) module: ModuleId,
    pub(crate) name: Option<Symbol>,
    pub(crate) parameters: Vec<Symbol>,
    pub(crate) instructions: Shared<[Instruction]>,
}

impl BytecodeFunction {
    pub fn module(&self) -> &ModuleId {
        &self.module
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Instruction {
    PushConst(Val),
    Define(Symbol),
    Lookup(ModuleId, Symbol),
    LookupLocal(usize),
    Eval(usize),
    Pop(usize),
    Jump(usize),
    JumpIfNot(usize),
    JumpIfFalseOrPop(usize),
    JumpIfTrueOrPop(usize),
    MarkLoaded(ModuleId),
    EnsureLoaded(ModuleId),
    Return,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_functions_compare_equal_only_by_identity() {
        fn noop(_: &[Val]) -> Result<Val, VmError> {
            Ok(Val::Nil)
        }
        static FN_A: NativeFunction = NativeFunction::new(noop, "noop doc");
        static FN_B: NativeFunction = NativeFunction::new(noop, "noop doc");

        assert_eq!(FN_A, FN_A);
        assert_ne!(FN_A, FN_B);
    }

    #[test]
    fn native_function_stores_docstring() {
        fn noop(_: &[Val]) -> Result<Val, VmError> {
            Ok(Val::Nil)
        }
        static DOC: &str = "(noop)\nDoes nothing and returns nil.";
        static FN: NativeFunction = NativeFunction::new(noop, DOC);

        assert_eq!(FN.docstring(), DOC);
    }
}
