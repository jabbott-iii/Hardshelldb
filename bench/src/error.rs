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

//! The one error type of `hardshell-bench`: [`BenchError`].
//!
//! A benchmark that runs and turns out slower than its baseline, or misses its budget, isn't an
//! error. The run reports it as a problem and fails. An error means the run couldn't measure at
//! all: a bad command line, a file it couldn't read or write, or a baseline it couldn't parse.

use std::error::Error as StdError;
use std::{fmt, io};

use hardshell_core::args::ArgsError;
use hardshell_core::{SqlError, SqlState};

/// Why a benchmark run couldn't start or finish.
#[derive(Debug)]
#[non_exhaustive]
pub enum BenchError {
    /// An option on the command line was malformed or unknown.
    Args(ArgsError),
    /// The command line had more than one filter.
    ExtraArgument {
        /// The argument after the filter, as it was given.
        argument: String,
    },
    /// Two options that can't be used together were both given.
    Conflict {
        /// The first option, such as `--smoke`.
        first: &'static str,
        /// The second option, such as `--save-baseline`.
        second: &'static str,
    },
    /// A filter came with an option that runs no benchmark.
    FilterNotAllowed {
        /// The option, such as `--machine`.
        option: &'static str,
    },
    /// The filter matched no benchmark's name.
    NoMatch {
        /// The filter as it was given.
        filter: String,
    },
    /// `--save-baseline` ran on a machine without an ID, so the baseline has no file to go in.
    UnknownMachine,
    /// A file operation failed.
    Io {
        /// What was being done, such as ``failed to read `bench/baseline/x.txt` ``.
        action: String,
        /// The error the OS reported.
        source: io::Error,
    },
    /// A baseline file holds a line that doesn't parse.
    Baseline {
        /// The file's path, as the report shows it.
        path: String,
        /// The line, counted from 1.
        line: usize,
        /// What is wrong with it.
        reason: String,
    },
}

impl BenchError {
    /// A file operation's error, with what was being done when it failed.
    pub fn io(action: impl Into<String>, source: io::Error) -> BenchError {
        BenchError::Io {
            action: action.into(),
            source,
        }
    }

    /// Whether the error is in the command line, so the usage message should follow it.
    pub fn is_usage(&self) -> bool {
        match self {
            BenchError::Args(_)
            | BenchError::ExtraArgument { .. }
            | BenchError::Conflict { .. }
            | BenchError::FilterNotAllowed { .. }
            | BenchError::NoMatch { .. } => true,
            BenchError::UnknownMachine | BenchError::Io { .. } | BenchError::Baseline { .. } => {
                false
            }
        }
    }
}

impl From<ArgsError> for BenchError {
    fn from(error: ArgsError) -> BenchError {
        BenchError::Args(error)
    }
}

impl fmt::Display for BenchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BenchError::Args(_) => f.write_str("invalid command line"),
            BenchError::ExtraArgument { argument } => {
                write!(
                    f,
                    "unexpected argument `{argument}`: give one filter at most"
                )
            }
            BenchError::Conflict { first, second } => {
                write!(f, "`{first}` and `{second}` can't be used together")
            }
            BenchError::FilterNotAllowed { option } => write!(f, "`{option}` takes no filter"),
            BenchError::NoMatch { filter } => write!(f, "no benchmark name contains `{filter}`"),
            BenchError::UnknownMachine => f.write_str(
                "can't save a baseline: this machine has no ID, because its CPU model, core \
                 count, or RAM is unknown",
            ),
            BenchError::Io { action, .. } => f.write_str(action),
            BenchError::Baseline { path, line, reason } => write!(f, "{path}:{line}: {reason}"),
        }
    }
}

impl StdError for BenchError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            BenchError::Args(error) => Some(error),
            BenchError::Io { source, .. } => Some(source),
            BenchError::ExtraArgument { .. }
            | BenchError::Conflict { .. }
            | BenchError::FilterNotAllowed { .. }
            | BenchError::NoMatch { .. }
            | BenchError::UnknownMachine
            | BenchError::Baseline { .. } => None,
        }
    }
}

impl SqlError for BenchError {
    fn sqlstate(&self) -> SqlState {
        match self {
            BenchError::Args(error) => error.sqlstate(),
            BenchError::ExtraArgument { .. }
            | BenchError::Conflict { .. }
            | BenchError::FilterNotAllowed { .. }
            | BenchError::NoMatch { .. } => SqlState::INVALID_PARAMETER_VALUE,
            BenchError::UnknownMachine => SqlState::FEATURE_NOT_SUPPORTED,
            BenchError::Io { .. } => SqlState::IO_ERROR,
            BenchError::Baseline { .. } => SqlState::INVALID_TEXT_REPRESENTATION,
        }
    }
}

/// Joins `error` and each of its sources with `: ` into one line.
pub fn chain(error: &dyn StdError) -> String {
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

    use super::{BenchError, chain};

    #[test]
    fn usage_errors_report_invalid_parameter_value() {
        let mut args = Args::new(["--data-dir"]);
        let errors = [
            BenchError::from(args.value("--data-dir").unwrap_err()),
            BenchError::ExtraArgument {
                argument: "two".to_owned(),
            },
            BenchError::Conflict {
                first: "--smoke",
                second: "--save-baseline",
            },
            BenchError::FilterNotAllowed {
                option: "--machine",
            },
            BenchError::NoMatch {
                filter: "nope".to_owned(),
            },
        ];
        let lines: Vec<String> = errors.iter().map(|error| chain(error)).collect();
        assert_eq!(
            lines,
            [
                "invalid command line: option `--data-dir` needs a value",
                "unexpected argument `two`: give one filter at most",
                "`--smoke` and `--save-baseline` can't be used together",
                "`--machine` takes no filter",
                "no benchmark name contains `nope`",
            ]
        );
        for error in &errors {
            assert_eq!(error.sqlstate(), SqlState::INVALID_PARAMETER_VALUE);
            assert!(error.is_usage());
        }
    }

    #[test]
    fn unknown_machine_reports_feature_not_supported() {
        let error = BenchError::UnknownMachine;
        assert_eq!(
            chain(&error),
            "can't save a baseline: this machine has no ID, because its CPU model, core count, \
             or RAM is unknown"
        );
        assert_eq!(error.sqlstate(), SqlState::FEATURE_NOT_SUPPORTED);
        assert!(!error.is_usage());
    }

    #[test]
    fn io_error_keeps_its_source() {
        let error = BenchError::io(
            "failed to create `target/bench-data`",
            io::Error::from(io::ErrorKind::PermissionDenied),
        );
        assert_eq!(
            chain(&error),
            "failed to create `target/bench-data`: permission denied"
        );
        assert_eq!(error.sqlstate(), SqlState::IO_ERROR);
        assert!(!error.is_usage());
    }

    #[test]
    fn baseline_error_names_the_line() {
        let error = BenchError::Baseline {
            path: "bench/baseline/x.txt".to_owned(),
            line: 4,
            reason: "expected 4 fields, found 3".to_owned(),
        };
        assert_eq!(
            chain(&error),
            "bench/baseline/x.txt:4: expected 4 fields, found 3"
        );
        assert_eq!(error.sqlstate(), SqlState::INVALID_TEXT_REPRESENTATION);
        assert!(!error.is_usage());
    }
}
