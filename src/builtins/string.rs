use smol_str::SmolStr;

use crate::{
    Heap,
    builtins::exact_args,
    error::VmErrorKind,
    val::{Val, function::NativeFunction},
};

pub static STR_SLICE_FN: NativeFunction = NativeFunction::new(
    "str-slice",
    str_slice_fn,
    "(str-slice s start [end])\nReturn the substring of s from UTF-8 byte offset start to end (defaulting to the end of s).",
);
pub static STR_SPLIT_FN: NativeFunction = NativeFunction::new(
    "str-split",
    str_split_fn,
    "(str-split s sep)\nSplit s by sep into a list of strings (an empty sep splits into individual characters).",
);
pub static STR_CONTAINS_FN: NativeFunction = NativeFunction::new(
    "str-contains?",
    str_contains_fn,
    "(str-contains? s substr)\nReturn #true if s contains substr.",
);
pub static STR_TRIM_FN: NativeFunction = NativeFunction::new(
    "str-trim",
    str_trim_fn,
    "(str-trim s)\nReturn s with leading and trailing whitespace removed.",
);

fn checked_slice_bound(index: i64, len: usize) -> Result<usize, VmErrorKind> {
    usize::try_from(index)
        .ok()
        .filter(|&i| i <= len)
        .ok_or_else(|| {
            std::hint::cold_path();
            VmErrorKind::IndexOutOfBounds { index, len }
        })
}

fn str_slice_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let (s_val, start_val, end_val) = match args {
        [] | [_] => return Err(VmErrorKind::MissingArgument),
        [s, start] => (s, start, None),
        [s, start, end] => (s, start, Some(end)),
        _ => return Err(VmErrorKind::TooManyArguments),
    };

    let s = s_val.try_as_smol_str(&heap.strings)?;
    let start = start_val.try_as_int()?;
    let end = end_val.map(Val::try_as_int).transpose()?;

    let byte_len = s.len();
    let start_idx = checked_slice_bound(start, byte_len)?;
    let end_idx = match end {
        Some(end) => checked_slice_bound(end, byte_len)?,
        None => byte_len,
    };

    if start_idx > end_idx {
        std::hint::cold_path();
        return Err(VmErrorKind::InvalidValue {
            expected: "start <= end",
            actual: Val::Int(start),
        });
    }

    if !s.is_char_boundary(start_idx) {
        std::hint::cold_path();
        return Err(VmErrorKind::InvalidValue {
            expected: "UTF-8 character boundary",
            actual: Val::Int(start),
        });
    }

    if let Some(end) = end
        && !s.is_char_boundary(end_idx)
    {
        std::hint::cold_path();
        return Err(VmErrorKind::InvalidValue {
            expected: "UTF-8 character boundary",
            actual: Val::Int(end),
        });
    }

    let slice = SmolStr::new(&s[start_idx..end_idx]);
    Ok(Val::String(heap.strings.insert(slice)?))
}

fn str_split_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [s_val, sep_val] = exact_args::<2>(args)?;
    let s = s_val.try_as_smol_str(&heap.strings)?.clone();
    let sep = sep_val.try_as_smol_str(&heap.strings)?.clone();

    let mut list = Val::Nil;
    let mut sep_chars = sep.chars();
    match (sep_chars.next(), sep_chars.next()) {
        (None, _) => {
            let mut buf = [0u8; 4];
            for ch in s.chars().rev() {
                let handle = heap
                    .strings
                    .insert(SmolStr::new(ch.encode_utf8(&mut buf)))?;
                list = Val::pair(&mut heap.pairs, Val::String(handle), list)?;
            }
        }
        (Some(ch), None) => {
            for part in s.rsplit(ch) {
                let handle = heap.strings.insert(SmolStr::new(part))?;
                list = Val::pair(&mut heap.pairs, Val::String(handle), list)?;
            }
        }
        (Some(_), Some(_)) => {
            let raw_parts: Vec<&str> = s.split(sep.as_str()).collect();
            for part in raw_parts.into_iter().rev() {
                let handle = heap.strings.insert(SmolStr::new(part))?;
                list = Val::pair(&mut heap.pairs, Val::String(handle), list)?;
            }
        }
    }
    Ok(list)
}

fn str_contains_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [haystack_val, needle_val] = exact_args::<2>(args)?;
    let haystack = haystack_val.try_as_smol_str(&heap.strings)?;
    let needle = needle_val.try_as_smol_str(&heap.strings)?;
    Ok(Val::Bool(haystack.contains(needle.as_str())))
}

