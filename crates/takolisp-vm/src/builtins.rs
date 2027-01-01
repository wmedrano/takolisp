use crate::{
    Heap, Module, ModuleSource,
    error::VmErrorKind,
    val::{Val, ValRepr, function::NativeFunction},
};

mod collection;
pub(crate) mod fs;
mod io;
pub(crate) mod map;
mod math;
pub(crate) mod meta;
mod pair;
pub(crate) mod string;
mod types;
pub(crate) mod vec;

use collection::*;
use io::*;
use map::MAP_FN;
#[cfg(test)]
pub(crate) use math::PLUS_FN;
use math::*;
use pair::*;
use types::*;
use vec::VEC_FN;

const BUILTINS: &[&NativeFunction] = &[
    // Math, comparisons, and equality
    &PLUS_FN,
    &MINUS_FN,
    &MULTIPLY_FN,
    &DIVIDE_FN,
    &MOD_FN,
    &ABS_FN,
    &MIN_FN,
    &MAX_FN,
    &LESS_THAN_FN,
    &GREATER_THAN_FN,
    &LESS_THAN_OR_EQUAL_FN,
    &GREATER_THAN_OR_EQUAL_FN,
    &EQUAL_FN,
    &NOT_EQUAL_FN,
    &EQ_FN,
    &NOT_FN,
    // Pairs, lists, vecs, and polymorphic collections
    &CONS_FN,
    &CAR_FN,
    &CDR_FN,
    &SET_CAR_FN,
    &SET_CDR_FN,
    &LIST_FN,
    &MAP_FN,
    &VEC_FN,
    &LEN_FN,
    &EMPTY_FN,
    &FIRST_FN,
    &LAST_FN,
    &REST_FN,
    &NTH_FN,
    &CONCAT_FN,
    // Type predicates and conversions
    &IS_NIL_FN,
    &IS_BOOL_FN,
    &IS_INT_FN,
    &IS_FLOAT_FN,
    &IS_NUMBER_FN,
    &IS_STRING_FN,
    &IS_SYMBOL_FN,
    &IS_KEYWORD_FN,
    &IS_PAIR_FN,
    &IS_LIST_FN,
    &IS_MAP_FN,
    &IS_VEC_FN,
    &IS_FN_FN,
    &TYPE_OF_FN,
    &STR_FN,
    &INT_FN,
    &FLOAT_FN,
    // I/O
    &PRINT_FN,
    &PRINTLN_FN,
];

pub(crate) fn register(heap: &mut Heap) -> Module {
    Module::new(ModuleSource::GLOBAL)
        .with_functions(&mut heap.symbols, BUILTINS.iter().copied())
        .with_frozen(true)
}

#[inline]
pub(crate) fn exact_args<const N: usize>(args: &[Val]) -> Result<&[Val; N], Box<VmErrorKind>> {
    args.try_into().map_err(|_| exact_args_error(args.len(), N))
}

#[cold]
#[inline(never)]
fn exact_args_error(actual: usize, expected: usize) -> Box<VmErrorKind> {
    Box::new(if actual < expected {
        VmErrorKind::MissingArgument
    } else {
        VmErrorKind::TooManyArguments
    })
}

#[inline]
pub(crate) fn write_val_unquoted(out: &mut impl std::fmt::Write, heap: &Heap, value: &Val) {
    match value.repr() {
        ValRepr::ShortString(s) => {
            let _ = out.write_str(s.as_str());
        }
        ValRepr::String(handle) => match heap.strings.get(handle) {
            Ok(text) => {
                let _ = out.write_str(text);
            }
            Err(_) => {
                let _ = write!(out, "#<string#{}>", handle.index());
            }
        },
        _ => {
            let _ = write!(out, "{}", value.formatted(heap));
        }
    }
}

#[cfg(test)]
mod tests {
    use smol_str::SmolStr;

    use crate::{Vm, symbol, val::Symbol};

    use super::*;

    #[test]
    fn exact_args_validates_argument_count() {
        assert_eq!(exact_args::<0>(&[]), Ok(&[]));
        assert_eq!(
            exact_args::<0>(&[Val::int(1)]),
            Err(Box::new(VmErrorKind::TooManyArguments))
        );
        assert_eq!(
            exact_args::<2>(&[Val::int(1)]),
            Err(Box::new(VmErrorKind::MissingArgument))
        );
        assert_eq!(
            exact_args::<2>(&[Val::int(1), Val::int(2)]),
            Ok(&[Val::int(1), Val::int(2)])
        );
        assert_eq!(
            exact_args::<2>(&[Val::int(1), Val::int(2), Val::int(3)]),
            Err(Box::new(VmErrorKind::TooManyArguments))
        );
    }

