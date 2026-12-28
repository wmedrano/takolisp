use crate::{
    Heap, SlabOverflow,
    tokenizer::{Span, Token, TokenKind, Tokenizer},
    val::Val,
};

/// An error associated with [`ValReader`].
#[derive(Debug, PartialEq, Eq)]
pub struct ValReadError {
    pub(crate) kind: ReaderErrorKind,
    pub(crate) span: Span,
}

#[non_exhaustive]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReaderErrorKind {
    UnexpectedCloseParen,
    UnclosedParen,
    UnterminatedString,
    InvalidEscape,
    InvalidKeyword,
    UnterminatedQuote,
    HeapOverflow,
}

/// Parse text as [`Val`] objects.
#[derive(Debug)]
pub(crate) struct ValReader<'a> {
    heap: &'a mut Heap,
    atom: Option<Val>,
    lists: Vec<Vec<Val>>,
}

/// A single element parsed from a token.
pub(crate) enum Atom<'a> {
    Identifier(&'a str),
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Keyword(&'a str),
}

impl<'a> Atom<'a> {
    /// Parse boolean, keyword, and numeric literals, falling back to an identifier for all others.
    pub(crate) fn parse_identifier(source: &'a str) -> Result<Self, ReaderErrorKind> {
        // Boolean
        match source {
            "#true" => return Ok(Atom::Bool(true)),
            "#false" => return Ok(Atom::Bool(false)),
            _ => {}
        }

        // Keywords
        if let Some(keyword) = source.strip_prefix("#:") {
            if keyword.is_empty() {
                return Err(ReaderErrorKind::InvalidKeyword);
            }
            return Ok(Atom::Keyword(keyword));
        }

        // Numbers
        let unsigned = source.strip_prefix(['+', '-']).unwrap_or(source);
        let digits_start = unsigned.strip_prefix('.').unwrap_or(unsigned);
        if !digits_start.starts_with(|c: char| c.is_ascii_digit()) {
            return Ok(Atom::Identifier(source));
        }
        if let Ok(i) = source.parse() {
            return Ok(Atom::Int(i));
        } else if let Ok(f) = source.parse() {
            return Ok(Atom::Float(f));
        }

        // Fallback
        Ok(Atom::Identifier(source))
    }

    /// Parse a quoted string, decoding `\n`, `\t`, `\r`, `\0`, `\b`, `\f`,
    /// `\\`, and `\"` escapes. Unknown escapes are rejected.
    pub(crate) fn parse_string(source: &str) -> Result<Self, ReaderErrorKind> {
        let contents = source
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .ok_or(ReaderErrorKind::UnterminatedString)?;
        let mut chars = contents.chars();
        let mut value = String::with_capacity(contents.len());
        while let Some(ch) = chars.next() {
            let decoded_ch = if ch != '\\' {
                ch
            } else {
                match chars.next() {
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some('r') => '\r',
                    Some('0') => '\0',
                    Some('b') => '\u{0008}',
                    Some('f') => '\u{000c}',
                    Some('\\') => '\\',
                    Some('"') => '"',
                    Some(_) => return Err(ReaderErrorKind::InvalidEscape),
                    None => return Err(ReaderErrorKind::UnterminatedString),
                }
            };
            value.push(decoded_ch);
        }
        Ok(Self::String(value))
    }

    pub(crate) fn into_val(self, heap: &mut Heap) -> Result<Val, SlabOverflow> {
        Ok(match self {
            Atom::Identifier(ident) => Val::Symbol(heap.symbols.intern(ident)),
            Atom::Bool(b) => Val::Bool(b),
            Atom::Int(i) => Val::Int(i),
            Atom::Float(f) => Val::Float(f),
            Atom::String(s) => heap.alloc_string(s)?,
            Atom::Keyword(k) => Val::Keyword(heap.symbols.intern(k)),
        })
    }
}

impl<'a> ValReader<'a> {
    pub(crate) fn new(heap: &'a mut Heap) -> Self {
        Self {
            heap,
            atom: None,
            lists: Vec::new(),
        }
    }

    fn push_val(&mut self, val: Val) {
        match self.lists.last_mut() {
            Some(list) => list.push(val),
            None => self.atom = Some(val),
        }
    }
}

impl Reader for ValReader<'_> {
    type Value = Val;
    type Err = ValReadError;

    fn reset(&mut self) {
        self.atom = None;
        self.lists.clear();
    }

    fn start_list(&mut self, _: Token) -> Result<(), Self::Err> {
        self.lists.push(Vec::new());
        Ok(())
    }

    fn end_list(&mut self, token: Token) -> Result<(), Self::Err> {
        let items = self
            .lists
            .pop()
            .ok_or_else(|| self.error(ReaderErrorKind::UnexpectedCloseParen, token))?;
        let val = self
            .heap
            .alloc_list(items)
            .map_err(|_| self.error(ReaderErrorKind::HeapOverflow, token))?;
        self.push_val(val);
        Ok(())
    }

    fn visit_atom(&mut self, atom: Atom, token: Token) -> Result<(), Self::Err> {
        let val = atom
            .into_val(self.heap)
            .map_err(|_| self.error(ReaderErrorKind::HeapOverflow, token))?;
        self.push_val(val);
        Ok(())
    }

    fn finalize(&mut self) -> Result<Option<Self::Value>, Self::Err> {
        Ok(self.atom.take())
    }

    fn error(&mut self, kind: ReaderErrorKind, token: Token) -> Self::Err {
        ValReadError {
            kind,
            span: token.span,
        }
    }
}

