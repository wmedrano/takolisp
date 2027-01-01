use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};
use smol_str::SmolStr;

use crate::{
    Heap, InvalidHandle, ModuleSource, SlabOverflow, Vm,
    compiler::CompilerError,
    val::{Symbol, SymbolTable, Val, ValRepr},
};

#[derive(Debug, PartialEq)]
pub struct VmError {
    pub kind: VmErrorKind,
    pub stack_trace: StackTrace,
}

impl VmError {
    pub fn formatted<'a>(&'a self, vm: &'a Vm) -> FormattedVmError<'a> {
        FormattedVmError {
            err: self,
            vm,
            color: false,
        }
    }

    fn fmt_with(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        vm: Option<&Vm>,
        color: bool,
    ) -> std::fmt::Result {
        self.kind.fmt_with(f, vm, color)?;
        if !self.stack_trace.is_empty() {
            f.write_str("\n")?;
            self.stack_trace.fmt_with(f, vm, color)?;
        }
        Ok(())
    }
}

/// Formats a [`VmError`] using context from a [`Vm`].
#[derive(Clone, Copy)]
pub struct FormattedVmError<'a> {
    err: &'a VmError,
    vm: &'a Vm,
    color: bool,
}

impl FormattedVmError<'_> {
    /// Enables or disables ANSI color codes in the formatted output.
    pub fn with_color(mut self, color: bool) -> Self {
        self.color = color;
        self
    }
}

impl std::fmt::Display for FormattedVmError<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.err.fmt_with(f, Some(self.vm), self.color)
    }
}

pub(crate) trait OptionExt: Sized {
    type Item;

    fn ok_or_cold<E>(self, f: impl FnOnce() -> E) -> Result<Self::Item, E>;

    #[inline]
    fn ok_or_underflow(self) -> Result<Self::Item, Box<VmErrorKind>> {
        self.ok_or_cold(VmErrorKind::stack_underflow)
    }
}

impl<T> OptionExt for Option<T> {
    type Item = T;

    #[inline]
    fn ok_or_cold<E>(self, f: impl FnOnce() -> E) -> Result<T, E> {
        self.ok_or_else(|| {
            std::hint::cold_path();
            f()
        })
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

    fn fmt_with(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        vm: Option<&Vm>,
        color: bool,
    ) -> std::fmt::Result {
        if self.frames.is_empty() {
            return Ok(());
        }
        let s = Style(color);
        write!(f, "{}stack trace:{}", s.dim(), s.reset())?;
        for (idx, frame) in self.frames.iter().enumerate() {
            write!(f, "\n  {}{idx}:{} ", s.dim(), s.reset())?;
            frame.fmt_with(f, vm, color)?;
        }
        Ok(())
    }
}

impl std::fmt::Display for StackTrace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_with(f, None, false)
    }
}

#[derive(Debug, PartialEq)]
pub struct StackFrame {
    pub func: Val,
}

impl StackFrame {
    pub fn module<'a>(&self, heap: &'a Heap) -> Option<&'a ModuleSource> {
        let module_handle = match self.func.repr() {
            ValRepr::BytecodeFunction(handle) => {
                heap.bytecode_functions.get(handle).ok()?.module_handle()
            }
            ValRepr::ClosureFunction(handle) => {
                let closure = heap.closure_functions.get(handle).ok()?;
                heap.bytecode_functions
                    .get(closure.bytecode)
                    .ok()?
                    .module_handle()
            }
            _ => return None,
        };
        heap.modules.get(module_handle).map(crate::Module::source)
    }

    fn fmt_with(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        vm: Option<&Vm>,
        color: bool,
    ) -> std::fmt::Result {
        let heap = vm.map(Vm::heap);
        let s = Style(color);
        f.write_str(s.bold())?;
        self.func.fmt_display(f, heap)?;
        f.write_str(s.reset())?;
        if let Some(heap) = heap
            && let Some(module) = self.module(heap)
        {
            write!(f, " {}(", s.cyan())?;
            module.fmt_with(f, Some(&heap.symbols))?;
            write!(f, "){}", s.reset())?;
        }
        Ok(())
    }
}

