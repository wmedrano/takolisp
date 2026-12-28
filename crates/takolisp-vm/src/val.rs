use std::collections::HashSet;

use smol_str::SmolStr;

pub(crate) mod custom;
pub(crate) mod function;
pub(crate) mod map;
pub(crate) mod pair;
pub(crate) mod short_str;
pub(crate) mod symbol;

pub use custom::{Custom, CustomVal};
use function::{BytecodeFunction, NativeFunction};
pub(crate) use short_str::ShortStr;
use symbol::ResolvedSymbol;
pub use symbol::{Symbol, SymbolTable};

use crate::{
    Handle, Heap, Map, Pair,
    error::VmErrorKind,
    reader::{Reader, ValReadError, ValReader},
    val::function::ClosureFunction,
};

/// Contains a value from the Vm.
#[derive(Copy, Clone, Default, PartialEq)]
pub struct Val(pub(crate) ValRepr);

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) enum ValRepr {
    #[default]
    Undefined,
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    ShortString(ShortStr),
    String(Handle<SmolStr>),
    Symbol(Symbol),
    Keyword(Symbol),
    Pair(Handle<Pair>),
    Map(Handle<Map>),
    Vec(Handle<Vec<Val>>),
    NativeFunction(&'static NativeFunction),
    BytecodeFunction(Handle<BytecodeFunction>),
    ClosureFunction(Handle<ClosureFunction>),
    Custom(Handle<CustomVal>),
}

impl std::fmt::Debug for Val {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.0, f)
    }
}

impl Val {
    pub const UNDEFINED: Val = Val(ValRepr::Undefined);
    pub const NIL: Val = Val(ValRepr::Nil);
    pub const TRUE: Val = Val(ValRepr::Bool(true));
    pub const FALSE: Val = Val(ValRepr::Bool(false));
    pub(crate) const EMPTY_STRING: Val = Val(ValRepr::ShortString(ShortStr::EMPTY));

    #[inline]
    pub const fn bool(b: bool) -> Val {
        Val(ValRepr::Bool(b))
    }

    #[inline]
    pub const fn int(n: i64) -> Val {
        Val(ValRepr::Int(n))
    }

    #[inline]
    pub const fn float(n: f64) -> Val {
        Val(ValRepr::Float(n))
    }

    #[inline]
    pub const fn symbol(sym: Symbol) -> Val {
        Val(ValRepr::Symbol(sym))
    }

    #[inline]
    pub const fn keyword(sym: Symbol) -> Val {
        Val(ValRepr::Keyword(sym))
    }

    #[inline]
    pub const fn native_function(func: &'static NativeFunction) -> Val {
        Val(ValRepr::NativeFunction(func))
    }

    #[inline]
    pub(crate) const fn repr(self) -> ValRepr {
        self.0
    }

    #[inline]
    pub(crate) const fn short_string(s: ShortStr) -> Val {
        Val(ValRepr::ShortString(s))
    }

    #[inline]
    pub(crate) const fn string(handle: Handle<SmolStr>) -> Val {
        Val(ValRepr::String(handle))
    }

    #[inline]
    pub(crate) const fn pair(handle: Handle<Pair>) -> Val {
        Val(ValRepr::Pair(handle))
    }

    #[inline]
    pub(crate) const fn map(handle: Handle<Map>) -> Val {
        Val(ValRepr::Map(handle))
    }

    #[inline]
    pub(crate) const fn vec(handle: Handle<Vec<Val>>) -> Val {
        Val(ValRepr::Vec(handle))
    }

    #[inline]
    pub(crate) const fn bytecode_function(handle: Handle<BytecodeFunction>) -> Val {
        Val(ValRepr::BytecodeFunction(handle))
    }

    #[inline]
    pub(crate) const fn closure_function(handle: Handle<ClosureFunction>) -> Val {
        Val(ValRepr::ClosureFunction(handle))
    }

    #[inline]
    pub(crate) const fn custom(handle: Handle<CustomVal>) -> Val {
        Val(ValRepr::Custom(handle))
    }

