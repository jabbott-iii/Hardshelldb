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

//! Invariant 1 in `docs/subsystems/bench.md`: every budget fails on a measurement slightly
//! over it and passes on one slightly under it, fed fixed measurements.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use hardshell_bench::budgets::{BUDGETS, Budget, Limit, Outcome, Quantity, evaluate};
use hardshell_bench::harness::{Better, Estimate, Measurement, Metric};

/// Which side of a limit a measurement lands on.
#[derive(Clone, Copy)]
enum Side {
    Within,
    Outside,
}

/// The values of `limit`'s quantities that land 0.1% on `side` of it.
fn values(limit: &Limit, side: Side) -> Vec<(Quantity, f64)> {
    let (over, under) = (1.001, 0.999);
    let factor = |higher_fails: bool| match (side, higher_fails) {
        (Side::Within, true) | (Side::Outside, false) => under,
        (Side::Within, false) | (Side::Outside, true) => over,
    };
    match *limit {
        Limit::AtMost(of, max) => vec![(of, max * factor(true))],
        Limit::AtLeast(of, min) => vec![(of, min * factor(false))],
        Limit::RatioAtMost(top, bottom, max) => {
            vec![(top, 1000.0 * max * factor(true)), (bottom, 1000.0)]
        }
        Limit::RatioAtLeast(top, bottom, min) => {
            vec![(top, 1000.0 * min * factor(false)), (bottom, 1000.0)]
        }
    }
}

/// Measurements that hold `values`, one per benchmark.
fn measurements(values: &[(Quantity, f64)]) -> Vec<Measurement> {
    let mut benches: BTreeMap<&'static str, Vec<Metric>> = BTreeMap::new();
    for &(quantity, value) in values {
        benches.entry(quantity.bench).or_default().push(Metric {
            name: quantity.metric,
            estimate: Estimate { value, mad: 0.0 },
            better: Better::Lower,
        });
    }
    benches
        .into_iter()
        .map(|(bench, metrics)| Measurement {
            bench,
            metrics,
            noisy: false,
        })
        .collect()
}

/// The outcome of `budget` when its limit numbered `outside` lands outside, if any, and every
/// other limit within.
fn outcome_of(budget: &Budget, outside: Option<usize>) -> Outcome {
    let values: Vec<(Quantity, f64)> = budget
        .limits
        .iter()
        .enumerate()
        .flat_map(|(index, limit)| {
            let side = if Some(index) == outside {
                Side::Outside
            } else {
                Side::Within
            };
            values(limit, side)
        })
        .collect();
    let outcomes = evaluate(&measurements(&values));
    outcomes
        .into_iter()
        .find(|(name, _)| *name == budget.name)
        .map(|(_, outcome)| outcome)
        .expect("`evaluate` reports every budget in `BUDGETS`")
}

#[test]
fn the_budgets_are_the_nine_in_the_overview() {
    let names: Vec<&str> = BUDGETS.iter().map(|budget| budget.name).collect();
    assert_eq!(
        names,
        [
            "Point lookup",
            "Read scaling",
            "Bulk load",
            "Durable commit",
            "Full scan",
            "Open",
            "Footprint",
            "Recovery",
            "Server throughput",
        ]
    );
}

#[test]
fn the_limits_are_the_overviews_numbers() {
    let q = |bench, metric| Quantity { bench, metric };
    let limits: Vec<Limit> = BUDGETS
        .iter()
        .flat_map(|budget| budget.limits.iter().copied())
        .collect();
    assert_eq!(
        limits,
        [
            Limit::AtMost(q("lookup/pk-warm", "median_ns"), 5_000.0),
            Limit::AtMost(q("lookup/pk-warm", "p99_ns"), 20_000.0),
            Limit::RatioAtLeast(
                q("lookup/pk-warm-8t", "lookups_per_s"),
                q("lookup/pk-warm-1t", "lookups_per_s"),
                6.0
            ),
            Limit::AtMost(q("load/1m-rows", "median_ns"), 3_000_000_000.0),
            Limit::RatioAtMost(
                q("commit/autocommit-insert", "median_ns"),
                q("device/fdatasync-4k", "median_ns"),
                1.5
            ),
            Limit::AtLeast(q("scan/count-filter", "rows_per_s"), 5_000_000.0),
            Limit::AtMost(q("open/10gib-clean", "median_ns"), 50_000_000.0),
            Limit::AtMost(q("size/embed", "bytes"), 3_000_000.0),
            Limit::AtMost(q("recovery/default-wal", "median_ns"), 200_000_000.0),
            Limit::AtLeast(q("server/simple-read", "reads_per_cpu_s"), 20_000.0),
        ]
    );
}

