/// Parse text into AST (abstract syntax tree).
pub mod ast;
/// A collection of builtin native functions.
mod builtins;
/// Custom collection types optimized for the VM.
pub mod collections;
/// Compile Ast into bytecode.
pub mod compiler;
/// Takolisp error types.
pub mod error;
/// Garbage collector.
pub mod gc;
/// Managed heap storage for VM objects.
pub mod heap;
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
/// Bytecode virtual machine and execution engine.
pub mod vm;

pub use collections::{Handle, InvalidHandle, Slab, SlabOverflow};
pub use heap::Heap;
pub use module::{Module, ModuleId, Slot};
pub use vm::Vm;
