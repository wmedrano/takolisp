use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};
use smol_str::SmolStr;

use crate::{
    Heap, InvalidHandle, SlabOverflow, Vm,
    compiler::CompilerError,
    val::{Symbol, SymbolTable, Val, function::BytecodeFunction},
};

#[derive(Debug, PartialEq)]
pub struct VmError {
    pub kind: VmErrorKind,
    pub stack_trace: StackTrace,
}

impl VmError {
    pub fn formatted<'a>(&'a self, vm: &'a Vm) -> FormattedVmError<'a> {
        FormattedVmError { err: self, vm }
    }

    fn fmt_with(&self, f: &mut std::fmt::Formatter<'_>, vm: Option<&Vm>) -> std::fmt::Result {
        self.kind.fmt_with(f, vm)?;
        if !self.stack_trace.is_empty() {
            f.write_str("\n")?;
            self.stack_trace.fmt_with(f, vm)?;
        }
        Ok(())
    }
}

/// Formats a [`VmError`] using context from a [`Vm`].
#[derive(Clone, Copy)]
pub struct FormattedVmError<'a> {
    err: &'a VmError,
    vm: &'a Vm,
}

impl std::fmt::Display for FormattedVmError<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.err.fmt_with(f, Some(self.vm))
    }
}

impl std::fmt::Debug for FormattedVmError<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct StackTrace {
    frames: Vec<StackFrame>,
}

impl StackTrace {
    pub fn new(frames: Vec<StackFrame>) -> StackTrace {
        StackTrace { frames }
    }

    pub fn frames(&self) -> &[StackFrame] {
        &self.frames
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    fn fmt_with(&self, f: &mut std::fmt::Formatter<'_>, vm: Option<&Vm>) -> std::fmt::Result {
        if self.frames.is_empty() {
            return Ok(());
        }
        f.write_str("stack trace:")?;
        for (idx, frame) in self.frames.iter().enumerate() {
            write!(f, "\n  {idx}: ")?;
            frame.fmt_with(f, vm)?;
        }
        Ok(())
    }
}

impl std::fmt::Display for StackTrace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_with(f, None)
    }
}

#[derive(Debug, PartialEq)]
pub struct StackFrame {
    pub func: Val,
}

impl StackFrame {
    pub fn module<'a>(&self, heap: &'a Heap) -> Option<&'a crate::ModuleId> {
        match &self.func {
            Val::BytecodeFunction(handle) => heap
                .bytecode_functions
                .get(*handle)
                .ok()
                .map(BytecodeFunction::module),
            Val::ClosureFunction(handle) => {
                let closure = heap.closure_functions.get(*handle).ok()?;
                heap.bytecode_functions
                    .get(closure.bytecode)
                    .ok()
                    .map(BytecodeFunction::module)
            }
            _ => None,
        }
    }

    fn fmt_with(&self, f: &mut std::fmt::Formatter<'_>, vm: Option<&Vm>) -> std::fmt::Result {
        let heap = vm.map(Vm::heap);
        self.func.fmt_display(f, heap)?;
        if let Some(heap) = heap
            && let Some(module) = self.module(heap)
        {
            f.write_str(" (")?;
            module.fmt_with(f, Some(&heap.symbols))?;
            f.write_str(")")?;
        }
        Ok(())
    }
}

impl std::fmt::Display for StackFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_with(f, None)
    }
}

impl From<VmErrorKind> for VmError {
    fn from(kind: VmErrorKind) -> VmError {
        VmError {
            kind,
            stack_trace: StackTrace::default(),
        }
    }
}

impl std::fmt::Display for VmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_with(f, None)
    }
}

impl std::error::Error for VmError {}

