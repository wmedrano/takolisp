use std::collections::HashSet;

use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};
use smol_str::SmolStr;

pub mod function;
pub mod shared;

#[cfg(test)]
use function::BytecodeFunctionBuilder;
use function::{BytecodeFunction, NativeFunction};
pub use shared::{BorrowError, BorrowMutError, Shared, SharedMut, SharedRef, SharedRefMut};

use crate::val::function::ClosureFunction;

/// Contains a value from the Vm.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Val {
    #[default]
    Nil,
    Undefined,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(Shared<str>),
    Symbol(Symbol),
    Pair(SharedMut<Pair>),
    Vec(SharedMut<Vec<Val>>),
    NativeFunction(&'static NativeFunction),
    BytecodeFunction(Shared<BytecodeFunction>),
    ClosureFunction(Shared<ClosureFunction>),
}

/// A mutable cons cell holding `car` and `cdr` values.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub car: Val,
    pub cdr: Val,
}

impl Pair {
    pub fn new(car: Val, cdr: Val) -> Self {
        Self { car, cdr }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Symbol(pub(crate) SmolStr);

impl From<&str> for Symbol {
    fn from(s: &str) -> Symbol {
        Symbol(s.into())
    }
}

impl std::fmt::Display for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Val {
    pub fn pair(car: Val, cdr: Val) -> Self {
        Val::Pair(SharedMut::new(Pair::new(car, cdr)))
    }

    pub fn list<I>(items: I) -> Self
    where
        I: IntoIterator<Item = Val>,
        I::IntoIter: DoubleEndedIterator,
    {
        items
            .into_iter()
            .rev()
            .fold(Val::Nil, |cdr, car| Val::pair(car, cdr))
    }

    pub fn is_falsey(&self) -> bool {
        matches!(self, Val::Bool(false))
    }

    fn display(&self, f: &mut std::fmt::Formatter<'_>, max_depth: usize) -> std::fmt::Result {
        match self {
            Val::Nil => f.write_str("nil"),
            Val::Undefined => f.write_str("#<undefined>"),
            Val::Bool(true) => f.write_str("#true"),
            Val::Bool(false) => f.write_str("#false"),
            Val::Int(n) => write!(f, "{n}"),
            Val::Float(n) => write!(f, "{n}"),
            Val::String(s) => write!(f, "{s:?}"),
            Val::Symbol(sym) => write!(f, "{sym}"),
            Val::Pair(pair) => {
                if max_depth == 0 {
                    return f.write_str("(...)");
                }
                f.write_str("(")?;
                let mut seen = HashSet::new();
                let mut current = pair.clone();
                loop {
                    seen.insert(SharedMut::ptr_addr(&current));
                    let Ok(borrowed) = current.try_borrow() else {
                        f.write_str("<borrowed>)")?;
                        return Ok(());
                    };
                    borrowed.car.display(f, max_depth - 1)?;
                    let next = borrowed.cdr.clone();
                    drop(borrowed);
                    match next {
                        Val::Nil => break,
                        Val::Pair(next_pair) => {
                            if seen.contains(&SharedMut::ptr_addr(&next_pair)) {
                                f.write_str(" . (...)")?;
                                break;
                            }
                            f.write_str(" ")?;
                            current = next_pair;
                        }
                        other => {
                            f.write_str(" . ")?;
                            other.display(f, max_depth - 1)?;
                            break;
                        }
                    }
                }
                f.write_str(")")
            }
            Val::Vec(items) => {
                let Ok(items) = items.try_borrow() else {
                    return f.write_str("(vec <borrowed>)");
                };
                if items.is_empty() {
                    return f.write_str("(vec)");
                }
                if max_depth == 0 {
                    return f.write_str("(vec ...)");
                }
                f.write_str("(vec")?;
                for item in items.iter() {
                    f.write_str(" ")?;
                    item.display(f, max_depth - 1)?;
                }
                f.write_str(")")
            }
            Val::NativeFunction(_) => f.write_str("#<native-fn>"),
            Val::BytecodeFunction(func) => match func.name() {
                Some(name) => write!(f, "#<fn {name}>"),
                None => f.write_str("#<fn>"),
            },
            Val::ClosureFunction(func) => match func.bytecode.name() {
                Some(name) => write!(f, "#<fn* {name}>"),
                None => f.write_str("#<fn*>"),
            },
        }
    }
}

impl std::fmt::Display for Val {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let max_depth = 10;
        self.display(f, max_depth)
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
mod tests {
    use super::*;

    #[test]
    fn false_bool_is_falsey() {
        assert!(Val::Bool(false).is_falsey());
    }

    #[test]
    fn non_false_values_are_not_falsey() {
        assert!(!Val::Bool(true).is_falsey());
        assert!(!Val::Nil.is_falsey());
        assert!(!Val::Int(0).is_falsey());
        assert!(!Val::Float(0.0).is_falsey());
        assert!(!Val::String(Shared::default()).is_falsey());
        assert!(!Val::Symbol("false".into()).is_falsey());
        assert!(!Val::pair(Val::Bool(false), Val::Nil).is_falsey());
        assert!(!Val::Vec(vec![].into()).is_falsey());
    }

    #[test]
    fn primitives_display_as_lisp_literals() {
        assert_eq!(Val::Nil.to_string(), "nil");
        assert_eq!(Val::Undefined.to_string(), "#<undefined>");
        assert_eq!(Val::Bool(true).to_string(), "#true");
        assert_eq!(Val::Bool(false).to_string(), "#false");
        assert_eq!(Val::Int(-42).to_string(), "-42");
        assert_eq!(Val::Float(3.5).to_string(), "3.5");
        assert_eq!(Val::String("a\nb".into()).to_string(), r#""a\nb""#);
        assert_eq!(Val::Symbol("foo".into()).to_string(), "foo");
    }

    #[test]
    fn functions_display_with_tag_and_optional_name() {
        fn noop(_: &[Val]) -> Result<Val, VmErrorKind> {
            Ok(Val::Nil)
        }
        static NATIVE: NativeFunction = NativeFunction::new(noop, "");
        assert_eq!(Val::NativeFunction(&NATIVE).to_string(), "#<native-fn>");

        let named_fn = BytecodeFunctionBuilder {
            module: crate::ModuleId::internal("test"),
            name: Some("add".into()),
            ..Default::default()
        }
        .build();
        assert_eq!(
            Val::BytecodeFunction(named_fn.into()).to_string(),
            "#<fn add>"
        );

        let anon_fn = BytecodeFunctionBuilder {
            module: crate::ModuleId::internal("test"),
            ..Default::default()
        }
        .build();
        assert_eq!(Val::BytecodeFunction(anon_fn.into()).to_string(), "#<fn>");

        let mut vm = crate::Vm::new();
        let named_closure = vm
            .eval_str("(define (make x) (define (add y) (+ x y)) add) (make 1)")
            .unwrap();
        assert_eq!(named_closure.to_string(), "#<fn* add>");

        let anon_closure = vm
            .eval_str("((lambda (x) (lambda (y) (+ x y))) 1)")
            .unwrap();
        assert_eq!(anon_closure.to_string(), "#<fn*>");
    }

    #[test]
    fn proper_and_dotted_pairs_display_as_lisp_lists() {
        assert_eq!(Val::list([]).to_string(), "nil");
        assert_eq!(Val::list([Val::Int(1)]).to_string(), "(1)");
        assert_eq!(
            Val::list([Val::Int(1), Val::Int(2), Val::Int(3)]).to_string(),
            "(1 2 3)"
        );
        assert_eq!(Val::pair(Val::Int(1), Val::Int(2)).to_string(), "(1 . 2)");
        assert_eq!(
            Val::pair(Val::Int(1), Val::pair(Val::Int(2), Val::Int(3))).to_string(),
            "(1 2 . 3)"
        );
        assert_eq!(
            Val::list([
                Val::list([Val::Int(1), Val::Int(2)]),
                Val::pair(Val::Int(3), Val::Int(4)),
            ])
            .to_string(),
            "((1 2) (3 . 4))"
        );
    }

    #[test]
    fn shared_non_cyclic_pairs_display_without_truncation() {
        let shared = Val::list([Val::Int(1)]);
        assert_eq!(Val::list([shared.clone(), shared]).to_string(), "((1) (1))");
    }

    #[test]
    fn deeply_nested_and_cyclic_pairs_truncate_with_ellipsis() {
        let mut deep = Val::Int(1);
        for _ in 0..100 {
            deep = Val::pair(deep, Val::Nil);
        }
        assert!(deep.to_string().contains("(...)"));

        let self_cdr = SharedMut::new(Pair::new(Val::Int(1), Val::Nil));
        self_cdr.borrow_mut().cdr = Val::Pair(self_cdr.clone());
        assert_eq!(Val::Pair(self_cdr).to_string(), "(1 . (...))");

        let second = SharedMut::new(Pair::new(Val::Int(2), Val::Nil));
        let first = SharedMut::new(Pair::new(Val::Int(1), Val::Pair(second.clone())));
        second.borrow_mut().cdr = Val::Pair(first.clone());
        assert_eq!(Val::Pair(first).to_string(), "(1 2 . (...))");
    }

    #[test]
    fn mutably_borrowed_pair_displays_without_panicking() {
        let pair = SharedMut::new(Pair::new(Val::Int(1), Val::Nil));
        let val = Val::Pair(pair.clone());
        let _guard = pair.borrow_mut();

        assert_eq!(val.to_string(), "(<borrowed>)");
    }

    #[test]
    fn vecs_display_with_vec_constructor() {
        let empty = Val::Vec(vec![].into());
        let nested = Val::Vec(
            vec![
                Val::Int(1),
                Val::Vec(vec![Val::Int(2), Val::Vec(vec![Val::Int(3)].into())].into()),
            ]
            .into(),
        );

        assert_eq!(empty.to_string(), "(vec)");
        assert_eq!(nested.to_string(), "(vec 1 (vec 2 (vec 3)))");
    }

    #[test]
    fn nested_vecs_beyond_max_depth_truncate_with_ellipsis() {
        let mut deep = Val::Int(1);
        for _ in 0..100 {
            deep = Val::Vec(vec![deep].into());
        }

        assert!(deep.to_string().contains("(vec ...)"));
    }

    #[test]
    fn mutably_borrowed_vec_displays_without_panicking() {
        let items = SharedMut::new(vec![Val::Int(1)]);
        let val = Val::Vec(items.clone());
        let _guard = items.borrow_mut();

        assert_eq!(val.to_string(), "(vec <borrowed>)");
    }

    #[test]
    fn cloned_vals_share_underlying_allocations() {
        let s1 = Val::String("hello".into());
        let s2 = s1.clone();
        let (Val::String(a), Val::String(b)) = (&s1, &s2) else {
            unreachable!();
        };
        assert!(Shared::ptr_eq(a, b));

        let v1 = Val::Vec(vec![Val::Int(1)].into());
        let v2 = v1.clone();
        let (Val::Vec(va), Val::Vec(vb)) = (&v1, &v2) else {
            unreachable!();
        };
        assert!(SharedMut::ptr_eq(va, vb));
        va.borrow_mut().push(Val::Int(2));
        assert_eq!(&*vb.borrow(), &[Val::Int(1), Val::Int(2)]);

        let p1 = Val::pair(Val::Int(1), Val::Int(2));
        let p2 = p1.clone();
        let (Val::Pair(pa), Val::Pair(pb)) = (&p1, &p2) else {
            unreachable!();
        };
        assert!(SharedMut::ptr_eq(pa, pb));
        pa.borrow_mut().car = Val::Int(10);
        assert_eq!(pb.borrow().car, Val::Int(10));

        let f1 = Val::BytecodeFunction(
            BytecodeFunctionBuilder {
                module: crate::ModuleId::internal("test"),
                name: Some("f".into()),
                ..Default::default()
            }
            .build()
            .into(),
        );
        let f2 = f1.clone();
        let (Val::BytecodeFunction(fa), Val::BytecodeFunction(fb)) = (&f1, &f2) else {
            unreachable!();
        };
        assert!(Shared::ptr_eq(fa, fb));
    }
}

#[cfg(test)]
mod error_display_tests {
    use super::*;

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