    /// Parse `source` into `Val` through an iterator.
    pub fn reader<'a>(
        source: &'a str,
        heap: &'a mut Heap,
    ) -> impl 'a + Iterator<Item = Result<Val, ValReadError>> {
        let reader = ValReader::new(heap);
        reader.iter(source)
    }

    #[inline]
    pub const fn is_undefined(&self) -> bool {
        matches!(self.0, ValRepr::Undefined)
    }

    #[inline]
    pub const fn is_nil(&self) -> bool {
        matches!(self.0, ValRepr::Nil)
    }

    #[inline]
    pub const fn is_bool(&self) -> bool {
        matches!(self.0, ValRepr::Bool(_))
    }

    #[inline]
    pub const fn is_int(&self) -> bool {
        matches!(self.0, ValRepr::Int(_))
    }

    #[inline]
    pub const fn is_float(&self) -> bool {
        matches!(self.0, ValRepr::Float(_))
    }

    #[inline]
    pub const fn is_number(&self) -> bool {
        matches!(self.0, ValRepr::Int(_) | ValRepr::Float(_))
    }

    #[inline]
    pub const fn is_string(&self) -> bool {
        matches!(self.0, ValRepr::ShortString(_) | ValRepr::String(_))
    }

    #[inline]
    pub const fn is_symbol(&self) -> bool {
        matches!(self.0, ValRepr::Symbol(_))
    }

    #[inline]
    pub const fn is_keyword(&self) -> bool {
        matches!(self.0, ValRepr::Keyword(_))
    }

    #[inline]
    pub const fn is_pair(&self) -> bool {
        matches!(self.0, ValRepr::Pair(_))
    }

    #[inline]
    pub const fn is_map(&self) -> bool {
        matches!(self.0, ValRepr::Map(_))
    }

    #[inline]
    pub const fn is_vec(&self) -> bool {
        matches!(self.0, ValRepr::Vec(_))
    }

    #[inline]
    pub const fn is_fn(&self) -> bool {
        matches!(
            self.0,
            ValRepr::NativeFunction(_) | ValRepr::BytecodeFunction(_) | ValRepr::ClosureFunction(_)
        )
    }

    #[inline]
    pub const fn is_custom(&self) -> bool {
        matches!(self.0, ValRepr::Custom(_))
    }

    /// Returns false on falsey values.
    ///
    /// Only the `#false` value is falsey.
    pub fn is_falsey(&self) -> bool {
        matches!(self.0, ValRepr::Bool(false))
    }

    /// Return a `bool` if the value is a bool.
    #[inline]
    pub fn try_as_bool(&self) -> Result<bool, VmErrorKind> {
        match self.repr() {
            ValRepr::Bool(b) => Ok(b),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "bool",
                    actual: *self,
                })
            }
        }
    }

    /// Return an `i64` if the value is an int.
    ///
    /// Note that float values will not coerce to ints.
    #[inline]
    pub fn try_as_int(&self) -> Result<i64, VmErrorKind> {
        match self.repr() {
            ValRepr::Int(n) => Ok(n),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "int",
                    actual: *self,
                })
            }
        }
    }

    /// Return an `f64` if the value is a float.
    ///
    /// Note that int values will not coerce to floats.
    #[inline]
    pub fn try_as_float(&self) -> Result<f64, VmErrorKind> {
        match self.repr() {
            ValRepr::Float(n) => Ok(n),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "float",
                    actual: *self,
                })
            }
        }
    }

    /// Returns the value as a `&str`.
    #[inline]
    pub fn try_as_str<'a>(&'a self, heap: &'a Heap) -> Result<&'a str, VmErrorKind> {
        match &self.0 {
            ValRepr::ShortString(s) => Ok(s.as_str()),
            ValRepr::String(handle) => Ok(heap.strings.get(*handle)?.as_str()),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "string",
                    actual: *self,
                })
            }
        }
    }

    /// Returns the value as an owned `SmolStr`.
    #[inline]
    pub(crate) fn try_as_smol_str(&self, heap: &Heap) -> Result<SmolStr, VmErrorKind> {
        match &self.0 {
            ValRepr::ShortString(s) => Ok(SmolStr::new_inline(s.as_str())),
            ValRepr::String(handle) => Ok(heap.strings.get(*handle)?.clone()),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "string",
                    actual: *self,
                })
            }
        }
    }

    /// Return the value as a `Pair`.
    #[inline]
    pub fn try_as_pair<'a>(&self, heap: &'a Heap) -> Result<&'a Pair, VmErrorKind> {
        match self.repr() {
            ValRepr::Pair(handle) => Ok(heap.pairs.get(handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "pair",
                    actual: *self,
                })
            }
        }
    }

    /// Return the value as a mutable `Pair`.
    #[inline]
    pub fn try_as_pair_mut<'a>(&self, heap: &'a mut Heap) -> Result<&'a mut Pair, VmErrorKind> {
        match self.repr() {
            ValRepr::Pair(handle) => Ok(heap.pairs.get_mut(handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "pair",
                    actual: *self,
                })
            }
        }
    }

    /// Return the value as a `Map`
    #[inline]
    pub fn try_as_map<'a>(&self, heap: &'a Heap) -> Result<&'a Map, VmErrorKind> {
        match self.repr() {
            ValRepr::Map(handle) => Ok(heap.maps.get(handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "map",
                    actual: *self,
                })
            }
        }
    }

    /// Return the value as a mutable `Map`.
    #[inline]
    pub fn try_as_map_mut<'a>(&self, heap: &'a mut Heap) -> Result<&'a mut Map, VmErrorKind> {
        match self.repr() {
            ValRepr::Map(handle) => Ok(heap.maps.get_mut(handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "map",
                    actual: *self,
                })
            }
        }
    }

    /// Return the value as a `Vec<Val>`
    #[inline]
    pub fn try_as_vec<'a>(&self, heap: &'a Heap) -> Result<&'a Vec<Val>, VmErrorKind> {
        match self.repr() {
            ValRepr::Vec(handle) => Ok(heap.vecs.get(handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "vec",
                    actual: *self,
                })
            }
        }
    }

    /// Return the value as a mutable `Vec<Val>`.
    #[inline]
    pub fn try_as_vec_mut<'a>(&self, heap: &'a mut Heap) -> Result<&'a mut Vec<Val>, VmErrorKind> {
        match self.repr() {
            ValRepr::Vec(handle) => Ok(heap.vecs.get_mut(handle)?),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "vec",
                    actual: *self,
                })
            }
        }
    }

    /// Return the value as a `Symbol`.
    #[inline]
    pub fn try_as_symbol(&self) -> Result<Symbol, VmErrorKind> {
        match self.repr() {
            ValRepr::Symbol(sym) => Ok(sym),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "symbol",
                    actual: *self,
                })
            }
        }
    }

    /// Return the keyword value's `Symbol`.
    #[inline]
    pub fn try_as_keyword(&self) -> Result<Symbol, VmErrorKind> {
        match self.repr() {
            ValRepr::Keyword(sym) => Ok(sym),
            _ => {
                std::hint::cold_path();
                Err(VmErrorKind::InvalidType {
                    expected: "keyword",
                    actual: *self,
                })
            }
        }
    }

    /// Return the custom value as its intended type.
    #[inline]
    pub fn try_as_custom<'a, T: custom::Custom>(
        &self,
        heap: &'a Heap,
    ) -> Result<&'a T, VmErrorKind> {
        match self.repr() {
            ValRepr::Custom(handle) => heap.custom_vals.get(handle)?.get::<T>(),
            _ => None,
        }
        .ok_or_else(|| {
            std::hint::cold_path();
            VmErrorKind::InvalidType {
                expected: T::NAME,
                actual: *self,
            }
        })
    }

    /// Return the custom value as a mutable reference of its intended type.
    #[inline]
    pub fn try_as_custom_mut<'a, T: custom::Custom>(
        &self,
        heap: &'a mut Heap,
    ) -> Result<&'a mut T, VmErrorKind> {
        match self.repr() {
            ValRepr::Custom(handle) => heap.custom_vals.get_mut(handle)?.get_mut::<T>(),
            _ => None,
        }
        .ok_or_else(|| {
            std::hint::cold_path();
            VmErrorKind::InvalidType {
                expected: T::NAME,
                actual: *self,
            }
        })
    }

    /// Create a pretty printer for the value.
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
}

