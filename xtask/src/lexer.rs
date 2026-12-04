// Copyright 2026 Joseph Anthony Abbott III
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! A small Rust lexer: it splits source text into identifiers, lifetimes, literals, and
//! punctuation, and drops comments.
//!
//! `unsafe-audit` and `release-no-testing` look for words such as `unsafe` in code, and a plain
//! text search can't tell code from a comment or a string that mentions the word. The lexer
//! knows just enough of Rust's syntax to tell them apart: line and block comments (block
//! comments nest), strings, raw strings such as `r#"…"#`, byte and C strings, character
//! literals, lifetimes such as `'unsafe_name`, and raw identifiers such as `r#unsafe`. It doesn't
//! check that the code is valid Rust; the compiler does that.

/// What kind of token a [`Token`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenKind {
    /// A word: a keyword such as `unsafe`, or a name such as `unsafe_code`. A raw identifier
    /// keeps its `r#` prefix, so `r#unsafe` never reads as the keyword.
    Ident,
    /// A lifetime or a label, such as `'a`, with its quote.
    Lifetime,
    /// A string, character, or number literal, with its quotes and any prefix.
    Literal,
    /// One character of punctuation, such as `#` or `(`.
    Punct,
}

/// One token, borrowed from the source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Token<'a> {
    /// What kind of token it is.
    pub(crate) kind: TokenKind,
    /// The token's text as it appears in the source.
    pub(crate) text: &'a str,
    /// The line it starts on, counted from 1.
    pub(crate) line: usize,
}

impl Token<'_> {
    /// Whether the token is the identifier `word`.
    pub(crate) fn is_ident(&self, word: &str) -> bool {
        self.kind == TokenKind::Ident && self.text == word
    }

    /// Whether the token is the punctuation character `c`.
    pub(crate) fn is_punct(&self, c: char) -> bool {
        self.kind == TokenKind::Punct && self.text.starts_with(c) && self.text.len() == c.len_utf8()
    }
}

/// Why a source text couldn't be split into tokens: something it opened, it never closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LexError {
    /// The line where the unclosed comment or literal starts, counted from 1.
    pub(crate) line: usize,
    /// What was left open, such as `unterminated block comment`.
    pub(crate) reason: &'static str,
}

/// Splits `src` into tokens, dropping whitespace and comments.
///
/// # Errors
///
/// A [`LexError`] when a block comment, a string, or a character literal isn't closed.
pub(crate) fn tokenize(src: &str) -> Result<Vec<Token<'_>>, LexError> {
    let mut lexer = Lexer {
        src,
        chars: src.char_indices().collect(),
        pos: 0,
        line: 1,
        tokens: Vec::new(),
    };
    lexer.run()?;
    Ok(lexer.tokens)
}

struct Lexer<'a> {
    src: &'a str,
    chars: Vec<(usize, char)>,
    /// The index into `chars` of the next character.
    pos: usize,
    line: usize,
    tokens: Vec<Token<'a>>,
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

impl<'a> Lexer<'a> {
    fn at(&self, index: usize) -> Option<char> {
        self.chars.get(index).map(|&(_, c)| c)
    }

    fn peek(&self) -> Option<char> {
        self.at(self.pos)
    }

    fn peek_at(&self, ahead: usize) -> Option<char> {
        self.at(self.pos + ahead)
    }

    /// The byte offset of the character at `index`, or the text's length past the end.
    fn offset(&self, index: usize) -> usize {
        self.chars
            .get(index)
            .map_or(self.src.len(), |&(offset, _)| offset)
    }

    /// Moves past one character, counting it if it ends a line.
    fn bump(&mut self) {
        if self.peek() == Some('\n') {
            self.line += 1;
        }
        self.pos += 1;
    }

    fn push(&mut self, kind: TokenKind, start: usize, line: usize) {
        let text = self
            .src
            .get(self.offset(start)..self.offset(self.pos))
            .unwrap_or_default();
        self.tokens.push(Token { kind, text, line });
    }

    fn run(&mut self) -> Result<(), LexError> {
        while let Some(c) = self.peek() {
            let start = self.pos;
            let line = self.line;
            if c.is_whitespace() {
                self.bump();
            } else if c == '/' && self.peek_at(1) == Some('/') {
                self.line_comment();
            } else if c == '/' && self.peek_at(1) == Some('*') {
                self.block_comment()?;
            } else if c == '"' {
                self.quoted('"', "unterminated string")?;
                self.push(TokenKind::Literal, start, line);
            } else if c == '\'' {
                self.quote_or_lifetime()?;
            } else if c.is_ascii_digit() {
                self.number();
                self.push(TokenKind::Literal, start, line);
            } else if is_ident_start(c) {
                self.word()?;
            } else {
                self.bump();
                self.push(TokenKind::Punct, start, line);
            }
        }
        Ok(())
    }