    #[test]
    fn meta_introspection_exposes_builtin_module_bindings_and_docstrings() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();

        for (module, expected_bindings, builtins) in [
            ("fs", "(mkdir read write)", fs::BUILTINS),
            ("map", "(clear! contains? get remove! set!)", map::BUILTINS),
            (
                "str",
                "(contains? join replace slice split trim)",
                string::BUILTINS,
            ),
            ("vec", "(clear! pop! push! set!)", vec::BUILTINS),
        ] {
            let bindings = vm.eval_str(&format!("(meta.bindings '{module})")).unwrap();
            assert_eq!(bindings.formatted(vm.heap()).to_string(), expected_bindings);

            for &func in builtins {
                let doc = vm
                    .eval_str(&format!("(meta.docstring '{module} '{})", func.name()))
                    .unwrap();
                assert_eq!(doc.try_as_str(vm.heap()).unwrap(), func.docstring());
            }
        }
    }

    #[test]
    fn all_builtins_have_matching_docstrings() {
        for &func in BUILTINS
            .iter()
            .chain(fs::BUILTINS)
            .chain(map::BUILTINS)
            .chain(meta::BUILTINS)
            .chain(string::BUILTINS)
            .chain(vec::BUILTINS)
        {
            let name = func.name();
            assert!(!name.is_empty(), "builtin has an empty name");
            let doc = func.docstring();
            assert!(!doc.is_empty(), "builtin `{name}` has an empty docstring");
            let first_line = doc.lines().next().unwrap_or("");
            assert!(
                first_line.starts_with(&format!("({name} ")) || first_line == format!("({name})"),
                "builtin `{name}` docstring should start with usage signature, got: {first_line:?}"
            );
            assert!(
                doc.lines()
                    .nth(1)
                    .is_some_and(|line| !line.trim().is_empty()),
                "builtin `{name}` docstring should include a description line"
            );
        }
    }

    #[test]
    fn all_builtins_do_not_require_heap_allocation() {
        for func in BUILTINS
            .iter()
            .chain(fs::BUILTINS)
            .chain(map::BUILTINS)
            .chain(meta::BUILTINS)
            .chain(string::BUILTINS)
            .chain(vec::BUILTINS)
        {
            let name = func.name();
            let sym = Symbol::try_inline(name)
                .unwrap_or_else(|| panic!("builtin `{name}` should fit inline or static"));
            assert!(
                !sym.is_interned(),
                "builtin `{name}` should not require heap allocation"
            );
        }
    }

    #[test]
    fn invalid_string_handle_returns_error_instead_of_panicking() {
        let mut other_heap = Heap::default();
        let foreign = Val::string(other_heap.strings.insert(SmolStr::new("hi")).unwrap());
        let mut heap = Heap::default();

        assert_eq!(
            LEN_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            EMPTY_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            NTH_FN.eval(&mut heap, &[foreign, Val::int(0)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            string::SLICE_FN.eval(&mut heap, &[foreign, Val::int(0)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            string::SPLIT_FN.eval(&mut heap, &[foreign, foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            string::JOIN_FN.eval(&mut heap, &[Val::NIL, foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            string::REPLACE_FN.eval(&mut heap, &[foreign, foreign, foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            string::CONTAINS_FN.eval(&mut heap, &[foreign, foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            string::TRIM_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            INT_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            FLOAT_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign, foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            meta::BINDINGS_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            meta::DOCSTRING_FN.eval(&mut heap, &[foreign, Val::symbol(symbol!("x"))]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            fs::READ_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );

        let valid = Val::string(heap.strings.insert(SmolStr::new("ok")).unwrap());
        let other_foreign = Val::string(other_heap.strings.insert(SmolStr::new("other")).unwrap());
        assert_eq!(
            fs::WRITE_FN.eval(&mut heap, &[other_foreign, valid]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            fs::WRITE_FN.eval(&mut heap, &[valid, other_foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
    }

    #[test]
    fn invalid_pair_handle_returns_error_instead_of_panicking() {
        let mut other_heap = Heap::default();
        let foreign = other_heap.alloc_pair(Val::int(1), Val::NIL).unwrap();
        let mut heap = Heap::default();

        assert_eq!(
            CAR_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            CDR_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            SET_CAR_FN.eval(&mut heap, &[foreign, Val::int(2)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            SET_CDR_FN.eval(&mut heap, &[foreign, Val::int(2)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            IS_LIST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            LEN_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            EMPTY_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            FIRST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            LAST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            REST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            NTH_FN.eval(&mut heap, &[foreign, Val::int(0)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            CONCAT_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        let sep = Val::string(heap.strings.insert(SmolStr::new(",")).unwrap());
        assert_eq!(
            string::JOIN_FN.eval(&mut heap, &[foreign, sep]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign, foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
    }

    #[test]
    fn invalid_function_handle_returns_error_instead_of_panicking() {
        use crate::val::function::{BytecodeFunctionBuilder, ClosureFunction};

        let mut other_heap = Heap::default();
        let global_module = other_heap.modules.global_module();
        let bytecode_handle = other_heap
            .bytecode_functions
            .insert(BytecodeFunctionBuilder::new(global_module).build())
            .unwrap();
        let closure_handle = other_heap
            .closure_functions
            .insert(ClosureFunction {
                bytecode: bytecode_handle,
                upvalues: Box::default(),
            })
            .unwrap();
        let foreign_fn = Val::bytecode_function(bytecode_handle);
        let foreign_closure = Val::closure_function(closure_handle);
        let mut heap = Heap::default();

        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign_fn, foreign_fn]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign_closure, foreign_closure]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            meta::DOCSTRING_FN.eval(&mut heap, std::slice::from_ref(&foreign_fn)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            meta::DOCSTRING_FN.eval(&mut heap, std::slice::from_ref(&foreign_closure)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );

        let dangling_closure = Val::closure_function(
            heap.closure_functions
                .insert(ClosureFunction {
                    bytecode: bytecode_handle,
                    upvalues: Box::default(),
                })
                .unwrap(),
        );
        assert_eq!(
            meta::DOCSTRING_FN.eval(&mut heap, std::slice::from_ref(&dangling_closure)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
    }

    #[test]
    fn invalid_vec_handle_returns_error_instead_of_panicking() {
        let mut other_heap = Heap::default();
        let foreign = Val::vec(other_heap.vecs.insert(vec![Val::int(1)]).unwrap());
        let mut heap = Heap::default();

        assert_eq!(
            vec::PUSH_FN.eval(&mut heap, &[foreign, Val::int(2)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            vec::POP_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            vec::SET_FN.eval(&mut heap, &[foreign, Val::int(0), Val::int(9)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            vec::CLEAR_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            LEN_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            EMPTY_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            FIRST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            LAST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            REST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            NTH_FN.eval(&mut heap, &[foreign, Val::int(0)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            CONCAT_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        let sep = Val::string(heap.strings.insert(SmolStr::new(",")).unwrap());
        assert_eq!(
            string::JOIN_FN.eval(&mut heap, &[foreign, sep]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign, foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
    }

    #[test]
    fn invalid_map_handle_returns_error_instead_of_panicking() {
        let mut other_heap = Heap::default();
        let mut other_map = crate::Map::new();
        other_map.set(symbol!("a"), Val::int(1));
        let foreign = Val::map(other_heap.maps.insert(other_map).unwrap());
        let mut heap = Heap::default();
        let key = Val::keyword(symbol!("a"));

        assert_eq!(
            map::GET_FN.eval(&mut heap, &[foreign, key]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            map::GET_FN.eval(&mut heap, &[foreign, key, Val::int(0)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            map::CONTAINS_FN.eval(&mut heap, &[foreign, key]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            map::SET_FN.eval(&mut heap, &[foreign, key, Val::int(2)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            map::SET_FN.eval(&mut heap, &[foreign, Val::int(1), Val::int(2)]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            map::SET_FN.eval(&mut heap, &[foreign, key]),
            Err(Box::new(VmErrorKind::MissingArgument))
        );
        assert_eq!(
            map::REMOVE_FN.eval(&mut heap, &[foreign, key]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            map::CLEAR_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            LEN_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            EMPTY_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign, foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            NOT_EQUAL_FN.eval(&mut heap, &[foreign, foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );

        let valid = Val::map(heap.maps.insert(crate::Map::new()).unwrap());
        let other_foreign = Val::map(other_heap.maps.insert(crate::Map::new()).unwrap());
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[valid, other_foreign]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[other_foreign, valid]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );

        let stale_handle = heap.maps.insert(crate::Map::new()).unwrap();
        heap.maps.remove(stale_handle);
        let stale = Val::map(stale_handle);
        let mut holder1 = crate::Map::new();
        holder1.set(symbol!("a"), stale);
        let mut holder2 = crate::Map::new();
        holder2.set(symbol!("a"), stale);
        let m1 = Val::map(heap.maps.insert(holder1).unwrap());
        let m2 = Val::map(heap.maps.insert(holder2).unwrap());
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[m1, m2]),
            Err(Box::new(VmErrorKind::InvalidHandle))
        );
    }
}
