use crate::{
    Heap, Map, Module, ModuleSource,
    builtins::exact_args,
    error::{OptionExt, VmErrorKind},
    val::{Val, function::NativeFunction},
};

pub(super) static MAP_FN: NativeFunction = NativeFunction::new(
    "map",
    map_fn,
    "(map key val ...)\nCreate a new map from alternating keyword keys and values (later duplicate keys win).",
);
pub(super) static GET_FN: NativeFunction = NativeFunction::new(
    "get",
    get_fn,
    "(get map key [default])\nReturn the value for keyword key in map, or default (nil if omitted) when absent. Shorthand: (#:key map [default]).",
);
pub(super) static CONTAINS_FN: NativeFunction = NativeFunction::new(
    "contains?",
    contains_fn,
    "(contains? map key)\nReturn #true if keyword key is present in map.",
);
pub(super) static SET_FN: NativeFunction = NativeFunction::new(
    "set!",
    set_fn,
    "(set! map key val ...)\nInsert or overwrite one or more keyword key/val pairs in a map in place and return the map.",
);
pub(super) static REMOVE_FN: NativeFunction = NativeFunction::new(
    "remove!",
    remove_fn,
    "(remove! map key)\nRemove keyword key from a map in place and return its previous value, or nil if absent.",
);
pub(super) static CLEAR_FN: NativeFunction = NativeFunction::new(
    "clear!",
    clear_fn,
    "(clear! map)\nRemove all entries from a map in place and return the map.",
);

pub(crate) const BUILTINS: &[&NativeFunction] =
    &[&GET_FN, &CONTAINS_FN, &SET_FN, &REMOVE_FN, &CLEAR_FN];

pub(crate) fn register(heap: &mut Heap) -> Module {
    Module::new(ModuleSource::MAP)
        .with_functions(&mut heap.symbols, BUILTINS.iter().copied())
        .with_frozen(true)
}

fn map_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let (pairs, remainder) = args.as_chunks::<2>();
    if !remainder.is_empty() {
        std::hint::cold_path();
        return Err(VmErrorKind::MissingArgument.boxed());
    }
    let mut map = Map::with_capacity(pairs.len());
    for [key_val, val] in pairs {
        let key = key_val.try_as_keyword()?;
        map.set(key, *val);
    }
    Ok(heap.alloc_map(map)?)
}

fn get_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let (map_val, key_val, default_val) = match args {
        [] | [_] => {
            std::hint::cold_path();
            return Err(VmErrorKind::MissingArgument.boxed());
        }
        [map_val, key_val] => (map_val, key_val, Val::NIL),
        [map_val, key_val, default_val] => (map_val, key_val, *default_val),
        _ => {
            std::hint::cold_path();
            return Err(VmErrorKind::TooManyArguments.boxed());
        }
    };
    let map = map_val.try_as_map(heap)?;
    let key = key_val.try_as_keyword()?;
    Ok(map.get(key).unwrap_or(default_val))
}

fn contains_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [map_val, key_val] = exact_args::<2>(args)?;
    let map = map_val.try_as_map(heap)?;
    let key = key_val.try_as_keyword()?;
    Ok(Val::bool(map.contains_key(key)))
}

fn set_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let (map_val, entries) = args
        .split_first()
        .ok_or_cold(|| VmErrorKind::MissingArgument.boxed())?;
    let (pairs, remainder) = entries.as_chunks::<2>();
    if pairs.is_empty() || !remainder.is_empty() {
        std::hint::cold_path();
        return Err(VmErrorKind::MissingArgument.boxed());
    }
    let map = map_val.try_as_map_mut(heap)?;
    for [key_val, _] in pairs {
        key_val.try_as_keyword()?;
    }
    for [key_val, val] in pairs {
        let key = key_val.try_as_keyword()?;
        map.set(key, *val);
    }
    Ok(*map_val)
}

fn remove_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [map_val, key_val] = exact_args::<2>(args)?;
    let map = map_val.try_as_map_mut(heap)?;
    let key = key_val.try_as_keyword()?;
    Ok(map.remove(key).unwrap_or(Val::NIL))
}

