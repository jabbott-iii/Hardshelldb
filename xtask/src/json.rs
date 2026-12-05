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

//! A reader for JSON (RFC 8259), enough to read what `cargo metadata` prints.
//!
//! `xtask` reads the workspace's packages and dependencies from `cargo metadata`, which prints
//! JSON, and the workspace takes no third-party crates (ADR-0004), so the reader is written
//! here. It keeps numbers as their text, because the checks only compare them, and it never
//! panics: malformed input, including nesting deeper than [`MAX_DEPTH`], is a [`JsonError`].

use std::fmt;

/// The deepest nesting of arrays and objects that [`parse`] accepts. `cargo metadata` nests
/// about six levels deep; the limit keeps a malformed input from exhausting the stack.
pub(crate) const MAX_DEPTH: usize = 128;

/// A JSON value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number, kept as its text, such as `-1.5e3`.
    Number(String),
    /// A string, with its escapes decoded.
    String(String),
    /// An array.
    Array(Vec<Json>),
    /// An object's members, in the order they appear, duplicates included.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// Returns the value of the first member named `key`, if this is an object that has one.
    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(members) => members
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            Json::Null | Json::Bool(_) | Json::Number(_) | Json::String(_) | Json::Array(_) => None,
        }
    }

    /// Returns the string, if this is one.
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            Json::Null | Json::Bool(_) | Json::Number(_) | Json::Array(_) | Json::Object(_) => None,
        }
    }

    /// Returns the elements, if this is an array.
    pub(crate) fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            Json::Null | Json::Bool(_) | Json::Number(_) | Json::String(_) | Json::Object(_) => {
                None
            }
        }
    }
}

/// Why a text isn't JSON, and the byte offset where reading stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct JsonError {
    /// The offset, in bytes from the start of the text, of the byte that couldn't be read.
    pub(crate) offset: usize,
    /// What was wrong there, such as `unterminated string`.
    pub(crate) reason: &'static str,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at byte {}", self.reason, self.offset)
    }
}

