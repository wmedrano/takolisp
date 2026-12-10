use crate::{
    builtins::{exact_args, expect_int},
    val::{SharedMut, Val, VmError, function::NativeFunction},
};

pub static LIST_FN: NativeFunction = NativeFunction::new(
    list_fn,
    "(list val ...)\nCreate a new list containing the given arguments.",
);
pub static LEN_FN: NativeFunction = NativeFunction::new(
    len_fn,
    "(len coll)\nReturn the number of elements in a list or characters in a string.",
);
pub static EMPTY_FN: NativeFunction = NativeFunction::new(
    empty_fn,
    "(empty? coll)\nReturn #true if a list or string is empty.",
);
pub static FIRST_FN: NativeFunction = NativeFunction::new(
    first_fn,
    "(first list)\nReturn the first element of a list, or nil if it is empty.",
);
pub static LAST_FN: NativeFunction = NativeFunction::new(
    last_fn,
    "(last list)\nReturn the last element of a list, or nil if it is empty.",
);
pub static REST_FN: NativeFunction = NativeFunction::new(
    rest_fn,
    "(rest list)\nReturn a new list containing all elements after the first, or () if empty.",
);
pub static NTH_FN: NativeFunction = NativeFunction::new(
    nth_fn,
    "(nth coll index)\nReturn the 0-based element of a list or single-character string at index.",
);
pub static CONCAT_FN: NativeFunction = NativeFunction::new(
    concat_fn,
    "(concat list ...)\nReturn a new list formed by concatenating the given lists.",
);
pub static PUSH_FN: NativeFunction = NativeFunction::new(
    push_fn,
    "(push! list val ...)\nAppend one or more values to a list in place and return the list.",
);
pub static POP_FN: NativeFunction = NativeFunction::new(
    pop_fn,
    "(pop! list)\nRemove and return the last element of a list, or nil if it is empty.",
);
pub static SET_N_FN: NativeFunction = NativeFunction::new(
    set_n_fn,
    "(set-n! list index val)\nReplace the element at the 0-based index of a list in place and return the list.",
);
pub static CLEAR_FN: NativeFunction = NativeFunction::new(
    clear_fn,
    "(clear! list)\nRemove all elements from a list in place and return the list.",
);

fn expect_list(value: &Val) -> Result<&SharedMut<Vec<Val>>, VmError> {
    match value {
        Val::List(list) => Ok(list),
        _ => Err(VmError::InvalidType {
            expected: "list",
            actual: value.clone(),
        }),
    }
}

fn checked_index(index: i64, len: usize) -> Result<usize, VmError> {
    usize::try_from(index)
        .ok()
        .filter(|&i| i < len)
        .ok_or(VmError::IndexOutOfBounds { index, len })
}

fn list_fn(args: &[Val]) -> Result<Val, VmError> {
    Ok(Val::List(args.to_vec().into()))
}

fn len_fn(args: &[Val]) -> Result<Val, VmError> {
    let [val] = exact_args::<1>(args)?;
    let len = match val {
        Val::List(list) => list.try_borrow()?.len(),
        Val::String(s) => s.chars().count(),
        _ => {
            return Err(VmError::InvalidType {
                expected: "list or string",
                actual: val.clone(),
            });
        }
    };
    let len = i64::try_from(len).map_err(|_| VmError::IntegerOverflow)?;
    Ok(Val::Int(len))
}

fn empty_fn(args: &[Val]) -> Result<Val, VmError> {
    let [val] = exact_args::<1>(args)?;
    let is_empty = match val {
        Val::List(list) => list.try_borrow()?.is_empty(),
        Val::String(s) => s.is_empty(),
        _ => {
            return Err(VmError::InvalidType {
                expected: "list or string",
                actual: val.clone(),
            });
        }
    };
    Ok(Val::Bool(is_empty))
}

fn first_fn(args: &[Val]) -> Result<Val, VmError> {
    let [list_val] = exact_args::<1>(args)?;
    let list = expect_list(list_val)?;
    Ok(list.try_borrow()?.first().cloned().unwrap_or(Val::Nil))
}

