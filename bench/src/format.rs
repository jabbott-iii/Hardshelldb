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

//! Numbers as a person reads them in a report: three significant digits and a unit that suits
//! the size, such as `2.10 ms` or `1.52 GB/s`. Baseline files keep the exact numbers instead.

/// `value` of the metric `metric`, with a unit chosen by the metric's name: a time for a name
/// that ends in `_ns`, a rate for one that ends in `_per_s`, a size for `bytes`, and a bare
/// number otherwise.
///
/// # Examples
///
/// ```
/// use hardshell_bench::format::value;
///
/// assert_eq!(value("median_ns", 2_104_000.0), "2.10 ms");
/// assert_eq!(value("bytes_per_s", 1.523e9), "1.52 GB/s");
/// assert_eq!(value("values_per_s", 412e6), "412 M values/s");
/// ```
pub fn value(metric: &str, value: f64) -> String {
    if metric.ends_with("_ns") {
        time(value)
    } else if let Some(unit) = metric.strip_suffix("_per_s") {
        let (scaled, prefix) = si(value);
        match unit {
            "bytes" => format!("{} {prefix}B/s", digits(scaled)),
            _ if prefix.is_empty() => format!("{} {unit}/s", digits(scaled)),
            _ => format!("{} {prefix} {unit}/s", digits(scaled)),
        }
    } else if metric == "bytes" {
        let (scaled, prefix) = si(value);
        format!("{} {prefix}B", digits(scaled))
    } else {
        digits(value)
    }
}

/// A change as a signed percentage with one decimal place: `+1.3%` or `-12.0%`.
pub fn change(fraction: f64) -> String {
    format!("{:+.1}%", fraction * 100.0)
}

/// A time in nanoseconds, in ns, µs, ms, or s.
fn time(nanos: f64) -> String {
    if nanos < 1e3 {
        format!("{} ns", digits(nanos))
    } else if nanos < 1e6 {
        format!("{} µs", digits(nanos / 1e3))
    } else if nanos < 1e9 {
        format!("{} ms", digits(nanos / 1e6))
    } else {
        format!("{} s", digits(nanos / 1e9))
    }
}

/// `value` scaled by a power of 1,000, with the metric prefix that names it.
fn si(value: f64) -> (f64, &'static str) {
    if value >= 1e12 {
        (value / 1e12, "T")
    } else if value >= 1e9 {
        (value / 1e9, "G")
    } else if value >= 1e6 {
        (value / 1e6, "M")
    } else if value >= 1e3 {
        (value / 1e3, "k")
    } else {
        (value, "")
    }
}

/// `value` with three significant digits, or as a whole number from 100 up.
fn digits(value: f64) -> String {
    if value.abs() >= 100.0 {
        format!("{value:.0}")
    } else if value.abs() >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::{change, value};

    #[test]
    fn times_pick_their_unit() {
        assert_eq!(value("median_ns", 21.4), "21.4 ns");
        assert_eq!(value("p99_ns", 999.0), "999 ns");
        assert_eq!(value("median_ns", 4_500.0), "4.50 µs");
        assert_eq!(value("median_ns", 2_104_000.0), "2.10 ms");
        assert_eq!(value("median_ns", 3e9), "3.00 s");
        assert_eq!(value("median_ns", 0.0), "0.00 ns");
    }

    #[test]
    fn rates_pick_their_prefix() {
        assert_eq!(value("bytes_per_s", 512.0), "512 B/s");
        assert_eq!(value("bytes_per_s", 1.523e9), "1.52 GB/s");
        assert_eq!(value("bytes_per_s", 2.5e12), "2.50 TB/s");
        assert_eq!(value("values_per_s", 412e6), "412 M values/s");
        assert_eq!(value("values_per_s", 12.0), "12.0 values/s");
        assert_eq!(value("rows_per_s", 5_000_000.0), "5.00 M rows/s");
        assert_eq!(value("lookups_per_s", 45_600.0), "45.6 k lookups/s");
    }

    #[test]
    fn sizes_and_bare_numbers() {
        assert_eq!(value("bytes", 3e6), "3.00 MB");
        assert_eq!(value("ratio", 1.5), "1.50");
    }

    #[test]
    fn change_has_a_sign() {
        assert_eq!(change(0.013), "+1.3%");
        assert_eq!(change(-0.12), "-12.0%");
        assert_eq!(change(0.0), "+0.0%");
    }
}
