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

//! `cargo xtask ci`: the full gate that a change must pass before it merges.
//!
//! The gate runs rustfmt, Clippy, the tests, and the API docs through `cargo`, then each of the
//! project's own checks in this process. It runs every step even after one fails, so one run
//! shows every problem, and it ends with a table of each step's result and time.
//!
//! [`CHECKS`] lists the project's own checks once. The gate's steps and each check's own command
//! both read that list, through [`steps`] and [`check`].

use std::io::{self, Write};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::problem::{Problem, report};
use crate::{cargo, deps, headers, layers, release_no_testing, unsafe_audit};

/// Runs one of the project's own checks on the workspace at the root it is given, and returns
/// what the check found wrong.
type Check = fn(&Path) -> Vec<Problem>;

/// The project's own checks, each with the command that runs it alone, in the order the gate
/// runs them.
const CHECKS: &[(&str, Check)] = &[
    ("deps", deps::run),
    ("layers", layers::run),
    ("unsafe-audit", unsafe_audit::run),
    ("headers", headers::run),
    ("release-no-testing", release_no_testing::run),
];

/// Returns the check in [`CHECKS`] that the command `name` runs, or `None` when no check has
/// that name.
pub(crate) fn check(name: &str) -> Option<Check> {
    CHECKS
        .iter()
        .find(|&&(command, _)| command == name)
        .map(|&(_, run)| run)
}

/// `cargo fmt` reads no lock file and takes no `--locked`.
pub(crate) const FMT: &[&str] = &["fmt", "--all", "--check"];
pub(crate) const CLIPPY: &[&str] = &[
    "clippy",
    "--workspace",
    "--all-targets",
    "--locked",
    "--",
    "-D",
    "warnings",
];
pub(crate) const TEST: &[&str] = &["test", "--workspace", "--locked"];
pub(crate) const DOC: &[&str] = &["doc", "--workspace", "--no-deps", "--locked"];

/// The environment `cargo doc` runs with, so a broken intra-doc link fails the step.
const DOC_ENV: &[(&str, &str)] = &[("RUSTDOCFLAGS", "-D warnings")];

/// What runs one step: it writes what it has to say to the writer it is given, and returns
/// whether the step passed.
type Run<'a> = Box<dyn FnMut(&mut dyn Write) -> io::Result<bool> + 'a>;

/// One step of the gate: a name for the table, and what runs it.
pub(crate) struct Step<'a> {
    name: &'static str,
    run: Run<'a>,
}

impl<'a> Step<'a> {
    pub(crate) fn new(
        name: &'static str,
        run: impl FnMut(&mut dyn Write) -> io::Result<bool> + 'a,
    ) -> Step<'a> {
        Step {
            name,
            run: Box::new(run),
        }
    }
}

/// The steps of the full gate for the workspace at `root`, in order: the `cargo` steps, then
/// each of [`CHECKS`].
pub(crate) fn steps(root: &Path) -> Vec<Step<'_>> {
    let mut steps = vec![
        cargo_step(root, "fmt", FMT, &[]),
        cargo_step(root, "clippy", CLIPPY, &[]),
        cargo_step(root, "test", TEST, &[]),
        cargo_step(root, "doc", DOC, DOC_ENV),
    ];
    steps.extend(
        CHECKS
            .iter()
            .map(|&(name, check)| check_step(root, name, check)),
    );
    steps
}

/// A step that runs one of the project's own checks and reports what it found.
fn check_step<'a>(root: &'a Path, name: &'static str, check: Check) -> Step<'a> {
    Step::new(name, move |out| report(name, &check(root), out))
}

/// A step that runs `cargo` with `args` and `env`, with its output going straight to the
/// terminal, and passes when `cargo` succeeds.
fn cargo_step<'a>(
    root: &'a Path,
    name: &'static str,
    args: &'static [&'static str],
    env: &'static [(&'static str, &'static str)],
) -> Step<'a> {
    Step::new(name, move |out| {
        let mut command = cargo::command(root, args);
        command.envs(env.iter().copied());
        run_cargo(&mut command, args, out)
    })
}

/// Runs `command`, the `cargo` command with `args`, and returns whether it succeeded. On a
/// failure it writes a line that names the command and how it failed.
///
/// # Errors
///
/// The error from `out` when writing fails.
pub(crate) fn run_cargo(
    command: &mut Command,
    args: &[&str],
    out: &mut dyn Write,
) -> io::Result<bool> {
    // `cargo` writes to the terminal itself, so what this process buffered goes first.
    out.flush()?;
    match command.status() {
        Ok(status) if status.success() => Ok(true),
        Ok(status) => {
            writeln!(
                out,
                "{} failed ({})",
                cargo::describe(args),
                cargo::status_text(status)
            )?;
            Ok(false)
        }
        Err(error) => {
            writeln!(out, "can't run {}: {error}", cargo::describe(args))?;
            Ok(false)
        }
    }
}

/// Runs every step in order, even after one fails, then prints the table of results. Returns
/// whether every step passed.
///
/// # Errors
///
/// The error from `out` when writing fails.
pub(crate) fn run_steps(steps: Vec<Step<'_>>, out: &mut dyn Write) -> io::Result<bool> {
    let mut results = Vec::new();
    for mut step in steps {
        writeln!(out, "==> {}", step.name)?;
        let started = Instant::now();
        let passed = (step.run)(out)?;
        results.push((step.name, passed, started.elapsed()));
    }
    writeln!(out)?;
    out.write_all(table(&results).as_bytes())?;
    Ok(results.iter().all(|&(_, passed, _)| passed))
}