impl Val {
    fn display(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        heap: Option<&Heap>,
        max_depth: usize,
    ) -> std::fmt::Result {
        let symbols = heap.map(|h| &h.symbols);
        match self.repr() {
            ValRepr::Nil => f.write_str("nil"),
            ValRepr::Undefined => f.write_str("#<undefined>"),
            ValRepr::Bool(true) => f.write_str("#true"),
            ValRepr::Bool(false) => f.write_str("#false"),
            ValRepr::Int(n) => write!(f, "{n}"),
            ValRepr::Float(n) => write!(f, "{n}"),
            ValRepr::ShortString(s) => write!(f, "{:?}", s.as_str()),
            ValRepr::String(handle) => match heap.and_then(|h| h.strings.get(handle).ok()) {
                Some(s) => write!(f, "{s:?}"),
                None => write!(f, "#<string#{}>", handle.index()),
            },
            ValRepr::Symbol(sym) => fmt_symbol(f, sym, symbols),
            ValRepr::Keyword(key) => fmt_keyword(f, key, symbols),
            ValRepr::Pair(handle) => {
                let Some(pairs) = heap.map(|h| &h.pairs) else {
                    return write!(f, "#<pair#{}>", handle.index());
                };
                if max_depth == 0 {
                    return f.write_str("(...)");
                }
                let Ok(mut current) = pairs.get(handle) else {
                    return write!(f, "#<pair#{}>", handle.index());
                };
                f.write_str("(")?;
                let mut seen = HashSet::new();
                let mut current_handle = handle;
                loop {
                    seen.insert(current_handle);
                    current.car.display(f, heap, max_depth - 1)?;
                    match current.cdr.repr() {
                        ValRepr::Nil => break,
                        ValRepr::Pair(next_handle) => {
                            if seen.contains(&next_handle) {
                                f.write_str(" . (...)")?;
                                break;
                            }
                            match pairs.get(next_handle) {
                                Ok(next) => {
                                    f.write_str(" ")?;
                                    current_handle = next_handle;
                                    current = next;
                                }
                                Err(_) => {
                                    write!(f, " . #<pair#{}>", next_handle.index())?;
                                    break;
                                }
                            }
                        }
                        _ => {
                            f.write_str(" . ")?;
                            current.cdr.display(f, heap, max_depth - 1)?;
                            break;
                        }
                    }
                }
                f.write_str(")")
            }
            ValRepr::Map(handle) => {
                let Some(map) = heap.and_then(|h| h.maps.get(handle).ok()) else {
                    return write!(f, "#<map#{}>", handle.index());
                };
                if map.is_empty() {
                    return f.write_str("(map)");
                }
                if max_depth == 0 {
                    return f.write_str("(map ...)");
                }
                f.write_str("(map")?;
                for (key, val) in map.iter() {
                    f.write_str(" ")?;
                    fmt_keyword(f, key, symbols)?;
                    f.write_str(" ")?;
                    val.display(f, heap, max_depth - 1)?;
                }
                f.write_str(")")
            }
            ValRepr::Vec(handle) => {
                let Some(items) = heap.and_then(|h| h.vecs.get(handle).ok()) else {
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
            ValRepr::NativeFunction(func) => {
                if func.name().is_empty() {
                    f.write_str("#<native-fn>")
                } else {
                    write!(f, "#<native-fn {}>", func.name())
                }
            }
            ValRepr::BytecodeFunction(handle) => {
                match heap.and_then(|h| h.bytecode_functions.get(handle).ok()) {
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
            ValRepr::ClosureFunction(handle) => match heap.and_then(|h| {
                let closure = h.closure_functions.get(handle).ok()?;
                h.bytecode_functions.get(closure.bytecode).ok()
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
            ValRepr::Custom(handle) => match heap.and_then(|h| h.custom_vals.get(handle).ok()) {
                Some(custom) => std::fmt::Display::fmt(custom, f),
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

        match self.repr() {
            ValRepr::Nil => f.write_str("Nil"),
            ValRepr::Undefined => f.write_str("Undefined"),
            ValRepr::Bool(b) => f.debug_tuple("Bool").field(&b).finish(),
            ValRepr::Int(n) => f.debug_tuple("Int").field(&n).finish(),
            ValRepr::Float(n) => f.debug_tuple("Float").field(&n).finish(),
            ValRepr::ShortString(s) => f.debug_tuple("ShortString").field(&s.as_str()).finish(),
            ValRepr::String(handle) => match heap.strings.get(handle) {
                Ok(s) => f.debug_tuple("String").field(s).finish(),
                Err(_) => f.debug_tuple("String").field(&handle).finish(),
            },
            ValRepr::Symbol(sym) => match sym.resolve(Some(&heap.symbols)) {
                ResolvedSymbol::Str(s) => write!(f, "Symbol({s:?})"),
                ResolvedSymbol::Unresolved(id) => write!(f, "Symbol(#{id})"),
            },
            ValRepr::Keyword(key) => match key.resolve(Some(&heap.symbols)) {
                ResolvedSymbol::Str(k) => write!(f, "Keyword({k:?})"),
                ResolvedSymbol::Unresolved(id) => write!(f, "Keyword(#{id})"),
            },
            ValRepr::Pair(handle) => {
                if max_depth == 0 {
                    return f.write_str("Pair(...)");
                }
                match heap.pairs.get(handle) {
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
                    Err(_) => f.debug_tuple("Pair").field(&handle).finish(),
                }
            }
            ValRepr::Vec(handle) => {
                if max_depth == 0 {
                    return f.write_str("Vec(...)");
                }
                match heap.vecs.get(handle) {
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
                    Err(_) => f.debug_tuple("Vec").field(&handle).finish(),
                }
            }
            ValRepr::Map(handle) => {
                if max_depth == 0 {
                    return f.write_str("Map(...)");
                }
                match heap.maps.get(handle) {
                    Ok(map) => {
                        f.write_str("Map(")?;
                        let mut entries = f.debug_map();
                        for (key, val) in map.iter() {
                            entries.entry(
                                &DepthDebug {
                                    val: &Val::keyword(key),
                                    heap,
                                    max_depth: max_depth - 1,
                                },
                                &DepthDebug {
                                    val: &val,
                                    heap,
                                    max_depth: max_depth - 1,
                                },
                            );
                        }
                        entries.finish()?;
                        f.write_str(")")
                    }
                    Err(_) => f.debug_tuple("Map").field(&handle).finish(),
                }
            }
            ValRepr::NativeFunction(func) => f.debug_tuple("NativeFunction").field(&func).finish(),
            ValRepr::BytecodeFunction(handle) => match heap.bytecode_functions.get(handle) {
                Ok(func) => f.debug_tuple("BytecodeFunction").field(func).finish(),
                Err(_) => f.debug_tuple("BytecodeFunction").field(&handle).finish(),
            },
            ValRepr::ClosureFunction(handle) => match heap.closure_functions.get(handle) {
                Ok(func) => f.debug_tuple("ClosureFunction").field(func).finish(),
                Err(_) => f.debug_tuple("ClosureFunction").field(&handle).finish(),
            },
            ValRepr::Custom(handle) => match heap.custom_vals.get(handle) {
                Ok(custom) => f.debug_tuple("Custom").field(custom).finish(),
                Err(_) => f.debug_tuple("Custom").field(&handle).finish(),
            },
        }
    }
}

fn fmt_symbol(
    f: &mut std::fmt::Formatter<'_>,
    sym: Symbol,
    symbols: Option<&SymbolTable>,
) -> std::fmt::Result {
    match sym.resolve(symbols) {
        ResolvedSymbol::Str(s) => f.write_str(s),
        ResolvedSymbol::Unresolved(id) => write!(f, "#<symbol#{id}>"),
    }
}

fn fmt_keyword(
    f: &mut std::fmt::Formatter<'_>,
    key: Symbol,
    symbols: Option<&SymbolTable>,
) -> std::fmt::Result {
    match key.resolve(symbols) {
        ResolvedSymbol::Str(k) => write!(f, "#:{k}"),
        ResolvedSymbol::Unresolved(id) => write!(f, "#<keyword#{id}>"),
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
    use crate::{
        ModuleSource, Vm, error::VmErrorKind, symbol, val::function::BytecodeFunctionBuilder,
    };

    use super::*;

    #[test]
    fn val_is_16_bytes_and_copy() {
        fn assert_copy<T: Copy>() {}
        assert_copy::<Val>();
        assert_copy::<Pair>();
        assert_eq!(std::mem::size_of::<Val>(), 16);
        assert_eq!(std::mem::size_of::<Option<Val>>(), 16);
    }

    #[test]
    fn false_bool_is_falsey() {
        assert!(Val::FALSE.is_falsey());
    }

    #[test]
    fn non_false_values_are_not_falsey() {
        let mut heap = Heap::default();
        let empty_str = heap.strings.insert(SmolStr::default()).unwrap();
        let pair = heap.alloc_pair(Val::FALSE, Val::NIL).unwrap();
        let empty_vec = heap.alloc_vec([]).unwrap();
        #[derive(Debug)]
        struct Token;
        impl custom::Custom for Token {
            const NAME: &'static str = "token";
        }
        let custom = heap.alloc_custom(Token).unwrap();
        assert!(!Val::TRUE.is_falsey());
        assert!(!Val::NIL.is_falsey());
        assert!(!Val::int(0).is_falsey());
        assert!(!Val::float(0.0).is_falsey());
        assert!(!Val::string(empty_str).is_falsey());
        assert!(!Val::symbol(symbol!("false")).is_falsey());
        assert!(!pair.is_falsey());
        assert!(!empty_vec.is_falsey());
        assert!(!custom.is_falsey());
    }

    #[test]
    fn primitives_display_as_lisp_literals() {
        let mut vm = Vm::new();
        let newline_str = vm.heap_mut().strings.insert(SmolStr::new("a\nb")).unwrap();
        assert_eq!(Val::NIL.formatted(vm.heap()).to_string(), "nil");
        assert_eq!(
            Val::UNDEFINED.formatted(vm.heap()).to_string(),
            "#<undefined>"
        );
        assert_eq!(Val::TRUE.formatted(vm.heap()).to_string(), "#true");
        assert_eq!(Val::FALSE.formatted(vm.heap()).to_string(), "#false");
        assert_eq!(Val::int(-42).formatted(vm.heap()).to_string(), "-42");
        assert_eq!(Val::float(3.5).formatted(vm.heap()).to_string(), "3.5");
        assert_eq!(
            Val::string(newline_str).formatted(vm.heap()).to_string(),
            r#""a\nb""#
        );
        assert_eq!(
            Val::symbol(symbol!("foo")).formatted(vm.heap()).to_string(),
            "foo"
        );
        let long_sym = vm
            .heap_mut()
            .symbols
            .intern("very-long-interned-symbol-name");
        assert_eq!(
            Val::symbol(long_sym).formatted(vm.heap()).to_string(),
            "very-long-interned-symbol-name"
        );
        assert_eq!(
            Val::keyword(symbol!("foo"))
                .formatted(vm.heap())
                .to_string(),
            "#:foo"
        );
        assert_eq!(
            Val::keyword(long_sym).formatted(vm.heap()).to_string(),
            "#:very-long-interned-symbol-name"
        );
    }

    #[test]
    fn unresolved_interned_keyword_formats_with_keyword_placeholder() {
        let mut other = Heap::default();
        let foreign_long = Val::keyword(other.symbols.intern("very-long-foreign-keyword"));
        let inline = Val::keyword(symbol!("foo"));
        let empty_heap = Heap::default();

        assert_eq!(
            foreign_long.formatted(&empty_heap).to_string(),
            "#<keyword#0>"
        );
        assert_eq!(
            format!("{:?}", foreign_long.formatted(&empty_heap)),
            "Keyword(#0)"
        );

        let err_without_heap = crate::VmError::from(VmErrorKind::NotCallable(foreign_long));
        assert_eq!(
            err_without_heap.to_string(),
            "value is not callable: #<keyword#0>"
        );
        let inline_err_without_heap = crate::VmError::from(VmErrorKind::NotCallable(inline));
        assert_eq!(
            inline_err_without_heap.to_string(),
            "value is not callable: #:foo"
        );
    }

    #[test]
    fn native_functions_display_with_optional_name() {
        let vm = Vm::new();
        fn noop(_: &mut Heap, _: &[Val]) -> Result<Val, VmErrorKind> {
            Ok(Val::NIL)
        }
        static NATIVE: NativeFunction = NativeFunction::new("", noop, "");
        assert_eq!(
            Val::native_function(&NATIVE)
                .formatted(vm.heap())
                .to_string(),
            "#<native-fn>"
        );
        static NAMED_NATIVE: NativeFunction = NativeFunction::new("add", noop, "");
        assert_eq!(
            Val::native_function(&NAMED_NATIVE)
                .formatted(vm.heap())
                .to_string(),
            "#<native-fn add>"
        );
    }

    #[test]
    fn bytecode_functions_display_with_optional_name() {
        let mut vm = Vm::new();
        let test_module = vm
            .heap
            .modules
            .get_or_create(&ModuleSource::internal(symbol!("test")))
            .0;
        let named_fn = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    name: Some(symbol!("add")),
                    ..BytecodeFunctionBuilder::new(test_module)
                }
                .build(),
            )
            .unwrap();
        assert_eq!(
            Val::bytecode_function(named_fn)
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
                    name: Some(long_name),
                    ..BytecodeFunctionBuilder::new(test_module)
                }
                .build(),
            )
            .unwrap();
        assert_eq!(
            Val::bytecode_function(long_named_fn)
                .formatted(vm.heap())
                .to_string(),
            "#<fn a-very-long-function-name>"
        );

        let anon_fn = vm
            .heap_mut()
            .bytecode_functions
            .insert(BytecodeFunctionBuilder::new(test_module).build())
            .unwrap();
        assert_eq!(
            Val::bytecode_function(anon_fn)
                .formatted(vm.heap())
                .to_string(),
            "#<fn>"
        );
    }

    #[test]
    fn closure_functions_display_with_optional_name() {
        let mut vm = Vm::new();
        let user_module = vm.heap.modules.user_module();
        let named_fn = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    name: Some(symbol!("add")),
                    ..BytecodeFunctionBuilder::new(user_module)
                }
                .build(),
            )
            .unwrap();
        let named_closure = Val::closure_function(
            vm.heap_mut()
                .closure_functions
                .insert(ClosureFunction {
                    bytecode: named_fn,
                    upvalues: Box::new([]),
                })
                .unwrap(),
        );
        assert_eq!(named_closure.formatted(vm.heap()).to_string(), "#<fn* add>");

        let anon_closure = vm
            .eval_str("((lambda (x) (lambda (y) (+ x y))) 1)")
            .unwrap();
        assert_eq!(anon_closure.formatted(vm.heap()).to_string(), "#<fn*>");
    }

    #[test]
    fn invalid_function_handles_display_without_panicking() {
        let mut vm = Vm::new();
        let test_module = vm
            .heap
            .modules
            .get_or_create(&ModuleSource::internal(symbol!("test")))
            .0;
        let named_fn = vm
            .heap_mut()
            .bytecode_functions
            .insert(
                BytecodeFunctionBuilder {
                    name: Some(symbol!("add")),
                    ..BytecodeFunctionBuilder::new(test_module)
                }
                .build(),
            )
            .unwrap();
        let named_closure = vm
            .eval_str("((lambda (x) (lambda (y) (+ x y))) 1)")
            .unwrap();

        let empty_heap = Heap::default();
        assert_eq!(
            Val::bytecode_function(named_fn)
                .formatted(&empty_heap)
                .to_string(),
            "#<fn#0>"
        );
        assert_eq!(named_closure.formatted(&empty_heap).to_string(), "#<fn*#0>");
    }

    #[test]
    fn proper_and_dotted_pairs_display_as_lisp_lists() {
        let mut vm = Vm::new();
        let empty = vm.heap_mut().alloc_list([]).unwrap();
        let one = vm.heap_mut().alloc_list([Val::int(1)]).unwrap();
        let three = vm
            .heap_mut()
            .alloc_list([Val::int(1), Val::int(2), Val::int(3)])
            .unwrap();
        let dotted = vm.heap_mut().alloc_pair(Val::int(1), Val::int(2)).unwrap();
        let tail = vm.heap_mut().alloc_pair(Val::int(2), Val::int(3)).unwrap();
        let dotted_chain = vm.heap_mut().alloc_pair(Val::int(1), tail).unwrap();
        let inner_list = vm
            .heap_mut()
            .alloc_list([Val::int(1), Val::int(2)])
            .unwrap();
        let inner_pair = vm.heap_mut().alloc_pair(Val::int(3), Val::int(4)).unwrap();
        let nested = vm.heap_mut().alloc_list([inner_list, inner_pair]).unwrap();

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
        let shared = vm.heap_mut().alloc_list([Val::int(1)]).unwrap();
        let list = vm.heap_mut().alloc_list([shared, shared]).unwrap();
        assert_eq!(list.formatted(vm.heap()).to_string(), "((1) (1))");
    }

    #[test]
    fn deeply_nested_pairs_truncate_with_ellipsis() {
        let mut vm = Vm::new();
        let mut deep = Val::int(1);
        for _ in 0..100 {
            deep = vm.heap_mut().alloc_pair(deep, Val::NIL).unwrap();
        }
        assert!(deep.formatted(vm.heap()).to_string().contains("(...)"));
    }

    #[test]
    fn cyclic_pairs_truncate_with_ellipsis() {
        let mut vm = Vm::new();
        let self_cdr = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::int(1), Val::NIL))
            .unwrap();
        vm.heap_mut().pairs.get_mut(self_cdr).unwrap().cdr = Val::pair(self_cdr);
        assert_eq!(
            Val::pair(self_cdr).formatted(vm.heap()).to_string(),
            "(1 . (...))"
        );

        let second = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::int(2), Val::NIL))
            .unwrap();
        let first = vm
            .heap_mut()
            .pairs
            .insert(Pair::new(Val::int(1), Val::pair(second)))
            .unwrap();
        vm.heap_mut().pairs.get_mut(second).unwrap().cdr = Val::pair(first);
        assert_eq!(
            Val::pair(first).formatted(vm.heap()).to_string(),
            "(1 2 . (...))"
        );
    }

