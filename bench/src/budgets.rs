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

//! The performance budgets in `docs/00-overview.md` as checks, [`BUDGETS`], and [`check`],
//! which applies them to a run's measurements on the reference machine.
//!
//! Each budget names the benchmarks and metrics it limits. A budget whose benchmarks a run
//! didn't measure, because no task has built them yet or a filter left them out, is reported as
//! not measured, and passes.

use crate::format;
use crate::harness::Measurement;
use crate::machine::Machine;

/// One measured quantity: a benchmark's metric.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quantity {
    /// The benchmark, such as `lookup/pk-warm`.
    pub bench: &'static str,
    /// The metric, such as `median_ns`.
    pub metric: &'static str,
}

/// One limit of a budget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Limit {
    /// The quantity is at most the number.
    AtMost(Quantity, f64),
    /// The quantity is at least the number.
    AtLeast(Quantity, f64),
    /// The first quantity divided by the second is at most the number.
    RatioAtMost(Quantity, Quantity, f64),
    /// The first quantity divided by the second is at least the number.
    RatioAtLeast(Quantity, Quantity, f64),
}

/// One budget from `docs/00-overview.md`: its name there, and its limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    /// The name in the overview's table, such as `Point lookup`.
    pub name: &'static str,
    /// What must hold for the budget to be met.
    pub limits: &'static [Limit],
}

const fn quantity(bench: &'static str, metric: &'static str) -> Quantity {
    Quantity { bench, metric }
}

/// The nine budgets in "Budgets" in `docs/00-overview.md`, with the benchmarks that "Budgets as
/// benchmarks" in `docs/subsystems/bench.md` assigns them. Sizes use powers of 1,000: 3 MB is
/// 3,000,000 bytes.
pub const BUDGETS: &[Budget] = &[
    Budget {
        name: "Point lookup",
        limits: &[
            Limit::AtMost(quantity("lookup/pk-warm", "median_ns"), 5_000.0),
            Limit::AtMost(quantity("lookup/pk-warm", "p99_ns"), 20_000.0),
        ],
    },
    Budget {
        name: "Read scaling",
        limits: &[Limit::RatioAtLeast(
            quantity("lookup/pk-warm-8t", "lookups_per_s"),
            quantity("lookup/pk-warm-1t", "lookups_per_s"),
            6.0,
        )],
    },
    Budget {
        name: "Bulk load",
        limits: &[Limit::AtMost(
            quantity("load/1m-rows", "median_ns"),
            3_000_000_000.0,
        )],
    },
    Budget {
        name: "Durable commit",
        limits: &[Limit::RatioAtMost(
            quantity("commit/autocommit-insert", "median_ns"),
            quantity("device/fdatasync-4k", "median_ns"),
            1.5,
        )],
    },
    Budget {
        name: "Full scan",
        limits: &[Limit::AtLeast(
            quantity("scan/count-filter", "rows_per_s"),
            5_000_000.0,
        )],
    },
    Budget {
        name: "Open",
        limits: &[Limit::AtMost(
            quantity("open/10gib-clean", "median_ns"),
            50_000_000.0,
        )],
    },
    Budget {
        name: "Footprint",
        limits: &[Limit::AtMost(quantity("size/embed", "bytes"), 3_000_000.0)],
    },
    Budget {
        name: "Recovery",
        limits: &[Limit::AtMost(
            quantity("recovery/default-wal", "median_ns"),
            200_000_000.0,
        )],
    },
    Budget {
        name: "Server throughput",
        limits: &[Limit::AtLeast(
            quantity("server/simple-read", "reads_per_cpu_s"),
            20_000.0,
        )],
    },
];

/// How a budget fared in a run.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Every limit was measured and held.
    Met,
    /// At least one limit was measured and didn't hold; each line says which, and by how much.
    Missed(Vec<String>),
    /// No limit failed, but at least one wasn't measured.
    NotMeasured,
}

