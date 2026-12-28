use std::collections::HashSet;

use crate::{
    Handle, Heap, Map, Pair,
    builtins::exact_args,
    error::VmErrorKind,
    val::{Val, ValRepr, function::NativeFunction},
};

pub(crate) static PLUS_FN: NativeFunction = NativeFunction::new(
    "+",
    plus_fn,
    "(+ num ...)\nReturn the sum of all numeric arguments, or 0 with no arguments.",
);
pub(super) static MINUS_FN: NativeFunction = NativeFunction::new(
    "-",
    minus_fn,
    "(- num ...)\nNegate a single number, or subtract subsequent numbers from the first.",
);
pub(super) static MULTIPLY_FN: NativeFunction = NativeFunction::new(
    "*",
    multiply_fn,
    "(* num ...)\nReturn the product of all numeric arguments, or 1 with no arguments.",
);
pub(super) static DIVIDE_FN: NativeFunction = NativeFunction::new(
    "/",
    divide_fn,
    "(/ num ...)\nReturn the reciprocal of a single number, or divide the first by the rest as a float.",
);
pub(super) static MOD_FN: NativeFunction = NativeFunction::new(
    "mod",
    mod_fn,
    "(mod a b)\nReturn the floored modulo of a by b (same sign as b).",
);
pub(super) static ABS_FN: NativeFunction = NativeFunction::new(
    "abs",
    abs_fn,
    "(abs num)\nReturn the absolute value of a number.",
);
pub(super) static MIN_FN: NativeFunction = NativeFunction::new(
    "min",
    min_fn,
    "(min num ...)\nReturn the smallest of one or more numbers.",
);
pub(super) static MAX_FN: NativeFunction = NativeFunction::new(
    "max",
    max_fn,
    "(max num ...)\nReturn the largest of one or more numbers.",
);
pub(super) static LESS_THAN_FN: NativeFunction = NativeFunction::new(
    "<",
    less_than_fn,
    "(< num ...)\nReturn #true if numbers are in strictly increasing order.",
);
pub(super) static GREATER_THAN_FN: NativeFunction = NativeFunction::new(
    ">",
    greater_than_fn,
    "(> num ...)\nReturn #true if numbers are in strictly decreasing order.",
);
pub(super) static LESS_THAN_OR_EQUAL_FN: NativeFunction = NativeFunction::new(
    "<=",
    less_than_or_equal_fn,
    "(<= num ...)\nReturn #true if numbers are in non-decreasing order.",
);
pub(super) static GREATER_THAN_OR_EQUAL_FN: NativeFunction = NativeFunction::new(
    ">=",
    greater_than_or_equal_fn,
    "(>= num ...)\nReturn #true if numbers are in non-increasing order.",
);
pub(super) static EQUAL_FN: NativeFunction = NativeFunction::new(
    "=",
    equal_fn,
    "(= val ...)\nReturn #true if all arguments are structurally equal (ints and floats compare by numeric value).",
);
pub(super) static NOT_EQUAL_FN: NativeFunction = NativeFunction::new(
    "!=",
    not_equal_fn,
    "(!= val ...)\nReturn #true if not all arguments are structurally equal.",
);
pub(super) static EQ_FN: NativeFunction = NativeFunction::new(
    "eq?",
    eq_fn,
    "(eq? a b)\nReturn #true if a and b are the same object (by identity for heap values, or equal value and type for primitives).",
);
pub(super) static NOT_FN: NativeFunction = NativeFunction::new(
    "not",
    not_fn,
    "(not val)\nReturn #true if val is #false, otherwise #false.",
);

