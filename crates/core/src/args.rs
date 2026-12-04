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

//! Command-line arguments: [`Args`], for the `hardshell` shell, the `hardshelldb` server, and
//! `xtask`.
//!
//! This module wraps `nadir-core`'s parser, so the rest of the workspace never names a
//! `nadir-core` type, and reports [`ArgsError`], which carries a SQLSTATE like every other error
//! in the workspace.
//!
//! The parser understands `--flag`, `--key value`, `--key=value`, positional arguments, and a
//! bare `--`, after which every argument is positional. It has no list of the options a program
//! accepts. The program takes each option it understands, then calls [`Args::finish`], which
//! rejects any option that is left. An option's value is recognized only when the program asks
//! for that option, so take every option before calling `finish`.
//!
//! # Examples
//!
//! ```
//! use hardshell_core::args::Args;
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut args = Args::new(["fuzz-smoke", "--secs", "60", "--verbose", "varint"]);
//! assert_eq!(args.subcommand().as_deref(), Some("fuzz-smoke"));
//! let secs: u64 = args.parsed("--secs")?.unwrap_or(10);
//! let verbose = args.flag("--verbose");
//! let targets = args.finish()?;
//! assert_eq!((secs, verbose, targets), (60, true, vec!["varint".to_string()]));
//! # Ok(())
//! # }
//! ```

use std::fmt;
use std::str::FromStr;

use nadir_core::CoreError;

use crate::{SqlError, SqlState};

/// The arguments of one command line, which the program takes one piece at a time.
#[derive(Clone, Debug)]
pub struct Args(nadir_core::cli::Args);

impl Args {
    /// Creates a parser over `args`, which doesn't include the program's name.
    pub fn new<I>(args: I) -> Args
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        Args(nadir_core::cli::Args::new(args))
    }

    /// Creates a parser over the arguments of the current process, without the program's name.
    ///
    /// The invalid parts of an argument that isn't valid Unicode become U+FFFD, the replacement
    /// character.
    pub fn from_env() -> Args {
        Args(nadir_core::cli::Args::from_env())
    }

    /// Takes the first argument if it isn't an option, for programs of the form
    /// `program <command> …`. Call this before taking anything else.
    pub fn subcommand(&mut self) -> Option<String> {
        self.0.subcommand()
    }

    /// Takes the flag `name`, such as `"--verbose"`, and returns whether it was there.
    pub fn flag(&mut self, name: &str) -> bool {
        self.0.flag(name)
    }

    /// Takes the option `name`, such as `"--target"`, and its value, given as `--target varint`
    /// or `--target=varint`. Returns `Ok(None)` when the option isn't there.
    ///
    /// A next argument that starts with `--` isn't taken as the value; such a value needs the
    /// `=` form.
    ///
    /// # Errors
    ///
    /// [`ArgsError::MissingValue`] when the option is there with no value after it.
    pub fn value(&mut self, name: &str) -> Result<Option<String>, ArgsError> {
        self.0.value(name).map_err(ArgsError::from_nadir)
    }

    /// Takes the option `name` as [`Args::value`] does, and parses its value with
    /// [`FromStr`].
    ///
    /// # Errors
    ///
    /// [`ArgsError::MissingValue`] when the option is there with no value, and
    /// [`ArgsError::InvalidValue`] when the value doesn't parse as a `T`.
    pub fn parsed<T: FromStr>(&mut self, name: &str) -> Result<Option<T>, ArgsError> {
        self.0.parsed(name).map_err(ArgsError::from_nadir)
    }

    /// Finishes parsing, and returns the positional arguments in order, followed by every
    /// argument after a bare `--`.
    ///
    /// An argument counts as an option when it starts with `-`, except a lone `-` (which by
    /// convention means standard input) and negative numbers such as `-5`.
    ///
    /// # Errors
    ///
    /// [`ArgsError::Unexpected`] when an option is left that nothing took: an unknown option, an
    /// option given twice, or a flag given a value.
    pub fn finish(self) -> Result<Vec<String>, ArgsError> {
        self.0.finish().map_err(ArgsError::from_nadir)
    }
}

/// A command line that the program can't accept.
///
/// Every variant reports `22023` (`invalid_parameter_value`), the code PostgreSQL uses for a
/// setting or an argument that has a value it can't take.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ArgsError {
    /// An option that takes a value was given without one.
    MissingValue {
        /// The option, as the program named it, such as `--secs`.
        option: String,
    },
    /// An option's value didn't parse as the type the program asked for.
    InvalidValue {
        /// The option, as the program named it, such as `--secs`.
        option: String,
        /// The value as it was given.
        value: String,
    },
    /// An option that nothing took: an unknown option, an option given twice, or a flag given
    /// a value.
    Unexpected {
        /// The argument as it was given.
        argument: String,
    },
}

impl ArgsError {
    fn from_nadir(error: CoreError) -> ArgsError {
        match error {
            CoreError::MissingOptionValue { option } => ArgsError::MissingValue { option },
            CoreError::InvalidOptionValue { option, value } => {
                ArgsError::InvalidValue { option, value }
            }
            CoreError::UnexpectedArgument { argument } => ArgsError::Unexpected { argument },
            // `nadir-core`'s parser returns only the three variants above (its `cli.rs` in
            // 0.4.0), so this one is a bug in `nadir-core`, not bad input.
            CoreError::InvalidHexColor => {
                unreachable!("`nadir-core`'s argument parser reported a color error")
            }
        }
    }
}

