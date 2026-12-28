use std::{collections::HashMap, sync::Arc};

/// Interning table for [`Symbol`] values owned by a [`Heap`](crate::Heap).
///
/// Short symbols (up to 7 UTF-8 bytes) are stored inline directly inside
/// [`Symbol`], preallocated common names use static IDs without allocating,
/// and all other longer symbols are deduplicated and assigned a `u32` ID.
#[derive(Clone, Debug, Default)]
pub struct SymbolTable {
    strings: Vec<Arc<str>>,
    ids: HashMap<Arc<str>, u32>,
}

impl SymbolTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, s: &str) -> Option<Symbol> {
        if let Some(sym) = Symbol::try_inline(s) {
            return Some(sym);
        }
        self.ids
            .get(s)
            .map(|&id| Symbol::from_id(SymbolTag::Interned, id))
    }

    pub fn intern(&mut self, s: &str) -> Symbol {
        if let Some(sym) = Symbol::try_inline(s) {
            return sym;
        }
        if let Some(&id) = self.ids.get(s) {
            return Symbol::from_id(SymbolTag::Interned, id);
        }
        let id = u32::try_from(self.strings.len()).expect("symbol table overflow");
        let shared: Arc<str> = Arc::from(s);
        self.strings.push(shared.clone());
        self.ids.insert(shared, id);
        Symbol::from_id(SymbolTag::Interned, id)
    }

    pub fn resolve<'a>(&'a self, sym: &'a Symbol) -> Option<&'a str> {
        match sym.resolve(Some(self)) {
            ResolvedSymbol::Str(s) => Some(s),
            ResolvedSymbol::Unresolved(_) => None,
        }
    }
}

/// Compact, 8-byte [`Copy`] symbol representation.
///
/// - Symbols up to 7 UTF-8 bytes are stored inline.
/// - Common names (such as `"undefined"`) are referenced by a hardcoded ID.
/// - All other longer symbols are deduplicated in [`SymbolTable`] and stored
///   as an interned ID.
#[derive(Clone, Copy, Eq)]
#[repr(C, align(8))]
pub struct Symbol {
    tag: SymbolTag,
    data: [u8; MAX_INLINE_LEN],
}

/// Constructs a [`Symbol`] from a `&str`.
///
/// - `symbol!(s)` constructs an inline (`<= 7` UTF-8 bytes) or preallocated
///   static symbol without a [`SymbolTable`], panicking if `s` requires
///   interning. Works in both `const` and runtime contexts.
/// - `symbol!(table, s)` interns `s` in the given [`SymbolTable`].
#[macro_export]
macro_rules! symbol {
    ($s:expr) => {
        $crate::val::Symbol::try_inline($s)
            .expect("symbol is neither inline (<= 7 bytes) nor preallocated")
    };
    ($table:expr, $s:expr) => {
        $table.intern($s)
    };
}

impl Symbol {
    // Special form keywords
    pub const AND: Symbol = symbol!("and");
    pub const AS: Symbol = symbol!("as");
    pub const BEGIN: Symbol = symbol!("begin");
    pub const DEFINE: Symbol = symbol!("define");
    pub const IF: Symbol = symbol!("if");
    pub const IMPORT: Symbol = symbol!("import");
    pub const LAMBDA: Symbol = symbol!("lambda");
    pub const LET: Symbol = symbol!("let");
    pub const OR: Symbol = symbol!("or");
    pub const QUOTE: Symbol = symbol!("quote");
    pub const SET: Symbol = symbol!("set!");
    pub const WHEN: Symbol = symbol!("when");
    pub const WHILE: Symbol = symbol!("while");

    // Type names returned by `type-of`
    pub const NIL: Symbol = symbol!("nil");
    pub const UNDEFINED: Symbol = symbol!("undefined");
    pub const BOOL: Symbol = symbol!("bool");
    pub const INT: Symbol = symbol!("int");
    pub const FLOAT: Symbol = symbol!("float");
    pub const STRING: Symbol = symbol!("string");
    pub const SYMBOL: Symbol = symbol!("symbol");
    pub const KEYWORD: Symbol = symbol!("keyword");
    pub const PAIR: Symbol = symbol!("pair");
    pub const MAP: Symbol = symbol!("map");
    pub const VEC: Symbol = symbol!("vec");
    pub const FN: Symbol = symbol!("fn");

    // Built-in module names
    pub(crate) const FS: Symbol = symbol!("fs");
    pub(crate) const GLOBAL: Symbol = symbol!("global");
    pub(crate) const META: Symbol = symbol!("meta");
    pub(crate) const STR: Symbol = symbol!("str");
    pub(crate) const USER: Symbol = symbol!("user");
}

impl Symbol {
    /// Attempts to construct a [`Symbol`] without heap allocation or a
    /// [`SymbolTable`].
    ///
    /// Succeeds for both short strings (up to 7 UTF-8 bytes, stored inline) and
    /// preallocated static symbol names (such as `"undefined"` and longer
    /// builtin names). Returns `None` if the string must be interned via
    /// [`SymbolTable::intern`].
    pub const fn try_inline(s: &str) -> Option<Self> {
        let bytes = s.as_bytes();
        if let Some(tag) = SymbolTag::from_inline_len(bytes.len()) {
            let mut data = [0u8; MAX_INLINE_LEN];
            let mut i = 0;
            while i < bytes.len() {
                data[i] = bytes[i];
                i += 1;
            }
            return Some(Self { tag, data });
        }

        let mut i = 0;
        while i < STATIC_SYMBOLS.len() {
            if bytes_eq(bytes, STATIC_SYMBOLS[i].as_bytes()) {
                return Some(Self::from_id(SymbolTag::Static, i as u32));
            }
            i += 1;
        }
        None
    }