impl std::fmt::Display for StackFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_with(f, None, false)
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
        self.fmt_with(f, None, false)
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
    ModuleNotFound(Option<ModuleSource>),
    ImportNotFound {
        module: ModuleSource,
        alias: Symbol,
    },
    DefineNotAtTopLevel,
    ImportNotAtTopLevel,
    ImportAliasConflict {
        alias: Symbol,
        existing: ModuleSource,
        new: ModuleSource,
    },
    SymbolNotFound {
        module: ModuleSource,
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
    InvalidBytecode,
    NotImplemented(&'static str),
}

impl VmErrorKind {
    #[cold]
    #[inline(never)]
    pub(crate) fn boxed(self) -> Box<VmErrorKind> {
        Box::new(self)
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn stack_underflow() -> Box<VmErrorKind> {
        Box::new(VmErrorKind::StackUnderflow)
    }

    fn fmt_with(
        &self,
        f: &mut std::fmt::Formatter<'_>,
        vm: Option<&Vm>,
        color: bool,
    ) -> std::fmt::Result {
        let s = Style(color);
        match self {
            VmErrorKind::StackUnderflow => f.write_str("stack underflow"),
            VmErrorKind::StackOverflow => f.write_str("stack overflow"),
            VmErrorKind::HeapOverflow => f.write_str("heap overflow"),
            VmErrorKind::InvalidHandle => f.write_str("invalid handle"),
            VmErrorKind::NotCallable(val) => {
                write!(f, "value is not callable: {}", s.yellow())?;
                val.fmt_display(f, vm.map(Vm::heap))?;
                f.write_str(s.reset())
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
                f.write_str(s.bold())?;
                func.fmt_display(f, vm.map(Vm::heap))?;
                write!(
                    f,
                    "{}: expected {}{expected}{} {noun}, got {}{actual}{}",
                    s.reset(),
                    s.yellow(),
                    s.reset(),
                    s.yellow(),
                    s.reset()
                )
            }
            VmErrorKind::IntegerOverflow => f.write_str("integer overflow"),
            VmErrorKind::DivisionByZero => f.write_str("division by zero"),
            VmErrorKind::IndexOutOfBounds { index, len } => {
                write!(
                    f,
                    "index {}{index}{} out of bounds for length {}{len}{}",
                    s.yellow(),
                    s.reset(),
                    s.yellow(),
                    s.reset()
                )
            }
            VmErrorKind::InvalidValue { expected, actual } => {
                write!(
                    f,
                    "invalid value: expected {}{expected}{}, got {}",
                    s.yellow(),
                    s.reset(),
                    s.yellow()
                )?;
                actual.fmt_display(f, vm.map(Vm::heap))?;
                f.write_str(s.reset())
            }
            VmErrorKind::BorrowConflict => f.write_str("value is already borrowed"),
            VmErrorKind::InvalidType { expected, actual } => {
                write!(
                    f,
                    "invalid type: expected {}{expected}{}, got {}",
                    s.yellow(),
                    s.reset(),
                    s.yellow()
                )?;
                actual.fmt_display(f, vm.map(Vm::heap))?;
                f.write_str(s.reset())
            }
            VmErrorKind::ModuleNotFound(id) => match id {
                Some(id) => {
                    write!(f, "module not found: {}", s.cyan())?;
                    id.fmt_with(f, vm.map(|v| &v.heap().symbols))?;
                    f.write_str(s.reset())
                }
                None => f.write_str("module not found"),
            },
            VmErrorKind::ImportNotFound { module, alias } => {
                let symbols = vm.map(|v| &v.heap().symbols);
                write!(f, "no import named {}", s.yellow())?;
                fmt_symbol(f, *alias, symbols)?;
                write!(f, "{} in module {}", s.reset(), s.cyan())?;
                module.fmt_with(f, symbols)?;
                f.write_str(s.reset())
            }
            VmErrorKind::DefineNotAtTopLevel => f.write_str("define is only allowed at top level"),
            VmErrorKind::ImportNotAtTopLevel => f.write_str("import is only allowed at top level"),
            VmErrorKind::ImportAliasConflict {
                alias,
                existing,
                new,
            } => {
                let symbols = vm.map(|v| &v.heap().symbols);
                write!(f, "import alias {}", s.yellow())?;
                fmt_symbol(f, *alias, symbols)?;
                write!(f, "{} is already bound to {}", s.reset(), s.cyan())?;
                existing.fmt_with(f, symbols)?;
                write!(f, "{}, cannot rebind to {}", s.reset(), s.cyan())?;
                new.fmt_with(f, symbols)?;
                f.write_str(s.reset())
            }
            VmErrorKind::SymbolNotFound { module, name } => {
                let symbols = vm.map(|v| &v.heap().symbols);
                write!(f, "symbol {}", s.yellow())?;
                fmt_symbol(f, *name, symbols)?;
                write!(f, "{} not found in module {}", s.reset(), s.cyan())?;
                module.fmt_with(f, symbols)?;
                f.write_str(s.reset())
            }
            VmErrorKind::ParseError { source, error } => {
                let title = format!("parse error: {}", error.kind());
                format_source_span(f, source, error.span(), &title, color)
            }
            VmErrorKind::IoError(err) => err.fmt_with(f, color),
            VmErrorKind::CircularImport(path) => {
                write!(
                    f,
                    "circular import of {}{}{}",
                    s.cyan(),
                    path.display(),
                    s.reset()
                )
            }
            VmErrorKind::ModuleLoadError { path, error } => {
                write!(
                    f,
                    "failed to load {}{}{}: ",
                    s.cyan(),
                    path.display(),
                    s.reset()
                )?;
                error.fmt_with(f, vm, color)
            }
            VmErrorKind::InvalidBytecode => {
                write!(f, "invalid bytecode")
            }
            VmErrorKind::NotImplemented(feature) => write!(f, "not implemented: {feature}"),
        }
    }
}

#[derive(Clone, Copy)]
struct Style(bool);

impl Style {
    fn reset(self) -> &'static str {
        if self.0 { "\x1b[0m" } else { "" }
    }

    fn bold(self) -> &'static str {
        if self.0 { "\x1b[1m" } else { "" }
    }

    fn dim(self) -> &'static str {
        if self.0 { "\x1b[2m" } else { "" }
    }

    fn yellow(self) -> &'static str {
        if self.0 { "\x1b[33m" } else { "" }
    }

    fn cyan(self) -> &'static str {
        if self.0 { "\x1b[36m" } else { "" }
    }
}

