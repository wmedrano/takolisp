use crate::{
    Module,
    val::{Val, VmError, function::NativeFunction},
};

pub const PLUS_FN: NativeFunction = NativeFunction::new(plus_fn);
pub const MINUS_FN: NativeFunction = NativeFunction::new(minus_fn);
pub const MULTIPLY_FN: NativeFunction = NativeFunction::new(multiply_fn);
pub const LESS_THAN_FN: NativeFunction = NativeFunction::new(less_than_fn);
pub const GREATER_THAN_FN: NativeFunction = NativeFunction::new(greater_than_fn);
pub const LESS_THAN_OR_EQUAL_FN: NativeFunction = NativeFunction::new(less_than_or_equal_fn);
pub const GREATER_THAN_OR_EQUAL_FN: NativeFunction =
    NativeFunction::new(greater_than_or_equal_fn);
pub const EQUAL_FN: NativeFunction = NativeFunction::new(equal_fn);
pub const NOT_FN: NativeFunction = NativeFunction::new(not_fn);
pub const LIST_FN: NativeFunction = NativeFunction::new(list_fn);

pub fn register(module: &mut Module) {
    for (name, func) in [
        ("+", &PLUS_FN),
        ("-", &MINUS_FN),
        ("*", &MULTIPLY_FN),
        ("<", &LESS_THAN_FN),
        (">", &GREATER_THAN_FN),
        ("<=", &LESS_THAN_OR_EQUAL_FN),
        (">=", &GREATER_THAN_OR_EQUAL_FN),
        ("=", &EQUAL_FN),
        ("not", &NOT_FN),
        ("list", &LIST_FN),
    ] {
        module.insert(name, Val::NativeFunction(func));
    }
}

fn plus_fn(args: &[Val]) -> Result<Val, VmError> {
    let mut int_sum = 0;
    let mut float_sum = 0.0;
    let mut has_float = false;
    for arg in args {
        match arg {
            Val::Int(x) => int_sum += *x,
            Val::Float(x) => {
                float_sum += *x;
                has_float = true;
            }
            _ => {
                return Err(VmError::InvalidType {
                    expected: "number",
                    actual: arg.clone(),
                });
            }
        }
    }
    let sum = if has_float {
        Val::Float(int_sum as f64 + float_sum)
    } else {
        Val::Int(int_sum)
    };
    Ok(sum)
}

fn number_as_float(value: &Val) -> Result<f64, VmError> {
    match value {
        Val::Int(value) => Ok(*value as f64),
        Val::Float(value) => Ok(*value),
        _ => Err(VmError::InvalidType {
            expected: "number",
            actual: value.clone(),
        }),
    }
}

fn minus_fn(args: &[Val]) -> Result<Val, VmError> {
    let (first, rest) = args.split_first().ok_or(VmError::MissingArgument)?;
    if rest.is_empty() {
        return match first {
            Val::Int(value) => value
                .checked_neg()
                .map(Val::Int)
                .ok_or(VmError::IntegerOverflow),
            value => Ok(Val::Float(-number_as_float(value)?)),
        };
    }

    let mut total = first.clone();
    for arg in rest {
        total = match (&total, arg) {
            (Val::Int(lhs), Val::Int(rhs)) => lhs
                .checked_sub(*rhs)
                .map(Val::Int)
                .ok_or(VmError::IntegerOverflow)?,
            (lhs, rhs) => Val::Float(number_as_float(lhs)? - number_as_float(rhs)?),
        };
    }
    Ok(total)
}

fn multiply_fn(args: &[Val]) -> Result<Val, VmError> {
    let mut total = Val::Int(1);
    for arg in args {
        total = match (&total, arg) {
            (Val::Int(lhs), Val::Int(rhs)) => lhs
                .checked_mul(*rhs)
                .map(Val::Int)
                .ok_or(VmError::IntegerOverflow)?,
            (lhs, rhs) => Val::Float(number_as_float(lhs)? * number_as_float(rhs)?),
        };
    }
    Ok(total)
}

fn compare_numbers(
    args: &[Val],
    int_cmp: fn(i64, i64) -> bool,
    float_cmp: fn(f64, f64) -> bool,
) -> Result<Val, VmError> {
    let (mut previous, rest) = args.split_first().ok_or(VmError::MissingArgument)?;
    let mut previous_float = number_as_float(previous)?;
    let mut result = true;

    for current in rest {
        let current_float = number_as_float(current)?;
        result &= match (previous, current) {
            (Val::Int(lhs), Val::Int(rhs)) => int_cmp(*lhs, *rhs),
            _ => float_cmp(previous_float, current_float),
        };
        previous = current;
        previous_float = current_float;
    }

    Ok(Val::Bool(result))
}

