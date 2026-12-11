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

//! `xtask` is hardshellDB's own build tool, run as `cargo xtask <command>` through the alias in
//! `.cargo/config.toml`. It holds the checks of the project's own rules, the full gate that a
//! change must pass, the fuzzer, and the command that runs the benchmarks; later tasks add
//! coverage and the crash and concurrency campaigns.
//!
//! It is a tool, not part of the engine: it may use any package in the workspace, and nothing
//! may depend on it. It uses `hardshell-core` for argument parsing and its error trait, and
//! nothing from outside the workspace, so the tools that check the build are as first party as
//! the build (ADR-0004). The design is in `docs/subsystems/xtask.md` in the hardshellDB
//! repository.
//!
//! # The parts
//!
//! - The commands, each in its own module:
//!   - [`gate`]: `ci`, the full gate. It also lists the project's own checks, so the gate and
//!     each check's own command run the same function.
//!   - [`deps`]: packages from outside the workspace match `xtask/deps-allowlist.txt`.
//!   - [`layers`]: dependencies match the matrix in `docs/01-architecture.md`.
//!   - [`unsafe_audit`]: no `unsafe` code, and every crate root forbids it.
//!   - [`headers`]: the Apache-2.0 header starts every source file, manifest, and workflow.
//!   - [`release_no_testing`]: no release build turns on the test fakes, and no code branches
//!     on `cfg!(test)`.
//!   - [`fuzz`]: `fuzz-smoke`, mutation fuzzing of the [`fuzz_targets`], with inputs from
//!     [`fuzz_inputs`].
//!   - [`mod@bench`]: `bench`, which builds and runs the benchmark runner in `hardshell-bench`.
//! - What the commands read:
//!   - [`metadata`], over [`json`] and [`cargo`]: the packages and dependencies that
//!     `cargo metadata` reports.
//!   - [`lexer`]: Rust source split into tokens, so comments and strings don't count as code.
//!   - [`workspace`]: the workspace's files.
//! - What the commands report: a [`problem::Problem`] for each thing a check finds wrong, and
//!   an [`error::Error`] when a command can't run.
//!
//! # Example
//!
//! ```bash
//! cargo --locked xtask ci
//! cargo xtask layers
//! ```
//!
//! Each command prints one line per problem, with the file and line where there is one, and
//! exits with status 0 when it finds none, 1 when it finds some, and 2 when the command line is
//! wrong.

#![forbid(unsafe_code)]

mod bench;
mod cargo;
mod deps;
mod error;
#[cfg(test)]
mod fixture;
mod fuzz;
mod fuzz_inputs;
mod fuzz_targets;
mod gate;
mod headers;
mod json;
mod layers;
mod lexer;
mod metadata;
mod problem;
mod release_no_testing;
mod unsafe_audit;
mod workspace;

use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use hardshell_core::args::Args;

use crate::error::Error;
use crate::problem::report;

const USAGE: &str = "\
usage: cargo xtask <command>

commands:
  ci                  the full gate: fmt, clippy, test, doc, and every check below,
                      then a table of results
  deps                packages from outside the workspace match xtask/deps-allowlist.txt
  layers              dependencies match the matrix in docs/01-architecture.md
  unsafe-audit        no `unsafe` code, and every crate root forbids it
  headers             every source file, manifest, and workflow starts with the license header
  release-no-testing  no release build turns on hardshell-os's `testing` feature, and no
                      code branches on cfg!(test)
  fuzz-smoke          replay each fuzz target's corpus in fuzz/corpus/<target>/, then fuzz
                      it with mutated inputs, saving failures to fuzz/crashes/<target>/
  bench [filter]      run the benchmarks whose names contain the filter, or all of them,
                      compare them with this machine's baseline in bench/baseline/, and
                      check the budgets on the reference machine
  help                print this message

fuzz-smoke options:
  --target <name>     fuzz only this target, from xtask/src/fuzz_targets.rs
  --secs <n>          seconds of mutated inputs for each target (default 60)
  --seed <n>          the seed that chooses the mutations (default 0)
  --timeout-ms <n>    an input that runs longer is a hang (default 1000)
  --max-rss-mb <n>    the limit on peak memory, checked on Linux only (default 2048)
  --replay <file>     run only this saved input through --target; a relative path
                      that isn't found here is read from the workspace root

bench options:
  --save-baseline     save the results as this machine's baseline; with a filter,
                      only the matching benchmarks' lines change
  --smoke             run each benchmark's operation once, without timing it
  --machine           describe this machine and stop
  --data-dir <dir>    where benchmarks write their files (default target/bench-data)

Run the full gate as `cargo --locked xtask ci`.
";

fn main() -> ExitCode {
    let root = workspace::root();
    let mut stdout = io::stdout().lock();
    match run(Args::from_env(), &root, &mut stdout) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            let usage = if error.is_usage() { USAGE } else { "" };
            // There is nowhere left to report a failure to write to standard error.
            let _ = writeln!(io::stderr(), "error: {}\n\n{usage}", error::chain(&error));
            ExitCode::from(if error.is_usage() { 2 } else { 1 })
        }
    }
}

