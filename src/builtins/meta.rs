use std::path::Path;

use smol_str::SmolStr;

use crate::{
    Heap, Module, ModuleId, Slab,
    builtins::exact_args,
    error::VmErrorKind,
    val::{Symbol, Val, function::NativeFunction},
};

pub static DOCSTRING_FN: NativeFunction = NativeFunction::new(
    "docstring",
    docstring_fn,
    "(docstring val) / (docstring module name)\nReturn the docstring of a value or of symbol name in a loaded module, or an empty string if none is defined.",
);
pub static MODULES_FN: NativeFunction = NativeFunction::new(
    "modules",
    modules_fn,
    "(modules)\nReturn a sorted list of all loaded modules (symbols for internal modules, strings for file modules).",
);
pub static BINDINGS_FN: NativeFunction = NativeFunction::new(
    "bindings",
    bindings_fn,
    "(bindings module)\nReturn a sorted list of symbols for all bound variables in a loaded module.",
);

pub(crate) const BUILTINS: &[&NativeFunction] = &[&DOCSTRING_FN, &MODULES_FN, &BINDINGS_FN];

pub fn register(module: &mut Module, heap: &mut Heap) {
    for &func in BUILTINS {
        module.insert(heap.symbols.intern(func.name()), Val::NativeFunction(func));
    }
}

fn val_to_module_id(val: &Val, strings: &Slab<SmolStr>) -> Result<ModuleId, VmErrorKind> {
    match val {
        Val::Symbol(sym) => Ok(ModuleId::Internal(*sym)),
        Val::String(handle) => Ok(ModuleId::file(strings.get(*handle)?.as_str())),
        _ => Err(VmErrorKind::InvalidType {
            expected: "symbol or string",
            actual: *val,
        }),
    }
}

fn function_docstring(heap: &Heap, val: &Val) -> Result<&'static str, VmErrorKind> {
    match val {
        Val::NativeFunction(native_fn) => Ok(native_fn.docstring()),
        Val::BytecodeFunction(handle) => {
            heap.bytecode_functions.get(*handle)?;
            Ok("")
        }
        Val::ClosureFunction(handle) => {
            let closure = heap.closure_functions.get(*handle)?;
            heap.bytecode_functions.get(closure.bytecode)?;
            Ok("")
        }
        _ => Ok(""),
    }
}

fn docstring_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let doc = match args {
        [] => return Err(VmErrorKind::MissingArgument),
        [val] => function_docstring(heap, val)?,
        [module_val, name_val] => {
            let module_id = val_to_module_id(module_val, &heap.strings)?;
            let name = name_val.try_as_symbol()?;
            let module = heap
                .modules
                .get(&module_id)
                .filter(|module| module.is_loaded())
                .ok_or_else(|| VmErrorKind::ModuleNotFound(module_id.clone()))?;
            let val = module
                .get(&name)
                .filter(|v| !matches!(v, Val::Undefined))
                .ok_or(VmErrorKind::SymbolNotFound {
                    module: module_id,
                    name,
                })?;
            function_docstring(heap, &val)?
        }
        _ => return Err(VmErrorKind::TooManyArguments),
    };
    Ok(Val::String(heap.strings.insert(SmolStr::new_static(doc))?))
}

fn modules_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [] = exact_args::<0>(args)?;
    let mut internal = Vec::new();
    let mut files: Vec<&Path> = Vec::new();
    for (id, module) in &heap.modules {
        if !module.is_loaded() {
            continue;
        }
        match id {
            ModuleId::Internal(sym) => internal.push(*sym),
            // TODO: Refactor ModuleId to avoid exposing raw normalized path strings.
            ModuleId::File(path) => files.push(path.as_path()),
        }
    }
    internal.sort_by(|a, b| heap.symbols.resolve(a).cmp(&heap.symbols.resolve(b)));
    files.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));

    let mut vals = Vec::with_capacity(internal.len() + files.len());
    vals.extend(internal.into_iter().map(Val::Symbol));
    for path in files {
        let handle = heap.strings.insert(SmolStr::new(path.to_string_lossy()))?;
        vals.push(Val::String(handle));
    }
    Ok(Val::list(&mut heap.pairs, vals)?)
}

