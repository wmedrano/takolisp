use crate::{
    Heap, Module,
    error::VmErrorKind,
    val::{Val, function::NativeFunction},
};

mod collection;
pub mod fs;
mod io;
mod math;
pub mod meta;
mod pair;
mod string;
mod types;
mod vec;

pub use collection::*;
pub use io::*;
pub use math::*;
pub use pair::*;
pub use string::*;
pub use types::*;
pub use vec::*;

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
    &VEC_FN,
    &VEC_PUSH_FN,
    &VEC_POP_FN,
    &VEC_SET_FN,
    &VEC_CLEAR_FN,
    &LEN_FN,
    &EMPTY_FN,
    &FIRST_FN,
    &LAST_FN,
    &REST_FN,
    &NTH_FN,
    &CONCAT_FN,
    // Strings
    &STR_SLICE_FN,
    &STR_SPLIT_FN,
    &STR_CONTAINS_FN,
    &STR_TRIM_FN,
    // Type predicates and conversions
    &IS_NIL_FN,
    &IS_BOOL_FN,
    &IS_INT_FN,
    &IS_FLOAT_FN,
    &IS_NUMBER_FN,
    &IS_STRING_FN,
    &IS_SYMBOL_FN,
    &IS_PAIR_FN,
    &IS_LIST_FN,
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

pub fn register(module: &mut Module, heap: &mut Heap) {
    for &func in BUILTINS {
        module.insert(heap.symbols.intern(func.name()), Val::NativeFunction(func));
    }
}

#[inline]
pub(crate) fn exact_args<const N: usize>(args: &[Val]) -> Result<&[Val; N], VmErrorKind> {
    args.try_into().map_err(|_| {
        std::hint::cold_path();
        if args.len() < N {
            VmErrorKind::MissingArgument
        } else {
            VmErrorKind::TooManyArguments
        }
    })
}

#[inline]
pub(crate) fn write_val_unquoted(out: &mut impl std::fmt::Write, heap: &Heap, value: &Val) {
    match value {
        Val::String(handle) => match heap.strings.get(*handle) {
            Ok(s) => {
                let _ = out.write_str(s);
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

    use crate::{symbol, val::Symbol};

    use super::*;

    #[test]
    fn all_builtins_have_matching_docstrings() {
        for &func in BUILTINS.iter().chain(fs::BUILTINS).chain(meta::BUILTINS) {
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
        for func in BUILTINS.iter().chain(fs::BUILTINS).chain(meta::BUILTINS) {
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
        let foreign = Val::String(other_heap.strings.insert(SmolStr::new("hi")).unwrap());
        let mut heap = Heap::default();

        assert_eq!(
            LEN_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            EMPTY_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            NTH_FN.eval(&mut heap, &[foreign, Val::Int(0)]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            STR_SLICE_FN.eval(&mut heap, &[foreign, Val::Int(0)]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            STR_SPLIT_FN.eval(&mut heap, &[foreign, foreign]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            STR_CONTAINS_FN.eval(&mut heap, &[foreign, foreign]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            STR_TRIM_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            INT_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            FLOAT_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign, foreign]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            meta::BINDINGS_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            meta::DOCSTRING_FN.eval(&mut heap, &[foreign, Val::Symbol(symbol!("x"))]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            fs::READ_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );

        let valid = Val::String(heap.strings.insert(SmolStr::new("ok")).unwrap());
        let foreign_after = Val::String(other_heap.strings.insert(SmolStr::new("other")).unwrap());
        assert_eq!(
            fs::WRITE_FN.eval(&mut heap, &[foreign_after, valid]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            fs::WRITE_FN.eval(&mut heap, &[valid, foreign_after]),
            Err(VmErrorKind::InvalidHandle)
        );
    }

    #[test]
    fn invalid_pair_handle_returns_error_instead_of_panicking() {
        let mut other_heap = Heap::default();
        let foreign = Val::pair(&mut other_heap.pairs, Val::Int(1), Val::Nil).unwrap();
        let mut heap = Heap::default();

        assert_eq!(
            CAR_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            CDR_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            SET_CAR_FN.eval(&mut heap, &[foreign, Val::Int(2)]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            SET_CDR_FN.eval(&mut heap, &[foreign, Val::Int(2)]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            IS_LIST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            LEN_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            EMPTY_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            FIRST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            LAST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            REST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            NTH_FN.eval(&mut heap, &[foreign, Val::Int(0)]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            CONCAT_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign, foreign]),
            Err(VmErrorKind::InvalidHandle)
        );
    }

    #[test]
    fn invalid_function_handle_returns_error_instead_of_panicking() {
        use crate::val::function::{BytecodeFunctionBuilder, ClosureFunction};

        let mut other_heap = Heap::default();
        let bytecode_handle = other_heap
            .bytecode_functions
            .insert(BytecodeFunctionBuilder::default().build())
            .unwrap();
        let closure_handle = other_heap
            .closure_functions
            .insert(ClosureFunction {
                bytecode: bytecode_handle,
                upvalues: Box::default(),
            })
            .unwrap();
        let foreign_fn = Val::BytecodeFunction(bytecode_handle);
        let foreign_closure = Val::ClosureFunction(closure_handle);
        let mut heap = Heap::default();

        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign_fn, foreign_fn]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign_closure, foreign_closure]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            meta::DOCSTRING_FN.eval(&mut heap, std::slice::from_ref(&foreign_fn)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            meta::DOCSTRING_FN.eval(&mut heap, std::slice::from_ref(&foreign_closure)),
            Err(VmErrorKind::InvalidHandle)
        );

        let dangling_closure = Val::ClosureFunction(
            heap.closure_functions
                .insert(ClosureFunction {
                    bytecode: bytecode_handle,
                    upvalues: Box::default(),
                })
                .unwrap(),
        );
        assert_eq!(
            meta::DOCSTRING_FN.eval(&mut heap, std::slice::from_ref(&dangling_closure)),
            Err(VmErrorKind::InvalidHandle)
        );
    }

    #[test]
    fn invalid_vec_handle_returns_error_instead_of_panicking() {
        let mut other_heap = Heap::default();
        let foreign = Val::Vec(other_heap.vecs.insert(vec![Val::Int(1)]).unwrap());
        let mut heap = Heap::default();

        assert_eq!(
            VEC_PUSH_FN.eval(&mut heap, &[foreign, Val::Int(2)]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            VEC_POP_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            VEC_SET_FN.eval(&mut heap, &[foreign, Val::Int(0), Val::Int(9)]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            VEC_CLEAR_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            LEN_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            EMPTY_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            FIRST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            LAST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            REST_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            NTH_FN.eval(&mut heap, &[foreign, Val::Int(0)]),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            CONCAT_FN.eval(&mut heap, std::slice::from_ref(&foreign)),
            Err(VmErrorKind::InvalidHandle)
        );
        assert_eq!(
            EQUAL_FN.eval(&mut heap, &[foreign, foreign]),
            Err(VmErrorKind::InvalidHandle)
        );
    }
}