#[test]
fn each_budget_passes_slightly_within_it() {
    for budget in BUDGETS {
        assert_eq!(outcome_of(budget, None), Outcome::Met, "{}", budget.name);
    }
}

#[test]
fn each_limit_fails_slightly_outside_it() {
    for budget in BUDGETS {
        for index in 0..budget.limits.len() {
            let outcome = outcome_of(budget, Some(index));
            assert!(
                matches!(&outcome, Outcome::Missed(lines) if lines.len() == 1),
                "{} limit {index}: {outcome:?}",
                budget.name
            );
        }
    }
}

#[test]
fn a_missed_budget_says_by_how_much() {
    let point_lookup = &BUDGETS[0];
    assert_eq!(
        outcome_of(point_lookup, Some(0)),
        Outcome::Missed(vec![
            "`lookup/pk-warm` median_ns is 5.00 µs, 0.1% over the budget of 5.00 µs".to_owned()
        ])
    );
    let full_scan = &BUDGETS[4];
    assert_eq!(
        outcome_of(full_scan, Some(0)),
        Outcome::Missed(vec![
            "`scan/count-filter` rows_per_s is 5.00 M rows/s, 0.1% under the budget of 5.00 M \
             rows/s"
                .to_owned()
        ])
    );
    let durable_commit = &BUDGETS[3];
    assert_eq!(
        outcome_of(durable_commit, Some(0)),
        Outcome::Missed(vec![
            "`commit/autocommit-insert` median_ns is 1.50 times `device/fdatasync-4k` \
             median_ns, 0.1% over the budget of 1.5"
                .to_owned()
        ])
    );
}

#[test]
fn a_measurement_exactly_at_a_limit_passes() {
    let at = |quantity, value| measurements(&[(quantity, value)]);
    let pk = |metric| Quantity {
        bench: "lookup/pk-warm",
        metric,
    };
    let mut both = at(pk("median_ns"), 5_000.0);
    both[0]
        .metrics
        .extend(at(pk("p99_ns"), 20_000.0).remove(0).metrics);
    assert_eq!(evaluate(&both)[0], ("Point lookup", Outcome::Met));
    let scan = Quantity {
        bench: "scan/count-filter",
        metric: "rows_per_s",
    };
    assert_eq!(
        evaluate(&at(scan, 5_000_000.0))[4],
        ("Full scan", Outcome::Met)
    );
}

#[test]
fn a_budget_without_its_benchmarks_is_not_measured() {
    let outcomes = evaluate(&[]);
    assert_eq!(outcomes.len(), 9);
    assert!(
        outcomes
            .iter()
            .all(|(_, outcome)| *outcome == Outcome::NotMeasured)
    );
    // Durable commit needs both benchmarks: the device's sync time alone isn't enough.
    let sync_only = measurements(&[(
        Quantity {
            bench: "device/fdatasync-4k",
            metric: "median_ns",
        },
        2_000_000.0,
    )]);
    assert_eq!(
        evaluate(&sync_only)[3],
        ("Durable commit", Outcome::NotMeasured)
    );
}

#[test]
fn half_a_budget_missed_still_misses_it() {
    // The median is over its limit, and the p99 wasn't measured.
    let median_only = measurements(&[(
        Quantity {
            bench: "lookup/pk-warm",
            metric: "median_ns",
        },
        6_000.0,
    )]);
    assert!(matches!(&evaluate(&median_only)[0].1, Outcome::Missed(lines) if lines.len() == 1));
}

#[test]
fn a_ratio_that_isnt_a_number_misses_its_budget() {
    let zero = |bench, metric| (Quantity { bench, metric }, 0.0);
    let nan = measurements(&[
        zero("lookup/pk-warm-8t", "lookups_per_s"),
        zero("lookup/pk-warm-1t", "lookups_per_s"),
    ]);
    assert!(matches!(&evaluate(&nan)[1].1, Outcome::Missed(_)));
}
