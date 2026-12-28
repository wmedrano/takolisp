use crate::{
    Heap, Module, ModuleSource,
    builtins::{exact_args, register_module},
    error::VmErrorKind,
    val::{Val, function::NativeFunction},
};

pub(super) static VEC_FN: NativeFunction = NativeFunction::new(
    "vec",
    vec_fn,
    "(vec val ...)\nCreate a new vec containing the given arguments.",
);
pub(super) static PUSH_FN: NativeFunction = NativeFunction::new(
    "push!",
    push_fn,
    "(push! vec val ...)\nAppend one or more values to a vec in place and return the vec.",
);
pub(super) static POP_FN: NativeFunction = NativeFunction::new(
    "pop!",
    pop_fn,
    "(pop! vec)\nRemove and return the last element of a vec, or nil if it is empty.",
);
pub(super) static SET_FN: NativeFunction = NativeFunction::new(
    "set!",
    set_fn,
    "(set! vec index val)\nReplace the element at the 0-based index of a vec in place and return the vec.",
);
pub(super) static CLEAR_FN: NativeFunction = NativeFunction::new(
    "clear!",
    clear_fn,
    "(clear! vec)\nRemove all elements from a vec in place and return the vec.",
);

pub(crate) const BUILTINS: &[&NativeFunction] = &[&PUSH_FN, &POP_FN, &SET_FN, &CLEAR_FN];

pub(crate) fn register(heap: &mut Heap) -> Module {
    register_module(ModuleSource::VEC, BUILTINS, heap)
}

pub(crate) fn checked_index(index: i64, len: usize) -> Result<usize, VmErrorKind> {
    usize::try_from(index)
        .ok()
        .filter(|&i| i < len)
        .ok_or_else(|| {
            std::hint::cold_path();
            VmErrorKind::IndexOutOfBounds { index, len }
        })
}

fn vec_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    Ok(heap.alloc_vec(args)?)
}

fn push_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let (vec_val, items) = args.split_first().ok_or_else(|| {
        std::hint::cold_path();
        VmErrorKind::MissingArgument
    })?;
    if items.is_empty() {
        return Err(VmErrorKind::MissingArgument);
    }
    let vec = vec_val.try_as_vec_mut(&mut heap.vecs)?;
    vec.extend(items.iter().cloned());
    Ok(*vec_val)
}

fn pop_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [vec_val] = exact_args::<1>(args)?;
    let vec = vec_val.try_as_vec_mut(&mut heap.vecs)?;
    Ok(vec.pop().unwrap_or(Val::Nil))
}

fn set_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [vec_val, index_val, value] = exact_args::<3>(args)?;
    let index = index_val.try_as_int()?;
    let vec = vec_val.try_as_vec_mut(&mut heap.vecs)?;
    let elem_index = checked_index(index, vec.len())?;
    vec[elem_index] = *value;
    Ok(*vec_val)
}

fn clear_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [vec_val] = exact_args::<1>(args)?;
    let vec = vec_val.try_as_vec_mut(&mut heap.vecs)?;
    vec.clear();
    Ok(*vec_val)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};

    #[test]
    fn importing_vec_with_default_and_explicit_alias_resolves_functions_alongside_global_vec() {
        let mut vm = Vm::new();
        let val = vm
            .eval_str(
                "
                (import vec)
                (import vec as v)
                (define xs (vec 1))
                (vec.push! xs 2)
                (v.set! xs 0 10)
                xs
                ",
            )
            .unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), "(vec 10 2)");
    }

    #[test]
    fn empty_and_populated_vecs_preserve_elements() {
        let mut vm = Vm::new();
        let empty = vm.eval_str("(vec)").unwrap();
        assert_eq!(empty.formatted(vm.heap()).to_string(), "(vec)");
        let val = vm.eval_str(r#"(vec 1 "two" #true)"#).unwrap();
        assert_eq!(
            val.formatted(vm.heap()).to_string(),
            r#"(vec 1 "two" #true)"#
        );
    }

    #[test]
    fn vec_push_and_set_mutations_are_visible_through_aliases() {
        let mut vm = Vm::new();
        let val = vm
            .eval_str(
                "
                (import vec)
                (define a (vec 1 2))
                (define b a)
                (vec.push! a 3 4)
                (vec.set! b 0 10)
                b
                ",
            )
            .unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), "(vec 10 2 3 4)");
    }

    #[test]
    fn vec_pop_removes_last_element_through_aliases() {
        let mut vm = Vm::new();
        vm.eval_str("(import vec) (define a (vec 10 2 3 4)) (define b a)")
            .unwrap();
        assert_eq!(vm.eval_str("(vec.pop! a)"), Ok(Val::Int(4)));
        assert_eq!(vm.eval_str("(len b)"), Ok(Val::Int(3)));
    }

    #[test]
    fn vec_clear_empties_vec_through_aliases() {
        let mut vm = Vm::new();
        vm.eval_str("(import vec) (define a (vec 1 2 3)) (define b a)")
            .unwrap();
        let cleared = vm.eval_str("(vec.clear! a)").unwrap();
        assert_eq!(cleared.formatted(vm.heap()).to_string(), "(vec)");
        assert_eq!(vm.eval_str("(empty? b)"), Ok(Val::Bool(true)));
    }

    #[test]
    fn pop_on_empty_vec_returns_nil() {
        let mut vm = Vm::new();
        vm.eval_str("(import vec)").unwrap();
        assert_eq!(vm.eval_str("(vec.pop! (vec))"), Ok(Val::Nil));
    }

    #[test]
    fn vec_push_without_elements_returns_missing_argument_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import vec)").unwrap();
        assert_vm_err!(
            vm.eval_str("(vec.push! (vec 1))"),
            VmErrorKind::MissingArgument
        );
    }

    #[test]
    fn vec_set_out_of_bounds_returns_index_out_of_bounds_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import vec)").unwrap();
        assert_vm_err!(
            vm.eval_str("(vec.set! (vec 1) 1 99)"),
            VmErrorKind::IndexOutOfBounds { index: 1, len: 1 }
        );
        assert_vm_err!(
            vm.eval_str("(vec.set! (vec 1) -1 99)"),
            VmErrorKind::IndexOutOfBounds { index: -1, len: 1 }
        );
    }
}
