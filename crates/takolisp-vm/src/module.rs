use std::{
    collections::HashMap,
    path::{Component, PathBuf},
};

use crate::val::{Symbol, SymbolTable, Val};

// TODO: Refactor `ModuleId` to avoid exposing raw normalized filesystem paths
// (for example, to runtime introspection APIs such as `meta.modules`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ModuleId {
    Internal(Symbol),
    File(PathBuf),
}

impl ModuleId {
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

impl std::fmt::Display for ModuleId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_with(f, None)
    }
}

impl ModuleId {
    pub const FS: Self = Self::Internal(Symbol::FS);
    pub const GLOBAL: Self = Self::Internal(Symbol::GLOBAL);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadState {
    Unloaded,
    Loading,
    Loaded,
}

#[derive(Clone, Debug)]
pub struct Module {
    id: ModuleId,
    load_state: LoadState,
    values: HashMap<Symbol, Option<Val>>,
    imports: HashMap<Symbol, ModuleId>,
}

impl Module {
    pub fn new(id: ModuleId) -> Self {
        Self::with_values(id, [])
    }

    pub fn with_values(id: ModuleId, values: impl IntoIterator<Item = (Symbol, Val)>) -> Self {
        let load_state = match id {
            ModuleId::Internal(_) => LoadState::Loaded,
            ModuleId::File(_) => LoadState::Unloaded,
        };
        Self {
            id,
            load_state,
            values: values
                .into_iter()
                .map(|(sym, val)| (sym, Some(val)))
                .collect(),
            imports: HashMap::new(),
        }
    }

    pub fn internal(name: impl Into<Symbol>) -> Self {
        Self::new(ModuleId::internal(name))
    }

    pub fn from_file(path: impl Into<PathBuf>) -> Self {
        Self::new(ModuleId::file(path))
    }

    pub fn id(&self) -> &ModuleId {
        &self.id
    }

    pub fn load_state(&self) -> LoadState {
        self.load_state
    }

    pub fn is_loaded(&self) -> bool {
        self.load_state == LoadState::Loaded
    }

    pub(crate) fn set_load_state(&mut self, load_state: LoadState) {
        self.load_state = load_state;
    }

    pub fn declare(&mut self, symbol: Symbol) {
        self.values.entry(symbol).or_insert(None);
    }

    pub fn is_declared(&self, symbol: Symbol) -> bool {
        self.values.contains_key(&symbol)
    }

    pub fn get(&self, symbol: Symbol) -> Option<Val> {
        self.values.get(&symbol).copied().flatten()
    }

    pub fn get_mut(&mut self, symbol: Symbol) -> Option<&mut Val> {
        self.values.get_mut(&symbol)?.as_mut()
    }

    pub fn insert(&mut self, symbol: Symbol, val: Val) -> Option<Val> {
        self.values.insert(symbol, Some(val)).flatten()
    }

    pub fn imports(&self) -> &HashMap<Symbol, ModuleId> {
        &self.imports
    }

    pub fn get_import(&self, symbol: Symbol) -> Option<&ModuleId> {
        self.imports.get(&symbol)
    }

    pub fn import(&mut self, symbol: Symbol, module: ModuleId) -> Option<ModuleId> {
        self.imports.insert(symbol, module)
    }

    pub fn bindings(&self) -> impl Iterator<Item = (Symbol, Val)> {
        self.values
            .iter()
            .filter_map(|(&sym, &val)| val.map(|val| (sym, val)))
    }

