use std::{
    collections::HashMap,
    path::{Component, PathBuf},
};

use crate::{
    Handle, Slab,
    val::{Symbol, SymbolTable, Val, function::NativeFunction},
};

// TODO: Refactor `ModuleSource` to avoid exposing raw normalized filesystem paths
// (for example, to runtime introspection APIs such as `meta.modules`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ModuleSource {
    Internal(Symbol),
    File(PathBuf),
}

impl ModuleSource {
    pub(crate) fn fmt_with(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        symbols: Option<&SymbolTable>,
    ) -> std::fmt::Result {
        match self {
            Self::Internal(name) => match symbols.and_then(|table| table.resolve(name)) {
                Some(s) => f.write_str(s),
                None => std::fmt::Display::fmt(name, f),
            },
            Self::File(path) => write!(f, "{}", path.display()),
        }
    }
}

impl std::fmt::Display for ModuleSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_with(f, None)
    }
}

impl ModuleSource {
    pub const FS: Self = Self::Internal(Symbol::FS);
    pub const GLOBAL: Self = Self::Internal(Symbol::GLOBAL);
    pub const MAP: Self = Self::Internal(Symbol::MAP);
    pub const META: Self = Self::Internal(Symbol::META);
    pub const STR: Self = Self::Internal(Symbol::STR);
    pub const USER: Self = Self::Internal(Symbol::USER);
    pub const VEC: Self = Self::Internal(Symbol::VEC);

    pub fn internal(name: impl Into<Symbol>) -> Self {
        Self::Internal(name.into())
    }

    pub fn file(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut normalized = Vec::new();
        for component in path.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => match normalized.last() {
                    Some(Component::Normal(_)) => {
                        normalized.pop();
                    }
                    Some(Component::RootDir | Component::Prefix(_)) => {}
                    Some(Component::ParentDir) | None => normalized.push(component),
                    Some(Component::CurDir) => unreachable!(),
                },
                Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                    normalized.push(component);
                }
            }
        }
        let normalized_path = if normalized.is_empty() && !path.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            normalized.iter().collect()
        };
        Self::File(normalized_path)
    }
}

/// The loading state of a module.
///
/// This is typically `LoadState::Ready` once the module has successfully been loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadState {
    /// The module has failed to load.
    Unloaded,
    /// The module is in the process of being loaded.
    Loading,
    /// The module has been fully loaded.
    Ready,
}

/// Holds the location of a variable within a module.
///
/// Referencing a variable by `ModuleSlot` is typically faster than by `Symbol`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModuleSlot(usize);

impl ModuleSlot {
    /// Create a new `ModuleSlot` from an index.
    pub const fn new(index: usize) -> Self {
        Self(index)
    }

    /// The index the module slot references.
    pub const fn index(self) -> usize {
        self.0
    }
}

/// A container for values.
///
/// Essentially a map from [`Symbol`] to [`Val`].
#[derive(Clone, Debug)]
pub struct Module {
    source: ModuleSource,
    load_state: LoadState,
    symbols: HashMap<Symbol, ModuleSlot>,
    slots: Vec<Option<Val>>,
    imports: HashMap<Symbol, ModuleSource>,
    frozen: bool,
}

impl Module {
    /// Create a new module with the given [`ModuleSource`].
    pub fn new(source: ModuleSource) -> Self {
        let load_state = match source {
            ModuleSource::Internal(_) => LoadState::Ready,
            ModuleSource::File(_) => LoadState::Unloaded,
        };
        Self {
            source,
            load_state,
            symbols: HashMap::new(),
            slots: Vec::new(),
            imports: HashMap::new(),
            frozen: false,
        }
    }

    /// Insert the given values into this module and return it.
    pub fn with_values(mut self, values: impl IntoIterator<Item = (Symbol, Val)>) -> Self {
        for (sym, val) in values {
            self.insert(sym, val);
        }
        self
    }

    /// Insert the given native functions into this module, interning their names in `symbols`,
    /// and return it.
    pub fn with_functions(
        mut self,
        symbols: &mut SymbolTable,
        functions: impl IntoIterator<Item = &'static NativeFunction>,
    ) -> Self {
        for func in functions {
            self.insert(symbols.intern(func.name()), Val::native_function(func));
        }
        self
    }

