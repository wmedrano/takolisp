use std::collections::HashSet;

use smol_str::SmolStr;

pub mod custom;
pub mod function;
pub mod symbol;

pub use custom::{CustomObject, CustomType, EqContext};
use function::{BytecodeFunction, NativeFunction};
pub use symbol::{Symbol, SymbolTable};

use crate::{
    Handle, Heap, InvalidHandle, Slab, SlabOverflow, error::VmErrorKind,
    val::function::ClosureFunction,
};

static EMPTY_SMOL_STR: SmolStr = SmolStr::new_static("");

/// Contains a value from the Vm.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum Val {
    #[default]
    Nil,
    Undefined,
    Bool(bool),
    Int(i64),
    Float(f64),
    EmptyString,
    String(Handle<SmolStr>),
    Symbol(Symbol),
    Pair(Handle<Pair>),
    Vec(Handle<Vec<Val>>),
    NativeFunction(&'static NativeFunction),
    BytecodeFunction(Handle<BytecodeFunction>),
    ClosureFunction(Handle<ClosureFunction>),
    Custom(Handle<CustomObject>),
}

/// A mutable cons cell holding `car` and `cdr` values.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Pair {
    pub car: Val,
    pub cdr: Val,
}

impl Pair {
    pub fn new(car: Val, cdr: Val) -> Self {
        Self { car, cdr }
    }
}

impl Val {
    pub fn string(
        strings: &mut Slab<SmolStr>,
        s: impl Into<SmolStr>,
    ) -> Result<Self, SlabOverflow> {
        let s = s.into();
        if s.is_empty() {
            Ok(Val::EmptyString)
        } else {
            Ok(Val::String(strings.insert(s)?))
        }
    }

    pub fn pair(pairs: &mut Slab<Pair>, car: Val, cdr: Val) -> Result<Self, SlabOverflow> {
        Ok(Val::Pair(pairs.insert(Pair::new(car, cdr))?))
    }

    pub fn list<I>(pairs: &mut Slab<Pair>, items: I) -> Result<Self, SlabOverflow>
    where
        I: IntoIterator<Item = Val>,
        I::IntoIter: DoubleEndedIterator,
    {
        items
            .into_iter()
            .rev()
            .try_fold(Val::Nil, |cdr, car| Val::pair(pairs, car, cdr))
    }

    pub fn custom<T: CustomType>(
        custom: &mut Slab<CustomObject>,
        value: T,
    ) -> Result<Self, SlabOverflow> {
        Ok(Val::Custom(custom.insert(CustomObject::new(value))?))
    }

    pub fn is_falsey(&self) -> bool {
        matches!(self, Val::Bool(false))
    }

