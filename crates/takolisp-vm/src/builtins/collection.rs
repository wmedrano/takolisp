use smol_str::SmolStr;

use crate::{
    Heap, Pair, Slab,
    builtins::{exact_args, vec::checked_index},
    error::VmErrorKind,
    val::{Val, ValRepr, function::NativeFunction},
};

pub(super) static LEN_FN: NativeFunction = NativeFunction::new(
    "len",
    len_fn,
    "(len coll)\nReturn the number of elements in a list or vec, entries in a map, or UTF-8 bytes in a string.",
);
pub(super) static EMPTY_FN: NativeFunction = NativeFunction::new(
    "empty?",
    empty_fn,
    "(empty? coll)\nReturn #true if a list, vec, map, or string is empty.",
);
pub(super) static FIRST_FN: NativeFunction = NativeFunction::new(
    "first",
    first_fn,
    "(first coll)\nReturn the first element of a list or vec, or nil if it is empty.",
);
pub(super) static LAST_FN: NativeFunction = NativeFunction::new(
    "last",
    last_fn,
    "(last coll)\nReturn the last element of a list or vec, or nil if it is empty.",
);
pub(super) static REST_FN: NativeFunction = NativeFunction::new(
    "rest",
    rest_fn,
    "(rest coll)\nReturn all elements after the first (the cdr of a list, a new vec for a vec, or empty if empty).",
);
pub(super) static NTH_FN: NativeFunction = NativeFunction::new(
    "nth",
    nth_fn,
    "(nth coll index)\nReturn the 0-based element of a list or vec, or single-character string at UTF-8 byte offset index.",
);
pub(super) static CONCAT_FN: NativeFunction = NativeFunction::new(
    "concat",
    concat_fn,
    "(concat coll ...)\nReturn a new list or vec formed by concatenating collections of the same kind (nil with no arguments).",
);

pub(crate) fn try_for_each_list_elem(
    val: &Val,
    pairs: &Slab<Pair>,
    expected_type: &'static str,
    mut visitor: impl FnMut(&Val) -> Result<(), VmErrorKind>,
) -> Result<(), VmErrorKind> {
    let mut slow = match val.repr() {
        ValRepr::Nil => return Ok(()),
        ValRepr::Pair(handle) => handle,
        _ => {
            return Err(VmErrorKind::InvalidType {
                expected: expected_type,
                actual: *val,
            });
        }
    };
    let mut fast = slow;
    let mut advance_slow = false;
    loop {
        let pair = pairs.get(fast)?;
        visitor(&pair.car)?;
        match pair.cdr.repr() {
            ValRepr::Nil => return Ok(()),
            ValRepr::Pair(next) => fast = next,
            _ => {
                return Err(VmErrorKind::InvalidType {
                    expected: expected_type,
                    actual: *val,
                });
            }
        }
        if advance_slow && let ValRepr::Pair(next) = pairs.get(slow)?.cdr.repr() {
            slow = next;
        }
        advance_slow = !advance_slow;
        if slow == fast {
            return Err(VmErrorKind::InvalidValue {
                expected: "acyclic list",
                actual: *val,
            });
        }
    }
}

fn for_each_list_elem(
    val: &Val,
    pairs: &Slab<Pair>,
    expected_type: &'static str,
    mut visitor: impl FnMut(&Val),
) -> Result<(), VmErrorKind> {
    try_for_each_list_elem(val, pairs, expected_type, |elem| {
        visitor(elem);
        Ok(())
    })
}