impl fmt::Display for ArgsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArgsError::MissingValue { option } => write!(f, "option `{option}` needs a value"),
            ArgsError::InvalidValue { option, value } => {
                write!(f, "invalid value `{value}` for option `{option}`")
            }
            ArgsError::Unexpected { argument } => write!(f, "unexpected argument `{argument}`"),
        }
    }
}

impl std::error::Error for ArgsError {}

impl SqlError for ArgsError {
    fn sqlstate(&self) -> SqlState {
        match self {
            ArgsError::MissingValue { .. }
            | ArgsError::InvalidValue { .. }
            | ArgsError::Unexpected { .. } => SqlState::INVALID_PARAMETER_VALUE,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::{Args, ArgsError};
    use crate::{SqlError, SqlState};

    #[test]
    fn takes_a_subcommand_flags_and_values() {
        let mut args = Args::new([
            "fuzz-smoke",
            "--secs",
            "60",
            "--verbose",
            "--target=varint",
            "seed.bin",
        ]);
        assert_eq!(args.subcommand().as_deref(), Some("fuzz-smoke"));
        assert_eq!(args.parsed::<u64>("--secs"), Ok(Some(60)));
        assert!(args.flag("--verbose"));
        assert_eq!(args.value("--target"), Ok(Some("varint".to_string())));
        assert_eq!(args.finish(), Ok(vec!["seed.bin".to_string()]));
    }

    #[test]
    fn absent_options_are_none_and_absent_flags_false() {
        let mut args = Args::new(["--verbose"]);
        assert!(!args.flag("--quiet"));
        assert_eq!(args.value("--target"), Ok(None));
        assert_eq!(args.parsed::<u64>("--secs"), Ok(None));
        assert!(args.flag("--verbose"));
        assert_eq!(args.finish(), Ok(Vec::new()));
    }

    #[test]
    fn subcommand_is_none_when_an_option_comes_first() {
        let mut args = Args::new(["--verbose", "ci"]);
        assert_eq!(args.subcommand(), None);
    }

    #[test]
    fn everything_after_a_bare_double_dash_is_positional() {
        let mut args = Args::new(["a", "--", "--not-an-option", "-"]);
        assert!(!args.flag("--not-an-option"));
        assert_eq!(
            args.finish(),
            Ok(vec![
                "a".to_string(),
                "--not-an-option".to_string(),
                "-".to_string()
            ])
        );
    }

    #[test]
    fn a_lone_dash_and_negative_numbers_are_positional() {
        let args = Args::new(["-", "-5", "-0.5"]);
        assert_eq!(
            args.finish(),
            Ok(vec!["-".to_string(), "-5".to_string(), "-0.5".to_string()])
        );
    }

    #[test]
    fn rejects_an_option_without_its_value() {
        let mut at_end = Args::new(["--secs"]);
        assert_eq!(
            at_end.value("--secs"),
            Err(ArgsError::MissingValue {
                option: "--secs".to_string()
            })
        );
        let mut before_an_option = Args::new(["--secs", "--verbose"]);
        assert_eq!(
            before_an_option.parsed::<u64>("--secs"),
            Err(ArgsError::MissingValue {
                option: "--secs".to_string()
            })
        );
    }

    #[test]
    fn rejects_a_value_that_does_not_parse() {
        let mut args = Args::new(["--secs", "soon"]);
        assert_eq!(
            args.parsed::<u64>("--secs"),
            Err(ArgsError::InvalidValue {
                option: "--secs".to_string(),
                value: "soon".to_string()
            })
        );
    }

    #[test]
    fn rejects_options_that_nothing_took() {
        for (argv, argument) in [
            (&["--frobnicate"][..], "--frobnicate"),
            (&["--verbose", "--verbose"][..], "--verbose"),
            (&["--verbose=yes"][..], "--verbose=yes"),
        ] {
            let mut args = Args::new(argv.iter().copied());
            args.flag("--verbose");
            assert_eq!(
                args.finish(),
                Err(ArgsError::Unexpected {
                    argument: argument.to_string()
                }),
                "{argv:?}"
            );
        }
    }

    #[test]
    fn from_env_skips_the_program_name() {
        let expected = Args::new(std::env::args().skip(1)).finish();
        assert_eq!(Args::from_env().finish(), expected);
    }

    #[test]
    fn errors_format_as_one_lowercase_line() {
        let cases = [
            (
                ArgsError::MissingValue {
                    option: "--secs".to_string(),
                },
                "option `--secs` needs a value",
            ),
            (
                ArgsError::InvalidValue {
                    option: "--secs".to_string(),
                    value: "soon".to_string(),
                },
                "invalid value `soon` for option `--secs`",
            ),
            (
                ArgsError::Unexpected {
                    argument: "--frobnicate".to_string(),
                },
                "unexpected argument `--frobnicate`",
            ),
        ];
        for (err, message) in cases {
            assert_eq!(err.to_string(), message);
            assert_eq!(err.sqlstate(), SqlState::INVALID_PARAMETER_VALUE, "{err:?}");
            assert!(err.source().is_none(), "{err:?}");
        }
    }
}
