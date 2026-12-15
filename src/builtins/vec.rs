use crate::{
    Heap,
    builtins::{exact_args, expect_int},
    error::VmErrorKind,
    val::{SharedMut, Val, function::NativeFunction},
};

pub static VEC_FN: NativeFunction = NativeFunction::new(
    "vec",
    vec_fn,
    "(vec val ...)\nCreate a new vec containing the given arguments.",
);
pub static VEC_PUSH_FN: NativeFunction = NativeFunction::new(
    "vec-push!",
    vec_push_fn,
    "(vec-push! vec val ...)\nAppend one or more values to a vec in place and return the vec.",
);
pub static VEC_POP_FN: NativeFunction = NativeFunction::new(
    "vec-pop!",
    vec_pop_fn,
    "(vec-pop! vec)\nRemove and return the last element of a vec, or nil if it is empty.",
);
pub static VEC_SET_FN: NativeFunction = NativeFunction::new(
    "vec-set!",
    vec_set_fn,
    "(vec-set! vec index val)\nReplace the element at the 0-based index of a vec in place and return the vec.",
);
pub static VEC_CLEAR_FN: NativeFunction = NativeFunction::new(
    "vec-clear!",
    vec_clear_fn,
    "(vec-clear! vec)\nRemove all elements from a vec in place and return the vec.",
);

pub(crate) fn expect_vec(value: &Val) -> Result<&SharedMut<Vec<Val>>, VmErrorKind> {
    match value {
        Val::Vec(vec) => Ok(vec),
        _ => Err(VmErrorKind::InvalidType {
            expected: "vec",
            actual: value.clone(),
        }),
    }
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

fn vec_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    Ok(Val::Vec(args.to_vec().into()))
}

fn vec_push_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let (vec_val, items) = args.split_first().ok_or_else(|| {
        std::hint::cold_path();
        VmErrorKind::MissingArgument
    })?;
    if items.is_empty() {
        return Err(VmErrorKind::MissingArgument);
    }
    let vec = expect_vec(vec_val)?;
    vec.try_borrow_mut()?.extend(items.iter().cloned());
    Ok(vec_val.clone())
}

fn vec_pop_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [vec_val] = exact_args::<1>(args)?;
    let vec = expect_vec(vec_val)?;
    Ok(vec.try_borrow_mut()?.pop().unwrap_or(Val::Nil))
}

fn vec_set_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [vec_val, index_val, value] = exact_args::<3>(args)?;
    let vec = expect_vec(vec_val)?;
    let index = expect_int(index_val)?;
    let mut items = vec.try_borrow_mut()?;
    let idx = checked_index(index, items.len())?;
    items[idx] = value.clone();
    drop(items);
    Ok(vec_val.clone())
}

fn vec_clear_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [vec_val] = exact_args::<1>(args)?;
    let vec = expect_vec(vec_val)?;
    vec.try_borrow_mut()?.clear();
    Ok(vec_val.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};

    #[test]
    fn empty_and_populated_vecs_preserve_elements() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(vec)"), Ok(Val::Vec(vec![].into())));
        assert_eq!(
            vm.eval_str(r#"(vec 1 "two" #true)"#),
            Ok(Val::Vec(
                vec![Val::Int(1), Val::String("two".into()), Val::Bool(true)].into()
            ))
        );
    }

    #[test]
    fn shared_vec_mutations_are_visible_through_aliases() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (define a (vec 1 2))
                (define b a)
                (vec-push! a 3 4)
                (vec-set! b 0 10)
                b
                "
            ),
            Ok(Val::Vec(
                vec![Val::Int(10), Val::Int(2), Val::Int(3), Val::Int(4)].into()
            ))
        );
        assert_eq!(vm.eval_str("(vec-pop! a)"), Ok(Val::Int(4)));
        assert_eq!(vm.eval_str("(len b)"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str("(vec-clear! a)"), Ok(Val::Vec(vec![].into())));
        assert_eq!(vm.eval_str("(empty? b)"), Ok(Val::Bool(true)));
    }

    #[test]
    fn pop_on_empty_vec_returns_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(vec-pop! (vec))"), Ok(Val::Nil));
    }

    #[test]
    fn vec_mutators_with_invalid_args_or_bounds_return_errors() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(vec-push! (vec 1))"),
            VmErrorKind::MissingArgument
        );
        assert_vm_err!(
            vm.eval_str("(vec-set! (vec 1) 1 99)"),
            VmErrorKind::IndexOutOfBounds { index: 1, len: 1 }
        );
        assert_vm_err!(
            vm.eval_str("(vec-set! (vec 1) -1 99)"),
            VmErrorKind::IndexOutOfBounds { index: -1, len: 1 }
        );
    }

    #[test]
    fn mutably_borrowed_vec_returns_borrow_conflict() {
        let mut vm = Vm::new();
        let vec = SharedMut::new(vec![Val::Int(1)]);
        let val = Val::Vec(vec.clone());
        let _guard = vec.borrow_mut();

        assert_vm_err!(
            vm.eval(
                Val::NativeFunction(&VEC_PUSH_FN),
                [val.clone(), Val::Int(2)]
            ),
            VmErrorKind::BorrowConflict
        );
        assert_vm_err!(
            vm.eval(
                Val::NativeFunction(&VEC_SET_FN),
                [val.clone(), Val::Int(0), Val::Int(9)]
            ),
            VmErrorKind::BorrowConflict
        );
        assert_vm_err!(
            vm.eval(Val::NativeFunction(&VEC_POP_FN), [val.clone()]),
            VmErrorKind::BorrowConflict
        );
        assert_vm_err!(
            vm.eval(Val::NativeFunction(&VEC_CLEAR_FN), [val]),
            VmErrorKind::BorrowConflict
        );
    }
}