/// The table of results: each step, `ok` or `FAILED`, and its time in seconds.
fn table(results: &[(&str, bool, Duration)]) -> String {
    let mut text = format!("{:<20} {:<8} {}\n", "step", "result", "time");
    for &(name, passed, time) in results {
        let result = if passed { "ok" } else { "FAILED" };
        text.push_str(&format!(
            "{name:<20} {result:<8} {:>4.1} s\n",
            time.as_secs_f64()
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use super::{CLIPPY, DOC, FMT, Step, TEST, run_cargo, run_steps, steps, table};
    use crate::cargo::{self, METADATA};
    use crate::fixture::{self, FAILING_CHECKS};
    use crate::release_no_testing::tree_args;
    use crate::workspace;

    #[test]
    fn the_gate_runs_its_steps_in_order() {
        let root = workspace::root();
        let names: Vec<&str> = steps(&root).iter().map(|step| step.name).collect();
        assert_eq!(
            names,
            [
                "fmt",
                "clippy",
                "test",
                "doc",
                "deps",
                "layers",
                "unsafe-audit",
                "headers",
                "release-no-testing",
            ]
        );
    }

    #[test]
    fn each_check_step_runs_its_own_check() {
        let dir = fixture::failing_checks();
        let checks: Vec<Step<'_>> = steps(dir.path())
            .into_iter()
            .filter(|step| !["fmt", "clippy", "test", "doc"].contains(&step.name))
            .collect();
        let mut out = Vec::new();
        assert!(!run_steps(checks, &mut out).unwrap());
        let out = String::from_utf8(out).unwrap();
        let (log, table) = out.split_once("\nstep ").unwrap();
        let expected: String = FAILING_CHECKS
            .iter()
            .map(|(name, problem)| format!("==> {name}\n{problem}\n{name}: 1 problem\n"))
            .collect();
        assert_eq!(log, expected);
        // The table's first line is its header, and each line after it names a step and its
        // result before the time, which changes from run to run.
        let results: Vec<(&str, &str)> = table
            .lines()
            .skip(1)
            .map(|line| {
                let mut columns = line.split_whitespace();
                (columns.next().unwrap(), columns.next().unwrap())
            })
            .collect();
        assert_eq!(results, FAILING_CHECKS.map(|(name, _)| (name, "FAILED")));
    }

    #[test]
    fn every_cargo_command_but_fmt_is_locked() {
        let tree = tree_args("hardshellite");
        for args in [CLIPPY, TEST, DOC, METADATA, &tree[..]] {
            assert!(args.contains(&"--locked"), "{args:?}");
        }
        assert!(!FMT.contains(&"--locked"));
    }

    #[test]
    fn table_lines_up_its_columns() {
        let results = [
            ("fmt", true, Duration::from_millis(600)),
            ("clippy", true, Duration::from_millis(14_200)),
            ("test", false, Duration::from_millis(31_040)),
        ];
        assert_eq!(
            table(&results),
            "step                 result   time\n\
             fmt                  ok        0.6 s\n\
             clippy               ok       14.2 s\n\
             test                 FAILED   31.0 s\n"
        );
    }

    #[test]
    fn runs_every_step_after_a_failure_and_fails() {
        let ran = RefCell::new(Vec::new());
        let step = |name: &'static str, passed: bool| {
            let ran = &ran;
            Step::new(name, move |out| {
                ran.borrow_mut().push(name);
                writeln!(out, "{name} says hello")?;
                Ok(passed)
            })
        };
        let mut out = Vec::new();
        let passed = run_steps(
            vec![
                step("first", true),
                step("second", false),
                step("third", true),
            ],
            &mut out,
        )
        .unwrap();
        assert!(!passed);
        assert_eq!(*ran.borrow(), ["first", "second", "third"]);
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[..7],
            [
                "==> first",
                "first says hello",
                "==> second",
                "second says hello",
                "==> third",
                "third says hello",
                "",
            ]
        );
        let rows: Vec<Vec<&str>> = lines[7..]
            .iter()
            .map(|line| line.split_whitespace().take(2).collect())
            .collect();
        assert_eq!(
            rows,
            [
                ["step", "result"],
                ["first", "ok"],
                ["second", "FAILED"],
                ["third", "ok"],
            ]
        );
    }

    #[test]
    fn passes_when_every_step_passes() {
        let mut out = Vec::new();
        let steps = vec![Step::new("only", |_| Ok(true))];
        assert!(run_steps(steps, &mut out).unwrap());
    }

    #[test]
    fn a_failed_cargo_step_names_the_command() {
        let dir = crate::fixture::TempDir::new("gate-cargo-fails");
        // `cargo test` finds no `Cargo.toml` in an empty folder, so it fails. Its own error
        // would go to the terminal, as it does in a real run; the test discards it.
        let mut command = cargo::command(dir.path(), TEST);
        command.stderr(Stdio::null());
        let mut out = Vec::new();
        assert!(!run_cargo(&mut command, TEST, &mut out).unwrap());
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "`cargo test --workspace --locked` failed (exit code 101)\n"
        );
    }

    #[test]
    fn a_cargo_that_cant_start_fails_the_step() {
        let dir = crate::fixture::TempDir::new("gate-no-cargo");
        let missing = dir.path().join("no-such-cargo");
        let mut out = Vec::new();
        assert!(!run_cargo(&mut Command::new(&missing), TEST, &mut out).unwrap());
        // The message comes from the OS, so the test reads it from the same failed start.
        let error = Command::new(&missing).status().unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            format!("can't run `cargo test --workspace --locked`: {error}\n")
        );
    }

    #[test]
    fn a_cargo_that_succeeds_passes_the_step() {
        let mut out = Vec::new();
        let mut command = cargo::command(&workspace::root(), &["--version"]);
        command.stdout(Stdio::null());
        assert!(run_cargo(&mut command, &["--version"], &mut out).unwrap());
        assert_eq!(out, b"");
    }
}
