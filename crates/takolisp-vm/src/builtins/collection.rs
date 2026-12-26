use smol_str::SmolStr;

use crate::{
    Heap, Pair, Slab,
    builtins::{exact_args, vec::checked_index},
    error::VmErrorKind,
    val::{Val, function::NativeFunction},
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
    let mut slow = match val {
        Val::Nil => return Ok(()),
        Val::Pair(handle) => *handle,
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
        match &pair.cdr {
            Val::Nil => return Ok(()),
            Val::Pair(next) => fast = *next,
            _ => {
                return Err(VmErrorKind::InvalidType {
                    expected: expected_type,
                    actual: *val,
                });
            }
        }
        if advance_slow && let Val::Pair(next) = &pairs.get(slow)?.cdr {
            slow = *next;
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
    let len = match val {
        Val::Nil => 0,
        Val::Pair(_) => {
            let mut count = 0usize;
            for_each_list_elem(val, &heap.pairs, "list, vec, map, or string", |_| {
                count += 1
            })?;
            count
        }
        Val::Vec(handle) => heap.vecs.get(*handle)?.len(),
        Val::Map(handle) => heap.maps.get(*handle)?.len(),
        Val::EmptyString => 0,
        Val::String(handle) => heap.strings.get(*handle)?.len(),
        _ => {
            return Err(VmErrorKind::InvalidType {
                expected: "list, vec, map, or string",
                actual: *val,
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
        Val::Pair(handle) => {
            heap.pairs.get(*handle)?;
            false
        }
        Val::Vec(handle) => heap.vecs.get(*handle)?.is_empty(),
        Val::Map(handle) => heap.maps.get(*handle)?.is_empty(),
        Val::EmptyString => true,
        Val::String(handle) => heap.strings.get(*handle)?.is_empty(),
        _ => {
            return Err(VmErrorKind::InvalidType {
                expected: "list, vec, map, or string",
                actual: *val,
            });
        }
    };
    Ok(Val::Bool(is_empty))
}

fn first_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Nil => Ok(Val::Nil),
        Val::Pair(handle) => Ok(heap.pairs.get(*handle)?.car),
        Val::Vec(handle) => Ok(heap.vecs.get(*handle)?.first().cloned().unwrap_or(Val::Nil)),
        _ => Err(VmErrorKind::InvalidType {
            expected: "list or vec",
            actual: *val,
        }),
    }
}

fn last_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Nil => Ok(Val::Nil),
        Val::Pair(_) => {
            let mut last = Val::Nil;
            for_each_list_elem(val, &heap.pairs, "list or vec", |elem| last = *elem)?;
            Ok(last)
        }
        Val::Vec(handle) => Ok(heap.vecs.get(*handle)?.last().cloned().unwrap_or(Val::Nil)),
        _ => Err(VmErrorKind::InvalidType {
            expected: "list or vec",
            actual: *val,
        }),
    }
}

fn rest_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Nil => Ok(Val::Nil),
        Val::Pair(handle) => Ok(heap.pairs.get(*handle)?.cdr),
        Val::Vec(handle) => {
            let tail = heap.vecs.get(*handle)?.get(1..).unwrap_or(&[]).to_vec();
            Ok(Val::Vec(heap.vecs.insert(tail)?))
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

    let Val::Pair(mut slow) = *collection else {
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
        match &pair.cdr {
            Val::Nil => {
                return Err(VmErrorKind::IndexOutOfBounds { index, len: steps });
            }
            Val::Pair(next) => fast = *next,
            _ => {
                return Err(VmErrorKind::InvalidType {
                    expected: "list, vec, or string",
                    actual: *collection,
                });
            }
        }
        if advance_slow && let Val::Pair(next) = &pairs.get(slow)?.cdr {
            slow = *next;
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
    match collection {
        Val::Nil => Err(VmErrorKind::IndexOutOfBounds { index, len: 0 }),
        Val::Pair(_) => nth_list(collection, &heap.pairs, index),
        Val::Vec(handle) => {
            let items = heap.vecs.get(*handle)?;
            let elem_index = checked_index(index, items.len())?;
            Ok(items[elem_index])
        }
        Val::EmptyString => Err(VmErrorKind::IndexOutOfBounds { index, len: 0 }),
        Val::String(handle) => {
            let text = heap.strings.get(*handle)?;
            let byte_offset = checked_index(index, text.len())?;
            let Some(tail) = text.get(byte_offset..) else {
                std::hint::cold_path();
                return Err(VmErrorKind::InvalidValue {
                    expected: "UTF-8 character boundary",
                    actual: Val::Int(index),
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
            Ok(Val::String(heap.strings.insert(ch_str)?))
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "list, vec, or string",
            actual: *collection,
        }),
    }
}

fn concat_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let Some((first, rest)) = args.split_first() else {
        return Ok(Val::Nil);
    };
    match first {
        Val::Vec(first_handle) => {
            let mut result = heap.vecs.get(*first_handle)?.clone();
            for arg in rest {
                let vec = arg.try_as_vec(&heap.vecs)?;
                result.extend(vec.iter().cloned());
            }
            Ok(Val::Vec(heap.vecs.insert(result)?))
        }
        Val::Nil | Val::Pair(_) => {
            let mut result = Vec::new();
            for arg in args {
                for_each_list_elem(arg, &heap.pairs, "list", |elem| result.push(*elem))?;
            }
            Ok(Val::list(&mut heap.pairs, result)?)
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
        assert_eq!(vm.eval_str("(len (list))"), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str("(len (list 1 2 3))"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str("(len (vec))"), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str("(len (vec 1 2 3))"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str("(len (map))"), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str("(len (map #:a 1 #:b 2))"), Ok(Val::Int(2)));
        assert_eq!(vm.eval_str(r#"(len "")"#), Ok(Val::Int(0)));
        assert_eq!(vm.eval_str(r#"(len "héllo 🐙")"#), Ok(Val::Int(11)));
    }

    #[test]
    fn collection_length_on_non_collection_returns_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(len 123)"),
            VmErrorKind::InvalidType {
                expected: "list, vec, map, or string",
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
        assert_eq!(vm.eval_str("(empty? (map))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(empty? (map #:a 1))"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str(r#"(empty? "")"#), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str(r#"(empty? "a")"#), Ok(Val::Bool(false)));
    }

    #[test]
    fn empty_predicate_on_non_collection_returns_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(empty? 123)"),
            VmErrorKind::InvalidType {
                expected: "list, vec, map, or string",
                actual: Val::Int(123),
            }
        );
    }

    #[test]
    fn first_returns_head_or_nil_for_empty_collection() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(first (list 10 20 30))"), Ok(Val::Int(10)));
        assert_eq!(vm.eval_str("(first (list))"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("(first (vec 10 20 30))"), Ok(Val::Int(10)));
        assert_eq!(vm.eval_str("(first (vec))"), Ok(Val::Nil));
    }

    #[test]
    fn last_returns_final_element_or_nil_for_empty_collection() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(last (list 10 20 30))"), Ok(Val::Int(30)));
        assert_eq!(vm.eval_str("(last (list))"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("(last (vec 10 20 30))"), Ok(Val::Int(30)));
        assert_eq!(vm.eval_str("(last (vec))"), Ok(Val::Nil));
    }

    #[test]
    fn rest_returns_tail_copy_or_empty_collection() {
        let mut vm = Vm::new();
        let rest = vm.eval_str("(rest (list 10 20 30))").unwrap();
        assert_eq!(rest.formatted(vm.heap()).to_string(), "(20 30)");
        assert_eq!(vm.eval_str("(rest (list 10))"), Ok(Val::Nil));
        assert_eq!(vm.eval_str("(rest (list))"), Ok(Val::Nil));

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
        assert_eq!(vm.eval_str("(concat)"), Ok(Val::Nil));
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
                actual: Val::Int(2),
            }
        );
        assert_vm_err!(
            vm.eval_str("(concat (list 1) (vec 2))"),
            matches VmErrorKind::InvalidType {
                expected: "list",
                actual: Val::Vec(_),
            }
        );
        let err = vm.eval_str("(concat (vec 1) (list 2))").unwrap_err();
        assert_vm_err!(
            Err::<Val, _>(err),
            matches VmErrorKind::InvalidType {
                expected: "vec",
                actual: Val::Pair(_),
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
        let Val::String(ch_handle) = vm.eval_str(r#"(nth "héllo 🐙" 1)"#).unwrap() else {
            panic!("expected string");
        };
        assert_eq!(
            vm.heap().strings.get(ch_handle).map(SmolStr::as_str),
            Ok("é")
        );
        let Val::String(ch_handle) = vm.eval_str(r#"(nth "héllo 🐙" 7)"#).unwrap() else {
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
                actual: Val::Int(2),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(nth "héllo 🐙" 8)"#),
            VmErrorKind::InvalidValue {
                expected: "UTF-8 character boundary",
                actual: Val::Int(8),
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
                actual: Val::String(handle),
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
                actual: Val::Pair(_),
            }
        );
        assert_vm_err!(
            vm.eval_str("(last (cons 1 2))"),
            matches VmErrorKind::InvalidType {
                expected: "list or vec",
                actual: Val::Pair(_),
            }
        );
        assert_vm_err!(
            vm.eval_str("(nth (cons 1 2) 1)"),
            matches VmErrorKind::InvalidType {
                expected: "list, vec, or string",
                actual: Val::Pair(_),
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
