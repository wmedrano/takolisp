use std::collections::HashSet;

use crate::{
    Handle, Heap,
    builtins::exact_args,
    error::VmErrorKind,
    val::{CustomObject, EqContext, Pair, Val, function::NativeFunction},
};

pub static PLUS_FN: NativeFunction = NativeFunction::new(
    "+",
    plus_fn,
    "(+ num ...)\nReturn the sum of all numeric arguments, or 0 with no arguments.",
);
pub static MINUS_FN: NativeFunction = NativeFunction::new(
    "-",
    minus_fn,
    "(- num ...)\nNegate a single number, or subtract subsequent numbers from the first.",
);
pub static MULTIPLY_FN: NativeFunction = NativeFunction::new(
    "*",
    multiply_fn,
    "(* num ...)\nReturn the product of all numeric arguments, or 1 with no arguments.",
);
pub static DIVIDE_FN: NativeFunction = NativeFunction::new(
    "/",
    divide_fn,
    "(/ num ...)\nReturn the reciprocal of a single number, or divide the first by the rest as a float.",
);
pub static MOD_FN: NativeFunction = NativeFunction::new(
    "mod",
    mod_fn,
    "(mod a b)\nReturn the floored modulo of a by b (same sign as b).",
);
pub static ABS_FN: NativeFunction = NativeFunction::new(
    "abs",
    abs_fn,
    "(abs num)\nReturn the absolute value of a number.",
);
pub static MIN_FN: NativeFunction = NativeFunction::new(
    "min",
    min_fn,
    "(min num ...)\nReturn the smallest of one or more numbers.",
);
pub static MAX_FN: NativeFunction = NativeFunction::new(
    "max",
    max_fn,
    "(max num ...)\nReturn the largest of one or more numbers.",
);
pub static LESS_THAN_FN: NativeFunction = NativeFunction::new(
    "<",
    less_than_fn,
    "(< num ...)\nReturn #true if numbers are in strictly increasing order.",
);
pub static GREATER_THAN_FN: NativeFunction = NativeFunction::new(
    ">",
    greater_than_fn,
    "(> num ...)\nReturn #true if numbers are in strictly decreasing order.",
);
pub static LESS_THAN_OR_EQUAL_FN: NativeFunction = NativeFunction::new(
    "<=",
    less_than_or_equal_fn,
    "(<= num ...)\nReturn #true if numbers are in non-decreasing order.",
);
pub static GREATER_THAN_OR_EQUAL_FN: NativeFunction = NativeFunction::new(
    ">=",
    greater_than_or_equal_fn,
    "(>= num ...)\nReturn #true if numbers are in non-increasing order.",
);
pub static EQUAL_FN: NativeFunction = NativeFunction::new(
    "=",
    equal_fn,
    "(= val ...)\nReturn #true if all arguments are structurally equal (ints and floats compare by numeric value).",
);
pub static NOT_EQUAL_FN: NativeFunction = NativeFunction::new(
    "!=",
    not_equal_fn,
    "(!= val ...)\nReturn #true if not all arguments are structurally equal.",
);
pub static EQ_FN: NativeFunction = NativeFunction::new(
    "eq?",
    eq_fn,
    "(eq? a b)\nReturn #true if a and b are the same object (by identity for heap values, or equal value and type for primitives).",
);
pub static NOT_FN: NativeFunction = NativeFunction::new(
    "not",
    not_fn,
    "(not val)\nReturn #true if val is #false, otherwise #false.",
);