    #[test]
    fn invalid_pair_handle_displays_without_panicking() {
        let mut other = Heap::default();
        let foreign = other.alloc_pair(Val::int(1), Val::NIL).unwrap();
        let vm = Vm::new();

        assert_eq!(foreign.formatted(vm.heap()).to_string(), "#<pair#0>");
    }

    #[test]
    fn vecs_display_with_vec_constructor() {
        let mut vm = Vm::new();
        let empty = vm.heap_mut().alloc_vec([]).unwrap();
        let inner = vm.heap_mut().alloc_vec([Val::int(3)]).unwrap();
        let mid = vm.heap_mut().alloc_vec([Val::int(2), inner]).unwrap();
        let nested = vm.heap_mut().alloc_vec([Val::int(1), mid]).unwrap();

        assert_eq!(empty.formatted(vm.heap()).to_string(), "(vec)");
        assert_eq!(
            nested.formatted(vm.heap()).to_string(),
            "(vec 1 (vec 2 (vec 3)))"
        );
    }

    #[test]
    fn nested_vecs_beyond_max_depth_truncate_with_ellipsis() {
        let mut vm = Vm::new();
        let mut deep = Val::int(1);
        for _ in 0..100 {
            deep = vm.heap_mut().alloc_vec([deep]).unwrap();
        }

        assert!(deep.formatted(vm.heap()).to_string().contains("(vec ...)"));
    }

