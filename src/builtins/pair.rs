use crate::{
    Heap, Slab,
    builtins::exact_args,
    error::VmErrorKind,
    val::{Pair, Val, function::NativeFunction},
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

/// Returns `true` if `val` is a proper finite list (`Val::Nil` or a finite
/// `Val::Pair` chain ending in `Val::Nil`).
pub(crate) fn is_proper_list(val: &Val, pairs: &Slab<Pair>) -> Result<bool, VmErrorKind> {
    let mut slow = match val {
        Val::Nil => return Ok(true),
        Val::Pair(handle) => *handle,
        _ => return Ok(false),
    };
    let mut fast = slow;
    loop {
        for _ in 0..2 {
            match &pairs.get(fast)?.cdr {
                Val::Nil => return Ok(true),
                Val::Pair(next) => fast = *next,
                _ => return Ok(false),
            }
        }
        if let Val::Pair(next) = &pairs.get(slow)?.cdr {
            slow = *next;
        }
        if slow == fast {
            return Ok(false);
        }
    }
}

fn cons_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [car, cdr] = exact_args::<2>(args)?;
    Ok(Val::pair(&mut heap.pairs, car.clone(), cdr.clone())?)
}

fn car_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [pair_val] = exact_args::<1>(args)?;
    let pair = pair_val.try_as_pair(&heap.pairs)?;
    Ok(pair.car.clone())
}

fn cdr_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [pair_val] = exact_args::<1>(args)?;
    let pair = pair_val.try_as_pair(&heap.pairs)?;
    Ok(pair.cdr.clone())
}

fn set_car_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [pair_val, value] = exact_args::<2>(args)?;
    let pair = pair_val.try_as_pair_mut(&mut heap.pairs)?;
    pair.car = value.clone();
    Ok(pair_val.clone())
}

fn set_cdr_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [pair_val, value] = exact_args::<2>(args)?;
    let pair = pair_val.try_as_pair_mut(&mut heap.pairs)?;
    pair.cdr = value.clone();
    Ok(pair_val.clone())
}

fn list_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    Ok(Val::list(&mut heap.pairs, args.iter().cloned())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};

    #[test]
    fn pair_accessors_read_car_and_cdr() {
        let mut vm = Vm::new();
        let val = vm.eval_str("(cons 1 2)").unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), "(1 . 2)");
        assert_eq!(vm.eval_str("(car (cons 1 2))"), Ok(Val::Int(1)));
        assert_eq!(vm.eval_str("(cdr (cons 1 2))"), Ok(Val::Int(2)));
    }

    #[test]
    fn list_constructor_builds_nil_terminated_pair_chain() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(list)"), Ok(Val::Nil));
        let val = vm.eval_str(r#"(list 1 "two" #true)"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), r#"(1 "two" #true)"#);
        assert_eq!(vm.eval_str("(car (list 10 20 30))"), Ok(Val::Int(10)));
        let cdr = vm.eval_str("(cdr (list 10 20 30))").unwrap();
        assert_eq!(cdr.formatted(vm.heap()).to_string(), "(20 30)");
        assert_eq!(vm.eval_str("(cdr (list 10))"), Ok(Val::Nil));
    }

    #[test]
    fn pair_accessors_on_non_pairs_return_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(car (list))"),
            VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::Nil,
            }
        );
        assert_vm_err!(
            vm.eval_str("(cdr (vec 1 2))"),
            VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::Vec(vec![Val::Int(1), Val::Int(2)].into()),
            }
        );
    }

    #[test]
    fn cons_with_wrong_arity_returns_argument_error() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(cons 1)"), VmErrorKind::MissingArgument);
        assert_vm_err!(vm.eval_str("(cons 1 2 3)"), VmErrorKind::TooManyArguments);
    }

    #[test]
    fn shared_pair_mutations_are_visible_through_aliases() {
        let mut vm = Vm::new();
        let val = vm
            .eval_str(
                "
                (define a (cons 1 2))
                (define b a)
                (set-car! a 10)
                (set-cdr! b 20)
                b
                ",
            )
            .unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), "(10 . 20)");
        assert_eq!(vm.eval_str("(car a)"), Ok(Val::Int(10)));
        assert_eq!(vm.eval_str("(cdr a)"), Ok(Val::Int(20)));
    }

    #[test]
    fn pair_mutators_on_non_pairs_return_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(set-car! (list) 1)"),
            VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::Nil,
            }
        );
        assert_vm_err!(
            vm.eval_str("(set-cdr! 42 1)"),
            VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::Int(42),
            }
        );
    }
}
