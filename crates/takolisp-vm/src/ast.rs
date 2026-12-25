use std::path::Path;

use crate::{
    Heap, ModuleSource,
    reader::{Atom, Reader, ReaderErrorKind},
    tokenizer::{Span, Token},
    val::{Symbol, Val},
};

/// An abstract syntax tree that can be converted into executable bytecode.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Ast {
    /// The span of the Ast within its source code.
    pub(crate) span: Span,
    /// The data for the Ast node.
    pub(crate) kind: AstKind,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AstKind {
    Const(Val),
    Eval {
        func: Box<Ast>,
        args: Vec<Ast>,
    },
    Define {
        name: Symbol,
        value: Box<Ast>,
    },
    Set {
        name: Symbol,
        value: Box<Ast>,
    },
    Lookup {
        module_alias: Option<Symbol>,
        name: Symbol,
    },
    Begin(Vec<Ast>),
    And(Vec<Ast>),
    Or(Vec<Ast>),
    TopLevel(Vec<Ast>),
    If {
        pred: Box<Ast>,
        then_branch: Box<Ast>,
        else_branch: Option<Box<Ast>>,
    },
    When {
        pred: Box<Ast>,
        body: Vec<Ast>,
    },
    While {
        pred: Box<Ast>,
        body: Vec<Ast>,
    },
    Lambda {
        name: Option<Symbol>,
        parameters: Vec<Symbol>,
        body: Vec<Ast>,
    },
    Let {
        bindings: Vec<(Symbol, Ast)>,
        body: Vec<Ast>,
    },
    Import {
        module: ModuleSource,
        alias: Symbol,
    },
}

impl Default for AstKind {
    fn default() -> AstKind {
        AstKind::Const(Val::Nil)
    }
}

impl Ast {
    pub(crate) fn parse_in(
        module: ModuleSource,
        source: &str,
        heap: &mut Heap,
    ) -> Result<Ast, AstBuilderError> {
        let mut asts = Vec::new();
        for ast_res in AstBuilder::new(module, heap).iter(source) {
            asts.push(ast_res?);
        }
        match asts.as_mut_slice() {
            [] => Ok(Ast {
                kind: AstKind::Const(Val::Nil),
                span: (0..0).into(),
            }),
            [ast] => Ok(std::mem::take(ast)),
            [first, .., last] => {
                let span = (first.span.start..last.span.end).into();
                Ok(Ast {
                    kind: AstKind::TopLevel(asts),
                    span,
                })
            }
        }
    }

    fn from_sexpr(
        expr: &SExpr,
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<Ast, AstBuilderError> {
        let kind = match &expr.kind {
            SExprKind::Ident(name) => AstKind::Lookup {
                module_alias: None,
                name: *name,
            },
            SExprKind::QualifiedIdent {
                qualified: Some((alias, name)),
                ..
            } => AstKind::Lookup {
                module_alias: Some(*alias),
                name: *name,
            },
            SExprKind::QualifiedIdent {
                qualified: None, ..
            } => {
                return Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidLookup,
                    span: expr.span,
                });
            }
            SExprKind::Const(val) => AstKind::Const(*val),
            SExprKind::List(items) => AstKind::from_list(items, expr.span, module, heap)?,
        };
        Ok(Ast {
            span: expr.span,
            kind,
        })
    }
}

