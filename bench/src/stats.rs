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

//! The few statistics the harness needs: the [`median`] and the median absolute deviation
//! ([`mad`]) of a handful of repetitions, and a [`Histogram`] of latencies, from which the median
//! and the 99th percentile come.

/// How far apart the histogram's buckets are: each bucket's upper edge is 1% above its lower
/// edge.
const STEP: f64 = 1.01;

/// The median of `values`: the middle value once sorted, or the mean of the two middle values
/// when there is an even number of them. Returns `None` for an empty slice.
///
/// # Examples
///
/// ```
/// use hardshell_bench::stats::median;
///
/// assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
/// assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), Some(2.5));
/// assert_eq!(median(&[]), None);
/// ```
pub fn median(values: &[f64]) -> Option<f64> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    match sorted.len() {
        0 => None,
        len if len % 2 == 1 => sorted.get(middle).copied(),
        _ => {
            let below = sorted.get(middle - 1)?;
            let above = sorted.get(middle)?;
            Some(below.midpoint(*above))
        }
    }
}

/// The median absolute deviation (MAD) of `values`: the median of each value's distance from
/// the median. Unlike the standard deviation, one wild value barely moves it, which suits
/// repetitions where one may be disturbed by another program. Returns `None` for an empty slice.
///
/// # Examples
///
/// ```
/// use hardshell_bench::stats::mad;
///
/// // The median is 10, the distances are 0, 1, 1, and 90, and their median is 1.
/// assert_eq!(mad(&[9.0, 10.0, 11.0, 100.0, 10.0]), Some(1.0));
/// ```
pub fn mad(values: &[f64]) -> Option<f64> {
    let center = median(values)?;
    let distances: Vec<f64> = values.iter().map(|value| (value - center).abs()).collect();
    median(&distances)
}

/// Counts of durations in nanoseconds, in buckets 1% apart, so millions of samples take a few
/// kilobytes and every quantile is read to within 1%.
///
/// Bucket `i` holds the durations from 1.01ⁱ up to 1.01ⁱ⁺¹ nanoseconds; durations of 0 have a
/// bucket of their own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Histogram {
    zero: u64,
    buckets: Vec<u64>,
    count: u64,
}

impl Histogram {
    /// An empty histogram.
    pub fn new() -> Histogram {
        Histogram::default()
    }

    /// Adds one duration of `nanos` nanoseconds.
    pub fn record(&mut self, nanos: u64) {
        self.count += 1;
        if nanos == 0 {
            self.zero += 1;
            return;
        }
        let index = bucket(nanos);
        if index >= self.buckets.len() {
            self.buckets.resize(index + 1, 0);
        }
        if let Some(slot) = self.buckets.get_mut(index) {
            *slot += 1;
        }
    }

    /// How many durations were recorded.
    pub fn count(&self) -> u64 {
        self.count
    }

    /// The duration at quantile `q`, from 0.0 up to 1.0, in nanoseconds: the smallest recorded
    /// duration that at least `q` of all of them are at or below (the nearest-rank method), read
    /// as the geometric middle of its bucket, so it is within 0.5% of the duration itself.
    /// Returns `None` when the histogram is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use hardshell_bench::stats::Histogram;
    ///
    /// let mut histogram = Histogram::new();
    /// for nanos in 1..=100 {
    ///     histogram.record(nanos * 1000);
    /// }
    /// let median = histogram.quantile(0.5).unwrap();
    /// assert!((median - 50_000.0).abs() < 50_000.0 * 0.005);
    /// ```
    pub fn quantile(&self, q: f64) -> Option<f64> {
        if self.count == 0 {
            return None;
        }
        // The rank, counted from 1, of the duration to report. `q` is clamped so the rank stays
        // between 1 and the count.
        let rank = (q.clamp(0.0, 1.0) * as_f64(self.count)).ceil().max(1.0);
        let mut seen = as_f64(self.zero);
        if seen >= rank {
            return Some(0.0);
        }
        for (index, &count) in self.buckets.iter().enumerate() {
            seen += as_f64(count);
            if seen >= rank {
                return Some(middle(index));
            }
        }
        // The loop reaches the rank by the last bucket, because the rank is at most the count.
        self.buckets.len().checked_sub(1).map(middle)
    }
}

/// The bucket that holds `nanos`, which is at least 1: the whole part of log₁.₀₁(`nanos`).
fn bucket(nanos: u64) -> usize {
    let index = (as_f64(nanos).ln() / STEP.ln()).floor();
    // `nanos` is at least 1, so the index is at least 0, and `u64::MAX` gives 4,458, so
    // the conversion neither truncates nor saturates.
    index as usize
}

