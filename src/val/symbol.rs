use std::collections::HashMap;

use crate::val::Shared;

const MAX_INLINE_LEN: usize = 7;

const STATIC_SYMBOLS: &[&str] = &[
    "undefined",
    "set-car!",
    "set-cdr!",
    "str-slice",
    "str-split",
    "str-contains?",
    "str-trim",
    "vec-push!",
    "vec-pop!",
    "vec-set!",
    "vec-clear!",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
enum SymbolTag {
    Inline0 = 0,
    Inline1 = 1,
    Inline2 = 2,
    Inline3 = 3,
    Inline4 = 4,
    Inline5 = 5,
    Inline6 = 6,
    Inline7 = 7,
    Static = 8,
    Interned = 9,
}

impl SymbolTag {
    const fn from_inline_len(len: usize) -> Option<Self> {
        match len {
            0 => Some(Self::Inline0),
            1 => Some(Self::Inline1),
            2 => Some(Self::Inline2),
            3 => Some(Self::Inline3),
            4 => Some(Self::Inline4),
            5 => Some(Self::Inline5),
            6 => Some(Self::Inline6),
            7 => Some(Self::Inline7),
            _ => None,
        }
    }

    const fn inline_len(self) -> Option<usize> {
        match self {
            Self::Static | Self::Interned => None,
            tag => Some(tag as usize),
        }
    }
}

/// Compact, 8-byte [`Copy`] symbol representation.
///
/// - Symbols up to 7 UTF-8 bytes are stored inline.
/// - Preallocated common names (such as `"undefined"` and longer builtin names)
///   are referenced by a static `u32` ID with zero heap allocation.
/// - All other longer symbols are deduplicated in [`SymbolTable`] and stored
///   as an interned `u32` ID.
#[derive(Clone, Copy, Eq)]
#[repr(C, align(8))]
pub struct Symbol {
    tag: SymbolTag,
    data: [u8; MAX_INLINE_LEN],
}

impl Symbol {
    // Special form keywords
    pub const DEFINE: Symbol = Symbol::new_inline("define");
    pub const IF: Symbol = Symbol::new_inline("if");
    pub const LAMBDA: Symbol = Symbol::new_inline("lambda");
    pub const LET: Symbol = Symbol::new_inline("let");
    pub const IMPORT: Symbol = Symbol::new_inline("import");
    pub const AS: Symbol = Symbol::new_inline("as");
    pub const BEGIN: Symbol = Symbol::new_inline("begin");
    pub const AND: Symbol = Symbol::new_inline("and");
    pub const OR: Symbol = Symbol::new_inline("or");

    // Built-in module names
    pub const GLOBAL: Symbol = Symbol::new_inline("global");
    pub const USER: Symbol = Symbol::new_inline("user");

    // Type names returned by `type-of`
    pub const NIL: Symbol = Symbol::new_inline("nil");
    pub const UNDEFINED: Symbol = Symbol::new_static("undefined");
    pub const BOOL: Symbol = Symbol::new_inline("bool");
    pub const INT: Symbol = Symbol::new_inline("int");
    pub const FLOAT: Symbol = Symbol::new_inline("float");
    pub const STRING: Symbol = Symbol::new_inline("string");
    pub const SYMBOL: Symbol = Symbol::new_inline("symbol");
    pub const PAIR: Symbol = Symbol::new_inline("pair");
    pub const VEC: Symbol = Symbol::new_inline("vec");
    pub const FN: Symbol = Symbol::new_inline("fn");

    #[inline]
    fn as_u64(self) -> u64 {
        u64::from_ne_bytes([
            self.tag as u8,
            self.data[0],
            self.data[1],
            self.data[2],
            self.data[3],
            self.data[4],
            self.data[5],
            self.data[6],
        ])
    }

    pub const fn try_inline(s: &str) -> Option<Self> {
        let bytes = s.as_bytes();
        let Some(tag) = SymbolTag::from_inline_len(bytes.len()) else {
            return None;
        };
        let mut data = [0u8; MAX_INLINE_LEN];
        let mut i = 0;
        while i < bytes.len() {
            data[i] = bytes[i];
            i += 1;
        }
        Some(Self { tag, data })
    }

    pub const fn new_inline(s: &str) -> Self {
        match Self::try_inline(s) {
            Some(sym) => sym,
            None => panic!("inline symbol exceeds 7 bytes"),
        }
    }

    pub const fn try_static(s: &str) -> Option<Self> {
        const fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
            if a.len() != b.len() {
                return false;
            }
            let mut i = 0;
            while i < a.len() {
                if a[i] != b[i] {
                    return false;
                }
                i += 1;
            }
            true
        }

        if let Some(inline) = Self::try_inline(s) {
            return Some(inline);
        }
        let mut i = 0;
        while i < STATIC_SYMBOLS.len() {
            if bytes_eq(s.as_bytes(), STATIC_SYMBOLS[i].as_bytes()) {
                return Some(Self::from_static_id(i as u32));
            }
            i += 1;
        }
        None
    }

    pub const fn new_static(s: &str) -> Self {
        match Self::try_static(s) {
            Some(sym) => sym,
            None => panic!("symbol is neither inline (<= 7 bytes) nor preallocated"),
        }
    }

    pub fn as_inline_str(&self) -> Option<&str> {
        let len = self.tag.inline_len()?;
        Some(std::str::from_utf8(&self.data[..len]).expect("inline symbol is valid UTF-8"))
    }

    pub fn as_static_str(&self) -> Option<&str> {
        if let Some(s) = self.as_inline_str() {
            return Some(s);
        }
        if self.tag == SymbolTag::Static {
            let id = self.id_bytes();
            return STATIC_SYMBOLS.get(id as usize).copied();
        }
        None
    }

    const fn from_static_id(id: u32) -> Self {
        let mut data = [0u8; MAX_INLINE_LEN];
        let bytes = id.to_ne_bytes();
        data[0] = bytes[0];
        data[1] = bytes[1];
        data[2] = bytes[2];
        data[3] = bytes[3];
        Self {
            tag: SymbolTag::Static,
            data,
        }
    }

    const fn from_interned_id(id: u32) -> Self {
        let mut data = [0u8; MAX_INLINE_LEN];
        let bytes = id.to_ne_bytes();
        data[0] = bytes[0];
        data[1] = bytes[1];
        data[2] = bytes[2];
        data[3] = bytes[3];
        Self {
            tag: SymbolTag::Interned,
            data,
        }
    }

    #[inline]
    const fn id_bytes(self) -> u32 {
        u32::from_ne_bytes([self.data[0], self.data[1], self.data[2], self.data[3]])
    }

    pub(crate) const fn interned_id(self) -> Option<u32> {
        if matches!(self.tag, SymbolTag::Interned) {
            Some(self.id_bytes())
        } else {
            None
        }
    }

    pub fn formatted<'a>(self, vm: &'a crate::Vm) -> FormattedSymbol<'a> {
        FormattedSymbol { sym: self, vm }
    }

    pub(crate) fn fmt_with(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        symbols: Option<&SymbolTable>,
    ) -> std::fmt::Result {
        if let Some(s) = self.as_static_str() {
            return f.write_str(s);
        }
        let id = self
            .interned_id()
            .expect("non-static symbol must be interned");
        if let Some(s) = symbols.and_then(|table| table.resolve(self)) {
            f.write_str(s)
        } else {
            write!(f, "#<symbol#{id}>")
        }
    }
}