fn plus_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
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
                return Err(VmErrorKind::InvalidType {
                    expected: "number",
                    actual: *arg,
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

fn number_as_float(value: &Val) -> Result<f64, VmErrorKind> {
    match value {
        Val::Int(value) => Ok(*value as f64),
        Val::Float(value) => Ok(*value),
        _ => Err(VmErrorKind::InvalidType {
            expected: "number",
            actual: *value,
        }),
    }
}

fn minus_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let (first, rest) = args.split_first().ok_or_else(|| {
        std::hint::cold_path();
        VmErrorKind::MissingArgument
    })?;
    if rest.is_empty() {
        return match first {
            Val::Int(value) => value.checked_neg().map(Val::Int).ok_or_else(|| {
                std::hint::cold_path();
                VmErrorKind::IntegerOverflow
            }),
            value => Ok(Val::Float(-number_as_float(value)?)),
        };
    }

    let mut total = *first;
    for arg in rest {
        total = match (&total, arg) {
            (Val::Int(lhs), Val::Int(rhs)) => {
                lhs.checked_sub(*rhs).map(Val::Int).ok_or_else(|| {
                    std::hint::cold_path();
                    VmErrorKind::IntegerOverflow
                })?
            }
            (lhs, rhs) => Val::Float(number_as_float(lhs)? - number_as_float(rhs)?),
        };
    }
    Ok(total)
}

fn multiply_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let mut total = Val::Int(1);
    for arg in args {
        total = match (&total, arg) {
            (Val::Int(lhs), Val::Int(rhs)) => {
                lhs.checked_mul(*rhs).map(Val::Int).ok_or_else(|| {
                    std::hint::cold_path();
                    VmErrorKind::IntegerOverflow
                })?
            }
            (lhs, rhs) => Val::Float(number_as_float(lhs)? * number_as_float(rhs)?),
        };
    }
    Ok(total)
}

fn divide_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let (first, rest) = args.split_first().ok_or_else(|| {
        std::hint::cold_path();
        VmErrorKind::MissingArgument
    })?;
    let first_float = number_as_float(first)?;
    if rest.is_empty() {
        if first_float == 0.0 {
            return Err(VmErrorKind::DivisionByZero);
        }
        return Ok(Val::Float(1.0 / first_float));
    }

    let mut total = first_float;
    for arg in rest {
        let denom = number_as_float(arg)?;
        if denom == 0.0 {
            return Err(VmErrorKind::DivisionByZero);
        }
        total /= denom;
    }
    Ok(Val::Float(total))
}

fn mod_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [lhs, rhs] = exact_args::<2>(args)?;
    match (lhs, rhs) {
        (Val::Int(a), Val::Int(b)) => {
            if *b == 0 {
                return Err(VmErrorKind::DivisionByZero);
            }
            let r = a.checked_rem(*b).ok_or_else(|| {
                std::hint::cold_path();
                VmErrorKind::IntegerOverflow
            })?;
            let m = if (r > 0 && *b < 0) || (r < 0 && *b > 0) {
                r + *b
            } else {
                r
            };
            Ok(Val::Int(m))
        }
        _ => {
            let a = number_as_float(lhs)?;
            let b = number_as_float(rhs)?;
            if b == 0.0 {
                return Err(VmErrorKind::DivisionByZero);
            }
            let r = a % b;
            let m = if (r > 0.0 && b < 0.0) || (r < 0.0 && b > 0.0) {
                r + b
            } else {
                r
            };
            Ok(Val::Float(m))
        }
    }
}

fn abs_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val {
        Val::Int(n) => n.checked_abs().map(Val::Int).ok_or_else(|| {
            std::hint::cold_path();
            VmErrorKind::IntegerOverflow
        }),
        Val::Float(x) => Ok(Val::Float(x.abs())),
        _ => Err(VmErrorKind::InvalidType {
            expected: "number",
            actual: *val,
        }),
    }
}

fn extremum_fn(
    args: &[Val],
    int_better: fn(i64, i64) -> bool,
    float_better: fn(f64, f64) -> bool,
) -> Result<Val, VmErrorKind> {
    let (mut best, rest) = args.split_first().ok_or_else(|| {
        std::hint::cold_path();
        VmErrorKind::MissingArgument
    })?;
    let mut best_float = number_as_float(best)?;

    for current in rest {
        let current_float = number_as_float(current)?;
        let is_better = match (current, best) {
            (Val::Int(a), Val::Int(b)) => int_better(*a, *b),
            _ => float_better(current_float, best_float),
        };
        if is_better {
            best = current;
            best_float = current_float;
        }
    }

    Ok(*best)
}

fn min_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    extremum_fn(args, |a, b| a < b, |a, b| a < b)
}

fn max_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    extremum_fn(args, |a, b| a > b, |a, b| a > b)
}