/// Runs the command that `args` names on the workspace at `root`, writing its report to `out`.
/// Returns whether the command found nothing wrong.
///
/// # Errors
///
/// An [`Error`] when the command line is wrong or writing the report fails.
fn run(mut args: Args, root: &Path, out: &mut dyn Write) -> Result<bool, Error> {
    let command = args.subcommand();
    let help = args.flag("--help") || args.flag("-h");
    // Only `fuzz-smoke` and `bench` take options, so every other command leaves them for
    // `finish` to reject.
    let fuzz_options = match command.as_deref() {
        Some("fuzz-smoke") => Some(fuzz::Options::take(&mut args)?),
        _ => None,
    };
    let bench_options = match command.as_deref() {
        Some("bench") => Some(bench::Options::take(&mut args)?),
        _ => None,
    };
    let mut positional = args.finish()?.into_iter();
    // Only `bench` takes an argument after the command: its filter.
    let filter = match bench_options {
        Some(_) => positional.next(),
        None => None,
    };
    if let Some(argument) = positional.next() {
        return Err(Error::ExtraArgument { argument });
    }
    if help {
        out.write_all(USAGE.as_bytes())?;
        return Ok(true);
    }
    if let Some(options) = fuzz_options {
        return fuzz::run(root, &options, out);
    }
    if let Some(options) = bench_options {
        return Ok(bench::run(root, &options.filter(filter), out)?);
    }
    let Some(command) = command else {
        return Err(Error::MissingCommand);
    };
    let passed = match command.as_str() {
        "ci" => gate::run_steps(gate::steps(root), out)?,
        "help" => {
            out.write_all(USAGE.as_bytes())?;
            true
        }
        name => match gate::check(name) {
            Some(check) => report(name, &check(root), out)?,
            None => return Err(Error::UnknownCommand { name: command }),
        },
    };
    Ok(passed)
}

#[cfg(test)]
mod tests {
    use hardshell_core::args::{Args, ArgsError};

    use super::{USAGE, run};
    use crate::error::Error;
    use crate::fixture::{self, FAILING_CHECKS};
    use crate::workspace;

    fn run_with(args: &[&str]) -> (Result<bool, Error>, String) {
        let mut out = Vec::new();
        let result = run(
            Args::new(args.iter().copied()),
            &workspace::root(),
            &mut out,
        );
        (result, String::from_utf8(out).unwrap())
    }

    #[test]
    fn help_prints_the_usage() {
        for args in [
            &["help"][..],
            &["--help"],
            &["-h"],
            &["deps", "--help"],
            &["fuzz-smoke", "--help"],
            &["bench", "--help"],
            &["bench", "--smoke", "varint", "--help"],
        ] {
            let (result, out) = run_with(args);
            assert!(result.unwrap(), "{args:?}");
            assert_eq!(out, USAGE, "{args:?}");
        }
    }

    #[test]
    fn runs_a_check_and_reports_it() {
        let (result, out) = run_with(&["headers"]);
        assert!(result.unwrap());
        assert_eq!(out, "headers: ok\n");
    }

    #[test]
    fn runs_each_check_by_its_name() {
        let dir = fixture::failing_checks();
        for (name, problem) in FAILING_CHECKS {
            let mut out = Vec::new();
            let passed = run(Args::new([name]), dir.path(), &mut out).unwrap();
            assert!(!passed, "{name}");
            assert_eq!(
                String::from_utf8(out).unwrap(),
                format!("{problem}\n{name}: 1 problem\n")
            );
        }
    }

    #[test]
    fn rejects_a_missing_command() {
        let (result, out) = run_with(&[]);
        assert!(matches!(result, Err(Error::MissingCommand)));
        assert_eq!(out, "");
    }

    #[test]
    fn rejects_an_unknown_command() {
        let (result, _) = run_with(&["frobnicate"]);
        assert!(matches!(result, Err(Error::UnknownCommand { name }) if name == "frobnicate"));
    }

    #[test]
    fn rejects_an_extra_argument() {
        let (result, _) = run_with(&["deps", "extra"]);
        assert!(matches!(result, Err(Error::ExtraArgument { argument }) if argument == "extra"));
    }

    #[test]
    fn rejects_an_unknown_option() {
        let (result, _) = run_with(&["deps", "--frobnicate"]);
        assert!(matches!(
            result,
            Err(Error::Args(ArgsError::Unexpected { argument })) if argument == "--frobnicate"
        ));
    }

    #[test]
    fn only_fuzz_smoke_takes_fuzz_options() {
        let (result, _) = run_with(&["deps", "--secs", "5"]);
        assert!(matches!(
            result,
            Err(Error::Args(ArgsError::Unexpected { argument })) if argument == "--secs"
        ));
    }

    #[test]
    fn fuzz_smoke_runs_a_target() {
        let (result, out) = run_with(&["fuzz-smoke", "--target", "varint", "--secs", "0"]);
        assert!(result.unwrap());
        assert!(out.ends_with("\nfuzz-smoke: ok\n"), "{out}");
    }

    #[test]
    fn only_bench_takes_bench_options() {
        let (result, _) = run_with(&["deps", "--save-baseline"]);
        assert!(matches!(
            result,
            Err(Error::Args(ArgsError::Unexpected { argument })) if argument == "--save-baseline"
        ));
    }

    #[test]
    fn bench_takes_one_filter() {
        let (result, out) = run_with(&["bench", "crc32c", "varint"]);
        assert!(matches!(result, Err(Error::ExtraArgument { argument }) if argument == "varint"));
        assert_eq!(out, "");
    }

    #[test]
    fn bench_rejects_an_unknown_option() {
        let (result, out) = run_with(&["bench", "--frobnicate"]);
        assert!(matches!(
            result,
            Err(Error::Args(ArgsError::Unexpected { argument })) if argument == "--frobnicate"
        ));
        assert_eq!(out, "");
    }

    #[test]
    fn fuzz_smoke_rejects_an_extra_argument() {
        let (result, out) = run_with(&["fuzz-smoke", "extra"]);
        assert!(matches!(result, Err(Error::ExtraArgument { argument }) if argument == "extra"));
        assert_eq!(out, "");
    }
}