    /// Set the value of `frozen` and return it.
    ///
    /// Frozen modules allow the compiler to inline lookups for faster performance. Only valid if
    /// values are never redefined.
    pub fn with_frozen(self, frozen: bool) -> Self {
        Module { frozen, ..self }
    }

    /// The source for the module.
    pub fn source(&self) -> &ModuleSource {
        &self.source
    }

    /// The load state for the module.
    ///
    /// Modules should generally not be used until they are in [`LoadState::Ready`].
    pub fn load_state(&self) -> LoadState {
        self.load_state
    }

    /// True if the module is ready to use.
    pub fn is_ready(&self) -> bool {
        self.load_state == LoadState::Ready
    }

    pub(crate) fn set_load_state(&mut self, load_state: LoadState) {
        self.load_state = load_state;
    }

    /// True if the module is frozen.
    pub(crate) fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// Declare and reserve a slot for `symbol`.
    ///
    /// Returns the associated `ModuleSlot`.
    pub fn declare(&mut self, symbol: Symbol) -> ModuleSlot {
        *self.symbols.entry(symbol).or_insert_with(|| {
            let slot = ModuleSlot(self.slots.len());
            self.slots.push(None);
            slot
        })
    }

    /// Returns true if there is a `ModuleSlot` assigned to `symbol`.
    pub fn is_declared(&self, symbol: Symbol) -> bool {
        self.symbols.contains_key(&symbol)
    }

    /// Get the `ModuleSlot` for `symbol` if it exists or [`None`] otherwise.
    ///
    /// If you would like to reserve the slot, use [`Module::declare`] instead.
    pub fn slot(&self, symbol: Symbol) -> Option<ModuleSlot> {
        self.symbols.get(&symbol).copied()
    }

    pub fn symbol_for_slot(&self, slot: ModuleSlot) -> Option<Symbol> {
        self.symbols
            .iter()
            .find_map(|(&sym, &s)| (s == slot).then_some(sym))
    }

    pub fn get(&self, symbol: Symbol) -> Option<Val> {
        let slot = *self.symbols.get(&symbol)?;
        self.slots[slot.0]
    }

    pub fn get_mut(&mut self, symbol: Symbol) -> Option<&mut Val> {
        let slot = *self.symbols.get(&symbol)?;
        self.slots[slot.0].as_mut()
    }

    pub fn get_slot(&self, slot: ModuleSlot) -> Option<Val> {
        self.slots.get(slot.0).copied().flatten()
    }

    pub fn get_slot_mut(&mut self, slot: ModuleSlot) -> Option<&mut Val> {
        self.slots.get_mut(slot.0)?.as_mut()
    }

    pub fn define_slot(&mut self, slot: ModuleSlot, val: Val) -> bool {
        let Some(dst) = self.slots.get_mut(slot.0) else {
            return false;
        };
        *dst = Some(val);
        true
    }

    pub fn insert(&mut self, symbol: Symbol, val: Val) -> Option<Val> {
        let slot = self.declare(symbol);
        self.slots[slot.0].replace(val)
    }

    pub fn imports(&self) -> &HashMap<Symbol, ModuleSource> {
        &self.imports
    }

    pub fn get_import(&self, symbol: Symbol) -> Option<&ModuleSource> {
        self.imports.get(&symbol)
    }

    pub fn import(&mut self, symbol: Symbol, module: ModuleSource) -> Option<ModuleSource> {
        self.imports.insert(symbol, module)
    }

    pub fn bindings(&self) -> impl Iterator<Item = (Symbol, Val)> {
        self.symbols
            .iter()
            .filter_map(|(&sym, &slot)| self.slots[slot.0].map(|val| (sym, val)))
    }

    pub fn values(&self) -> impl Iterator<Item = Val> {
        self.slots.iter().copied().flatten()
    }
}

#[derive(Clone, Debug)]
pub struct ModuleRegistry {
    source_to_handle: HashMap<ModuleSource, Handle<Module>>,
    modules: Slab<Module>,
    global_module: Handle<Module>,
    user_module: Handle<Module>,
}

