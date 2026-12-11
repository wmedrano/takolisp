use crate::{
    builtins::{
        exact_args, expect_int,
        vec::{checked_index, expect_vec},
    },
    val::{Val, VmError, function::NativeFunction},
};

pub static LEN_FN: NativeFunction = NativeFunction::new(
    len_fn,
    "(len coll)\nReturn the number of elements in a vec or characters in a string.",
);
pub static EMPTY_FN: NativeFunction = NativeFunction::new(
    empty_fn,
    "(empty? coll)\nReturn #true if a vec or string is empty.",
);
pub static FIRST_FN: NativeFunction = NativeFunction::new(
    first_fn,
    "(first coll)\nReturn the first element of a vec, or nil if it is empty.",
);
pub static LAST_FN: NativeFunction = NativeFunction::new(
    last_fn,
    "(last coll)\nReturn the last element of a vec, or nil if it is empty.",
);
pub static REST_FN: NativeFunction = NativeFunction::new(
    rest_fn,
    "(rest coll)\nReturn a new vec containing all elements after the first, or (vec) if empty.",
);
pub static NTH_FN: NativeFunction = NativeFunction::new(
    nth_fn,
    "(nth coll index)\nReturn the 0-based element of a vec or single-character string at index.",
);
pub static CONCAT_FN: NativeFunction = NativeFunction::new(
    concat_fn,
    "(concat coll ...)\nReturn a new vec formed by concatenating the given vecs.",
);

fn len_fn(args: &[Val]) -> Result<Val, VmError> {
    let [val] = exact_args::<1>(args)?;
    let len = match val {
        Val::Vec(vec) => vec.try_borrow()?.len(),
        Val::String(s) => s.chars().count(),
        _ => {
            return Err(VmError::InvalidType {
                expected: "vec or string",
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
        Val::Vec(vec) => vec.try_borrow()?.is_empty(),
        Val::String(s) => s.is_empty(),
        _ => {
            return Err(VmError::InvalidType {
                expected: "vec or string",
                actual: val.clone(),
            });
        }
    };
    Ok(Val::Bool(is_empty))
}

fn first_fn(args: &[Val]) -> Result<Val, VmError> {
    let [vec_val] = exact_args::<1>(args)?;
    let vec = expect_vec(vec_val)?;
    Ok(vec.try_borrow()?.first().cloned().unwrap_or(Val::Nil))
}

fn last_fn(args: &[Val]) -> Result<Val, VmError> {
    let [vec_val] = exact_args::<1>(args)?;
    let vec = expect_vec(vec_val)?;
    Ok(vec.try_borrow()?.last().cloned().unwrap_or(Val::Nil))
}

fn rest_fn(args: &[Val]) -> Result<Val, VmError> {
    let [vec_val] = exact_args::<1>(args)?;
    let vec = expect_vec(vec_val)?;
    let items = vec.try_borrow()?;
    let tail = items.get(1..).unwrap_or(&[]).to_vec();
    Ok(Val::Vec(tail.into()))
}

fn nth_fn(args: &[Val]) -> Result<Val, VmError> {
    let [collection, index_val] = exact_args::<2>(args)?;
    let index = expect_int(index_val)?;
    match collection {
        Val::Vec(vec) => {
            let items = vec.try_borrow()?;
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
            expected: "vec or string",
            actual: collection.clone(),
        }),
    }
}

fn concat_fn(args: &[Val]) -> Result<Val, VmError> {
    let mut result = Vec::new();
    for arg in args {
        let vec = expect_vec(arg)?;
        result.extend(vec.try_borrow()?.iter().cloned());
    }
    Ok(Val::Vec(result.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, val::SharedMut};

    #[test]
    fn collection_length_counts_vec_elements_and_unicode_chars() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(len (vec))"), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str("(len (vec 1 2 3))"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str(r#"(len "")"#), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str(r#"(len "héllo 🐙")"#), Ok(Val::Int(7)));
        assert_eq!(
            vm.eval_str("(len 123)"),
            Err(VmError::InvalidType {
                expected: "vec or string",
                actual: Val::Int(123),
            })
        );
    }

    #[test]
    fn empty_predicate_detects_empty_and_non_empty_collections() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(empty? (vec))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(empty? (vec 1))"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str(r#"(empty? "")"#), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str(r#"(empty? "a")"#), Ok(Val::Bool(false)));
        assert_eq!(
            vm.eval_str("(empty? 123)"),
            Err(VmError::InvalidType {
                expected: "vec or string",
                actual: Val::Int(123),
            })
        );
    }

    #[test]
    fn head_tail_and_last_read_vecs_without_mutating() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(first (vec 10 20 30))"), Ok(Val::Int(10)));
        assert_eq!(vm.eval_str("(first (vec))"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("(last (vec 10 20 30))"), Ok(Val::Int(30)));
        assert_eq!(vm.eval_str("(last (vec))"), Ok(Val::Nil));
        assert_eq!(
            vm.eval_str("(rest (vec 10 20 30))"),
            Ok(Val::Vec(vec![Val::Int(20), Val::Int(30)].into()))
        );
        assert_eq!(vm.eval_str("(rest (vec 10))"), Ok(Val::Vec(vec![].into())));
        assert_eq!(vm.eval_str("(rest (vec))"), Ok(Val::Vec(vec![].into())));
    }

    #[test]
    fn concat_joins_vecs_into_new_copy() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(concat)"), Ok(Val::Vec(vec![].into())));
        assert_eq!(
            vm.eval_str("(concat (vec 1 2) (vec) (vec 3 4))"),
            Ok(Val::Vec(
                vec![Val::Int(1), Val::Int(2), Val::Int(3), Val::Int(4)].into()
            ))
        );
        assert_eq!(
            vm.eval_str("(concat (vec 1) 2)"),
            Err(VmError::InvalidType {
                expected: "vec",
                actual: Val::Int(2),
            })
        );
    }

    #[test]
    fn nth_returns_indexed_element_for_vecs_and_utf8_strings() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(nth (vec 10 20 30) 1)"), Ok(Val::Int(20)));
        assert_eq!(
            vm.eval_str(r#"(nth "héllo 🐙" 1)"#),
            Ok(Val::String("é".into()))
        );
        assert_eq!(
            vm.eval_str(r#"(nth "héllo 🐙" 6)"#),
            Ok(Val::String("🐙".into()))
        );
    }

    #[test]
    fn nth_out_of_bounds_or_invalid_index_returns_error() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(nth (vec 10 20) -1)"),
            Err(VmError::IndexOutOfBounds { index: -1, len: 2 })
        );
        assert_eq!(
            vm.eval_str("(nth (vec 10 20) 2)"),
            Err(VmError::IndexOutOfBounds { index: 2, len: 2 })
        );
        assert_eq!(
            vm.eval_str(r#"(nth "ab" 2)"#),
            Err(VmError::IndexOutOfBounds { index: 2, len: 2 })
        );
        assert_eq!(
            vm.eval_str(r#"(nth (vec 1) "0")"#),
            Err(VmError::InvalidType {
                expected: "int",
                actual: Val::String("0".into()),
            })
        );
    }

    #[test]
    fn mutably_borrowed_collection_returns_borrow_conflict() {
        let mut vm = Vm::new();
        let vec = SharedMut::new(vec![Val::Int(1)]);
        let val = Val::Vec(vec.clone());
        let _guard = vec.borrow_mut();

        assert_eq!(
            vm.eval(Val::NativeFunction(&LEN_FN), [val]),
            Err(VmError::BorrowConflict)
        );
    }
}