/// The geometric middle of bucket `index`: 1.01 raised to `index` + ½.
fn middle(index: usize) -> f64 {
    // Bucket indexes stay below 4,500, which `i32` holds exactly.
    let exponent = i32::try_from(index).unwrap_or(i32::MAX);
    STEP.powi(exponent) * STEP.sqrt()
}

/// Converts a count or a duration in nanoseconds to `f64`. Both stay far below 2⁵³, about 104
/// days in nanoseconds, below which every integer is exact in an `f64`.
pub(crate) fn as_f64(value: u64) -> f64 {
    value as f64
}

#[cfg(test)]
mod tests {
    use super::{Histogram, bucket, mad, median, middle};

    fn close(actual: f64, expected: f64, tolerance: f64) -> bool {
        (actual - expected).abs() <= expected * tolerance
    }

    #[test]
    fn median_of_an_odd_count_is_the_middle_value() {
        assert_eq!(median(&[5.0, 1.0, 4.0, 2.0, 3.0]), Some(3.0));
        assert_eq!(median(&[7.0]), Some(7.0));
    }

    #[test]
    fn median_of_an_even_count_is_the_mean_of_the_middle_two() {
        assert_eq!(median(&[1.0, 10.0]), Some(5.5));
        assert_eq!(median(&[8.0, 2.0, 6.0, 4.0]), Some(5.0));
    }

    #[test]
    fn median_of_nothing_is_none() {
        assert_eq!(median(&[]), None);
        assert_eq!(mad(&[]), None);
    }

    #[test]
    fn mad_ignores_one_wild_value() {
        // Median 100; distances 2, 1, 0, 1, 900; their median is 1.
        assert_eq!(mad(&[98.0, 101.0, 100.0, 99.0, 1000.0]), Some(1.0));
    }

    #[test]
    fn mad_of_equal_values_is_zero() {
        assert_eq!(mad(&[3.0, 3.0, 3.0]), Some(0.0));
    }

    #[test]
    fn mad_of_an_even_count() {
        // Median 2.5; distances 1.5, 0.5, 0.5, 1.5; their median is 1.0.
        assert_eq!(mad(&[1.0, 2.0, 3.0, 4.0]), Some(1.0));
    }

    #[test]
    fn buckets_are_one_percent_apart() {
        assert_eq!(bucket(1), 0);
        assert_eq!(bucket(100), 462);
        assert_eq!(bucket(101), 463);
        assert_eq!(bucket(u64::MAX), 4458);
        assert!(close(middle(0), 1.01_f64.sqrt(), 1e-12));
        assert!(close(middle(462) / middle(461), 1.01, 1e-12));
    }

    #[test]
    fn empty_histogram_has_no_quantile() {
        let histogram = Histogram::new();
        assert_eq!(histogram.count(), 0);
        assert_eq!(histogram.quantile(0.5), None);
    }

    #[test]
    fn quantiles_of_known_samples() {
        let mut histogram = Histogram::new();
        for nanos in 1..=1000_u64 {
            histogram.record(nanos * 10);
        }
        assert_eq!(histogram.count(), 1000);
        // Nearest rank: the median is the 500th value, 5,000 ns, and the 99th percentile the
        // 990th, 9,900 ns. Each is read as its bucket's middle, within 0.5%.
        assert!(close(histogram.quantile(0.5).unwrap(), 5_000.0, 0.005));
        assert!(close(histogram.quantile(0.99).unwrap(), 9_900.0, 0.005));
        assert!(close(histogram.quantile(1.0).unwrap(), 10_000.0, 0.005));
        assert!(close(histogram.quantile(0.0).unwrap(), 10.0, 0.005));
    }

    #[test]
    fn p99_sees_the_slow_tail() {
        let mut histogram = Histogram::new();
        for _ in 0..98 {
            histogram.record(100);
        }
        histogram.record(50_000);
        histogram.record(60_000);
        assert!(close(histogram.quantile(0.5).unwrap(), 100.0, 0.005));
        // The 99th of 100 values is the first slow one.
        assert!(close(histogram.quantile(0.99).unwrap(), 50_000.0, 0.005));
    }

    #[test]
    fn zero_durations_have_their_own_bucket() {
        let mut histogram = Histogram::new();
        histogram.record(0);
        histogram.record(0);
        histogram.record(1_000);
        assert_eq!(histogram.quantile(0.5), Some(0.0));
        assert!(close(histogram.quantile(1.0).unwrap(), 1_000.0, 0.005));
    }

    #[test]
    fn quantile_clamps_its_argument() {
        let mut histogram = Histogram::new();
        histogram.record(10);
        histogram.record(1_000);
        assert_eq!(histogram.quantile(-1.0), histogram.quantile(0.0));
        assert_eq!(histogram.quantile(2.0), histogram.quantile(1.0));
    }
}