fn last_fn(args: &[Val]) -> Result<Val, VmError> {
    let [list_val] = exact_args::<1>(args)?;
    let list = expect_list(list_val)?;
    Ok(list.try_borrow()?.last().cloned().unwrap_or(Val::Nil))
}

fn rest_fn(args: &[Val]) -> Result<Val, VmError> {
    let [list_val] = exact_args::<1>(args)?;
    let list = expect_list(list_val)?;
    let items = list.try_borrow()?;
    let tail = items.get(1..).unwrap_or(&[]).to_vec();
    Ok(Val::List(tail.into()))
}

fn nth_fn(args: &[Val]) -> Result<Val, VmError> {
    let [collection, index_val] = exact_args::<2>(args)?;
    let index = expect_int(index_val)?;
    match collection {
        Val::List(list) => {
            let items = list.try_borrow()?;
            let idx = checked_index(index, items.len())?;
            Ok(items[idx].clone())
        }
        Val::String(s) => {
            if let Ok(idx) = usize::try_from(index)
                && let Some(ch) = s.chars().nth(idx)
            {
                return Ok(Val::String(ch.to_string().into()));
            }
            Err(VmError::IndexOutOfBounds {
                index,
                len: s.chars().count(),
            })
        }
        _ => Err(VmError::InvalidType {
            expected: "list or string",
            actual: collection.clone(),
        }),
    }
}

fn concat_fn(args: &[Val]) -> Result<Val, VmError> {
    let mut result = Vec::new();
    for arg in args {
        let list = expect_list(arg)?;
        result.extend(list.try_borrow()?.iter().cloned());
    }
    Ok(Val::List(result.into()))
}

fn push_fn(args: &[Val]) -> Result<Val, VmError> {
    let (list_val, items) = args.split_first().ok_or(VmError::MissingArgument)?;
    if items.is_empty() {
        return Err(VmError::MissingArgument);
    }
    let list = expect_list(list_val)?;
    list.try_borrow_mut()?.extend(items.iter().cloned());
    Ok(list_val.clone())
}

fn pop_fn(args: &[Val]) -> Result<Val, VmError> {
    let [list_val] = exact_args::<1>(args)?;
    let list = expect_list(list_val)?;
    Ok(list.try_borrow_mut()?.pop().unwrap_or(Val::Nil))
}

fn set_n_fn(args: &[Val]) -> Result<Val, VmError> {
    let [list_val, index_val, value] = exact_args::<3>(args)?;
    let list = expect_list(list_val)?;
    let index = expect_int(index_val)?;
    let mut items = list.try_borrow_mut()?;
    let idx = checked_index(index, items.len())?;
    items[idx] = value.clone();
    drop(items);
    Ok(list_val.clone())
}