fn plus_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let mut int_sum = 0;
    let mut float_sum = 0.0;
    let mut has_float = false;
    for arg in args {
        match arg.repr() {
            ValRepr::Int(x) => int_sum += x,
            ValRepr::Float(x) => {
                float_sum += x;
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
        Val::float(int_sum as f64 + float_sum)
    } else {
        Val::int(int_sum)
    };
    Ok(sum)
}

fn number_as_float(value: &Val) -> Result<f64, VmErrorKind> {
    match value.repr() {
        ValRepr::Int(int_val) => Ok(int_val as f64),
        ValRepr::Float(float_val) => Ok(float_val),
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
        return match first.repr() {
            ValRepr::Int(value) => value.checked_neg().map(Val::int).ok_or_else(|| {
                std::hint::cold_path();
                VmErrorKind::IntegerOverflow
            }),
            _ => Ok(Val::float(-number_as_float(first)?)),
        };
    }

    let mut difference = *first;
    for arg in rest {
        difference = match (difference.repr(), arg.repr()) {
            (ValRepr::Int(lhs), ValRepr::Int(rhs)) => {
                lhs.checked_sub(rhs).map(Val::int).ok_or_else(|| {
                    std::hint::cold_path();
                    VmErrorKind::IntegerOverflow
                })?
            }
            _ => Val::float(number_as_float(&difference)? - number_as_float(arg)?),
        };
    }
    Ok(difference)
}

fn multiply_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let mut product = Val::int(1);
    for arg in args {
        product = match (product.repr(), arg.repr()) {
            (ValRepr::Int(lhs), ValRepr::Int(rhs)) => {
                lhs.checked_mul(rhs).map(Val::int).ok_or_else(|| {
                    std::hint::cold_path();
                    VmErrorKind::IntegerOverflow
                })?
            }
            _ => Val::float(number_as_float(&product)? * number_as_float(arg)?),
        };
    }
    Ok(product)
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
        return Ok(Val::float(1.0 / first_float));
    }

    let mut quotient = first_float;
    for arg in rest {
        let denom = number_as_float(arg)?;
        if denom == 0.0 {
            return Err(VmErrorKind::DivisionByZero);
        }
        quotient /= denom;
    }
    Ok(Val::float(quotient))
}

fn mod_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [lhs, rhs] = exact_args::<2>(args)?;
    match (lhs.repr(), rhs.repr()) {
        (ValRepr::Int(a), ValRepr::Int(b)) => {
            if b == 0 {
                return Err(VmErrorKind::DivisionByZero);
            }
            let remainder = a.checked_rem(b).ok_or_else(|| {
                std::hint::cold_path();
                VmErrorKind::IntegerOverflow
            })?;
            let floored_mod = if (remainder > 0 && b < 0) || (remainder < 0 && b > 0) {
                remainder + b
            } else {
                remainder
            };
            Ok(Val::int(floored_mod))
        }
        _ => {
            let a = number_as_float(lhs)?;
            let b = number_as_float(rhs)?;
            if b == 0.0 {
                return Err(VmErrorKind::DivisionByZero);
            }
            let remainder = a % b;
            let floored_mod = if (remainder > 0.0 && b < 0.0) || (remainder < 0.0 && b > 0.0) {
                remainder + b
            } else {
                remainder
            };
            Ok(Val::float(floored_mod))
        }
    }
}

