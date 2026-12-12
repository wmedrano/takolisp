use crate::{
    builtins::exact_args,
    val::{Pair, SharedMut, Val, VmErrorKind, function::NativeFunction},
};

pub static CONS_FN: NativeFunction = NativeFunction::new(
    "cons",
    cons_fn,
    "(cons car cdr)\nCreate a new pair with the given car and cdr.",
);
pub static CAR_FN: NativeFunction = NativeFunction::new(
    "car",
    car_fn,
    "(car pair)\nReturn the car (first element) of a pair.",
);
pub static CDR_FN: NativeFunction = NativeFunction::new(
    "cdr",
    cdr_fn,
    "(cdr pair)\nReturn the cdr (second element) of a pair.",
);
pub static SET_CAR_FN: NativeFunction = NativeFunction::new(
    "set-car!",
    set_car_fn,
    "(set-car! pair val)\nReplace the car of a pair in place and return the pair.",
);
pub static SET_CDR_FN: NativeFunction = NativeFunction::new(
    "set-cdr!",
    set_cdr_fn,
    "(set-cdr! pair val)\nReplace the cdr of a pair in place and return the pair.",
);
pub static LIST_FN: NativeFunction = NativeFunction::new(
    "list",
    list_fn,
    "(list val ...)\nCreate a new proper list containing the given arguments.",
);

pub(crate) fn expect_pair(value: &Val) -> Result<&SharedMut<Pair>, VmErrorKind> {
    match value {
        Val::Pair(pair) => Ok(pair),
        _ => Err(VmErrorKind::InvalidType {
            expected: "pair",
            actual: value.clone(),
        }),
    }
}

/// Returns `true` if `val` is a proper finite list (`Val::Nil` or a finite
/// `Val::Pair` chain ending in `Val::Nil`).
pub(crate) fn is_proper_list(val: &Val) -> Result<bool, VmErrorKind> {
    let mut slow = val.clone();
    let mut fast = val.clone();
    loop {
        for _ in 0..2 {
            match fast {
                Val::Nil => return Ok(true),
                Val::Pair(pair) => {
                    fast = pair.try_borrow()?.cdr.clone();
                }
                _ => return Ok(false),
            }
        }
        if let Val::Pair(pair) = slow {
            slow = pair.try_borrow()?.cdr.clone();
        }
        if let (Val::Pair(s), Val::Pair(f)) = (&slow, &fast)
            && SharedMut::ptr_eq(s, f)
        {
            return Ok(false);
        }
    }
}

fn cons_fn(args: &[Val]) -> Result<Val, VmErrorKind> {
    let [car, cdr] = exact_args::<2>(args)?;
    Ok(Val::pair(car.clone(), cdr.clone()))
}

fn car_fn(args: &[Val]) -> Result<Val, VmErrorKind> {
    let [pair_val] = exact_args::<1>(args)?;
    let pair = expect_pair(pair_val)?;
    Ok(pair.try_borrow()?.car.clone())
}

fn cdr_fn(args: &[Val]) -> Result<Val, VmErrorKind> {
    let [pair_val] = exact_args::<1>(args)?;
    let pair = expect_pair(pair_val)?;
    Ok(pair.try_borrow()?.cdr.clone())
}

fn set_car_fn(args: &[Val]) -> Result<Val, VmErrorKind> {
    let [pair_val, value] = exact_args::<2>(args)?;
    let pair = expect_pair(pair_val)?;
    pair.try_borrow_mut()?.car = value.clone();
    Ok(pair_val.clone())
}

fn set_cdr_fn(args: &[Val]) -> Result<Val, VmErrorKind> {
    let [pair_val, value] = exact_args::<2>(args)?;
    let pair = expect_pair(pair_val)?;
    pair.try_borrow_mut()?.cdr = value.clone();
    Ok(pair_val.clone())
}