/// Reads `text` as one JSON value, with optional whitespace around it.
///
/// # Errors
///
/// A [`JsonError`] when `text` isn't exactly one JSON value, or nests arrays and objects deeper
/// than [`MAX_DEPTH`].
pub(crate) fn parse(text: &str) -> Result<Json, JsonError> {
    let mut parser = Parser {
        text,
        bytes: text.as_bytes(),
        pos: 0,
    };
    let value = parser.value(0)?;
    parser.skip_whitespace();
    if parser.pos < parser.bytes.len() {
        return Err(parser.error("trailing characters after the value"));
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn error(&self, reason: &'static str) -> JsonError {
        JsonError {
            offset: self.pos,
            reason,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_whitespace(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.peek() {
            self.pos += 1;
        }
    }

    /// Takes `byte` if it is next, after any whitespace.
    fn eat(&mut self, byte: u8) -> bool {
        self.skip_whitespace();
        if self.peek() == Some(byte) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, JsonError> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'{') => self.object(depth + 1),
            Some(b'[') => self.array(depth + 1),
            Some(b'"') => self.string().map(Json::String),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'n') => self.word("null", Json::Null),
            Some(_) => Err(self.error("expected a value")),
            None => Err(self.error("unexpected end of input")),
        }
    }

    fn word(&mut self, word: &'static str, value: Json) -> Result<Json, JsonError> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(self.error("expected a value"))
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, JsonError> {
        if depth > MAX_DEPTH {
            return Err(self.error("arrays and objects nested too deeply"));
        }
        self.pos += 1;
        let mut members = Vec::new();
        if self.eat(b'}') {
            return Ok(Json::Object(members));
        }
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected a member name"));
            }
            let name = self.string()?;
            if !self.eat(b':') {
                return Err(self.error("expected `:` after a member name"));
            }
            let value = self.value(depth)?;
            members.push((name, value));
            if self.eat(b',') {
                continue;
            }
            if self.eat(b'}') {
                return Ok(Json::Object(members));
            }
            return Err(self.error("expected `,` or `}` in an object"));
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, JsonError> {
        if depth > MAX_DEPTH {
            return Err(self.error("arrays and objects nested too deeply"));
        }
        self.pos += 1;
        let mut items = Vec::new();
        if self.eat(b']') {
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value(depth)?);
            if self.eat(b',') {
                continue;
            }
            if self.eat(b']') {
                return Ok(Json::Array(items));
            }
            return Err(self.error("expected `,` or `]` in an array"));
        }
    }

    /// Reads a number, checking it against JSON's grammar:
    /// `-? (0 | [1-9][0-9]*) (. [0-9]+)? ([eE] [+-]? [0-9]+)?`.
    fn number(&mut self) -> Result<Json, JsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => self.digits(),
            _ => return Err(self.error("expected a digit")),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("expected a digit after `.`"));
            }
            self.digits();
        }
        if let Some(b'e' | b'E') = self.peek() {
            self.pos += 1;
            if let Some(b'+' | b'-') = self.peek() {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("expected a digit in an exponent"));
            }
            self.digits();
        }
        // Every byte taken is ASCII, so both ends are character boundaries.
        match self.text.get(start..self.pos) {
            Some(text) => Ok(Json::Number(text.to_owned())),
            None => Err(self.error("a number ends inside a character")),
        }
    }

    fn digits(&mut self) {
        while let Some(b'0'..=b'9') = self.peek() {
            self.pos += 1;
        }
    }

    /// Reads a string whose opening quote is the next byte, decoding its escapes.
    fn string(&mut self) -> Result<String, JsonError> {
        self.pos += 1;
        let mut out = String::new();
        let mut run_start = self.pos;
        loop {
            match self.peek() {
                None => return Err(self.error("unterminated string")),
                Some(b'"') => {
                    self.push_run(&mut out, run_start)?;
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.push_run(&mut out, run_start)?;
                    self.pos += 1;
                    out.push(self.escape()?);
                    run_start = self.pos;
                }
                Some(0x00..=0x1f) => {
                    return Err(self.error("control character in a string"));
                }
                Some(_) => self.pos += 1,
            }
        }
    }

    /// Appends the bytes from `start` to the current position, which both sit next to an ASCII
    /// byte, so the slice is whole characters.
    fn push_run(&self, out: &mut String, start: usize) -> Result<(), JsonError> {
        match self.text.get(start..self.pos) {
            Some(run) => {
                out.push_str(run);
                Ok(())
            }
            None => Err(self.error("a string ends inside a character")),
        }
    }

    /// Decodes the escape after a backslash, including a UTF-16 surrogate pair written as two
    /// `\u` escapes.
    fn escape(&mut self) -> Result<char, JsonError> {
        let byte = self
            .peek()
            .ok_or_else(|| self.error("unterminated string"))?;
        self.pos += 1;
        let simple = match byte {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => return self.unicode_escape(),
            _ => return Err(self.error("invalid escape")),
        };
        Ok(simple)
    }

    fn unicode_escape(&mut self) -> Result<char, JsonError> {
        let first = self.hex4()?;
        let code = match first {
            0xD800..=0xDBFF => {
                if !self.bytes[self.pos..].starts_with(b"\\u") {
                    return Err(self.error("unpaired surrogate in a `\\u` escape"));
                }
                self.pos += 2;
                let second = self.hex4()?;
                if !(0xDC00..=0xDFFF).contains(&second) {
                    return Err(self.error("unpaired surrogate in a `\\u` escape"));
                }
                0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
            }
            0xDC00..=0xDFFF => return Err(self.error("unpaired surrogate in a `\\u` escape")),
            _ => first,
        };
        char::from_u32(code).ok_or_else(|| self.error("invalid `\\u` escape"))
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let mut value = 0;
        for _ in 0..4 {
            // `char::from` turns the byte into the character with the same code point, from
            // U+0000 to U+00FF, and `to_digit` accepts only ASCII digits and letters, so a byte
            // of a character outside ASCII is never a digit.
            let digit = self
                .peek()
                .and_then(|byte| char::from(byte).to_digit(16))
                .ok_or_else(|| self.error("expected four hex digits in a `\\u` escape"))?;
            value = value * 16 + digit;
            self.pos += 1;
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use hardshell_core::testing;

    use super::{Json, JsonError, MAX_DEPTH, parse};

    fn error(text: &str) -> (usize, &'static str) {
        let JsonError { offset, reason } = parse(text).unwrap_err();
        (offset, reason)
    }

    #[test]
    fn reads_every_kind_of_value() {
        let value = parse(r#" {"a": [null, true, false, -1.5e3, 0, "x"], "b": {}} "#).unwrap();
        assert_eq!(
            value,
            Json::Object(vec![
                (
                    "a".to_owned(),
                    Json::Array(vec![
                        Json::Null,
                        Json::Bool(true),
                        Json::Bool(false),
                        Json::Number("-1.5e3".to_owned()),
                        Json::Number("0".to_owned()),
                        Json::String("x".to_owned()),
                    ])
                ),
                ("b".to_owned(), Json::Object(Vec::new())),
            ])
        );
    }

    #[test]
    fn get_finds_the_first_member_with_the_name() {
        let value = parse(r#"{"a": "first", "a": "second"}"#).unwrap();
        assert_eq!(value.get("a").and_then(Json::as_str), Some("first"));
        assert_eq!(value.get("b"), None);
        assert_eq!(Json::Null.get("a"), None);
    }

    #[test]
    fn accessors_return_none_for_other_kinds() {
        assert_eq!(Json::Null.as_str(), None);
        assert_eq!(Json::String("x".to_owned()).as_array(), None);
        assert_eq!(Json::Array(Vec::new()).as_array(), Some(&[][..]));
    }

    #[test]
    fn decodes_escapes() {
        let value = parse(r#""\"\\\/\b\f\n\r\t\u00e9\u20AC\ud83d\ude00 é""#).unwrap();
        assert_eq!(
            value,
            Json::String("\"\\/\u{8}\u{c}\n\r\té€😀 é".to_owned())
        );
    }

    #[test]
    fn reads_hex_digits_in_either_case() {
        assert_eq!(
            parse(r#""\u09af\u0AF0""#).unwrap(),
            Json::String("\u{9af}\u{af0}".to_owned())
        );
    }

    #[test]
    fn rejects_a_unicode_escape_without_four_hex_digits() {
        // The byte on each side of each range of hex digits (`/` and `:`, `@` and `G`, and
        // `` ` `` and `g`), a byte of a character outside ASCII, and the end of the input.
        for text in [
            r#""\u12/4""#,
            r#""\u12:4""#,
            r#""\u12@4""#,
            r#""\u12G4""#,
            r#""\u12`4""#,
            r#""\u12g4""#,
            "\"\\u12é4\"",
            "\"\\u12",
        ] {
            assert_eq!(
                error(text),
                (5, "expected four hex digits in a `\\u` escape"),
                "{text}"
            );
        }
    }

    #[test]
    fn rejects_bad_escapes_and_surrogates() {
        assert_eq!(error(r#""\x""#), (3, "invalid escape"));
        assert_eq!(
            error(r#""\u12g4""#),
            (5, "expected four hex digits in a `\\u` escape")
        );
        assert_eq!(
            error(r#""\ud83d""#),
            (7, "unpaired surrogate in a `\\u` escape")
        );
        assert_eq!(
            error(r#""\ud83d\u0041""#),
            (13, "unpaired surrogate in a `\\u` escape")
        );
        assert_eq!(
            error(r#""\ude00""#),
            (7, "unpaired surrogate in a `\\u` escape")
        );
    }

    #[test]
    fn rejects_unterminated_strings_and_control_characters() {
        assert_eq!(error(r#""abc"#), (4, "unterminated string"));
        assert_eq!(error("\"a\\"), (3, "unterminated string"));
        assert_eq!(error("\"a\nb\""), (2, "control character in a string"));
    }

    #[test]
    fn rejects_numbers_outside_the_grammar() {
        assert_eq!(error("-"), (1, "expected a digit"));
        assert_eq!(error("1."), (2, "expected a digit after `.`"));
        assert_eq!(error("1e"), (2, "expected a digit in an exponent"));
        assert_eq!(error("01"), (1, "trailing characters after the value"));
        assert_eq!(error("+1"), (0, "expected a value"));
    }

    #[test]
    fn rejects_malformed_arrays_and_objects() {
        assert_eq!(error("[1,]"), (3, "expected a value"));
        assert_eq!(error("[1 2]"), (3, "expected `,` or `]` in an array"));
        assert_eq!(error(r#"{"a" 1}"#), (5, "expected `:` after a member name"));
        assert_eq!(error(r#"{"a": 1,}"#), (8, "expected a member name"));
        assert_eq!(
            error(r#"{"a": 1 "b"}"#),
            (8, "expected `,` or `}` in an object")
        );
        assert_eq!(error("{1: 2}"), (1, "expected a member name"));
    }

    #[test]
    fn rejects_empty_and_trailing_input() {
        assert_eq!(error(""), (0, "unexpected end of input"));
        assert_eq!(error("  "), (2, "unexpected end of input"));
        assert_eq!(error("nul"), (0, "expected a value"));
        assert_eq!(
            error("true false"),
            (5, "trailing characters after the value")
        );
    }

    #[test]
    fn accepts_nesting_up_to_the_limit() {
        let text = "[".repeat(MAX_DEPTH) + &"]".repeat(MAX_DEPTH);
        assert!(parse(&text).is_ok());
    }

    #[test]
    fn rejects_nesting_past_the_limit() {
        let text = "[".repeat(MAX_DEPTH + 1) + &"]".repeat(MAX_DEPTH + 1);
        assert_eq!(
            error(&text),
            (MAX_DEPTH, "arrays and objects nested too deeply")
        );
        let text = r#"{"a":"#.repeat(MAX_DEPTH + 1);
        assert_eq!(
            error(&text),
            (5 * MAX_DEPTH, "arrays and objects nested too deeply")
        );
    }

    /// Characters that exercise every branch of the reader, so random strings of them reach
    /// deep into it.
    const ALPHABET: &[char] = &[
        '{', '}', '[', ']', '"', '\\', ':', ',', ' ', '\n', '-', '+', '.', '0', '1', '9', 'e', 'E',
        'u', 'd', '8', 'D', 'c', 't', 'r', 'f', 'a', 'l', 's', 'n', '\u{1}', 'é', '😀',
    ];

    #[test]
    fn never_panics_on_random_text() {
        testing::check_sized(
            "json_never_panics",
            2_000,
            |rng, size| {
                let len = rng.below(u64::from(size) * 4 + 1);
                let choices = u64::try_from(ALPHABET.len()).unwrap();
                (0..len)
                    .map(|_| ALPHABET[usize::try_from(rng.below(choices)).unwrap()])
                    .collect::<String>()
            },
            |text| {
                // Reaching here without a panic is the property; a value or an error both pass.
                let _ = parse(text);
                Ok(())
            },
        );
    }
}
