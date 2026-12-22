use smol_str::SmolStrBuilder;

use crate::{
    Heap,
    builtins::{exact_args, pair::is_proper_list, write_val_unquoted},
    error::VmErrorKind,
    val::{Symbol, Val, function::NativeFunction},
};

pub static IS_NIL_FN: NativeFunction =
    NativeFunction::new("nil?", is_nil_fn, "(nil? val)\nReturn #true if val is nil.");
pub static IS_BOOL_FN: NativeFunction = NativeFunction::new(
    "bool?",
    is_bool_fn,
    "(bool? val)\nReturn #true if val is a boolean.",
);
pub static IS_INT_FN: NativeFunction = NativeFunction::new(
    "int?",
    is_int_fn,
    "(int? val)\nReturn #true if val is an integer.",
);
pub static IS_FLOAT_FN: NativeFunction = NativeFunction::new(
    "float?",
    is_float_fn,
    "(float? val)\nReturn #true if val is a float.",
);
pub static IS_NUMBER_FN: NativeFunction = NativeFunction::new(
    "number?",
    is_number_fn,
    "(number? val)\nReturn #true if val is an integer or float.",
);
pub static IS_STRING_FN: NativeFunction = NativeFunction::new(
    "string?",
    is_string_fn,
    "(string? val)\nReturn #true if val is a string.",
);
pub static IS_SYMBOL_FN: NativeFunction = NativeFunction::new(
    "symbol?",
    is_symbol_fn,
    "(symbol? val)\nReturn #true if val is a symbol.",
);
pub static IS_PAIR_FN: NativeFunction = NativeFunction::new(
    "pair?",
    is_pair_fn,
    "(pair? val)\nReturn #true if val is a pair.",
);
pub static IS_LIST_FN: NativeFunction = NativeFunction::new(
    "list?",
    is_list_fn,
    "(list? val)\nReturn #true if val is a proper list (nil or a finite nil-terminated chain of pairs).",
);
pub static IS_VEC_FN: NativeFunction = NativeFunction::new(
    "vec?",
    is_vec_fn,
    "(vec? val)\nReturn #true if val is a vec.",
);
pub static IS_FN_FN: NativeFunction = NativeFunction::new(
    "fn?",
    is_fn_fn,
    "(fn? val)\nReturn #true if val is a function.",
);
pub static TYPE_OF_FN: NativeFunction = NativeFunction::new(
    "type-of",
    type_of_fn,
    "(type-of val)\nReturn a symbol naming the type of val.",
);
pub static STR_FN: NativeFunction = NativeFunction::new(
    "str",
    str_fn,
    "(str val ...)\nFormat and concatenate all arguments into a string (strings are included unquoted).",
);
pub static INT_FN: NativeFunction = NativeFunction::new(
    "int",
    int_fn,
    "(int val)\nConvert a number (truncating floats toward zero) or numeric string to an integer.",
);
pub static FLOAT_FN: NativeFunction = NativeFunction::new(
    "float",
    float_fn,
    "(float val)\nConvert a number or numeric string to a float.",
);

fn is_nil_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Nil)))
}

fn is_bool_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Bool(_))))
}

fn is_int_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Int(_))))
}

fn is_float_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Float(_))))
}

fn is_number_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Int(_) | Val::Float(_))))
}

fn is_string_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::EmptyString | Val::String(_))))
}

fn is_symbol_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Symbol(_))))
}

fn is_pair_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Pair(_))))
}

fn is_list_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(is_proper_list(val, &heap.pairs)?))
}

fn is_vec_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Vec(_))))
}

fn is_fn_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(
        val,
        Val::NativeFunction(_) | Val::BytecodeFunction(_) | Val::ClosureFunction(_)
    )))
}

fn type_of_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    let sym = match val {
        Val::Nil => Symbol::NIL,
        Val::Undefined => Symbol::UNDEFINED,
        Val::Bool(_) => Symbol::BOOL,
        Val::Int(_) => Symbol::INT,
        Val::Float(_) => Symbol::FLOAT,
        Val::EmptyString | Val::String(_) => Symbol::STRING,
        Val::Symbol(_) => Symbol::SYMBOL,
        Val::Pair(_) => Symbol::PAIR,
        Val::Vec(_) => Symbol::VEC,
        Val::NativeFunction(_) | Val::BytecodeFunction(_) | Val::ClosureFunction(_) => Symbol::FN,
        Val::Custom(handle) => {
            let name = heap.custom.get(*handle)?.type_name();
            heap.symbols.intern(name)
        }
    };
    Ok(Val::Symbol(sym))
}

