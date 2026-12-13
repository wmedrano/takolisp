use std::collections::HashMap;

use crate::val::Shared;

const MAX_INLINE_LEN: usize = 15;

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
    Inline8 = 8,
    Inline9 = 9,
    Inline10 = 10,
    Inline11 = 11,
    Inline12 = 12,
    Inline13 = 13,
    Inline14 = 14,
    Inline15 = 15,
    Interned = 16,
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
            8 => Some(Self::Inline8),
            9 => Some(Self::Inline9),
            10 => Some(Self::Inline10),
            11 => Some(Self::Inline11),
            12 => Some(Self::Inline12),
            13 => Some(Self::Inline13),
            14 => Some(Self::Inline14),
            15 => Some(Self::Inline15),
            _ => None,
        }
    }

    const fn inline_len(self) -> Option<usize> {
        match self {
            Self::Interned => None,
            tag => Some(tag as usize),
        }
    }
}

/// Compact, [`Copy`] symbol representation (16 bytes with a tag niche so
/// [`Val`](crate::val::Val) also remains 16 bytes).
///
/// Symbols up to 15 UTF-8 bytes are stored inline; longer symbols are interned
/// in a [`SymbolTable`] and stored as a `u32` ID.
#[derive(Clone, Copy, Eq)]
#[repr(C, align(8))]
pub struct Symbol {
    tag: SymbolTag,
    data: [u8; MAX_INLINE_LEN],
}

impl Symbol {
    #[inline]
    fn as_words(self) -> (u64, u64) {
        let lo = u64::from_ne_bytes([
            self.tag as u8,
            self.data[0],
            self.data[1],
            self.data[2],
            self.data[3],
            self.data[4],
            self.data[5],
            self.data[6],
        ]);
        let hi = u64::from_ne_bytes([
            self.data[7],
            self.data[8],
            self.data[9],
            self.data[10],
            self.data[11],
            self.data[12],
            self.data[13],
            self.data[14],
        ]);
        (lo, hi)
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
            None => panic!("inline symbol exceeds 15 bytes"),
        }
    }

    pub fn as_inline_str(&self) -> Option<&str> {
        let len = self.tag.inline_len()?;
        Some(std::str::from_utf8(&self.data[..len]).expect("inline symbol is valid UTF-8"))
    }

    fn from_interned_id(id: u32) -> Self {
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

    pub(crate) fn interned_id(self) -> Option<u32> {
        if self.tag == SymbolTag::Interned {
            Some(u32::from_ne_bytes([
                self.data[0],
                self.data[1],
                self.data[2],
                self.data[3],
            ]))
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
        if let Some(s) = self.as_inline_str() {
            return f.write_str(s);
        }
        let id = self
            .interned_id()
            .expect("non-inline symbol must be interned");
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
        self.as_words() == other.as_words()
    }
}

impl std::hash::Hash for Symbol {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match self.tag.inline_len() {
            Some(len) => state.write(&self.data[..len]),
            None => {
                state.write_u8(SymbolTag::Interned as u8);
                state.write(&self.data[..4]);
            }
        }
    }
}

impl std::fmt::Debug for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.as_inline_str() {
            Some(s) => write!(f, "Symbol({s:?})"),
            None => write!(
                f,
                "Symbol(#{})",
                self.interned_id()
                    .expect("non-inline symbol must be interned")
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
/// Short symbols (up to 15 UTF-8 bytes) are stored inline directly inside
/// [`Symbol`] without inserting into the table; longer symbols are deduplicated
/// and assigned a `u32` ID.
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
        if let Some(inline) = Symbol::try_inline(s) {
            return inline;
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
        if let Some(s) = sym.as_inline_str() {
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
    fn symbol_is_16_bytes_and_copy_with_niche() {
        fn assert_copy<T: Copy>() {}
        assert_copy::<Symbol>();
        assert_eq!(std::mem::size_of::<Symbol>(), 16);
        assert_eq!(std::mem::size_of::<Option<Symbol>>(), 16);
    }

    #[test]
    fn short_symbols_fit_inline_without_interning() {
        let mut table = SymbolTable::new();
        for name in ["", "x", "add-and-inc", "123456789012345", "🐙é"] {
            let sym = table.intern(name);
            assert_eq!(sym.as_inline_str(), Some(name));
            assert_eq!(table.resolve(&sym), Some(name));
            assert_eq!(sym, Symbol::new_inline(name));
        }
        assert_eq!(table.interned_count(), 0);
    }

    #[test]
    fn long_symbols_are_interned_and_deduplicated() {
        let mut table = SymbolTable::new();
        let a = "sixteen-byte-sym";
        assert_eq!(a.len(), 16);
        let b = "a-much-longer-lisp-identifier-name";

        let sym_a1 = table.intern(a);
        let sym_a2 = table.intern(a);
        let sym_b = table.intern(b);

        assert_eq!(sym_a1.as_inline_str(), None);
        assert_eq!(sym_a1, sym_a2);
        assert_ne!(sym_a1, sym_b);
        assert_eq!(table.interned_count(), 2);
        assert_eq!(table.resolve(&sym_a1), Some(a));
        assert_eq!(table.resolve(&sym_b), Some(b));
    }
}