fn abs_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    match val.repr() {
        ValRepr::Int(n) => n.checked_abs().map(Val::int).ok_or_else(|| {
            std::hint::cold_path();
            VmErrorKind::IntegerOverflow
        }),
        ValRepr::Float(x) => Ok(Val::float(x.abs())),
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
        let is_better = match (current.repr(), best.repr()) {
            (ValRepr::Int(a), ValRepr::Int(b)) => int_better(a, b),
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
        result &= match (previous.repr(), current.repr()) {
            (ValRepr::Int(lhs), ValRepr::Int(rhs)) => int_cmp(lhs, rhs),
            _ => float_cmp(previous_float, current_float),
        };
        previous = current;
        previous_float = current_float;
    }

    Ok(Val::bool(result))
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
    match (lhs.repr(), rhs.repr()) {
        (ValRepr::Int(a), ValRepr::Float(b)) | (ValRepr::Float(b), ValRepr::Int(a)) => {
            Ok((a as f64) == b)
        }
        (ValRepr::ShortString(a), ValRepr::ShortString(b)) => Ok(a == b),
        (ValRepr::ShortString(short), ValRepr::String(handle))
        | (ValRepr::String(handle), ValRepr::ShortString(short)) => {
            Ok(heap.strings.get(handle)?.as_str() == short.as_str())
        }
        (ValRepr::String(a), ValRepr::String(b)) => {
            let lhs_str = heap.strings.get(a)?;
            if a == b {
                return Ok(true);
            }
            let rhs_str = heap.strings.get(b)?;
            Ok(lhs_str == rhs_str)
        }
        (ValRepr::BytecodeFunction(a), ValRepr::BytecodeFunction(b)) => {
            heap.bytecode_functions.get(a)?;
            if a == b {
                return Ok(true);
            }
            heap.bytecode_functions.get(b)?;
            Ok(false)
        }
        (ValRepr::ClosureFunction(a), ValRepr::ClosureFunction(b)) => {
            heap.closure_functions.get(a)?;
            if a == b {
                return Ok(true);
            }
            heap.closure_functions.get(b)?;
            Ok(false)
        }
        (ValRepr::Custom(a), ValRepr::Custom(b)) => {
            heap.custom_vals.get(a)?;
            if a == b {
                return Ok(true);
            }
            heap.custom_vals.get(b)?;
            Ok(false)
        }
        _ => Ok(lhs == rhs),
    }
}

#[derive(Eq, Hash, PartialEq)]
enum VisitedKey {
    Pair(Handle<Pair>, Handle<Pair>),
    Map(Handle<Map>, Handle<Map>),
    Vec(Handle<Vec<Val>>, Handle<Vec<Val>>),
}

fn push_if_compound(
    heap: &Heap,
    lhs: Val,
    rhs: Val,
    stack: &mut Vec<(Val, Val)>,
) -> Result<bool, VmErrorKind> {
    match (lhs.repr(), rhs.repr()) {
        (ValRepr::Vec(_), ValRepr::Vec(_))
        | (ValRepr::Map(_), ValRepr::Map(_))
        | (ValRepr::Pair(_), ValRepr::Pair(_)) => {
            stack.push((lhs, rhs));
            Ok(true)
        }
        _ => vals_equal_atom(heap, &lhs, &rhs),
    }
}

