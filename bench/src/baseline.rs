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

//! Each machine's stored results, [`Baseline`], and the rule that decides whether a new result
//! is a regression, [`compare`].
//!
//! A baseline file, `bench/baseline/<machine-id>.txt`, holds one line per benchmark and metric:
//! the benchmark, the metric, the median, and the median absolute deviation (MAD), separated by
//! spaces. Lines that start with `#` are comments; the first that starts with `# machine: `
//! records the machine and when the baseline was saved.
//!
//! ```text
//! # machine: Example CPU, 8 cores, 16 threads, 15.3 GiB; recorded 2026-12-10 at d52eb75
//! # benchmark  metric  median  mad
//! crc32c/4k  bytes_per_s  1523456789.5  1234.5
//! ```

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::error::BenchError;
use crate::harness::{Better, Estimate, Metric};

/// A result fails when it is more than this fraction worse than its baseline.
pub const THRESHOLD: f64 = 0.10;

/// A result fails only when it also differs from its baseline by more than this many times the
/// combined noise of the two.
pub const NOISE_FACTOR: f64 = 3.0;

/// The comment that starts the line recording the machine and the date.
const MACHINE_PREFIX: &str = "# machine: ";

/// One machine's stored results.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Baseline {
    recorded: Option<String>,
    entries: BTreeMap<(String, String), Estimate>,
}

impl Baseline {
    /// An empty baseline whose header records `recorded`, such as `<machine>; recorded <date>
    /// at <commit>`.
    pub fn new(recorded: impl Into<String>) -> Baseline {
        Baseline {
            recorded: Some(recorded.into()),
            entries: BTreeMap::new(),
        }
    }

    /// Parses the text of a baseline file. `path` names the file in errors.
    ///
    /// # Errors
    ///
    /// [`BenchError::Baseline`] for a line without exactly four fields, a value or MAD that
    /// isn't a finite number of at least 0, or a benchmark and metric given twice.
    pub fn parse(text: &str, path: &str) -> Result<Baseline, BenchError> {
        let mut baseline = Baseline::default();
        for (index, line) in text.lines().enumerate() {
            let fail = |reason: String| BenchError::Baseline {
                path: path.to_owned(),
                line: index + 1,
                reason,
            };
            let line = line.trim();
            if let Some(recorded) = line.strip_prefix(MACHINE_PREFIX) {
                baseline.recorded.get_or_insert_with(|| recorded.to_owned());
                continue;
            }
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split_whitespace().collect();
            let &[bench, metric, value, mad] = fields.as_slice() else {
                return Err(fail(format!("expected 4 fields, found {}", fields.len())));
            };
            let estimate = Estimate {
                value: number(value).map_err(&fail)?,
                mad: number(mad).map_err(&fail)?,
            };
            let key = (bench.to_owned(), metric.to_owned());
            if baseline.entries.insert(key, estimate).is_some() {
                return Err(fail(format!("`{bench} {metric}` appears twice")));
            }
        }
        Ok(baseline)
    }

    /// What the header records: the machine and when the baseline was saved.
    pub fn recorded(&self) -> Option<&str> {
        self.recorded.as_deref()
    }

    /// The stored result of `bench`'s `metric`.
    pub fn get(&self, bench: &str, metric: &str) -> Option<Estimate> {
        self.entries
            .get(&(bench.to_owned(), metric.to_owned()))
            .copied()
    }

    /// Stores a result, replacing any earlier one for the same benchmark and metric.
    pub fn insert(&mut self, bench: &str, metric: &str, estimate: Estimate) {
        self.entries
            .insert((bench.to_owned(), metric.to_owned()), estimate);
    }

    /// Replaces what the header records.
    pub fn set_recorded(&mut self, recorded: impl Into<String>) {
        self.recorded = Some(recorded.into());
    }

    /// How many results the baseline holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the baseline holds no results.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The text of the baseline file, with the results sorted by benchmark and metric. Each
    /// number is written in the shortest form that reads back as exactly the same `f64`.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        // Writing to a `String` can't fail.
        if let Some(recorded) = &self.recorded {
            let _ = writeln!(text, "{MACHINE_PREFIX}{recorded}");
        }
        let _ = writeln!(text, "# benchmark  metric  median  mad");
        for ((bench, metric), estimate) in &self.entries {
            let _ = writeln!(
                text,
                "{bench:<24} {metric:<14} {} {}",
                estimate.value, estimate.mad
            );
        }
        text
    }
}

/// Parses a value or a MAD.
fn number(text: &str) -> Result<f64, String> {
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() && value >= 0.0 => Ok(value),
        _ => Err(format!("`{text}` isn't a finite number of at least 0")),
    }
}

/// How a result compares with its baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    /// Within the threshold or the noise: passes.
    Ok,
    /// More than [`THRESHOLD`] worse, and by more than [`NOISE_FACTOR`] times the combined
    /// noise: fails the run.
    Slower,
    /// No baseline to compare with: reported, and passes.
    New,
    /// The result stayed noisy after every rerun: reported, and passes.
    Noisy,
}

/// A result compared with its baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    /// The change from the baseline as a fraction of it, positive when the value went up, or
    /// `None` without a baseline to compare with.
    pub change: Option<f64>,
    /// Whether the result passes.
    pub verdict: Verdict,
}

