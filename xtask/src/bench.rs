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

//! `cargo xtask bench`: builds the benchmark runner in `hardshell-bench` in Cargo's `bench`
//! profile, and runs it with this command line's options.
//!
//! The runner measures, compares, and reports (`docs/subsystems/bench.md`). `xtask` reads the
//! command line first, so an unknown option, a missing value, or a second filter fails before
//! the slow optimized build; this module passes the options on, and the runner rejects the
//! rest, such as `--smoke` with `--save-baseline`. No package may depend on `hardshell-bench`
//! (`docs/01-architecture.md`), so `xtask` runs it as `cargo bench` does instead of calling it.
//!
//! Every benchmark build starts each loop on a 64-byte boundary ([`ALIGN_LOOPS`]). Without that,
//! where the linker happens to place a tight loop moved `varint/encode` by 13–20% after a change
//! to code the benchmark never runs, more than the 10% a regression needs (M0.7 in
//! `docs/roadmap.md`).

use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{self, Path};

use hardshell_core::args::Args;

use crate::cargo;
use crate::error::Error;
use crate::gate::run_cargo;

/// The `cargo` command that builds and runs the runner, before the runner's own arguments.
///
/// The build goes to [`TARGET_DIR`], relative to the workspace root, where `cargo` runs.
const BENCH: &[&str] = &[
    "bench",
    "--locked",
    "--package",
    "hardshell-bench",
    "--bench",
    "main",
    "--target-dir",
    TARGET_DIR,
    "--",
];

/// Where benchmark builds go: a folder of their own, because rustc's flags are part of what
/// Cargo checks before it reuses a build. Sharing `target/` would make every `cargo xtask bench`
/// and every gate after it rebuild the whole workspace.
const TARGET_DIR: &str = "target/bench";

/// The flags each benchmark build adds to rustc's own: LLVM starts every loop on a 64-byte
/// boundary, so a benchmark's tight loop runs the same way wherever the linker places it.
///
/// Benchmarks compare tight loops across builds, and an x86-64 CPU fetches and caches
/// instructions in aligned blocks, so a loop that straddles one more block boundary can run
/// slower with no change to its code. The cost is a little padding before each loop.
const ALIGN_LOOPS: [&str; 2] = ["-C", "llvm-args=-align-loops=64"];

/// The environment variable that names rustc's flags with one ASCII unit separator (`0x1f`)
/// between them. Cargo reads it before every other source of flags.
const ENCODED_RUSTFLAGS: &str = "CARGO_ENCODED_RUSTFLAGS";

/// The environment variable that names rustc's flags separated by spaces. Cargo reads it when
/// [`ENCODED_RUSTFLAGS`] isn't set, and before the flags in Cargo's config files.
const RUSTFLAGS: &str = "RUSTFLAGS";

/// The options of `cargo xtask bench`, as the runner takes them.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Options {
    args: Vec<String>,
}

impl Options {
    /// Takes the options of `bench` from `args`, leaving anything else for [`Args::finish`] to
    /// reject. The filter is a positional argument, which the caller takes after `finish`.
    ///
    /// # Errors
    ///
    /// - [`Error::Args`] when `--data-dir` has no value.
    /// - [`Error::CurrentDir`] when `--data-dir` is relative and the current folder can't be
    ///   read.
    pub(crate) fn take(args: &mut Args) -> Result<Options, Error> {
        let mut forwarded = Vec::new();
        for flag in ["--save-baseline", "--smoke", "--machine"] {
            if args.flag(flag) {
                forwarded.push(flag.to_owned());
            }
        }
        if let Some(dir) = args.value("--data-dir")? {
            // Cargo runs the runner in `bench/`, so a relative folder is made absolute here,
            // where the person typed it.
            let dir = path::absolute(&dir).map_err(Error::CurrentDir)?;
            forwarded.push("--data-dir".to_owned());
            forwarded.push(dir.to_string_lossy().into_owned());
        }
        Ok(Options { args: forwarded })
    }

    /// Adds the filter, which selects the benchmarks whose names contain it.
    ///
    /// The filter goes in as a plain argument, not after `--`, because Cargo adds `--bench`
    /// after every argument it passes on, and after a `--` the runner would read that as a
    /// second filter.
    pub(crate) fn filter(mut self, filter: Option<String>) -> Options {
        self.args.extend(filter);
        self
    }

    /// The whole `cargo` command line.
    fn command_args(&self) -> Vec<&str> {
        BENCH
            .iter()
            .copied()
            .chain(self.args.iter().map(String::as_str))
            .collect()
    }
}

/// Builds and runs the runner in the workspace at `root` with `options`. Its report goes
/// straight to the terminal. Returns whether the run passed.
///
/// # Errors
///
/// The error from `out` when writing fails.
pub(crate) fn run(root: &Path, options: &Options, out: &mut dyn Write) -> io::Result<bool> {
    let args = options.command_args();
    let mut command = cargo::command(root, &args);
    let (variable, flags) = rustflags(env::var_os(ENCODED_RUSTFLAGS), env::var_os(RUSTFLAGS));
    command.env(variable, flags);
    run_cargo(&mut command, &args, out)
}

