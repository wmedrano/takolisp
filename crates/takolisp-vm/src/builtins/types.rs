use smol_str::SmolStrBuilder;

use crate::{
    Heap,
    builtins::{exact_args, pair::is_proper_list, write_val_unquoted},
    error::VmErrorKind,
    val::{Symbol, Val, ValRepr, function::NativeFunction},
};

pub(super) static IS_NIL_FN: NativeFunction =
    NativeFunction::new("nil?", is_nil_fn, "(nil? val)\nReturn #true if val is nil.");
pub(super) static IS_BOOL_FN: NativeFunction = NativeFunction::new(
    "bool?",
    is_bool_fn,
    "(bool? val)\nReturn #true if val is a boolean.",
);
pub(super) static IS_INT_FN: NativeFunction = NativeFunction::new(
    "int?",
    is_int_fn,
    "(int? val)\nReturn #true if val is an integer.",
);
pub(super) static IS_FLOAT_FN: NativeFunction = NativeFunction::new(
    "float?",
    is_float_fn,
    "(float? val)\nReturn #true if val is a float.",
);
pub(super) static IS_NUMBER_FN: NativeFunction = NativeFunction::new(
    "number?",
    is_number_fn,
    "(number? val)\nReturn #true if val is an integer or float.",
);
pub(super) static IS_STRING_FN: NativeFunction = NativeFunction::new(
    "string?",
    is_string_fn,
    "(string? val)\nReturn #true if val is a string.",
);
pub(super) static IS_SYMBOL_FN: NativeFunction = NativeFunction::new(
    "symbol?",
    is_symbol_fn,
    "(symbol? val)\nReturn #true if val is a symbol.",
);
pub(super) static IS_KEYWORD_FN: NativeFunction = NativeFunction::new(
    "keyword?",
    is_keyword_fn,
    "(keyword? val)\nReturn #true if val is a keyword.",
);
pub(super) static IS_PAIR_FN: NativeFunction = NativeFunction::new(
    "pair?",
    is_pair_fn,
    "(pair? val)\nReturn #true if val is a pair.",
);
pub(super) static IS_LIST_FN: NativeFunction = NativeFunction::new(
    "list?",
    is_list_fn,
    "(list? val)\nReturn #true if val is a proper list (nil or a finite nil-terminated chain of pairs).",
);
pub(super) static IS_MAP_FN: NativeFunction = NativeFunction::new(
    "map?",
    is_map_fn,
    "(map? val)\nReturn #true if val is a map.",
);
pub(super) static IS_VEC_FN: NativeFunction = NativeFunction::new(
    "vec?",
    is_vec_fn,
    "(vec? val)\nReturn #true if val is a vec.",
);
pub(super) static IS_FN_FN: NativeFunction = NativeFunction::new(
    "fn?",
    is_fn_fn,
    "(fn? val)\nReturn #true if val is a function.",
);
pub(super) static TYPE_OF_FN: NativeFunction = NativeFunction::new(
    "type-of",
    type_of_fn,
    "(type-of val)\nReturn a symbol naming the type of val.",
);
pub(super) static STR_FN: NativeFunction = NativeFunction::new(
    "str",
    str_fn,
    "(str val ...)\nFormat and concatenate all arguments into a string (strings are included unquoted).",
);
pub(super) static INT_FN: NativeFunction = NativeFunction::new(
    "int",
    int_fn,
    "(int val)\nConvert a number (truncating floats toward zero) or numeric string to an integer.",
);
pub(super) static FLOAT_FN: NativeFunction = NativeFunction::new(
    "float",
    float_fn,
    "(float val)\nConvert a number or numeric string to a float.",
);

fn is_nil_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_nil()))
}

fn is_bool_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_bool()))
}

fn is_int_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_int()))
}

fn is_float_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_float()))
}

fn is_number_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_number()))
}

fn is_string_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_string()))
}

fn is_symbol_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_symbol()))
}

fn is_keyword_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_keyword()))
}

fn is_pair_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_pair()))
}

fn is_list_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(is_proper_list(val, &heap.pairs)?))
}

fn is_map_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_map()))
}

fn is_vec_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_vec()))
}

fn is_fn_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_fn()))
}

fn type_of_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    let sym = match val.repr() {
        ValRepr::Nil => Symbol::NIL,
        ValRepr::Undefined => Symbol::UNDEFINED,
        ValRepr::Bool(_) => Symbol::BOOL,
        ValRepr::Int(_) => Symbol::INT,
        ValRepr::Float(_) => Symbol::FLOAT,
        ValRepr::EmptyString | ValRepr::String(_) => Symbol::STRING,
        ValRepr::Symbol(_) => Symbol::SYMBOL,
        ValRepr::Keyword(_) => Symbol::KEYWORD,
        ValRepr::Pair(_) => Symbol::PAIR,
        ValRepr::Map(_) => Symbol::MAP,
        ValRepr::Vec(_) => Symbol::VEC,
        ValRepr::NativeFunction(_) | ValRepr::BytecodeFunction(_) | ValRepr::ClosureFunction(_) => {
            Symbol::FN
        }
        ValRepr::Custom(handle) => {
            let name = heap.custom_vals.get(handle)?.name();
            heap.symbols.intern(name)
        }
    };
    Ok(Val::symbol(sym))
}

