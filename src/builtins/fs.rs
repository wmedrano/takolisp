use std::path::PathBuf;

use smol_str::SmolStr;

use crate::{
    Heap, Module,
    builtins::exact_args,
    error::{IoError, VmErrorKind},
    val::{Val, function::NativeFunction},
};

pub static READ_FN: NativeFunction = NativeFunction::new(
    "read",
    read_fn,
    "(read path)\nRead the UTF-8 contents of the file at path and return them as a string.",
);
pub static WRITE_FN: NativeFunction = NativeFunction::new(
    "write",
    write_fn,
    "(write path content)\nWrite the UTF-8 string content to the file at path (creating or truncating it) and return nil.",
);

pub(crate) const BUILTINS: &[&NativeFunction] = &[&READ_FN, &WRITE_FN];

pub fn register(module: &mut Module, heap: &mut Heap) {
    for &func in BUILTINS {
        module.insert(heap.symbols.intern(func.name()), Val::NativeFunction(func));
    }
}

fn read_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [path_val] = exact_args::<1>(args)?;
    let path = path_val.try_as_smol_str(&heap.strings)?;
    let contents = std::fs::read_to_string(path.as_str()).map_err(|err| {
        VmErrorKind::IoError(IoError::ReadFile {
            path: PathBuf::from(path.as_str()),
            kind: err.kind(),
        })
    })?;
    Ok(Val::String(heap.strings.insert(SmolStr::from(contents))?))
}

