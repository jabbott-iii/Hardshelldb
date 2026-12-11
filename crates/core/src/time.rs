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

//! UTC dates from the system clock: [`UtcDateTime`].
//!
//! Tools record when something happened, such as the day a benchmark baseline was saved. This
//! module wraps `nadir-core`'s calendar time, so the rest of the workspace never names a
//! `nadir-core` type. It isn't SQL's date and time types, which live in `hardshell-types`.

/// A UTC date and time in the Gregorian calendar, extended back before 1582 (the proleptic
/// Gregorian calendar), to the millisecond.
///
/// There are no time zones and no leap seconds: as in Unix time, every day has exactly 86,400
/// seconds. Values compare in chronological order.
///
/// # Examples
///
/// ```
/// use hardshell_core::time::UtcDateTime;
///
/// assert_eq!(UtcDateTime::from_unix_seconds(0).date(), "1970-01-01");
/// assert!(UtcDateTime::now() > UtcDateTime::from_unix_seconds(0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UtcDateTime(nadir_core::civil::DateTime);

impl UtcDateTime {
    /// Returns the current date and time, read from the system clock.
    pub fn now() -> UtcDateTime {
        UtcDateTime(nadir_core::civil::DateTime::now())
    }

    /// Returns the date and time `seconds` after 1970-01-01T00:00:00Z (Unix time). Negative
    /// values are before 1970.
    pub fn from_unix_seconds(seconds: i64) -> UtcDateTime {
        UtcDateTime(nadir_core::civil::DateTime::from_unix_seconds(seconds))
    }

    /// Returns the date in ISO 8601 form, such as `2026-12-10`, with the year in at least four
    /// digits.
    pub fn date(self) -> String {
        let nadir_core::civil::DateTime {
            year, month, day, ..
        } = self.0;
        format!("{year:04}-{month:02}-{day:02}")
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::UtcDateTime;

    #[test]
    fn date_counts_from_the_unix_epoch() {
        assert_eq!(UtcDateTime::from_unix_seconds(0).date(), "1970-01-01");
        assert_eq!(UtcDateTime::from_unix_seconds(86_399).date(), "1970-01-01");
        assert_eq!(UtcDateTime::from_unix_seconds(86_400).date(), "1970-01-02");
    }

    #[test]
    fn date_goes_back_before_1970() {
        assert_eq!(UtcDateTime::from_unix_seconds(-1).date(), "1969-12-31");
    }

    #[test]
    fn date_handles_a_leap_day() {
        // 2024-02-29T00:00:00Z, computed with Python's `datetime`.
        assert_eq!(
            UtcDateTime::from_unix_seconds(1_709_164_800).date(),
            "2024-02-29"
        );
        assert_eq!(
            UtcDateTime::from_unix_seconds(1_709_164_800 - 1).date(),
            "2024-02-28"
        );
    }

    #[test]
    fn date_pads_each_field() {
        // 2026-12-10T00:00:00Z, computed with Python's `datetime`.
        assert_eq!(
            UtcDateTime::from_unix_seconds(1_796_860_800).date(),
            "2026-12-10"
        );
        assert_eq!(
            UtcDateTime::from_unix_seconds(-62_135_596_800).date(),
            "0001-01-01"
        );
    }

    #[test]
    fn values_compare_in_time_order() {
        let earlier = UtcDateTime::from_unix_seconds(100);
        let later = UtcDateTime::from_unix_seconds(101);
        assert!(earlier < later);
        assert_eq!(earlier, UtcDateTime::from_unix_seconds(100));
    }

    #[test]
    fn now_reads_the_system_clock() {
        let seconds = |time: SystemTime| {
            i64::try_from(time.duration_since(UNIX_EPOCH).unwrap().as_secs()).unwrap()
        };
        let before = UtcDateTime::from_unix_seconds(seconds(SystemTime::now()));
        let now = UtcDateTime::now();
        let after = UtcDateTime::from_unix_seconds(seconds(SystemTime::now()) + 1);
        assert!(before <= now && now < after, "{before:?} {now:?} {after:?}");
    }
}