    #[inline]
    pub fn try_as_int(&self) -> Result<i64, VmErrorKind> {
        match self {
            Val::Int(n) => Ok(*n),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "int",
                    actual: *self,
                })
            }
        }
    }

    #[inline]
    pub fn try_as_smol_str<'a>(
        &self,
        strings: &'a Slab<SmolStr>,
    ) -> Result<&'a SmolStr, VmErrorKind> {
        match self {
            Val::EmptyString => Ok(&EMPTY_SMOL_STR),
            Val::String(handle) => Ok(strings.get(*handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "string",
                    actual: *self,
                })
            }
        }
    }

    #[inline]
    pub fn try_as_pair<'a>(&self, pairs: &'a Slab<Pair>) -> Result<&'a Pair, VmErrorKind> {
        match self {
            Val::Pair(handle) => Ok(pairs.get(*handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "pair",
                    actual: *self,
                })
            }
        }
    }

    #[inline]
    pub fn try_as_pair_mut<'a>(
        &self,
        pairs: &'a mut Slab<Pair>,
    ) -> Result<&'a mut Pair, VmErrorKind> {
        match self {
            Val::Pair(handle) => Ok(pairs.get_mut(*handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "pair",
                    actual: *self,
                })
            }
        }
    }

    #[inline]
    pub fn try_as_vec<'a>(&self, vecs: &'a Slab<Vec<Val>>) -> Result<&'a Vec<Val>, VmErrorKind> {
        match self {
            Val::Vec(handle) => Ok(vecs.get(*handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "vec",
                    actual: *self,
                })
            }
        }
    }

    #[inline]
    pub fn try_as_symbol(&self) -> Result<Symbol, VmErrorKind> {
        match self {
            Val::Symbol(sym) => Ok(*sym),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "symbol",
                    actual: *self,
                })
            }
        }
    }

    #[inline]
    pub fn try_as_vec_mut<'a>(
        &self,
        vecs: &'a mut Slab<Vec<Val>>,
    ) -> Result<&'a mut Vec<Val>, VmErrorKind> {
        match self {
            Val::Vec(handle) => Ok(vecs.get_mut(*handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "vec",
                    actual: *self,
                })
            }
        }
    }

    #[inline]
    pub fn is_custom<T: CustomType>(
        &self,
        custom: &Slab<CustomObject>,
    ) -> Result<bool, InvalidHandle> {
        match self {
            Val::Custom(handle) => Ok(custom.get(*handle)?.is::<T>()),
            _ => Ok(false),
        }
    }

    #[inline]
    pub fn try_as_custom<'a, T: CustomType>(
        &self,
        custom: &'a Slab<CustomObject>,
    ) -> Result<&'a T, VmErrorKind> {
        match self {
            Val::Custom(handle) => custom.get(*handle)?.downcast_ref::<T>().ok_or_else(|| {
                std::hint::cold_path();
                VmErrorKind::InvalidType {
                    expected: T::TYPE_NAME,
                    actual: *self,
                }
            }),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: T::TYPE_NAME,
                    actual: *self,
                })
            }
        }
    }

    #[inline]
    pub fn try_as_custom_mut<'a, T: CustomType>(
        &self,
        custom: &'a mut Slab<CustomObject>,
    ) -> Result<&'a mut T, VmErrorKind> {
        match self {
            Val::Custom(handle) => custom.get_mut(*handle)?.downcast_mut::<T>().ok_or_else(|| {
                std::hint::cold_path();
                VmErrorKind::InvalidType {
                    expected: T::TYPE_NAME,
                    actual: *self,
                }
            }),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: T::TYPE_NAME,
                    actual: *self,
                })
            }
        }
    }

    pub fn formatted<'a>(&'a self, heap: &'a Heap) -> FormattedVal<'a> {
        FormattedVal { val: self, heap }
    }

    pub fn fmt_display(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        heap: Option<&Heap>,
    ) -> std::fmt::Result {
        const MAX_DEPTH: usize = 10;
        self.display(f, heap, MAX_DEPTH)
    }

    fn display(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        heap: Option<&Heap>,
        max_depth: usize,
    ) -> std::fmt::Result {
        let symbols = heap.map(|heap| &heap.symbols);
        match self {
            Val::Nil => f.write_str("nil"),
            Val::Undefined => f.write_str("#<undefined>"),
            Val::Bool(true) => f.write_str("#true"),
            Val::Bool(false) => f.write_str("#false"),
            Val::Int(n) => write!(f, "{n}"),
            Val::Float(n) => write!(f, "{n}"),
            Val::EmptyString => f.write_str("\"\""),
            Val::String(handle) => match heap.and_then(|heap| heap.strings.get(*handle).ok()) {
                Some(s) => write!(f, "{s:?}"),
                None => write!(f, "#<string#{}>", handle.index()),
            },
            Val::Symbol(sym) => fmt_symbol(f, sym, symbols),
            Val::Pair(handle) => {
                let Some(pairs) = heap.map(|heap| &heap.pairs) else {
                    return write!(f, "#<pair#{}>", handle.index());
                };
                if max_depth == 0 {
                    return f.write_str("(...)");
                }
                let Ok(mut current) = pairs.get(*handle) else {
                    return write!(f, "#<pair#{}>", handle.index());
                };
                f.write_str("(")?;
                let mut seen = HashSet::new();
                let mut current_handle = *handle;
                loop {
                    seen.insert(current_handle);
                    current.car.display(f, heap, max_depth - 1)?;
                    match &current.cdr {
                        Val::Nil => break,
                        Val::Pair(next_handle) => {
                            if seen.contains(next_handle) {
                                f.write_str(" . (...)")?;
                                break;
                            }
                            match pairs.get(*next_handle) {
                                Ok(next) => {
                                    f.write_str(" ")?;
                                    current_handle = *next_handle;
                                    current = next;
                                }
                                Err(_) => {
                                    write!(f, " . #<pair#{}>", next_handle.index())?;
                                    break;
                                }
                            }
                        }
                        other => {
                            f.write_str(" . ")?;
                            other.display(f, heap, max_depth - 1)?;
                            break;
                        }
                    }
                }
                f.write_str(")")
            }
            Val::Vec(handle) => {
                let Some(items) = heap.and_then(|heap| heap.vecs.get(*handle).ok()) else {
                    return write!(f, "#<vec#{}>", handle.index());
                };
                if items.is_empty() {
                    return f.write_str("(vec)");
                }
                if max_depth == 0 {
                    return f.write_str("(vec ...)");
                }
                f.write_str("(vec")?;
                for item in items.iter() {
                    f.write_str(" ")?;
                    item.display(f, heap, max_depth - 1)?;
                }
                f.write_str(")")
            }
            Val::NativeFunction(func) => {
                if func.name().is_empty() {
                    f.write_str("#<native-fn>")
                } else {
                    write!(f, "#<native-fn {}>", func.name())
                }
            }
            Val::BytecodeFunction(handle) => {
                match heap.and_then(|heap| heap.bytecode_functions.get(*handle).ok()) {
                    Some(func) => match func.name() {
                        Some(name) => {
                            f.write_str("#<fn ")?;
                            fmt_symbol(f, name, symbols)?;
                            f.write_str(">")
                        }
                        None => f.write_str("#<fn>"),
                    },
                    None => write!(f, "#<fn#{}>", handle.index()),
                }
            }
            Val::ClosureFunction(handle) => match heap.and_then(|heap| {
                let closure = heap.closure_functions.get(*handle).ok()?;
                heap.bytecode_functions.get(closure.bytecode).ok()
            }) {
                Some(bytecode) => match bytecode.name() {
                    Some(name) => {
                        f.write_str("#<fn* ")?;
                        fmt_symbol(f, name, symbols)?;
                        f.write_str(">")
                    }
                    None => f.write_str("#<fn*>"),
                },
                None => write!(f, "#<fn*#{}>", handle.index()),
            },
            Val::Custom(handle) => match heap.and_then(|heap| heap.custom.get(*handle).ok()) {
                Some(obj) => write!(f, "#<{}>", obj.type_name()),
                None => write!(f, "#<custom#{}>", handle.index()),
            },
        }
    }

    fn fmt_debug(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        heap: &Heap,
        max_depth: usize,
    ) -> std::fmt::Result {
        struct DepthDebug<'a> {
            val: &'a Val,
            heap: &'a Heap,
            max_depth: usize,
        }
        impl std::fmt::Debug for DepthDebug<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.val.fmt_debug(f, self.heap, self.max_depth)
            }
        }

        match self {
            Val::Nil => f.write_str("Nil"),
            Val::Undefined => f.write_str("Undefined"),
            Val::Bool(b) => f.debug_tuple("Bool").field(b).finish(),
            Val::Int(n) => f.debug_tuple("Int").field(n).finish(),
            Val::Float(n) => f.debug_tuple("Float").field(n).finish(),
            Val::EmptyString => f.write_str("EmptyString"),
            Val::String(handle) => match heap.strings.get(*handle) {
                Ok(s) => f.debug_tuple("String").field(s).finish(),
                Err(_) => f.debug_tuple("String").field(handle).finish(),
            },
            Val::Symbol(sym) => match heap.symbols.resolve(sym) {
                Some(s) => write!(f, "Symbol({s:?})"),
                None => std::fmt::Debug::fmt(sym, f),
            },
            Val::Pair(handle) => {
                if max_depth == 0 {
                    return f.write_str("Pair(...)");
                }
                match heap.pairs.get(*handle) {
                    Ok(pair) => f
                        .debug_tuple("Pair")
                        .field(&DepthDebug {
                            val: &pair.car,
                            heap,
                            max_depth: max_depth - 1,
                        })
                        .field(&DepthDebug {
                            val: &pair.cdr,
                            heap,
                            max_depth: max_depth - 1,
                        })
                        .finish(),
                    Err(_) => f.debug_tuple("Pair").field(handle).finish(),
                }
            }
            Val::Vec(handle) => {
                if max_depth == 0 {
                    return f.write_str("Vec(...)");
                }
                match heap.vecs.get(*handle) {
                    Ok(items) => {
                        f.write_str("Vec(")?;
                        let mut list = f.debug_list();
                        for item in items.iter() {
                            list.entry(&DepthDebug {
                                val: item,
                                heap,
                                max_depth: max_depth - 1,
                            });
                        }
                        list.finish()?;
                        f.write_str(")")
                    }
                    Err(_) => f.debug_tuple("Vec").field(handle).finish(),
                }
            }
            Val::NativeFunction(func) => f.debug_tuple("NativeFunction").field(func).finish(),
            Val::BytecodeFunction(handle) => match heap.bytecode_functions.get(*handle) {
                Ok(func) => f.debug_tuple("BytecodeFunction").field(func).finish(),
                Err(_) => f.debug_tuple("BytecodeFunction").field(handle).finish(),
            },
            Val::ClosureFunction(handle) => match heap.closure_functions.get(*handle) {
                Ok(func) => f.debug_tuple("ClosureFunction").field(func).finish(),
                Err(_) => f.debug_tuple("ClosureFunction").field(handle).finish(),
            },
            Val::Custom(handle) => match heap.custom.get(*handle) {
                Ok(obj) => f.debug_tuple("Custom").field(obj).finish(),
                Err(_) => f.debug_tuple("Custom").field(handle).finish(),
            },
        }
    }
}