impl PartialEq for Symbol {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_u64() == other.as_u64()
    }
}

impl std::hash::Hash for Symbol {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match self.tag.inline_len() {
            Some(len) => state.write(&self.data[..len]),
            None => state.write(&[
                self.tag as u8,
                self.data[0],
                self.data[1],
                self.data[2],
                self.data[3],
            ]),
        }
    }
}

impl std::fmt::Debug for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.as_static_str() {
            Some(s) => write!(f, "Symbol({s:?})"),
            None => write!(
                f,
                "Symbol(#{})",
                self.interned_id()
                    .expect("non-static symbol must be interned")
            ),
        }
    }
}

/// Formats a [`Symbol`] using context from a [`Vm`](crate::Vm).
#[derive(Clone, Copy)]
pub struct FormattedSymbol<'a> {
    sym: Symbol,
    vm: &'a crate::Vm,
}

impl std::fmt::Display for FormattedSymbol<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.sym.fmt_with(f, Some(self.vm.symbols()))
    }
}

impl std::fmt::Debug for FormattedSymbol<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.vm.symbols().resolve(&self.sym) {
            Some(s) => write!(f, "Symbol({s:?})"),
            None => std::fmt::Debug::fmt(&self.sym, f),
        }
    }
}

/// Interning table for [`Symbol`] values owned by a [`Vm`](crate::Vm).
///
/// Short symbols (up to 7 UTF-8 bytes) are stored inline directly inside
/// [`Symbol`], preallocated common names use static IDs without allocating,
/// and all other longer symbols are deduplicated and assigned a `u32` ID.
#[derive(Clone, Debug, Default)]
pub struct SymbolTable {
    strings: Vec<Shared<str>>,
    ids: HashMap<Shared<str>, u32>,
}