fn str_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    if args.is_empty() {
        return Ok(Val::EmptyString);
    }
    let mut out = SmolStrBuilder::new();
    for arg in args {
        write_val_unquoted(&mut out, heap, arg);
    }
    Ok(Val::string(&mut heap.strings, out.finish())?)
}

fn int_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Int(n) => Ok(Val::Int(*n)),
        Val::Float(x) => {
            let truncated = x.trunc();
            if !truncated.is_finite() {
                return Err(VmErrorKind::InvalidValue {
                    expected: "finite float",
                    actual: *val,
                });
            }
            if truncated < (i64::MIN as f64) || truncated >= 9_223_372_036_854_775_808.0 {
                return Err(VmErrorKind::IntegerOverflow);
            }
            Ok(Val::Int(truncated as i64))
        }
        Val::EmptyString => Err(VmErrorKind::InvalidValue {
            expected: "integer string",
            actual: *val,
        }),
        Val::String(handle) => {
            let s = heap.strings.get(*handle)?;
            s.trim()
                .parse::<i64>()
                .map(Val::Int)
                .map_err(|_| VmErrorKind::InvalidValue {
                    expected: "integer string",
                    actual: *val,
                })
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "number or string",
            actual: *val,
        }),
    }
}

fn float_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Float(x) => Ok(Val::Float(*x)),
        Val::Int(n) => Ok(Val::Float(*n as f64)),
        Val::EmptyString => Err(VmErrorKind::InvalidValue {
            expected: "float string",
            actual: *val,
        }),
        Val::String(handle) => {
            let s = heap.strings.get(*handle)?;
            s.trim()
                .parse::<f64>()
                .map(Val::Float)
                .map_err(|_| VmErrorKind::InvalidValue {
                    expected: "float string",
                    actual: *val,
                })
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "number or string",
            actual: *val,
        }),
    }
}

#[cfg(test)]
mod tests {
    use smol_str::SmolStr;

    use super::*;
    use crate::{Vm, error::assert_vm_err};

    #[test]
    fn nil_predicate_matches_only_nil() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(nil? (begin))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(nil? #false)"), Ok(Val::Bool(false)));
    }

    #[test]
    fn bool_predicate_matches_only_booleans() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(bool? #false)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(bool? 0)"), Ok(Val::Bool(false)));
    }