fn len_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    let len = match val.repr() {
        ValRepr::Nil => 0,
        ValRepr::Pair(_) => {
            let mut count = 0usize;
            for_each_list_elem(val, &heap.pairs, "list, vec, map, or string", |_| {
                count += 1
            })?;
            count
        }
        ValRepr::Vec(handle) => heap.vecs.get(handle)?.len(),
        ValRepr::Map(handle) => heap.maps.get(handle)?.len(),
        ValRepr::EmptyString => 0,
        ValRepr::String(handle) => heap.strings.get(handle)?.len(),
        _ => {
            return Err(VmErrorKind::InvalidType {
                expected: "list, vec, map, or string",
                actual: *val,
            });
        }
    };
    let len = i64::try_from(len).map_err(|_| VmErrorKind::IntegerOverflow)?;
    Ok(Val::int(len))
}

fn empty_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    let is_empty = match val.repr() {
        ValRepr::Nil => true,
        ValRepr::Pair(handle) => {
            heap.pairs.get(handle)?;
            false
        }
        ValRepr::Vec(handle) => heap.vecs.get(handle)?.is_empty(),
        ValRepr::Map(handle) => heap.maps.get(handle)?.is_empty(),
        ValRepr::EmptyString => true,
        ValRepr::String(handle) => heap.strings.get(handle)?.is_empty(),
        _ => {
            return Err(VmErrorKind::InvalidType {
                expected: "list, vec, map, or string",
                actual: *val,
            });
        }
    };
    Ok(Val::bool(is_empty))
}

fn first_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val.repr() {
        ValRepr::Nil => Ok(Val::NIL),
        ValRepr::Pair(handle) => Ok(heap.pairs.get(handle)?.car),
        ValRepr::Vec(handle) => Ok(heap.vecs.get(handle)?.first().cloned().unwrap_or(Val::NIL)),
        _ => Err(VmErrorKind::InvalidType {
            expected: "list or vec",
            actual: *val,
        }),
    }
}

fn last_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val.repr() {
        ValRepr::Nil => Ok(Val::NIL),
        ValRepr::Pair(_) => {
            let mut last = Val::NIL;
            for_each_list_elem(val, &heap.pairs, "list or vec", |elem| last = *elem)?;
            Ok(last)
        }
        ValRepr::Vec(handle) => Ok(heap.vecs.get(handle)?.last().cloned().unwrap_or(Val::NIL)),
        _ => Err(VmErrorKind::InvalidType {
            expected: "list or vec",
            actual: *val,
        }),
    }
}

fn rest_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val.repr() {
        ValRepr::Nil => Ok(Val::NIL),
        ValRepr::Pair(handle) => Ok(heap.pairs.get(handle)?.cdr),
        ValRepr::Vec(handle) => {
            let tail = heap.vecs.get(handle)?.get(1..).unwrap_or(&[]).to_vec();
            Ok(heap.alloc_vec(tail)?)
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "list or vec",
            actual: *val,
        }),
    }
}

fn nth_list(collection: &Val, pairs: &Slab<Pair>, index: i64) -> Result<Val, VmErrorKind> {
    let Ok(target) = usize::try_from(index) else {
        let mut len = 0usize;
        for_each_list_elem(collection, pairs, "list, vec, or string", |_| len += 1)?;
        return Err(VmErrorKind::IndexOutOfBounds { index, len });
    };

    let ValRepr::Pair(mut slow) = collection.repr() else {
        unreachable!("nth_list called with non-pair");
    };
    let mut fast = slow;
    let mut advance_slow = false;
    let mut steps = 0usize;
    loop {
        let pair = pairs.get(fast)?;
        if steps == target {
            return Ok(pair.car);
        }
        steps += 1;
        match pair.cdr.repr() {
            ValRepr::Nil => {
                return Err(VmErrorKind::IndexOutOfBounds { index, len: steps });
            }
            ValRepr::Pair(next) => fast = next,
            _ => {
                return Err(VmErrorKind::InvalidType {
                    expected: "list, vec, or string",
                    actual: *collection,
                });
            }
        }
        if advance_slow && let ValRepr::Pair(next) = pairs.get(slow)?.cdr.repr() {
            slow = next;
        }
        advance_slow = !advance_slow;
        if slow == fast {
            return Err(VmErrorKind::InvalidValue {
                expected: "acyclic list",
                actual: *collection,
            });
        }
    }
}