fn compare_numbers(
    args: &[Val],
    int_cmp: fn(i64, i64) -> bool,
    float_cmp: fn(f64, f64) -> bool,
) -> Result<Val, VmErrorKind> {
    let (mut previous, rest) = args.split_first().ok_or_else(|| {
        std::hint::cold_path();
        VmErrorKind::MissingArgument
    })?;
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

fn less_than_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    compare_numbers(args, |a, b| a < b, |a, b| a < b)
}

fn greater_than_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    compare_numbers(args, |a, b| a > b, |a, b| a > b)
}

fn less_than_or_equal_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    compare_numbers(args, |a, b| a <= b, |a, b| a <= b)
}

fn greater_than_or_equal_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    compare_numbers(args, |a, b| a >= b, |a, b| a >= b)
}

fn vals_equal_atom(heap: &Heap, lhs: &Val, rhs: &Val) -> Result<bool, VmErrorKind> {
    match (lhs, rhs) {
        (Val::Int(a), Val::Float(b)) | (Val::Float(b), Val::Int(a)) => Ok((*a as f64) == *b),
        (Val::EmptyString, Val::EmptyString) => Ok(true),
        (Val::EmptyString, Val::String(h)) | (Val::String(h), Val::EmptyString) => {
            Ok(heap.strings.get(*h)?.is_empty())
        }
        (Val::String(a), Val::String(b)) => {
            let lhs = heap.strings.get(*a)?;
            if a == b {
                return Ok(true);
            }
            let rhs = heap.strings.get(*b)?;
            Ok(lhs == rhs)
        }
        (Val::BytecodeFunction(a), Val::BytecodeFunction(b)) => {
            heap.bytecode_functions.get(*a)?;
            if a == b {
                return Ok(true);
            }
            heap.bytecode_functions.get(*b)?;
            Ok(false)
        }
        (Val::ClosureFunction(a), Val::ClosureFunction(b)) => {
            heap.closure_functions.get(*a)?;
            if a == b {
                return Ok(true);
            }
            heap.closure_functions.get(*b)?;
            Ok(false)
        }
        _ => Ok(lhs == rhs),
    }
}

#[derive(Eq, Hash, PartialEq)]
pub(crate) enum VisitedKey {
    Pair(Handle<Pair>, Handle<Pair>),
    Vec(Handle<Vec<Val>>, Handle<Vec<Val>>),
    Custom(Handle<CustomObject>, Handle<CustomObject>),
}