fn clear_fn(args: &[Val]) -> Result<Val, VmError> {
    let [list_val] = exact_args::<1>(args)?;
    let list = expect_list(list_val)?;
    list.try_borrow_mut()?.clear();
    Ok(list_val.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vm;

    #[test]
    fn list_builds_list_from_arguments() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(list)"), Ok(Val::List(vec![].into())));
        assert_eq!(
            vm.eval_str(r#"(list 1 "two" #true)"#),
            Ok(Val::List(
                vec![
                    Val::Int(1),
                    Val::String("two".into()),
                    Val::Bool(true),
                ]
                .into()
            ))
        );
    }

    #[test]
    fn len_and_empty_work_on_lists_and_strings() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(len (list))"), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str("(len (list 1 2 3))"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str(r#"(len "")"#), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str(r#"(len "héllo 🐙")"#), Ok(Val::Int(7)));

        assert_eq!(vm.eval_str("(empty? (list))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(empty? (list 1))"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str(r#"(empty? "")"#), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str(r#"(empty? "a")"#), Ok(Val::Bool(false)));

        assert_eq!(
            vm.eval_str("(len 123)"),
            Err(VmError::InvalidType {
                expected: "list or string",
                actual: Val::Int(123),
            })
        );
        assert_eq!(
            vm.eval_str("(empty? 123)"),
            Err(VmError::InvalidType {
                expected: "list or string",
                actual: Val::Int(123),
            })
        );
    }

    #[test]
    fn first_last_rest_and_concat_read_without_mutating() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(first (list 10 20 30))"), Ok(Val::Int(10)));
        assert_eq!(vm.eval_str("(first (list))"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("(last (list 10 20 30))"), Ok(Val::Int(30)));
        assert_eq!(vm.eval_str("(last (list))"), Ok(Val::Nil));
        assert_eq!(
            vm.eval_str("(rest (list 10 20 30))"),
            Ok(Val::List(vec![Val::Int(20), Val::Int(30)].into()))
        );
        assert_eq!(vm.eval_str("(rest (list 10))"), Ok(Val::List(vec![].into())));
        assert_eq!(vm.eval_str("(rest (list))"), Ok(Val::List(vec![].into())));

        assert_eq!(vm.eval_str("(concat)"), Ok(Val::List(vec![].into())));
        assert_eq!(
            vm.eval_str("(concat (list 1 2) (list) (list 3 4))"),
            Ok(Val::List(
                vec![Val::Int(1), Val::Int(2), Val::Int(3), Val::Int(4)].into()
            ))
        );
        assert_eq!(
            vm.eval_str("(concat (list 1) 2)"),
            Err(VmError::InvalidType {
                expected: "list",
                actual: Val::Int(2),
            })
        );
    }

    #[test]
    fn nth_indexes_lists_and_utf8_strings_with_bounds_checking() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(nth (list 10 20 30) 1)"), Ok(Val::Int(20)));
        assert_eq!(
            vm.eval_str(r#"(nth "héllo 🐙" 1)"#),
            Ok(Val::String("é".into()))
        );
        assert_eq!(
            vm.eval_str(r#"(nth "héllo 🐙" 6)"#),
            Ok(Val::String("🐙".into()))
        );
        assert_eq!(
            vm.eval_str("(nth (list 10 20) -1)"),
            Err(VmError::IndexOutOfBounds { index: -1, len: 2 })
        );
        assert_eq!(
            vm.eval_str("(nth (list 10 20) 2)"),
            Err(VmError::IndexOutOfBounds { index: 2, len: 2 })
        );
        assert_eq!(
            vm.eval_str(r#"(nth "ab" 2)"#),
            Err(VmError::IndexOutOfBounds { index: 2, len: 2 })
        );
        assert_eq!(
            vm.eval_str(r#"(nth (list 1) "0")"#),
            Err(VmError::InvalidType {
                expected: "int",
                actual: Val::String("0".into()),
            })
        );
    }

    #[test]
    fn mutating_list_ops_update_shared_references_in_place() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (define a (list 1 2))
                (define b a)
                (push! a 3 4)
                (set-n! b 0 10)
                b
                "
            ),
            Ok(Val::List(
                vec![Val::Int(10), Val::Int(2), Val::Int(3), Val::Int(4)].into()
            ))
        );
        assert_eq!(vm.eval_str("(pop! a)"), Ok(Val::Int(4)));
        assert_eq!(vm.eval_str("(len b)"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str("(clear! a)"), Ok(Val::List(vec![].into())));
        assert_eq!(vm.eval_str("(empty? b)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(pop! b)"), Ok(Val::Nil));

        assert_eq!(
            vm.eval_str("(push! (list 1))"),
            Err(VmError::MissingArgument)
        );
        assert_eq!(
            vm.eval_str("(set-n! (list 1) 1 99)"),
            Err(VmError::IndexOutOfBounds { index: 1, len: 1 })
        );
        assert_eq!(
            vm.eval_str("(set-n! (list 1) -1 99)"),
            Err(VmError::IndexOutOfBounds { index: -1, len: 1 })
        );
    }

    #[test]
    fn borrow_conflict_returns_error_instead_of_panicking() {
        let list = SharedMut::new(vec![Val::Int(1)]);
        let val = Val::List(list.clone());
        let _guard = list.borrow_mut();

        assert_eq!(len_fn(&[val.clone()]), Err(VmError::BorrowConflict));
        assert_eq!(
            push_fn(&[val.clone(), Val::Int(2)]),
            Err(VmError::BorrowConflict)
        );
        assert_eq!(
            set_n_fn(&[val, Val::Int(0), Val::Int(9)]),
            Err(VmError::BorrowConflict)
        );
    }
}
