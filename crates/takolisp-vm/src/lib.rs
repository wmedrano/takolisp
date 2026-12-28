/// Parse text into AST (abstract syntax tree).
mod ast;
/// A collection of builtin native functions.
mod builtins;
/// Custom collection types optimized for the VM.
mod collections;
/// Compile Ast into bytecode.
mod compiler;
/// Takolisp error types.
mod error;
/// Garbage collector.
mod gc;
/// Managed heap storage for VM objects.
mod heap;
/// Module sources and global symbol storage.
mod module;
/// Parse text into datastructures.
mod reader;
/// Tokenize text into stream of Lisp tokens.
mod tokenizer;
/// Datastructures to manage closures.
mod upvalue;
/// Defines the value type that can hold an object of any type.
mod val;
/// Bytecode virtual machine and execution engine.
mod vm;

pub use ast::{AstBuilderError, AstBuilderErrorKind};
pub use collections::{Handle, InvalidHandle, Slab, SlabOverflow};
pub use error::{FormattedVmError, IoError, StackFrame, StackTrace, VmError, VmErrorKind};
pub use gc::GcTracer;
pub use heap::Heap;
pub use module::{LoadState, Module, ModuleRegistry, ModuleSlot, ModuleSource};
pub use tokenizer::Span;
pub use upvalue::UpvalueSource;
pub use val::{
    Custom, CustomVal, FormattedVal, Symbol, SymbolTable, Val,
    function::{BytecodeFunction, ClosureFunction, Instruction, NativeFunction},
    map::Map,
    pair::Pair,
};
pub use vm::Vm;