/// Compares `metric` with its stored result, `baseline`. `noisy` says whether the measurement
/// stayed noisy.
///
/// The result is a regression only when it is worse by more than [`THRESHOLD`] of the
/// baseline, and also by more than [`NOISE_FACTOR`] times the combined noise, the square root
/// of the sum of the two MADs' squares. The second condition keeps noise alone from failing a
/// run; the first keeps a very steady benchmark from failing over a difference too small to
/// matter. A baseline value of 0 can't be compared as a fraction, so it counts as missing.
pub fn compare(metric: &Metric, baseline: Option<Estimate>, noisy: bool) -> Comparison {
    let current = metric.estimate;
    let Some(base) = baseline.filter(|base| base.value > 0.0) else {
        return Comparison {
            change: None,
            verdict: if noisy { Verdict::Noisy } else { Verdict::New },
        };
    };
    let difference = current.value - base.value;
    let change = difference / base.value;
    let worse = match metric.better {
        Better::Lower => change,
        Better::Higher => -change,
    };
    let noise = current.mad.hypot(base.mad);
    let verdict = if noisy {
        Verdict::Noisy
    } else if worse > THRESHOLD && difference.abs() > NOISE_FACTOR * noise {
        Verdict::Slower
    } else {
        Verdict::Ok
    };
    Comparison {
        change: Some(change),
        verdict,
    }
}

#[cfg(test)]
mod tests {
    use super::{Baseline, number};
    use crate::error::BenchError;
    use crate::harness::Estimate;

    fn estimate(value: f64, mad: f64) -> Estimate {
        Estimate { value, mad }
    }

    fn parse_error(text: &str) -> (usize, String) {
        match Baseline::parse(text, "b.txt") {
            Err(BenchError::Baseline { path, line, reason }) => {
                assert_eq!(path, "b.txt");
                (line, reason)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parse_skips_comments_and_blank_lines() {
        let text = "# machine: a CPU; recorded 2026-12-10 at abc\n\n# a note\n\
                    crc32c/4k bytes_per_s 1000.5 2\n  varint/decode  values_per_s  7 0  \n";
        let baseline = Baseline::parse(text, "b.txt").unwrap();
        assert_eq!(
            baseline.recorded(),
            Some("a CPU; recorded 2026-12-10 at abc")
        );
        assert_eq!(baseline.len(), 2);
        assert_eq!(
            baseline.get("crc32c/4k", "bytes_per_s"),
            Some(estimate(1000.5, 2.0))
        );
        assert_eq!(
            baseline.get("varint/decode", "values_per_s"),
            Some(estimate(7.0, 0.0))
        );
        assert_eq!(baseline.get("crc32c/4k", "median_ns"), None);
    }

    #[test]
    fn parse_keeps_the_first_machine_line() {
        let text = "# machine: first\n# machine: second\n";
        let baseline = Baseline::parse(text, "b.txt").unwrap();
        assert_eq!(baseline.recorded(), Some("first"));
        assert!(baseline.is_empty());
    }

    #[test]
    fn parse_rejects_a_line_without_four_fields() {
        assert_eq!(
            parse_error("# ok\ncrc32c/4k bytes_per_s 1\n"),
            (2, "expected 4 fields, found 3".to_owned())
        );
        assert_eq!(
            parse_error("a b 1 2 3\n"),
            (1, "expected 4 fields, found 5".to_owned())
        );
    }

    #[test]
    fn parse_rejects_a_bad_number() {
        assert_eq!(
            parse_error("a b fast 2\n"),
            (1, "`fast` isn't a finite number of at least 0".to_owned())
        );
        assert_eq!(
            parse_error("a b 1 -2\n"),
            (1, "`-2` isn't a finite number of at least 0".to_owned())
        );
        assert_eq!(
            parse_error("a b inf 2\n"),
            (1, "`inf` isn't a finite number of at least 0".to_owned())
        );
        assert_eq!(
            parse_error("a b NaN 2\n"),
            (1, "`NaN` isn't a finite number of at least 0".to_owned())
        );
    }

    #[test]
    fn parse_rejects_a_result_given_twice() {
        assert_eq!(
            parse_error("a b 1 2\nc b 1 2\na b 3 4\n"),
            (3, "`a b` appears twice".to_owned())
        );
    }

    #[test]
    fn number_accepts_zero() {
        assert_eq!(number("0"), Ok(0.0));
        assert_eq!(number("1e3"), Ok(1000.0));
    }

    #[test]
    fn to_text_writes_the_header_and_sorted_lines() {
        let mut baseline = Baseline::new("a CPU; recorded 2026-12-10 at abc");
        baseline.insert("varint/decode", "values_per_s", estimate(0.1, 0.0));
        baseline.insert("crc32c/4k", "bytes_per_s", estimate(1523456789.5, 1234.5));
        assert_eq!(
            baseline.to_text(),
            "\
# machine: a CPU; recorded 2026-12-10 at abc
# benchmark  metric  median  mad
crc32c/4k                bytes_per_s    1523456789.5 1234.5
varint/decode            values_per_s   0.1 0
"
        );
    }

    #[test]
    fn insert_replaces_an_earlier_result() {
        let mut baseline = Baseline::new("x");
        baseline.insert("a", "b", estimate(1.0, 0.0));
        baseline.insert("a", "b", estimate(2.0, 0.5));
        assert_eq!(baseline.len(), 1);
        assert_eq!(baseline.get("a", "b"), Some(estimate(2.0, 0.5)));
        baseline.set_recorded("y");
        assert_eq!(baseline.recorded(), Some("y"));
    }
}