fn fmt_symbol(
    f: &mut std::fmt::Formatter<'_>,
    sym: &Symbol,
    symbols: Option<&SymbolTable>,
) -> std::fmt::Result {
    match symbols.and_then(|table| table.resolve(sym)) {
        Some(s) => f.write_str(s),
        None => std::fmt::Display::fmt(sym, f),
    }
}

/// Formats a [`Val`] using context from a [`Heap`].
#[derive(Clone, Copy)]
pub struct FormattedVal<'a> {
    val: &'a Val,
    heap: &'a Heap,
}

impl std::fmt::Display for FormattedVal<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.val.fmt_display(f, Some(self.heap))
    }
}

impl std::fmt::Debug for FormattedVal<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const MAX_DEPTH: usize = 10;
        self.val.fmt_debug(f, self.heap, MAX_DEPTH)
    }
}

#[cfg(test)]
mod tests {
    use crate::{ModuleId, Vm, error::VmErrorKind, symbol, val::function::BytecodeFunctionBuilder};

    use super::*;

    #[test]
    fn val_is_16_bytes_and_copy() {
        fn assert_copy<T: Copy>() {}
        assert_copy::<Val>();
        assert_copy::<Pair>();
        assert_eq!(std::mem::size_of::<Val>(), 16);
    }

