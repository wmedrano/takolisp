use smallvec::SmallVec;

use crate::val::{SharedMut, Val};

#[derive(Debug)]
pub enum Upvalue {
    /// A reference to a value on the stack.
    Open(usize),
    /// A captured reference.
    Closed(Val),
}

/// The open upvalues that reference values within the current stack frame. Sorted by index.
#[derive(Debug, Default)]
pub struct OpenUpvalues(SmallVec<[SharedMut<Upvalue>; 2]>);

impl OpenUpvalues {
    pub fn close(&self, stack: &[Val]) {
        for upvalue in &self.0 {
            let mut upvalue_inner = upvalue.borrow_mut();
            match *upvalue_inner {
                Upvalue::Open(idx) => {
                    let val = stack[idx].clone();
                    *upvalue_inner = Upvalue::Closed(val);
                }
                // Should not be reachable. All upvalues should be open.
                Upvalue::Closed(_) => {}
            }
        }
    }
}
