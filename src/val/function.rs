use crate::{
    ModuleId,
    upvalue::UpvalueSource,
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
    module: ModuleId,
    name: Option<Symbol>,
    parameters: Vec<Symbol>,
    locals_count: usize,
    instructions: Shared<[Instruction]>,
    captures: Box<[UpvalueSource]>,
}

impl BytecodeFunction {
    pub fn module(&self) -> &ModuleId {
        &self.module
    }

    pub fn name(&self) -> Option<&Symbol> {
        self.name.as_ref()
    }

    pub fn instructions(&self) -> &Shared<[Instruction]> {
        &self.instructions
    }

    pub fn locals_count(&self) -> usize {
        self.locals_count
    }

    pub(crate) fn validate_arity(&self, func: &Val, arg_count: usize) -> Result<(), VmError> {
        if arg_count == self.parameters.len() {
            Ok(())
        } else {
            Err(VmError::ArityMismatch {
                func: func.clone(),
                expected: self.parameters.len(),
                actual: arg_count,
            })
        }
    }
}

pub struct BytecodeFunctionBuilder {
    pub module: ModuleId,
    pub name: Option<Symbol>,
    pub parameters: Vec<Symbol>,
    pub locals_count: usize,
    pub instructions: Vec<Instruction>,
    pub captures: Box<[UpvalueSource]>,
}

impl Default for BytecodeFunctionBuilder {
    fn default() -> Self {
        Self {
            module: ModuleId::USER,
            name: None,
            parameters: Vec::new(),
            locals_count: 0,
            instructions: Vec::new(),
            captures: Box::default(),
        }
    }
}

impl BytecodeFunctionBuilder {
    pub fn build(self) -> BytecodeFunction {
        BytecodeFunction {
            module: self.module,
            name: self.name,
            parameters: self.parameters,
            locals_count: self.locals_count,
            instructions: self.instructions.into(),
            captures: self.captures,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Instruction {
    PushConst(Val),
    Define(Symbol),
    SetLocal(usize),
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