impl AstKind {
    fn from_list(
        items: &[SExpr],
        span: Span,
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        match items {
            [] => Err(AstBuilderError {
                kind: AstBuilderErrorKind::EmptyExpression,
                span,
            }),
            [first, rest @ ..] => {
                if let SExprKind::Ident(ident) = first.kind {
                    match ident {
                        s if s == Symbol::DEFINE => {
                            return Self::parse_define(rest, span, module, heap);
                        }
                        s if s == Symbol::SET => return Self::parse_set(rest, span, module, heap),
                        s if s == Symbol::IF => {
                            return Self::parse_if(rest, span, module, heap);
                        }
                        s if s == Symbol::LAMBDA => {
                            return Self::parse_lambda(rest, span, module, heap);
                        }
                        s if s == Symbol::LET => {
                            return Self::parse_let(rest, span, module, heap);
                        }
                        s if s == Symbol::IMPORT => {
                            return Self::parse_import(rest, span, module, heap);
                        }
                        s if s == Symbol::BEGIN => {
                            return Self::parse_begin(rest, module, heap);
                        }
                        s if s == Symbol::AND => {
                            return Self::parse_and(rest, module, heap);
                        }
                        s if s == Symbol::OR => {
                            return Self::parse_or(rest, module, heap);
                        }
                        s if s == Symbol::QUOTE => {
                            return Self::parse_quote(rest, span, heap);
                        }
                        s if s == Symbol::WHEN => {
                            return Self::parse_when(rest, span, module, heap);
                        }
                        s if s == Symbol::WHILE => {
                            return Self::parse_while(rest, span, module, heap);
                        }
                        _ => {}
                    }
                }
                let func = Box::new(Ast::from_sexpr(first, module, heap)?);
                let args = rest
                    .iter()
                    .map(|expr| Ast::from_sexpr(expr, module, heap))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(AstKind::Eval { func, args })
            }
        }
    }
    fn parse_define(
        args: &[SExpr],
        span: Span,
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        let [target, rest @ ..] = args else {
            return Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "2",
                    actual: 0,
                },
                span,
            });
        };
        match &target.kind {
            SExprKind::Ident(name) => {
                let [value] = rest else {
                    return Err(AstBuilderError {
                        kind: AstBuilderErrorKind::InvalidArgCount {
                            expected: "2",
                            actual: args.len(),
                        },
                        span,
                    });
                };
                Ok(AstKind::Define {
                    name: *name,
                    value: Box::new(Ast::from_sexpr(value, module, heap)?),
                })
            }
            SExprKind::List(signature) => {
                let [fn_name, params @ ..] = signature.as_slice() else {
                    return Err(AstBuilderError {
                        kind: AstBuilderErrorKind::InvalidDefineTarget,
                        span: target.span,
                    });
                };
                let SExprKind::Ident(name) = fn_name.kind else {
                    return Err(AstBuilderError {
                        kind: AstBuilderErrorKind::InvalidDefineTarget,
                        span: fn_name.span,
                    });
                };
                let lambda_end = rest.last().map_or(target.span.end, |last| last.span.end);
                let lambda_span = (target.span.start..lambda_end).into();
                Ok(AstKind::Define {
                    name,
                    value: Box::new(Ast {
                        span: lambda_span,
                        kind: Self::build_lambda(Some(name), params, rest, module, heap)?,
                    }),
                })
            }
            SExprKind::QualifiedIdent { .. } | SExprKind::Const(_) => Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidDefineTarget,
                span: target.span,
            }),
        }
    }

    fn parse_set(
        args: &[SExpr],
        span: Span,
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        let [name_expr, value_expr] = args else {
            std::hint::cold_path();
            return Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "2",
                    actual: args.len(),
                },
                span,
            });
        };
        let SExprKind::Ident(name) = name_expr.kind else {
            std::hint::cold_path();
            return Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidSetTarget,
                span: name_expr.span,
            });
        };
        Ok(AstKind::Set {
            name,
            value: Box::new(Ast::from_sexpr(value_expr, module, heap)?),
        })
    }

    fn parse_if(
        args: &[SExpr],
        span: Span,
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        match args {
            [pred, then_branch] => Ok(AstKind::If {
                pred: Box::new(Ast::from_sexpr(pred, module, heap)?),
                then_branch: Box::new(Ast::from_sexpr(then_branch, module, heap)?),
                else_branch: None,
            }),
            [pred, then_branch, else_branch] => Ok(AstKind::If {
                pred: Box::new(Ast::from_sexpr(pred, module, heap)?),
                then_branch: Box::new(Ast::from_sexpr(then_branch, module, heap)?),
                else_branch: Some(Box::new(Ast::from_sexpr(else_branch, module, heap)?)),
            }),
            _ => Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "2 or 3",
                    actual: args.len(),
                },
                span,
            }),
        }
    }

    fn parse_when(
        args: &[SExpr],
        span: Span,
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        match args {
            [pred, body @ ..] => Ok(AstKind::When {
                pred: Box::new(Ast::from_sexpr(pred, module, heap)?),
                body: body
                    .iter()
                    .map(|expr| Ast::from_sexpr(expr, module, heap))
                    .collect::<Result<Vec<_>, _>>()?,
            }),
            [] => {
                std::hint::cold_path();
                Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidArgCount {
                        expected: "1 or more",
                        actual: args.len(),
                    },
                    span,
                })
            }
        }
    }

    fn parse_while(
        args: &[SExpr],
        span: Span,
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        match args {
            [pred, body @ ..] => Ok(AstKind::While {
                pred: Box::new(Ast::from_sexpr(pred, module, heap)?),
                body: body
                    .iter()
                    .map(|expr| Ast::from_sexpr(expr, module, heap))
                    .collect::<Result<Vec<_>, _>>()?,
            }),
            [] => {
                std::hint::cold_path();
                Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidArgCount {
                        expected: "1 or more",
                        actual: args.len(),
                    },
                    span,
                })
            }
        }
    }

    fn parse_lambda(
        args: &[SExpr],
        span: Span,
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        let [params, body @ ..] = args else {
            return Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "list params with body",
                    actual: args.len(),
                },
                span,
            });
        };
        let SExprKind::List(param_exprs) = &params.kind else {
            return Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidLambdaParameters,
                span,
            });
        };
        Self::build_lambda(None, param_exprs, body, module, heap)
    }

    fn build_lambda(
        name: Option<Symbol>,
        params: &[SExpr],
        body: &[SExpr],
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        let mut parameters = Vec::with_capacity(params.len());
        for param in params {
            let SExprKind::Ident(param_name) = param.kind else {
                return Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidLambdaParameters,
                    span: param.span,
                });
            };
            parameters.push(param_name);
        }
        let parsed_body = body
            .iter()
            .map(|expr| Ast::from_sexpr(expr, module, heap))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(AstKind::Lambda {
            name,
            parameters,
            body: parsed_body,
        })
    }

    fn parse_let(
        args: &[SExpr],
        span: Span,
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        let [bindings, body @ ..] = args else {
            return Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "bindings list with body",
                    actual: args.len(),
                },
                span,
            });
        };
        let SExprKind::List(binding_exprs) = &bindings.kind else {
            return Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidLetBindings,
                span: bindings.span,
            });
        };
        let mut parsed_bindings = Vec::with_capacity(binding_exprs.len());
        for binding in binding_exprs {
            let SExprKind::List(pair) = &binding.kind else {
                return Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidLetBindings,
                    span: binding.span,
                });
            };
            let [name_expr, value_expr] = pair.as_slice() else {
                return Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidLetBindings,
                    span: binding.span,
                });
            };
            let SExprKind::Ident(name) = name_expr.kind else {
                return Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidLetBindings,
                    span: name_expr.span,
                });
            };
            parsed_bindings.push((name, Ast::from_sexpr(value_expr, module, heap)?));
        }
        let parsed_body = body
            .iter()
            .map(|expr| Ast::from_sexpr(expr, module, heap))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(AstKind::Let {
            bindings: parsed_bindings,
            body: parsed_body,
        })
    }

    fn parse_begin(
        args: &[SExpr],
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        let exprs = args
            .iter()
            .map(|expr| Ast::from_sexpr(expr, module, heap))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(AstKind::Begin(exprs))
    }

    fn parse_and(
        args: &[SExpr],
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        let exprs = args
            .iter()
            .map(|expr| Ast::from_sexpr(expr, module, heap))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(AstKind::And(exprs))
    }

    fn parse_or(
        args: &[SExpr],
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        let exprs = args
            .iter()
            .map(|expr| Ast::from_sexpr(expr, module, heap))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(AstKind::Or(exprs))
    }

    fn parse_import(
        args: &[SExpr],
        span: Span,
        module: &ModuleSource,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        let (target_expr, alias_expr) = match args {
            [target] => (target, None),
            [target, as_kw, alias] => {
                if !matches!(as_kw.kind, SExprKind::Ident(kw) if kw == Symbol::AS) {
                    return Err(AstBuilderError {
                        kind: AstBuilderErrorKind::InvalidImport,
                        span: as_kw.span,
                    });
                }
                (target, Some(alias))
            }
            _ => {
                return Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidArgCount {
                        expected: "1 or 3",
                        actual: args.len(),
                    },
                    span,
                });
            }
        };

        let parse_explicit_alias = |maybe_alias: Option<&SExpr>| match maybe_alias {
            Some(expr) => match expr.kind {
                SExprKind::Ident(alias) => Ok(Some(alias)),
                _ => Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidImport,
                    span: expr.span,
                }),
            },
            None => Ok(None),
        };

        let (resolved_module, alias) = match &target_expr.kind {
            SExprKind::Ident(name) => {
                let alias = parse_explicit_alias(alias_expr)?.unwrap_or(*name);
                (ModuleSource::internal(*name), alias)
            }
            SExprKind::Const(val @ (Val::EmptyString | Val::String(_))) => {
                let path = val
                    .try_as_smol_str(&heap.strings)
                    .map_err(|_| AstBuilderError {
                        kind: AstBuilderErrorKind::InvalidHandle,
                        span: target_expr.span,
                    })?
                    .clone();
                let import_path = Path::new(path.as_str());
                let alias = match parse_explicit_alias(alias_expr)? {
                    Some(alias) => alias,
                    None => {
                        let Some(stem) = import_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .filter(|s| !s.is_empty())
                        else {
                            return Err(AstBuilderError {
                                kind: AstBuilderErrorKind::InvalidImport,
                                span: target_expr.span,
                            });
                        };
                        heap.symbols.intern(stem)
                    }
                };
                let resolved_module = match module {
                    ModuleSource::File(current_file) if import_path.is_relative() => {
                        match current_file.parent() {
                            Some(parent) => ModuleSource::file(parent.join(import_path)),
                            None => ModuleSource::file(import_path),
                        }
                    }
                    _ => ModuleSource::file(import_path),
                };
                (resolved_module, alias)
            }
            _ => {
                return Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidImport,
                    span: target_expr.span,
                });
            }
        };

        Ok(AstKind::Import {
            module: resolved_module,
            alias,
        })
    }

    fn parse_quote(
        args: &[SExpr],
        span: Span,
        heap: &mut Heap,
    ) -> Result<AstKind, AstBuilderError> {
        let [datum] = args else {
            return Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "1",
                    actual: args.len(),
                },
                span,
            });
        };
        Ok(AstKind::Const(Self::sexpr_to_val(datum, heap)?))
    }

    fn sexpr_to_val(expr: &SExpr, heap: &mut Heap) -> Result<Val, AstBuilderError> {
        match &expr.kind {
            SExprKind::Ident(sym) | SExprKind::QualifiedIdent { raw: sym, .. } => {
                Ok(Val::Symbol(*sym))
            }
            SExprKind::Const(val) => Ok(*val),
            SExprKind::List(items) => {
                let vals = items
                    .iter()
                    .map(|item| Self::sexpr_to_val(item, heap))
                    .collect::<Result<Vec<_>, _>>()?;
                Val::list(&mut heap.pairs, vals).map_err(|_| {
                    std::hint::cold_path();
                    AstBuilderError {
                        kind: AstBuilderErrorKind::HeapOverflow,
                        span: expr.span,
                    }
                })
            }
        }
    }
}

