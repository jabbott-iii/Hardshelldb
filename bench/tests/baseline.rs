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

//! Invariant 2 in `docs/subsystems/bench.md`, the regression detection: a result more than 10%
//! worse than its baseline, by more than three times the combined noise, fails, and a result
//! within either bound passes. Also checks that a baseline file reads back what was written.

#![forbid(unsafe_code)]

use hardshell_bench::baseline::{Baseline, Comparison, Verdict, compare};
use hardshell_bench::harness::{Better, Estimate, Metric};

fn metric(better: Better, value: f64, mad: f64) -> Metric {
    Metric {
        name: match better {
            Better::Lower => "median_ns",
            Better::Higher => "bytes_per_s",
        },
        estimate: Estimate { value, mad },
        better,
    }
}

fn base(value: f64, mad: f64) -> Option<Estimate> {
    Some(Estimate { value, mad })
}

fn verdict(better: Better, current: f64, baseline: f64) -> Verdict {
    compare(&metric(better, current, 0.0), base(baseline, 0.0), false).verdict
}

#[test]
fn a_time_10_1_percent_slower_fails() {
    assert_eq!(verdict(Better::Lower, 110.1, 100.0), Verdict::Slower);
}

#[test]
fn a_time_9_9_percent_slower_passes() {
    assert_eq!(verdict(Better::Lower, 109.9, 100.0), Verdict::Ok);
}

#[test]
fn a_rate_10_1_percent_lower_fails() {
    assert_eq!(verdict(Better::Higher, 89.9, 100.0), Verdict::Slower);
}

#[test]
fn a_rate_9_9_percent_lower_passes() {
    assert_eq!(verdict(Better::Higher, 90.1, 100.0), Verdict::Ok);
}

#[test]
fn being_faster_never_fails() {
    assert_eq!(verdict(Better::Lower, 10.0, 100.0), Verdict::Ok);
    assert_eq!(verdict(Better::Higher, 1000.0, 100.0), Verdict::Ok);
}

#[test]
fn a_large_but_noisy_difference_passes() {
    // 50% slower, but the combined noise is √(20² + 20²) ≈ 28.3, and three times that, about
    // 84.9, is more than the difference of 50.
    let comparison = compare(
        &metric(Better::Lower, 150.0, 20.0),
        base(100.0, 20.0),
        false,
    );
    assert_eq!(comparison.verdict, Verdict::Ok);
    assert_eq!(comparison.change, Some(0.5));
}

#[test]
fn a_large_difference_beyond_the_noise_fails() {
    // The combined noise is √(10² + 10²) ≈ 14.1, and three times that, about 42.4, is less
    // than the difference of 50.
    let comparison = compare(
        &metric(Better::Lower, 150.0, 10.0),
        base(100.0, 10.0),
        false,
    );
    assert_eq!(comparison.verdict, Verdict::Slower);
}

#[test]
fn the_noise_of_either_side_counts() {
    // Only the baseline is noisy: √(0² + 17²) = 17, and three times that, 51, covers 50.
    let quiet_now = compare(&metric(Better::Lower, 150.0, 0.0), base(100.0, 17.0), false);
    assert_eq!(quiet_now.verdict, Verdict::Ok);
    // Only the new result is noisy, by the same amount.
    let quiet_before = compare(&metric(Better::Lower, 150.0, 17.0), base(100.0, 0.0), false);
    assert_eq!(quiet_before.verdict, Verdict::Ok);
}

#[test]
fn a_noisy_result_is_reported_and_passes() {
    let comparison = compare(&metric(Better::Lower, 500.0, 0.0), base(100.0, 0.0), true);
    assert_eq!(
        comparison,
        Comparison {
            change: Some(4.0),
            verdict: Verdict::Noisy,
        }
    );
}

#[test]
fn a_result_without_a_baseline_is_new_and_passes() {
    let comparison = compare(&metric(Better::Lower, 500.0, 0.0), None, false);
    assert_eq!(
        comparison,
        Comparison {
            change: None,
            verdict: Verdict::New,
        }
    );
    let noisy = compare(&metric(Better::Lower, 500.0, 0.0), None, true);
    assert_eq!(noisy.verdict, Verdict::Noisy);
}

#[test]
fn a_baseline_of_zero_counts_as_missing() {
    let comparison = compare(&metric(Better::Lower, 5.0, 0.0), base(0.0, 0.0), false);
    assert_eq!(comparison.verdict, Verdict::New);
}

#[test]
fn a_baseline_file_reads_back_exactly() {
    let mut baseline = Baseline::new("a CPU, 8 cores, 16 threads, 15.3 GiB; recorded 2026-12-10");
    let results = [
        ("crc32c/4k", "bytes_per_s", 1_523_456_789.123_456_7, 1_234.5),
        ("device/fdatasync-4k", "median_ns", 2_104_000.25, 0.1 + 0.2),
        ("device/fdatasync-4k", "p99_ns", 9_876_543.0, 0.0),
        ("varint/decode", "values_per_s", 1e-7, f64::MIN_POSITIVE),
    ];
    for (bench, metric, value, mad) in results {
        baseline.insert(bench, metric, Estimate { value, mad });
    }
    let read = Baseline::parse(&baseline.to_text(), "b.txt").unwrap();
    assert_eq!(read, baseline);
    for (bench, metric, value, mad) in results {
        assert_eq!(read.get(bench, metric), Some(Estimate { value, mad }));
    }
}