    fn line_comment(&mut self) {
        while let Some(c) = self.peek() {
            if c == '\n' {
                return;
            }
            self.bump();
        }
    }

    fn block_comment(&mut self) -> Result<(), LexError> {
        let line = self.line;
        self.pos += 2;
        let mut depth = 1_usize;
        while depth > 0 {
            match (self.peek(), self.peek_at(1)) {
                (None, _) => {
                    return Err(LexError {
                        line,
                        reason: "unterminated block comment",
                    });
                }
                (Some('/'), Some('*')) => {
                    self.pos += 2;
                    depth += 1;
                }
                (Some('*'), Some('/')) => {
                    self.pos += 2;
                    depth -= 1;
                }
                (Some(_), _) => self.bump(),
            }
        }
        Ok(())
    }

    /// Moves past a literal that opens with `quote` at the current position and closes at the
    /// next `quote` that a backslash doesn't escape.
    fn quoted(&mut self, quote: char, reason: &'static str) -> Result<(), LexError> {
        let line = self.line;
        self.bump();
        loop {
            match self.peek() {
                None => return Err(LexError { line, reason }),
                Some('\\') => {
                    self.bump();
                    if self.peek().is_some() {
                        self.bump();
                    }
                }
                Some(c) if c == quote => {
                    self.bump();
                    return Ok(());
                }
                Some(_) => self.bump(),
            }
        }
    }

    /// Moves past a raw string whose `#` marks start at the current position: `hashes` of them,
    /// then a quote, closed by a quote followed by as many `#` marks.
    fn raw_string(&mut self, hashes: usize) -> Result<(), LexError> {
        let line = self.line;
        self.pos += hashes + 1;
        loop {
            match self.peek() {
                None => {
                    return Err(LexError {
                        line,
                        reason: "unterminated raw string",
                    });
                }
                Some('"') if (1..=hashes).all(|ahead| self.peek_at(ahead) == Some('#')) => {
                    self.pos += hashes + 1;
                    return Ok(());
                }
                Some(_) => self.bump(),
            }
        }
    }

    /// Counts the `#` marks that start at `index`.
    fn hashes_at(&self, index: usize) -> usize {
        (index..).take_while(|&i| self.at(i) == Some('#')).count()
    }

    /// Reads a token that starts with a quote: a character literal such as `'a'` or `'\n'`, or
    /// a lifetime such as `'a` or `'r#a`.
    fn quote_or_lifetime(&mut self) -> Result<(), LexError> {
        let start = self.pos;
        let line = self.line;
        let next = self.peek_at(1);
        let after = self.peek_at(2);
        if next == Some('\\') || (next.is_some() && after == Some('\'')) {
            self.char_literal()?;
            self.push(TokenKind::Literal, start, line);
        } else if next == Some('r')
            && after == Some('#')
            && self.peek_at(3).is_some_and(is_ident_start)
        {
            self.pos += 3;
            self.ident_rest();
            self.push(TokenKind::Lifetime, start, line);
        } else if next.is_some_and(is_ident_start) {
            self.pos += 1;
            self.ident_rest();
            self.push(TokenKind::Lifetime, start, line);
        } else {
            self.bump();
            self.push(TokenKind::Punct, start, line);
        }
        Ok(())
    }

    /// Moves past a character literal, which must close on the line it opens.
    fn char_literal(&mut self) -> Result<(), LexError> {
        let line = self.line;
        let unterminated = LexError {
            line,
            reason: "unterminated character literal",
        };
        self.bump();
        loop {
            match self.peek() {
                None | Some('\n') => return Err(unterminated),
                Some('\\') => {
                    self.bump();
                    match self.peek() {
                        None | Some('\n') => return Err(unterminated),
                        Some(_) => self.bump(),
                    }
                }
                Some('\'') => {
                    self.bump();
                    return Ok(());
                }
                Some(_) => self.bump(),
            }
        }
    }

    fn number(&mut self) {
        self.ident_rest();
        if self.peek() == Some('.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
            self.ident_rest();
        }
    }

    fn ident_rest(&mut self) {
        while self.peek().is_some_and(is_ident_continue) {
            self.pos += 1;
        }
    }

