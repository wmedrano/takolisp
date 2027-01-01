use smol_str::{SmolStr, SmolStrBuilder};

use crate::{
    Heap, Module, ModuleSource,
    builtins::{collection::try_for_each_list_elem, exact_args},
    error::{OptionExt, VmErrorKind},
    val::{ShortStr, Val, ValRepr, function::NativeFunction},
};

pub(super) static SLICE_FN: NativeFunction = NativeFunction::new(
    "slice",
    slice_fn,
    "(slice s start [end])\nReturn the substring of s from UTF-8 byte offset start to end (defaulting to the end of s).",
);
pub(super) static SPLIT_FN: NativeFunction = NativeFunction::new(
    "split",
    split_fn,
    "(split s sep)\nSplit s by sep into a list of strings (an empty sep splits into individual characters).",
);
pub(super) static JOIN_FN: NativeFunction = NativeFunction::new(
    "join",
    join_fn,
    "(join parts sep)\nJoin a list or vec of strings with sep between each element.",
);
pub(super) static REPLACE_FN: NativeFunction = NativeFunction::new(
    "replace",
    replace_fn,
    "(replace s from to)\nReturn a new string with all occurrences of from in s replaced by to.",
);
pub(super) static CONTAINS_FN: NativeFunction = NativeFunction::new(
    "contains?",
    contains_fn,
    "(contains? s substr)\nReturn #true if s contains substr.",
);
pub(super) static TRIM_FN: NativeFunction = NativeFunction::new(
    "trim",
    trim_fn,
    "(trim s)\nReturn s with leading and trailing whitespace removed.",
);

pub(crate) const BUILTINS: &[&NativeFunction] = &[
    &SLICE_FN,
    &SPLIT_FN,
    &JOIN_FN,
    &REPLACE_FN,
    &CONTAINS_FN,
    &TRIM_FN,
];

pub(crate) fn register(heap: &mut Heap) -> Module {
    Module::new(ModuleSource::STR)
        .with_functions(&mut heap.symbols, BUILTINS.iter().copied())
        .with_frozen(true)
}

fn checked_slice_bound(index: i64, len: usize) -> Result<usize, Box<VmErrorKind>> {
    usize::try_from(index)
        .ok()
        .filter(|&i| i <= len)
        .ok_or_cold(|| VmErrorKind::IndexOutOfBounds { index, len }.boxed())
}

fn slice_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let (text_val, start_val, end_val) = match args {
        [] | [_] => return Err(VmErrorKind::MissingArgument.boxed()),
        [text, start] => (text, start, None),
        [text, start, end] => (text, start, Some(end)),
        _ => return Err(VmErrorKind::TooManyArguments.boxed()),
    };

    let text = text_val.try_as_str(heap)?;
    let start = start_val.try_as_int()?;
    let end = end_val.map(Val::try_as_int).transpose()?;

    let byte_len = text.len();
    let start_byte = checked_slice_bound(start, byte_len)?;
    let end_byte = match end {
        Some(end_i64) => checked_slice_bound(end_i64, byte_len)?,
        None => byte_len,
    };

    if start_byte > end_byte {
        std::hint::cold_path();
        return Err(VmErrorKind::InvalidValue {
            expected: "start <= end",
            actual: Val::int(start),
        }
        .boxed());
    }

    if !text.is_char_boundary(start_byte) {
        std::hint::cold_path();
        return Err(VmErrorKind::InvalidValue {
            expected: "UTF-8 character boundary",
            actual: Val::int(start),
        }
        .boxed());
    }

    if let Some(end_i64) = end
        && !text.is_char_boundary(end_byte)
    {
        std::hint::cold_path();
        return Err(VmErrorKind::InvalidValue {
            expected: "UTF-8 character boundary",
            actual: Val::int(end_i64),
        }
        .boxed());
    }

    if start_byte == 0 && end_byte == byte_len {
        return Ok(*text_val);
    }

    let slice = SmolStr::new(&text[start_byte..end_byte]);
    Ok(heap.alloc_string(slice)?)
}