struct SExpr {
    span: Span,
    kind: SExprKind,
}

enum SExprKind {
    Ident(Symbol),
    QualifiedIdent {
        raw: Symbol,
        qualified: Option<(Symbol, Symbol)>,
    },
    Const(Val),
    List(Vec<SExpr>),
}

struct OpenList {
    start: usize,
    items: Vec<SExpr>,
}

pub(crate) struct AstBuilder<'a> {
    module: ModuleSource,
    heap: &'a mut Heap,
    expr: Option<SExpr>,
    open_lists: Vec<OpenList>,
}

/// Separates a module alias from a name in a qualified identifier, e.g. `alias.name`.
const QUALIFIER: char = '.';

/// An error that occurs when converting source code into an Ast.
#[derive(Clone, Debug, PartialEq)]
pub struct AstBuilderError {
    kind: AstBuilderErrorKind,
    span: Span,
}

impl AstBuilderError {
    /// The kind of Ast error that occurred.
    pub fn kind(&self) -> AstBuilderErrorKind {
        self.kind
    }

    /// The location of the Ast error.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// The kind of error that occurred when building an Ast.
#[non_exhaustive]
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum AstBuilderErrorKind {
    UnexpectedCloseParen,
    UnclosedParen,
    UnterminatedString,
    InvalidEscape,
    InvalidKeyword,
    UnterminatedQuote,
    EmptyExpression,
    InvalidArgCount {
        expected: &'static str,
        actual: usize,
    },
    InvalidLambdaParameters,
    InvalidLetBindings,
    InvalidDefineTarget,
    InvalidSetTarget,
    InvalidImport,
    InvalidLookup,
    HeapOverflow,
    InvalidHandle,
    NotImplemented(&'static str),
}

impl std::fmt::Display for AstBuilderErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnexpectedCloseParen => f.write_str("unexpected `)`"),
            Self::UnclosedParen => f.write_str("unclosed `(`"),
            Self::UnterminatedString => f.write_str("unterminated string"),
            Self::InvalidEscape => f.write_str("invalid string escape"),
            Self::InvalidKeyword => f.write_str("invalid keyword"),
            Self::UnterminatedQuote => f.write_str("unterminated quote"),
            Self::EmptyExpression => f.write_str("empty expression `()`"),
            Self::InvalidArgCount { expected, actual } => {
                write!(f, "expected {expected} arguments but got {actual}")
            }
            Self::InvalidLambdaParameters => f.write_str("invalid lambda parameters"),
            Self::InvalidLetBindings => f.write_str("invalid let bindings"),
            Self::InvalidDefineTarget => f.write_str("invalid define target"),
            Self::InvalidSetTarget => f.write_str("invalid set! target"),
            Self::InvalidImport => {
                f.write_str("invalid import, expected (import \"path\"|module [as alias])")
            }
            Self::InvalidLookup => f.write_str("invalid qualified lookup, expected alias.name"),
            Self::HeapOverflow => f.write_str("heap overflow"),
            Self::InvalidHandle => f.write_str("invalid handle"),
            Self::NotImplemented(what) => write!(f, "not implemented: {what}"),
        }
    }
}

impl std::fmt::Display for AstBuilderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} (at {}..{})",
            self.kind, self.span.start, self.span.end
        )
    }
}