fn nth_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [collection, index_val] = exact_args::<2>(args)?;
    let index = index_val.try_as_int()?;
    match collection.repr() {
        ValRepr::Nil => Err(VmErrorKind::IndexOutOfBounds { index, len: 0 }),
        ValRepr::Pair(_) => nth_list(collection, &heap.pairs, index),
        ValRepr::Vec(handle) => {
            let items = heap.vecs.get(handle)?;
            let elem_index = checked_index(index, items.len())?;
            Ok(items[elem_index])
        }
        ValRepr::EmptyString => Err(VmErrorKind::IndexOutOfBounds { index, len: 0 }),
        ValRepr::String(handle) => {
            let text = heap.strings.get(handle)?;
            let byte_offset = checked_index(index, text.len())?;
            let Some(tail) = text.get(byte_offset..) else {
                std::hint::cold_path();
                return Err(VmErrorKind::InvalidValue {
                    expected: "UTF-8 character boundary",
                    actual: Val::int(index),
                });
            };
            let ch = tail.chars().next().ok_or_else(|| {
                std::hint::cold_path();
                VmErrorKind::IndexOutOfBounds {
                    index,
                    len: text.len(),
                }
            })?;
            let ch_str = SmolStr::new(&tail[..ch.len_utf8()]);
            Ok(heap.alloc_string(ch_str)?)
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "list, vec, or string",
            actual: *collection,
        }),
    }
}