    #[test]
    fn false_bool_is_falsey() {
        assert!(Val::Bool(false).is_falsey());
    }

    #[test]
    fn non_false_values_are_not_falsey() {
        let mut heap = Heap::default();
        let empty_str = heap.strings.insert(SmolStr::default()).unwrap();
        let pair = Val::pair(&mut heap.pairs, Val::Bool(false), Val::Nil).unwrap();
        let empty_vec = Val::Vec(heap.vecs.insert(vec![]).unwrap());
        assert!(!Val::Bool(true).is_falsey());
        assert!(!Val::Nil.is_falsey());
        assert!(!Val::Int(0).is_falsey());
        assert!(!Val::Float(0.0).is_falsey());
        assert!(!Val::String(empty_str).is_falsey());
        assert!(!Val::Symbol(symbol!("false")).is_falsey());
        assert!(!pair.is_falsey());
        assert!(!empty_vec.is_falsey());
    }

    #[test]
    fn primitives_display_as_lisp_literals() {
        let mut vm = Vm::new();
        let newline_str = vm.heap_mut().strings.insert(SmolStr::new("a\nb")).unwrap();
        assert_eq!(Val::Nil.formatted(vm.heap()).to_string(), "nil");
        assert_eq!(
            Val::Undefined.formatted(vm.heap()).to_string(),
            "#<undefined>"
        );
        assert_eq!(Val::Bool(true).formatted(vm.heap()).to_string(), "#true");
        assert_eq!(Val::Bool(false).formatted(vm.heap()).to_string(), "#false");
        assert_eq!(Val::Int(-42).formatted(vm.heap()).to_string(), "-42");
        assert_eq!(Val::Float(3.5).formatted(vm.heap()).to_string(), "3.5");
        assert_eq!(
            Val::String(newline_str).formatted(vm.heap()).to_string(),
            r#""a\nb""#
        );
        assert_eq!(
            Val::Symbol(symbol!("foo")).formatted(vm.heap()).to_string(),
            "foo"
        );
        let long_sym = vm
            .heap_mut()
            .symbols
            .intern("very-long-interned-symbol-name");
        assert_eq!(
            Val::Symbol(long_sym).formatted(vm.heap()).to_string(),
            "very-long-interned-symbol-name"
        );
    }