    #[test]
    fn invalid_vec_handle_displays_without_panicking() {
        let mut other = Heap::default();
        let foreign = other.alloc_vec([Val::int(1)]).unwrap();
        let vm = Vm::new();

        assert_eq!(foreign.formatted(vm.heap()).to_string(), "#<vec#0>");
    }

    #[test]
    fn maps_display_and_debug_with_keyword_keys() {
        let mut vm = Vm::new();
        let empty = vm.heap_mut().alloc_map(Map::new()).unwrap();
        assert_eq!(empty.formatted(vm.heap()).to_string(), "(map)");
        assert_eq!(format!("{:?}", empty.formatted(vm.heap())), "Map({})");

        let long_key = vm.heap_mut().symbols.intern("long-map-key");
        let mut inner_map = Map::new();
        inner_map.set(long_key, Val::int(2));
        let inner = vm.heap_mut().alloc_map(inner_map).unwrap();

        let mut outer_map = Map::new();
        outer_map.set(symbol!("a"), inner);
        let outer = vm.heap_mut().alloc_map(outer_map).unwrap();

        assert_eq!(
            outer.formatted(vm.heap()).to_string(),
            "(map #:a (map #:long-map-key 2))"
        );
        assert_eq!(
            format!("{:?}", outer.formatted(vm.heap())),
            r#"Map({Keyword("a"): Map({Keyword("long-map-key"): Int(2)})})"#
        );

        let mut multi_map = Map::new();
        multi_map.set(symbol!("a"), Val::int(1));
        multi_map.set(symbol!("b"), Val::int(2));
        let multi = vm.heap_mut().alloc_map(multi_map).unwrap();
        let displayed = multi.formatted(vm.heap()).to_string();
        assert!(
            displayed == "(map #:a 1 #:b 2)" || displayed == "(map #:b 2 #:a 1)",
            "unexpected map display: {displayed}"
        );
    }

