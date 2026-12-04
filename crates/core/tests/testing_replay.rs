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

//! Checks that a failing property test prints its seed, and that running it again with that
//! seed in `NADIR_SEED` reproduces the same failure.
//!
//! The seed comes from an environment variable, which a test can't set for itself without
//! `unsafe` code, so this program runs itself again as a child process with the variable set,
//! and reads the failure report the child prints to stderr. It has its own `main`
//! (`harness = false` in `Cargo.toml`) so the child's output holds only the report.

#![forbid(unsafe_code)]

use std::process::Command;

use hardshell_core::testing::{SEED_VAR, check};

/// The argument that makes this program the child.
const CHILD: &str = "--testing-replay-child";

fn main() {
    if std::env::args().nth(1).as_deref() == Some(CHILD) {
        fail_on_multiples_of_eight();
    } else {
        a_failure_replays_from_its_seed();
    }
}

/// The child: a property that fails on the first case whose number is a multiple of eight.
/// Which case that is depends on the seed.
fn fail_on_multiples_of_eight() {
    check(
        "no multiples of eight",
        1_000,
        |rng| rng.below(1 << 20),
        |&value| {
            if value % 8 == 0 {
                Err(format!("{value} is a multiple of eight"))
            } else {
                Ok(())
            }
        },
    );
}

/// The parent: runs the child with no seed, then with the seed its report names, then with
/// another seed.
fn a_failure_replays_from_its_seed() {
    let first = run_child(None);
    let seed = replay_seed(&first);
    let again = run_child(Some(&seed));
    assert_eq!(again, first, "the same seed gave a different failure");

    let other = format!("{:#x}", parse_seed(&seed).wrapping_add(1));
    let different = run_child(Some(&other));
    assert_eq!(replay_seed(&different), other);
    assert_ne!(
        input_line(&different),
        input_line(&first),
        "another seed gave the same input"
    );
}

/// Runs the child with `NADIR_SEED` set to `seed`, or unset, and returns its failure report:
/// the lines from `property …` to `to reproduce …`.
fn run_child(seed: Option<&str>) -> Vec<String> {
    let program = std::env::current_exe().expect("the test knows its own path");
    let mut child = Command::new(program);
    child.arg(CHILD);
    match seed {
        Some(seed) => child.env(SEED_VAR, seed),
        None => child.env_remove(SEED_VAR),
    };
    let output = child.output().expect("the child runs");
    assert!(!output.status.success(), "the property should fail");
    let stderr = String::from_utf8(output.stderr).expect("the report is UTF-8");
    let lines: Vec<&str> = stderr.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.starts_with("property `no multiples of eight` failed at case"));
    let end = lines
        .iter()
        .position(|line| line.starts_with("  to reproduce, run the test again with "));
    match (start, end) {
        (Some(start), Some(end)) if start < end => lines[start..=end]
            .iter()
            .map(|line| line.to_string())
            .collect(),
        _ => panic!("no report in the child's stderr:\n{stderr}"),
    }
}

/// The seed in the report's last line, as written there.
fn replay_seed(report: &[String]) -> String {
    let last = report.last().expect("the report has lines");
    last.strip_prefix(&format!(
        "  to reproduce, run the test again with {SEED_VAR}="
    ))
    .unwrap_or_else(|| panic!("unexpected last line: {last}"))
    .to_string()
}

fn input_line(report: &[String]) -> &str {
    report
        .iter()
        .find(|line| line.starts_with("  input: "))
        .expect("the report shows the input")
}

fn parse_seed(seed: &str) -> u64 {
    let hex = seed
        .strip_prefix("0x")
        .expect("the report writes the seed in hexadecimal");
    u64::from_str_radix(hex, 16).expect("the seed is a u64")
}