    #[test]
    fn primitives_debug_format_with_variant_names() {
        let mut vm = Vm::new();
        let newline_str = vm.heap_mut().strings.insert(SmolStr::new("a\nb")).unwrap();
        let long_sym = vm
            .heap_mut()
            .symbols
            .intern("very-long-interned-symbol-name");

        assert_eq!(format!("{:?}", Val::Nil.formatted(vm.heap())), "Nil");
        assert_eq!(
            format!("{:?}", Val::Int(-42).formatted(vm.heap())),
            "Int(-42)"
        );
        assert_eq!(
            format!("{:?}", Val::String(newline_str).formatted(vm.heap())),
            r#"String("a\nb")"#
        );
        assert_eq!(
            format!("{:?}", Val::Symbol(symbol!("foo")).formatted(vm.heap())),
            r#"Symbol("foo")"#
        );
        assert_eq!(
            format!("{:?}", Val::Symbol(long_sym).formatted(vm.heap())),
            r#"Symbol("very-long-interned-symbol-name")"#
        );
    }

    #[test]
    fn native_functions_display_with_optional_name() {
        let vm = Vm::new();
        fn noop(_: &mut Heap, _: &[Val]) -> Result<Val, VmErrorKind> {
            Ok(Val::Nil)
        }
        static NATIVE: NativeFunction = NativeFunction::new("", noop, "");
        assert_eq!(
            Val::NativeFunction(&NATIVE)
                .formatted(vm.heap())
                .to_string(),
            "#<native-fn>"
        );
        static NAMED_NATIVE: NativeFunction = NativeFunction::new("add", noop, "");
        assert_eq!(
            Val::NativeFunction(&NAMED_NATIVE)
                .formatted(vm.heap())
                .to_string(),
            "#<native-fn add>"
        );
    }