fn list_fn(args: &[Val]) -> Result<Val, VmErrorKind> {
    Ok(Val::list(args.iter().cloned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, builtins::IS_LIST_FN};

    #[test]
    fn pair_accessors_read_car_and_cdr() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(cons 1 2)"),
            Ok(Val::pair(Val::Int(1), Val::Int(2)))
        );
        assert_eq!(vm.eval_str("(car (cons 1 2))"), Ok(Val::Int(1)));
        assert_eq!(vm.eval_str("(cdr (cons 1 2))"), Ok(Val::Int(2)));
    }

    #[test]
    fn list_constructor_builds_nil_terminated_pair_chain() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(list)"), Ok(Val::Nil));
        assert_eq!(
            vm.eval_str(r#"(list 1 "two" #true)"#),
            Ok(Val::list([
                Val::Int(1),
                Val::String("two".into()),
                Val::Bool(true),
            ]))
        );
        assert_eq!(vm.eval_str("(car (list 10 20 30))"), Ok(Val::Int(10)));
        assert_eq!(
            vm.eval_str("(cdr (list 10 20 30))"),
            Ok(Val::list([Val::Int(20), Val::Int(30)]))
        );
        assert_eq!(vm.eval_str("(cdr (list 10))"), Ok(Val::Nil));
    }

    #[test]
    fn pair_accessors_on_non_pairs_return_type_error() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(car (list))").unwrap_err().kind(),
            &VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::Nil,
            }
        );
        assert_eq!(
            vm.eval_str("(cdr (vec 1 2))").unwrap_err().kind(),
            &VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::Vec(vec![Val::Int(1), Val::Int(2)].into()),
            }
        );
    }

    #[test]
    fn cons_with_wrong_arity_returns_argument_error() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(cons 1)").unwrap_err().kind(),
            &VmErrorKind::MissingArgument
        );
        assert_eq!(
            vm.eval_str("(cons 1 2 3)").unwrap_err().kind(),
            &VmErrorKind::TooManyArguments
        );
    }

    #[test]
    fn shared_pair_mutations_are_visible_through_aliases() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str(
                "
                (define a (cons 1 2))
                (define b a)
                (set-car! a 10)
                (set-cdr! b 20)
                b
                "
            ),
            Ok(Val::pair(Val::Int(10), Val::Int(20)))
        );
        assert_eq!(vm.eval_str("(car a)"), Ok(Val::Int(10)));
        assert_eq!(vm.eval_str("(cdr a)"), Ok(Val::Int(20)));
    }

    #[test]
    fn pair_mutators_on_non_pairs_return_type_error() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_str("(set-car! (list) 1)").unwrap_err().kind(),
            &VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::Nil,
            }
        );
        assert_eq!(
            vm.eval_str("(set-cdr! 42 1)").unwrap_err().kind(),
            &VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::Int(42),
            }
        );
    }

    #[test]
    fn mutably_borrowed_pair_returns_borrow_conflict() {
        let mut vm = Vm::new();
        let pair = SharedMut::new(Pair::new(Val::Int(1), Val::Int(2)));
        let val = Val::Pair(pair.clone());
        let _guard = pair.borrow_mut();

        assert_eq!(
            vm.eval(Val::NativeFunction(&CAR_FN), [val.clone()])
                .unwrap_err()
                .kind(),
            &VmErrorKind::BorrowConflict
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&CDR_FN), [val.clone()])
                .unwrap_err()
                .kind(),
            &VmErrorKind::BorrowConflict
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&SET_CAR_FN), [val.clone(), Val::Int(9)])
                .unwrap_err()
                .kind(),
            &VmErrorKind::BorrowConflict
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&SET_CDR_FN), [val.clone(), Val::Int(9)])
                .unwrap_err()
                .kind(),
            &VmErrorKind::BorrowConflict
        );
        assert_eq!(
            vm.eval(Val::NativeFunction(&IS_LIST_FN), [val])
                .unwrap_err()
                .kind(),
            &VmErrorKind::BorrowConflict
        );
    }
}
