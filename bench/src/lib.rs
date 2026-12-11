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

//! `hardshell-bench` holds hardshellDB's benchmarks, the harness that measures them, a stored
//! baseline of earlier results for each machine, and the checks that fail a run when a benchmark
//! is slower than its baseline or misses its budget. `cargo xtask bench` builds it in Cargo's
//! `bench` profile, which inherits the release settings, with every loop aligned to 64 bytes so
//! that a change elsewhere in the code can't move a benchmark's speed, and runs it.
//!
//! It is a tool, not part of the engine: it may use any library crate of the workspace, and
//! nothing depends on it. It is written here rather than taken from a crate such as `criterion`,
//! because the build holds first-party code only (ADR-0004). The design is in
//! `docs/subsystems/bench.md` in the hardshellDB repository.
//!
//! # The parts
//!
//! - [`harness`]: what a benchmark is ([`harness::Bench`] and its [`harness::Workload`]), and
//!   [`harness::measure`], which warms it up and measures it in repetitions, as a time per
//!   operation or as a rate.
//! - [`stats`]: the median, the median absolute deviation, and a histogram of times.
//! - [`benches`]: every benchmark, in [`benches::BENCHES`], with its data from [`workloads`].
//! - [`baseline`]: each machine's stored results, and the rule that decides what is a
//!   regression.
//! - [`budgets`]: the budgets in `docs/00-overview.md` as checks.
//! - [`machine`]: the machine a run measures on, and whether it is the reference machine.
//! - [`run`]: a whole run, as `cargo xtask bench` starts it, with [`mod@format`] for its numbers.
//! - [`error`]: the errors a run can stop with.
//!
//! # Example
//!
//! ```bash
//! cargo xtask bench               # measure, compare with the baseline, check the budgets
//! cargo xtask bench varint        # only the benchmarks whose names contain `varint`
//! cargo xtask bench --save-baseline
//! cargo xtask bench --machine
//! ```

#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

pub mod baseline;
pub mod benches;
pub mod budgets;
pub mod error;
pub mod format;
pub mod harness;
pub mod machine;
pub mod run;
pub mod stats;
#[cfg(test)]
mod test_dir;
pub mod workloads;

pub use error::BenchError;

// The README's examples are compiled as doc tests too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
