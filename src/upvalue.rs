use crate::val::Val;

#[derive(Debug)]
pub enum Upvalue {
    /// A reference to a value on the stack.
    Open(usize),
    /// A captured reference.
    Closed(Val),
}
