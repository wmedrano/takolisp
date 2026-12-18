use core::range::Range;

pub type Span = Range<usize>;

/// Refers to a subset of a source string.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Token {
    /// The location within the source.
    pub span: Span,
    /// The kind of token.
    pub kind: TokenKind,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TokenKind {
    OpenParen,
    CloseParen,
    Quote,
    Identifier,
    String,
    UnterminatedString,
    Comment,
}

/// Converts text into a stream of tokens.
pub struct Tokenizer<'a> {
    position: usize,
    source: &'a str,
}

impl<'a> Tokenizer<'a> {
    /// Create a new [`Tokenizer`] from a source string.
    pub fn new(source: &'a str) -> Self {
        Tokenizer {
            position: 0,
            source,
        }
    }

    /// Get the source string for the corresponding [`Span`].
    pub fn source(&self, span: Span) -> &str {
        &self.source[span]
    }
}

impl<'a> Iterator for Tokenizer<'a> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        self.eat_whitespace();
        let start = self.position;
        let kind = self.eat_next()?;
        let end = self.position;
        debug_assert!(start < end);
        Some(Token {
            span: (start..end).into(),
            kind,
        })
    }
}

impl<'a> Tokenizer<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.position..]
    }

    fn eat_until(&mut self, mut pred: impl FnMut(char) -> bool) {
        for ch in self.rest().chars() {
            if pred(ch) {
                return;
            }
            self.position += ch.len_utf8();
        }
    }

    fn eat_whitespace(&mut self) {
        self.eat_until(|ch| !ch.is_whitespace());
    }

    fn eat_next(&mut self) -> Option<TokenKind> {
        let leading_ch = self.rest().chars().next()?;
        match leading_ch {
            '"' => Some(self.eat_string()),
            ';' => {
                self.eat_until(|ch| matches!(ch, '\n' | '\r'));
                Some(TokenKind::Comment)
            }
            '(' => {
                self.position += leading_ch.len_utf8();
                Some(TokenKind::OpenParen)
            }
            ')' => {
                self.position += leading_ch.len_utf8();
                Some(TokenKind::CloseParen)
            }
            '\'' => {
                self.position += leading_ch.len_utf8();
                Some(TokenKind::Quote)
            }
            _ => {
                self.eat_until(|ch| {
                    ch.is_whitespace() || matches!(ch, '(' | ')' | '"' | ';' | '\'')
                });
                Some(TokenKind::Identifier)
            }
        }
    }

    fn eat_string(&mut self) -> TokenKind {
        let mut chars = self.rest().chars();
        // Leading quote
        self.position += chars.next().map(char::len_utf8).unwrap_or(0);
        let mut is_escaped = false;
        for ch in chars {
            self.position += ch.len_utf8();
            if !is_escaped && ch == '"' {
                return TokenKind::String;
            }
            is_escaped = !is_escaped && ch == '\\';
        }
        TokenKind::UnterminatedString
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokenize(source: &str) -> Vec<(TokenKind, &str)> {
        let tokenizer = Tokenizer::new(source);
        tokenizer
            .map(|token| (token.kind, &source[token.span]))
            .collect()
    }

    #[test]
    fn empty_tokenizer_returns_none() {
        assert_eq!(tokenize(""), Vec::<(TokenKind, &str)>::new())
    }

    #[test]
    fn whitespace_returns_none() {
        assert_eq!(tokenize(" \n\t\r "), Vec::<(TokenKind, &str)>::new())
    }

    #[test]
    fn tokens_split_by_whitespace() {
        assert_eq!(
            tokenize("abc 123\nxyz\t42"),
            vec![
                (TokenKind::Identifier, "abc"),
                (TokenKind::Identifier, "123"),
                (TokenKind::Identifier, "xyz"),
                (TokenKind::Identifier, "42")
            ]
        )
    }

    #[test]
    fn parens_are_single_token() {
        assert_eq!(
            tokenize("(this() has) expressions()"),
            vec![
                (TokenKind::OpenParen, "("),
                (TokenKind::Identifier, "this"),
                (TokenKind::OpenParen, "("),
                (TokenKind::CloseParen, ")"),
                (TokenKind::Identifier, "has"),
                (TokenKind::CloseParen, ")"),
                (TokenKind::Identifier, "expressions"),
                (TokenKind::OpenParen, "("),
                (TokenKind::CloseParen, ")"),
            ],
        )
    }

    #[test]
    fn string_is_single_token() {
        assert_eq!(
            tokenize(r#""hello""#),
            vec![(TokenKind::String, r#""hello""#)]
        );
        assert_eq!(
            tokenize(r#"start "string is here" end"#),
            vec![
                (TokenKind::Identifier, "start"),
                (TokenKind::String, r#""string is here""#),
                (TokenKind::Identifier, "end")
            ]
        )
    }

    #[test]
    fn unterminated_string_takes_all() {
        assert_eq!(
            tokenize(r#"start "string is here with no end"#),
            vec![
                (TokenKind::Identifier, "start"),
                (
                    TokenKind::UnterminatedString,
                    r#""string is here with no end"#
                ),
            ]
        )
    }

    #[test]
    fn escaped_quote_does_not_end_string() {
        assert_eq!(
            tokenize(r#""hello \"world\"" next"#),
            vec![
                (TokenKind::String, r#""hello \"world\"""#),
                (TokenKind::Identifier, "next"),
            ]
        );
    }

    #[test]
    fn closing_quote_after_even_backslashes_ends_string() {
        for source in [r#""hello\\" next"#, r#""hello\\\\" next"#] {
            let string_end = source.find(" next").unwrap();
            assert_eq!(
                tokenize(source),
                vec![
                    (TokenKind::String, &source[..string_end]),
                    (TokenKind::Identifier, "next"),
                ]
            );
        }
    }

    #[test]
    fn comment_runs_until_newline_or_eof() {
        assert_eq!(tokenize(";"), vec![(TokenKind::Comment, ";")]);
        assert_eq!(
            tokenize("; hello world"),
            vec![(TokenKind::Comment, "; hello world")]
        );
        assert_eq!(
            tokenize(";; first héllo 🐙\nnext\r\n; second\r\n"),
            vec![
                (TokenKind::Comment, ";; first héllo 🐙"),
                (TokenKind::Identifier, "next"),
                (TokenKind::Comment, "; second"),
            ]
        );
    }

    #[test]
    fn semicolon_delimits_identifiers_and_adjacent_tokens() {
        assert_eq!(
            tokenize("foo;comment\n\"bar\";trailing\n(a;mid\nb);end"),
            vec![
                (TokenKind::Identifier, "foo"),
                (TokenKind::Comment, ";comment"),
                (TokenKind::String, r#""bar""#),
                (TokenKind::Comment, ";trailing"),
                (TokenKind::OpenParen, "("),
                (TokenKind::Identifier, "a"),
                (TokenKind::Comment, ";mid"),
                (TokenKind::Identifier, "b"),
                (TokenKind::CloseParen, ")"),
                (TokenKind::Comment, ";end"),
            ]
        );
    }

    #[test]
    fn semicolon_inside_string_is_not_comment() {
        assert_eq!(
            tokenize(r#""a ; b" ; real comment"#),
            vec![
                (TokenKind::String, r#""a ; b""#),
                (TokenKind::Comment, "; real comment"),
            ]
        );
    }

    #[test]
    fn comment_ignores_quotes_and_parens() {
        assert_eq!(
            tokenize("; \"unterminated (paren\n(+ 1 2)"),
            vec![
                (TokenKind::Comment, "; \"unterminated (paren"),
                (TokenKind::OpenParen, "("),
                (TokenKind::Identifier, "+"),
                (TokenKind::Identifier, "1"),
                (TokenKind::Identifier, "2"),
                (TokenKind::CloseParen, ")"),
            ]
        );
    }

    #[test]
    fn single_quote_is_single_token() {
        assert_eq!(
            tokenize("' 'foo ''(a b)"),
            vec![
                (TokenKind::Quote, "'"),
                (TokenKind::Quote, "'"),
                (TokenKind::Identifier, "foo"),
                (TokenKind::Quote, "'"),
                (TokenKind::Quote, "'"),
                (TokenKind::OpenParen, "("),
                (TokenKind::Identifier, "a"),
                (TokenKind::Identifier, "b"),
                (TokenKind::CloseParen, ")"),
            ]
        );
    }

    #[test]
    fn single_quote_delimits_identifiers_and_adjacent_tokens() {
        assert_eq!(
            tokenize(r#"a'b "hi"'x (a)'b"#),
            vec![
                (TokenKind::Identifier, "a"),
                (TokenKind::Quote, "'"),
                (TokenKind::Identifier, "b"),
                (TokenKind::String, r#""hi""#),
                (TokenKind::Quote, "'"),
                (TokenKind::Identifier, "x"),
                (TokenKind::OpenParen, "("),
                (TokenKind::Identifier, "a"),
                (TokenKind::CloseParen, ")"),
                (TokenKind::Quote, "'"),
                (TokenKind::Identifier, "b"),
            ]
        );
    }

    #[test]
    fn single_quote_inside_string_is_not_quote_token() {
        assert_eq!(
            tokenize(r#""a ' b" 'x"#),
            vec![
                (TokenKind::String, r#""a ' b""#),
                (TokenKind::Quote, "'"),
                (TokenKind::Identifier, "x"),
            ]
        );
    }

    #[test]
    fn single_quote_inside_comment_is_not_quote_token() {
        assert_eq!(
            tokenize("; 'ignored\n'x"),
            vec![
                (TokenKind::Comment, "; 'ignored"),
                (TokenKind::Quote, "'"),
                (TokenKind::Identifier, "x"),
            ]
        );
    }
}