    #[test]
    fn nested_maps_beyond_max_depth_truncate_with_ellipsis() {
        let mut vm = Vm::new();
        let mut deep = Val::int(1);
        for _ in 0..100 {
            let mut map = Map::new();
            map.set(symbol!("k"), deep);
            deep = vm.heap_mut().alloc_map(map).unwrap();
        }

        assert!(deep.formatted(vm.heap()).to_string().contains("(map ...)"));
        assert!(format!("{:?}", deep.formatted(vm.heap())).contains("Map(...)"));
    }

    #[test]
    fn invalid_map_handle_displays_and_debugs_without_panicking() {
        let mut other = Heap::default();
        let mut map = Map::new();
        map.set(symbol!("a"), Val::int(1));
        let foreign_handle = other.maps.insert(map).unwrap();
        let foreign = Val::map(foreign_handle);
        let vm = Vm::new();

        assert_eq!(foreign.formatted(vm.heap()).to_string(), "#<map#0>");
        assert_eq!(
            format!("{:?}", foreign.formatted(vm.heap())),
            format!("Map({foreign_handle:?})")
        );
    }

    #[test]
    fn short_strings_do_not_allocate_in_slab_and_long_strings_do() {
        let mut heap = Heap::default();

        let empty = heap.alloc_string("").unwrap();
        assert_eq!(empty, Val::EMPTY_STRING);
        assert_eq!(empty.try_as_str(&heap), Ok(""));

        let s14 = "0123456789abcd";
        let s15 = "0123456789abcde";
        let utf8_15 = "héllo 🐙 123"; // 1 + 2 + 3 + 1 + 4 + 1 + 3 = 15 bytes
        let nul_15 = "a\0b\0c\0d\0e\0f\0g\0\0";
        assert_eq!(s14.len(), 14);
        assert_eq!(s15.len(), 15);
        assert_eq!(utf8_15.len(), 15);
        assert_eq!(nul_15.len(), 15);

        for s in ["hello", s14, s15, utf8_15, nul_15, "\0"] {
            let val = heap.alloc_string(s).unwrap();
            assert!(val.is_string());
            assert!(matches!(val.repr(), ValRepr::ShortString(_)));
            assert_eq!(val.try_as_str(&heap), Ok(s));
            assert_eq!(val.formatted(&heap).to_string(), format!("{s:?}"));
            assert_eq!(
                format!("{:?}", val.formatted(&heap)),
                format!("ShortString({s:?})")
            );
        }
        assert_eq!(heap.strings.slots_count(), 0);

        let s16 = "0123456789abcdef";
        assert_eq!(s16.len(), 16);
        let long = heap.alloc_string(s16).unwrap();
        assert!(long.is_string());
        assert!(matches!(long.repr(), ValRepr::String(_)));
        assert_eq!(long.try_as_str(&heap), Ok(s16));
        assert_eq!(
            format!("{:?}", long.formatted(&heap)),
            format!("String({s16:?})")
        );
        assert_eq!(heap.strings.slots_count(), 1);
    }