    /// Reads a token that starts with a letter: an identifier, a raw identifier, or a literal
    /// with a prefix (`b'x'`, `b"…"`, `c"…"`, `r"…"`, `br#"…"#`, and `cr"…"`).
    fn word(&mut self) -> Result<(), LexError> {
        let start = self.pos;
        let line = self.line;
        self.ident_rest();
        let word = self
            .src
            .get(self.offset(start)..self.offset(self.pos))
            .unwrap_or_default();
        match (word, self.peek()) {
            ("b" | "c", Some('"')) => {
                self.quoted('"', "unterminated string")?;
                self.push(TokenKind::Literal, start, line);
            }
            ("b", Some('\'')) => {
                self.char_literal()?;
                self.push(TokenKind::Literal, start, line);
            }
            ("r" | "br" | "cr", Some('"' | '#')) => {
                let hashes = self.hashes_at(self.pos);
                if self.at(self.pos + hashes) == Some('"') {
                    self.raw_string(hashes)?;
                    self.push(TokenKind::Literal, start, line);
                } else if word == "r" && hashes == 1 && self.peek_at(1).is_some_and(is_ident_start)
                {
                    self.pos += 1;
                    self.ident_rest();
                    self.push(TokenKind::Ident, start, line);
                } else {
                    self.push(TokenKind::Ident, start, line);
                }
            }
            _ => self.push(TokenKind::Ident, start, line),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use hardshell_core::testing;

    use super::{LexError, TokenKind, tokenize};

    /// The tokens of `src` as `(kind, text, line)`.
    fn tokens(src: &str) -> Vec<(TokenKind, &str, usize)> {
        tokenize(src)
            .unwrap()
            .into_iter()
            .map(|token| (token.kind, token.text, token.line))
            .collect()
    }

    /// The identifiers in `src`, in order.
    fn idents(src: &str) -> Vec<&str> {
        tokenize(src)
            .unwrap()
            .into_iter()
            .filter(|token| token.kind == TokenKind::Ident)
            .map(|token| token.text)
            .collect()
    }

    #[test]
    fn splits_code_into_tokens_with_lines() {
        use TokenKind::{Ident, Lifetime, Literal, Punct};
        assert_eq!(
            tokens("#![forbid(unsafe_code)]\nfn f<'a>(x: &'a u8) -> u32 { 0x1F_u32 }"),
            [
                (Punct, "#", 1),
                (Punct, "!", 1),
                (Punct, "[", 1),
                (Ident, "forbid", 1),
                (Punct, "(", 1),
                (Ident, "unsafe_code", 1),
                (Punct, ")", 1),
                (Punct, "]", 1),
                (Ident, "fn", 2),
                (Ident, "f", 2),
                (Punct, "<", 2),
                (Lifetime, "'a", 2),
                (Punct, ">", 2),
                (Punct, "(", 2),
                (Ident, "x", 2),
                (Punct, ":", 2),
                (Punct, "&", 2),
                (Lifetime, "'a", 2),
                (Ident, "u8", 2),
                (Punct, ")", 2),
                (Punct, "-", 2),
                (Punct, ">", 2),
                (Ident, "u32", 2),
                (Punct, "{", 2),
                (Literal, "0x1F_u32", 2),
                (Punct, "}", 2),
            ]
        );
    }

    #[test]
    fn drops_line_and_doc_comments() {
        assert_eq!(
            idents("a // unsafe\n/// unsafe docs\n//! unsafe\nb"),
            ["a", "b"]
        );
    }

    #[test]
    fn drops_nested_block_comments() {
        let src = "a /* outer /* inner unsafe */ still unsafe */ b /** doc unsafe */ c";
        assert_eq!(idents(src), ["a", "b", "c"]);
    }

    #[test]
    fn counts_lines_inside_comments_and_strings() {
        let src = "/* one\ntwo */ a \"x\ny\" b r#\"p\nq\"# c";
        let lines: Vec<(&str, usize)> = tokenize(src)
            .unwrap()
            .into_iter()
            .filter(|token| token.kind == TokenKind::Ident)
            .map(|token| (token.text, token.line))
            .collect();
        assert_eq!(lines, [("a", 2), ("b", 3), ("c", 4)]);
    }

    #[test]
    fn keeps_strings_as_literals() {
        assert_eq!(
            tokens(r#"x = "unsafe \" still inside";"#)[2],
            (TokenKind::Literal, r#""unsafe \" still inside""#, 1)
        );
        assert_eq!(idents(r#"a "unsafe \\" b"#), ["a", "b"]);
    }

    #[test]
    fn keeps_raw_strings_as_literals() {
        let src = r####"a r#"unsafe "quoted" text"# b r"unsafe" c r##"x"#y unsafe"## d"####;
        assert_eq!(idents(src), ["a", "b", "c", "d"]);
    }

    #[test]
    fn keeps_byte_and_c_strings_as_literals() {
        let src = r###"a b"unsafe" b br#"unsafe "x" "# c c"unsafe" d cr"unsafe" e b'u' f"###;
        assert_eq!(idents(src), ["a", "b", "c", "d", "e", "f"]);
    }

    #[test]
    fn tells_character_literals_from_lifetimes() {
        use TokenKind::{Ident, Lifetime, Literal};
        let kinds: Vec<(TokenKind, &str)> =
            tokenize(r"'a' '\'' '\u{1F600}' '\\' 'unsafe_name 'r#a x")
                .unwrap()
                .into_iter()
                .map(|token| (token.kind, token.text))
                .collect();
        assert_eq!(
            kinds,
            [
                (Literal, "'a'"),
                (Literal, r"'\''"),
                (Literal, r"'\u{1F600}'"),
                (Literal, r"'\\'"),
                (Lifetime, "'unsafe_name"),
                (Lifetime, "'r#a"),
                (Ident, "x"),
            ]
        );
    }

    #[test]
    fn a_quote_character_does_not_open_a_string() {
        assert_eq!(idents(r#"a '"' unsafe '"' b"#), ["a", "unsafe", "b"]);
    }

    #[test]
    fn keeps_raw_identifiers_whole() {
        assert_eq!(
            idents("r#unsafe r#match unsafe"),
            ["r#unsafe", "r#match", "unsafe"]
        );
    }

    #[test]
    fn reads_numbers_without_splitting_identifiers() {
        assert_eq!(
            tokens("1.5 1..2 x.0"),
            [
                (TokenKind::Literal, "1.5", 1),
                (TokenKind::Literal, "1", 1),
                (TokenKind::Punct, ".", 1),
                (TokenKind::Punct, ".", 1),
                (TokenKind::Literal, "2", 1),
                (TokenKind::Ident, "x", 1),
                (TokenKind::Punct, ".", 1),
                (TokenKind::Literal, "0", 1),
            ]
        );
    }

    #[test]
    fn reads_unicode_identifiers_and_punctuation() {
        assert_eq!(idents("größe → ß"), ["größe", "ß"]);
    }

    #[test]
    fn matches_identifiers_and_punctuation_exactly() {
        let all = tokenize("unsafe_code # ##").unwrap();
        assert!(all[0].is_ident("unsafe_code"));
        assert!(!all[0].is_ident("unsafe"));
        assert!(all[1].is_punct('#'));
        assert!(!all[1].is_punct('!'));
        assert!(!all[0].is_punct('u'));
    }

    fn error(src: &str) -> LexError {
        tokenize(src).unwrap_err()
    }

    #[test]
    fn rejects_unterminated_comments_and_literals() {
        let cases = [
            ("a\n/* /* */", 2, "unterminated block comment"),
            ("a\n\n\"abc", 3, "unterminated string"),
            ("\"abc\\", 1, "unterminated string"),
            ("b\"abc", 1, "unterminated string"),
            ("r#\"abc\"", 1, "unterminated raw string"),
            ("'\\", 1, "unterminated character literal"),
            ("'\\\n'", 1, "unterminated character literal"),
            ("b'ab\n'", 1, "unterminated character literal"),
        ];
        for (src, line, reason) in cases {
            assert_eq!(error(src), LexError { line, reason }, "{src:?}");
        }
    }

    #[test]
    fn treats_a_lone_quote_as_punctuation() {
        assert_eq!(tokens("' "), [(TokenKind::Punct, "'", 1)]);
    }

    /// Characters that exercise every branch of the lexer, so random strings of them reach
    /// deep into it.
    const ALPHABET: &[char] = &[
        '/', '*', '"', '\'', '\\', '#', 'r', 'b', 'c', 'u', 'n', '_', '1', '.', ' ', '\n', '{',
        '}', 'é', '→',
    ];

    #[test]
    fn never_panics_on_random_text() {
        testing::check_sized(
            "lexer_never_panics",
            2_000,
            |rng, size| {
                let len = rng.below(u64::from(size) * 4 + 1);
                let choices = u64::try_from(ALPHABET.len()).unwrap();
                (0..len)
                    .map(|_| ALPHABET[usize::try_from(rng.below(choices)).unwrap()])
                    .collect::<String>()
            },
            |src| {
                // Every token is a piece of the source, in order, on a line that exists.
                let Ok(all) = tokenize(src) else {
                    return Ok(());
                };
                let lines = src.matches('\n').count() + 1;
                let mut rest: &str = src;
                for token in all {
                    let Some(at) = rest.find(token.text) else {
                        return Err(format!("token {token:?} isn't in order in the source"));
                    };
                    rest = &rest[at + token.text.len()..];
                    if token.text.is_empty() || token.line > lines {
                        return Err(format!("token {token:?} is malformed"));
                    }
                }
                Ok(())
            },
        );
    }
}