    /// Returns `true` if this symbol is dynamically interned in a
    /// [`SymbolTable`] (i.e. required a heap allocation), or `false` if it is
    /// stored inline or in static storage.
    pub const fn is_interned(self) -> bool {
        matches!(self.tag, SymbolTag::Interned)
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
        self.as_u64().hash(state);
    }
}

impl std::fmt::Display for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.resolve(None) {
            ResolvedSymbol::Str(s) => f.write_str(s),
            ResolvedSymbol::Unresolved(id) => write!(f, "#<symbol#{id}>"),
        }
    }
}

impl std::fmt::Debug for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.resolve(None) {
            ResolvedSymbol::Str(s) => write!(f, "Symbol({s:?})"),
            ResolvedSymbol::Unresolved(id) => write!(f, "Symbol(#{id})"),
        }
    }
}

// --- Internal representation & helpers ---

pub(super) enum ResolvedSymbol<'a> {
    Str(&'a str),
    Unresolved(u32),
}

const MAX_INLINE_LEN: usize = 7;

const STATIC_SYMBOLS: &[&str] = &[
    "bindings",
    "contains?",
    "docstring",
    "keyword?",
    "set-car!",
    "set-cdr!",
    "undefined",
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
}

impl Symbol {
    const fn from_id(tag: SymbolTag, id: u32) -> Self {
        let mut data = [0u8; MAX_INLINE_LEN];
        let bytes = id.to_ne_bytes();
        data[0] = bytes[0];
        data[1] = bytes[1];
        data[2] = bytes[2];
        data[3] = bytes[3];
        Self { tag, data }
    }

    pub(super) fn resolve<'a>(&'a self, table: Option<&'a SymbolTable>) -> ResolvedSymbol<'a> {
        match self.tag {
            SymbolTag::Static => match STATIC_SYMBOLS.get(self.id_bytes() as usize) {
                Some(&s) => ResolvedSymbol::Str(s),
                None => ResolvedSymbol::Unresolved(self.id_bytes()),
            },
            SymbolTag::Interned => {
                let id = self.id_bytes();
                match table.and_then(|t| t.strings.get(id as usize)) {
                    Some(s) => ResolvedSymbol::Str(s),
                    None => ResolvedSymbol::Unresolved(id),
                }
            }
            inline_tag => {
                let len = inline_tag as usize;
                match self
                    .data
                    .get(..len)
                    .and_then(|bytes| std::str::from_utf8(bytes).ok())
                {
                    Some(s) => ResolvedSymbol::Str(s),
                    None => ResolvedSymbol::Unresolved(self.id_bytes()),
                }
            }
        }
    }

    #[inline]
    const fn id_bytes(self) -> u32 {
        u32::from_ne_bytes([self.data[0], self.data[1], self.data[2], self.data[3]])
    }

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
}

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
        let empty = SymbolTable::new();
        for name in ["", "x", "global", "1234567", "🐙é"] {
            let sym = table.intern(name);
            assert!(!sym.is_interned());
            assert_eq!(Symbol::try_inline(name), Some(sym));
            assert_eq!(table.resolve(&sym), Some(name));
            assert_eq!(empty.resolve(&sym), Some(name));
            assert_eq!(sym.to_string(), name);
        }
    }

    #[test]
    fn preallocated_static_symbols_do_not_intern() {
        let mut table = SymbolTable::new();
        let empty = SymbolTable::new();
        for name in [
            "bindings",
            "contains?",
            "docstring",
            "set-car!",
            "set-cdr!",
            "undefined",
        ] {
            let sym = table.intern(name);
            assert!(!sym.is_interned());
            assert_eq!(Symbol::try_inline(name), Some(sym));
            assert_eq!(table.resolve(&sym), Some(name));
            assert_eq!(empty.resolve(&sym), Some(name));
            assert_eq!(sym.to_string(), name);
        }
    }

    #[test]
    fn long_symbols_do_not_fit_inline() {
        let a = "eight-by";
        assert_eq!(a.len(), 8);
        let b = "a-much-longer-lisp-identifier-name";

        assert_eq!(Symbol::try_inline(a), None);
        assert_eq!(Symbol::try_inline(b), None);
    }

    #[test]
    fn long_symbols_are_interned_and_deduplicated() {
        let mut table = SymbolTable::new();
        let a = "eight-by";
        let b = "a-much-longer-lisp-identifier-name";

        let sym_a1 = table.intern(a);
        let sym_a2 = table.intern(a);
        let sym_b = table.intern(b);

        assert!(sym_a1.is_interned());
        assert!(sym_b.is_interned());
        assert_eq!(sym_a1, sym_a2);
        assert_ne!(sym_a1, sym_b);
        assert_eq!(table.resolve(&sym_a1), Some(a));
        assert_eq!(table.resolve(&sym_b), Some(b));
    }

    #[test]
    fn interned_symbol_resolves_only_in_owning_table() {
        let mut table = SymbolTable::new();
        let empty = SymbolTable::new();
        let sym = table.intern("eight-by");

        assert_eq!(table.resolve(&sym), Some("eight-by"));
        assert_eq!(empty.resolve(&sym), None);
    }

    #[test]
    fn interned_symbol_displays_placeholder_id() {
        let mut table = SymbolTable::new();
        let sym_a = table.intern("eight-by");
        let sym_b = table.intern("a-much-longer-lisp-identifier-name");

        assert_eq!(sym_a.to_string(), "#<symbol#0>");
        assert_eq!(sym_b.to_string(), "#<symbol#1>");
    }

    #[test]
    #[should_panic(expected = "symbol is neither inline (<= 7 bytes) nor preallocated")]
    fn symbol_macro_panics_for_unpreallocated_long_symbol() {
        let _ = symbol!("eight-by");
    }
}