impl SymbolTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn intern(&mut self, s: &str) -> Symbol {
        if let Some(sym) = Symbol::try_static(s) {
            return sym;
        }
        if let Some(&id) = self.ids.get(s) {
            return Symbol::from_interned_id(id);
        }
        let id = u32::try_from(self.strings.len()).expect("symbol table overflow");
        let shared: Shared<str> = Shared::from(s);
        self.strings.push(shared.clone());
        self.ids.insert(shared, id);
        Symbol::from_interned_id(id)
    }

    pub fn resolve<'a>(&'a self, sym: &'a Symbol) -> Option<&'a str> {
        if let Some(s) = sym.as_static_str() {
            return Some(s);
        }
        let id = sym.interned_id()?;
        self.strings.get(id as usize).map(AsRef::as_ref)
    }

    pub fn interned_count(&self) -> usize {
        self.strings.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbol_is_8_bytes_and_copy_with_niche() {
        fn assert_copy<T: Copy>() {}
        assert_copy::<Symbol>();
        assert_eq!(std::mem::size_of::<Symbol>(), 8);
        assert_eq!(std::mem::size_of::<Option<Symbol>>(), 8);
    }

    #[test]
    fn short_symbols_fit_inline_without_interning() {
        let mut table = SymbolTable::new();
        for name in ["", "x", "global", "1234567", "🐙é"] {
            let sym = table.intern(name);
            assert_eq!(sym.as_inline_str(), Some(name));
            assert_eq!(sym.as_static_str(), Some(name));
            assert_eq!(table.resolve(&sym), Some(name));
            assert_eq!(sym, Symbol::new_inline(name));
        }
        assert_eq!(table.interned_count(), 0);
    }

    #[test]
    fn preallocated_static_symbols_do_not_intern() {
        let mut table = SymbolTable::new();
        for &name in STATIC_SYMBOLS {
            assert!(name.len() > MAX_INLINE_LEN);
            let sym = table.intern(name);
            assert_eq!(sym.as_inline_str(), None);
            assert_eq!(sym.as_static_str(), Some(name));
            assert_eq!(table.resolve(&sym), Some(name));
            assert_eq!(sym, Symbol::new_static(name));
        }
        assert_eq!(table.interned_count(), 0);
    }

    #[test]
    fn long_symbols_are_interned_and_deduplicated() {
        let mut table = SymbolTable::new();
        let a = "eight-by";
        assert_eq!(a.len(), 8);
        let b = "a-much-longer-lisp-identifier-name";

        let sym_a1 = table.intern(a);
        let sym_a2 = table.intern(a);
        let sym_b = table.intern(b);

        assert_eq!(sym_a1.as_inline_str(), None);
        assert_eq!(sym_a1.as_static_str(), None);
        assert_eq!(sym_a1, sym_a2);
        assert_ne!(sym_a1, sym_b);
        assert_eq!(table.interned_count(), 2);
        assert_eq!(table.resolve(&sym_a1), Some(a));
        assert_eq!(table.resolve(&sym_b), Some(b));
    }

    #[test]
    fn fresh_vm_has_no_dynamically_interned_symbols() {
        let vm = crate::Vm::new();
        assert_eq!(vm.symbols().interned_count(), 0);
    }
}
