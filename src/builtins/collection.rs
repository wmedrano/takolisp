use smol_str::SmolStr;

use crate::{
    Heap,
    builtins::{
        exact_args, expect_int,
        vec::{checked_index, expect_vec},
    },
    error::VmErrorKind,
    val::{SharedMut, Val, function::NativeFunction},
};

pub static LEN_FN: NativeFunction = NativeFunction::new(
    "len",
    len_fn,
    "(len coll)\nReturn the number of elements in a list or vec, or characters in a string.",
);
pub static EMPTY_FN: NativeFunction = NativeFunction::new(
    "empty?",
    empty_fn,
    "(empty? coll)\nReturn #true if a list, vec, or string is empty.",
);
pub static FIRST_FN: NativeFunction = NativeFunction::new(
    "first",
    first_fn,
    "(first coll)\nReturn the first element of a list or vec, or nil if it is empty.",
);
pub static LAST_FN: NativeFunction = NativeFunction::new(
    "last",
    last_fn,
    "(last coll)\nReturn the last element of a list or vec, or nil if it is empty.",
);
pub static REST_FN: NativeFunction = NativeFunction::new(
    "rest",
    rest_fn,
    "(rest coll)\nReturn all elements after the first (the cdr of a list, a new vec for a vec, or empty if empty).",
);
pub static NTH_FN: NativeFunction = NativeFunction::new(
    "nth",
    nth_fn,
    "(nth coll index)\nReturn the 0-based element of a list or vec, or single-character string at index.",
);
pub static CONCAT_FN: NativeFunction = NativeFunction::new(
    "concat",
    concat_fn,
    "(concat coll ...)\nReturn a new list or vec formed by concatenating collections of the same kind (nil with no arguments).",
);

fn for_each_list_elem(
    val: &Val,
    expected_type: &'static str,
    mut f: impl FnMut(&Val),
) -> Result<(), VmErrorKind> {
    let mut slow = val.clone();
    let mut fast = val.clone();
    let mut advance_slow = false;
    loop {
        match fast {
            Val::Nil => return Ok(()),
            Val::Pair(pair) => {
                let cdr = {
                    let borrowed = pair.try_borrow()?;
                    f(&borrowed.car);
                    borrowed.cdr.clone()
                };
                fast = cdr;
            }
            _ => {
                return Err(VmErrorKind::InvalidType {
                    expected: expected_type,
                    actual: val.clone(),
                });
            }
        }
        if advance_slow && let Val::Pair(pair) = slow {
            slow = pair.try_borrow()?.cdr.clone();
        }
        advance_slow = !advance_slow;
        if let (Val::Pair(s), Val::Pair(f)) = (&slow, &fast)
            && SharedMut::ptr_eq(s, f)
        {
            return Err(VmErrorKind::InvalidValue {
                expected: "acyclic list",
                actual: val.clone(),
            });
        }
    }
}

fn len_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    let len = match val {
        Val::Nil => 0,
        Val::Pair(_) => {
            let mut len = 0usize;
            for_each_list_elem(val, "list, vec, or string", |_| len += 1)?;
            len
        }
        Val::Vec(vec) => vec.try_borrow()?.len(),
        Val::String(handle) => heap.strings.get(*handle)?.chars().count(),
        _ => {
            return Err(VmErrorKind::InvalidType {
                expected: "list, vec, or string",
                actual: val.clone(),
            });
        }
    };
    let len = i64::try_from(len).map_err(|_| VmErrorKind::IntegerOverflow)?;
    Ok(Val::Int(len))
}

fn empty_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    let is_empty = match val {
        Val::Nil => true,
        Val::Pair(_) => false,
        Val::Vec(vec) => vec.try_borrow()?.is_empty(),
        Val::String(handle) => heap.strings.get(*handle)?.is_empty(),
        _ => {
            return Err(VmErrorKind::InvalidType {
                expected: "list, vec, or string",
                actual: val.clone(),
            });
        }
    };
    Ok(Val::Bool(is_empty))
}

fn first_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Nil => Ok(Val::Nil),
        Val::Pair(pair) => Ok(pair.try_borrow()?.car.clone()),
        Val::Vec(vec) => Ok(vec.try_borrow()?.first().cloned().unwrap_or(Val::Nil)),
        _ => Err(VmErrorKind::InvalidType {
            expected: "list or vec",
            actual: val.clone(),
        }),
    }
}