impl Default for ModuleRegistry {
    fn default() -> Self {
        let mut source_to_handle = HashMap::new();
        let mut modules = Slab::default();
        let global_module = modules.insert(Module::new(ModuleSource::GLOBAL)).unwrap();
        source_to_handle.insert(ModuleSource::GLOBAL, global_module);
        let user_module = modules.insert(Module::new(ModuleSource::USER)).unwrap();
        source_to_handle.insert(ModuleSource::USER, user_module);
        Self {
            source_to_handle,
            modules,
            global_module,
            user_module,
        }
    }
}

impl ModuleRegistry {
    pub fn global_module(&self) -> Handle<Module> {
        self.global_module
    }

    pub fn user_module(&self) -> Handle<Module> {
        self.user_module
    }

    pub fn source_to_id(&self, source: &ModuleSource) -> Option<Handle<Module>> {
        self.source_to_handle.get(source).copied()
    }

    pub fn get(&self, handle: Handle<Module>) -> Option<&Module> {
        self.modules.get(handle).ok()
    }

    pub fn get_by_source(&self, source: &ModuleSource) -> Option<&Module> {
        let handle = self.source_to_id(source)?;
        self.get(handle)
    }

    pub fn get_mut(&mut self, handle: Handle<Module>) -> Option<&mut Module> {
        self.modules.get_mut(handle).ok()
    }

    pub fn get_or_create(&mut self, source: &ModuleSource) -> (Handle<Module>, &mut Module) {
        let handle = match self.source_to_handle.get(source) {
            Some(h) => *h,
            None => {
                let handle = self.modules.insert(Module::new(source.clone())).unwrap();
                self.source_to_handle.insert(source.clone(), handle);
                handle
            }
        };
        // TODO: Avoid unwrap
        (handle, self.modules.get_mut(handle).unwrap())
    }

    pub fn insert(&mut self, module: Module) {
        let module_source = module.source().clone();
        match self.source_to_handle.get(&module_source) {
            // TODO: Avoid unwrap
            Some(handle) => {
                *self.modules.get_mut(*handle).unwrap() = module;
            }
            None => {
                let handle = self.modules.insert(module).unwrap();
                self.source_to_handle.insert(module_source, handle);
            }
        }
    }

    // TODO: Consider removing this if only used for tests.
    pub fn remove(&mut self, handle: Handle<Module>) {
        assert!(
            handle != self.global_module && handle != self.user_module,
            "cannot remove global or user module"
        );
        let Some(module) = self.modules.remove(handle) else {
            return;
        };
        self.source_to_handle.remove(module.source());
    }

