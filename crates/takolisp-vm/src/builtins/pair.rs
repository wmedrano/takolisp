use crate::{
    Heap, Pair, Slab,
    builtins::exact_args,
    error::VmErrorKind,
    val::{Val, ValRepr, function::NativeFunction},
};

pub(super) static CONS_FN: NativeFunction = NativeFunction::new(
    "cons",
    cons_fn,
    "(cons car cdr)\nCreate a new pair with the given car and cdr.",
);
pub(super) static CAR_FN: NativeFunction = NativeFunction::new(
    "car",
    car_fn,
    "(car pair)\nReturn the car (first element) of a pair.",
);
pub(super) static CDR_FN: NativeFunction = NativeFunction::new(
    "cdr",
    cdr_fn,
    "(cdr pair)\nReturn the cdr (second element) of a pair.",
);
pub(super) static SET_CAR_FN: NativeFunction = NativeFunction::new(
    "set-car!",
    set_car_fn,
    "(set-car! pair val)\nReplace the car of a pair in place and return the pair.",
);
pub(super) static SET_CDR_FN: NativeFunction = NativeFunction::new(
    "set-cdr!",
    set_cdr_fn,
    "(set-cdr! pair val)\nReplace the cdr of a pair in place and return the pair.",
);
pub(super) static LIST_FN: NativeFunction = NativeFunction::new(
    "list",
    list_fn,
    "(list val ...)\nCreate a new proper list containing the given arguments.",
);

/// Returns `true` if `val` is a proper finite list (`Val::NIL` or a finite
/// pair chain ending in `Val::NIL`).
pub(crate) fn is_proper_list(val: &Val, pairs: &Slab<Pair>) -> Result<bool, Box<VmErrorKind>> {
    let mut slow = match val.repr() {
        ValRepr::Nil => return Ok(true),
        ValRepr::Pair(handle) => handle,
        _ => return Ok(false),
    };
    let mut fast = slow;
    loop {
        for _ in 0..2 {
            match pairs.get(fast)?.cdr.repr() {
                ValRepr::Nil => return Ok(true),
                ValRepr::Pair(next) => fast = next,
                _ => return Ok(false),
            }
        }
        if let ValRepr::Pair(next) = pairs.get(slow)?.cdr.repr() {
            slow = next;
        }
        if slow == fast {
            return Ok(false);
        }
    }
}

fn cons_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [car, cdr] = exact_args::<2>(args)?;
    Ok(heap.alloc_pair(*car, *cdr)?)
}

fn car_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [pair_val] = exact_args::<1>(args)?;
    let pair = pair_val.try_as_pair(heap)?;
    Ok(pair.car)
}

fn cdr_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [pair_val] = exact_args::<1>(args)?;
    let pair = pair_val.try_as_pair(heap)?;
    Ok(pair.cdr)
}

fn set_car_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [pair_val, value] = exact_args::<2>(args)?;
    let pair = pair_val.try_as_pair_mut(heap)?;
    pair.car = *value;
    Ok(*pair_val)
}

fn set_cdr_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [pair_val, value] = exact_args::<2>(args)?;
    let pair = pair_val.try_as_pair_mut(heap)?;
    pair.cdr = *value;
    Ok(*pair_val)
}

fn list_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    Ok(heap.alloc_list(args.iter().cloned())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};

    #[test]
    fn cons_creates_pair_accessible_with_car_and_cdr() {
        let mut vm = Vm::new();
        let val = vm.eval_str("(cons 1 2)").unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), "(1 . 2)");
        assert_eq!(vm.eval_str("(car (cons 1 2))"), Ok(Val::int(1)));
        assert_eq!(vm.eval_str("(cdr (cons 1 2))"), Ok(Val::int(2)));
    }

    #[test]
    fn list_constructor_builds_nil_terminated_pair_chain() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_str("(list)"), Ok(Val::NIL));
        let val = vm.eval_str(r#"(list 1 "two" #true)"#).unwrap();
        assert_eq!(val.formatted(vm.heap()).to_string(), r#"(1 "two" #true)"#);
        assert_eq!(vm.eval_str("(car (list 10 20 30))"), Ok(Val::int(10)));
        let cdr = vm.eval_str("(cdr (list 10 20 30))").unwrap();
        assert_eq!(cdr.formatted(vm.heap()).to_string(), "(20 30)");
        assert_eq!(vm.eval_str("(cdr (list 10))"), Ok(Val::NIL));
    }

    #[test]
    fn pair_accessors_on_non_pairs_return_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(car (list))"),
            VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::NIL,
            }
        );
        assert_vm_err!(
            vm.eval_str("(cdr (vec 1 2))"),
            matches VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val(ValRepr::Vec(_)),
            }
        );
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
        assert_eq!(vm.eval_str("(car a)"), Ok(Val::int(10)));
        assert_eq!(vm.eval_str("(cdr a)"), Ok(Val::int(20)));
    }

    #[test]
    fn pair_mutators_on_non_pairs_return_type_error() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(set-car! (list) 1)"),
            VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::NIL,
            }
        );
        assert_vm_err!(
            vm.eval_str("(set-cdr! 42 1)"),
            VmErrorKind::InvalidType {
                expected: "pair",
                actual: Val::int(42),
            }
        );
    }
}
