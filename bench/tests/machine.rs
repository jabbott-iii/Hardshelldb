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

//! Invariant 3 in `docs/subsystems/bench.md`: on a machine other than the reference machine, no
//! budget is checked, and on the reference machine every budget is.

#![forbid(unsafe_code)]

use hardshell_bench::budgets::{BUDGETS, Outcome, Report, check};
use hardshell_bench::harness::{Better, Estimate, Measurement, Metric};
use hardshell_bench::machine::{Machine, REFERENCE_ID};

/// The reference machine in `docs/00-overview.md`, as `/proc` describes it.
fn reference() -> Machine {
    Machine {
        cpu_model: Some("11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz".to_owned()),
        cores: Some(8),
        threads: Some(16),
        ram_bytes: Some(16_063_108 * 1024),
        ..Machine::default()
    }
}

/// A point lookup four times over its budget.
fn slow_lookups() -> Vec<Measurement> {
    let metric = |name, value| Metric {
        name,
        estimate: Estimate { value, mad: 0.0 },
        better: Better::Lower,
    };
    vec![Measurement {
        bench: "lookup/pk-warm",
        metrics: vec![metric("median_ns", 20_000.0), metric("p99_ns", 80_000.0)],
        noisy: false,
    }]
}

#[test]
fn the_reference_machine_has_the_reference_id() {
    assert_eq!(reference().id().as_deref(), Some(REFERENCE_ID));
    assert!(reference().is_reference());
}

#[test]
fn the_reference_machine_checks_every_budget() {
    let Report::Checked(outcomes) = check(&reference(), &slow_lookups()) else {
        panic!("the reference machine skipped the budgets");
    };
    assert_eq!(outcomes.len(), BUDGETS.len());
    assert_eq!(outcomes[0].0, "Point lookup");
    assert!(matches!(&outcomes[0].1, Outcome::Missed(lines) if lines.len() == 2));
    assert!(
        outcomes[1..]
            .iter()
            .all(|(_, outcome)| *outcome == Outcome::NotMeasured)
    );
}

#[test]
fn another_machine_skips_the_budgets() {
    let others = [
        // Another CPU.
        Machine {
            cpu_model: Some("AMD Ryzen 9 7950X 16-Core Processor".to_owned()),
            ..reference()
        },
        // The same CPU with half the threads, as with simultaneous multithreading turned off.
        Machine {
            threads: Some(8),
            ..reference()
        },
        // The same CPU with more RAM.
        Machine {
            ram_bytes: Some(32 << 30),
            ..reference()
        },
    ];
    for machine in others {
        assert!(machine.id().is_some());
        assert!(!machine.is_reference(), "{machine:?}");
        assert_eq!(
            check(&machine, &slow_lookups()),
            Report::Skipped,
            "{machine:?}"
        );
    }
}

#[test]
fn a_machine_without_an_id_skips_the_budgets() {
    let unknown = Machine {
        cpu_model: None,
        ..reference()
    };
    assert_eq!(unknown.id(), None);
    assert_eq!(check(&unknown, &slow_lookups()), Report::Skipped);
    assert_eq!(check(&Machine::default(), &slow_lookups()), Report::Skipped);
}