pub(crate) trait Reader: Sized {
    /// The type to parse an expression into.
    type Value;

    /// The error type to use when reading fails.
    type Err;

    /// Reset the reader's internal state before reading a new expression.
    fn reset(&mut self) {}

    /// Called when the start of a list is encountered. Exits on error.
    fn start_list(&mut self, _: Token) -> Result<(), Self::Err>;

    /// Called when the end of a list is encountered. Exits on error.
    fn end_list(&mut self, _: Token) -> Result<(), Self::Err>;

    /// Called when an atom is encountered. Exits on error.
    fn visit_atom(&mut self, _: Atom, _: Token) -> Result<(), Self::Err>;

    /// Produce the final output. Returned when just a single atom is encountered or when the
    /// entire list has been parsed.
    fn finalize(&mut self) -> Result<Option<Self::Value>, Self::Err>;

    /// Convert a reader error kind and its associated token into the desired error type.
    fn error(&mut self, kind: ReaderErrorKind, token: Token) -> Self::Err;

    /// Create an iterator that produces all values encountered for `source`.
    fn iter<'a>(self, source: &'a str) -> ReaderIter<'a, Self> {
        ReaderIter {
            reader: self,
            tokenizer: Tokenizer::new(source),
        }
    }
}

/// An iterator over values.
pub(crate) struct ReaderIter<'a, R> {
    reader: R,
    tokenizer: Tokenizer<'a>,
}

impl<'a, R: Reader> Iterator for ReaderIter<'a, R> {
    type Item = Result<R::Value, R::Err>;

    fn next(&mut self) -> Option<Result<R::Value, R::Err>> {
        self.read_next().transpose()
    }
}

enum OpenFrame {
    List(Span),
    Quote(Span),
}

