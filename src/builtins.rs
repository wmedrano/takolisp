use std::fmt::Write as _;

use crate::{
    Module,
    error::VmErrorKind,
    val::{Val, function::NativeFunction},
};

mod collection;
mod io;
mod math;
mod pair;
mod string;
mod types;
mod vec;

pub use collection::*;
pub use io::*;
pub use math::*;
pub use pair::*;
pub use string::*;
pub use types::*;
pub use vec::*;

const BUILTINS: &[(&str, &NativeFunction)] = &[
    // Math, comparisons, and equality
    ("+", &PLUS_FN),
    ("-", &MINUS_FN),
    ("*", &MULTIPLY_FN),
    ("/", &DIVIDE_FN),
    ("mod", &MOD_FN),
    ("abs", &ABS_FN),
    ("min", &MIN_FN),
    ("max", &MAX_FN),
    ("<", &LESS_THAN_FN),
    (">", &GREATER_THAN_FN),
    ("<=", &LESS_THAN_OR_EQUAL_FN),
    (">=", &GREATER_THAN_OR_EQUAL_FN),
    ("=", &EQUAL_FN),
    ("!=", &NOT_EQUAL_FN),
    ("eq?", &EQ_FN),
    ("not", &NOT_FN),
    // Pairs, lists, vecs, and polymorphic collections
    ("cons", &CONS_FN),
    ("car", &CAR_FN),
    ("cdr", &CDR_FN),
    ("set-car!", &SET_CAR_FN),
    ("set-cdr!", &SET_CDR_FN),
    ("list", &LIST_FN),
    ("vec", &VEC_FN),
    ("vec-push!", &VEC_PUSH_FN),
    ("vec-pop!", &VEC_POP_FN),
    ("vec-set!", &VEC_SET_FN),
    ("vec-clear!", &VEC_CLEAR_FN),
    ("len", &LEN_FN),
    ("empty?", &EMPTY_FN),
    ("first", &FIRST_FN),
    ("last", &LAST_FN),
    ("rest", &REST_FN),
    ("nth", &NTH_FN),
    ("concat", &CONCAT_FN),
    // Strings
    ("str-slice", &STR_SLICE_FN),
    ("str-split", &STR_SPLIT_FN),
    ("str-contains?", &STR_CONTAINS_FN),
    ("str-trim", &STR_TRIM_FN),
    // Type predicates and conversions
    ("nil?", &IS_NIL_FN),
    ("bool?", &IS_BOOL_FN),
    ("int?", &IS_INT_FN),
    ("float?", &IS_FLOAT_FN),
    ("number?", &IS_NUMBER_FN),
    ("string?", &IS_STRING_FN),
    ("symbol?", &IS_SYMBOL_FN),
    ("pair?", &IS_PAIR_FN),
    ("list?", &IS_LIST_FN),
    ("vec?", &IS_VEC_FN),
    ("fn?", &IS_FN_FN),
    ("type-of", &TYPE_OF_FN),
    ("str", &STR_FN),
    ("int", &INT_FN),
    ("float", &FLOAT_FN),
    // I/O
    ("print", &PRINT_FN),
    ("println", &PRINTLN_FN),
];

pub fn register(module: &mut Module) {
    for &(name, func) in BUILTINS {
        module.insert(name, Val::NativeFunction(func));
    }
}

pub(crate) fn exact_args<const N: usize>(args: &[Val]) -> Result<&[Val; N], VmErrorKind> {
    if args.len() < N {
        return Err(VmErrorKind::MissingArgument);
    }
    args.try_into().map_err(|_| VmErrorKind::TooManyArguments)
}

pub(crate) fn expect_int(value: &Val) -> Result<i64, VmErrorKind> {
    match value {
        Val::Int(n) => Ok(*n),
        _ => Err(VmErrorKind::InvalidType {
            expected: "int",
            actual: value.clone(),
        }),
    }
}

pub(crate) fn expect_str(value: &Val) -> Result<&str, VmErrorKind> {
    match value {
        Val::String(s) => Ok(s.as_ref()),
        _ => Err(VmErrorKind::InvalidType {
            expected: "string",
            actual: value.clone(),
        }),
    }
}

pub(crate) fn write_val_unquoted(out: &mut String, value: &Val) {
    match value {
        Val::String(s) => out.push_str(s),
        _ => {
            let _ = write!(out, "{value}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_builtins_have_matching_docstrings() {
        for &(name, func) in BUILTINS {
            let doc = func.docstring();
            assert!(!doc.is_empty(), "builtin `{name}` has an empty docstring");
            let first_line = doc.lines().next().unwrap_or("");
            assert!(
                first_line.starts_with(&format!("({name} ")) || first_line == format!("({name})"),
                "builtin `{name}` docstring should start with usage signature, got: {first_line:?}"
            );
            assert!(
                doc.lines()
                    .nth(1)
                    .is_some_and(|line| !line.trim().is_empty()),
                "builtin `{name}` docstring should include a description line"
            );
        }
    }
}
