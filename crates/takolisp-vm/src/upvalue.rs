use crate::{Handle, Slab, SlabOverflow, val::Val};

#[derive(Clone, Debug)]
pub(crate) enum Upvalue {
    /// A reference to a value on the stack.
    Open(usize),
    /// A captured reference.
    Closed(Val),
}

/// Stack of open upvalues across all active call frames.
///
/// Each call frame records its starting watermark index in this stack so frames open and close
/// only the upvalues belonging to their own locals in LIFO order.
#[derive(Debug)]
pub(crate) struct OpenUpvalues(Vec<OpenUpvalue>);

#[derive(Debug)]
struct OpenUpvalue {
    /// The reference to the value within the VM stack.
    absolute_idx: usize,
    upvalue: Handle<Upvalue>,
}

impl OpenUpvalues {
    pub(crate) fn new() -> OpenUpvalues {
        OpenUpvalues(Vec::with_capacity(64))
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn open(
        &mut self,
        upvalues_start_idx: usize,
        absolute_stack_idx: usize,
        slab: &mut Slab<Upvalue>,
    ) -> Result<Handle<Upvalue>, SlabOverflow> {
        for have_upvalue in self.0.iter().skip(upvalues_start_idx) {
            if have_upvalue.absolute_idx == absolute_stack_idx {
                return Ok(have_upvalue.upvalue);
            }
        }
        let upvalue = slab.insert(Upvalue::Open(absolute_stack_idx))?;
        self.0.push(OpenUpvalue {
            absolute_idx: absolute_stack_idx,
            upvalue,
        });
        Ok(upvalue)
    }

    #[inline]
    pub(crate) fn close(
        &mut self,
        upvalues_start_idx: usize,
        stack: &[Val],
        slab: &mut Slab<Upvalue>,
    ) {
        if upvalues_start_idx >= self.0.len() {
            return;
        }
        self.close_slow(upvalues_start_idx, stack, slab);
    }

    #[inline(never)]
    fn close_slow(&mut self, upvalues_start_idx: usize, stack: &[Val], slab: &mut Slab<Upvalue>) {
        for open_upvalue in self.0.drain(upvalues_start_idx..) {
            let val = stack
                .get(open_upvalue.absolute_idx)
                .copied()
                .unwrap_or(Val::UNDEFINED);
            match slab.get_mut(open_upvalue.upvalue) {
                Ok(entry) => *entry = Upvalue::Closed(val),
                Err(_) => std::hint::cold_path(),
            };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_distinct_stack_indices_allocates_separate_open_upvalues() {
        let mut slab = Slab::default();
        let mut open = OpenUpvalues::new();

        let u2 = open.open(0, 2, &mut slab).unwrap();
        let u0 = open.open(0, 0, &mut slab).unwrap();
        let u1 = open.open(0, 1, &mut slab).unwrap();

        assert_ne!(u0, u1);
        assert_ne!(u1, u2);
        assert_ne!(u0, u2);
        assert!(matches!(slab.get(u0), Ok(Upvalue::Open(0))));
        assert!(matches!(slab.get(u1), Ok(Upvalue::Open(1))));
        assert!(matches!(slab.get(u2), Ok(Upvalue::Open(2))));
    }

    #[test]
    fn opening_same_stack_index_reuses_existing_upvalue() {
        let mut slab = Slab::default();
        let mut open = OpenUpvalues::new();

        let first = open.open(0, 3, &mut slab).unwrap();
        let second = open.open(0, 3, &mut slab).unwrap();

        assert_eq!(first, second);
        assert_eq!(slab.iter().count(), 1);
    }

    #[test]
    fn closing_open_upvalues_captures_stack_values() {
        let mut slab = Slab::default();
        let mut open = OpenUpvalues::new();

        let u0 = open.open(0, 0, &mut slab).unwrap();
        let u2 = open.open(0, 2, &mut slab).unwrap();
        let stack = [Val::int(10), Val::int(20), Val::int(30)];

        open.close(0, &stack, &mut slab);

        assert!(matches!(slab.get(u0), Ok(Upvalue::Closed(v)) if *v == Val::int(10)));
        assert!(matches!(slab.get(u2), Ok(Upvalue::Closed(v)) if *v == Val::int(30)));
    }

    #[test]
    fn closing_open_upvalue_out_of_bounds_defaults_to_undefined() {
        let mut slab = Slab::default();
        let mut open = OpenUpvalues::new();

        let u5 = open.open(0, 5, &mut slab).unwrap();
        open.close(0, &[Val::int(10)], &mut slab);

        assert!(matches!(slab.get(u5), Ok(Upvalue::Closed(Val::UNDEFINED))));
    }

    #[test]
    fn closing_stale_upvalue_handle_is_ignored_without_panicking() {
        let mut slab = Slab::default();
        let mut open = OpenUpvalues::new();

        let u0 = open.open(0, 0, &mut slab).unwrap();
        let u1 = open.open(0, 1, &mut slab).unwrap();
        slab.retain(|h| h != u0);

        open.close(0, &[Val::int(10), Val::int(20)], &mut slab);

        assert!(slab.get(u0).is_err());
        assert!(matches!(slab.get(u1), Ok(Upvalue::Closed(v)) if *v == Val::int(20)));
    }
}