fn str_trim_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [s_val] = exact_args::<1>(args)?;
    let s = s_val.try_as_smol_str(&heap.strings)?;
    let trimmed = SmolStr::new(s.trim());
    Ok(Val::String(heap.strings.insert(trimmed)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};

    fn eval_string(vm: &mut Vm, source: &str) -> String {
        let Val::String(handle) = vm.eval_str(source).unwrap() else {
            panic!("expected string for {source}");
        };
        vm.heap().strings.get(handle).unwrap().to_string()
    }

    #[test]
    fn string_slice_extracts_byte_indexed_substring() {
        let mut vm = Vm::new();
        assert_eq!(eval_string(&mut vm, r#"(str-slice "hello" 1 4)"#), "ell");
        assert_eq!(eval_string(&mut vm, r#"(str-slice "hello" 2)"#), "llo");
        assert_eq!(eval_string(&mut vm, r#"(str-slice "hello" 5 5)"#), "");
        assert_eq!(
            eval_string(&mut vm, r#"(str-slice "héllo 🐙" 1 11)"#),
            "éllo 🐙"
        );
        assert_eq!(eval_string(&mut vm, r#"(str-slice "héllo 🐙" 1 3)"#), "é");
        assert_eq!(eval_string(&mut vm, r#"(str-slice "héllo 🐙" 7)"#), "🐙");
    }

    #[test]
    fn string_slice_out_of_bounds_returns_index_out_of_bounds_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str(r#"(str-slice "hello" -1)"#),
            VmErrorKind::IndexOutOfBounds { index: -1, len: 5 }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str-slice "hello" 0 6)"#),
            VmErrorKind::IndexOutOfBounds { index: 6, len: 5 }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str-slice "héllo 🐙" 0 12)"#),
            VmErrorKind::IndexOutOfBounds { index: 12, len: 11 }
        );
    }

    #[test]
    fn string_slice_with_non_char_boundary_returns_invalid_value_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str(r#"(str-slice "héllo 🐙" 2)"#),
            VmErrorKind::InvalidValue {
                expected: "UTF-8 character boundary",
                actual: Val::Int(2),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str-slice "héllo 🐙" 0 2)"#),
            VmErrorKind::InvalidValue {
                expected: "UTF-8 character boundary",
                actual: Val::Int(2),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(str-slice "héllo 🐙" 0 8)"#),
            VmErrorKind::InvalidValue {
                expected: "UTF-8 character boundary",
                actual: Val::Int(8),
            }
        );
    }

    #[test]
    fn string_slice_with_start_greater_than_end_returns_invalid_value_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str(r#"(str-slice "hello" 4 2)"#),
            VmErrorKind::InvalidValue {
                expected: "start <= end",
                actual: Val::Int(4),
            }
        );
    }

    #[test]
    fn string_slice_with_too_few_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str(r#"(str-slice "hello")"#),
            VmErrorKind::MissingArgument
        );
    }

    #[test]
    fn string_slice_with_too_many_args_returns_too_many_arguments_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str(r#"(str-slice "hello" 0 1 2)"#),
            VmErrorKind::TooManyArguments
        );
    }

    #[test]
    fn string_split_breaks_string_at_delimiter() {
        let mut vm = Vm::new();
        let val = vm.eval_str(r#"(str-split "a,b,c" ",")"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), r#"("a" "b" "c")"#);
        let val = vm.eval_str(r#"(str-split "abc" "-")"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), r#"("abc")"#);
        let val = vm.eval_str(r#"(str-split "aaa" "aa")"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), r#"("" "a")"#);
    }

    #[test]
    fn string_split_with_empty_separator_returns_characters_or_nil_for_empty() {
        let mut vm = Vm::new();
        let val = vm.eval_str(r#"(str-split "hé" "")"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), r#"("h" "é")"#);
        let val = vm.eval_str(r#"(str-split "" "")"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), "nil");
    }

    #[test]
    fn string_contains_reports_substring_presence() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(r#"(str-contains? "takolisp" "lisp")"#),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval_str(r#"(str-contains? "takolisp" "scheme")"#),
            Ok(Val::Bool(false))
        );
    }

    #[test]
    fn string_trim_strips_surrounding_whitespace() {
        let mut vm = Vm::new();
        assert_eq!(
            eval_string(&mut vm, r#"(str-trim "  hello \n\t ")"#),
            "hello"
        );
    }

    #[test]
    fn string_trim_with_non_string_returns_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(str-trim 42)"),
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::Int(42),
            }
        );
    }
}
