use crate::{
    builtins::{exact_args, expect_int, expect_str},
    val::{Val, VmErrorKind, function::NativeFunction},
};

pub static STR_SLICE_FN: NativeFunction = NativeFunction::new(
    "str-slice",
    str_slice_fn,
    "(str-slice s start [end])\nReturn the substring of s from character index start to end (defaulting to the end of s).",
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
        .ok_or(VmErrorKind::IndexOutOfBounds { index, len })
}

fn str_slice_fn(args: &[Val]) -> Result<Val, VmErrorKind> {
    let (s_val, start_val, end_val) = match args {
        [] | [_] => return Err(VmErrorKind::MissingArgument),
        [s, start] => (s, start, None),
        [s, start, end] => (s, start, Some(end)),
        _ => return Err(VmErrorKind::TooManyArguments),
    };

    let s = expect_str(s_val)?;
    let start = expect_int(start_val)?;
    let end = end_val.map(expect_int).transpose()?;

    let char_len = s.chars().count();
    let start_idx = checked_slice_bound(start, char_len)?;
    let end_idx = match end {
        Some(end) => checked_slice_bound(end, char_len)?,
        None => char_len,
    };

    if start_idx > end_idx {
        return Err(VmErrorKind::InvalidValue {
            expected: "start <= end",
            actual: Val::Int(start),
        });
    }

    let start_byte = s.char_indices().nth(start_idx).map_or(s.len(), |(b, _)| b);
    let end_byte = s.char_indices().nth(end_idx).map_or(s.len(), |(b, _)| b);
    Ok(Val::String(s[start_byte..end_byte].into()))
}

fn str_split_fn(args: &[Val]) -> Result<Val, VmErrorKind> {
    let [s_val, sep_val] = exact_args::<2>(args)?;
    let s = expect_str(s_val)?;
    let sep = expect_str(sep_val)?;

    let parts: Vec<Val> = if sep.is_empty() {
        s.chars()
            .map(|ch| Val::String(ch.to_string().into()))
            .collect()
    } else {
        s.split(sep).map(|part| Val::String(part.into())).collect()
    };
    Ok(Val::list(parts))
}

fn str_contains_fn(args: &[Val]) -> Result<Val, VmErrorKind> {
    let [haystack_val, needle_val] = exact_args::<2>(args)?;
    let haystack = expect_str(haystack_val)?;
    let needle = expect_str(needle_val)?;
    Ok(Val::Bool(haystack.contains(needle)))
}

fn str_trim_fn(args: &[Val]) -> Result<Val, VmErrorKind> {
    let [s_val] = exact_args::<1>(args)?;
    let s = expect_str(s_val)?;
    Ok(Val::String(s.trim().into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vm;

    #[test]
    fn str_slice_uses_char_indices_and_validates_bounds() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(r#"(str-slice "hello" 1 4)"#),
            Ok(Val::String("ell".into()))
        );
        assert_eq!(
            vm.eval_str(r#"(str-slice "hello" 2)"#),
            Ok(Val::String("llo".into()))
        );
        assert_eq!(
            vm.eval_str(r#"(str-slice "hello" 5 5)"#),
            Ok(Val::String("".into()))
        );
        assert_eq!(
            vm.eval_str(r#"(str-slice "héllo 🐙" 1 7)"#),
            Ok(Val::String("éllo 🐙".into()))
        );
        assert_eq!(
            vm.eval_str(r#"(str-slice "hello" -1)"#).unwrap_err().kind(),
            &VmErrorKind::IndexOutOfBounds { index: -1, len: 5 }
        );
        assert_eq!(
            vm.eval_str(r#"(str-slice "hello" 0 6)"#)
                .unwrap_err()
                .kind(),
            &VmErrorKind::IndexOutOfBounds { index: 6, len: 5 }
        );
        assert_eq!(
            vm.eval_str(r#"(str-slice "hello" 4 2)"#)
                .unwrap_err()
                .kind(),
            &VmErrorKind::InvalidValue {
                expected: "start <= end",
                actual: Val::Int(4),
            }
        );
        assert_eq!(
            vm.eval_str(r#"(str-slice "hello")"#).unwrap_err().kind(),
            &VmErrorKind::MissingArgument
        );
        assert_eq!(
            vm.eval_str(r#"(str-slice "hello" 0 1 2)"#)
                .unwrap_err()
                .kind(),
            &VmErrorKind::TooManyArguments
        );
    }

    #[test]
    fn str_split_handles_delimiters_and_empty_separator() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(r#"(str-split "a,b,c" ",")"#),
            Ok(Val::list([
                Val::String("a".into()),
                Val::String("b".into()),
                Val::String("c".into()),
            ]))
        );
        assert_eq!(
            vm.eval_str(r#"(str-split "hé" "")"#),
            Ok(Val::list([
                Val::String("h".into()),
                Val::String("é".into()),
            ]))
        );
        assert_eq!(
            vm.eval_str(r#"(str-split "abc" "-")"#),
            Ok(Val::list([Val::String("abc".into())]))
        );
    }

    #[test]
    fn str_contains_and_str_trim_work() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(r#"(str-contains? "takolisp" "lisp")"#),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval_str(r#"(str-contains? "takolisp" "scheme")"#),
            Ok(Val::Bool(false))
        );
        assert_eq!(
            vm.eval_str(r#"(str-trim "  hello \n\t ")"#),
            Ok(Val::String("hello".into()))
        );
        assert_eq!(
            vm.eval_str("(str-trim 42)").unwrap_err().kind(),
            &VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::Int(42),
            }
        );
    }
}
