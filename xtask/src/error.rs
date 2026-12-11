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

//! The one error type of `xtask`: why a command couldn't start or finish its report.
//!
//! A check that runs and finds something wrong in the workspace doesn't return an error. It
//! returns [`Problem`](crate::problem::Problem)s, which the command prints, one per line. That
//! includes a check that can't read its input, such as a `cargo metadata` that fails because
//! `Cargo.lock` is stale: the check can't vouch for the workspace, so it fails like any other
//! problem would.

use std::error::Error as StdError;
use std::{fmt, io};

use hardshell_core::args::ArgsError;
use hardshell_core::{SqlError, SqlState};

use crate::fuzz_targets::TARGETS;

/// Why an `xtask` command couldn't run, or couldn't write its report.
#[derive(Debug)]
pub(crate) enum Error {
    /// An option on the command line was malformed or unknown.
    Args(ArgsError),
    /// The command line named no command.
    MissingCommand,
    /// The command line named a command that `xtask` doesn't have.
    UnknownCommand {
        /// The name as it was given.
        name: String,
    },
    /// The command line had an argument after the command, which no command takes.
    ExtraArgument {
        /// The argument as it was given.
        argument: String,
    },
    /// `fuzz-smoke --target` named a target that isn't registered.
    UnknownTarget {
        /// The name as it was given.
        name: String,
    },
    /// `fuzz-smoke --replay` came without `--target`, so the input has nothing to run through.
    ReplayNeedsTarget,
    /// `fuzz-smoke --replay` came with an option that only a fuzz run uses.
    NotWithReplay {
        /// The option, such as `--secs`.
        option: &'static str,
    },
    /// The current folder couldn't be read, to make a relative `--data-dir` absolute.
    CurrentDir(io::Error),
    /// Writing the report failed, for example because standard output was closed.
    Output(io::Error),
}

impl Error {
    /// Whether the error is in the command line, so the usage message should follow it.
    pub(crate) fn is_usage(&self) -> bool {
        match self {
            Error::Args(_)
            | Error::MissingCommand
            | Error::UnknownCommand { .. }
            | Error::ExtraArgument { .. }
            | Error::UnknownTarget { .. }
            | Error::ReplayNeedsTarget
            | Error::NotWithReplay { .. } => true,
            Error::CurrentDir(_) | Error::Output(_) => false,
        }
    }
}

impl From<ArgsError> for Error {
    fn from(error: ArgsError) -> Error {
        Error::Args(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Error {
        Error::Output(error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Args(_) => f.write_str("invalid command line"),
            Error::MissingCommand => f.write_str("no command given"),
            Error::UnknownCommand { name } => write!(f, "unknown command `{name}`"),
            Error::ExtraArgument { argument } => write!(f, "unexpected argument `{argument}`"),
            Error::UnknownTarget { name } => {
                let known: Vec<&str> = TARGETS.iter().map(|target| target.name).collect();
                write!(
                    f,
                    "unknown fuzz target `{name}`; the targets are {}",
                    known.join(", ")
                )
            }
            Error::ReplayNeedsTarget => f.write_str("`--replay` needs `--target`"),
            Error::NotWithReplay { option } => write!(f, "`{option}` doesn't apply to `--replay`"),
            Error::CurrentDir(_) => f.write_str("failed to read the current folder"),
            Error::Output(_) => f.write_str("failed to write the report"),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Error::Args(error) => Some(error),
            Error::CurrentDir(error) | Error::Output(error) => Some(error),
            Error::MissingCommand
            | Error::UnknownCommand { .. }
            | Error::ExtraArgument { .. }
            | Error::UnknownTarget { .. }
            | Error::ReplayNeedsTarget
            | Error::NotWithReplay { .. } => None,
        }
    }
}

impl SqlError for Error {
    fn sqlstate(&self) -> SqlState {
        match self {
            Error::Args(error) => error.sqlstate(),
            Error::MissingCommand
            | Error::UnknownCommand { .. }
            | Error::ExtraArgument { .. }
            | Error::UnknownTarget { .. }
            | Error::ReplayNeedsTarget
            | Error::NotWithReplay { .. } => SqlState::INVALID_PARAMETER_VALUE,
            Error::CurrentDir(_) | Error::Output(_) => SqlState::IO_ERROR,
        }
    }
}

/// Joins `error` and each of its sources with `: ` into one line, as the error pattern on
/// [`SqlError`] describes.
pub(crate) fn chain(error: &dyn StdError) -> String {
    let mut line = error.to_string();
    let mut source = error.source();
    while let Some(inner) = source {
        line.push_str(": ");
        line.push_str(&inner.to_string());
        source = inner.source();
    }
    line
}

#[cfg(test)]
mod tests {
    use std::io;

    use hardshell_core::args::Args;
    use hardshell_core::{SqlError, SqlState};

    use super::{Error, chain};

    fn args_error() -> Error {
        let mut args = Args::new(["--secs"]);
        Error::from(args.value("--secs").unwrap_err())
    }

    #[test]
    fn args_error_keeps_its_source_and_code() {
        let error = args_error();
        assert_eq!(
            chain(&error),
            "invalid command line: option `--secs` needs a value"
        );
        assert_eq!(error.sqlstate(), SqlState::INVALID_PARAMETER_VALUE);
    }

    #[test]
    fn usage_errors_report_invalid_parameter_value() {
        let errors = [
            Error::MissingCommand,
            Error::UnknownCommand {
                name: "frobnicate".to_owned(),
            },
            Error::ExtraArgument {
                argument: "extra".to_owned(),
            },
            Error::UnknownTarget {
                name: "nope".to_owned(),
            },
            Error::ReplayNeedsTarget,
            Error::NotWithReplay { option: "--secs" },
        ];
        let lines: Vec<String> = errors.iter().map(|error| chain(error)).collect();
        assert_eq!(
            lines,
            [
                "no command given",
                "unknown command `frobnicate`",
                "unexpected argument `extra`",
                "unknown fuzz target `nope`; the targets are varint",
                "`--replay` needs `--target`",
                "`--secs` doesn't apply to `--replay`",
            ]
        );
        for error in &errors {
            assert_eq!(error.sqlstate(), SqlState::INVALID_PARAMETER_VALUE);
            assert!(error.is_usage());
        }
        assert!(args_error().is_usage());
    }

    #[test]
    fn current_dir_error_reports_io_error() {
        let error = Error::CurrentDir(io::Error::from(io::ErrorKind::NotFound));
        assert_eq!(
            chain(&error),
            "failed to read the current folder: entity not found"
        );
        assert_eq!(error.sqlstate(), SqlState::IO_ERROR);
        assert!(!error.is_usage());
    }

    #[test]
    fn output_error_reports_io_error() {
        let error = Error::from(io::Error::from(io::ErrorKind::BrokenPipe));
        assert_eq!(chain(&error), "failed to write the report: broken pipe");
        assert_eq!(error.sqlstate(), SqlState::IO_ERROR);
        assert!(!error.is_usage());
    }
}