#[non_exhaustive]
#[derive(Debug, PartialEq)]
pub enum VmErrorKind {
    StackUnderflow,
    StackOverflow,
    HeapOverflow,
    InvalidHandle,
    NotCallable(Val),
    MissingArgument,
    TooManyArguments,
    ArityMismatch {
        func: Val,
        expected: usize,
        actual: usize,
    },
    IntegerOverflow,
    DivisionByZero,
    IndexOutOfBounds {
        index: i64,
        len: usize,
    },
    InvalidValue {
        expected: &'static str,
        actual: Val,
    },
    BorrowConflict,
    InvalidType {
        expected: &'static str,
        actual: Val,
    },
    ModuleNotFound(crate::ModuleId),
    ImportNotFound {
        module: crate::ModuleId,
        alias: Symbol,
    },
    ImportNotAtTopLevel,
    ImportAliasConflict {
        alias: Symbol,
        existing: crate::ModuleId,
        new: crate::ModuleId,
    },
    SymbolNotFound {
        module: crate::ModuleId,
        name: Symbol,
    },
    ParseError {
        source: SmolStr,
        error: crate::ast::AstBuilderError,
    },
    IoError(IoError),
    CircularImport(std::path::PathBuf),
    ModuleLoadError {
        path: std::path::PathBuf,
        error: Box<VmErrorKind>,
    },
    NotImplemented(&'static str),
}

impl VmErrorKind {
    fn fmt_with(&self, f: &mut std::fmt::Formatter<'_>, vm: Option<&Vm>) -> std::fmt::Result {
        match self {
            VmErrorKind::StackUnderflow => f.write_str("stack underflow"),
            VmErrorKind::StackOverflow => f.write_str("stack overflow"),
            VmErrorKind::HeapOverflow => f.write_str("heap overflow"),
            VmErrorKind::InvalidHandle => f.write_str("invalid handle"),
            VmErrorKind::NotCallable(val) => {
                f.write_str("value is not callable: ")?;
                val.fmt_display(f, vm.map(Vm::heap))
            }
            VmErrorKind::MissingArgument => f.write_str("missing argument"),
            VmErrorKind::TooManyArguments => f.write_str("too many arguments"),
            VmErrorKind::ArityMismatch {
                func,
                expected,
                actual,
            } => {
                let noun = if *expected == 1 {
                    "argument"
                } else {
                    "arguments"
                };
                func.fmt_display(f, vm.map(Vm::heap))?;
                write!(f, ": expected {expected} {noun}, got {actual}")
            }
            VmErrorKind::IntegerOverflow => f.write_str("integer overflow"),
            VmErrorKind::DivisionByZero => f.write_str("division by zero"),
            VmErrorKind::IndexOutOfBounds { index, len } => {
                write!(f, "index {index} out of bounds for length {len}")
            }
            VmErrorKind::InvalidValue { expected, actual } => {
                write!(f, "invalid value: expected {expected}, got ")?;
                actual.fmt_display(f, vm.map(Vm::heap))
            }
            VmErrorKind::BorrowConflict => f.write_str("value is already borrowed"),
            VmErrorKind::InvalidType { expected, actual } => {
                write!(f, "invalid type: expected {expected}, got ")?;
                actual.fmt_display(f, vm.map(Vm::heap))
            }
            VmErrorKind::ModuleNotFound(id) => {
                f.write_str("module not found: ")?;
                id.fmt_with(f, vm.map(|vm| &vm.heap().symbols))
            }
            VmErrorKind::ImportNotFound { module, alias } => {
                let symbols = vm.map(|vm| &vm.heap().symbols);
                f.write_str("no import named `")?;
                fmt_symbol(f, alias, symbols)?;
                f.write_str("` in module ")?;
                module.fmt_with(f, symbols)
            }
            VmErrorKind::ImportNotAtTopLevel => f.write_str("import is only allowed at top level"),
            VmErrorKind::ImportAliasConflict {
                alias,
                existing,
                new,
            } => {
                let symbols = vm.map(|vm| &vm.heap().symbols);
                f.write_str("import alias `")?;
                fmt_symbol(f, alias, symbols)?;
                f.write_str("` is already bound to ")?;
                existing.fmt_with(f, symbols)?;
                f.write_str(", cannot rebind to ")?;
                new.fmt_with(f, symbols)
            }
            VmErrorKind::SymbolNotFound { module, name } => {
                let symbols = vm.map(|vm| &vm.heap().symbols);
                f.write_str("symbol `")?;
                fmt_symbol(f, name, symbols)?;
                f.write_str("` not found in module ")?;
                module.fmt_with(f, symbols)
            }
            VmErrorKind::ParseError { source, error } => {
                let title = format!("parse error: {}", error.kind());
                format_source_span(f, source, error.span(), &title)
            }
            VmErrorKind::IoError(err) => write!(f, "{err}"),
            VmErrorKind::CircularImport(path) => {
                write!(f, "circular import of {}", path.display())
            }
            VmErrorKind::ModuleLoadError { path, error } => {
                write!(f, "failed to load {}: ", path.display())?;
                error.fmt_with(f, vm)
            }
            VmErrorKind::NotImplemented(what) => write!(f, "not implemented: {what}"),
        }
    }
}

fn fmt_symbol(
    f: &mut std::fmt::Formatter<'_>,
    sym: &Symbol,
    symbols: Option<&SymbolTable>,
) -> std::fmt::Result {
    match symbols.and_then(|table| table.resolve(sym)) {
        Some(s) => f.write_str(s),
        None => std::fmt::Display::fmt(sym, f),
    }
}

impl std::fmt::Display for VmErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_with(f, None)
    }
}