fn last_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Nil => Ok(Val::Nil),
        Val::Pair(_) => {
            let mut last = Val::Nil;
            for_each_list_elem(val, "list or vec", |elem| last = elem.clone())?;
            Ok(last)
        }
        Val::Vec(vec) => Ok(vec.try_borrow()?.last().cloned().unwrap_or(Val::Nil)),
        _ => Err(VmErrorKind::InvalidType {
            expected: "list or vec",
            actual: val.clone(),
        }),
    }
}

fn rest_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Nil => Ok(Val::Nil),
        Val::Pair(pair) => Ok(pair.try_borrow()?.cdr.clone()),
        Val::Vec(vec) => {
            let items = vec.try_borrow()?;
            let tail = items.get(1..).unwrap_or(&[]).to_vec();
            Ok(Val::Vec(tail.into()))
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "list or vec",
            actual: val.clone(),
        }),
    }
}

fn nth_list(collection: &Val, index: i64) -> Result<Val, VmErrorKind> {
    let Ok(target) = usize::try_from(index) else {
        let mut len = 0usize;
        for_each_list_elem(collection, "list, vec, or string", |_| len += 1)?;
        return Err(VmErrorKind::IndexOutOfBounds { index, len });
    };

    let mut slow = collection.clone();
    let mut fast = collection.clone();
    let mut advance_slow = false;
    let mut steps = 0usize;
    loop {
        match fast {
            Val::Nil => {
                return Err(VmErrorKind::IndexOutOfBounds { index, len: steps });
            }
            Val::Pair(pair) => {
                let cdr = {
                    let borrowed = pair.try_borrow()?;
                    if steps == target {
                        return Ok(borrowed.car.clone());
                    }
                    borrowed.cdr.clone()
                };
                steps += 1;
                fast = cdr;
            }
            _ => {
                return Err(VmErrorKind::InvalidType {
                    expected: "list, vec, or string",
                    actual: collection.clone(),
                });
            }
        }
        if advance_slow && let Val::Pair(pair) = slow {
            slow = pair.try_borrow()?.cdr.clone();
        }
        advance_slow = !advance_slow;
        if let (Val::Pair(s), Val::Pair(f)) = (&slow, &fast)
            && SharedMut::ptr_eq(s, f)
        {
            return Err(VmErrorKind::InvalidValue {
                expected: "acyclic list",
                actual: collection.clone(),
            });
        }
    }
}

fn nth_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [collection, index_val] = exact_args::<2>(args)?;
    let index = expect_int(index_val)?;
    match collection {
        Val::Nil => Err(VmErrorKind::IndexOutOfBounds { index, len: 0 }),
        Val::Pair(_) => nth_list(collection, index),
        Val::Vec(vec) => {
            let items = vec.try_borrow()?;
            let idx = checked_index(index, items.len())?;
            Ok(items[idx].clone())
        }
        Val::String(handle) => {
            let s = heap.strings.get(*handle)?;
            if let Ok(idx) = usize::try_from(index)
                && let Some(ch) = s.chars().nth(idx)
            {
                let mut buf = [0u8; 4];
                let ch_str = SmolStr::new(ch.encode_utf8(&mut buf));
                return Ok(Val::String(heap.strings.insert(ch_str)?));
            }
            Err(VmErrorKind::IndexOutOfBounds {
                index,
                len: s.chars().count(),
            })
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "list, vec, or string",
            actual: collection.clone(),
        }),
    }
}