fn write_fn(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
    let [path_val, content_val] = exact_args::<2>(args)?;
    let path = path_val.try_as_smol_str(&heap.strings)?;
    let content = content_val.try_as_smol_str(&heap.strings)?;
    std::fs::write(path.as_str(), content.as_str()).map_err(|err| {
        VmErrorKind::IoError(IoError::WriteFile {
            path: PathBuf::from(path.as_str()),
            kind: err.kind(),
        })
    })?;
    Ok(Val::Nil)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::{ModuleId, Vm, error::assert_vm_err, symbol};

    fn escape_path(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "\\\\")
    }

    #[test]
    fn fs_functions_are_not_bound_in_global_scope() {
        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str(r#"(read "x")"#),
            VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: symbol!("read"),
            }
        );
        assert_vm_err!(
            vm.eval_str(r#"(write "x" "y")"#),
            VmErrorKind::SymbolNotFound {
                module: ModuleId::USER,
                name: symbol!("write"),
            }
        );
    }

    #[test]
    fn importing_fs_with_default_and_explicit_alias_resolves_functions() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_fs_alias_{pid}.md"));
        let escaped = escape_path(&path);

        let mut vm = Vm::new();
        let write_res = vm.eval_str(&format!(
            r#"(import fs) (import fs as f) (fs.write "{escaped}" "hello")"#
        ));
        let read_res = vm.eval_str(&format!(r#"(f.read "{escaped}")"#));

        let _ = std::fs::remove_file(&path);

        assert_eq!(write_res, Ok(Val::Nil));
        assert_eq!(
            read_res
                .unwrap()
                .try_as_smol_str(&vm.heap().strings)
                .unwrap(),
            "hello"
        );
    }

    #[test]
    fn write_and_read_round_trip_utf8_content() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_fs_roundtrip_{pid}.md"));
        let escaped = escape_path(&path);
        let expected = "# Docs\nλ takolisp\n";

        let mut vm = Vm::new();
        let write_res = vm.eval_str(&format!(
            r##"(import fs) (fs.write "{escaped}" "# Docs\nλ takolisp\n")"##
        ));
        let read_res = vm.eval_str(&format!(r#"(fs.read "{escaped}")"#));

        let _ = std::fs::remove_file(&path);

        assert_eq!(write_res, Ok(Val::Nil));
        assert_eq!(
            read_res
                .unwrap()
                .try_as_smol_str(&vm.heap().strings)
                .unwrap(),
            expected
        );
    }

    #[test]
    fn write_overwrites_existing_file_content() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_fs_overwrite_{pid}.md"));
        let escaped = escape_path(&path);

        let mut vm = Vm::new();
        vm.eval_str(&format!(
            r#"(import fs) (fs.write "{escaped}" "longer initial content")"#
        ))
        .unwrap();
        vm.eval_str(&format!(r#"(fs.write "{escaped}" "short")"#))
            .unwrap();
        let read_res = vm.eval_str(&format!(r#"(fs.read "{escaped}")"#));

        let _ = std::fs::remove_file(&path);

        assert_eq!(
            read_res
                .unwrap()
                .try_as_smol_str(&vm.heap().strings)
                .unwrap(),
            "short"
        );
    }

    #[test]
    fn read_missing_file_returns_io_error() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_fs_missing_{pid}.md"));
        let escaped = escape_path(&path);

        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str(&format!(r#"(import fs) (fs.read "{escaped}")"#)),
            VmErrorKind::IoError(IoError::ReadFile {
                path: path.clone(),
                kind: std::io::ErrorKind::NotFound,
            })
        );
    }

    #[test]
    fn read_invalid_utf8_file_returns_io_error() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_fs_bad_utf8_{pid}.bin"));
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        let escaped = escape_path(&path);

        let mut vm = Vm::new();
        let res = vm.eval_str(&format!(r#"(import fs) (fs.read "{escaped}")"#));

        let _ = std::fs::remove_file(&path);

        assert_vm_err!(
            res,
            VmErrorKind::IoError(IoError::ReadFile {
                path: path.clone(),
                kind: std::io::ErrorKind::InvalidData,
            })
        );
    }

    #[test]
    fn write_to_missing_parent_directory_returns_io_error() {
        let pid = std::process::id();
        let path = std::env::temp_dir()
            .join(format!("takolisp_fs_missing_dir_{pid}"))
            .join("out.md");
        let escaped = escape_path(&path);

        let mut vm = Vm::new();
        assert_vm_err!(
            vm.eval_str(&format!(r#"(import fs) (fs.write "{escaped}" "hi")"#)),
            VmErrorKind::IoError(IoError::WriteFile {
                path: path.clone(),
                kind: std::io::ErrorKind::NotFound,
            })
        );
    }

    #[test]
    fn read_with_invalid_arg_or_arity_returns_error() {
        let mut vm = Vm::new();
        vm.eval_str("(import fs)").unwrap();
        assert_vm_err!(
            vm.eval_str("(fs.read 123)"),
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::Int(123),
            }
        );
        assert_vm_err!(vm.eval_str("(fs.read)"), VmErrorKind::MissingArgument);
        assert_vm_err!(
            vm.eval_str(r#"(fs.read "a" "b")"#),
            VmErrorKind::TooManyArguments
        );
    }

    #[test]
    fn write_with_invalid_args_or_arity_returns_error() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("takolisp_fs_invalid_write_{pid}.md"));
        let escaped = escape_path(&path);

        let mut vm = Vm::new();
        vm.eval_str("(import fs)").unwrap();
        assert_vm_err!(
            vm.eval_str(r#"(fs.write 123 "body")"#),
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::Int(123),
            }
        );
        let non_string_content = vm.eval_str(&format!(r#"(fs.write "{escaped}" 42)"#));
        let created = path.exists();
        let _ = std::fs::remove_file(&path);

        assert_vm_err!(
            non_string_content,
            VmErrorKind::InvalidType {
                expected: "string",
                actual: Val::Int(42),
            }
        );
        assert!(
            !created,
            "fs.write should validate content before touching disk"
        );

        assert_vm_err!(vm.eval_str("(fs.write)"), VmErrorKind::MissingArgument);
        assert_vm_err!(
            vm.eval_str(r#"(fs.write "a")"#),
            VmErrorKind::MissingArgument
        );
        assert_vm_err!(
            vm.eval_str(r#"(fs.write "a" "b" "c")"#),
            VmErrorKind::TooManyArguments
        );
    }

    #[test]
    fn meta_introspection_exposes_fs_bindings_and_docstrings() {
        let mut vm = Vm::new();
        vm.eval_str("(import meta)").unwrap();

        let bindings = vm.eval_str("(meta.bindings 'fs)").unwrap();
        assert_eq!(bindings.formatted(vm.heap()).to_string(), "(read write)");

        let read_doc = vm.eval_str("(meta.docstring 'fs 'read)").unwrap();
        assert_eq!(
            read_doc.try_as_smol_str(&vm.heap().strings).unwrap(),
            READ_FN.docstring()
        );

        let write_doc = vm.eval_str("(meta.docstring 'fs 'write)").unwrap();
        assert_eq!(
            write_doc.try_as_smol_str(&vm.heap().strings).unwrap(),
            WRITE_FN.docstring()
        );
    }
}