    #[test]
    fn int_predicate_matches_only_integers() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(int? 42)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(int? 42.0)"), Ok(Val::Bool(false)));
    }

    #[test]
    fn float_predicate_matches_only_floats() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(float? 42.0)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(float? 42)"), Ok(Val::Bool(false)));
    }

    #[test]
    fn number_predicate_matches_ints_and_floats() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(number? 42)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(number? 42.0)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str(r#"(number? "42")"#), Ok(Val::Bool(false)));
    }

    #[test]
    fn string_predicate_matches_only_strings() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str(r#"(string? "hi")"#), Ok(Val::Bool(true)));
    }

    #[test]
    fn symbol_predicate_matches_only_symbols() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(symbol? (type-of 1))"), Ok(Val::Bool(true)));
    }

    #[test]
    fn pair_predicate_matches_only_pairs() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(pair? (cons 1 2))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(pair? (list 1))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(pair? (list))"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(pair? (vec 1))"), Ok(Val::Bool(false)));
    }

    #[test]
    fn vec_predicate_matches_only_vecs() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(vec? (vec 1))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(vec? 1)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(vec? (list 1))"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(vec? (cons 1 2))"), Ok(Val::Bool(false)));
    }

    #[test]
    fn fn_predicate_matches_all_callable_values() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(fn? +)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(fn? (lambda (x) x))"), Ok(Val::Bool(true)));
        assert_eq!(
            vm.eval_str("(fn? ((lambda (x) (lambda () x)) 1))"),
            Ok(Val::Bool(true))
        );
        assert_eq!(vm.eval_str("(fn? 1)"), Ok(Val::Bool(false)));
    }

    #[test]
    fn type_of_returns_type_symbol_for_each_value_kind() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(type-of (begin))"),
            Ok(Val::Symbol(Symbol::NIL))
        );
        assert_eq!(
            vm.eval_str("(type-of #true)"),
            Ok(Val::Symbol(Symbol::BOOL))
        );
        assert_eq!(vm.eval_str("(type-of 1)"), Ok(Val::Symbol(Symbol::INT)));
        assert_eq!(vm.eval_str("(type-of 1.5)"), Ok(Val::Symbol(Symbol::FLOAT)));
        assert_eq!(
            vm.eval_str(r#"(type-of "a")"#),
            Ok(Val::Symbol(Symbol::STRING))
        );
        assert_eq!(
            vm.eval_str("(type-of (type-of 1))"),
            Ok(Val::Symbol(Symbol::SYMBOL))
        );
        assert_eq!(
            vm.eval_str("(type-of (cons 1 2))"),
            Ok(Val::Symbol(Symbol::PAIR))
        );
        assert_eq!(
            vm.eval_str("(type-of (list 1 2))"),
            Ok(Val::Symbol(Symbol::PAIR))
        );
        assert_eq!(
            vm.eval_str("(type-of (list))"),
            Ok(Val::Symbol(Symbol::NIL))
        );
        assert_eq!(vm.eval_str("(type-of (vec))"), Ok(Val::Symbol(Symbol::VEC)));
        assert_eq!(vm.eval_str("(type-of +)"), Ok(Val::Symbol(Symbol::FN)));
        assert_eq!(
            vm.eval_str("(type-of (lambda () 1))"),
            Ok(Val::Symbol(Symbol::FN))
        );
        assert_eq!(
            vm.eval_str("(type-of ((lambda (x) (lambda () x)) 1))"),
            Ok(Val::Symbol(Symbol::FN))
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&TYPE_OF_FN), [Val::Undefined]),
            Ok(Val::Symbol(Symbol::UNDEFINED))
        );
    }

    #[test]
    fn list_predicate_distinguishes_proper_improper_and_cyclic_lists() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(list? (list))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(list? (list 1 2))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(list? (cons 1 2))"), Ok(Val::Bool(false)));
        assert_eq!(
            vm.eval_str("(list? (cons 1 (cons 2 3)))"),
            Ok(Val::Bool(false))
        );
        assert_eq!(vm.eval_str("(list? (vec 1 2))"), Ok(Val::Bool(false)));
        assert_eq!(
            vm.eval_str("(define p (cons 1 (list))) (set-cdr! p p) (list? p)"),
            Ok(Val::Bool(false))
        );
    }

    #[test]
    fn str_concatenates_formatted_values() {
        let mut vm = Vm::new();
        let empty = vm.eval_str("(str)").unwrap();
        assert_eq!(
            empty
                .try_as_smol_str(&vm.heap().strings)
                .map(SmolStr::as_str),
            Ok("")
        );
        let Val::String(formatted) = vm
            .eval_str(r#"(str "x = " 42 ", ok=" #true ", xs=" (list 1 2) ", vs=" (vec 3 4))"#)
            .unwrap()
        else {
            panic!("expected string");
        };
        assert_eq!(
            vm.heap().strings.get(formatted).map(SmolStr::as_str),
            Ok("x = 42, ok=#true, xs=(1 2), vs=(vec 3 4)")
        );
    }

    #[test]
    fn int_converts_numbers_and_numeric_strings() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(int 42)"), Ok(Val::Int(42)));
        assert_eq!(vm.eval_str("(int 3.9)"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str("(int -3.9)"), Ok(Val::Int(-3)));
        assert_eq!(vm.eval_str(r#"(int " -12 ")"#), Ok(Val::Int(-12)));
    }

    #[test]
    fn int_with_invalid_string_returns_invalid_value_error() {
        let mut vm = Vm::new();
        let err = vm.eval_str(r#"(int "nope")"#).unwrap_err();
        assert_vm_err!(
            Err::<Val, _>(err),
            matches VmErrorKind::InvalidValue {
                expected: "integer string",
                actual: Val::String(h),
            } if vm.heap().strings.get(h).map(SmolStr::as_str) == Ok("nope")
        );
    }

    #[test]
    fn int_with_non_finite_float_returns_invalid_value_error() {
        let mut vm = Vm::new();
        assert!(matches!(
            int_fn(vm.heap_mut(), &[Val::Float(f64::NAN)]),
            Err(VmErrorKind::InvalidValue {
                expected: "finite float",
                actual: Val::Float(x),
            }) if x.is_nan()
        ));
        assert_eq!(
            int_fn(vm.heap_mut(), &[Val::Float(f64::INFINITY)]),
            Err(VmErrorKind::InvalidValue {
                expected: "finite float",
                actual: Val::Float(f64::INFINITY),
            })
        );
    }

    #[test]
    fn int_with_out_of_range_float_returns_overflow_error() {
        let mut vm = Vm::new();
        assert_eq!(
            int_fn(vm.heap_mut(), &[Val::Float(1e30)]),
            Err(VmErrorKind::IntegerOverflow)
        );
    }

    #[test]
    fn int_with_invalid_type_returns_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(int #true)"),
            VmErrorKind::InvalidType {
                expected: "number or string",
                actual: Val::Bool(true),
            }
        );
    }

    #[test]
    fn float_converts_numbers_and_numeric_strings() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(float 42)"), Ok(Val::Float(42.0)));
        assert_eq!(vm.eval_str("(float 3.5)"), Ok(Val::Float(3.5)));
        assert_eq!(vm.eval_str(r#"(float " 2.25 ")"#), Ok(Val::Float(2.25)));
    }

    #[test]
    fn float_with_invalid_string_returns_invalid_value_error() {
        let mut vm = Vm::new();
        let err = vm.eval_str(r#"(float "nope")"#).unwrap_err();
        assert_vm_err!(
            Err::<Val, _>(err),
            matches VmErrorKind::InvalidValue {
                expected: "float string",
                actual: Val::String(h),
            } if vm.heap().strings.get(h).map(SmolStr::as_str) == Ok("nope")
        );
    }

    #[test]
    fn empty_string_sentinel_satisfies_string_predicates_and_conversion_errors() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(str)"), Ok(Val::EmptyString));
        assert_eq!(vm.eval_str(r#"(string? "")"#), Ok(Val::Bool(true)));
        assert_eq!(
            vm.eval_str(r#"(= (type-of "") 'string)"#),
            Ok(Val::Bool(true))
        );
        assert_vm_err!(
            vm.eval_str(r#"(int "")"#),
            VmErrorKind::InvalidValue {
                expected: "integer string",
                actual: Val::EmptyString,
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(float "")"#),
            VmErrorKind::InvalidValue {
                expected: "float string",
                actual: Val::EmptyString,
            }
        );
    }

    #[test]
    fn type_of_returns_symbol_for_inline_and_interned_custom_type_names() {
        use crate::{symbol, val::CustomType};

        #[derive(Debug)]
        struct ShortType;
        impl CustomType for ShortType {
            const TYPE_NAME: &'static str = "point";
        }

        #[derive(Debug)]
        struct LongType;
        impl CustomType for LongType {
            const TYPE_NAME: &'static str = "very-long-custom-type-name";
        }

        let mut vm = Vm::new();
        let short_val = Val::custom(&mut vm.heap_mut().custom, ShortType).unwrap();
        let long_val = Val::custom(&mut vm.heap_mut().custom, LongType).unwrap();

        assert_eq!(
            vm.eval(Val::NativeFunction(&TYPE_OF_FN), [short_val]),
            Ok(Val::Symbol(symbol!("point")))
        );

        let expected_long = vm.heap_mut().symbols.intern("very-long-custom-type-name");
        assert_eq!(
            vm.eval(Val::NativeFunction(&TYPE_OF_FN), [long_val]),
            Ok(Val::Symbol(expected_long))
        );
    }

    #[test]
    fn str_formats_custom_values_with_type_name() {
        use crate::val::CustomType;

        #[derive(Debug)]
        struct Label;
        impl CustomType for Label {
            const TYPE_NAME: &'static str = "label";
        }

        let mut vm = Vm::new();
        let val = Val::custom(&mut vm.heap_mut().custom, Label).unwrap();
        let formatted = vm.eval(Val::NativeFunction(&STR_FN), [val]).unwrap();
        assert_eq!(
            formatted
                .try_as_smol_str(&vm.heap().strings)
                .map(SmolStr::as_str),
            Ok("#<label>")
        );
    }
}