    pub fn values(&self) -> impl Iterator<Item = Val> {
        self.values.values().copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbol;

    #[test]
    fn missing_global_lookup_returns_none() {
        let module = Module::new(ModuleId::USER);
        assert_eq!(module.get(symbol!("x")), None);
    }

    #[test]
    fn inserting_global_stores_value_for_lookup() {
        let mut module = Module::new(ModuleId::USER);
        let x = symbol!("x");
        assert_eq!(module.insert(x, Val::Int(42)), None);
        assert_eq!(module.get(x), Some(Val::Int(42)));
    }

    #[test]
    fn overwriting_global_returns_previous_value() {
        let mut module = Module::new(ModuleId::USER);
        let x = symbol!("x");
        module.insert(x, Val::Int(42));
        assert_eq!(module.insert(x, Val::Int(99)), Some(Val::Int(42)));
        assert_eq!(module.get(x), Some(Val::Int(99)));
    }

    #[test]
    fn module_created_with_values_contains_initial_globals() {
        let module = Module::with_values(
            ModuleId::USER,
            [(symbol!("x"), Val::Int(1)), (symbol!("y"), Val::Int(2))],
        );
        assert_eq!(module.id(), &ModuleId::USER);
        assert_eq!(module.load_state(), LoadState::Loaded);
        assert_eq!(module.get(symbol!("x")), Some(Val::Int(1)));
        assert_eq!(module.get(symbol!("y")), Some(Val::Int(2)));
    }

    #[test]
    fn internal_module_records_internal_module_id() {
        let user_mod = Module::new(ModuleId::USER);
        assert_eq!(user_mod.id(), &ModuleId::internal(symbol!("user")));

        let core = symbol!("core");
        let core_mod = Module::internal(core);
        assert_eq!(core_mod.id(), &ModuleId::Internal(core));
    }

    #[test]
    fn file_module_records_file_module_id() {
        let file_mod = Module::from_file("examples/hello.tl");
        assert_eq!(
            file_mod.id(),
            &ModuleId::File(PathBuf::from("examples/hello.tl"))
        );
    }

    #[test]
    fn file_module_id_normalizes_relative_and_redundant_paths() {
        assert_eq!(
            ModuleId::file("./examples/./sub/../hello.tl"),
            ModuleId::file("examples/hello.tl")
        );
        assert_eq!(
            ModuleId::file("../shared/math.tl"),
            ModuleId::File(PathBuf::from("../shared/math.tl"))
        );
        assert_eq!(
            ModuleId::file("/a/b/../c/../../d.tl"),
            ModuleId::File(PathBuf::from("/d.tl"))
        );
        assert_eq!(ModuleId::file("a/.."), ModuleId::File(PathBuf::from(".")));
    }

    #[test]
    fn new_module_has_no_imports() {
        let module = Module::new(ModuleId::USER);
        assert!(module.imports().is_empty());
        assert_eq!(module.get_import(symbol!("math")), None);
    }

    #[test]
    fn importing_alias_stores_module_id_for_lookup() {
        let mut module = Module::new(ModuleId::USER);
        let math = symbol!("math");
        let math_mod = ModuleId::internal(math);

        assert_eq!(module.import(math, math_mod.clone()), None);
        assert_eq!(module.get_import(math), Some(&math_mod));
        assert_eq!(module.imports().get(&math), Some(&math_mod));
    }

    #[test]
    fn overwriting_import_alias_returns_previous_module_id() {
        let mut module = Module::new(ModuleId::USER);
        let math = symbol!("math");
        let math_mod = ModuleId::internal(math);
        let file_math_mod = ModuleId::file("lib/math.tl");

        module.import(math, math_mod.clone());
        assert_eq!(module.import(math, file_math_mod.clone()), Some(math_mod));
        assert_eq!(module.get_import(math), Some(&file_math_mod));
    }

    #[test]
    fn internal_module_starts_in_loaded_state() {
        let user_mod = Module::new(ModuleId::USER);
        assert_eq!(user_mod.load_state(), LoadState::Loaded);
        assert!(user_mod.is_loaded());

        let internal_mod = Module::internal(symbol!("core"));
        assert_eq!(internal_mod.load_state(), LoadState::Loaded);
        assert!(internal_mod.is_loaded());
    }

    #[test]
    fn file_module_starts_in_unloaded_state() {
        let file_mod = Module::from_file("examples/hello.tl");
        assert_eq!(file_mod.load_state(), LoadState::Unloaded);
        assert!(!file_mod.is_loaded());
    }

    #[test]
    fn updating_load_state_transitions_loaded_flag() {
        let mut file_mod = Module::from_file("examples/hello.tl");

        file_mod.set_load_state(LoadState::Loading);
        assert_eq!(file_mod.load_state(), LoadState::Loading);
        assert!(!file_mod.is_loaded());

        file_mod.set_load_state(LoadState::Loaded);
        assert_eq!(file_mod.load_state(), LoadState::Loaded);
        assert!(file_mod.is_loaded());

        file_mod.set_load_state(LoadState::Unloaded);
        assert_eq!(file_mod.load_state(), LoadState::Unloaded);
        assert!(!file_mod.is_loaded());
    }

    #[test]
    fn bindings_yields_only_defined_globals() {
        let mut module = Module::new(ModuleId::USER);
        let a = symbol!("a");
        let b = symbol!("b");
        let c = symbol!("c");
        let d = symbol!("d");
        module.insert(a, Val::Int(1));
        module.insert(b, Val::Nil);
        module.insert(c, Val::Undefined);
        module.declare(d);

        let mut bindings: Vec<(Symbol, Val)> = module.bindings().collect();
        bindings.sort_by_key(|(sym, _)| sym.to_string());
        assert_eq!(
            bindings,
            vec![(a, Val::Int(1)), (b, Val::Nil), (c, Val::Undefined)]
        );
    }

    #[test]
    fn declared_symbol_is_declared_but_uninitialized() {
        let mut module = Module::new(ModuleId::USER);
        let x = symbol!("x");
        module.declare(x);

        assert!(module.is_declared(x));
        assert_eq!(module.get(x), None);
        assert_eq!(module.get_mut(x), None);
    }

    #[test]
    fn declaring_existing_symbol_preserves_its_value() {
        let mut module = Module::new(ModuleId::USER);
        let x = symbol!("x");
        module.insert(x, Val::Int(42));
        module.declare(x);

        assert!(module.is_declared(x));
        assert_eq!(module.get(x), Some(Val::Int(42)));
    }

    #[test]
    fn inserting_into_declared_slot_returns_none_and_defines_value() {
        let mut module = Module::new(ModuleId::USER);
        let x = symbol!("x");
        module.declare(x);

        assert_eq!(module.insert(x, Val::Int(7)), None);
        assert_eq!(module.get(x), Some(Val::Int(7)));
    }
}