fn concat_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let Some((first, rest)) = args.split_first() else {
        return Ok(Val::NIL);
    };
    match first.repr() {
        ValRepr::Vec(first_handle) => {
            let mut result = heap.vecs.get(first_handle)?.clone();
            for arg in rest {
                let vec = arg.try_as_vec(heap)?;
                result.extend(vec.iter().cloned());
            }
            Ok(heap.alloc_vec(result)?)
        }
        ValRepr::Nil | ValRepr::Pair(_) => {
            let mut result = Vec::new();
            for arg in args {
                for_each_list_elem(arg, &heap.pairs, "list", |elem| result.push(*elem))?;
            }
            Ok(heap.alloc_list(result)?)
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "list or vec",
            actual: *first,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};

    #[test]
    fn collection_length_counts_list_vec_map_elements_and_utf8_string_bytes() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(len (list))"), Ok(Val::int(0)));
        assert_eq!(vm.eval_str("(len (list 1 2 3))"), Ok(Val::int(3)));
        assert_eq!(vm.eval_str("(len (vec))"), Ok(Val::int(0)));
        assert_eq!(vm.eval_str("(len (vec 1 2 3))"), Ok(Val::int(3)));
        assert_eq!(vm.eval_str("(len (map))"), Ok(Val::int(0)));
        assert_eq!(vm.eval_str("(len (map #:a 1 #:b 2))"), Ok(Val::int(2)));
        assert_eq!(vm.eval_str(r#"(len "")"#), Ok(Val::int(0)));
        assert_eq!(vm.eval_str(r#"(len "héllo 🐙")"#), Ok(Val::int(11)));
    }

    #[test]
    fn collection_length_on_non_collection_returns_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(len 123)"),
            VmErrorKind::InvalidType {
                expected: "list, vec, map, or string",
                actual: Val::int(123),
            }
        );
    }

    #[test]
    fn empty_predicate_detects_empty_and_non_empty_collections() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(empty? (list))"), Ok(Val::bool(true)));
        assert_eq!(vm.eval_str("(empty? (list 1))"), Ok(Val::bool(false)));
        assert_eq!(vm.eval_str("(empty? (vec))"), Ok(Val::bool(true)));
        assert_eq!(vm.eval_str("(empty? (vec 1))"), Ok(Val::bool(false)));
        assert_eq!(vm.eval_str("(empty? (map))"), Ok(Val::bool(true)));
        assert_eq!(vm.eval_str("(empty? (map #:a 1))"), Ok(Val::bool(false)));
        assert_eq!(vm.eval_str(r#"(empty? "")"#), Ok(Val::bool(true)));
        assert_eq!(vm.eval_str(r#"(empty? "a")"#), Ok(Val::bool(false)));
    }

    #[test]
    fn empty_predicate_on_non_collection_returns_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(empty? 123)"),
            VmErrorKind::InvalidType {
                expected: "list, vec, map, or string",
                actual: Val::int(123),
            }
        );
    }

    #[test]
    fn first_returns_head_or_nil_for_empty_collection() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(first (list 10 20 30))"), Ok(Val::int(10)));
        assert_eq!(vm.eval_str("(first (list))"), Ok(Val::NIL));
        assert_eq!(vm.eval_str("(first (vec 10 20 30))"), Ok(Val::int(10)));
        assert_eq!(vm.eval_str("(first (vec))"), Ok(Val::NIL));
    }

    #[test]
    fn last_returns_final_element_or_nil_for_empty_collection() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(last (list 10 20 30))"), Ok(Val::int(30)));
        assert_eq!(vm.eval_str("(last (list))"), Ok(Val::NIL));
        assert_eq!(vm.eval_str("(last (vec 10 20 30))"), Ok(Val::int(30)));
        assert_eq!(vm.eval_str("(last (vec))"), Ok(Val::NIL));
    }

    #[test]
    fn rest_returns_tail_copy_or_empty_collection() {
        let mut vm = Vm::new();
        let rest = vm.eval_str("(rest (list 10 20 30))").unwrap();
        assert_eq!(rest.formatted(vm.heap()).to_string(), "(20 30)");
        assert_eq!(vm.eval_str("(rest (list 10))"), Ok(Val::NIL));
        assert_eq!(vm.eval_str("(rest (list))"), Ok(Val::NIL));

        let rest = vm.eval_str("(rest (vec 10 20 30))").unwrap();
        assert_eq!(rest.formatted(vm.heap()).to_string(), "(vec 20 30)");
        let rest = vm.eval_str("(rest (vec 10))").unwrap();
        assert_eq!(rest.formatted(vm.heap()).to_string(), "(vec)");
        let rest = vm.eval_str("(rest (vec))").unwrap();
        assert_eq!(rest.formatted(vm.heap()).to_string(), "(vec)");
    }

    #[test]
    fn concat_with_no_args_returns_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(concat)"), Ok(Val::NIL));
    }

    #[test]
    fn concat_joins_lists_in_order() {
        let mut vm = Vm::new();
        let joined = vm
            .eval_str("(concat (list 1 2) (list) (list 3 4))")
            .unwrap();
        assert_eq!(joined.formatted(vm.heap()).to_string(), "(1 2 3 4)");
        let joined = vm.eval_str("(concat (list) (list 1 2))").unwrap();
        assert_eq!(joined.formatted(vm.heap()).to_string(), "(1 2)");
    }

    #[test]
    fn concat_joins_vecs_in_order() {
        let mut vm = Vm::new();
        let joined_vec = vm.eval_str("(concat (vec 1 2) (vec) (vec 3 4))").unwrap();
        assert_eq!(joined_vec.formatted(vm.heap()).to_string(), "(vec 1 2 3 4)");
    }

    #[test]
    fn concat_copies_elements_so_source_mutations_do_not_leak() {
        let mut vm = Vm::new();
        let copied = vm
            .eval_str(
                "
                (define a (list 1))
                (define b (list 2))
                (define c (concat a b))
                (set-car! b 99)
                c
                ",
            )
            .unwrap();
        assert_eq!(copied.formatted(vm.heap()).to_string(), "(1 2)");
    }

    #[test]
    fn concat_with_mismatched_or_invalid_types_returns_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(concat (list 1) 2)"),
            VmErrorKind::InvalidType {
                expected: "list",
                actual: Val::int(2),
            }
        );
        assert_vm_err!(
            vm.eval_str("(concat (list 1) (vec 2))"),
            matches VmErrorKind::InvalidType {
                expected: "list",
                actual: Val(ValRepr::Vec(_)),
            }
        );
        let err = vm.eval_str("(concat (vec 1) (list 2))").unwrap_err();
        assert_vm_err!(
            Err::<Val, _>(err),
            matches VmErrorKind::InvalidType {
                expected: "vec",
                actual: Val(ValRepr::Pair(_)),
            }
        );
        assert_vm_err!(
            vm.eval_str("(concat 1 2)"),
            VmErrorKind::InvalidType {
                expected: "list or vec",
                actual: Val::int(1),
            }
        );
    }

    #[test]
    fn nth_returns_indexed_element_for_lists_vecs_and_utf8_strings() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(nth (list 10 20 30) 0)"), Ok(Val::int(10)));
        assert_eq!(vm.eval_str("(nth (list 10 20 30) 2)"), Ok(Val::int(30)));
        assert_eq!(vm.eval_str("(nth (vec 10 20 30) 1)"), Ok(Val::int(20)));
        let ValRepr::String(ch_handle) = vm.eval_str(r#"(nth "héllo 🐙" 1)"#).unwrap().repr()
        else {
            panic!("expected string");
        };
        assert_eq!(
            vm.heap().strings.get(ch_handle).map(SmolStr::as_str),
            Ok("é")
        );
        let ValRepr::String(ch_handle) = vm.eval_str(r#"(nth "héllo 🐙" 7)"#).unwrap().repr()
        else {
            panic!("expected string");
        };
        assert_eq!(
            vm.heap().strings.get(ch_handle).map(SmolStr::as_str),
            Ok("🐙")
        );
    }

    #[test]
    fn nth_out_of_bounds_index_returns_index_out_of_bounds_error() {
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
        assert_vm_err!(
            vm.eval_str(r#"(nth "héllo 🐙" 11)"#),
            VmErrorKind::IndexOutOfBounds { index: 11, len: 11 }
        );
    }

    #[test]
    fn nth_with_non_char_boundary_byte_offset_returns_invalid_value_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str(r#"(nth "héllo 🐙" 2)"#),
            VmErrorKind::InvalidValue {
                expected: "UTF-8 character boundary",
                actual: Val::int(2),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(nth "héllo 🐙" 8)"#),
            VmErrorKind::InvalidValue {
                expected: "UTF-8 character boundary",
                actual: Val::int(8),
            }
        );
    }

    #[test]
    fn nth_non_integer_index_returns_type_error() {
        let mut vm = Vm::new();
        let err = vm.eval_str(r#"(nth (vec 1) "0")"#).unwrap_err();
        assert_vm_err!(
            Err::<Val, _>(err),
            matches VmErrorKind::InvalidType {
                expected: "int",
                actual: Val(ValRepr::String(handle)),
            } if vm.heap().strings.get(handle).map(SmolStr::as_str) == Ok("0")
        );
    }

    #[test]
    fn improper_list_traversal_returns_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(len (cons 1 2))"),
            matches VmErrorKind::InvalidType {
                expected: "list, vec, map, or string",
                actual: Val(ValRepr::Pair(_)),
            }
        );
        assert_vm_err!(
            vm.eval_str("(last (cons 1 2))"),
            matches VmErrorKind::InvalidType {
                expected: "list or vec",
                actual: Val(ValRepr::Pair(_)),
            }
        );
        assert_vm_err!(
            vm.eval_str("(nth (cons 1 2) 1)"),
            matches VmErrorKind::InvalidType {
                expected: "list, vec, or string",
                actual: Val(ValRepr::Pair(_)),
            }
        );
    }

    #[test]
    fn cyclic_list_traversal_returns_invalid_value_error() {
        let mut vm = Vm::new();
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
}
