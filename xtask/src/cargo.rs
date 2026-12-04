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

//! Running `cargo` from `xtask`.
//!
//! Every command that reads `Cargo.lock` passes `--locked`, so a stale lock file fails the
//! check instead of being rewritten (invariant 3 in `docs/subsystems/xtask.md`). The commands
//! run the same `cargo` that started `xtask`, which Cargo names in the `CARGO` environment
//! variable, so they use the toolchain that `rust-toolchain.toml` pins.

use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, ExitStatus};

use crate::problem::Problem;

/// `cargo metadata` for every package, every target, and every feature, as `deps`, `layers`,
/// and `unsafe-audit` read it.
pub(crate) const METADATA: &[&str] = &[
    "metadata",
    "--format-version",
    "1",
    "--locked",
    "--all-features",
];

/// A `cargo` command with `args`, run in `root`.
pub(crate) fn command(root: &Path, args: &[&str]) -> Command {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut command = Command::new(cargo);
    command.args(args).current_dir(root);
    command
}

/// The command as problem lines show it, such as `` `cargo metadata --locked` ``.
pub(crate) fn describe(args: &[&str]) -> String {
    format!("`cargo {}`", args.join(" "))
}

/// Runs `cargo` with `args` in `root`, and returns what it printed on standard output.
///
/// # Errors
///
/// A problem when `cargo` can't start, exits with a failure, or prints output that isn't
/// UTF-8. A failure's problem ends with Cargo's error message.
pub(crate) fn output(root: &Path, args: &[&str]) -> Result<String, Problem> {
    let output = command(root, args)
        .output()
        .map_err(|error| Problem::new(format!("can't run {}: {error}", describe(args))))?;
    if !output.status.success() {
        return Err(Problem::new(format!(
            "{} failed ({}): {}",
            describe(args),
            status_text(output.status),
            summary(&String::from_utf8_lossy(&output.stderr)),
        )));
    }
    String::from_utf8(output.stdout).map_err(|_| {
        Problem::new(format!(
            "{} printed output that isn't UTF-8",
            describe(args)
        ))
    })
}

/// Describes how a process ended, the same way on every OS: `exit code 101`, or the platform's
/// own text when there is no code, as for a process a signal stopped.
pub(crate) fn status_text(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("exit code {code}"),
        None => status.to_string(),
    }
}

/// Shortens Cargo's error output to one line: its lines from the first that starts with
/// `error`, or all of them if none does, trimmed and joined with spaces.
fn summary(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let start = lines
        .iter()
        .position(|line| line.starts_with("error"))
        .unwrap_or(0);
    lines.get(start..).unwrap_or_default().join(" ")
}

#[cfg(test)]
mod tests {
    use super::{METADATA, describe, output, summary};
    use crate::fixture::TempDir;
    use crate::workspace;

    #[test]
    fn describe_quotes_the_whole_command() {
        assert_eq!(
            describe(METADATA),
            "`cargo metadata --format-version 1 --locked --all-features`"
        );
    }

    #[test]
    fn summary_keeps_the_error_and_what_follows() {
        let stderr =
            "    Updating index\nerror: failed to load manifest\n\nCaused by:\n  bad TOML\n";
        assert_eq!(
            summary(stderr),
            "error: failed to load manifest Caused by: bad TOML"
        );
    }

    #[test]
    fn summary_keeps_everything_without_an_error_line() {
        assert_eq!(summary("  first\n\nsecond  \n"), "first second");
        assert_eq!(summary(""), "");
    }

    #[test]
    fn output_returns_what_cargo_prints() {
        let root = workspace::root();
        let printed = output(
            &root,
            &[
                "locate-project",
                "--workspace",
                "--message-format",
                "plain",
                "--locked",
            ],
        )
        .unwrap();
        assert_eq!(
            printed.trim_end(),
            root.join("Cargo.toml").to_string_lossy()
        );
    }

    #[test]
    fn output_reports_a_failed_command_with_its_code() {
        let dir = TempDir::new("cargo-fails");
        dir.write("Cargo.toml", "[package\n");
        let problem = output(dir.path(), METADATA).unwrap_err().to_string();
        // Cargo exits with 101 on an error; the message after `error: ` is Cargo's own.
        let expected_start = format!("{} failed (exit code 101): error: ", describe(METADATA));
        assert!(problem.starts_with(&expected_start), "{problem}");
    }
}
