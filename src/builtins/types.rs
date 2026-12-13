use crate::{
    Vm,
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

fn is_nil_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Nil)))
}

fn is_bool_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Bool(_))))
}

fn is_int_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Int(_))))
}

fn is_float_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Float(_))))
}

fn is_number_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Int(_) | Val::Float(_))))
}

fn is_string_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::String(_))))
}

fn is_symbol_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Symbol(_))))
}

fn is_pair_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Pair(_))))
}

fn is_list_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(is_proper_list(val)?))
}

fn is_vec_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(val, Val::Vec(_))))
}

fn is_fn_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(matches!(
        val,
        Val::NativeFunction(_) | Val::BytecodeFunction(_) | Val::ClosureFunction(_)
    )))
}

fn type_of_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    let name = match val {
        Val::Nil => "nil",
        Val::Undefined => "undefined",
        Val::Bool(_) => "bool",
        Val::Int(_) => "int",
        Val::Float(_) => "float",
        Val::String(_) => "string",
        Val::Symbol(_) => "symbol",
        Val::Pair(_) => "pair",
        Val::Vec(_) => "vec",
        Val::NativeFunction(_) | Val::BytecodeFunction(_) | Val::ClosureFunction(_) => "fn",
    };
    Ok(Val::Symbol(Symbol::new_inline(name)))
}

fn str_fn(vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let mut out = String::new();
    for arg in args {
        write_val_unquoted(&mut out, vm, arg);
    }
    Ok(Val::String(out.into()))
}

fn int_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Int(n) => Ok(Val::Int(*n)),
        Val::Float(x) => {
            let truncated = x.trunc();
            if !truncated.is_finite() {
                return Err(VmErrorKind::InvalidValue {
                    expected: "finite float",
                    actual: val.clone(),
                });
            }
            if truncated < (i64::MIN as f64) || truncated >= 9_223_372_036_854_775_808.0 {
                return Err(VmErrorKind::IntegerOverflow);
            }
            Ok(Val::Int(truncated as i64))
        }
        Val::String(s) => {
            s.trim()
                .parse::<i64>()
                .map(Val::Int)
                .map_err(|_| VmErrorKind::InvalidValue {
                    expected: "integer string",
                    actual: val.clone(),
                })
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "number or string",
            actual: val.clone(),
        }),
    }
}

