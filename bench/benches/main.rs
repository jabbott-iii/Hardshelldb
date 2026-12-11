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

//! The benchmark runner. `cargo xtask bench` builds it in Cargo's `bench` profile and runs it
//! with `cargo bench --locked --package hardshell-bench --bench main --target-dir target/bench --
//! <arguments>`, adding `-C llvm-args=-align-loops=64` to rustc's flags
//! (`docs/subsystems/bench.md`). A `cargo bench` typed by hand builds without that flag, so its
//! results don't compare with the baseline.
//!
//! It exits with status 0 when the run passes, 1 when a benchmark is slower than its baseline,
//! a budget is missed, or the run fails, and 2 when the command line is wrong.

#![forbid(unsafe_code)]

use std::io::{self, Write};
use std::process::ExitCode;

use hardshell_bench::error::chain;
use hardshell_bench::run::{Config, USAGE, run};
use hardshell_core::args::Args;

fn main() -> ExitCode {
    let mut stdout = io::stdout().lock();
    match run(Args::from_env(), &Config::workspace(), &mut stdout) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            let usage = if error.is_usage() { USAGE } else { "" };
            // There is nowhere left to report a failure to write to standard error.
            let _ = writeln!(io::stderr(), "error: {}\n\n{usage}", chain(&error));
            ExitCode::from(if error.is_usage() { 2 } else { 1 })
        }
    }
}