fn vals_equal_compound(heap: &Heap, lhs: Val, rhs: Val) -> Result<bool, VmErrorKind> {
    let mut visited = HashSet::new();
    let mut stack = vec![(lhs, rhs)];
    while let Some((lhs, rhs)) = stack.pop() {
        match (lhs.repr(), rhs.repr()) {
            (ValRepr::Vec(a), ValRepr::Vec(b)) => {
                let a_items = heap.vecs.get(a)?;
                if a == b {
                    continue;
                }
                let b_items = heap.vecs.get(b)?;
                if a_items.len() != b_items.len() {
                    return Ok(false);
                }
                if !visited.insert(VisitedKey::Vec(a, b)) {
                    continue;
                }
                for (x, y) in a_items.iter().zip(b_items.iter()) {
                    if !push_if_compound(heap, *x, *y, &mut stack)? {
                        return Ok(false);
                    }
                }
            }
            (ValRepr::Map(a), ValRepr::Map(b)) => {
                let a_map = heap.maps.get(a)?;
                if a == b {
                    continue;
                }
                let b_map = heap.maps.get(b)?;
                if a_map.len() != b_map.len() {
                    return Ok(false);
                }
                if !visited.insert(VisitedKey::Map(a, b)) {
                    continue;
                }
                for (key, a_val) in a_map.iter() {
                    let Some(b_val) = b_map.get(key) else {
                        return Ok(false);
                    };
                    if !push_if_compound(heap, a_val, b_val, &mut stack)? {
                        return Ok(false);
                    }
                }
            }
            (ValRepr::Pair(a), ValRepr::Pair(b)) => {
                let mut cur_a = a;
                let mut cur_b = b;
                loop {
                    let a_pair = heap.pairs.get(cur_a)?;
                    if cur_a == cur_b {
                        break;
                    }
                    let b_pair = heap.pairs.get(cur_b)?;
                    if !visited.insert(VisitedKey::Pair(cur_a, cur_b)) {
                        break;
                    }
                    if !push_if_compound(heap, a_pair.car, b_pair.car, &mut stack)? {
                        return Ok(false);
                    }
                    match (a_pair.cdr.repr(), b_pair.cdr.repr()) {
                        (ValRepr::Pair(next_a), ValRepr::Pair(next_b)) => {
                            cur_a = next_a;
                            cur_b = next_b;
                        }
                        _ => {
                            if !push_if_compound(heap, a_pair.cdr, b_pair.cdr, &mut stack)? {
                                return Ok(false);
                            }
                            break;
                        }
                    }
                }
            }
            _ => {
                if !vals_equal_atom(heap, &lhs, &rhs)? {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

fn vals_equal(heap: &Heap, lhs: &Val, rhs: &Val) -> Result<bool, VmErrorKind> {
    match (lhs.repr(), rhs.repr()) {
        (ValRepr::Vec(_), ValRepr::Vec(_))
        | (ValRepr::Map(_), ValRepr::Map(_))
        | (ValRepr::Pair(_), ValRepr::Pair(_)) => vals_equal_compound(heap, *lhs, *rhs),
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
    Ok(Val::bool(all_vals_equal(heap, args)?))
}

fn not_equal_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    Ok(Val::bool(!all_vals_equal(heap, args)?))
}

fn eq_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [lhs, rhs] = exact_args::<2>(args)?;
    let same = match lhs.repr() {
        ValRepr::Nil => rhs.is_nil(),
        ValRepr::Undefined => rhs.is_undefined(),
        ValRepr::Bool(a) => matches!(rhs.repr(), ValRepr::Bool(b) if a == b),
        ValRepr::Int(a) => matches!(rhs.repr(), ValRepr::Int(b) if a == b),
        ValRepr::Float(a) => matches!(rhs.repr(), ValRepr::Float(b) if a == b),
        ValRepr::Symbol(a) => matches!(rhs.repr(), ValRepr::Symbol(b) if a == b),
        ValRepr::Keyword(a) => matches!(rhs.repr(), ValRepr::Keyword(b) if a == b),
        ValRepr::ShortString(a) => matches!(rhs.repr(), ValRepr::ShortString(b) if a == b),
        ValRepr::String(a) => matches!(rhs.repr(), ValRepr::String(b) if a == b),
        ValRepr::Pair(a) => matches!(rhs.repr(), ValRepr::Pair(b) if a == b),
        ValRepr::Map(a) => matches!(rhs.repr(), ValRepr::Map(b) if a == b),
        ValRepr::Vec(a) => matches!(rhs.repr(), ValRepr::Vec(b) if a == b),
        ValRepr::NativeFunction(a) => {
            matches!(rhs.repr(), ValRepr::NativeFunction(b) if std::ptr::eq(a, b))
        }
        ValRepr::BytecodeFunction(a) => {
            matches!(rhs.repr(), ValRepr::BytecodeFunction(b) if a == b)
        }
        ValRepr::ClosureFunction(a) => matches!(rhs.repr(), ValRepr::ClosureFunction(b) if a == b),
        ValRepr::Custom(a) => matches!(rhs.repr(), ValRepr::Custom(b) if a == b),
    };
    Ok(Val::bool(same))
}

fn not_fn(_heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [val] = exact_args::<1>(args)?;
    Ok(Val::bool(val.is_falsey()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};
    use smol_str::SmolStr;

    #[test]
    fn multiply_with_no_args_returns_one() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(*)"), Ok(Val::int(1)));
    }

    #[test]
    fn multiply_ints_returns_product() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(* 6 7)"), Ok(Val::int(42)));
        assert_eq!(vm.eval_str("(* 2 3 4)"), Ok(Val::int(24)));
    }

    #[test]
    fn multiply_mixed_int_and_float_returns_float() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(* 2 3.5)"), Ok(Val::float(7.0)));
    }

    #[test]
    fn multiply_overflowing_int_returns_overflow_error() {
        let mut vm = Vm::new();
        assert_eq!(
            multiply_fn(vm.heap_mut(), &[Val::int(i64::MAX), Val::int(2)]),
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
                actual,
            } if actual.try_as_str(vm.heap()) == Ok("a")
        );
    }

    #[test]
    fn divide_numbers_returns_float_quotient() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(/ 4 2)"), Ok(Val::float(2.0)));
        assert_eq!(vm.eval_str("(/ 5 2)"), Ok(Val::float(2.5)));
        assert_eq!(vm.eval_str("(/ 20 2 5)"), Ok(Val::float(2.0)));
        assert_eq!(vm.eval_str("(/ 4.0 2)"), Ok(Val::float(2.0)));
    }

    #[test]
    fn divide_single_number_returns_reciprocal() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(/ 2)"), Ok(Val::float(0.5)));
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
                actual,
            } if actual.try_as_str(vm.heap()) == Ok("a")
        );
    }

    #[test]
    fn modulo_ints_returns_floored_remainder() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(mod 10 3)"), Ok(Val::int(1)));
        assert_eq!(vm.eval_str("(mod -1 3)"), Ok(Val::int(2)));
        assert_eq!(vm.eval_str("(mod 1 -3)"), Ok(Val::int(-2)));
        assert_eq!(vm.eval_str("(mod -1 -3)"), Ok(Val::int(-1)));
    }

    #[test]
    fn modulo_floats_returns_floored_remainder() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(mod 5.5 2)"), Ok(Val::float(1.5)));
        assert_eq!(vm.eval_str("(mod -0.5 2)"), Ok(Val::float(1.5)));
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
            mod_fn(vm.heap_mut(), &[Val::int(i64::MIN), Val::int(-1)]),
            Err(VmErrorKind::IntegerOverflow)
        );
    }

    #[test]
    fn abs_returns_non_negative_magnitude() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(abs -5)"), Ok(Val::int(5)));
        assert_eq!(vm.eval_str("(abs 5)"), Ok(Val::int(5)));
        assert_eq!(vm.eval_str("(abs -2.5)"), Ok(Val::float(2.5)));
    }

    #[test]
    fn abs_of_min_int_returns_overflow_error() {
        let mut vm = Vm::new();
        assert_eq!(
            abs_fn(vm.heap_mut(), &[Val::int(i64::MIN)]),
            Err(VmErrorKind::IntegerOverflow)
        );
    }

    #[test]
    fn min_returns_smallest_number() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(min 3 1 2)"), Ok(Val::int(1)));
        assert_eq!(vm.eval_str("(min 3 1.5 2)"), Ok(Val::float(1.5)));
        assert_eq!(vm.eval_str("(min 5)"), Ok(Val::int(5)));
    }

    #[test]
    fn min_with_no_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(min)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn max_returns_largest_number() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(max 3 1 2)"), Ok(Val::int(3)));
        assert_eq!(vm.eval_str("(max 1 3.5 2)"), Ok(Val::float(3.5)));
        assert_eq!(vm.eval_str("(max 5)"), Ok(Val::int(5)));
    }

    #[test]
    fn numeric_comparisons_chain_across_ints_and_floats() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(> 3 2 1)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(> 3 2.5 2)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(> 3 3)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(<= 1 2 2 3.5)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(<= 1 3 2)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(>= 3 2 2 1.5)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(>= 3 1 2)"), Ok(Val::FALSE));
    }

    #[test]
    fn numeric_comparison_with_no_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(>)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn equal_compares_values_and_mixed_numbers() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(= 1 1 1)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(= 1 1.0)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(= 1 2)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str(r#"(= "a" "a")"#), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(= #true #false)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(= (vec 1 2) (vec 1 2))"), Ok(Val::TRUE));
    }

    #[test]
    fn equal_with_no_args_returns_missing_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(=)"), VmErrorKind::MissingArgument);
    }

    #[test]
    fn not_equal_detects_any_distinct_value() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(!= 1 2)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(!= 1 1)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(!= 1 1.0)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(!= 1 1 2)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(!= 1)"), Ok(Val::FALSE));
    }

    #[test]
    fn identity_equality_requires_same_primitive_type_and_value() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(eq? 1 1)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(eq? 1 1.0)"), Ok(Val::FALSE));
    }

    #[test]
    fn keywords_compare_equal_by_name_and_stay_distinct_from_symbols() {
        let mut vm = Vm::new();
        let inline_foo = Val::keyword(crate::symbol!("foo"));
        let inline_bar = Val::keyword(crate::symbol!("bar"));
        let sym_foo = Val::symbol(crate::symbol!("foo"));
        let long_a = Val::keyword(vm.heap_mut().symbols.intern("very-long-keyword-name"));
        let long_b = Val::keyword(vm.heap_mut().symbols.intern("very-long-keyword-name"));

        for func in [
            Val::native_function(&EQ_FN),
            Val::native_function(&EQUAL_FN),
        ] {
            assert_eq!(vm.call(func, [inline_foo, inline_foo]), Ok(Val::TRUE));
            assert_eq!(vm.call(func, [long_a, long_b]), Ok(Val::TRUE));
            assert_eq!(vm.call(func, [inline_foo, inline_bar]), Ok(Val::FALSE));
            assert_eq!(vm.call(func, [inline_foo, sym_foo]), Ok(Val::FALSE));
        }
    }

    #[test]
    fn identity_equality_compares_heap_objects_and_functions_by_identity() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(eq? + +)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(eq? + -)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(eq? (vec 1) (vec 1))"), Ok(Val::FALSE));
        assert_eq!(
            vm.eval_str("(define xs (vec 1)) (eq? xs xs)"),
            Ok(Val::TRUE)
        );
        assert_eq!(
            vm.eval_str(r#"(eq? (str "a" "b") (str "a" "b"))"#),
            Ok(Val::TRUE)
        );
        assert_eq!(
            vm.eval_str(r#"(eq? (str "01234567" "89abcdef") (str "01234567" "89abcdef"))"#),
            Ok(Val::FALSE)
        );
        assert_eq!(
            vm.eval_str(r#"(define s (str "01234567" "89abcdef")) (eq? s s)"#),
            Ok(Val::TRUE)
        );
        assert_eq!(
            vm.eval_str("(define f (lambda (x) x)) (eq? f f)"),
            Ok(Val::TRUE)
        );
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
                  (let ((self-ref (lambda () v)))
                    (vec.push! v self-ref)
                    (list (= self-ref self-ref) (eq? self-ref self-ref))))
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
            Ok(Val::TRUE)
        );
    }

    #[test]
    fn structural_and_identity_equality_compare_maps_including_nested_and_cyclic_maps() {
        let mut vm = Vm::new();
        vm.eval_str("(import map) (import vec)").unwrap();

        assert_eq!(vm.eval_str("(= (map) (map))"), Ok(Val::TRUE));
        assert_eq!(
            vm.eval_str("(= (map #:a 1 #:b (vec 2 3)) (map #:b (vec 2.0 3) #:a 1.0))"),
            Ok(Val::TRUE)
        );
        assert_eq!(vm.eval_str("(!= (map #:a 1) (map #:a 2))"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(= (map #:a 1) (map #:b 1))"), Ok(Val::FALSE));
        assert_eq!(
            vm.eval_str("(= (map #:a 1) (map #:a 1 #:b 2))"),
            Ok(Val::FALSE)
        );
        assert_eq!(vm.eval_str("(= (map) (vec))"), Ok(Val::FALSE));

        assert_eq!(vm.eval_str("(eq? (map #:a 1) (map #:a 1))"), Ok(Val::FALSE));
        assert_eq!(
            vm.eval_str("(define m (map #:a 1)) (eq? m m)"),
            Ok(Val::TRUE)
        );

        vm.eval_str(
            "
            (define c1 (map #:n 1))
            (map.set! c1 #:self c1)
            (define c2 (map #:n 1.0))
            (map.set! c2 #:self c2)
            (define c3 (map #:n 2))
            (map.set! c3 #:self c3)
            (define v1 (vec))
            (define m1 (map #:v v1))
            (vec.push! v1 m1)
            (define v2 (vec))
            (define m2 (map #:v v2))
            (vec.push! v2 m2)
            ",
        )
        .unwrap();
        assert_eq!(vm.eval_str("(= c1 c1)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(= c1 c2)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(= c1 c3)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(!= c1 c3)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(= m1 m2)"), Ok(Val::TRUE));

        // Asymmetric/mutually-recursive cyclic graphs: 2-cycle vs 1-cycle.
        vm.eval_str(
            "
            (define a1 (map #:n 1))
            (define a2 (map #:n 1))
            (map.set! a1 #:next a2)
            (map.set! a2 #:next a1)
            (define b1 (map #:n 1))
            (map.set! b1 #:next b1)
            (define d1 (map #:n 1))
            (define d2 (map #:n 2))
            (map.set! d1 #:next d2)
            (map.set! d2 #:next d1)
            ",
        )
        .unwrap();
        assert_eq!(vm.eval_str("(= a1 b1)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(= d1 b1)"), Ok(Val::FALSE));
    }

    #[test]
    fn deeply_nested_maps_compare_for_equality_without_overflowing_stack() {
        let mut vm = Vm::new();
        let res = vm.eval_str(
            "
            (define a (map #:leaf 1))
            (define b (map #:leaf 1.0))
            (define c (map #:leaf 2))
            (define i 0)
            (while (< i 20000)
              (set! a (map #:k a))
              (set! b (map #:k b))
              (set! c (map #:k c))
              (set! i (+ i 1)))
            (list (= a b) (= a c))
            ",
        );
        assert_eq!(
            res.unwrap().formatted(vm.heap()).to_string(),
            "(#true #false)"
        );
    }

    #[test]
    fn structural_equality_compares_pairs_and_nested_numbers() {
        let mut vm = Vm::new();
        let list_a = vm
            .heap_mut()
            .alloc_list([Val::int(1), Val::int(2)])
            .unwrap();
        let list_b = vm
            .heap_mut()
            .alloc_list([Val::int(1), Val::float(2.0)])
            .unwrap();
        let list_c = vm
            .heap_mut()
            .alloc_list([Val::int(1), Val::int(3)])
            .unwrap();
        let vec_a = vm.heap_mut().alloc_vec([Val::int(1), Val::int(2)]).unwrap();

        assert_eq!(
            vm.call(Val::native_function(&EQUAL_FN), [list_a, list_b]),
            Ok(Val::TRUE)
        );
        assert_eq!(
            vm.call(Val::native_function(&EQUAL_FN), [list_a, list_c]),
            Ok(Val::FALSE)
        );
        assert_eq!(
            vm.call(Val::native_function(&EQUAL_FN), [list_a, vec_a]),
            Ok(Val::FALSE)
        );
    }

    #[test]
    fn identity_equality_distinguishes_distinct_pair_allocations() {
        let mut vm = Vm::new();
        let list_a = vm
            .heap_mut()
            .alloc_list([Val::int(1), Val::int(2)])
            .unwrap();
        let list_b = vm
            .heap_mut()
            .alloc_list([Val::int(1), Val::int(2)])
            .unwrap();

        assert_eq!(
            vm.call(Val::native_function(&EQ_FN), [list_a, list_a]),
            Ok(Val::TRUE)
        );
        assert_eq!(
            vm.call(Val::native_function(&EQ_FN), [list_a, list_b]),
            Ok(Val::FALSE)
        );
    }

    #[test]
    fn cyclic_pairs_compare_for_equality_without_recursing_infinitely() {
        let mut vm = Vm::new();
        let cyc1 = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::int(1), Val::NIL))
            .unwrap();
        vm.heap_mut().pairs.get_mut(cyc1).unwrap().cdr = Val::pair(cyc1);
        let cyc2 = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::int(1), Val::NIL))
            .unwrap();
        vm.heap_mut().pairs.get_mut(cyc2).unwrap().cdr = Val::pair(cyc2);
        let cyc3 = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::int(2), Val::NIL))
            .unwrap();
        vm.heap_mut().pairs.get_mut(cyc3).unwrap().cdr = Val::pair(cyc3);

        assert_eq!(
            vm.call(
                Val::native_function(&EQUAL_FN),
                [Val::pair(cyc1), Val::pair(cyc1)]
            ),
            Ok(Val::TRUE)
        );
        assert_eq!(
            vm.call(
                Val::native_function(&EQUAL_FN),
                [Val::pair(cyc1), Val::pair(cyc2)]
            ),
            Ok(Val::TRUE)
        );
        assert_eq!(
            vm.call(
                Val::native_function(&EQUAL_FN),
                [Val::pair(cyc1), Val::pair(cyc3)]
            ),
            Ok(Val::FALSE)
        );
    }

    #[test]
    fn not_negates_truthiness() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(not #false)"), Ok(Val::TRUE));
        assert_eq!(vm.eval_str("(not #true)"), Ok(Val::FALSE));
        assert_eq!(vm.eval_str("(not 0)"), Ok(Val::FALSE));
    }

    #[test]
    fn empty_string_equality_matches_sentinel_and_heap_empty_string() {
        let mut vm = Vm::new();
        vm.eval_str("(import str)").unwrap();

        assert_eq!(vm.eval_str(r#"(= "" (str))"#), Ok(Val::TRUE));
        assert_eq!(vm.eval_str(r#"(eq? "" (str))"#), Ok(Val::TRUE));
        assert_eq!(
            vm.eval_str(r#"(eq? (str.trim "   ") (str.slice "abc" 1 1))"#),
            Ok(Val::TRUE)
        );

        let heap_empty = Val::string(vm.heap_mut().strings.insert(SmolStr::default()).unwrap());
        assert_eq!(
            vm.call(
                Val::native_function(&EQUAL_FN),
                [Val::EMPTY_STRING, heap_empty]
            ),
            Ok(Val::TRUE)
        );
        assert_eq!(
            vm.call(
                Val::native_function(&EQUAL_FN),
                [heap_empty, Val::EMPTY_STRING]
            ),
            Ok(Val::TRUE)
        );

        let heap_short = Val::string(vm.heap_mut().strings.insert(SmolStr::new("hello")).unwrap());
        let inline_short = vm.heap_mut().alloc_string("hello").unwrap();
        assert_eq!(
            vm.call(Val::native_function(&EQUAL_FN), [inline_short, heap_short]),
            Ok(Val::TRUE)
        );
        assert_eq!(
            vm.call(Val::native_function(&EQUAL_FN), [heap_short, inline_short]),
            Ok(Val::TRUE)
        );
    }
}