fn float_fn(_vm: &Vm, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Float(x) => Ok(Val::Float(*x)),
        Val::Int(n) => Ok(Val::Float(*n as f64)),
        Val::String(s) => {
            s.trim()
                .parse::<f64>()
                .map(Val::Float)
                .map_err(|_| VmErrorKind::InvalidValue {
                    expected: "float string",
                    actual: val.clone(),
                })
        }
        _ => Err(VmErrorKind::InvalidType {
            expected: "number or string",
            actual: val.clone(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};

    #[test]
    fn type_predicates_and_type_of_classify_all_values() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(nil? (begin))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(nil? #false)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(bool? #false)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(bool? 0)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(int? 42)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(int? 42.0)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(float? 42.0)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(float? 42)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(number? 42)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(number? 42.0)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str(r#"(number? "42")"#), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str(r#"(string? "hi")"#), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(symbol? (type-of 1))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(vec? (vec 1))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(vec? 1)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(fn? +)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(fn? (lambda (x) x))"), Ok(Val::Bool(true)));
        assert_eq!(
            vm.eval_str("(fn? ((lambda (x) (lambda () x)) 1))"),
            Ok(Val::Bool(true))
        );
        assert_eq!(vm.eval_str("(fn? 1)"), Ok(Val::Bool(false)));

        assert_eq!(
            vm.eval_str("(type-of (begin))"),
            Ok(Val::Symbol(Symbol::new_inline("nil")))
        );
        assert_eq!(
            vm.eval_str("(type-of #true)"),
            Ok(Val::Symbol(Symbol::new_inline("bool")))
        );
        assert_eq!(
            vm.eval_str("(type-of 1)"),
            Ok(Val::Symbol(Symbol::new_inline("int")))
        );
        assert_eq!(
            vm.eval_str("(type-of 1.5)"),
            Ok(Val::Symbol(Symbol::new_inline("float")))
        );
        assert_eq!(
            vm.eval_str(r#"(type-of "a")"#),
            Ok(Val::Symbol(Symbol::new_inline("string")))
        );
        assert_eq!(
            vm.eval_str("(type-of (type-of 1))"),
            Ok(Val::Symbol(Symbol::new_inline("symbol")))
        );
        assert_eq!(
            vm.eval_str("(type-of (cons 1 2))"),
            Ok(Val::Symbol(Symbol::new_inline("pair")))
        );
        assert_eq!(
            vm.eval_str("(type-of (list 1 2))"),
            Ok(Val::Symbol(Symbol::new_inline("pair")))
        );
        assert_eq!(
            vm.eval_str("(type-of (list))"),
            Ok(Val::Symbol(Symbol::new_inline("nil")))
        );
        assert_eq!(
            vm.eval_str("(type-of (vec))"),
            Ok(Val::Symbol(Symbol::new_inline("vec")))
        );
        assert_eq!(
            vm.eval_str("(type-of +)"),
            Ok(Val::Symbol(Symbol::new_inline("fn")))
        );
        assert_eq!(
            vm.eval_str("(type-of (lambda () 1))"),
            Ok(Val::Symbol(Symbol::new_inline("fn")))
        );
        assert_eq!(
            vm.eval_str("(type-of ((lambda (x) (lambda () x)) 1))"),
            Ok(Val::Symbol(Symbol::new_inline("fn")))
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&TYPE_OF_FN), [Val::Undefined]),
            Ok(Val::Symbol(Symbol::new_inline("undefined")))
        );
    }

    #[test]
    fn pair_and_vec_predicates_match_only_their_respective_types() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(pair? (cons 1 2))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(pair? (list 1))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(pair? (list))"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(pair? (vec 1))"), Ok(Val::Bool(false)));

        assert_eq!(vm.eval_str("(vec? (vec 1))"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(vec? (list 1))"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(vec? (cons 1 2))"), Ok(Val::Bool(false)));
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
    fn str_int_and_float_convert_values() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(str)"), Ok(Val::String("".into())));
        assert_eq!(
            vm.eval_str(r#"(str "x = " 42 ", ok=" #true ", xs=" (list 1 2) ", vs=" (vec 3 4))"#),
            Ok(Val::String(
                "x = 42, ok=#true, xs=(1 2), vs=(vec 3 4)".into()
            ))
        );

        assert_eq!(vm.eval_str("(int 42)"), Ok(Val::Int(42)));
        assert_eq!(vm.eval_str("(int 3.9)"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str("(int -3.9)"), Ok(Val::Int(-3)));
        assert_eq!(vm.eval_str(r#"(int " -12 ")"#), Ok(Val::Int(-12)));
        assert_vm_err!(
            vm.eval_str(r#"(int "nope")"#),
            VmErrorKind::InvalidValue {
                expected: "integer string",
                actual: Val::String("nope".into()),
            }
        );
        assert!(matches!(
            int_fn(&vm, &[Val::Float(f64::NAN)]),
            Err(VmErrorKind::InvalidValue {
                expected: "finite float",
                actual: Val::Float(x),
            }) if x.is_nan()
        ));
        assert_eq!(
            int_fn(&vm, &[Val::Float(f64::INFINITY)]),
            Err(VmErrorKind::InvalidValue {
                expected: "finite float",
                actual: Val::Float(f64::INFINITY),
            })
        );
        assert_eq!(
            int_fn(&vm, &[Val::Float(1e30)]),
            Err(VmErrorKind::IntegerOverflow)
        );
        assert_vm_err!(
            vm.eval_str("(int #true)"),
            VmErrorKind::InvalidType {
                expected: "number or string",
                actual: Val::Bool(true),
            }
        );

        assert_eq!(vm.eval_str("(float 42)"), Ok(Val::Float(42.0)));
        assert_eq!(vm.eval_str("(float 3.5)"), Ok(Val::Float(3.5)));
        assert_eq!(vm.eval_str(r#"(float " 2.25 ")"#), Ok(Val::Float(2.25)));
        assert_vm_err!(
            vm.eval_str(r#"(float "nope")"#),
            VmErrorKind::InvalidValue {
                expected: "float string",
                actual: Val::String("nope".into()),
            }
        );
    }
}
