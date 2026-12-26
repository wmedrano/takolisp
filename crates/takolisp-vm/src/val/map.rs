use std::collections::HashMap;

use crate::{Symbol, Val};

#[derive(Clone, Debug, Default)]
pub struct Map {
    inner: HashMap<Symbol, Val>,
}

impl Map {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            inner: HashMap::with_capacity(capacity),
        }
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn contains_key(&self, key: Symbol) -> bool {
        self.inner.contains_key(&key)
    }

    pub fn set(&mut self, key: Symbol, val: Val) {
        self.inner.insert(key, val);
    }

    pub fn get(&self, key: Symbol) -> Option<Val> {
        self.inner.get(&key).copied()
    }

    pub fn remove(&mut self, key: Symbol) -> Option<Val> {
        self.inner.remove(&key)
    }

    pub fn clear(&mut self) {
        self.inner.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = (Symbol, Val)> {
        self.inner.iter().map(|(k, v)| (*k, *v))
    }
}