    pub fn iter(&self) -> impl Iterator<Item = (Handle<Module>, &Module)> {
        self.modules.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbol;

    #[test]
    fn file_module_source_normalizes_relative_and_redundant_paths() {
        assert_eq!(
            ModuleSource::file("./examples/./sub/../hello.tl"),
            ModuleSource::file("examples/hello.tl")
        );
        assert_eq!(
            ModuleSource::file("../shared/math.tl"),
            ModuleSource::File(PathBuf::from("../shared/math.tl"))
        );
        assert_eq!(
            ModuleSource::file("/a/b/../c/../../d.tl"),
            ModuleSource::File(PathBuf::from("/d.tl"))
        );
        assert_eq!(
            ModuleSource::file("a/.."),
            ModuleSource::File(PathBuf::from("."))
        );
    }

    #[test]
    fn bindings_yields_only_defined_globals() {
        let mut module = Module::new(ModuleSource::USER);
        let a = symbol!("a");
        let b = symbol!("b");
        let c = symbol!("c");
        let d = symbol!("d");
        module.insert(a, Val::int(1));
        module.insert(b, Val::NIL);
        module.insert(c, Val::UNDEFINED);
        module.declare(d);

        let mut bindings: Vec<(Symbol, Val)> = module.bindings().collect();
        bindings.sort_by_key(|(sym, _)| sym.to_string());
        assert_eq!(
            bindings,
            vec![(a, Val::int(1)), (b, Val::NIL), (c, Val::UNDEFINED)]
        );
    }

    #[test]
    fn declared_symbol_is_declared_but_uninitialized() {
        let mut module = Module::new(ModuleSource::USER);
        let x = symbol!("x");
        module.declare(x);

        assert!(module.is_declared(x));
        assert_eq!(module.get(x), None);
        assert_eq!(module.get_mut(x), None);
    }

    #[test]
    fn declaring_existing_symbol_preserves_its_value() {
        let mut module = Module::new(ModuleSource::USER);
        let x = symbol!("x");
        module.insert(x, Val::int(42));
        module.declare(x);

        assert!(module.is_declared(x));
        assert_eq!(module.get(x), Some(Val::int(42)));
    }

    #[test]
    fn inserting_into_declared_slot_returns_none_and_defines_value() {
        let mut module = Module::new(ModuleSource::USER);
        let x = symbol!("x");
        module.declare(x);

        assert_eq!(module.insert(x, Val::int(7)), None);
        assert_eq!(module.get(x), Some(Val::int(7)));
    }

    #[test]
    fn declare_assigns_stable_slot_and_maps_symbol_bidirectionally() {
        let mut module = Module::new(ModuleSource::USER);
        let x = symbol!("x");
        let y = symbol!("y");

        let slot_x = module.declare(x);
        let slot_y = module.declare(y);

        assert_ne!(slot_x, slot_y);
        assert_eq!(module.declare(x), slot_x);
        assert_eq!(module.slot(x), Some(slot_x));
        assert_eq!(module.slot(y), Some(slot_y));
        assert_eq!(module.symbol_for_slot(slot_x), Some(x));
        assert_eq!(module.symbol_for_slot(slot_y), Some(y));
        assert_eq!(module.slot(symbol!("missing")), None);
        assert_eq!(module.symbol_for_slot(ModuleSlot::new(99)), None);
    }

    #[test]
    fn slot_accessors_read_write_and_define_values_by_slot() {
        let mut module = Module::new(ModuleSource::USER);
        let x = symbol!("x");
        let slot = module.declare(x);

        assert_eq!(module.get_slot(slot), None);
        assert_eq!(module.get_slot_mut(slot), None);
        assert!(module.define_slot(slot, Val::int(10)));
        assert_eq!(module.get_slot(slot), Some(Val::int(10)));
        assert_eq!(module.get(x), Some(Val::int(10)));

        *module.get_slot_mut(slot).unwrap() = Val::int(20);
        assert_eq!(module.get_slot(slot), Some(Val::int(20)));
        assert_eq!(module.get(x), Some(Val::int(20)));
    }

    #[test]
    fn out_of_bounds_slot_accessors_return_none_or_false() {
        let mut module = Module::new(ModuleSource::USER);
        let oob = ModuleSlot::new(42);

        assert_eq!(module.get_slot(oob), None);
        assert_eq!(module.get_slot_mut(oob), None);
        assert!(!module.define_slot(oob, Val::int(1)));
    }

    #[test]
    fn with_values_with_duplicate_symbol_reuses_same_slot() {
        let x = symbol!("x");
        let module =
            Module::new(ModuleSource::USER).with_values([(x, Val::int(1)), (x, Val::int(2))]);

        let slot = module.slot(x).unwrap();
        assert_eq!(slot.index(), 0);
        assert_eq!(module.get_slot(slot), Some(Val::int(2)));
        assert_eq!(module.values().collect::<Vec<_>>(), vec![Val::int(2)]);
    }

    #[test]
    fn default_registry_contains_global_and_user_modules() {
        let registry = ModuleRegistry::default();
        assert_eq!(
            registry.source_to_id(&ModuleSource::GLOBAL),
            Some(registry.global_module())
        );
        assert_eq!(
            registry.source_to_id(&ModuleSource::USER),
            Some(registry.user_module())
        );
        assert_eq!(
            registry.get(registry.global_module()).map(Module::source),
            Some(&ModuleSource::GLOBAL)
        );
        assert_eq!(
            registry.get(registry.user_module()).map(Module::source),
            Some(&ModuleSource::USER)
        );
    }

    #[test]
    #[should_panic(expected = "cannot remove global or user module")]
    fn remove_global_module_panics() {
        let mut registry = ModuleRegistry::default();
        let global = registry.global_module();
        registry.remove(global);
    }

    #[test]
    #[should_panic(expected = "cannot remove global or user module")]
    fn remove_user_module_panics() {
        let mut registry = ModuleRegistry::default();
        let user = registry.user_module();
        registry.remove(user);
    }
}