    #[test]
    fn bytecode_functions_display_with_optional_name() {
        let mut vm = Vm::new();
        let named_fn = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    module: ModuleId::internal(symbol!("test")),
                    name: Some(symbol!("add")),
                    ..Default::default()
                }
                .build(),
            )
            .unwrap();
        assert_eq!(
            Val::BytecodeFunction(named_fn)
                .formatted(vm.heap())
                .to_string(),
            "#<fn add>"
        );

        let long_name = vm.heap_mut().symbols.intern("a-very-long-function-name");
        let long_named_fn = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    module: ModuleId::internal(symbol!("test")),
                    name: Some(long_name),
                    ..Default::default()
                }
                .build(),
            )
            .unwrap();
        assert_eq!(
            Val::BytecodeFunction(long_named_fn)
                .formatted(vm.heap())
                .to_string(),
            "#<fn a-very-long-function-name>"
        );

        let anon_fn = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    module: ModuleId::internal(symbol!("test")),
                    ..Default::default()
                }
                .build(),
            )
            .unwrap();
        assert_eq!(
            Val::BytecodeFunction(anon_fn)
                .formatted(vm.heap())
                .to_string(),
            "#<fn>"
        );
    }

    #[test]
    fn closure_functions_display_with_optional_name() {
        let mut vm = Vm::new();
        let named_closure = vm
            .eval_str("(define (make x) (define (add y) (+ x y)) add) (make 1)")
            .unwrap();
        assert_eq!(named_closure.formatted(vm.heap()).to_string(), "#<fn* add>");

        let anon_closure = vm
            .eval_str("((lambda (x) (lambda (y) (+ x y))) 1)")
            .unwrap();
        assert_eq!(anon_closure.formatted(vm.heap()).to_string(), "#<fn*>");
    }

    #[test]
    fn invalid_function_handles_display_without_panicking() {
        let mut vm = Vm::new();
        let named_fn = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    module: ModuleId::internal(symbol!("test")),
                    name: Some(symbol!("add")),
                    ..Default::default()
                }
                .build(),
            )
            .unwrap();
        let named_closure = vm
            .eval_str("(define (make x) (define (add y) (+ x y)) add) (make 1)")
            .unwrap();

        let empty_heap = Heap::default();
        assert_eq!(
            Val::BytecodeFunction(named_fn)
                .formatted(&empty_heap)
                .to_string(),
            "#<fn#0>"
        );
        assert_eq!(named_closure.formatted(&empty_heap).to_string(), "#<fn*#0>");
    }

    #[test]
    fn invalid_function_handles_debug_format_with_handle_info() {
        let mut vm = Vm::new();
        let named_fn = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    module: ModuleId::internal(symbol!("test")),
                    name: Some(symbol!("add")),
                    ..Default::default()
                }
                .build(),
            )
            .unwrap();
        let named_closure = vm
            .eval_str("(define (make x) (define (add y) (+ x y)) add) (make 1)")
            .unwrap();

        let empty_heap = Heap::default();
        assert_eq!(
            format!(
                "{:?}",
                Val::BytecodeFunction(named_fn).formatted(&empty_heap)
            ),
            "BytecodeFunction(Handle(#0:0))"
        );
        assert_eq!(
            format!("{:?}", named_closure.formatted(&empty_heap)),
            "ClosureFunction(Handle(#0:0))"
        );
    }

    #[test]
    fn proper_and_dotted_pairs_display_as_lisp_lists() {
        let mut vm = Vm::new();
        let empty = Val::list(&mut vm.heap_mut().pairs, []).unwrap();
        let one = Val::list(&mut vm.heap_mut().pairs, [Val::Int(1)]).unwrap();
        let three = Val::list(
            &mut vm.heap_mut().pairs,
            [Val::Int(1), Val::Int(2), Val::Int(3)],
        )
        .unwrap();
        let dotted = Val::pair(&mut vm.heap_mut().pairs, Val::Int(1), Val::Int(2)).unwrap();
        let tail = Val::pair(&mut vm.heap_mut().pairs, Val::Int(2), Val::Int(3)).unwrap();
        let dotted_chain = Val::pair(&mut vm.heap_mut().pairs, Val::Int(1), tail).unwrap();
        let inner_list = Val::list(&mut vm.heap_mut().pairs, [Val::Int(1), Val::Int(2)]).unwrap();
        let inner_pair = Val::pair(&mut vm.heap_mut().pairs, Val::Int(3), Val::Int(4)).unwrap();
        let nested = Val::list(&mut vm.heap_mut().pairs, [inner_list, inner_pair]).unwrap();

        assert_eq!(empty.formatted(vm.heap()).to_string(), "nil");
        assert_eq!(one.formatted(vm.heap()).to_string(), "(1)");
        assert_eq!(three.formatted(vm.heap()).to_string(), "(1 2 3)");
        assert_eq!(dotted.formatted(vm.heap()).to_string(), "(1 . 2)");
        assert_eq!(dotted_chain.formatted(vm.heap()).to_string(), "(1 2 . 3)");
        assert_eq!(nested.formatted(vm.heap()).to_string(), "((1 2) (3 . 4))");
    }

    #[test]
    fn shared_non_cyclic_pairs_display_without_truncation() {
        let mut vm = Vm::new();
        let shared = Val::list(&mut vm.heap_mut().pairs, [Val::Int(1)]).unwrap();
        let list = Val::list(&mut vm.heap_mut().pairs, [shared, shared]).unwrap();
        assert_eq!(list.formatted(vm.heap()).to_string(), "((1) (1))");
    }

    #[test]
    fn deeply_nested_pairs_truncate_with_ellipsis() {
        let mut vm = Vm::new();
        let mut deep = Val::Int(1);
        for _ in 0..100 {
            deep = Val::pair(&mut vm.heap_mut().pairs, deep, Val::Nil).unwrap();
        }
        assert!(deep.formatted(vm.heap()).to_string().contains("(...)"));
    }

    #[test]
    fn cyclic_pairs_truncate_with_ellipsis() {
        let mut vm = Vm::new();
        let self_cdr = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::Int(1), Val::Nil))
            .unwrap();
        vm.heap_mut().pairs.get_mut(self_cdr).unwrap().cdr = Val::Pair(self_cdr);
        assert_eq!(
            Val::Pair(self_cdr).formatted(vm.heap()).to_string(),
            "(1 . (...))"
        );

        let second = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::Int(2), Val::Nil))
            .unwrap();
        let first = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::Int(1), Val::Pair(second)))
            .unwrap();
        vm.heap_mut().pairs.get_mut(second).unwrap().cdr = Val::Pair(first);
        assert_eq!(
            Val::Pair(first).formatted(vm.heap()).to_string(),
            "(1 2 . (...))"
        );
    }

    #[test]
    fn invalid_pair_handle_displays_without_panicking() {
        let mut other = Heap::default();
        let foreign = Val::pair(&mut other.pairs, Val::Int(1), Val::Nil).unwrap();
        let vm = Vm::new();

        assert_eq!(foreign.formatted(vm.heap()).to_string(), "#<pair#0>");
    }

    #[test]
    fn invalid_pair_handle_debug_formats_with_handle_info() {
        let mut other = Heap::default();
        let foreign = Val::pair(&mut other.pairs, Val::Int(1), Val::Nil).unwrap();
        let vm = Vm::new();

        assert_eq!(
            format!("{:?}", foreign.formatted(vm.heap())),
            "Pair(Handle(#0:0))"
        );
    }

    #[test]
    fn vecs_display_with_vec_constructor() {
        let mut vm = Vm::new();
        let empty = Val::Vec(vm.heap_mut().vecs.insert(vec![]).unwrap());
        let inner = Val::Vec(vm.heap_mut().vecs.insert(vec![Val::Int(3)]).unwrap());
        let mid = Val::Vec(vm.heap_mut().vecs.insert(vec![Val::Int(2), inner]).unwrap());
        let nested = Val::Vec(vm.heap_mut().vecs.insert(vec![Val::Int(1), mid]).unwrap());

        assert_eq!(empty.formatted(vm.heap()).to_string(), "(vec)");
        assert_eq!(
            nested.formatted(vm.heap()).to_string(),
            "(vec 1 (vec 2 (vec 3)))"
        );
    }

    #[test]
    fn nested_vecs_beyond_max_depth_truncate_with_ellipsis() {
        let mut vm = Vm::new();
        let mut deep = Val::Int(1);
        for _ in 0..100 {
            deep = Val::Vec(vm.heap_mut().vecs.insert(vec![deep]).unwrap());
        }

        assert!(deep.formatted(vm.heap()).to_string().contains("(vec ...)"));
    }

    #[test]
    fn invalid_vec_handle_displays_without_panicking() {
        let mut other = Heap::default();
        let foreign = Val::Vec(other.vecs.insert(vec![Val::Int(1)]).unwrap());
        let vm = Vm::new();

        assert_eq!(foreign.formatted(vm.heap()).to_string(), "#<vec#0>");
    }

    #[test]
    fn invalid_vec_handle_debug_formats_with_handle_info() {
        let mut other = Heap::default();
        let foreign = Val::Vec(other.vecs.insert(vec![Val::Int(1)]).unwrap());
        let vm = Vm::new();

        assert_eq!(
            format!("{:?}", foreign.formatted(vm.heap())),
            "Vec(Handle(#0:0))"
        );
    }

    #[test]
    fn cloned_vals_share_underlying_allocations() {
        let mut heap = Heap::default();
        let s1 = Val::String(heap.strings.insert(SmolStr::new("hello")).unwrap());
        let s2 = s1;
        let (Val::String(a), Val::String(b)) = (&s1, &s2) else {
            unreachable!();
        };
        assert_eq!(a, b);

        let v1 = Val::Vec(heap.vecs.insert(vec![Val::Int(1)]).unwrap());
        let v2 = v1;
        let (Val::Vec(va), Val::Vec(vb)) = (&v1, &v2) else {
            unreachable!();
        };
        assert_eq!(va, vb);
        heap.vecs.get_mut(*va).unwrap().push(Val::Int(2));
        assert_eq!(
            heap.vecs.get(*vb).unwrap().as_slice(),
            &[Val::Int(1), Val::Int(2)]
        );

        let p1 = Val::pair(&mut heap.pairs, Val::Int(1), Val::Int(2)).unwrap();
        let p2 = p1;
        let (Val::Pair(pa), Val::Pair(pb)) = (&p1, &p2) else {
            unreachable!();
        };
        assert_eq!(pa, pb);
        heap.pairs.get_mut(*pa).unwrap().car = Val::Int(10);
        assert_eq!(heap.pairs.get(*pb).unwrap().car, Val::Int(10));

        let f1 = Val::BytecodeFunction(
            heap.bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        module: ModuleId::internal(symbol!("test")),
                        name: Some(symbol!("f")),
                        ..Default::default()
                    }
                    .build(),
                )
                .unwrap(),
        );
        let f2 = f1;
        let (Val::BytecodeFunction(fa), Val::BytecodeFunction(fb)) = (&f1, &f2) else {
            unreachable!();
        };
        assert_eq!(fa, fb);
    }

    #[test]
    fn empty_string_sentinel_does_not_allocate_in_slab() {
        let mut heap = Heap::default();
        let empty = Val::string(&mut heap.strings, "").unwrap();
        assert_eq!(empty, Val::EmptyString);
        assert_eq!(heap.strings.slots_count(), 0);
        assert_eq!(
            empty.try_as_smol_str(&heap.strings).map(SmolStr::as_str),
            Ok("")
        );

        let non_empty = Val::string(&mut heap.strings, "hello").unwrap();
        assert!(matches!(non_empty, Val::String(_)));
        assert_eq!(heap.strings.slots_count(), 1);
    }

    #[test]
    fn empty_string_sentinel_is_truthy_and_formats_as_empty_quotes() {
        let heap = Heap::default();
        assert!(!Val::EmptyString.is_falsey());
        assert_eq!(Val::EmptyString.formatted(&heap).to_string(), r#""""#);
        assert_eq!(
            format!("{:?}", Val::EmptyString.formatted(&heap)),
            "EmptyString"
        );
    }
}