fn clear_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, Box<VmErrorKind>> {
    let [map_val] = exact_args::<1>(args)?;
    let map = map_val.try_as_map_mut(heap)?;
    map.clear();
    Ok(*map_val)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, error::assert_vm_err};

    #[test]
    fn importing_map_with_default_and_explicit_alias_resolves_functions_alongside_global_map() {
        let mut vm = Vm::new();
        let val = vm
            .eval_str(
                "
                (import map)
                (import map as m)
                (define d (map #:a 1))
                (map.set! d #:b 2)
                (+ (map.get d #:a) (m.get d #:b))
                ",
            )
            .unwrap();
        assert_eq!(val, Val::int(3));
    }

    #[test]
    fn map_constructor_builds_empty_populated_and_deduplicated_maps() {
        let mut vm = Vm::new();
        let empty = vm.eval_str("(map)").unwrap();
        assert_eq!(empty.formatted(vm.heap()).to_string(), "(map)");

        vm.eval_str("(import map)").unwrap();
        vm.eval_str("(define m (map #:a 1 #:b 2 #:a 3 #:very-long-keyword-name 4))")
            .unwrap();
        assert_eq!(vm.eval_str("(len m)"), Ok(Val::int(3)));
        assert_eq!(vm.eval_str("(map.get m #:a)"), Ok(Val::int(3)));
        assert_eq!(vm.eval_str("(map.get m #:b)"), Ok(Val::int(2)));
        assert_eq!(
            vm.eval_str("(map.get m #:very-long-keyword-name)"),
            Ok(Val::int(4))
        );
    }

    #[test]
    fn map_constructor_rejects_odd_argument_count_and_non_keyword_keys() {
        let mut vm = Vm::new();
        assert_vm_err!(vm.eval_str("(map #:a)"), VmErrorKind::MissingArgument);
        assert_vm_err!(vm.eval_str("(map #:a 1 #:b)"), VmErrorKind::MissingArgument);
        assert_vm_err!(
            vm.eval_str("(map 'a 1)"),
            VmErrorKind::InvalidType {
                expected: "keyword",
                actual: Val::symbol(crate::symbol!("a")),
            }
        );
        assert_vm_err!(
            vm.eval_str("(map #:a 1 42 2)"),
            VmErrorKind::InvalidType {
                expected: "keyword",
                actual: Val::int(42),
            }
        );
    }

    #[test]
    fn map_get_returns_stored_value_or_default_without_treating_nil_or_false_as_missing() {
        let mut vm = Vm::new();
        vm.eval_str(
            "
            (import map)
            (define m (map #:a 1 #:nil-val (begin) #:false-val #false #:very-long-keyword 42))
            ",
        )
        .unwrap();

        assert_eq!(vm.eval_str("(map.get m #:a)"), Ok(Val::int(1)));
        assert_eq!(vm.eval_str("(map.get m #:a 99)"), Ok(Val::int(1)));
        assert_eq!(vm.eval_str("(map.get m #:nil-val 99)"), Ok(Val::NIL));
        assert_eq!(
            vm.eval_str("(map.get m #:false-val 99)"),
            Ok(Val::bool(false))
        );
        assert_eq!(
            vm.eval_str("(map.get m #:very-long-keyword)"),
            Ok(Val::int(42))
        );
        assert_eq!(vm.eval_str("(map.get m #:missing)"), Ok(Val::NIL));
        assert_eq!(vm.eval_str("(map.get m #:missing 99)"), Ok(Val::int(99)));
    }

    #[test]
    fn map_get_validates_arity_and_argument_types() {
        let mut vm = Vm::new();
        vm.eval_str("(import map)").unwrap();
        assert_vm_err!(vm.eval_str("(map.get)"), VmErrorKind::MissingArgument);
        assert_vm_err!(vm.eval_str("(map.get (map))"), VmErrorKind::MissingArgument);
        assert_vm_err!(
            vm.eval_str("(map.get (map) #:a 1 2)"),
            VmErrorKind::TooManyArguments
        );
        assert_vm_err!(
            vm.eval_str("(map.get 123 #:a)"),
            VmErrorKind::InvalidType {
                expected: "map",
                actual: Val::int(123),
            }
        );
        assert_vm_err!(
            vm.eval_str("(map.get (map) 'a)"),
            VmErrorKind::InvalidType {
                expected: "keyword",
                actual: Val::symbol(crate::symbol!("a")),
            }
        );
    }

    #[test]
    fn map_contains_checks_key_presence_including_nil_and_false_values() {
        let mut vm = Vm::new();
        vm.eval_str(
            "
            (import map)
            (define m (map #:a 1 #:nil-val (begin) #:false-val #false #:very-long-keyword 42))
            ",
        )
        .unwrap();

        assert_eq!(vm.eval_str("(map.contains? m #:a)"), Ok(Val::bool(true)));
        assert_eq!(
            vm.eval_str("(map.contains? m #:nil-val)"),
            Ok(Val::bool(true))
        );
        assert_eq!(
            vm.eval_str("(map.contains? m #:false-val)"),
            Ok(Val::bool(true))
        );
        assert_eq!(
            vm.eval_str("(map.contains? m #:very-long-keyword)"),
            Ok(Val::bool(true))
        );
        assert_eq!(
            vm.eval_str("(map.contains? m #:missing)"),
            Ok(Val::bool(false))
        );
    }

    #[test]
    fn map_set_mutates_in_place_across_aliases_and_supports_multiple_entries() {
        let mut vm = Vm::new();
        vm.eval_str(
            "
            (import map)
            (define a (map #:x 1))
            (define b a)
            (define returned (map.set! a #:x 10 #:y 20 #:y 30))
            ",
        )
        .unwrap();

        assert_eq!(vm.eval_str("(eq? returned a)"), Ok(Val::bool(true)));
        assert_eq!(vm.eval_str("(len b)"), Ok(Val::int(2)));
        assert_eq!(vm.eval_str("(#:x b)"), Ok(Val::int(10)));
        assert_eq!(vm.eval_str("(#:y b)"), Ok(Val::int(30)));
    }

    #[test]
    fn map_set_rejects_invalid_args_without_partially_mutating_map() {
        let mut vm = Vm::new();
        vm.eval_str("(import map) (define m (map #:a 1))").unwrap();

        assert_vm_err!(vm.eval_str("(map.set!)"), VmErrorKind::MissingArgument);
        assert_vm_err!(vm.eval_str("(map.set! m)"), VmErrorKind::MissingArgument);
        assert_vm_err!(
            vm.eval_str("(map.set! m #:b)"),
            VmErrorKind::MissingArgument
        );
        assert_vm_err!(
            vm.eval_str("(map.set! m #:b 2 #:c)"),
            VmErrorKind::MissingArgument
        );
        assert_vm_err!(
            vm.eval_str("(map.set! 123 #:a 1)"),
            VmErrorKind::InvalidType {
                expected: "map",
                actual: Val::int(123),
            }
        );
        assert_vm_err!(
            vm.eval_str("(map.set! m #:b 2 99 3)"),
            VmErrorKind::InvalidType {
                expected: "keyword",
                actual: Val::int(99),
            }
        );
        assert_eq!(vm.eval_str("(map.contains? m #:b)"), Ok(Val::bool(false)));
        assert_eq!(vm.eval_str("(len m)"), Ok(Val::int(1)));
    }

    #[test]
    fn map_remove_deletes_entry_through_aliases_and_returns_previous_value_or_nil() {
        let mut vm = Vm::new();
        vm.eval_str(
            "
            (import map)
            (define a (map #:x 10 #:nil-val (begin)))
            (define b a)
            ",
        )
        .unwrap();

        assert_eq!(vm.eval_str("(map.remove! a #:x)"), Ok(Val::int(10)));
        assert_eq!(vm.eval_str("(map.contains? b #:x)"), Ok(Val::bool(false)));
        assert_eq!(vm.eval_str("(map.remove! a #:x)"), Ok(Val::NIL));
        assert_eq!(vm.eval_str("(map.remove! a #:nil-val)"), Ok(Val::NIL));
        assert_eq!(
            vm.eval_str("(map.contains? b #:nil-val)"),
            Ok(Val::bool(false))
        );
        assert_eq!(vm.eval_str("(empty? b)"), Ok(Val::bool(true)));
    }

    #[test]
    fn map_clear_empties_map_through_aliases_and_returns_map() {
        let mut vm = Vm::new();
        vm.eval_str("(import map) (define a (map #:x 1 #:y 2)) (define b a)")
            .unwrap();
        let cleared = vm.eval_str("(map.clear! a)").unwrap();
        assert_eq!(cleared.formatted(vm.heap()).to_string(), "(map)");
        assert_eq!(vm.eval_str("(eq? (map.clear! a) a)"), Ok(Val::bool(true)));
        assert_eq!(vm.eval_str("(empty? b)"), Ok(Val::bool(true)));
        assert_eq!(vm.eval_str("(len b)"), Ok(Val::int(0)));
    }
}