pub(crate) fn vals_equal_rec(
    heap: &Heap,
    lhs: &Val,
    rhs: &Val,
    visited: &mut HashSet<VisitedKey>,
) -> Result<bool, VmErrorKind> {
    match (lhs, rhs) {
        (Val::Vec(a), Val::Vec(b)) => {
            let a_items = heap.vecs.get(*a)?;
            if a == b {
                return Ok(true);
            }
            let b_items = heap.vecs.get(*b)?;
            if !visited.insert(VisitedKey::Vec(*a, *b)) {
                return Ok(true);
            }
            if a_items.len() != b_items.len() {
                return Ok(false);
            }
            for (x, y) in a_items.iter().zip(b_items.iter()) {
                if !vals_equal_rec(heap, x, y, visited)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        (Val::Pair(a), Val::Pair(b)) => {
            let mut cur_a = *a;
            let mut cur_b = *b;
            loop {
                let a_ref = heap.pairs.get(cur_a)?;
                if cur_a == cur_b {
                    return Ok(true);
                }
                let b_ref = heap.pairs.get(cur_b)?;
                if !visited.insert(VisitedKey::Pair(cur_a, cur_b)) {
                    return Ok(true);
                }
                if !vals_equal_rec(heap, &a_ref.car, &b_ref.car, visited)? {
                    return Ok(false);
                }
                match (&a_ref.cdr, &b_ref.cdr) {
                    (Val::Pair(next_a), Val::Pair(next_b)) => {
                        cur_a = *next_a;
                        cur_b = *next_b;
                    }
                    (other_a, other_b) => return vals_equal_rec(heap, other_a, other_b, visited),
                }
            }
        }
        (Val::Custom(a), Val::Custom(b)) => {
            let a_obj = heap.custom.get(*a)?;
            if a == b {
                return Ok(true);
            }
            let b_obj = heap.custom.get(*b)?;
            if !visited.insert(VisitedKey::Custom(*a, *b)) {
                return Ok(true);
            }
            let mut ctx = EqContext::new(heap, visited);
            a_obj.eq_erased(b_obj, &mut ctx)
        }
        _ => vals_equal_atom(heap, lhs, rhs),
    }
}

fn vals_equal(heap: &Heap, lhs: &Val, rhs: &Val) -> Result<bool, VmErrorKind> {
    match (lhs, rhs) {
        (Val::Vec(_), Val::Vec(_))
        | (Val::Pair(_), Val::Pair(_))
        | (Val::Custom(_), Val::Custom(_)) => {
            let mut visited = HashSet::new();
            vals_equal_rec(heap, lhs, rhs, &mut visited)
        }
        _ => vals_equal_atom(heap, lhs, rhs),
    }
}

fn all_vals_equal(heap: &Heap, args: &[Val]) -> Result<bool, VmErrorKind> {
    let (first, rest) = args.split_first().ok_or_else(|| {
        std::hint::cold_path();
        VmErrorKind::MissingArgument
    })?;
    for arg in rest {
        if !vals_equal(heap, first, arg)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn equal_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    Ok(Val::Bool(all_vals_equal(heap, args)?))
}

fn not_equal_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    Ok(Val::Bool(!all_vals_equal(heap, args)?))
}

fn eq_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [lhs, rhs] = exact_args::<2>(args)?;
    let same = match (lhs, rhs) {
        (Val::Nil, Val::Nil) => true,
        (Val::Undefined, Val::Undefined) => true,
        (Val::Bool(a), Val::Bool(b)) => a == b,
        (Val::Int(a), Val::Int(b)) => a == b,
        (Val::Float(a), Val::Float(b)) => a == b,
        (Val::Symbol(a), Val::Symbol(b)) => a == b,
        (Val::EmptyString, Val::EmptyString) => true,
        (Val::String(a), Val::String(b)) => a == b,
        (Val::Pair(a), Val::Pair(b)) => a == b,
        (Val::Vec(a), Val::Vec(b)) => a == b,
        (Val::NativeFunction(a), Val::NativeFunction(b)) => std::ptr::eq(*a, *b),
        (Val::BytecodeFunction(a), Val::BytecodeFunction(b)) => a == b,
        (Val::ClosureFunction(a), Val::ClosureFunction(b)) => a == b,
        (Val::Custom(a), Val::Custom(b)) => a == b,
        _ => false,
    };
    Ok(Val::Bool(same))
}

fn not_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::Bool(val.is_falsey()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};
    use smol_str::SmolStr;

    #[test]
    fn multiply_with_no_args_returns_one() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(*)"), Ok(Val::Int(1)));
    }

    #[test]
    fn multiply_ints_returns_product() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(* 6 7)"), Ok(Val::Int(42)));
        assert_eq!(vm.eval_str("(* 2 3 4)"), Ok(Val::Int(24)));
    }

    #[test]
    fn multiply_mixed_int_and_float_returns_float() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(* 2 3.5)"), Ok(Val::Float(7.0)));
    }

    #[test]
    fn multiply_overflowing_int_returns_overflow_error() {
        let mut vm = Vm::new();
        assert_eq!(
            multiply_fn(vm.heap_mut(), &[Val::Int(i64::MAX), Val::Int(2)]),
            Err(VmErrorKind::IntegerOverflow)
        );
    }

    #[test]
    fn multiply_non_number_returns_type_error() {
        let mut vm = Vm::new();
        let err = vm.eval_str(r#"(* 1 "a")"#).unwrap_err();
        assert_vm_err!(
            Err::<Val, _>(err),
            matches VmErrorKind::InvalidType {
                expected: "number",
                actual: Val::String(h),
            } if vm.heap().strings.get(h).map(SmolStr::as_str) == Ok("a")
        );
    }

    #[test]
    fn divide_numbers_returns_float_quotient() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(/ 4 2)"), Ok(Val::Float(2.0)));
        assert_eq!(vm.eval_str("(/ 5 2)"), Ok(Val::Float(2.5)));
        assert_eq!(vm.eval_str("(/ 20 2 5)"), Ok(Val::Float(2.0)));
        assert_eq!(vm.eval_str("(/ 4.0 2)"), Ok(Val::Float(2.0)));
    }

    #[test]
    fn divide_single_number_returns_reciprocal() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(/ 2)"), Ok(Val::Float(0.5)));
    }

    #[test]
    fn divide_by_zero_returns_division_by_zero_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(/ 1 0)"), VmErrorKind::DivisionByZero);
        assert_vm_err!(vm.eval_str("(/ 1 0.0)"), VmErrorKind::DivisionByZero);
        assert_vm_err!(vm.eval_str("(/ 0)"), VmErrorKind::DivisionByZero);
    }

    #[test]
    fn divide_with_no_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(/)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn divide_non_number_returns_type_error() {
        let mut vm = Vm::new();
        let err = vm.eval_str(r#"(/ 1 "a")"#).unwrap_err();
        assert_vm_err!(
            Err::<Val, _>(err),
            matches VmErrorKind::InvalidType {
                expected: "number",
                actual: Val::String(h),
            } if vm.heap().strings.get(h).map(SmolStr::as_str) == Ok("a")
        );
    }

    #[test]
    fn modulo_ints_returns_floored_remainder() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(mod 10 3)"), Ok(Val::Int(1)));
        assert_eq!(vm.eval_str("(mod -1 3)"), Ok(Val::Int(2)));
        assert_eq!(vm.eval_str("(mod 1 -3)"), Ok(Val::Int(-2)));
        assert_eq!(vm.eval_str("(mod -1 -3)"), Ok(Val::Int(-1)));
    }

    #[test]
    fn modulo_floats_returns_floored_remainder() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(mod 5.5 2)"), Ok(Val::Float(1.5)));
        assert_eq!(vm.eval_str("(mod -0.5 2)"), Ok(Val::Float(1.5)));
    }

    #[test]
    fn modulo_by_zero_returns_division_by_zero_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(mod 10 0)"), VmErrorKind::DivisionByZero);
        assert_vm_err!(vm.eval_str("(mod 10.0 0.0)"), VmErrorKind::DivisionByZero);
    }

    #[test]
    fn modulo_min_int_by_neg_one_returns_overflow_error() {
        let mut vm = Vm::new();
        assert_eq!(
            mod_fn(vm.heap_mut(), &[Val::Int(i64::MIN), Val::Int(-1)]),
            Err(VmErrorKind::IntegerOverflow)
        );
    }

    #[test]
    fn modulo_with_too_few_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(mod 1)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn modulo_with_too_many_args_returns_too_many_arguments_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(mod 1 2 3)"), VmErrorKind::TooManyArguments);
    }

    #[test]
    fn abs_returns_non_negative_magnitude() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(abs -5)"), Ok(Val::Int(5)));
        assert_eq!(vm.eval_str("(abs 5)"), Ok(Val::Int(5)));
        assert_eq!(vm.eval_str("(abs -2.5)"), Ok(Val::Float(2.5)));
    }

    #[test]
    fn abs_of_min_int_returns_overflow_error() {
        let mut vm = Vm::new();
        assert_eq!(
            abs_fn(vm.heap_mut(), &[Val::Int(i64::MIN)]),
            Err(VmErrorKind::IntegerOverflow)
        );
    }

    #[test]
    fn abs_with_too_few_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(abs)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn abs_with_too_many_args_returns_too_many_arguments_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(abs 1 2)"), VmErrorKind::TooManyArguments);
    }

    #[test]
    fn min_returns_smallest_number() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(min 3 1 2)"), Ok(Val::Int(1)));
        assert_eq!(vm.eval_str("(min 3 1.5 2)"), Ok(Val::Float(1.5)));
        assert_eq!(vm.eval_str("(min 5)"), Ok(Val::Int(5)));
    }

    #[test]
    fn min_with_no_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(min)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn max_returns_largest_number() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(max 3 1 2)"), Ok(Val::Int(3)));
        assert_eq!(vm.eval_str("(max 1 3.5 2)"), Ok(Val::Float(3.5)));
        assert_eq!(vm.eval_str("(max 5)"), Ok(Val::Int(5)));
    }

    #[test]
    fn max_with_no_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(max)"), VmErrorKind::MissingArgument);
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
    }

    #[test]
    fn numeric_comparison_with_no_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(>)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn equal_compares_values_and_mixed_numbers() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(= 1 1 1)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(= 1 1.0)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(= 1 2)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str(r#"(= "a" "a")"#), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(= #true #false)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(= (vec 1 2) (vec 1 2))"), Ok(Val::Bool(true)));
    }

    #[test]
    fn equal_with_no_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(=)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn not_equal_detects_any_distinct_value() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(!= 1 2)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(!= 1 1)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(!= 1 1.0)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(!= 1 1 2)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(!= 1)"), Ok(Val::Bool(false)));
    }

    #[test]
    fn not_equal_with_no_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(!=)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn identity_equality_requires_same_primitive_type_and_value() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(eq? 1 1)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(eq? 1 1.0)"), Ok(Val::Bool(false)));
    }

    #[test]
    fn identity_equality_compares_heap_objects_and_functions_by_identity() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(eq? + +)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(eq? + -)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(eq? (vec 1) (vec 1))"), Ok(Val::Bool(false)));
        assert_eq!(
            vm.eval_str("(define xs (vec 1)) (eq? xs xs)"),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval_str(r#"(eq? (str "a" "b") (str "a" "b"))"#),
            Ok(Val::Bool(false))
        );
        assert_eq!(
            vm.eval_str(r#"(define s (str "a" "b")) (eq? s s)"#),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval_str("(define f (lambda (x) x)) (eq? f f)"),
            Ok(Val::Bool(true))
        );
    }

    #[test]
    fn identity_equality_with_too_few_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(eq? 1)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn identity_equality_with_too_many_args_returns_too_many_arguments_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(eq? 1 2 3)"), VmErrorKind::TooManyArguments);
    }

    #[test]
    fn closures_compare_equal_only_by_identity() {
        let mut vm = Vm::new();
        let res = vm
            .eval_str(
                "
                (define (make x) (lambda () x))
                (define f (make 1))
                (define g (make 1))
                (list (eq? f f) (eq? f g) (= f f) (= f g))
                ",
            )
            .unwrap();
        assert_eq!(
            res.formatted(vm.heap()).to_string(),
            "(#true #false #true #false)"
        );
    }

    #[test]
    fn self_referential_closure_compares_equal_without_recursing_infinitely() {
        let mut vm = Vm::new();
        let self_ref_res = vm
            .eval_str(
                "
                (import vec)
                (let ((v (vec)))
                  (define self-ref (lambda () v))
                  (vec.push! v self-ref)
                  (list (= self-ref self-ref) (eq? self-ref self-ref)))
                ",
            )
            .unwrap();
        assert_eq!(
            self_ref_res.formatted(vm.heap()).to_string(),
            "(#true #true)"
        );
    }

    #[test]
    fn self_referential_vec_compares_equal_without_recursing_infinitely() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(import vec) (define xs (vec 1)) (vec.push! xs xs) (= xs xs)"),
            Ok(Val::Bool(true))
        );
    }

    #[test]
    fn structural_equality_compares_pairs_and_nested_numbers() {
        let mut vm = Vm::new();
        let list_a = Val::list(&mut vm.heap_mut().pairs, [Val::Int(1), Val::Int(2)]).unwrap();
        let list_b = Val::list(&mut vm.heap_mut().pairs, [Val::Int(1), Val::Float(2.0)]).unwrap();
        let list_c = Val::list(&mut vm.heap_mut().pairs, [Val::Int(1), Val::Int(3)]).unwrap();
        let vec_a = Val::Vec(
            vm.heap_mut()
                .vecs
                .insert(vec![Val::Int(1), Val::Int(2)])
                .unwrap(),
        );

        assert_eq!(
            vm.eval(Val::NativeFunction(&EQUAL_FN), [list_a, list_b]),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&EQUAL_FN), [list_a, list_c]),
            Ok(Val::Bool(false))
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&EQUAL_FN), [list_a, vec_a]),
            Ok(Val::Bool(false))
        );
    }

    #[test]
    fn identity_equality_distinguishes_distinct_pair_allocations() {
        let mut vm = Vm::new();
        let list_a = Val::list(&mut vm.heap_mut().pairs, [Val::Int(1), Val::Int(2)]).unwrap();
        let list_b = Val::list(&mut vm.heap_mut().pairs, [Val::Int(1), Val::Int(2)]).unwrap();

        assert_eq!(
            vm.eval(Val::NativeFunction(&EQ_FN), [list_a, list_a]),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&EQ_FN), [list_a, list_b]),
            Ok(Val::Bool(false))
        );
    }

    #[test]
    fn cyclic_pairs_compare_for_equality_without_recursing_infinitely() {
        let mut vm = Vm::new();
        let cyc1 = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::Int(1), Val::Nil))
            .unwrap();
        vm.heap_mut().pairs.get_mut(cyc1).unwrap().cdr = Val::Pair(cyc1);
        let cyc2 = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::Int(1), Val::Nil))
            .unwrap();
        vm.heap_mut().pairs.get_mut(cyc2).unwrap().cdr = Val::Pair(cyc2);
        let cyc3 = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::Int(2), Val::Nil))
            .unwrap();
        vm.heap_mut().pairs.get_mut(cyc3).unwrap().cdr = Val::Pair(cyc3);

        assert_eq!(
            vm.eval(
                Val::NativeFunction(&EQUAL_FN),
                [Val::Pair(cyc1), Val::Pair(cyc1)]
            ),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval(
                Val::NativeFunction(&EQUAL_FN),
                [Val::Pair(cyc1), Val::Pair(cyc2)]
            ),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval(
                Val::NativeFunction(&EQUAL_FN),
                [Val::Pair(cyc1), Val::Pair(cyc3)]
            ),
            Ok(Val::Bool(false))
        );
    }

    #[test]
    fn not_negates_truthiness() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(not #false)"), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str("(not #true)"), Ok(Val::Bool(false)));
        assert_eq!(vm.eval_str("(not 0)"), Ok(Val::Bool(false)));
    }

    #[test]
    fn not_with_too_few_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(not)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn not_with_too_many_args_returns_too_many_arguments_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(not #true #false)"),
            VmErrorKind::TooManyArguments
        );
    }

    #[test]
    fn empty_string_equality_matches_sentinel_and_heap_empty_string() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();

        assert_eq!(vm.eval_str(r#"(= "" (str))"#), Ok(Val::Bool(true)));
        assert_eq!(vm.eval_str(r#"(eq? "" (str))"#), Ok(Val::Bool(true)));
        assert_eq!(
            vm.eval_str(r#"(eq? (str.trim "   ") (str.slice "abc" 1 1))"#),
            Ok(Val::Bool(true))
        );

        let heap_empty = Val::String(vm.heap_mut().strings.insert(SmolStr::default()).unwrap());
        assert_eq!(
            vm.eval(
                Val::NativeFunction(&EQUAL_FN),
                [Val::EmptyString, heap_empty]
            ),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval(
                Val::NativeFunction(&EQUAL_FN),
                [heap_empty, Val::EmptyString]
            ),
            Ok(Val::Bool(true))
        );
    }

    #[test]
    fn default_custom_equality_matches_only_by_identity() {
        use crate::val::CustomType;

        #[derive(Debug)]
        struct Token;
        impl CustomType for Token {
            const TYPE_NAME: &'static str = "token";
        }

        let mut vm = Vm::new();
        let a = Val::custom(&mut vm.heap_mut().custom, Token).unwrap();
        let b = Val::custom(&mut vm.heap_mut().custom, Token).unwrap();

        assert_eq!(
            vm.eval(Val::NativeFunction(&EQUAL_FN), [a, a]),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&EQUAL_FN), [a, b]),
            Ok(Val::Bool(false))
        );
    }

    #[test]
    fn custom_structural_equality_compares_fields_and_distinguishes_different_types() {
        use crate::val::{CustomType, EqContext};

        #[derive(Debug)]
        struct BoxA(Val);
        impl CustomType for BoxA {
            const TYPE_NAME: &'static str = "box-a";

            fn eq(&self, other: &Self, ctx: &mut EqContext<'_>) -> Result<bool, VmErrorKind> {
                ctx.vals_equal(self.0, other.0)
            }
        }

        #[derive(Debug)]
        struct BoxB(Val);
        impl CustomType for BoxB {
            const TYPE_NAME: &'static str = "box-b";

            fn eq(&self, other: &Self, ctx: &mut EqContext<'_>) -> Result<bool, VmErrorKind> {
                ctx.vals_equal(self.0, other.0)
            }
        }

        let mut vm = Vm::new();
        let a1 = Val::custom(&mut vm.heap_mut().custom, BoxA(Val::Int(2))).unwrap();
        let a2 = Val::custom(&mut vm.heap_mut().custom, BoxA(Val::Float(2.0))).unwrap();
        let a3 = Val::custom(&mut vm.heap_mut().custom, BoxA(Val::Int(3))).unwrap();
        let b1 = Val::custom(&mut vm.heap_mut().custom, BoxB(Val::Int(2))).unwrap();

        assert_eq!(
            vm.eval(Val::NativeFunction(&EQUAL_FN), [a1, a2]),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&EQUAL_FN), [a1, a3]),
            Ok(Val::Bool(false))
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&EQUAL_FN), [a1, b1]),
            Ok(Val::Bool(false))
        );
    }

    #[test]
    fn identity_equality_distinguishes_distinct_custom_allocations() {
        use crate::val::{CustomType, EqContext};

        #[derive(Debug)]
        struct Num(i64);
        impl CustomType for Num {
            const TYPE_NAME: &'static str = "num";

            fn eq(&self, other: &Self, _ctx: &mut EqContext<'_>) -> Result<bool, VmErrorKind> {
                Ok(self.0 == other.0)
            }
        }

        let mut vm = Vm::new();
        let a = Val::custom(&mut vm.heap_mut().custom, Num(5)).unwrap();
        let b = Val::custom(&mut vm.heap_mut().custom, Num(5)).unwrap();

        assert_eq!(
            vm.eval(Val::NativeFunction(&EQ_FN), [a, a]),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&EQ_FN), [a, b]),
            Ok(Val::Bool(false))
        );
    }

    #[test]
    fn cyclic_custom_objects_compare_for_equality_without_recursing_infinitely() {
        use crate::val::{CustomType, EqContext};

        #[derive(Debug)]
        struct Node {
            label: i64,
            next: Val,
        }
        impl CustomType for Node {
            const TYPE_NAME: &'static str = "node";

            fn eq(&self, other: &Self, ctx: &mut EqContext<'_>) -> Result<bool, VmErrorKind> {
                Ok(self.label == other.label && ctx.vals_equal(self.next, other.next)?)
            }
        }

        let mut vm = Vm::new();
        let a = Val::custom(
            &mut vm.heap_mut().custom,
            Node {
                label: 1,
                next: Val::Nil,
            },
        )
        .unwrap();
        a.try_as_custom_mut::<Node>(&mut vm.heap_mut().custom)
            .unwrap()
            .next = a;

        let b = Val::custom(
            &mut vm.heap_mut().custom,
            Node {
                label: 1,
                next: Val::Nil,
            },
        )
        .unwrap();
        b.try_as_custom_mut::<Node>(&mut vm.heap_mut().custom)
            .unwrap()
            .next = b;

        let c = Val::custom(
            &mut vm.heap_mut().custom,
            Node {
                label: 2,
                next: Val::Nil,
            },
        )
        .unwrap();
        c.try_as_custom_mut::<Node>(&mut vm.heap_mut().custom)
            .unwrap()
            .next = c;

        assert_eq!(
            vm.eval(Val::NativeFunction(&EQUAL_FN), [a, b]),
            Ok(Val::Bool(true))
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&EQUAL_FN), [a, c]),
            Ok(Val::Bool(false))
        );
    }
}