fn split_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [text_val, sep_val] = exact_args::<2>(args)?;
    let text = text_val.try_as_smol_str(heap)?;
    let sep = sep_val.try_as_smol_str(heap)?;

    let mut list = Val::NIL;
    let mut sep_chars = sep.chars();
    match (sep_chars.next(), sep_chars.next()) {
        (None, _) => {
            let mut utf8_buf = [0u8; 4];
            for ch in text.chars().rev() {
                let ch_short = ShortStr::try_new(ch.encode_utf8(&mut utf8_buf)).unwrap();
                list = heap.alloc_pair(Val::short_string(ch_short), list)?;
            }
        }
        (Some(ch), None) => {
            for part in text.rsplit(ch) {
                let part_val = heap.alloc_string(part)?;
                list = heap.alloc_pair(part_val, list)?;
            }
        }
        (Some(_), Some(_)) => {
            let raw_parts: Vec<&str> = text.split(sep.as_str()).collect();
            for part in raw_parts.into_iter().rev() {
                let part_val = heap.alloc_string(part)?;
                list = heap.alloc_pair(part_val, list)?;
            }
        }
    }
    Ok(list)
}

fn join_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [parts_val, sep_val] = exact_args::<2>(args)?;
    let sep = sep_val.try_as_str(heap)?;
    let mut out = SmolStrBuilder::new();
    let mut is_first = true;
    match parts_val.repr() {
        ValRepr::Nil => {}
        ValRepr::Pair(_) => {
            try_for_each_list_elem(parts_val, &heap.pairs, "list or vec", |elem| {
                let part = elem.try_as_str(heap)?;
                if !is_first {
                    out.push_str(sep);
                }
                is_first = false;
                out.push_str(part);
                Ok(())
            })?;
        }
        ValRepr::Vec(handle) => {
            let items = heap.vecs.get(handle)?;
            for elem in items {
                let part = elem.try_as_str(heap)?;
                if !is_first {
                    out.push_str(sep);
                }
                is_first = false;
                out.push_str(part);
            }
        }
        _ => {
            return Err(VmErrorKind::InvalidType {
                expected: "list or vec",
                actual: *parts_val,
            }
            .boxed());
        }
    }
    Ok(heap.alloc_string(out.finish())?)
}

fn replace_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [text_val, from_val, to_val] = exact_args::<3>(args)?;
    let text = text_val.try_as_str(heap)?;
    let from = from_val.try_as_str(heap)?;
    let to = to_val.try_as_str(heap)?;

    let mut matches = text.match_indices(from).peekable();
    if matches.peek().is_none() {
        return Ok(*text_val);
    }

    let mut out = SmolStrBuilder::new();
    let mut last_end = 0;
    for (start, part) in matches {
        out.push_str(&text[last_end..start]);
        out.push_str(to);
        last_end = start + part.len();
    }
    out.push_str(&text[last_end..]);
    Ok(heap.alloc_string(out.finish())?)
}

fn contains_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [haystack_val, needle_val] = exact_args::<2>(args)?;
    let haystack = haystack_val.try_as_str(heap)?;
    let needle = needle_val.try_as_str(heap)?;
    Ok(Val::bool(haystack.contains(needle)))
}