impl std::error::Error for VmErrorKind {}

impl From<CompilerError> for VmErrorKind {
    fn from(err: CompilerError) -> Self {
        match err {
            CompilerError::ModuleNotFound(id) => VmErrorKind::ModuleNotFound(id),
            CompilerError::ImportNotFound { module, alias } => {
                VmErrorKind::ImportNotFound { module, alias }
            }
            CompilerError::ImportNotAtTopLevel => VmErrorKind::ImportNotAtTopLevel,
            CompilerError::ImportAliasConflict {
                alias,
                existing,
                new,
            } => VmErrorKind::ImportAliasConflict {
                alias,
                existing,
                new,
            },
            CompilerError::HeapOverflow => VmErrorKind::HeapOverflow,
            CompilerError::NotImplemented(what) => VmErrorKind::NotImplemented(what),
        }
    }
}

impl From<SlabOverflow> for VmErrorKind {
    fn from(_: SlabOverflow) -> Self {
        VmErrorKind::HeapOverflow
    }
}

impl From<InvalidHandle> for VmErrorKind {
    fn from(_: InvalidHandle) -> Self {
        VmErrorKind::InvalidHandle
    }
}

#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IoError {
    ReadFile {
        path: std::path::PathBuf,
        kind: std::io::ErrorKind,
    },
    WriteFile {
        path: std::path::PathBuf,
        kind: std::io::ErrorKind,
    },
    WriteStdout(std::io::ErrorKind),
}

impl From<IoError> for VmErrorKind {
    fn from(err: IoError) -> Self {
        VmErrorKind::IoError(err)
    }
}

impl std::fmt::Display for IoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IoError::ReadFile { path, kind } => {
                write!(f, "could not read {}: {kind}", path.display())
            }
            IoError::WriteFile { path, kind } => {
                write!(f, "could not write {}: {kind}", path.display())
            }
            IoError::WriteStdout(kind) => write!(f, "could not write to stdout: {kind}"),
        }
    }
}

fn format_source_span(
    f: &mut std::fmt::Formatter<'_>,
    source: &str,
    span: crate::tokenizer::Span,
    title: &str,
) -> std::fmt::Result {
    let start = source.floor_char_boundary(span.start.min(source.len()));
    let end = source.ceil_char_boundary(span.end.clamp(start, source.len()));
    let report = &[Level::ERROR
        .no_name()
        .primary_title(title)
        .element(Snippet::source(source).annotation(AnnotationKind::Primary.span(start..end)))];
    f.write_str(&Renderer::plain().render(report))
}

#[cfg(test)]
macro_rules! assert_vm_err {
    ($expr:expr, matches $pat:pat $(if $guard:expr)? $(,)?) => {
        match $expr {
            Err(err) => std::assert_matches!(err.kind, $pat $(if $guard)?),
            Ok(val) => panic!(
                "expected Err matching `{}`, got Ok({val:?})",
                stringify!($pat $(if $guard)?)
            ),
        }
    };
    ($expr:expr, $expected:expr $(,)?) => {
        match $expr {
            Err(err) => assert_eq!(&err.kind, &$expected),
            Ok(val) => panic!("expected Err({:?}), got Ok({val:?})", $expected),
        }
    };
}

