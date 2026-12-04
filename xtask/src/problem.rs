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

//! What a check reports: one [`Problem`] per thing it found wrong, each printed on one line with
//! the file and line where it is, and [`report`], which prints a check's problems.

use std::fmt;
use std::io::{self, Write};

/// Where a problem is: nowhere in particular, in a file, or on a line of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    Nowhere,
    File(String),
    Line(String, usize),
}

/// One thing a check found wrong.
///
/// It prints as `file:line: message`, `file: message`, or `message`, with the file's path
/// relative to the workspace root and separated by `/` on every OS, so the lines are the same
/// everywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Problem {
    place: Place,
    message: String,
}

impl Problem {
    /// A problem that belongs to no file, such as a command that failed.
    pub(crate) fn new(message: impl Into<String>) -> Problem {
        Problem {
            place: Place::Nowhere,
            message: message.into(),
        }
    }

    /// A problem with a whole file, such as one that can't be read.
    pub(crate) fn in_file(file: &str, message: impl Into<String>) -> Problem {
        Problem {
            place: Place::File(file.to_owned()),
            message: message.into(),
        }
    }

    /// A problem on one line of a file, counted from 1.
    pub(crate) fn at_line(file: &str, line: usize, message: impl Into<String>) -> Problem {
        Problem {
            place: Place::Line(file.to_owned(), line),
            message: message.into(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.place {
            Place::Nowhere => f.write_str(&self.message),
            Place::File(file) => write!(f, "{file}: {}", self.message),
            Place::Line(file, line) => write!(f, "{file}:{line}: {}", self.message),
        }
    }
}

/// Prints each of a check's problems on its own line, then a last line that names the check and
/// says `ok` or how many problems it found. Returns whether the check passed.
///
/// # Errors
///
/// Returns the error from `out` when writing fails.
pub(crate) fn report(check: &str, problems: &[Problem], out: &mut dyn Write) -> io::Result<bool> {
    for problem in problems {
        writeln!(out, "{problem}")?;
    }
    match problems.len() {
        0 => writeln!(out, "{check}: ok")?,
        1 => writeln!(out, "{check}: 1 problem")?,
        count => writeln!(out, "{check}: {count} problems")?,
    }
    Ok(problems.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{Problem, report};

    #[test]
    fn problems_print_their_place_first() {
        let lines = [
            Problem::new("`cargo metadata` failed").to_string(),
            Problem::in_file("xtask/deps-allowlist.txt", "can't read the file").to_string(),
            Problem::at_line("crates/core/src/lib.rs", 12, "`unsafe` in code").to_string(),
        ];
        assert_eq!(
            lines,
            [
                "`cargo metadata` failed",
                "xtask/deps-allowlist.txt: can't read the file",
                "crates/core/src/lib.rs:12: `unsafe` in code",
            ]
        );
    }

    fn reported(problems: &[Problem]) -> (bool, String) {
        let mut out = Vec::new();
        let passed = report("deps", problems, &mut out).unwrap();
        (passed, String::from_utf8(out).unwrap())
    }

    #[test]
    fn report_says_ok_when_nothing_is_wrong() {
        assert_eq!(reported(&[]), (true, "deps: ok\n".to_owned()));
    }

    #[test]
    fn report_counts_one_problem() {
        assert_eq!(
            reported(&[Problem::new("first")]),
            (false, "first\ndeps: 1 problem\n".to_owned())
        );
    }

    #[test]
    fn report_counts_many_problems() {
        assert_eq!(
            reported(&[Problem::new("first"), Problem::new("second")]),
            (false, "first\nsecond\ndeps: 2 problems\n".to_owned())
        );
    }
}