fn trim_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [text_val] = exact_args::<1>(args)?;
    let text = text_val.try_as_str(heap)?;
    let trimmed = text.trim();
    if trimmed.len() == text.len() {
        return Ok(*text_val);
    }
    let trimmed = SmolStr::new(trimmed);
    Ok(heap.alloc_string(trimmed)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};

    fn eval_string(vm: &mut Vm, source: &str) -> String {
        let val = vm.eval_str(source).unwrap();
        val.try_as_str(vm.heap())
            .unwrap_or_else(|_| panic!("expected string for {source}"))
            .to_string()
    }

    #[test]
    fn importing_str_with_default_and_explicit_alias_resolves_functions_alongside_global_str() {
        let mut vm = Vm::new();
        vm.eval_str("(import str) (import str as s)").unwrap();
        assert_eq!(eval_string(&mut vm, r#"(str "a" 1)"#), "a1");
        assert_eq!(eval_string(&mut vm, r#"(str.trim "  hi  ")"#), "hi");
        assert_eq!(eval_string(&mut vm, r#"(s.slice "hello" 1 4)"#), "ell");
    }

    #[test]
    fn string_slice_extracts_byte_indexed_substring() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_eq!(eval_string(&mut vm, r#"(str.slice "hello" 1 4)"#), "ell");
        assert_eq!(eval_string(&mut vm, r#"(str.slice "hello" 2)"#), "llo");
        assert_eq!(eval_string(&mut vm, r#"(str.slice "hello" 5 5)"#), "");
        assert_eq!(
            eval_string(&mut vm, r#"(str.slice "héllo 🐙" 1 11)"#),
            "éllo 🐙"
        );
        assert_eq!(eval_string(&mut vm, r#"(str.slice "héllo 🐙" 1 3)"#), "é");
        assert_eq!(eval_string(&mut vm, r#"(str.slice "héllo 🐙" 7)"#), "🐙");
    }

    #[test]
    fn string_slice_out_of_bounds_returns_index_out_of_bounds_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_vm_err!(
            vm.eval_str(r#"(str.slice "hello" -1)"#),
            VmErrorKind::IndexOutOfBounds { index: -1, len: 5 }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.slice "hello" 0 6)"#),
            VmErrorKind::IndexOutOfBounds { index: 6, len: 5 }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.slice "héllo 🐙" 0 12)"#),
            VmErrorKind::IndexOutOfBounds { index: 12, len: 11 }
        );
    }

    #[test]
    fn string_slice_with_non_char_boundary_returns_invalid_value_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_vm_err!(
            vm.eval_str(r#"(str.slice "héllo 🐙" 2)"#),
            VmErrorKind::InvalidValue {
                expected: "UTF-8 character boundary",
                actual: Val::int(2),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.slice "héllo 🐙" 0 2)"#),
            VmErrorKind::InvalidValue {
                expected: "UTF-8 character boundary",
                actual: Val::int(2),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.slice "héllo 🐙" 0 8)"#),
            VmErrorKind::InvalidValue {
                expected: "UTF-8 character boundary",
                actual: Val::int(8),
            }
        );
    }

    #[test]
    fn string_slice_with_start_greater_than_end_returns_invalid_value_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_vm_err!(
            vm.eval_str(r#"(str.slice "hello" 4 2)"#),
            VmErrorKind::InvalidValue {
                expected: "start <= end",
                actual: Val::int(4),
            }
        );
    }

    #[test]
    fn string_slice_with_wrong_arity_returns_argument_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_vm_err!(vm.eval_str("(str.slice)"), VmErrorKind::MissingArgument);
        assert_vm_err!(
            vm.eval_str(r#"(str.slice "hello")"#),
            VmErrorKind::MissingArgument
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.slice "hello" 0 1 2)"#),
            VmErrorKind::TooManyArguments
        );
    }

    #[test]
    fn string_split_breaks_string_at_delimiter() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        let val = vm.eval_str(r#"(str.split "a,b,c" ",")"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), r#"("a" "b" "c")"#);
        let val = vm.eval_str(r#"(str.split "abc" "-")"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), r#"("abc")"#);
        let val = vm.eval_str(r#"(str.split "aaa" "aa")"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), r#"("" "a")"#);
    }

    #[test]
    fn string_split_with_empty_separator_returns_characters_or_nil_for_empty() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        let val = vm.eval_str(r#"(str.split "hé" "")"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), r#"("h" "é")"#);
        let val = vm.eval_str(r#"(str.split "" "")"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), "nil");
    }

    #[test]
    fn string_contains_reports_substring_presence() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_eq!(
            vm.eval_str(r#"(str.contains? "takolisp" "lisp")"#),
            Ok(Val::TRUE)
        );
        assert_eq!(
            vm.eval_str(r#"(str.contains? "takolisp" "scheme")"#),
            Ok(Val::FALSE)
        );
    }

    #[test]
    fn string_trim_strips_surrounding_whitespace() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_eq!(
            eval_string(&mut vm, r#"(str.trim "  hello \n\t ")"#),
            "hello"
        );
    }

    #[test]
    fn string_trim_with_non_string_returns_type_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_vm_err!(
            vm.eval_str("(str.trim 42)"),
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::int(42),
            }
        );
    }

    #[test]
    fn string_join_concatenates_list_and_vec_elements_with_separator() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_eq!(eval_string(&mut vm, r#"(str.join '() ",")"#), "");
        assert_eq!(eval_string(&mut vm, r#"(str.join (vec) ",")"#), "");
        assert_eq!(eval_string(&mut vm, r#"(str.join '("only") ",")"#), "only");
        assert_eq!(
            eval_string(&mut vm, r#"(str.join '("a" "b" "c") ", ")"#),
            "a, b, c"
        );
        assert_eq!(
            eval_string(&mut vm, r#"(str.join (vec "h" "é" "🐙") "")"#),
            "hé🐙"
        );
    }

    #[test]
    fn string_join_with_invalid_args_returns_type_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_vm_err!(
            vm.eval_str(r#"(str.join 42 ",")"#),
            VmErrorKind::InvalidType {
                expected: "list or vec",
                actual: Val::int(42),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.join (cons "a" "b") ",")"#),
            matches VmErrorKind::InvalidType {
                expected: "list or vec",
                actual: Val(ValRepr::Pair(_)),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.join '("a" 1) ",")"#),
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::int(1),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.join (vec "a" 1) ",")"#),
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::int(1),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.join '() 1)"#),
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::int(1),
            }
        );
    }

    #[test]
    fn string_join_with_cyclic_list_returns_invalid_value_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import str) (define p (cons \"a\" '())) (set-cdr! p p)")
            .unwrap();
        assert_vm_err!(
            vm.eval_str(r#"(str.join p ",")"#),
            matches VmErrorKind::InvalidValue {
                expected: "acyclic list",
                actual: Val(ValRepr::Pair(_)),
            }
        );
    }

    #[test]
    fn string_replace_substitutes_all_occurrences() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_eq!(
            eval_string(&mut vm, r#"(str.replace "a-b-c" "-" "::")"#),
            "a::b::c"
        );
        assert_eq!(
            eval_string(&mut vm, r#"(str.replace "hello" "z" "x")"#),
            "hello"
        );
        assert_eq!(
            eval_string(&mut vm, r#"(str.replace "aaa" "aa" "b")"#),
            "ba"
        );
        assert_eq!(
            eval_string(&mut vm, r#"(str.replace "héllo 🐙" "🐙" "tako")"#),
            "héllo tako"
        );
        assert_eq!(
            eval_string(&mut vm, r#"(str.replace "ab" "" "-")"#),
            "-a-b-"
        );
    }

    #[test]
    fn string_replace_with_invalid_args_returns_type_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();
        assert_vm_err!(
            vm.eval_str(r#"(str.replace 1 "a" "b")"#),
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::int(1),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.replace "a" 2 "b")"#),
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::int(2),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str.replace "a" "b" 3)"#),
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::int(3),
            }
        );
    }

    #[test]
    fn string_operations_producing_empty_string_return_sentinel_without_allocating() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();

        let hello = vm.heap_mut().alloc_string("hello").unwrap();
        let spaces = vm.heap_mut().alloc_string("   ").unwrap();
        let comma = vm.heap_mut().alloc_string(",").unwrap();
        let a = vm.heap_mut().alloc_string("a").unwrap();
        let slots_before = vm.heap().strings.slots_count();

        assert_eq!(
            vm.call(
                Val::native_function(&SLICE_FN),
                [hello, Val::int(2), Val::int(2)]
            ),
            Ok(Val::EMPTY_STRING)
        );
        assert_eq!(
            vm.call(Val::native_function(&TRIM_FN), [spaces]),
            Ok(Val::EMPTY_STRING)
        );
        assert_eq!(
            vm.call(Val::native_function(&JOIN_FN), [Val::NIL, comma]),
            Ok(Val::EMPTY_STRING)
        );
        assert_eq!(
            vm.call(Val::native_function(&REPLACE_FN), [a, a, Val::EMPTY_STRING]),
            Ok(Val::EMPTY_STRING)
        );
        let split_result = vm
            .call(Val::native_function(&SPLIT_FN), [comma, comma])
            .unwrap();
        let first = split_result.try_as_pair(vm.heap()).unwrap();
        let second = first.cdr.try_as_pair(vm.heap()).unwrap();
        assert_eq!(first.car, Val::EMPTY_STRING);
        assert_eq!(second.car, Val::EMPTY_STRING);
        assert_eq!(second.cdr, Val::NIL);

        assert_eq!(vm.heap().strings.slots_count(), slots_before);
    }
}