fn less_than_fn(args: &[Val]) -> Result<Val, VmError> {
    compare_numbers(args, |a, b| a < b, |a, b| a < b)
}

fn greater_than_fn(args: &[Val]) -> Result<Val, VmError> {
    compare_numbers(args, |a, b| a > b, |a, b| a > b)
}

fn less_than_or_equal_fn(args: &[Val]) -> Result<Val, VmError> {
    compare_numbers(args, |a, b| a <= b, |a, b| a <= b)
}

fn greater_than_or_equal_fn(args: &[Val]) -> Result<Val, VmError> {
    compare_numbers(args, |a, b| a >= b, |a, b| a >= b)
}

fn vals_equal(lhs: &Val, rhs: &Val) -> bool {
    match (lhs, rhs) {
        (Val::Int(a), Val::Float(b)) | (Val::Float(b), Val::Int(a)) => (*a as f64) == *b,
        (Val::List(a), Val::List(b)) => {
            let a = a.borrow();
            let b = b.borrow();
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| vals_equal(x, y))
        }
        _ => lhs == rhs,
    }
}

fn equal_fn(args: &[Val]) -> Result<Val, VmError> {
    let (first, rest) = args.split_first().ok_or(VmError::MissingArgument)?;
    let all_equal = rest.iter().all(|arg| vals_equal(first, arg));
    Ok(Val::Bool(all_equal))
}

fn not_fn(args: &[Val]) -> Result<Val, VmError> {
    match args {
        [] => Err(VmError::MissingArgument),
        [val] => Ok(Val::Bool(val.is_falsey())),
        _ => Err(VmError::TooManyArguments),
    }
}

fn list_fn(args: &[Val]) -> Result<Val, VmError> {
    Ok(Val::List(args.to_vec().into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vm;

    #[test]
    fn multiply_handles_ints_floats_and_overflow() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(*)"), Ok(Val::Int(1)));
        assert_eq!(vm.eval_str("(* 6 7)"), Ok(Val::Int(42)));
        assert_eq!(vm.eval_str("(* 2 3 4)"), Ok(Val::Int(24)));
        assert_eq!(vm.eval_str("(* 2 3.5)"), Ok(Val::Float(7.0)));
        assert_eq!(
            multiply_fn(&[Val::Int(i64::MAX), Val::Int(2)]),
            Err(VmError::IntegerOverflow)
        );
        assert_eq!(
            vm.eval_str(r#"(* 1 "a")"#),
            Err(VmError::InvalidType {
                expected: "number",
                actual: Val::String("a".into()),
            })
        );
    }

    #[test]
    fn numeric_comparisons_chain_across_ints_and_floats() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(> 3 2 1)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(> 3 2.5 2)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(> 3 3)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(<= 1 2 2 3.5)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(<= 1 3 2)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(>= 3 2 2 1.5)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(>= 3 1 2)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(>)"), Err(VmError::MissingArgument));
    }

    #[test]
    fn equal_compares_values_and_mixed_numbers() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(= 1 1 1)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(= 1 1.0)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(= 1 2)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str(r#"(= "a" "a")"#), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(= #true #false)"), Ok(Val::Bool(false)));
        assert_eq!(
            vm.eval_str("(= (list 1 2) (list 1 2))"),
            Ok(Val::Bool(true))
        );
        assert_eq!(vm.eval_str("(=)"), Err(VmError::MissingArgument));
    }

    #[test]
    fn not_negates_truthiness() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(not #false)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(not #true)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(not 0)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(not)"), Err(VmError::MissingArgument));
        assert_eq!(vm.eval_str("(not #true #false)"), Err(VmError::TooManyArguments));
    }

    #[test]
    fn list_builds_list_from_arguments() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(list)"), Ok(Val::List(vec![].into())));
        assert_eq!(
            vm.eval_str(r#"(list 1 "two" #true)"#),
            Ok(Val::List(
                vec![
                    Val::Int(1),
                    Val::String("two".into()),
                    Val::Bool(true),
                ]
                .into()
            ))
        );
    }
}