impl<'a, R: Reader> ReaderIter<'a, R> {
    fn read_next(&mut self) -> Result<Option<R::Value>, R::Err> {
        self.reader.reset();
        let mut open_frames: Vec<OpenFrame> = Vec::new();
        loop {
            let Some(token) = self.tokenizer.next() else {
                return match open_frames.pop() {
                    Some(OpenFrame::List(span)) => Err(self.reader.error(
                        ReaderErrorKind::UnclosedParen,
                        Token {
                            kind: TokenKind::OpenParen,
                            span,
                        },
                    )),
                    Some(OpenFrame::Quote(span)) => Err(self.reader.error(
                        ReaderErrorKind::UnterminatedQuote,
                        Token {
                            kind: TokenKind::Quote,
                            span,
                        },
                    )),
                    None => Ok(None),
                };
            };
            let expr_completed = match token.kind {
                TokenKind::OpenParen => {
                    self.reader.start_list(token)?;
                    open_frames.push(OpenFrame::List(token.span));
                    false
                }
                TokenKind::CloseParen => {
                    if !matches!(open_frames.pop(), Some(OpenFrame::List(_))) {
                        return Err(self
                            .reader
                            .error(ReaderErrorKind::UnexpectedCloseParen, token));
                    }
                    self.reader.end_list(token)?;
                    true
                }
                TokenKind::Quote => {
                    self.reader.start_list(token)?;
                    self.reader.visit_atom(Atom::Identifier("quote"), token)?;
                    open_frames.push(OpenFrame::Quote(token.span));
                    false
                }
                TokenKind::String => {
                    let atom = Atom::parse_string(self.tokenizer.source(token.span))
                        .map_err(|kind| self.reader.error(kind, token))?;
                    self.reader.visit_atom(atom, token)?;
                    true
                }
                TokenKind::UnterminatedString => {
                    return Err(self
                        .reader
                        .error(ReaderErrorKind::UnterminatedString, token));
                }
                TokenKind::Identifier => {
                    let source = self.tokenizer.source(token.span);
                    let atom = Atom::parse_identifier(source)
                        .map_err(|kind| self.reader.error(kind, token))?;
                    self.reader.visit_atom(atom, token)?;
                    true
                }
                TokenKind::Comment => false,
            };
            if expr_completed {
                while matches!(open_frames.last(), Some(OpenFrame::Quote(_))) {
                    open_frames.pop();
                    self.reader.end_list(token)?;
                }
                if open_frames.is_empty() {
                    return self.reader.finalize();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbol;

    fn read_one(source: &str) -> Option<Result<Val, ValReadError>> {
        let mut heap = Heap::default();
        read_one_with(source, &mut heap)
    }

    fn read_one_with(source: &str, heap: &mut Heap) -> Option<Result<Val, ValReadError>> {
        let mut reader = ValReader::new(heap).iter(source);
        let res = reader.next()?;
        assert!(reader.next().is_none());
        Some(res)
    }

    fn read_string(source: &str) -> String {
        let mut heap = Heap::default();
        let val = read_one_with(source, &mut heap).unwrap().unwrap();
        val.try_as_smol_str(&heap.strings)
            .unwrap_or_else(|_| panic!("expected string for {source}"))
            .to_string()
    }

    #[test]
    fn empty_returns_none() {
        assert_eq!(read_one(""), None);
    }

    #[test]
    fn symbol_returns_symbol() {
        assert_eq!(read_one("hello"), Some(Ok(Val::Symbol(symbol!("hello")))));
    }

    #[test]
    fn boolean_literals_return_bools() {
        assert_eq!(read_one("#true"), Some(Ok(Val::Bool(true))));
        assert_eq!(read_one("#false"), Some(Ok(Val::Bool(false))));
        let mut heap = Heap::default();
        let val = read_one_with("(#true(#false))", &mut heap)
            .unwrap()
            .unwrap();
        assert_eq!(val.formatted(&heap).to_string(), "(#true (#false))");
    }

    #[test]
    fn boolean_like_identifiers_return_symbols() {
        let mut heap = Heap::default();
        for source in ["true", "false", "#trueish", "#falsehood", "#True", "#FALSE"] {
            let expected = heap.symbols.intern(source);
            let mut reader = ValReader::new(&mut heap).iter(source);
            let val = reader.next();
            assert!(reader.next().is_none());
            assert_eq!(val, Some(Ok(Val::Symbol(expected))), "{source}");
        }
    }

    #[test]
    fn keyword_literals_return_keywords() {
        let mut heap = Heap::default();
        for (source, name) in [("#:foo", "foo"), ("#:foo-bar", "foo-bar"), ("#:a.b", "a.b")] {
            let expected = heap.symbols.intern(name);
            assert_eq!(
                read_one_with(source, &mut heap),
                Some(Ok(Val::Keyword(expected))),
                "{source}"
            );
        }
    }

    #[test]
    fn bare_keyword_prefix_returns_invalid_keyword_error() {
        assert_eq!(
            read_one("#:"),
            Some(Err(ValReadError {
                kind: ReaderErrorKind::InvalidKeyword,
                span: (0..2).into(),
            }))
        );
    }

    #[test]
    fn keyword_like_identifiers_return_symbols() {
        let mut heap = Heap::default();
        for source in [":foo", "#", "#foo", "foo#:bar"] {
            let expected = heap.symbols.intern(source);
            assert_eq!(
                read_one_with(source, &mut heap),
                Some(Ok(Val::Symbol(expected))),
                "{source}"
            );
        }
    }

    #[test]
    fn integer_literals_return_ints() {
        for (source, expected) in [
            ("42", Val::Int(42)),
            ("-7", Val::Int(-7)),
            ("+7", Val::Int(7)),
        ] {
            assert_eq!(read_one(source), Some(Ok(expected)), "{source}");
        }
    }

    #[test]
    fn float_literals_return_floats() {
        for (source, expected) in [
            ("1.5", Val::Float(1.5)),
            ("-0.25", Val::Float(-0.25)),
            (".5", Val::Float(0.5)),
            ("1e3", Val::Float(1000.0)),
        ] {
            assert_eq!(read_one(source), Some(Ok(expected)), "{source}");
        }
    }

    #[test]
    fn number_like_identifiers_return_symbols() {
        for source in ["-", "+", "...", "inf", "nan", "-inf", "1abc", "1.2.3"] {
            assert_eq!(
                read_one(source),
                Some(Ok(Val::Symbol(symbol!(source)))),
                "{source}"
            );
        }
    }

    #[test]
    fn quoted_string_returns_string_value_without_quotes() {
        assert_eq!(read_string(r#""hello""#), "hello");
    }

    #[test]
    fn empty_quoted_string_returns_empty_string() {
        assert_eq!(read_string(r#""""#), "");
    }

    #[test]
    fn valid_escapes_return_decoded_characters() {
        struct Case {
            source: &'static str,
            expected: &'static str,
        }

        for case in [
            Case {
                source: r#""a\nb""#,
                expected: "a\nb",
            },
            Case {
                source: r#""a\tb""#,
                expected: "a\tb",
            },
            Case {
                source: r#""a\rb""#,
                expected: "a\rb",
            },
            Case {
                source: r#""a\0b""#,
                expected: "a\0b",
            },
            Case {
                source: r#""a\bb""#,
                expected: "a\u{0008}b",
            },
            Case {
                source: r#""a\fb""#,
                expected: "a\u{000c}b",
            },
            Case {
                source: r#""say \"hello\" at C:\\tmp\\""#,
                expected: "say \"hello\" at C:\\tmp\\",
            },
            Case {
                source: r#""\\n""#,
                expected: r"\n",
            },
            Case {
                source: r#""héllo\n世界🐙""#,
                expected: "héllo\n世界🐙",
            },
        ] {
            assert_eq!(read_string(case.source), case.expected, "{}", case.source);
        }
        let mut heap = Heap::default();
        let val = read_one_with(r#"("a\nb" ("\t"))"#, &mut heap)
            .unwrap()
            .unwrap();
        assert_eq!(val.formatted(&heap).to_string(), r#"("a\nb" ("\t"))"#);
    }

    #[test]
    fn unknown_escape_reports_error_with_string_span() {
        let source = r#"  "bad\q""#;
        assert_eq!(
            read_one(source),
            Some(Err(ValReadError {
                kind: ReaderErrorKind::InvalidEscape,
                span: (2..source.len()).into(),
            }))
        );
    }

    #[test]
    fn list_containing_strings_and_symbols_preserves_values_and_order() {
        let mut heap = Heap::default();
        let val = read_one_with(r#"(first "hello" ("" last) "world")"#, &mut heap)
            .unwrap()
            .unwrap();
        assert_eq!(
            val.formatted(&heap).to_string(),
            r#"(first "hello" ("" last) "world")"#
        );
    }

    #[test]
    fn adjacent_quoted_strings_return_separate_values() {
        let mut heap = Heap::default();
        let values: Vec<_> = ValReader::new(&mut heap)
            .iter(r#""first""second""#)
            .collect();
        let formatted: Vec<_> = values
            .into_iter()
            .map(|res| res.unwrap().formatted(&heap).to_string())
            .collect();
        assert_eq!(formatted, vec![r#""first""#, r#""second""#]);
    }

    #[test]
    fn unterminated_string_reports_error_with_string_span() {
        let source = r#"  "héllo"#;
        assert_eq!(
            read_one(source),
            Some(Err(ValReadError {
                kind: ReaderErrorKind::UnterminatedString,
                span: (2..source.len()).into(),
            }))
        );
    }

    #[test]
    fn unterminated_string_inside_list_reports_string_error() {
        let source = r#"(a "unfinished"#;
        assert_eq!(
            read_one(source),
            Some(Err(ValReadError {
                kind: ReaderErrorKind::UnterminatedString,
                span: (3..source.len()).into(),
            }))
        );
    }

    #[test]
    fn escaped_final_quote_without_closing_quote_reports_unterminated_string() {
        let source = r#""unfinished\""#;
        assert_eq!(
            read_one(source),
            Some(Err(ValReadError {
                kind: ReaderErrorKind::UnterminatedString,
                span: (0..source.len()).into(),
            }))
        );
    }

    #[test]
    fn empty_parens_read_as_nil() {
        assert_eq!(read_one("()"), Some(Ok(Val::Nil)));
    }

    #[test]
    fn parens_parsed_as_lists() {
        let mut heap = Heap::default();
        let val = read_one_with("(a b (c))", &mut heap).unwrap().unwrap();
        assert_eq!(val.formatted(&heap).to_string(), "(a b (c))");
    }

    #[test]
    fn unclosed_paren_is_error() {
        assert_eq!(
            read_one(" (1 2 3"),
            Some(Err(ValReadError {
                kind: ReaderErrorKind::UnclosedParen,
                span: (1..2).into()
            }))
        );
    }

    #[test]
    fn closed_paren_is_error() {
        assert_eq!(
            read_one(" )"),
            Some(Err(ValReadError {
                kind: ReaderErrorKind::UnexpectedCloseParen,
                span: (1..2).into()
            }))
        );
    }

    #[test]
    fn reader_resets_state_after_error_in_list() {
        let mut heap = Heap::default();
        let values: Vec<_> = ValReader::new(&mut heap).iter(r#"(a "bad\q" 42"#).collect();
        assert_eq!(
            values,
            vec![
                Err(ValReadError {
                    kind: ReaderErrorKind::InvalidEscape,
                    span: (3..10).into(),
                }),
                Ok(Val::Int(42)),
            ]
        );
    }

    #[test]
    fn comment_only_returns_none() {
        assert_eq!(read_one("; just a comment"), None);
        assert_eq!(read_one("; first\n  ;; second\r\n"), None);
    }

    #[test]
    fn comments_are_ignored_around_and_inside_values() {
        let mut heap = Heap::default();
        let val = read_one_with("; leading\n(+ 1 ; inline\n 2) ; trailing", &mut heap)
            .unwrap()
            .unwrap();
        assert_eq!(val.formatted(&heap).to_string(), "(+ 1 2)");
        let mut seq_heap = Heap::default();
        let values: Vec<_> = ValReader::new(&mut seq_heap)
            .iter("; header\n1 ; first\n; middle\n(a;inline\nb)\n; footer")
            .collect();
        let formatted: Vec<_> = values
            .into_iter()
            .map(|res| res.unwrap().formatted(&seq_heap).to_string())
            .collect();
        assert_eq!(formatted, vec!["1", "(a b)"]);
    }

    #[test]
    fn unclosed_paren_followed_by_comment_is_error() {
        assert_eq!(
            read_one(" (1 2 ; )"),
            Some(Err(ValReadError {
                kind: ReaderErrorKind::UnclosedParen,
                span: (1..2).into(),
            }))
        );
    }

    #[test]
    fn quoted_atom_desugars_to_quote_list() {
        let mut heap = Heap::default();
        for (source, expected) in [
            ("'foo", "(quote foo)"),
            ("'42", "(quote 42)"),
            ("'#true", "(quote #true)"),
            (r#"'"hi""#, r#"(quote "hi")"#),
        ] {
            let val = read_one_with(source, &mut heap).unwrap().unwrap();
            assert_eq!(val.formatted(&heap).to_string(), expected, "{source}");
        }
    }

    #[test]
    fn quoted_list_desugars_to_quote_list() {
        let mut heap = Heap::default();
        let val = read_one_with("'(a b (c))", &mut heap).unwrap().unwrap();
        assert_eq!(val.formatted(&heap).to_string(), "(quote (a b (c)))");

        let empty = read_one_with("'()", &mut heap).unwrap().unwrap();
        assert_eq!(empty.formatted(&heap).to_string(), "(quote nil)");
    }

    #[test]
    fn nested_quotes_desugar_to_nested_quote_lists() {
        let mut heap = Heap::default();
        for (source, expected) in [
            ("''x", "(quote (quote x))"),
            ("'(a 'b)", "(quote (a (quote b)))"),
            ("('a 'b)", "((quote a) (quote b))"),
        ] {
            let val = read_one_with(source, &mut heap).unwrap().unwrap();
            assert_eq!(val.formatted(&heap).to_string(), expected, "{source}");
        }
    }

    #[test]
    fn quote_skips_whitespace_and_comments_before_datum() {
        let mut heap = Heap::default();
        let val = read_one_with("' ; comment\n (1 2)", &mut heap)
            .unwrap()
            .unwrap();
        assert_eq!(val.formatted(&heap).to_string(), "(quote (1 2))");
    }

    #[test]
    fn adjacent_quoted_expressions_return_separate_values() {
        let mut heap = Heap::default();
        let values: Vec<_> = ValReader::new(&mut heap).iter("'a'b c'd").collect();
        let formatted: Vec<_> = values
            .into_iter()
            .map(|res| res.unwrap().formatted(&heap).to_string())
            .collect();
        assert_eq!(formatted, vec!["(quote a)", "(quote b)", "c", "(quote d)"]);
    }

    #[test]
    fn dangling_quote_at_eof_reports_unterminated_quote() {
        for (source, span) in [
            (" '", 1..2),
            (" ''", 2..3),
            ("(a '", 3..4),
            ("' ; comment", 0..1),
        ] {
            assert_eq!(
                read_one(source),
                Some(Err(ValReadError {
                    kind: ReaderErrorKind::UnterminatedQuote,
                    span: span.into(),
                })),
                "{source}"
            );
        }
    }

    #[test]
    fn quote_followed_by_close_paren_reports_unexpected_close_paren() {
        for (source, span) in [("')", 1..2), ("(a ')", 4..5)] {
            assert_eq!(
                read_one(source),
                Some(Err(ValReadError {
                    kind: ReaderErrorKind::UnexpectedCloseParen,
                    span: span.into(),
                })),
                "{source}"
            );
        }
    }

    #[test]
    fn unclosed_list_inside_quote_reports_unclosed_paren() {
        assert_eq!(
            read_one("'(1 2"),
            Some(Err(ValReadError {
                kind: ReaderErrorKind::UnclosedParen,
                span: (1..2).into(),
            }))
        );
    }
}
