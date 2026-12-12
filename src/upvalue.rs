use crate::val::{SharedMut, Val};

#[derive(Debug)]
pub(crate) enum Upvalue {
    /// A reference to a value on the stack.
    Open(usize),
    /// A captured reference.
    Closed(Val),
}

/// The open upvalues that reference values within the current stack frame. Sorted by index.
#[derive(Debug, Default)]
pub(crate) struct OpenUpvalues(Vec<SharedMut<Upvalue>>);

impl OpenUpvalues {
    pub fn open(&mut self, idx: usize) -> SharedMut<Upvalue> {
        let found_upvalue = self
            .0
            .binary_search_by_key(&idx, |upvalue| match *upvalue.borrow() {
                Upvalue::Open(idx) => idx,
                // UNREACHABLE: All values should be open.
                Upvalue::Closed(_) => usize::MAX,
            });
        match found_upvalue {
            Ok(found_idx) => self.0[found_idx].clone(),
            Err(insert_idx) => {
                let upvalue = SharedMut::new(Upvalue::Open(idx));
                self.0.insert(insert_idx, upvalue.clone());
                upvalue
            }
        }
    }

    pub fn close(self, stack: &[Val]) {
        for upvalue in self.0 {
            let mut upvalue_inner = upvalue.borrow_mut();
            match *upvalue_inner {
                Upvalue::Open(idx) => {
                    let val = stack.get(idx).cloned().unwrap_or(Val::Undefined);
                    *upvalue_inner = Upvalue::Closed(val);
                }
                // Should not be reachable. All upvalues should be open.
                Upvalue::Closed(_) => {}
            }
        }
    }
}

/// Where a closure captures a value from in its immediately enclosing function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpvalueSource {
    /// A local slot (parameter or let binding) in the immediately enclosing function.
    Local(usize),
    /// A capture slot in the immediately enclosing closure.
    Capture(usize),
}