#[cfg(test)]
pub(crate) use assert_vm_err;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbol;
    use crate::{ModuleId, Vm, val::function::BytecodeFunctionBuilder};

    #[test]
    fn arity_mismatch_is_readable() {
        let mut vm = Vm::new();
        let anon_fn = Val::BytecodeFunction(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        module: ModuleId::internal(symbol!("test")),
                        ..Default::default()
                    }
                    .build(),
                )
                .unwrap(),
        );
        let named_fn = Val::BytecodeFunction(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        module: ModuleId::internal(symbol!("test")),
                        name: Some(symbol!("add")),
                        parameters: vec![symbol!("a"), symbol!("b")],
                        ..Default::default()
                    }
                    .build(),
                )
                .unwrap(),
        );

        assert_eq!(
            VmError::from(VmErrorKind::ArityMismatch {
                func: anon_fn,
                expected: 0,
                actual: 1,
            })
            .formatted(&vm)
            .to_string(),
            "#<fn>: expected 0 arguments, got 1"
        );
        assert_eq!(
            VmError::from(VmErrorKind::ArityMismatch {
                func: anon_fn,
                expected: 1,
                actual: 0,
            })
            .formatted(&vm)
            .to_string(),
            "#<fn>: expected 1 argument, got 0"
        );
        assert_eq!(
            VmError::from(VmErrorKind::ArityMismatch {
                func: named_fn,
                expected: 2,
                actual: 3,
            })
            .formatted(&vm)
            .to_string(),
            "#<fn add>: expected 2 arguments, got 3"
        );
    }

    #[test]
    fn module_load_error_is_readable() {
        let err = VmErrorKind::ModuleLoadError {
            path: "lib/nope.tl".into(),
            error: Box::new(VmErrorKind::IoError(IoError::ReadFile {
                path: "lib/nope.tl".into(),
                kind: std::io::ErrorKind::NotFound,
            })),
        };
        assert_eq!(
            err.to_string(),
            "failed to load lib/nope.tl: could not read lib/nope.tl: entity not found"
        );
    }

    #[test]
    fn single_line_parse_error_displays_source_line_and_caret() {
        let mut vm = Vm::new();

        let err = vm.eval_str("(define m.x 1)").unwrap_err();
        assert_eq!(
            err.to_string(),
            "parse error: invalid define target\n  |\n1 | (define m.x 1)\n  |         ^^^"
        );

        let err = vm.eval_str("(define x 1)\n(define m.y 2)\n").unwrap_err();
        assert_eq!(
            err.to_string(),
            "parse error: invalid define target\n  |\n2 | (define m.y 2)\n  |         ^^^"
        );
    }

    #[test]
    fn multiline_parse_error_displays_spanning_caret() {
        let mut vm = Vm::new();
        let err = vm.eval_str("(if\n #true)").unwrap_err();
        assert_eq!(
            err.to_string(),
            "parse error: expected 2 or 3 arguments but got 1\n  |\n1 | / (if\n2 | |  #true)\n  | |_______^"
        );
    }

    #[test]
    fn crlf_parse_error_strips_carriage_return_in_snippet() {
        let mut vm = Vm::new();
        let err = vm
            .eval_str("(define x 1)\r\n(define m.y 2)\r\n")
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "parse error: invalid define target\n  |\n2 | (define m.y 2)\n  |         ^^^"
        );
    }

    #[test]
    fn unit_vm_error_kinds_display_expected_messages() {
        assert_eq!(VmErrorKind::DivisionByZero.to_string(), "division by zero");
        assert_eq!(VmErrorKind::HeapOverflow.to_string(), "heap overflow");
        assert_eq!(VmErrorKind::InvalidHandle.to_string(), "invalid handle");
        assert_eq!(
            VmErrorKind::BorrowConflict.to_string(),
            "value is already borrowed"
        );
    }

    #[test]
    fn index_out_of_bounds_displays_index_and_length() {
        assert_eq!(
            VmErrorKind::IndexOutOfBounds { index: 5, len: 3 }.to_string(),
            "index 5 out of bounds for length 3"
        );
    }

    #[test]
    fn invalid_value_formatted_resolves_heap_values() {
        let mut vm = Vm::new();
        let abc = vm.heap_mut().strings.insert(SmolStr::new("abc")).unwrap();
        let invalid_val_err = VmError::from(VmErrorKind::InvalidValue {
            expected: "integer string",
            actual: Val::String(abc),
        });
        assert_eq!(
            invalid_val_err.formatted(&vm).to_string(),
            r#"invalid value: expected integer string, got "abc""#
        );
    }

    #[test]
    fn invalid_value_unformatted_displays_handle_placeholder() {
        let mut vm = Vm::new();
        let abc = vm.heap_mut().strings.insert(SmolStr::new("abc")).unwrap();
        let invalid_val_err = VmError::from(VmErrorKind::InvalidValue {
            expected: "integer string",
            actual: Val::String(abc),
        });
        assert_eq!(
            invalid_val_err.to_string(),
            "invalid value: expected integer string, got #<string#0>"
        );
    }

    #[test]
    fn io_write_stdout_error_displays_os_reason() {
        assert_eq!(
            VmErrorKind::IoError(IoError::WriteStdout(std::io::ErrorKind::BrokenPipe)).to_string(),
            "could not write to stdout: broken pipe"
        );
    }

    #[test]
    fn io_write_file_error_displays_path_and_os_reason() {
        assert_eq!(
            VmErrorKind::IoError(IoError::WriteFile {
                path: std::path::PathBuf::from("out.md"),
                kind: std::io::ErrorKind::PermissionDenied,
            })
            .to_string(),
            "could not write out.md: permission denied"
        );
    }

    #[test]
    fn not_implemented_error_displays_feature_name() {
        assert_eq!(
            VmErrorKind::NotImplemented("closures").to_string(),
            "not implemented: closures"
        );
    }

    #[test]
    fn vm_error_displays_rust_style_stack_trace() {
        let mut vm = Vm::new();
        let math_mod = crate::ModuleId::file("lib/math.tl");
        vm.eval_str_in(math_mod.clone(), "(define (boom) (/ 1 0))")
            .unwrap();
        let boom_sym = symbol!("boom");
        let boom = vm.module(&math_mod).unwrap().get(&boom_sym).unwrap();
        vm.module_or_init(&crate::ModuleId::USER)
            .insert(boom_sym, boom);

        let err = vm
            .eval_str(
                "
                (define (make-caller x)
                  (define (call) (if x (boom) 0))
                  call)
                (define (outer) ((lambda () ((make-caller #true)))))
                (outer)
                ",
            )
            .unwrap_err();

        let expected = concat!(
            "division by zero\n",
            "stack trace:\n",
            "  0: #<native-fn />\n",
            "  1: #<fn boom> (lib/math.tl)\n",
            "  2: #<fn* call> (user)\n",
            "  3: #<fn> (user)\n",
            "  4: #<fn outer> (user)\n",
            "  5: #<fn> (user)",
        );
        assert_eq!(err.formatted(&vm).to_string(), expected);
        assert!(err.to_string().contains("#<fn#"));
    }

    #[test]
    fn empty_stack_trace_omits_trace_section() {
        let empty_err = VmError::from(VmErrorKind::DivisionByZero);
        assert_eq!(empty_err.to_string(), "division by zero");
        assert_eq!(StackTrace::default().to_string(), "");
    }

    #[test]
    fn moduleless_native_frame_displays_without_module_name() {
        fn noop(_: &mut crate::Heap, _: &[Val]) -> Result<Val, VmErrorKind> {
            Ok(Val::Nil)
        }
        static NATIVE: crate::val::function::NativeFunction =
            crate::val::function::NativeFunction::new("", noop, "");

        let native_err = VmError {
            kind: VmErrorKind::MissingArgument,
            stack_trace: StackTrace::new(vec![StackFrame {
                func: Val::NativeFunction(&NATIVE),
            }]),
        };
        assert_eq!(
            native_err.to_string(),
            "missing argument\nstack trace:\n  0: #<native-fn>"
        );
    }

    #[test]
    fn vm_error_formatted_resolves_long_interned_symbols() {
        let mut vm = Vm::new();
        let err = vm
            .eval_str("(define (very-long-caller-name) missing-very-long-symbol)\n(very-long-caller-name)")
            .unwrap_err();

        assert_eq!(
            err.formatted(&vm).to_string(),
            concat!(
                "symbol `missing-very-long-symbol` not found in module user\n",
                "stack trace:\n",
                "  0: #<fn very-long-caller-name> (user)\n",
                "  1: #<fn> (user)",
            )
        );
        assert!(err.to_string().contains("#<symbol#"));
        assert!(err.to_string().contains("#<fn#"));
    }
}
