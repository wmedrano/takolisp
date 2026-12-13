use smol_str::SmolStr;

use crate::val::Shared;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Symbol(pub(crate) SmolStr);

impl Symbol {
    pub const fn new_inline(s: &'static str) -> Self {
        Self(SmolStr::new_static(s))
    }
}

impl From<&str> for Symbol {
    fn from(s: &str) -> Symbol {
        Symbol(s.into())
    }
}

impl From<&str> for Shared<Symbol> {
    fn from(s: &str) -> Self {
        Shared::new(Symbol::from(s))
    }
}

impl std::fmt::Display for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Interning table for [`Symbol`] values owned by a [`Vm`](crate::Vm).
#[derive(Clone, Debug, Default)]
pub struct SymbolTable;

impl SymbolTable {
    pub fn new() -> Self {
        Self
    }

    pub fn intern(&mut self, s: &str) -> Symbol {
        Symbol::from(s)
    }

    pub fn resolve<'a>(&'a self, sym: &'a Symbol) -> Option<&'a str> {
        Some(sym.0.as_str())
    }
}