/// What a run's budget check found.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    /// The run wasn't on the reference machine, so no budget was checked.
    Skipped,
    /// Each budget, in the order of [`BUDGETS`], with its outcome.
    Checked(Vec<(&'static str, Outcome)>),
}

/// Checks [`BUDGETS`] against `measurements` when `machine` is the reference machine, and
/// skips them on any other (invariants 1 and 3 in `docs/subsystems/bench.md`).
pub fn check(machine: &Machine, measurements: &[Measurement]) -> Report {
    if machine.is_reference() {
        Report::Checked(evaluate(measurements))
    } else {
        Report::Skipped
    }
}

/// Checks every budget in [`BUDGETS`] against `measurements`, on whatever machine they came
/// from.
pub fn evaluate(measurements: &[Measurement]) -> Vec<(&'static str, Outcome)> {
    BUDGETS
        .iter()
        .map(|budget| (budget.name, outcome(budget, measurements)))
        .collect()
}

fn outcome(budget: &Budget, measurements: &[Measurement]) -> Outcome {
    let mut missed = Vec::new();
    let mut unmeasured = false;
    for limit in budget.limits {
        match held(limit, measurements) {
            Some(Ok(())) => {}
            Some(Err(line)) => missed.push(line),
            None => unmeasured = true,
        }
    }
    if !missed.is_empty() {
        Outcome::Missed(missed)
    } else if unmeasured {
        Outcome::NotMeasured
    } else {
        Outcome::Met
    }
}

/// Whether `limit` held: `None` when a quantity it needs wasn't measured, and otherwise `Ok`, or
/// `Err` with a line that says how it was missed. A value that isn't a number, such as a ratio
/// of 0 to 0, never holds.
fn held(limit: &Limit, measurements: &[Measurement]) -> Option<Result<(), String>> {
    let found = |quantity: &Quantity| find(quantity, measurements);
    Some(match *limit {
        Limit::AtMost(of, max) => {
            let value = found(&of)?;
            if value <= max {
                Ok(())
            } else {
                Err(value_line(of, value, "over", max))
            }
        }
        Limit::AtLeast(of, min) => {
            let value = found(&of)?;
            if value >= min {
                Ok(())
            } else {
                Err(value_line(of, value, "under", min))
            }
        }
        Limit::RatioAtMost(top, bottom, max) => {
            let ratio = found(&top)? / found(&bottom)?;
            if ratio <= max {
                Ok(())
            } else {
                Err(ratio_line(top, bottom, ratio, "over", max))
            }
        }
        Limit::RatioAtLeast(top, bottom, min) => {
            let ratio = found(&top)? / found(&bottom)?;
            if ratio >= min {
                Ok(())
            } else {
                Err(ratio_line(top, bottom, ratio, "under", min))
            }
        }
    })
}

/// The line for a missed limit on one quantity, with the margin as a percentage of the limit,
/// since a value rounded to three digits can look equal to the limit.
fn value_line(of: Quantity, value: f64, side: &str, limit: f64) -> String {
    format!(
        "`{}` {} is {}, {:.1}% {side} the budget of {}",
        of.bench,
        of.metric,
        format::value(of.metric, value),
        margin(value, limit),
        format::value(of.metric, limit)
    )
}

/// How far `value` is from `limit`, as a percentage of `limit`.
fn margin(value: f64, limit: f64) -> f64 {
    (value - limit).abs() / limit * 100.0
}

/// The line for a missed limit on a ratio of two quantities.
fn ratio_line(top: Quantity, bottom: Quantity, ratio: f64, side: &str, limit: f64) -> String {
    format!(
        "`{}` {} is {ratio:.2} times `{}` {}, {:.1}% {side} the budget of {limit}",
        top.bench,
        top.metric,
        bottom.bench,
        bottom.metric,
        margin(ratio, limit)
    )
}

/// The measured value of `quantity`, if the run measured it.
fn find(quantity: &Quantity, measurements: &[Measurement]) -> Option<f64> {
    measurements
        .iter()
        .find(|measurement| measurement.bench == quantity.bench)?
        .metrics
        .iter()
        .find(|metric| metric.name == quantity.metric)
        .map(|metric| metric.estimate.value)
}