/// The environment variable to set, and its value, so that a build adds [`ALIGN_LOOPS`] to the
/// flags it would otherwise pass to rustc. `encoded` and `plain` are the values of
/// [`ENCODED_RUSTFLAGS`] and [`RUSTFLAGS`] in `xtask`'s environment.
///
/// The flags are added to the variable that Cargo would read. With neither set, Cargo would
/// read the flags in its config files, such as `build.rustflags`; setting [`RUSTFLAGS`] replaces
/// those, and the workspace's own `.cargo/config.toml` sets none.
fn rustflags(encoded: Option<OsString>, plain: Option<OsString>) -> (&'static str, OsString) {
    let (variable, separator, mut flags) = match encoded {
        Some(flags) => (ENCODED_RUSTFLAGS, "\x1f", flags),
        None => (RUSTFLAGS, " ", plain.unwrap_or_default()),
    };
    // An empty value means no flags, and a separator before the first flag would make an empty
    // one.
    if !flags.is_empty() {
        flags.push(separator);
    }
    flags.push(ALIGN_LOOPS.join(separator));
    (variable, flags)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;

    use hardshell_core::args::{Args, ArgsError};

    use super::{Options, rustflags};
    use crate::error::Error;

    fn command(args: &[&str], filter: Option<&str>) -> Vec<String> {
        let mut args = Args::new(args.iter().copied());
        let options = Options::take(&mut args).unwrap();
        assert_eq!(args.finish().unwrap(), Vec::<String>::new());
        options
            .filter(filter.map(str::to_owned))
            .command_args()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    const PREFIX: [&str; 9] = [
        "bench",
        "--locked",
        "--package",
        "hardshell-bench",
        "--bench",
        "main",
        "--target-dir",
        "target/bench",
        "--",
    ];

    #[test]
    fn no_options_run_every_benchmark() {
        assert_eq!(command(&[], None), PREFIX);
    }

    #[test]
    fn the_options_and_the_filter_are_passed_on() {
        let mut expected: Vec<&str> = PREFIX.to_vec();
        expected.extend(["--save-baseline", "varint"]);
        assert_eq!(command(&["--save-baseline"], Some("varint")), expected);
        let mut expected: Vec<&str> = PREFIX.to_vec();
        expected.extend(["--smoke", "--machine"]);
        assert_eq!(command(&["--machine", "--smoke"], None), expected);
    }

    #[test]
    fn an_absolute_data_folder_is_passed_on_as_it_is() {
        let dir = std::env::temp_dir().join("bench-data");
        let text = dir.to_str().unwrap();
        let mut expected: Vec<&str> = PREFIX.to_vec();
        expected.extend(["--data-dir", text]);
        assert_eq!(command(&["--data-dir", text], None), expected);
    }

    #[test]
    fn a_relative_data_folder_is_made_absolute() {
        let args = command(&["--data-dir", "data"], None);
        let dir = Path::new(args.last().unwrap());
        assert!(dir.is_absolute(), "{}", dir.display());
        assert_eq!(dir, std::env::current_dir().unwrap().join("data"));
    }

    #[test]
    fn a_data_folder_needs_a_value() {
        let mut args = Args::new(["--data-dir"]);
        assert!(matches!(
            Options::take(&mut args),
            Err(Error::Args(ArgsError::MissingValue { option })) if option == "--data-dir"
        ));
    }

    fn flags(encoded: Option<&str>, plain: Option<&str>) -> (&'static str, OsString) {
        rustflags(encoded.map(OsString::from), plain.map(OsString::from))
    }

    #[test]
    fn without_flags_the_alignment_goes_in_rustflags() {
        assert_eq!(
            flags(None, None),
            ("RUSTFLAGS", OsString::from("-C llvm-args=-align-loops=64"))
        );
        assert_eq!(
            flags(None, Some("")),
            ("RUSTFLAGS", OsString::from("-C llvm-args=-align-loops=64"))
        );
    }

    #[test]
    fn the_alignment_follows_the_callers_rustflags() {
        assert_eq!(
            flags(None, Some("-C target-cpu=native")),
            (
                "RUSTFLAGS",
                OsString::from("-C target-cpu=native -C llvm-args=-align-loops=64")
            )
        );
    }

    #[test]
    fn the_encoded_flags_win_over_rustflags_as_in_cargo() {
        assert_eq!(
            flags(Some("-C\x1ftarget-cpu=native"), Some("-C debuginfo=2")),
            (
                "CARGO_ENCODED_RUSTFLAGS",
                OsString::from("-C\x1ftarget-cpu=native\x1f-C\x1fllvm-args=-align-loops=64")
            )
        );
        assert_eq!(
            flags(Some(""), Some("-C debuginfo=2")),
            (
                "CARGO_ENCODED_RUSTFLAGS",
                OsString::from("-C\x1fllvm-args=-align-loops=64")
            )
        );
    }
}