fn bindings_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [module_val] = exact_args::<1>(args)?;
    let module_id = val_to_module_id(module_val, &heap.strings)?;
    let module = heap
        .modules
        .get(&module_id)
        .filter(|module| module.is_loaded())
        .ok_or(VmErrorKind::ModuleNotFound(module_id))?;
    let mut syms: Vec<Symbol> = module.bindings().map(|(sym, _)| sym).collect();
    syms.sort_by(|a, b| heap.symbols.resolve(a).cmp(&heap.symbols.resolve(b)));
    Ok(Val::list(
        &mut heap.pairs,
        syms.into_iter().map(Val::Symbol),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vm, builtins::PLUS_FN, error::assert_vm_err, symbol};

    fn escape_path(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "\\\\")
    }

    #[test]
    fn meta_functions_are_not_bound_in_global_scope() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(docstring +)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: symbol!("docstring"),
            }
        );
        assert_vm_err!(
            vm.eval_str("(modules)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: symbol!("modules"),
            }
        );
        assert_vm_err!(
            vm.eval_str("(bindings 'user)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: symbol!("bindings"),
            }
        );
    }

    #[test]
    fn importing_meta_with_default_and_explicit_alias_resolves_functions() {
        let mut vm = Vm::new();
        let default_doc = vm.eval_str("(import meta) (meta.docstring +)").unwrap();
        let alias_doc = vm.eval_str("(import meta as m) (m.docstring +)").unwrap();
        assert_eq!(
            default_doc.try_as_smol_str(&vm.heap().strings).unwrap(),
            PLUS_FN.docstring()
        );
        assert_eq!(
            alias_doc.try_as_smol_str(&vm.heap().strings).unwrap(),
            PLUS_FN.docstring()
        );
    }

    #[test]
    fn docstring_of_native_function_returns_docstring() {
        fn undocumented(_heap: &mut Heap, _args: &[Val]) -> Result<Val, VmErrorKind> {
            Ok(Val::Nil)
        }
        static EMPTY_DOC_FN: NativeFunction = NativeFunction::new("undocumented", undocumented, "");

        let mut vm = Vm::new();
        let plus_doc = vm.eval_str("(import meta) (meta.docstring +)").unwrap();
        assert_eq!(
            plus_doc.try_as_smol_str(&vm.heap().strings).unwrap(),
            PLUS_FN.docstring()
        );

        let self_doc = vm.eval_str("(meta.docstring meta.docstring)").unwrap();
        assert_eq!(
            self_doc.try_as_smol_str(&vm.heap().strings).unwrap(),
            DOCSTRING_FN.docstring()
        );

        let empty_doc = DOCSTRING_FN
            .eval(vm.heap_mut(), &[Val::NativeFunction(&EMPTY_DOC_FN)])
            .unwrap();
        assert_eq!(empty_doc.try_as_smol_str(&vm.heap().strings).unwrap(), "");
    }

    #[test]
    fn docstring_of_bytecode_and_closure_functions_returns_empty_string() {
        let mut vm = Vm::new();
        vm.eval_str(
            "
            (import meta)
            (define (named x) x)
            (define (make-adder x) (lambda (y) (+ x y)))
            (define add1 (make-adder 1))
            ",
        )
        .unwrap();

        for expr in [
            "(meta.docstring (lambda (x) x))",
            "(meta.docstring named)",
            "(meta.docstring add1)",
        ] {
            let doc = vm.eval_str(expr).unwrap();
            assert_eq!(doc.try_as_smol_str(&vm.heap().strings).unwrap(), "");
        }
    }

    #[test]
    fn docstring_of_non_function_returns_empty_string() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();

        for expr in [
            "(meta.docstring 42)",
            r#"(meta.docstring "not-a-fn")"#,
            "(meta.docstring (begin))",
            "(meta.docstring 'sym)",
            "(meta.docstring (vec 1))",
        ] {
            let doc = vm.eval_str(expr).unwrap();
            assert_eq!(doc.try_as_smol_str(&vm.heap().strings).unwrap(), "");
        }
    }

    #[test]
    fn docstring_with_wrong_arity_returns_argument_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();
        assert_vm_err!(
            vm.eval_str("(meta.docstring)"),
            VmErrorKind::MissingArgument
        );
        assert_vm_err!(
            vm.eval_str("(meta.docstring 'global '+ 'extra)"),
            VmErrorKind::TooManyArguments
        );
    }

    #[test]
    fn modules_on_fresh_vm_returns_sorted_builtin_modules() {
        let mut vm = Vm::new();
        let mods = vm.eval_str("(import meta) (meta.modules)").unwrap();
        assert_eq!(
            mods.formatted(vm.heap()).to_string(),
            "(fs global meta user)"
        );
    }

    #[test]
    fn modules_includes_custom_internal_and_file_modules_sorted_by_kind() {
        let pid = std::process::id();
        let path_a = std::env::temp_dir().join(format!("takolisp_meta_modules_a_{pid}.tl"));
        let path_b = std::env::temp_dir().join(format!("takolisp_meta_modules_b_{pid}.tl"));
        std::fs::write(&path_a, "(define a 1)").unwrap();
        std::fs::write(&path_b, "(define b 2)").unwrap();

        let mut vm = Vm::new();
        vm.eval_str_in(ModuleId::internal(symbol!("zeta")), "(define z 1)")
            .unwrap();
        vm.eval_str_in(ModuleId::internal(symbol!("alpha")), "(define a 1)")
            .unwrap();

        let escaped_a = escape_path(&path_a);
        let escaped_b = escape_path(&path_b);
        let res = vm.eval_str(&format!(
            r#"(import meta) (import "{escaped_b}" as b) (import "{escaped_a}" as a) (meta.modules)"#
        ));

        let _ = std::fs::remove_file(&path_a);
        let _ = std::fs::remove_file(&path_b);

        let mods = res.unwrap();
        let expected_list = format!(
            "(alpha fs global meta user zeta {:?} {:?})",
            path_a.to_string_lossy(),
            path_b.to_string_lossy()
        );
        assert_eq!(mods.formatted(vm.heap()).to_string(), expected_list);
    }

    #[test]
    fn modules_with_extra_arguments_returns_too_many_arguments() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str("(import meta) (meta.modules 'global)"),
            VmErrorKind::TooManyArguments
        );
    }

    #[test]
    fn bindings_of_meta_returns_sorted_meta_exports() {
        let mut vm = Vm::new();
        let bindings = vm.eval_str("(import meta) (meta.bindings 'meta)").unwrap();
        assert_eq!(
            bindings.formatted(vm.heap()).to_string(),
            "(bindings docstring modules)"
        );
    }

    #[test]
    fn bindings_of_global_includes_sorted_builtin_functions() {
        let mut vm = Vm::new();
        let bindings = vm
            .eval_str("(import meta) (meta.bindings 'global)")
            .unwrap();
        let mut expected: Vec<&str> = crate::builtins::BUILTINS.iter().map(|f| f.name()).collect();
        expected.sort();
        assert_eq!(
            bindings.formatted(vm.heap()).to_string(),
            format!("({})", expected.join(" "))
        );
    }

    #[test]
    fn bindings_of_user_reflects_defined_bindings_including_nil_and_long_symbols() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();
        assert_eq!(vm.eval_str("(meta.bindings 'user)"), Ok(Val::Nil));

        let bindings = vm
            .eval_str(
                "
                (define x 1)
                (define n (begin))
                (define a-very-long-binding-name 2)
                (meta.bindings 'user)
                ",
            )
            .unwrap();
        assert_eq!(
            bindings.formatted(vm.heap()).to_string(),
            "(a-very-long-binding-name n x)"
        );
    }

    #[test]
    fn bindings_excludes_uninitialized_define_entries() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta) (define ok 1)").unwrap();
        let _ = vm.eval_str("(define uninit missing-symbol)").unwrap_err();

        let bindings = vm.eval_str("(meta.bindings 'user)").unwrap();
        assert_eq!(bindings.formatted(vm.heap()).to_string(), "(ok)");
    }

    #[test]
    fn bindings_of_file_module_works_with_normalized_and_unnormalized_paths() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_meta_bindings_{pid}.tl"));
        std::fs::write(&path, "(define beta 2) (define alpha 1)").unwrap();

        let escaped = escape_path(&path);
        let unnormalized = path
            .parent()
            .unwrap()
            .join(".")
            .join(path.file_name().unwrap());
        let escaped_unnormalized = escape_path(&unnormalized);

        let mut vm = Vm::new();
        vm.eval_str(&format!(r#"(import meta) (import "{escaped}" as f)"#))
            .unwrap();
        let normalized_res = vm.eval_str(&format!(r#"(meta.bindings "{escaped}")"#));
        let unnormalized_res = vm.eval_str(&format!(r#"(meta.bindings "{escaped_unnormalized}")"#));

        let _ = std::fs::remove_file(&path);

        assert_eq!(
            normalized_res.unwrap().formatted(vm.heap()).to_string(),
            "(alpha beta)"
        );
        assert_eq!(
            unnormalized_res.unwrap().formatted(vm.heap()).to_string(),
            "(alpha beta)"
        );
    }

    #[test]
    fn bindings_of_unknown_module_returns_module_not_found() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();
        assert_vm_err!(
            vm.eval_str("(meta.bindings 'missing)"),
            VmErrorKind::ModuleNotFound(ModuleId::internal(symbol!("missing")))
        );
        assert_vm_err!(
            vm.eval_str(r#"(meta.bindings "missing.tl")"#),
            VmErrorKind::ModuleNotFound(ModuleId::file("missing.tl"))
        );
    }

    #[test]
    fn bindings_with_invalid_arg_or_arity_returns_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();
        assert_vm_err!(
            vm.eval_str("(meta.bindings 123)"),
            VmErrorKind::InvalidType {
                expected: "symbol or string",
                actual: Val::Int(123),
            }
        );
        assert_vm_err!(vm.eval_str("(meta.bindings)"), VmErrorKind::MissingArgument);
        assert_vm_err!(
            vm.eval_str("(meta.bindings 'user 'extra)"),
            VmErrorKind::TooManyArguments
        );
    }

    #[test]
    fn docstring_by_module_of_native_function_returns_docstring() {
        fn undocumented(_heap: &mut Heap, _args: &[Val]) -> Result<Val, VmErrorKind> {
            Ok(Val::Nil)
        }
        static EMPTY_DOC_FN: NativeFunction = NativeFunction::new("undocumented", undocumented, "");

        let mut vm = Vm::new();
        vm.module_or_init(&ModuleId::USER)
            .insert(symbol!("empty"), Val::NativeFunction(&EMPTY_DOC_FN));
        vm.eval_str("(import meta)").unwrap();

        let plus_doc = vm.eval_str("(meta.docstring 'global '+)").unwrap();
        assert_eq!(
            plus_doc.try_as_smol_str(&vm.heap().strings).unwrap(),
            PLUS_FN.docstring()
        );

        let self_doc = vm.eval_str("(meta.docstring 'meta 'docstring)").unwrap();
        assert_eq!(
            self_doc.try_as_smol_str(&vm.heap().strings).unwrap(),
            DOCSTRING_FN.docstring()
        );

        let empty_doc = vm.eval_str("(meta.docstring 'user 'empty)").unwrap();
        assert_eq!(empty_doc.try_as_smol_str(&vm.heap().strings).unwrap(), "");
    }

    #[test]
    fn docstring_by_module_of_bytecode_and_closure_functions_returns_empty_string() {
        let mut vm = Vm::new();
        vm.eval_str(
            "
            (import meta)
            (define anon (lambda (x) x))
            (define (named x) x)
            (define (make-adder x) (lambda (y) (+ x y)))
            (define add1 (make-adder 1))
            ",
        )
        .unwrap();

        for name in ["anon", "named", "add1"] {
            let doc = vm
                .eval_str(&format!("(meta.docstring 'user '{name})"))
                .unwrap();
            assert_eq!(doc.try_as_smol_str(&vm.heap().strings).unwrap(), "");
        }
    }

    #[test]
    fn docstring_by_module_of_non_function_bindings_returns_empty_string() {
        let mut vm = Vm::new();
        vm.eval_str(
            r#"
            (import meta)
            (define n (begin))
            (define b #true)
            (define i 42)
            (define f 1.5)
            (define s "hi")
            (define sym 'hello)
            (define p (cons 1 2))
            (define v (vec 1 2))
            (define a-very-long-binding-name 99)
            "#,
        )
        .unwrap();

        for name in [
            "n",
            "b",
            "i",
            "f",
            "s",
            "sym",
            "p",
            "v",
            "a-very-long-binding-name",
        ] {
            let doc = vm
                .eval_str(&format!("(meta.docstring 'user '{name})"))
                .unwrap();
            assert_eq!(doc.try_as_smol_str(&vm.heap().strings).unwrap(), "");
        }
    }

    #[test]
    fn docstring_by_module_of_file_module_works_with_normalized_and_unnormalized_paths() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_meta_docstring_{pid}.tl"));
        std::fs::write(
            &path,
            "(define answer 42) (define (inc x) (+ x 1)) (define my-plus +)",
        )
        .unwrap();

        let escaped = escape_path(&path);
        let unnormalized = path
            .parent()
            .unwrap()
            .join(".")
            .join(path.file_name().unwrap());
        let escaped_unnormalized = escape_path(&unnormalized);

        let mut vm = Vm::new();
        vm.eval_str(&format!(r#"(import meta) (import "{escaped}" as f)"#))
            .unwrap();
        let int_norm = vm.eval_str(&format!(r#"(meta.docstring "{escaped}" 'answer)"#));
        let fn_unnorm = vm.eval_str(&format!(
            r#"(meta.docstring "{escaped_unnormalized}" 'inc)"#
        ));
        let plus_norm = vm.eval_str(&format!(r#"(meta.docstring "{escaped}" 'my-plus)"#));
        let plus_unnorm = vm.eval_str(&format!(
            r#"(meta.docstring "{escaped_unnormalized}" 'my-plus)"#
        ));

        let _ = std::fs::remove_file(&path);

        assert_eq!(
            int_norm
                .unwrap()
                .try_as_smol_str(&vm.heap().strings)
                .unwrap(),
            ""
        );
        assert_eq!(
            fn_unnorm
                .unwrap()
                .try_as_smol_str(&vm.heap().strings)
                .unwrap(),
            ""
        );
        assert_eq!(
            plus_norm
                .unwrap()
                .try_as_smol_str(&vm.heap().strings)
                .unwrap(),
            PLUS_FN.docstring()
        );
        assert_eq!(
            plus_unnorm
                .unwrap()
                .try_as_smol_str(&vm.heap().strings)
                .unwrap(),
            PLUS_FN.docstring()
        );
    }

    #[test]
    fn docstring_by_module_does_not_fall_back_to_global_module() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();
        assert_vm_err!(
            vm.eval_str("(meta.docstring 'user '+)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: symbol!("+"),
            }
        );

        vm.eval_str("(define + 99)").unwrap();
        let user_plus = vm.eval_str("(meta.docstring 'user '+)").unwrap();
        assert_eq!(user_plus.try_as_smol_str(&vm.heap().strings).unwrap(), "");
        let global_plus = vm.eval_str("(meta.docstring 'global '+)").unwrap();
        assert_eq!(
            global_plus.try_as_smol_str(&vm.heap().strings).unwrap(),
            PLUS_FN.docstring()
        );
    }

    #[test]
    fn docstring_by_module_of_missing_or_uninitialized_symbol_returns_symbol_not_found() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();
        assert_vm_err!(
            vm.eval_str("(meta.docstring 'user 'missing)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: symbol!("missing"),
            }
        );

        let _ = vm.eval_str("(define uninit missing-symbol)").unwrap_err();
        assert_vm_err!(
            vm.eval_str("(meta.docstring 'user 'uninit)"),
            VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: symbol!("uninit"),
            }
        );
    }

    #[test]
    fn docstring_by_module_of_unknown_module_returns_module_not_found() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();
        assert_vm_err!(
            vm.eval_str("(meta.docstring 'missing 'x)"),
            VmErrorKind::ModuleNotFound(ModuleId::internal(symbol!("missing")))
        );
        assert_vm_err!(
            vm.eval_str(r#"(meta.docstring "missing.tl" 'x)"#),
            VmErrorKind::ModuleNotFound(ModuleId::file("missing.tl"))
        );
    }

    #[test]
    fn docstring_by_module_validates_types_before_module_lookup() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();
        assert_vm_err!(
            vm.eval_str("(meta.docstring 123 'x)"),
            VmErrorKind::InvalidType {
                expected: "symbol or string",
                actual: Val::Int(123),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(meta.docstring 'missing "not-a-symbol")"#),
            matches VmErrorKind::InvalidType {
                expected: "symbol",
                actual: Val::String(_),
            }
        );
    }

    #[test]
    fn modules_excludes_unloaded_file_module() {
        let mut vm = Vm::new();
        vm.eval_str_in(ModuleId::file("lib/unloaded.tl"), "(define x 1)")
            .unwrap();
        let mods = vm.eval_str("(import meta) (meta.modules)").unwrap();
        assert_eq!(
            mods.formatted(vm.heap()).to_string(),
            "(fs global meta user)"
        );
    }

    #[test]
    fn modules_excludes_failed_file_import() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_meta_failed_modules_{pid}.tl"));
        std::fs::write(&path, "(define partial 1) (missing-fn)").unwrap();
        let escaped = escape_path(&path);

        let mut vm = Vm::new();
        let import_res = vm.eval_str(&format!(r#"(import "{escaped}" as bad)"#));
        let mods = vm.eval_str("(import meta) (meta.modules)").unwrap();

        let _ = std::fs::remove_file(&path);

        assert_vm_err!(import_res, matches VmErrorKind::ModuleLoadError { .. });
        assert_eq!(
            mods.formatted(vm.heap()).to_string(),
            "(fs global meta user)"
        );
    }

    #[test]
    fn bindings_of_unloaded_file_module_returns_module_not_found() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_meta_failed_bindings_{pid}.tl"));
        std::fs::write(&path, "(define partial 1) (missing-fn)").unwrap();
        let escaped = escape_path(&path);

        let mut vm = Vm::new();
        let import_res = vm.eval_str(&format!(r#"(import "{escaped}" as bad)"#));
        let bindings_res = vm.eval_str(&format!(r#"(import meta) (meta.bindings "{escaped}")"#));

        let _ = std::fs::remove_file(&path);

        assert_vm_err!(import_res, matches VmErrorKind::ModuleLoadError { .. });
        assert_vm_err!(
            bindings_res,
            VmErrorKind::ModuleNotFound(ModuleId::file(&path))
        );
    }

    #[test]
    fn docstring_by_module_of_unloaded_file_module_returns_module_not_found() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_meta_failed_docstring_{pid}.tl"));
        std::fs::write(&path, "(define partial 1) (missing-fn)").unwrap();
        let escaped = escape_path(&path);

        let mut vm = Vm::new();
        let import_res = vm.eval_str(&format!(r#"(import "{escaped}" as bad)"#));
        let docstring_res = vm.eval_str(&format!(
            r#"(import meta) (meta.docstring "{escaped}" 'partial)"#
        ));

        let _ = std::fs::remove_file(&path);

        assert_vm_err!(import_res, matches VmErrorKind::ModuleLoadError { .. });
        assert_vm_err!(
            docstring_res,
            VmErrorKind::ModuleNotFound(ModuleId::file(&path))
        );
    }

    #[test]
    fn modules_excludes_file_module_while_loading() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_meta_loading_modules_{pid}.tl"));
        std::fs::write(&path, "(import meta) (define seen (meta.modules))").unwrap();
        let escaped = escape_path(&path);

        let mut vm = Vm::new();
        let seen = vm
            .eval_str(&format!(r#"(import "{escaped}" as m) m.seen"#))
            .unwrap();
        let after = vm.eval_str("(import meta) (meta.modules)").unwrap();

        let _ = std::fs::remove_file(&path);

        assert_eq!(
            seen.formatted(vm.heap()).to_string(),
            "(fs global meta user)"
        );
        assert_eq!(
            after.formatted(vm.heap()).to_string(),
            format!("(fs global meta user {:?})", path.to_string_lossy())
        );
    }

    #[test]
    fn bindings_of_loading_file_module_returns_module_not_found() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_meta_loading_bindings_{pid}.tl"));
        let escaped = escape_path(&path);
        std::fs::write(
            &path,
            format!(r#"(import meta) (define x 1) (meta.bindings "{escaped}")"#),
        )
        .unwrap();

        let mut vm = Vm::new();
        let res = vm.eval_str(&format!(r#"(import "{escaped}" as m)"#));

        let _ = std::fs::remove_file(&path);

        assert_vm_err!(
            res,
            VmErrorKind::ModuleLoadError {
                path: path.clone(),
                error: Box::new(VmErrorKind::ModuleNotFound(ModuleId::file(&path))),
            }
        );
    }

    #[test]
    fn docstring_by_module_of_loading_file_module_returns_module_not_found() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_meta_loading_docstring_{pid}.tl"));
        let escaped = escape_path(&path);
        std::fs::write(
            &path,
            format!(r#"(import meta) (define x 1) (meta.docstring "{escaped}" 'x)"#),
        )
        .unwrap();

        let mut vm = Vm::new();
        let res = vm.eval_str(&format!(r#"(import "{escaped}" as m)"#));

        let _ = std::fs::remove_file(&path);

        assert_vm_err!(
            res,
            VmErrorKind::ModuleLoadError {
                path: path.clone(),
                error: Box::new(VmErrorKind::ModuleNotFound(ModuleId::file(&path))),
            }
        );
    }

    #[test]
    fn docstring_by_module_of_invalid_function_handle_returns_invalid_handle() {
        use crate::val::function::{BytecodeFunctionBuilder, ClosureFunction};

        let mut other_heap = Heap::default();
        // Advance the slot index so `bytecode_handle` does not collide with the
        // top-level BytecodeFunctions compiled by `eval_str` below.
        for _ in 0..8 {
            other_heap
                .bytecode_functions
                .insert(BytecodeFunctionBuilder::default().build())
                .unwrap();
        }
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

        let mut vm = Vm::new();
        vm.module_or_init(&ModuleId::USER)
            .insert(symbol!("bad-fn"), Val::BytecodeFunction(bytecode_handle));
        vm.module_or_init(&ModuleId::USER)
            .insert(symbol!("bad-cls"), Val::ClosureFunction(closure_handle));
        vm.eval_str("(import meta)").unwrap();

        assert_vm_err!(
            vm.eval_str("(meta.docstring 'user 'bad-fn)"),
            VmErrorKind::InvalidHandle
        );
        assert_vm_err!(
            vm.eval_str("(meta.docstring 'user 'bad-cls)"),
            VmErrorKind::InvalidHandle
        );

        let dangling_closure = Val::ClosureFunction(
            vm.heap_mut()
                .closure_functions
                .insert(ClosureFunction {
                    bytecode: bytecode_handle,
                    upvalues: Box::default(),
                })
                .unwrap(),
        );
        vm.module_or_init(&ModuleId::USER)
            .insert(symbol!("bad-in"), dangling_closure);
        assert_vm_err!(
            vm.eval_str("(meta.docstring 'user 'bad-in)"),
            VmErrorKind::InvalidHandle
        );
    }
}