    #[test]
    fn empty_string_sentinel_is_truthy_and_formats_as_empty_quotes() {
        let heap = Heap::default();
        assert!(!Val::EMPTY_STRING.is_falsey());
        assert_eq!(Val::EMPTY_STRING.formatted(&heap).to_string(), r#""""#);
        assert_eq!(
            format!("{:?}", Val::EMPTY_STRING.formatted(&heap)),
            r#"ShortString("")"#
        );
    }

    #[test]
    fn custom_val_displays_using_stored_display_and_debug() {
        #[derive(Debug)]
        struct Widget;
        impl custom::Custom for Widget {
            const NAME: &'static str = "widget";
        }

        let mut heap = Heap::default();
        let handle = heap.custom_vals.insert(CustomVal::new(Widget)).unwrap();
        let val = Val::custom(handle);
        assert_eq!(val.formatted(&heap).to_string(), "#<custom widget>");
        assert_eq!(
            format!("{:?}", val.formatted(&heap)),
            "Custom(CustomVal(Widget))"
        );
    }

    #[test]
    fn invalid_custom_handle_displays_without_panicking() {
        #[derive(Debug)]
        struct Widget;
        impl custom::Custom for Widget {
            const NAME: &'static str = "widget";
        }

        let mut other = Heap::default();
        let foreign = Val::custom(other.custom_vals.insert(CustomVal::new(Widget)).unwrap());
        let empty_heap = Heap::default();
        assert_eq!(foreign.formatted(&empty_heap).to_string(), "#<custom#0>");
    }

    #[test]
    fn try_as_custom_returns_matching_type_and_errors_on_mismatch() {
        #[derive(Debug, PartialEq)]
        struct Foo(i32);
        impl custom::Custom for Foo {
            const NAME: &'static str = "foo";
        }

        #[derive(Debug, PartialEq)]
        struct Bar;
        impl custom::Custom for Bar {
            const NAME: &'static str = "bar";
        }

        let mut heap = Heap::default();
        let foo = heap.alloc_custom(Foo(42)).unwrap();

        assert_eq!(foo.try_as_custom::<Foo>(&heap), Ok(&Foo(42)));
        assert_eq!(
            foo.try_as_custom::<Bar>(&heap),
            Err(VmErrorKind::InvalidType {
                expected: "bar",
                actual: foo,
            })
        );
        assert_eq!(
            Val::int(1).try_as_custom::<Foo>(&heap),
            Err(VmErrorKind::InvalidType {
                expected: "foo",
                actual: Val::int(1),
            })
        );

        let empty_heap = Heap::default();
        assert_eq!(
            foo.try_as_custom::<Foo>(&empty_heap),
            Err(VmErrorKind::InvalidHandle)
        );
    }

    #[test]
    fn try_as_custom_mut_updates_matching_type_and_errors_on_mismatch() {
        #[derive(Debug, PartialEq)]
        struct Foo(i32);
        impl custom::Custom for Foo {
            const NAME: &'static str = "foo";
        }

        #[derive(Debug, PartialEq)]
        struct Bar;
        impl custom::Custom for Bar {
            const NAME: &'static str = "bar";
        }

        let mut heap = Heap::default();
        let foo = heap.alloc_custom(Foo(1)).unwrap();

        foo.try_as_custom_mut::<Foo>(&mut heap).unwrap().0 = 99;
        assert_eq!(foo.try_as_custom::<Foo>(&heap), Ok(&Foo(99)));
        assert_eq!(
            foo.try_as_custom_mut::<Bar>(&mut heap),
            Err(VmErrorKind::InvalidType {
                expected: "bar",
                actual: foo,
            })
        );
        assert_eq!(
            Val::int(1).try_as_custom_mut::<Foo>(&mut heap),
            Err(VmErrorKind::InvalidType {
                expected: "foo",
                actual: Val::int(1),
            })
        );

        let mut empty_heap = Heap::default();
        assert_eq!(
            foo.try_as_custom_mut::<Foo>(&mut empty_heap),
            Err(VmErrorKind::InvalidHandle)
        );
    }
}