fn str_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    if args.is_empty() {
        return Ok(Val::EMPTY_STRING);
    }
    let mut out = SmolStrBuilder::new();
    for arg in args {
        write_val_unquoted(&mut out, heap, arg);
    }
    Ok(heap.alloc_string(out.finish())?)
}

fn int_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val.repr() {
        ValRepr::Int(n) => Ok(Val::int(n)),
        ValRepr::Float(x) => {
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
            Ok(Val::int(truncated as i64))
        }
        ValRepr::EmptyString => Err(VmErrorKind::InvalidValue {
            expected: "integer string",
            actual: *val,
        }),
        ValRepr::String(handle) => {
            let s = heap.strings.get(handle)?;
            s.trim()
                .parse::<i64>()
                .map(Val::int)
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
    match val.repr() {
        ValRepr::Float(x) => Ok(Val::float(x)),
        ValRepr::Int(n) => Ok(Val::float(n as f64)),
        ValRepr::EmptyString => Err(VmErrorKind::InvalidValue {
            expected: "float string",
            actual: *val,
        }),
        ValRepr::String(handle) => {
            let s = heap.strings.get(handle)?;
            s.trim()
                .parse::<f64>()
                .map(Val::float)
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
    fn type_predicates_match_only_their_respective_types() {
        let mut vm = Vm::new();
        let cases = [
            ("(nil? (begin))", true),
            ("(nil? #false)", false),
            ("(bool? #false)", true),
            ("(bool? 0)", false),
            ("(int? 42)", true),
            ("(int? 42.0)", false),
            ("(float? 42.0)", true),
            ("(float? 42)", false),
            ("(number? 42)", true),
            ("(number? 42.0)", true),
            (r#"(number? "42")"#, false),
            (r#"(string? "hi")"#, true),
            ("(string? 'hi)", false),
            ("(string? 42)", false),
            ("(symbol? (type-of 1))", true),
            ("(symbol? #:foo)", false),
            (r#"(symbol? "int")"#, false),
            ("(symbol? 42)", false),
            ("(keyword? #:foo)", true),
            ("(keyword? 'foo)", false),
            (r#"(keyword? "foo")"#, false),
            ("(keyword? 42)", false),
            ("(pair? (cons 1 2))", true),
            ("(pair? (list 1))", true),
            ("(pair? (list))", false),
            ("(pair? (vec 1))", false),
            ("(map? (map))", true),
            ("(map? (map #:a 1))", true),
            ("(map? 1)", false),
            ("(map? (list 1))", false),
            ("(map? (vec 1))", false),
            ("(vec? (vec 1))", true),
            ("(vec? 1)", false),
            ("(vec? (list 1))", false),
            ("(vec? (cons 1 2))", false),
            ("(fn? +)", true),
            ("(fn? (lambda (x) x))", true),
            ("(fn? ((lambda (x) (lambda () x)) 1))", true),
            ("(fn? 1)", false),
        ];

        for (expr, expected) in cases {
            assert_eq!(vm.eval_str(expr), Ok(Val::bool(expected)), "{expr}");
        }
    }

    #[test]
    fn type_of_returns_type_symbol_for_each_value_kind() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(type-of (begin))"),
            Ok(Val::symbol(Symbol::NIL))
        );
        assert_eq!(
            vm.eval_str("(type-of #true)"),
            Ok(Val::symbol(Symbol::BOOL))
        );
        assert_eq!(vm.eval_str("(type-of 1)"), Ok(Val::symbol(Symbol::INT)));
        assert_eq!(vm.eval_str("(type-of 1.5)"), Ok(Val::symbol(Symbol::FLOAT)));
        assert_eq!(
            vm.eval_str(r#"(type-of "a")"#),
            Ok(Val::symbol(Symbol::STRING))
        );
        assert_eq!(
            vm.eval_str("(type-of (type-of 1))"),
            Ok(Val::symbol(Symbol::SYMBOL))
        );
        assert_eq!(
            vm.eval_str("(type-of (cons 1 2))"),
            Ok(Val::symbol(Symbol::PAIR))
        );
        assert_eq!(
            vm.eval_str("(type-of (list 1 2))"),
            Ok(Val::symbol(Symbol::PAIR))
        );
        assert_eq!(
            vm.eval_str("(type-of (list))"),
            Ok(Val::symbol(Symbol::NIL))
        );
        assert_eq!(vm.eval_str("(type-of (map))"), Ok(Val::symbol(Symbol::MAP)));
        assert_eq!(vm.eval_str("(type-of (vec))"), Ok(Val::symbol(Symbol::VEC)));
        assert_eq!(vm.eval_str("(type-of +)"), Ok(Val::symbol(Symbol::FN)));
        assert_eq!(
            vm.eval_str("(type-of (lambda () 1))"),
            Ok(Val::symbol(Symbol::FN))
        );
        assert_eq!(
            vm.eval_str("(type-of ((lambda (x) (lambda () x)) 1))"),
            Ok(Val::symbol(Symbol::FN))
        );
        assert_eq!(
            vm.call(Val::native_function(&TYPE_OF_FN), [Val::UNDEFINED]),
            Ok(Val::symbol(Symbol::UNDEFINED))
        );
        assert_eq!(
            vm.call(
                Val::native_function(&TYPE_OF_FN),
                [Val::keyword(crate::symbol!("foo"))]
            ),
            Ok(Val::symbol(Symbol::KEYWORD))
        );
    }

    #[test]
    fn list_predicate_distinguishes_proper_improper_and_cyclic_lists() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(list? (list))"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(list? (list 1 2))"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(list? (cons 1 2))"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(list? (cons 1 (cons 2 3)))"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(list? (vec 1 2))"), Ok(Val::FALSE));
        assert_eq!(
            vm.eval_str("(define p (cons 1 (list))) (set-cdr! p p) (list? p)"),
            Ok(Val::FALSE)
        );
    }

    #[test]
    fn str_concatenates_formatted_values() {
        let mut vm = Vm::new();
        let empty = vm.eval_str("(str)").unwrap();
        assert_eq!(
            empty.try_as_smol_str(vm.heap()).map(SmolStr::as_str),
            Ok("")
        );
        let Val(ValRepr::String(formatted_handle)) = vm
            .eval_str(r#"(str "x = " 42 ", ok=" #true ", xs=" (list 1 2) ", vs=" (vec 3 4))"#)
            .unwrap()
        else {
            panic!("expected string");
        };
        assert_eq!(
            vm.heap().strings.get(formatted_handle).map(SmolStr::as_str),
            Ok("x = 42, ok=#true, xs=(1 2), vs=(vec 3 4)")
        );
    }

    #[test]
    fn int_converts_numbers_and_numeric_strings() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(int 42)"), Ok(Val::int(42)));
        assert_eq!(vm.eval_str("(int 3.9)"), Ok(Val::int(3)));
        assert_eq!(vm.eval_str("(int -3.9)"), Ok(Val::int(-3)));
        assert_eq!(vm.eval_str(r#"(int " -12 ")"#), Ok(Val::int(-12)));
    }

    #[test]
    fn int_with_invalid_string_returns_invalid_value_error() {
        let mut vm = Vm::new();
        let err = vm.eval_str(r#"(int "nope")"#).unwrap_err();
        assert_vm_err!(
            Err::<Val, _>(err),
            matches VmErrorKind::InvalidValue {
                expected: "integer string",
                actual: Val(ValRepr::String(h)),
            } if vm.heap().strings.get(h).map(SmolStr::as_str) == Ok("nope")
        );
    }

    #[test]
    fn int_with_non_finite_float_returns_invalid_value_error() {
        let mut vm = Vm::new();
        assert!(matches!(
            int_fn(vm.heap_mut(), &[Val::float(f64::NAN)]),
            Err(VmErrorKind::InvalidValue {
                expected: "finite float",
                actual: Val(ValRepr::Float(x)),
            }) if x.is_nan()
        ));
        assert_eq!(
            int_fn(vm.heap_mut(), &[Val::float(f64::INFINITY)]),
            Err(VmErrorKind::InvalidValue {
                expected: "finite float",
                actual: Val::float(f64::INFINITY),
            })
        );
    }

    #[test]
    fn int_with_out_of_range_float_returns_overflow_error() {
        let mut vm = Vm::new();
        assert_eq!(
            int_fn(vm.heap_mut(), &[Val::float(1e30)]),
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
                actual: Val::TRUE,
            }
        );
    }

    #[test]
    fn float_converts_numbers_and_numeric_strings() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(float 42)"), Ok(Val::float(42.0)));
        assert_eq!(vm.eval_str("(float 3.5)"), Ok(Val::float(3.5)));
        assert_eq!(vm.eval_str(r#"(float " 2.25 ")"#), Ok(Val::float(2.25)));
    }

    #[test]
    fn float_with_invalid_string_returns_invalid_value_error() {
        let mut vm = Vm::new();
        let err = vm.eval_str(r#"(float "nope")"#).unwrap_err();
        assert_vm_err!(
            Err::<Val, _>(err),
            matches VmErrorKind::InvalidValue {
                expected: "float string",
                actual: Val(ValRepr::String(h)),
            } if vm.heap().strings.get(h).map(SmolStr::as_str) == Ok("nope")
        );
    }

    #[test]
    fn empty_string_sentinel_satisfies_string_predicates_and_conversion_errors() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(str)"), Ok(Val::EMPTY_STRING));
        assert_eq!(vm.eval_str(r#"(string? "")"#), Ok(Val::TRUE));
        assert_eq!(vm.eval_str(r#"(= (type-of "") 'string)"#), Ok(Val::TRUE));
        assert_vm_err!(
            vm.eval_str(r#"(int "")"#),
            VmErrorKind::InvalidValue {
                expected: "integer string",
                actual: Val::EMPTY_STRING,
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(float "")"#),
            VmErrorKind::InvalidValue {
                expected: "float string",
                actual: Val::EMPTY_STRING,
            }
        );
    }
}