impl std::error::Error for AstBuilderError {}

impl<'a> AstBuilder<'a> {
    pub(crate) fn new(module: ModuleSource, heap: &'a mut Heap) -> Self {
        Self {
            module,
            heap,
            expr: None,
            open_lists: Vec::new(),
        }
    }

    fn push_expr(&mut self, expr: SExpr) {
        match self.open_lists.last_mut() {
            Some(list) => list.items.push(expr),
            None => self.expr = Some(expr),
        }
    }
}

impl Reader for AstBuilder<'_> {
    type Value = Ast;

    type Err = AstBuilderError;

    fn reset(&mut self) {
        self.open_lists.clear();
        self.expr.take();
    }

    fn start_list(&mut self, token: Token) -> Result<(), AstBuilderError> {
        self.open_lists.push(OpenList {
            start: token.span.start,
            items: Vec::new(),
        });
        Ok(())
    }

    fn end_list(&mut self, token: Token) -> Result<(), AstBuilderError> {
        let open = self.open_lists.pop().ok_or(AstBuilderError {
            kind: AstBuilderErrorKind::UnexpectedCloseParen,
            span: token.span,
        })?;
        self.push_expr(SExpr {
            span: (open.start..token.span.end).into(),
            kind: SExprKind::List(open.items),
        });
        Ok(())
    }

    fn visit_atom(&mut self, atom: Atom, token: Token) -> Result<(), AstBuilderError> {
        let kind = match atom {
            Atom::Identifier(ident) => match ident.split_once(QUALIFIER) {
                None => SExprKind::Ident(self.heap.symbols.intern(ident)),
                Some((alias, name)) => {
                    let raw = self.heap.symbols.intern(ident);
                    let qualified =
                        if alias.is_empty() || name.is_empty() || name.contains(QUALIFIER) {
                            None
                        } else {
                            let alias = self.heap.symbols.intern(alias);
                            let name = self.heap.symbols.intern(name);
                            Some((alias, name))
                        };
                    SExprKind::QualifiedIdent { raw, qualified }
                }
            },
            other => SExprKind::Const(other.into_val(self.heap).map_err(|_| {
                std::hint::cold_path();
                AstBuilderError {
                    kind: AstBuilderErrorKind::HeapOverflow,
                    span: token.span,
                }
            })?),
        };
        self.push_expr(SExpr {
            kind,
            span: token.span,
        });
        Ok(())
    }

    fn finalize(&mut self) -> Result<Option<Ast>, AstBuilderError> {
        self.expr
            .as_ref()
            .map(|expr| Ast::from_sexpr(expr, &self.module, self.heap))
            .transpose()
    }

    fn error(&mut self, kind: ReaderErrorKind, token: Token) -> AstBuilderError {
        let kind = match kind {
            ReaderErrorKind::UnexpectedCloseParen => AstBuilderErrorKind::UnexpectedCloseParen,
            ReaderErrorKind::UnclosedParen => AstBuilderErrorKind::UnclosedParen,
            ReaderErrorKind::UnterminatedString => AstBuilderErrorKind::UnterminatedString,
            ReaderErrorKind::InvalidEscape => AstBuilderErrorKind::InvalidEscape,
            ReaderErrorKind::InvalidKeyword => AstBuilderErrorKind::InvalidKeyword,
            ReaderErrorKind::UnterminatedQuote => AstBuilderErrorKind::UnterminatedQuote,
            ReaderErrorKind::HeapOverflow => AstBuilderErrorKind::HeapOverflow,
        };
        AstBuilderError {
            kind,
            span: token.span,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbol;

    #[test]
    fn empty_source_is_empty() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "\n", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Const(Val::Nil),
                span: (0..0).into(),
            })
        );
    }

    #[test]
    fn literal_is_constant() {
        let mut heap = Heap::default();
        let ast = Ast::parse_in(ModuleSource::USER, "1 2.0 \"hello\"", &mut heap).unwrap();
        assert_eq!(ast.span, (0..13).into());
        let AstKind::TopLevel(items) = ast.kind else {
            panic!("expected TopLevel");
        };
        assert_eq!(items.len(), 3);
        assert_eq!(
            items[0],
            Ast {
                kind: AstKind::Const(Val::Int(1)),
                span: (0..1).into(),
            }
        );
        assert_eq!(
            items[1],
            Ast {
                kind: AstKind::Const(Val::Float(2.0)),
                span: (2..5).into(),
            }
        );
        assert_eq!(items[2].span, (6..13).into());
        let AstKind::Const(Val::String(hello)) = items[2].kind else {
            panic!("expected string constant");
        };
        assert_eq!(heap.strings.get(hello).map(|s| s.as_str()), Ok("hello"));
    }

    #[test]
    fn identifier_is_lookup() {
        let mut heap = Heap::default();
        let expected = heap.symbols.intern("identifier");
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "identifier", &mut heap),
            Ok(Ast {
                kind: AstKind::Lookup {
                    module_alias: None,
                    name: expected,
                },
                span: (0..10).into()
            })
        );
    }

    #[test]
    fn qualified_identifier_parses_alias_and_name() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "math.add", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Lookup {
                    module_alias: Some(symbol!("math")),
                    name: symbol!("add"),
                },
                span: (0..8).into(),
            })
        );
    }

    #[test]
    fn leading_or_trailing_dot_identifier_is_error() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, ".foo", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidLookup,
                span: (0..4).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "foo.", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidLookup,
                span: (0..4).into(),
            })
        );
    }

    #[test]
    fn nested_qualified_identifier_is_error() {
        for source in ["a.m.c", "a.b.c.d", "a..b"] {
            assert_eq!(
                Ast::parse_in(ModuleSource::USER, source, &mut Heap::default()),
                Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidLookup,
                    span: (0..source.len()).into(),
                }),
                "{source}"
            );
        }
    }

    #[test]
    fn nested_expr_is_parsed() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(a (b c))", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Eval {
                    func: Box::new(Ast {
                        kind: AstKind::Lookup {
                            module_alias: None,
                            name: symbol!("a"),
                        },
                        span: (1..2).into()
                    }),
                    args: vec![Ast {
                        kind: AstKind::Eval {
                            func: Box::new(Ast {
                                kind: AstKind::Lookup {
                                    module_alias: None,
                                    name: symbol!("b"),
                                },
                                span: (4..5).into()
                            }),
                            args: vec![Ast {
                                kind: AstKind::Lookup {
                                    module_alias: None,
                                    name: symbol!("c"),
                                },
                                span: (6..7).into(),
                            }],
                        },
                        span: (3..8).into(),
                    },],
                },
                span: (0..9).into(),
            })
        );
    }

    #[test]
    fn empty_expr_is_error() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "()", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::EmptyExpression,
                span: (0..2).into()
            })
        );
    }

    #[test]
    fn if_parsed_as_if_expr() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(if #true 1)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::If {
                    pred: Box::new(Ast {
                        kind: AstKind::Const(Val::Bool(true)),
                        span: (4..9).into()
                    }),
                    then_branch: Box::new(Ast {
                        kind: AstKind::Const(Val::Int(1)),
                        span: (10..11).into()
                    }),
                    else_branch: None,
                },
                span: (0..12).into()
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(if #true 1 2)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::If {
                    pred: Box::new(Ast {
                        kind: AstKind::Const(Val::Bool(true)),
                        span: (4..9).into()
                    }),
                    then_branch: Box::new(Ast {
                        kind: AstKind::Const(Val::Int(1)),
                        span: (10..11).into()
                    }),
                    else_branch: Some(Box::new(Ast {
                        kind: AstKind::Const(Val::Int(2)),
                        span: (12..13).into()
                    })),
                },
                span: (0..14).into()
            })
        );
    }

    #[test]
    fn if_wrong_arg_count_is_error() {
        for (source, actual) in [("(if)", 0), ("(if #true)", 1), ("(if #true 1 2 3)", 4)] {
            assert_eq!(
                Ast::parse_in(ModuleSource::USER, source, &mut Heap::default()),
                Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidArgCount {
                        expected: "2 or 3",
                        actual,
                    },
                    span: (0..source.len()).into(),
                }),
                "{source}"
            );
        }
    }

    #[test]
    fn while_without_pred_is_error() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(while)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "1 or more",
                    actual: 0,
                },
                span: (0..7).into(),
            }),
        );
    }

    #[test]
    fn while_without_body_is_parsed() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(while #true)", &mut Heap::default()),
            Ok(Ast {
                span: (0..13).into(),
                kind: AstKind::While {
                    pred: Box::new(Ast {
                        span: (7..12).into(),
                        kind: AstKind::Const(Val::Bool(true))
                    }),
                    body: vec![],
                },
            }),
        );
    }

    #[test]
    fn while_with_body_is_parsed() {
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "(while #true 1 2 3)",
                &mut Heap::default()
            ),
            Ok(Ast {
                span: (0..19).into(),
                kind: AstKind::While {
                    pred: Box::new(Ast {
                        span: (7..12).into(),
                        kind: AstKind::Const(Val::Bool(true))
                    }),
                    body: vec![
                        Ast {
                            span: (13..14).into(),
                            kind: AstKind::Const(Val::Int(1))
                        },
                        Ast {
                            span: (15..16).into(),
                            kind: AstKind::Const(Val::Int(2))
                        },
                        Ast {
                            span: (17..18).into(),
                            kind: AstKind::Const(Val::Int(3))
                        },
                    ],
                },
            }),
        );
    }

    #[test]
    fn lambda_with_non_symbol_param_is_error() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(lambda (1) 1)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidLambdaParameters,
                span: (9..10).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "(lambda (x (y)) x)",
                &mut Heap::default()
            ),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidLambdaParameters,
                span: (11..14).into(),
            })
        );
    }

    #[test]
    fn lambda_returns_lambda_node() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(lambda ())", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Lambda {
                    name: None,
                    parameters: vec![],
                    body: vec![]
                },
                span: (0..11).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(lambda () 1 2)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Lambda {
                    name: None,
                    parameters: vec![],
                    body: vec![
                        Ast {
                            kind: AstKind::Const(Val::Int(1)),
                            span: (11..12).into(),
                        },
                        Ast {
                            kind: AstKind::Const(Val::Int(2)),
                            span: (13..14).into(),
                        },
                    ],
                },
                span: (0..15).into(),
            })
        );
    }

    #[test]
    fn lambda_missing_params_returns_invalid_arg_count() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(lambda)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "list params with body",
                    actual: 0,
                },
                span: (0..8).into(),
            })
        );
    }

    #[test]
    fn lambda_with_non_list_params_returns_invalid_lambda_parameters() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(lambda 1 2)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidLambdaParameters,
                span: (0..12).into(),
            }),
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(lambda x x)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidLambdaParameters,
                span: (0..12).into(),
            }),
        );
    }

    #[test]
    fn let_returns_let_node() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(let ())", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Let {
                    bindings: vec![],
                    body: vec![],
                },
                span: (0..8).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "(let ((x 1) (y (+ x 2))) x y)",
                &mut Heap::default()
            ),
            Ok(Ast {
                kind: AstKind::Let {
                    bindings: vec![
                        (
                            symbol!("x"),
                            Ast {
                                kind: AstKind::Const(Val::Int(1)),
                                span: (9..10).into(),
                            },
                        ),
                        (
                            symbol!("y"),
                            Ast {
                                kind: AstKind::Eval {
                                    func: Box::new(Ast {
                                        kind: AstKind::Lookup {
                                            module_alias: None,
                                            name: symbol!("+"),
                                        },
                                        span: (16..17).into(),
                                    }),
                                    args: vec![
                                        Ast {
                                            kind: AstKind::Lookup {
                                                module_alias: None,
                                                name: symbol!("x"),
                                            },
                                            span: (18..19).into(),
                                        },
                                        Ast {
                                            kind: AstKind::Const(Val::Int(2)),
                                            span: (20..21).into(),
                                        },
                                    ],
                                },
                                span: (15..22).into(),
                            },
                        ),
                    ],
                    body: vec![
                        Ast {
                            kind: AstKind::Lookup {
                                module_alias: None,
                                name: symbol!("x"),
                            },
                            span: (25..26).into(),
                        },
                        Ast {
                            kind: AstKind::Lookup {
                                module_alias: None,
                                name: symbol!("y"),
                            },
                            span: (27..28).into(),
                        },
                    ],
                },
                span: (0..29).into(),
            })
        );
    }

    #[test]
    fn let_missing_bindings_returns_invalid_arg_count() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(let)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "bindings list with body",
                    actual: 0,
                },
                span: (0..5).into(),
            })
        );
    }

    #[test]
    fn let_with_malformed_bindings_returns_invalid_let_bindings() {
        for (source, span) in [
            ("(let 1 2)", 5..6),
            ("(let x x)", 5..6),
            ("(let (x 1) x)", 6..7),
            ("(let (()) 1)", 6..8),
            ("(let ((x)) x)", 6..9),
            ("(let ((x 1 2)) x)", 6..13),
            ("(let ((1 2)) 3)", 7..8),
            ("(let (((x) 1)) x)", 7..10),
            ("(let ((a.b 1)) 2)", 7..10),
        ] {
            assert_eq!(
                Ast::parse_in(ModuleSource::USER, source, &mut Heap::default()),
                Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidLetBindings,
                    span: span.into(),
                }),
                "{source}"
            );
        }
    }

    #[test]
    fn define_parsed_as_define_node() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(define x 1)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Define {
                    name: symbol!("x"),
                    value: Box::new(Ast {
                        kind: AstKind::Const(Val::Int(1)),
                        span: (10..11).into(),
                    }),
                },
                span: (0..12).into(),
            })
        );
    }

    #[test]
    fn define_wrong_arg_count_is_error() {
        for (source, actual) in [("(define)", 0), ("(define x)", 1), ("(define x 1 2)", 3)] {
            assert_eq!(
                Ast::parse_in(ModuleSource::USER, source, &mut Heap::default()),
                Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidArgCount {
                        expected: "2",
                        actual,
                    },
                    span: (0..source.len()).into(),
                }),
                "{source}"
            );
        }
    }

    #[test]
    fn define_non_symbol_target_is_error() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(define 1 2)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidDefineTarget,
                span: (8..9).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(define () 1)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidDefineTarget,
                span: (8..10).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(define (1 x) x)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidDefineTarget,
                span: (9..10).into(),
            })
        );
    }

    #[test]
    fn define_qualified_name_is_error() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(define m.x 1)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidDefineTarget,
                span: (8..11).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "(define (m.f x) x)",
                &mut Heap::default()
            ),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidDefineTarget,
                span: (9..12).into(),
            })
        );
    }

    #[test]
    fn set_parsed_as_set_node() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(set! x 1)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Set {
                    name: symbol!("x"),
                    value: Box::new(Ast {
                        kind: AstKind::Const(Val::Int(1)),
                        span: (8..9).into(),
                    }),
                },
                span: (0..10).into(),
            })
        );
    }

    #[test]
    fn set_wrong_arg_count_is_error() {
        for (source, actual) in [("(set!)", 0), ("(set! x)", 1), ("(set! x 1 2)", 3)] {
            assert_eq!(
                Ast::parse_in(ModuleSource::USER, source, &mut Heap::default()),
                Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidArgCount {
                        expected: "2",
                        actual,
                    },
                    span: (0..source.len()).into(),
                }),
                "{source}"
            );
        }
    }

    #[test]
    fn set_non_symbol_target_is_error() {
        for (source, span) in [
            ("(set! 1 2)", 6..7),
            ("(set! () 1)", 6..8),
            ("(set! (x) 1)", 6..9),
        ] {
            assert_eq!(
                Ast::parse_in(ModuleSource::USER, source, &mut Heap::default()),
                Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidSetTarget,
                    span: span.into(),
                }),
                "{source}"
            );
        }
    }

    #[test]
    fn set_qualified_name_is_error() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(set! m.x 1)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidSetTarget,
                span: (6..9).into(),
            })
        );
    }

    #[test]
    fn lambda_qualified_parameter_is_error() {
        for (source, span) in [("(lambda (a.b) 1)", 9..12), ("(define (f a.b) 1)", 11..14)] {
            assert_eq!(
                Ast::parse_in(ModuleSource::USER, source, &mut Heap::default()),
                Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidLambdaParameters,
                    span: span.into(),
                }),
                "{source}"
            );
        }
    }

    #[test]
    fn define_lambda_parsed_as_define_with_lambda() {
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "(define (foo bar) (+ bar 1))",
                &mut Heap::default()
            ),
            Ok(Ast {
                kind: AstKind::Define {
                    name: symbol!("foo"),
                    value: Box::new(Ast {
                        kind: AstKind::Lambda {
                            name: Some(symbol!("foo")),
                            parameters: vec![symbol!("bar")],
                            body: vec![Ast {
                                kind: AstKind::Eval {
                                    func: Box::new(Ast {
                                        kind: AstKind::Lookup {
                                            module_alias: None,
                                            name: symbol!("+"),
                                        },
                                        span: (19..20).into(),
                                    }),
                                    args: vec![
                                        Ast {
                                            kind: AstKind::Lookup {
                                                module_alias: None,
                                                name: symbol!("bar"),
                                            },
                                            span: (21..24).into(),
                                        },
                                        Ast {
                                            kind: AstKind::Const(Val::Int(1)),
                                            span: (25..26).into(),
                                        },
                                    ],
                                },
                                span: (18..27).into(),
                            }],
                        },
                        span: (8..27).into(),
                    }),
                },
                span: (0..28).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "(define (foo) 1 2)",
                &mut Heap::default()
            ),
            Ok(Ast {
                kind: AstKind::Define {
                    name: symbol!("foo"),
                    value: Box::new(Ast {
                        kind: AstKind::Lambda {
                            name: Some(symbol!("foo")),
                            parameters: vec![],
                            body: vec![
                                Ast {
                                    kind: AstKind::Const(Val::Int(1)),
                                    span: (14..15).into(),
                                },
                                Ast {
                                    kind: AstKind::Const(Val::Int(2)),
                                    span: (16..17).into(),
                                },
                            ],
                        },
                        span: (8..17).into(),
                    }),
                },
                span: (0..18).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(define (foo))", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Define {
                    name: symbol!("foo"),
                    value: Box::new(Ast {
                        kind: AstKind::Lambda {
                            name: Some(symbol!("foo")),
                            parameters: vec![],
                            body: vec![],
                        },
                        span: (8..13).into(),
                    }),
                },
                span: (0..14).into(),
            })
        );
    }

    #[test]
    fn define_lambda_with_non_symbol_param_is_error() {
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "(define (foo 1) 1)",
                &mut Heap::default()
            ),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidLambdaParameters,
                span: (13..14).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "(define (foo x (y)) x)",
                &mut Heap::default()
            ),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidLambdaParameters,
                span: (15..18).into(),
            })
        );
    }

    #[test]
    fn import_parses_path_with_default_or_explicit_alias() {
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                r#"(import "path/to/file.tl")"#,
                &mut Heap::default()
            ),
            Ok(Ast {
                kind: AstKind::Import {
                    module: ModuleSource::file("path/to/file.tl"),
                    alias: symbol!("file"),
                },
                span: (0..26).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                r#"(import "path/to/file.tl" as f)"#,
                &mut Heap::default()
            ),
            Ok(Ast {
                kind: AstKind::Import {
                    module: ModuleSource::file("path/to/file.tl"),
                    alias: symbol!("f"),
                },
                span: (0..31).into(),
            })
        );
    }

    #[test]
    fn import_resolves_relative_and_normalized_paths() {
        assert_eq!(
            Ast::parse_in(
                ModuleSource::file("dir/sub/main.tl"),
                r#"(import "../shared/./math.tl")"#,
                &mut Heap::default(),
            ),
            Ok(Ast {
                kind: AstKind::Import {
                    module: ModuleSource::file("dir/shared/math.tl"),
                    alias: symbol!("math"),
                },
                span: (0..30).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::file("dir/sub/main.tl"),
                r#"(import "/abs/../lib/math.tl" as m)"#,
                &mut Heap::default(),
            ),
            Ok(Ast {
                kind: AstKind::Import {
                    module: ModuleSource::file("/lib/math.tl"),
                    alias: symbol!("m"),
                },
                span: (0..35).into(),
            })
        );
    }

    #[test]
    fn import_symbol_parses_internal_module_with_default_alias() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(import math)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Import {
                    module: ModuleSource::internal(symbol!("math")),
                    alias: symbol!("math"),
                },
                span: (0..13).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::file("dir/sub/main.tl"),
                "(import math)",
                &mut Heap::default(),
            ),
            Ok(Ast {
                kind: AstKind::Import {
                    module: ModuleSource::internal(symbol!("math")),
                    alias: symbol!("math"),
                },
                span: (0..13).into(),
            })
        );
    }

    #[test]
    fn import_symbol_with_explicit_alias_parses_internal_module() {
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "(import math as m)",
                &mut Heap::default()
            ),
            Ok(Ast {
                kind: AstKind::Import {
                    module: ModuleSource::internal(symbol!("math")),
                    alias: symbol!("m"),
                },
                span: (0..18).into(),
            })
        );
    }

    #[test]
    fn import_with_wrong_arg_count_returns_invalid_arg_count() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(import)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "1 or 3",
                    actual: 0,
                },
                span: (0..8).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                r#"(import "path/to/file.tl" f)"#,
                &mut Heap::default()
            ),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "1 or 3",
                    actual: 2,
                },
                span: (0..28).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(import math m)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "1 or 3",
                    actual: 2,
                },
                span: (0..15).into(),
            })
        );
    }

    #[test]
    fn import_with_invalid_path_or_alias_returns_invalid_import() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(import 123)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidImport,
                span: (8..11).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(import a.b)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidImport,
                span: (8..11).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                r#"(import "path/to/file.tl" to f)"#,
                &mut Heap::default()
            ),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidImport,
                span: (26..28).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                r#"(import "path/to/file.tl" as 1)"#,
                &mut Heap::default()
            ),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidImport,
                span: (29..30).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "(import math as a.b)",
                &mut Heap::default()
            ),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidImport,
                span: (16..19).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, r#"(import "")"#, &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidImport,
                span: (8..10).into(),
            })
        );
    }

    #[test]
    fn begin_parsed_as_begin_node() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(begin)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Begin(vec![]),
                span: (0..7).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(begin 1 2)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Begin(vec![
                    Ast {
                        kind: AstKind::Const(Val::Int(1)),
                        span: (7..8).into(),
                    },
                    Ast {
                        kind: AstKind::Const(Val::Int(2)),
                        span: (9..10).into(),
                    },
                ]),
                span: (0..11).into(),
            })
        );
    }

    #[test]
    fn and_parsed_as_and_node() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(and)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::And(vec![]),
                span: (0..5).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(and #true 1)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::And(vec![
                    Ast {
                        kind: AstKind::Const(Val::Bool(true)),
                        span: (5..10).into(),
                    },
                    Ast {
                        kind: AstKind::Const(Val::Int(1)),
                        span: (11..12).into(),
                    },
                ]),
                span: (0..13).into(),
            })
        );
    }

    #[test]
    fn or_parsed_as_or_node() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(or)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Or(vec![]),
                span: (0..4).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(or #false 1)", &mut Heap::default()),
            Ok(Ast {
                kind: AstKind::Or(vec![
                    Ast {
                        kind: AstKind::Const(Val::Bool(false)),
                        span: (4..10).into(),
                    },
                    Ast {
                        kind: AstKind::Const(Val::Int(1)),
                        span: (11..12).into(),
                    },
                ]),
                span: (0..13).into(),
            })
        );
    }

    #[test]
    fn comments_only_source_parses_as_nil() {
        assert_eq!(
            Ast::parse_in(
                ModuleSource::USER,
                "; only a comment\n;; another",
                &mut Heap::default()
            ),
            Ok(Ast {
                kind: AstKind::Const(Val::Nil),
                span: (0..0).into(),
            })
        );
    }

    #[test]
    fn comments_are_ignored_when_building_ast() {
        let source = "; leading\n(define x ; value\n 1)\n; between\n(+ x 2) ; trailing";
        let define_start = source.find("(define").unwrap();
        let define_end = source.find("1)").unwrap() + 2;
        let eval_start = source.find("(+ x 2)").unwrap();
        let eval_end = eval_start + "(+ x 2)".len();
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, source, &mut Heap::default()),
            Ok(Ast {
                span: (define_start..eval_end).into(),
                kind: AstKind::TopLevel(vec![
                    Ast {
                        span: (define_start..define_end).into(),
                        kind: AstKind::Define {
                            name: symbol!("x"),
                            value: Box::new(Ast {
                                span: (define_end - 2..define_end - 1).into(),
                                kind: AstKind::Const(Val::Int(1)),
                            }),
                        },
                    },
                    Ast {
                        span: (eval_start..eval_end).into(),
                        kind: AstKind::Eval {
                            func: Box::new(Ast {
                                span: (eval_start + 1..eval_start + 2).into(),
                                kind: AstKind::Lookup {
                                    module_alias: None,
                                    name: symbol!("+"),
                                },
                            }),
                            args: vec![
                                Ast {
                                    span: (eval_start + 3..eval_start + 4).into(),
                                    kind: AstKind::Lookup {
                                        module_alias: None,
                                        name: symbol!("x"),
                                    },
                                },
                                Ast {
                                    span: (eval_start + 5..eval_start + 6).into(),
                                    kind: AstKind::Const(Val::Int(2)),
                                },
                            ],
                        },
                    },
                ]),
            })
        );
    }

    #[test]
    fn quote_shorthand_parses_symbol_and_literals_as_const() {
        let mut heap = Heap::default();
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "'foo", &mut heap),
            Ok(Ast {
                kind: AstKind::Const(Val::Symbol(symbol!("foo"))),
                span: (0..4).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "'42", &mut heap),
            Ok(Ast {
                kind: AstKind::Const(Val::Int(42)),
                span: (0..3).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "'#true", &mut heap),
            Ok(Ast {
                kind: AstKind::Const(Val::Bool(true)),
                span: (0..6).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "'()", &mut heap),
            Ok(Ast {
                kind: AstKind::Const(Val::Nil),
                span: (0..3).into(),
            })
        );
        let ast = Ast::parse_in(ModuleSource::USER, r#"'"hi""#, &mut heap).unwrap();
        assert_eq!(ast.span, (0..5).into());
        let AstKind::Const(Val::String(handle)) = ast.kind else {
            panic!("expected string const");
        };
        assert_eq!(heap.strings.get(handle).map(|s| s.as_str()), Ok("hi"));
    }

    #[test]
    fn quote_special_form_parses_as_const() {
        let mut heap = Heap::default();
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(quote foo)", &mut heap),
            Ok(Ast {
                kind: AstKind::Const(Val::Symbol(symbol!("foo"))),
                span: (0..11).into(),
            })
        );
        let ast = Ast::parse_in(ModuleSource::USER, "(quote (1 2))", &mut heap).unwrap();
        assert_eq!(ast.span, (0..13).into());
        let AstKind::Const(val) = ast.kind else {
            panic!("expected const");
        };
        assert_eq!(val.formatted(&heap).to_string(), "(1 2)");
    }

    #[test]
    fn quoted_list_preserves_nested_datums_and_keywords() {
        let mut heap = Heap::default();
        let ast = Ast::parse_in(
            ModuleSource::USER,
            r#"'(define (x 1) () "hi" 'y)"#,
            &mut heap,
        )
        .unwrap();
        assert_eq!(ast.span, (0..26).into());
        let AstKind::Const(val) = ast.kind else {
            panic!("expected const");
        };
        assert_eq!(
            val.formatted(&heap).to_string(),
            r#"(define (x 1) nil "hi" (quote y))"#
        );

        let nested = Ast::parse_in(ModuleSource::USER, "''x", &mut heap).unwrap();
        assert_eq!(nested.span, (0..3).into());
        let AstKind::Const(val) = nested.kind else {
            panic!("expected const");
        };
        assert_eq!(val.formatted(&heap).to_string(), "(quote x)");
    }

    #[test]
    fn quoted_dotted_identifiers_preserve_raw_symbols() {
        let mut heap = Heap::default();
        for name in ["a.b", "a..b", ".foo", "foo.", "..."] {
            let source = format!("'{name}");
            let expected = heap.symbols.intern(name);
            assert_eq!(
                Ast::parse_in(ModuleSource::USER, &source, &mut heap),
                Ok(Ast {
                    kind: AstKind::Const(Val::Symbol(expected)),
                    span: (0..source.len()).into(),
                }),
                "{source}"
            );
        }
    }

    #[test]
    fn quote_wrong_arg_count_is_error() {
        for (source, actual) in [("(quote)", 0), ("(quote a b)", 2)] {
            assert_eq!(
                Ast::parse_in(ModuleSource::USER, source, &mut Heap::default()),
                Err(AstBuilderError {
                    kind: AstBuilderErrorKind::InvalidArgCount {
                        expected: "1",
                        actual,
                    },
                    span: (0..source.len()).into(),
                }),
                "{source}"
            );
        }
    }

    #[test]
    fn unterminated_quote_returns_error() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, " '", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::UnterminatedQuote,
                span: (1..2).into(),
            })
        );
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(a '", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::UnterminatedQuote,
                span: (3..4).into(),
            })
        );
    }

    #[test]
    fn when_without_pred_is_error() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(when)", &mut Heap::default()),
            Err(AstBuilderError {
                kind: AstBuilderErrorKind::InvalidArgCount {
                    expected: "1 or more",
                    actual: 0,
                },
                span: (0..6).into(),
            })
        );
    }

    #[test]
    fn when_without_body_is_parsed() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(when #true)", &mut Heap::default()),
            Ok(Ast {
                span: (0..12).into(),
                kind: AstKind::When {
                    pred: Box::new(Ast {
                        span: (6..11).into(),
                        kind: AstKind::Const(Val::Bool(true)),
                    }),
                    body: vec![],
                },
            })
        );
    }

    #[test]
    fn when_with_body_is_parsed() {
        assert_eq!(
            Ast::parse_in(ModuleSource::USER, "(when #true 1 2)", &mut Heap::default()),
            Ok(Ast {
                span: (0..16).into(),
                kind: AstKind::When {
                    pred: Box::new(Ast {
                        span: (6..11).into(),
                        kind: AstKind::Const(Val::Bool(true)),
                    }),
                    body: vec![
                        Ast {
                            span: (12..13).into(),
                            kind: AstKind::Const(Val::Int(1)),
                        },
                        Ast {
                            span: (14..15).into(),
                            kind: AstKind::Const(Val::Int(2)),
                        },
                    ],
                },
            })
        );
    }
}