fn fmt_symbol(
    f: &mut std::fmt::Formatter<'_>,
    symbol: Symbol,
    symbols: Option<&SymbolTable>,
) -> std::fmt::Result {
    match symbols.and_then(|table| table.resolve(&symbol)) {
        Some(s) => f.write_str(s),
        None => std::fmt::Display::fmt(&symbol, f),
    }
}

impl std::fmt::Display for VmErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_with(f, None, false)
    }
}

impl std::error::Error for VmErrorKind {}

impl From<CompilerError> for VmErrorKind {
    fn from(err: CompilerError) -> Self {
        match err {
            CompilerError::ModuleNotFound(id) => VmErrorKind::ModuleNotFound(Some(id)),
            CompilerError::ImportNotFound { module, alias } => {
                VmErrorKind::ImportNotFound { module, alias }
            }
            CompilerError::DefineNotAtTopLevel => VmErrorKind::DefineNotAtTopLevel,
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

impl From<SlabOverflow> for Box<VmErrorKind> {
    #[cold]
    #[inline(never)]
    fn from(err: SlabOverflow) -> Self {
        Box::new(VmErrorKind::from(err))
    }
}

impl From<InvalidHandle> for VmErrorKind {
    fn from(_: InvalidHandle) -> Self {
        VmErrorKind::InvalidHandle
    }
}

impl From<InvalidHandle> for Box<VmErrorKind> {
    #[cold]
    #[inline(never)]
    fn from(err: InvalidHandle) -> Self {
        Box::new(VmErrorKind::from(err))
    }
}

impl From<CompilerError> for Box<VmErrorKind> {
    #[cold]
    #[inline(never)]
    fn from(err: CompilerError) -> Self {
        Box::new(VmErrorKind::from(err))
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
    CreateDir {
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

impl From<IoError> for Box<VmErrorKind> {
    #[cold]
    #[inline(never)]
    fn from(err: IoError) -> Self {
        Box::new(VmErrorKind::from(err))
    }
}

impl IoError {
    fn fmt_with(&self, f: &mut std::fmt::Formatter<'_>, color: bool) -> std::fmt::Result {
        let s = Style(color);
        match self {
            IoError::ReadFile { path, kind } => {
                write!(
                    f,
                    "could not read {}{}{}: {kind}",
                    s.cyan(),
                    path.display(),
                    s.reset()
                )
            }
            IoError::WriteFile { path, kind } => {
                write!(
                    f,
                    "could not write {}{}{}: {kind}",
                    s.cyan(),
                    path.display(),
                    s.reset()
                )
            }
            IoError::CreateDir { path, kind } => {
                write!(
                    f,
                    "could not create directory {}{}{}: {kind}",
                    s.cyan(),
                    path.display(),
                    s.reset()
                )
            }
            IoError::WriteStdout(kind) => write!(f, "could not write to stdout: {kind}"),
        }
    }
}

impl std::fmt::Display for IoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.fmt_with(f, false)
    }
}

fn format_source_span(
    f: &mut std::fmt::Formatter<'_>,
    source: &str,
    span: crate::tokenizer::Span,
    title: &str,
    color: bool,
) -> std::fmt::Result {
    let start = source.floor_char_boundary(span.start.min(source.len()));
    let end = source.ceil_char_boundary(span.end.clamp(start, source.len()));
    let report = &[Level::ERROR
        .no_name()
        .primary_title(title)
        .element(Snippet::source(source).annotation(AnnotationKind::Primary.span(start..end)))];
    let renderer = if color {
        Renderer::styled()
    } else {
        Renderer::plain()
    };
    f.write_str(&renderer.render(report))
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
    use crate::{Vm, val::function::BytecodeFunctionBuilder};

    #[test]
    fn arity_mismatch_is_readable() {
        let mut vm = Vm::new();
        let global_module = vm.heap.modules.global_module();
        let anon_fn = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(BytecodeFunctionBuilder::new(global_module).build())
                .unwrap(),
        );
        let named_fn = Val::bytecode_function(
            vm.heap_mut()
                .bytecode_functions
                .insert(
                    BytecodeFunctionBuilder {
                        name: Some(symbol!("add")),
                        parameters: vec![symbol!("a"), symbol!("b")],
                        ..BytecodeFunctionBuilder::new(global_module)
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
    fn invalid_value_formatted_resolves_heap_values() {
        let mut vm = Vm::new();
        let abc = vm.heap_mut().strings.insert(SmolStr::new("abc")).unwrap();
        let invalid_val_err = VmError::from(VmErrorKind::InvalidValue {
            expected: "integer string",
            actual: Val::string(abc),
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
            actual: Val::string(abc),
        });
        assert_eq!(
            invalid_val_err.to_string(),
            "invalid value: expected integer string, got #<string#0>"
        );
    }

    #[test]
    fn vm_error_displays_rust_style_stack_trace() {
        let mut vm = Vm::new();
        let math_mod = crate::ModuleSource::file("lib/math.tl");
        vm.eval_str_in(&math_mod, "(define (boom) (/ 1 0))")
            .unwrap();
        let boom = vm.get(&math_mod, "boom").unwrap();
        vm.define(&crate::ModuleSource::USER, "boom", boom);

        let err = vm
            .eval_str(
                "
                (define (make-caller x)
                  (lambda () (if x (boom) 0)))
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
            "  2: #<fn*> (user)\n",
            "  3: #<fn> (user)\n",
            "  4: #<fn outer> (user)\n",
            "  5: #<fn> (user)",
        );
        assert_eq!(err.formatted(&vm).to_string(), expected);
        assert!(err.to_string().contains("#<fn#"));
    }

    #[test]
    fn moduleless_native_frame_displays_without_module_name() {
        fn noop(_: &mut crate::Heap, _: &[Val]) -> Result<Val, Box<VmErrorKind>> {
            Ok(Val::NIL)
        }
        static NATIVE: crate::val::function::NativeFunction =
            crate::val::function::NativeFunction::new("", noop, "");

        let native_err = VmError {
            kind: VmErrorKind::MissingArgument,
            stack_trace: StackTrace::new(vec![StackFrame {
                func: Val::native_function(&NATIVE),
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
                "symbol missing-very-long-symbol not found in module user\n",
                "stack trace:\n",
                "  0: #<fn very-long-caller-name> (user)\n",
                "  1: #<fn> (user)",
            )
        );
        assert!(err.to_string().contains("#<symbol#"));
        assert!(err.to_string().contains("#<fn#"));
    }

    #[test]
    fn formatted_with_color_styles_parse_error_and_stack_trace() {
        let mut vm = Vm::new();

        let parse_err = vm.eval_str("(define m.x 1)").unwrap_err();
        let plain_parse = parse_err.formatted(&vm).with_color(false).to_string();
        let colored_parse = parse_err.formatted(&vm).with_color(true).to_string();
        assert!(!plain_parse.contains('\x1b'));
        assert!(colored_parse.contains('\x1b'));
        assert!(colored_parse.contains("parse error: invalid define target"));

        let runtime_err = vm
            .eval_str("(define (boom) missing-symbol)\n(boom)")
            .unwrap_err();
        let colored_runtime = runtime_err.formatted(&vm).with_color(true).to_string();
        assert!(colored_runtime.contains("\x1b[33mmissing-symbol\x1b[0m"));
        assert!(colored_runtime.contains("\x1b[36muser\x1b[0m"));
        assert!(colored_runtime.contains("\x1b[2mstack trace:\x1b[0m"));
        assert!(colored_runtime.contains("\x1b[1m#<fn boom>\x1b[0m"));
        assert!(colored_runtime.contains("\x1b[36m(user)\x1b[0m"));
    }
}