fn concat_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let Some((first, rest)) = args.split_first() else {
        return Ok(Val::Nil);
    };
    match first {
        Val::Vec(first_vec) => {
            let mut result = first_vec.try_borrow()?.clone();
            for arg in rest {
                let vec = expect_vec(arg)?;
                result.extend(vec.try_borrow()?.iter().cloned());
            }
            Ok(Val::Vec(result.into()))
        }
        Val::Nil | Val::Pair(_) => {
            let mut result = Vec::new();
            for arg in args {
                for_each_list_elem(arg, "list", |elem| result.push(elem.clone()))?;
            }
            Ok(Val::list(result))
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "list or vec",
            actual: first.clone(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Vm,
        error::assert_vm_err,
        val::{Pair, SharedMut},
    };

    #[test]
    fn collection_length_counts_list_vec_and_unicode_string_elements() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(len (list))"), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str("(len (list 1 2 3))"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str("(len (vec))"), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str("(len (vec 1 2 3))"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str(r#"(len "")"#), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str(r#"(len "héllo 🐙")"#), Ok(Val::Int(7)));
        assert_vm_err!(
            vm.eval_str("(len 123)"),
            VmErrorKind::InvalidType {
                expected: "list, vec, or string",
                actual: Val::Int(123),
            }
        );
    }

    #[test]
    fn empty_predicate_detects_empty_and_non_empty_collections() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(empty? (list))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(empty? (list 1))"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(empty? (vec))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(empty? (vec 1))"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str(r#"(empty? "")"#), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str(r#"(empty? "a")"#), Ok(Val::Bool(false)));
        assert_vm_err!(
            vm.eval_str("(empty? 123)"),
            VmErrorKind::InvalidType {
                expected: "list, vec, or string",
                actual: Val::Int(123),
            }
        );
    }

    #[test]
    fn head_tail_and_last_read_lists_and_vecs_without_mutating() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(first (list 10 20 30))"), Ok(Val::Int(10)));
        assert_eq!(vm.eval_str("(first (list))"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("(last (list 10 20 30))"), Ok(Val::Int(30)));
        assert_eq!(vm.eval_str("(last (list))"), Ok(Val::Nil));
        assert_eq!(
            vm.eval_str("(rest (list 10 20 30))"),
            Ok(Val::list([Val::Int(20), Val::Int(30)]))
        );
        assert_eq!(vm.eval_str("(rest (list 10))"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("(rest (list))"), Ok(Val::Nil));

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
    fn concat_joins_collections_of_matching_kind_into_new_copy() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(concat)"), Ok(Val::Nil));
        assert_eq!(
            vm.eval_str("(concat (list 1 2) (list) (list 3 4))"),
            Ok(Val::list([
                Val::Int(1),
                Val::Int(2),
                Val::Int(3),
                Val::Int(4),
            ]))
        );
        assert_eq!(
            vm.eval_str("(concat (list) (list 1 2))"),
            Ok(Val::list([Val::Int(1), Val::Int(2)]))
        );
        assert_eq!(
            vm.eval_str(
                "
                (define a (list 1))
                (define b (list 2))
                (define c (concat a b))
                (set-car! b 99)
                c
                "
            ),
            Ok(Val::list([Val::Int(1), Val::Int(2)]))
        );
        assert_eq!(
            vm.eval_str("(concat (vec 1 2) (vec) (vec 3 4))"),
            Ok(Val::Vec(
                vec![Val::Int(1), Val::Int(2), Val::Int(3), Val::Int(4)].into()
            ))
        );
    }

    #[test]
    fn concat_with_mismatched_or_invalid_types_returns_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(concat (list 1) 2)"),
            VmErrorKind::InvalidType {
                expected: "list",
                actual: Val::Int(2),
            }
        );
        assert_vm_err!(
            vm.eval_str("(concat (list 1) (vec 2))"),
            VmErrorKind::InvalidType {
                expected: "list",
                actual: Val::Vec(vec![Val::Int(2)].into()),
            }
        );
        assert_vm_err!(
            vm.eval_str("(concat (vec 1) (list 2))"),
            VmErrorKind::InvalidType {
                expected: "vec",
                actual: Val::list([Val::Int(2)]),
            }
        );
        assert_vm_err!(
            vm.eval_str("(concat 1 2)"),
            VmErrorKind::InvalidType {
                expected: "list or vec",
                actual: Val::Int(1),
            }
        );
    }

    #[test]
    fn nth_returns_indexed_element_for_lists_vecs_and_utf8_strings() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(nth (list 10 20 30) 0)"), Ok(Val::Int(10)));
        assert_eq!(vm.eval_str("(nth (list 10 20 30) 2)"), Ok(Val::Int(30)));
        assert_eq!(vm.eval_str("(nth (vec 10 20 30) 1)"), Ok(Val::Int(20)));
        let Val::String(ch) = vm.eval_str(r#"(nth "héllo 🐙" 1)"#).unwrap() else {
            panic!("expected string");
        };
        assert_eq!(vm.heap().strings.get(ch).map(SmolStr::as_str), Ok("é"));
        let Val::String(ch) = vm.eval_str(r#"(nth "héllo 🐙" 6)"#).unwrap() else {
            panic!("expected string");
        };
        assert_eq!(vm.heap().strings.get(ch).map(SmolStr::as_str), Ok("🐙"));
    }

    #[test]
    fn nth_out_of_bounds_or_invalid_index_returns_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(nth (list) 0)"),
            VmErrorKind::IndexOutOfBounds { index: 0, len: 0 }
        );
        assert_vm_err!(
            vm.eval_str("(nth (list 10 20) -1)"),
            VmErrorKind::IndexOutOfBounds { index: -1, len: 2 }
        );
        assert_vm_err!(
            vm.eval_str("(nth (list 10 20) 2)"),
            VmErrorKind::IndexOutOfBounds { index: 2, len: 2 }
        );
        assert_vm_err!(
            vm.eval_str("(nth (vec 10 20) -1)"),
            VmErrorKind::IndexOutOfBounds { index: -1, len: 2 }
        );
        assert_vm_err!(
            vm.eval_str("(nth (vec 10 20) 2)"),
            VmErrorKind::IndexOutOfBounds { index: 2, len: 2 }
        );
        assert_vm_err!(
            vm.eval_str(r#"(nth "ab" 2)"#),
            VmErrorKind::IndexOutOfBounds { index: 2, len: 2 }
        );
        let err = vm.eval_str(r#"(nth (vec 1) "0")"#).unwrap_err();
        assert_vm_err!(
            Err::<Val, _>(err),
            matches VmErrorKind::InvalidType {
                expected: "int",
                actual: Val::String(h),
            } if vm.heap().strings.get(h).map(SmolStr::as_str) == Ok("0")
        );
    }

    #[test]
    fn improper_or_cyclic_list_traversal_returns_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(len (cons 1 2))"),
            VmErrorKind::InvalidType {
                expected: "list, vec, or string",
                actual: Val::pair(Val::Int(1), Val::Int(2)),
            }
        );
        assert_vm_err!(
            vm.eval_str("(last (cons 1 2))"),
            VmErrorKind::InvalidType {
                expected: "list or vec",
                actual: Val::pair(Val::Int(1), Val::Int(2)),
            }
        );
        assert_vm_err!(
            vm.eval_str("(nth (cons 1 2) 1)"),
            VmErrorKind::InvalidType {
                expected: "list, vec, or string",
                actual: Val::pair(Val::Int(1), Val::Int(2)),
            }
        );

        vm.eval_str("(define p (cons 1 (list))) (set-cdr! p p)")
            .unwrap();
        assert_vm_err!(
            vm.eval_str("(len p)"),
            matches VmErrorKind::InvalidValue {
                expected: "acyclic list",
                ..
            }
        );
        assert_vm_err!(
            vm.eval_str("(last p)"),
            matches VmErrorKind::InvalidValue {
                expected: "acyclic list",
                ..
            }
        );
        assert_vm_err!(
            vm.eval_str("(nth p 5)"),
            matches VmErrorKind::InvalidValue {
                expected: "acyclic list",
                ..
            }
        );
        assert_vm_err!(
            vm.eval_str("(concat p)"),
            matches VmErrorKind::InvalidValue {
                expected: "acyclic list",
                ..
            }
        );
    }

    #[test]
    fn mutably_borrowed_collection_returns_borrow_conflict() {
        let mut vm = Vm::new();

        let vec = SharedMut::new(vec![Val::Int(1)]);
        let vec_val = Val::Vec(vec.clone());
        let _vec_guard = vec.borrow_mut();
        assert_vm_err!(
            vm.eval(Val::NativeFunction(&LEN_FN), [vec_val]),
            VmErrorKind::BorrowConflict
        );

        let pair = SharedMut::new(Pair::new(Val::Int(1), Val::Nil));
        let pair_val = Val::Pair(pair.clone());
        let _pair_guard = pair.borrow_mut();
        assert_vm_err!(
            vm.eval(Val::NativeFunction(&LEN_FN), [pair_val.clone()]),
            VmErrorKind::BorrowConflict
        );
        assert_vm_err!(
            vm.eval(Val::NativeFunction(&FIRST_FN), [pair_val.clone()]),
            VmErrorKind::BorrowConflict
        );
        assert_vm_err!(
            vm.eval(Val::NativeFunction(&LAST_FN), [pair_val.clone()]),
            VmErrorKind::BorrowConflict
        );
        assert_vm_err!(
            vm.eval(Val::NativeFunction(&REST_FN), [pair_val.clone()]),
            VmErrorKind::BorrowConflict
        );
        assert_vm_err!(
            vm.eval(
                Val::NativeFunction(&NTH_FN),
                [pair_val.clone(), Val::Int(0)]
            ),
            VmErrorKind::BorrowConflict
        );
        assert_vm_err!(
            vm.eval(Val::NativeFunction(&CONCAT_FN), [pair_val]),
            VmErrorKind::BorrowConflict
        );
    }
}
