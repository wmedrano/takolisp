use crate::{Handle, Slab, SlabOverflow, val::Val};

#[derive(Clone, Debug)]
pub(crate) enum Upvalue {
    /// A reference to a value on the stack.
    Open(usize),
    /// A captured reference.
    Closed(Val),
}

/// The open upvalues that reference values within the current stack frame. Sorted by index.
#[derive(Debug, Default)]
pub(crate) struct OpenUpvalues(Vec<OpenUpvalue>);

#[derive(Debug)]
struct OpenUpvalue {
    idx: usize,
    upvalue: Handle<Upvalue>,
}

impl OpenUpvalues {
    pub(crate) fn open(
        &mut self,
        stack_idx: usize,
        slab: &mut Slab<Upvalue>,
    ) -> Result<Handle<Upvalue>, SlabOverflow> {
        let search_result = self
            .0
            .binary_search_by_key(&stack_idx, |open_upvalue| open_upvalue.idx);
        match search_result {
            Ok(found_idx) => Ok(self.0[found_idx].upvalue),
            Err(insert_idx) => {
                let upvalue = slab.insert(Upvalue::Open(stack_idx))?;
                self.0.insert(
                    insert_idx,
                    OpenUpvalue {
                        idx: stack_idx,
                        upvalue,
                    },
                );
                Ok(upvalue)
            }
        }
    }

    pub(crate) fn close(self, stack: &[Val], slab: &mut Slab<Upvalue>) {
        for OpenUpvalue {
            idx: stack_idx,
            upvalue,
        } in self.0
        {
            let val = stack.get(stack_idx).copied().unwrap_or(Val::UNDEFINED);
            let Ok(entry) = slab.get_mut(upvalue) else {
                std::hint::cold_path();
                continue;
            };
            *entry = Upvalue::Closed(val);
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
        let mut open = OpenUpvalues::default();

        let u2 = open.open(2, &mut slab).unwrap();
        let u0 = open.open(0, &mut slab).unwrap();
        let u1 = open.open(1, &mut slab).unwrap();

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
        let mut open = OpenUpvalues::default();

        let first = open.open(3, &mut slab).unwrap();
        let second = open.open(3, &mut slab).unwrap();

        assert_eq!(first, second);
        assert_eq!(slab.iter().count(), 1);
    }

    #[test]
    fn closing_open_upvalues_captures_stack_values() {
        let mut slab = Slab::default();
        let mut open = OpenUpvalues::default();

        let u0 = open.open(0, &mut slab).unwrap();
        let u2 = open.open(2, &mut slab).unwrap();
        let stack = [Val::int(10), Val::int(20), Val::int(30)];

        open.close(&stack, &mut slab);

        assert!(matches!(slab.get(u0), Ok(Upvalue::Closed(v)) if *v == Val::int(10)));
        assert!(matches!(slab.get(u2), Ok(Upvalue::Closed(v)) if *v == Val::int(30)));
    }

    #[test]
    fn closing_open_upvalue_out_of_bounds_defaults_to_undefined() {
        let mut slab = Slab::default();
        let mut open = OpenUpvalues::default();

        let u5 = open.open(5, &mut slab).unwrap();
        open.close(&[Val::int(10)], &mut slab);

        assert!(matches!(slab.get(u5), Ok(Upvalue::Closed(Val::UNDEFINED))));
    }

    #[test]
    fn closing_stale_upvalue_handle_is_ignored_without_panicking() {
        let mut slab = Slab::default();
        let mut open = OpenUpvalues::default();

        let u0 = open.open(0, &mut slab).unwrap();
        let u1 = open.open(1, &mut slab).unwrap();
        slab.retain(|h| h != u0);

        open.close(&[Val::int(10), Val::int(20)], &mut slab);

        assert!(slab.get(u0).is_err());
        assert!(matches!(slab.get(u1), Ok(Upvalue::Closed(v)) if *v == Val::int(20)));
    }
}
