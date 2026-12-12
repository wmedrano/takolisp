use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};
use smol_str::SmolStr;

use crate::{
    compiler::CompilerError,
    val::{BorrowError, BorrowMutError, Symbol, Val},
};

#[derive(Debug, PartialEq)]
pub struct VmError {
    pub kind: VmErrorKind,
    pub stack_trace: StackTrace,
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
}

#[derive(Debug, PartialEq)]
pub struct StackFrame {
    pub func: Val,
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
        self.kind.fmt(f)
    }
}

impl std::error::Error for VmError {}

#[non_exhaustive]
#[derive(Debug, PartialEq)]
pub enum VmErrorKind {
    StackUnderflow,
    StackOverflow,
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

impl std::fmt::Display for VmErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VmErrorKind::StackUnderflow => f.write_str("stack underflow"),
            VmErrorKind::StackOverflow => f.write_str("stack overflow"),
            VmErrorKind::NotCallable(val) => write!(f, "value is not callable: {val}"),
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
                write!(f, "{func}: expected {expected} {noun}, got {actual}")
            }
            VmErrorKind::IntegerOverflow => f.write_str("integer overflow"),
            VmErrorKind::DivisionByZero => f.write_str("division by zero"),
            VmErrorKind::IndexOutOfBounds { index, len } => {
                write!(f, "index {index} out of bounds for length {len}")
            }
            VmErrorKind::InvalidValue { expected, actual } => {
                write!(f, "invalid value: expected {expected}, got {actual}")
            }
            VmErrorKind::BorrowConflict => f.write_str("value is already borrowed"),
            VmErrorKind::InvalidType { expected, actual } => {
                write!(f, "invalid type: expected {expected}, got {actual}")
            }
            VmErrorKind::ModuleNotFound(id) => write!(f, "module not found: {id}"),
            VmErrorKind::ImportNotFound { module, alias } => {
                write!(f, "no import named `{alias}` in module {module}")
            }
            VmErrorKind::ImportNotAtTopLevel => f.write_str("import is only allowed at top level"),
            VmErrorKind::ImportAliasConflict {
                alias,
                existing,
                new,
            } => write!(
                f,
                "import alias `{alias}` is already bound to {existing}, cannot rebind to {new}"
            ),
            VmErrorKind::SymbolNotFound { module, name } => {
                write!(f, "symbol `{name}` not found in module {module}")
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
                write!(f, "failed to load {}: {error}", path.display())
            }
            VmErrorKind::NotImplemented(what) => write!(f, "not implemented: {what}"),
        }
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
            CompilerError::NotImplemented(what) => VmErrorKind::NotImplemented(what),
        }
    }
}

impl From<BorrowError> for VmErrorKind {
    fn from(_: BorrowError) -> Self {
        VmErrorKind::BorrowConflict
    }
}

impl From<BorrowMutError> for VmErrorKind {
    fn from(_: BorrowMutError) -> Self {
        VmErrorKind::BorrowConflict
    }
}

#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IoError {
    ReadFile {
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
    use crate::val::function::BytecodeFunctionBuilder;

    #[test]
    fn arity_mismatch_is_readable() {
        let anon_fn = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                module: crate::ModuleId::internal("test"),
                ..Default::default()
            }
            .build()
            .into(),
        );
        let named_fn = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                module: crate::ModuleId::internal("test"),
                name: Some("add".into()),
                parameters: vec!["a".into(), "b".into()],
                ..Default::default()
            }
            .build()
            .into(),
        );

        assert_eq!(
            VmErrorKind::ArityMismatch {
                func: anon_fn.clone(),
                expected: 0,
                actual: 1,
            }
            .to_string(),
            "#<fn>: expected 0 arguments, got 1"
        );
        assert_eq!(
            VmErrorKind::ArityMismatch {
                func: anon_fn,
                expected: 1,
                actual: 0,
            }
            .to_string(),
            "#<fn>: expected 1 argument, got 0"
        );
        assert_eq!(
            VmErrorKind::ArityMismatch {
                func: named_fn,
                expected: 2,
                actual: 3,
            }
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
    fn parse_error_displays_source_line_and_caret() {
        let mut vm = crate::Vm::new();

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

        let err = vm.eval_str("(if\n #true)").unwrap_err();
        assert_eq!(
            err.to_string(),
            "parse error: expected 2 or 3 arguments but got 1\n  |\n1 | / (if\n2 | |  #true)\n  | |_______^"
        );

        let err = vm
            .eval_str("(define x 1)\r\n(define m.y 2)\r\n")
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "parse error: invalid define target\n  |\n2 | (define m.y 2)\n  |         ^^^"
        );
    }

    #[test]
    fn builtin_errors_display_readably() {
        assert_eq!(VmErrorKind::DivisionByZero.to_string(), "division by zero");
        assert_eq!(
            VmErrorKind::IndexOutOfBounds { index: 5, len: 3 }.to_string(),
            "index 5 out of bounds for length 3"
        );
        assert_eq!(
            VmErrorKind::InvalidValue {
                expected: "integer string",
                actual: Val::String("abc".into()),
            }
            .to_string(),
            r#"invalid value: expected integer string, got "abc""#
        );
        assert_eq!(
            VmErrorKind::BorrowConflict.to_string(),
            "value is already borrowed"
        );
        assert_eq!(
            VmErrorKind::IoError(IoError::WriteStdout(std::io::ErrorKind::BrokenPipe)).to_string(),
            "could not write to stdout: broken pipe"
        );
        assert_eq!(
            VmErrorKind::NotImplemented("closures").to_string(),
            "not implemented: closures"
        );
    }
}
