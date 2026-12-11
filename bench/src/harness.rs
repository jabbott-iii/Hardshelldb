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

//! The harness: what a benchmark is ([`Bench`] and its [`Workload`]), and how it is measured
//! ([`measure`]).
//!
//! A measurement warms the workload up, then measures it in five repetitions and reports the
//! median of the repetitions, with their median absolute deviation as the noise estimate. When
//! the noise is more than 5% of the median, it measures again, up to three more times, and marks
//! the result noisy if the noise stays. `docs/subsystems/bench.md` explains why.

use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hardshell_core::crc32c;
use hardshell_core::rng::Pcg32;

use crate::error::BenchError;
use crate::stats::{self, Histogram, as_f64};

/// The seed of every workload's random numbers. It is fixed, so every run on every machine
/// measures the same work.
pub const SEED: u64 = 0;

/// One benchmark: its name, how it is measured, and the setup that builds its workload. The
/// setup's time isn't measured.
pub struct Bench {
    /// The name, such as `crc32c/4k`: an area, a slash, and what is measured.
    pub name: &'static str,
    /// How the harness measures the workload.
    pub mode: Mode,
    /// Builds the workload, such as the data it reads or the file it writes.
    pub setup: fn(&Context) -> Result<Box<dyn Workload>, BenchError>,
}

/// How a benchmark is measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Times each operation, and reports the median and the 99th percentile (p99) of the
    /// operation's time, in nanoseconds.
    Latency,
    /// Runs operations for the length of a repetition, and reports how many of the unit each
    /// operation processes go by in a second.
    Throughput(Unit),
}

/// What a throughput benchmark counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Bytes processed.
    Bytes,
    /// Values encoded, decoded, or added.
    Values,
}

impl Unit {
    /// The metric's name in reports and baselines, such as `bytes_per_s`.
    pub fn metric(self) -> &'static str {
        match self {
            Unit::Bytes => "bytes_per_s",
            Unit::Values => "values_per_s",
        }
    }
}

/// The work a benchmark measures.
pub trait Workload {
    /// Runs one operation, and returns how much it did: the bytes or values a throughput
    /// benchmark counts, or 1 for a latency benchmark.
    ///
    /// # Errors
    ///
    /// A [`BenchError`] when the operation fails, such as a write to a full disk.
    fn run_once(&mut self) -> Result<u64, BenchError>;
}

/// What a benchmark's setup gets: where it may write files, and its random numbers.
#[derive(Clone, Debug)]
pub struct Context {
    data_dir: PathBuf,
}

impl Context {
    /// A context whose benchmarks write their files in `data_dir`, which must exist.
    pub fn new(data_dir: impl Into<PathBuf>) -> Context {
        Context {
            data_dir: data_dir.into(),
        }
    }

    /// The folder where benchmarks may create files.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// The random numbers for the benchmark `bench`: [`SEED`], with a stream chosen by the
    /// CRC-32C of the name, so each benchmark's numbers are its own and adding a benchmark
    /// changes no other.
    pub fn rng(&self, bench: &str) -> Pcg32 {
        Pcg32::new(SEED, u64::from(crc32c(bench.as_bytes())))
    }
}

/// How long and how often the harness measures.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// How long the workload runs before measuring starts, so caches and the CPU's clock speed
    /// settle.
    pub warm_up: Duration,
    /// How long one repetition runs.
    pub repetition: Duration,
    /// How many repetitions make one measurement.
    pub repetitions: usize,
    /// How many times a noisy measurement is taken again.
    pub reruns: usize,
    /// The noise, as a fraction of the median, above which a measurement is noisy.
    pub noise_limit: f64,
}

impl Default for Settings {
    /// The settings in `docs/subsystems/bench.md`: 1 s of warm-up, five repetitions of 3 s,
    /// and up to three reruns while the noise is above 5%.
    fn default() -> Settings {
        Settings {
            warm_up: Duration::from_secs(1),
            repetition: Duration::from_secs(3),
            repetitions: 5,
            reruns: 3,
            noise_limit: 0.05,
        }
    }
}

/// A value measured over several repetitions: their median, and their median absolute
/// deviation (MAD) as the estimate of its noise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// The median of the repetitions.
    pub value: f64,
    /// The median absolute deviation of the repetitions.
    pub mad: f64,
}

impl Estimate {
    /// The estimate from the repetitions' `values`, or `None` when there are none.
    pub fn of(values: &[f64]) -> Option<Estimate> {
        Some(Estimate {
            value: stats::median(values)?,
            mad: stats::mad(values)?,
        })
    }

    /// The noise as a fraction of the value. A value of 0 has no noise if its MAD is 0 too,
    /// and infinite noise otherwise.
    pub fn relative_noise(&self) -> f64 {
        if self.value > 0.0 {
            self.mad / self.value
        } else if self.mad == 0.0 {
            0.0
        } else {
            f64::INFINITY
        }
    }
}

/// Which way a metric gets better.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Better {
    /// Smaller is better, as for a time.
    Lower,
    /// Larger is better, as for a rate.
    Higher,
}

/// One measured quantity of a benchmark, such as its median time.
#[derive(Clone, Debug, PartialEq)]
pub struct Metric {
    /// The metric's name, such as `median_ns`, `p99_ns`, or `bytes_per_s`.
    pub name: &'static str,
    /// Its value and noise.
    pub estimate: Estimate,
    /// Which way it gets better.
    pub better: Better,
}

/// The result of measuring one benchmark.
#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    /// The benchmark's name.
    pub bench: &'static str,
    /// What was measured. The first metric is the main one, whose noise decides whether the
    /// measurement is noisy: the median time, or the rate.
    pub metrics: Vec<Metric>,
    /// Whether the noise stayed above the limit after every rerun.
    pub noisy: bool,
}

/// Builds `bench`'s workload, warms it up, and measures it as `settings` say.
///
/// # Errors
///
/// The error from the setup or from any operation.
pub fn measure(
    bench: &Bench,
    context: &Context,
    settings: &Settings,
) -> Result<Measurement, BenchError> {
    let mut workload = (bench.setup)(context)?;
    let workload = workload.as_mut();
    warm_up(workload, settings.warm_up)?;
    let (metrics, noisy) = settle(settings, || attempt(bench.mode, workload, settings))?;
    Ok(Measurement {
        bench: bench.name,
        metrics,
        noisy,
    })
}

/// Builds `bench`'s workload and runs one operation, to check that it still works without
/// timing it. CI runs this on every target, where timing is too unsteady to compare.
///
/// # Errors
///
/// The error from the setup or from the operation.
pub fn smoke(bench: &Bench, context: &Context) -> Result<(), BenchError> {
    let mut workload = (bench.setup)(context)?;
    black_box(workload.run_once()?);
    Ok(())
}

/// The median time between two consecutive readings of the clock, in nanoseconds. Every timed
/// operation includes about this much of the timer's own cost.
pub fn timer_overhead() -> f64 {
    let mut histogram = Histogram::new();
    for _ in 0..100_000 {
        let before = Instant::now();
        let after = Instant::now();
        histogram.record(nanos(after.duration_since(before)));
    }
    histogram.quantile(0.5).unwrap_or(0.0)
}

/// Runs `attempt` once, then again while its main metric's noise is over the limit, up to
/// `settings.reruns` more times. Returns the last attempt's metrics, and whether they are still
/// noisy.
///
/// # Errors
///
/// The first error from `attempt`.
pub fn settle(
    settings: &Settings,
    mut attempt: impl FnMut() -> Result<Vec<Metric>, BenchError>,
) -> Result<(Vec<Metric>, bool), BenchError> {
    let too_noisy = |metrics: &[Metric]| {
        metrics
            .first()
            .is_some_and(|main| main.estimate.relative_noise() > settings.noise_limit)
    };
    let mut metrics = attempt()?;
    for _ in 0..settings.reruns {
        if !too_noisy(&metrics) {
            return Ok((metrics, false));
        }
        metrics = attempt()?;
    }
    let noisy = too_noisy(&metrics);
    Ok((metrics, noisy))
}

/// Runs the workload until `time` has passed, at least once.
fn warm_up(workload: &mut dyn Workload, time: Duration) -> Result<(), BenchError> {
    let start = Instant::now();
    loop {
        black_box(workload.run_once()?);
        if start.elapsed() >= time {
            return Ok(());
        }
    }
}

/// One measurement: `settings.repetitions` repetitions, summarized as metrics.
fn attempt(
    mode: Mode,
    workload: &mut dyn Workload,
    settings: &Settings,
) -> Result<Vec<Metric>, BenchError> {
    let repetitions = settings.repetitions.max(1);
    match mode {
        Mode::Latency => {
            let mut medians = Vec::with_capacity(repetitions);
            let mut p99s = Vec::with_capacity(repetitions);
            for _ in 0..repetitions {
                let histogram = latency_repetition(workload, settings.repetition)?;
                // A repetition runs at least one operation, so its histogram isn't empty.
                medians.push(histogram.quantile(0.5).unwrap_or(0.0));
                p99s.push(histogram.quantile(0.99).unwrap_or(0.0));
            }
            Ok(vec![
                metric("median_ns", &medians, Better::Lower),
                metric("p99_ns", &p99s, Better::Lower),
            ])
        }
        Mode::Throughput(unit) => {
            let mut rates = Vec::with_capacity(repetitions);
            for _ in 0..repetitions {
                rates.push(throughput_repetition(workload, settings.repetition)?);
            }
            Ok(vec![metric(unit.metric(), &rates, Better::Higher)])
        }
    }
}

/// The metric `name` from the repetitions' `values`, which aren't empty.
fn metric(name: &'static str, values: &[f64], better: Better) -> Metric {
    let estimate = Estimate::of(values).unwrap_or(Estimate {
        value: 0.0,
        mad: 0.0,
    });
    Metric {
        name,
        estimate,
        better,
    }
}

/// Times each operation for `time`, at least once.
fn latency_repetition(
    workload: &mut dyn Workload,
    time: Duration,
) -> Result<Histogram, BenchError> {
    let mut histogram = Histogram::new();
    let start = Instant::now();
    loop {
        let before = Instant::now();
        black_box(workload.run_once()?);
        let after = Instant::now();
        histogram.record(nanos(after.duration_since(before)));
        if after.duration_since(start) >= time {
            return Ok(histogram);
        }
    }
}

/// Runs operations for `time`, at least once, and returns the work they did per second.
fn throughput_repetition(workload: &mut dyn Workload, time: Duration) -> Result<f64, BenchError> {
    let start = Instant::now();
    let mut work: u64 = 0;
    loop {
        work = work.saturating_add(black_box(workload.run_once()?));
        let elapsed = start.elapsed();
        if elapsed >= time {
            let secs = elapsed.as_secs_f64();
            return Ok(if secs > 0.0 { as_f64(work) / secs } else { 0.0 });
        }
    }
}

/// A duration in whole nanoseconds, saturating at about 584 years.
fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use super::{
        Bench, Better, Context, Estimate, Metric, Mode, Settings, Unit, Workload, measure, settle,
        smoke, timer_overhead,
    };
    use crate::error::BenchError;

    /// A workload that counts its operations and fails on the operation numbered `fail_at`.
    struct Counter {
        runs: u64,
        fail_at: Option<u64>,
    }

    impl Workload for Counter {
        fn run_once(&mut self) -> Result<u64, BenchError> {
            self.runs += 1;
            if Some(self.runs) == self.fail_at {
                return Err(BenchError::UnknownMachine);
            }
            // Enough work that one operation takes a measurable time.
            let mut sum = 0_u64;
            for value in 0..1_000_u64 {
                sum = sum.wrapping_add(std::hint::black_box(value));
            }
            std::hint::black_box(sum);
            Ok(8)
        }
    }

    fn counter(_: &Context) -> Result<Box<dyn Workload>, BenchError> {
        Ok(Box::new(Counter {
            runs: 0,
            fail_at: None,
        }))
    }

    fn fails_third(_: &Context) -> Result<Box<dyn Workload>, BenchError> {
        Ok(Box::new(Counter {
            runs: 0,
            fail_at: Some(3),
        }))
    }

    fn fails_setup(_: &Context) -> Result<Box<dyn Workload>, BenchError> {
        Err(BenchError::UnknownMachine)
    }

    fn quick() -> Settings {
        Settings {
            warm_up: Duration::from_millis(1),
            repetition: Duration::from_millis(2),
            repetitions: 3,
            reruns: 0,
            noise_limit: 0.05,
        }
    }

    fn context() -> Context {
        Context::new(std::env::temp_dir())
    }

    #[test]
    fn default_settings_match_the_spec() {
        assert_eq!(
            Settings::default(),
            Settings {
                warm_up: Duration::from_secs(1),
                repetition: Duration::from_secs(3),
                repetitions: 5,
                reruns: 3,
                noise_limit: 0.05,
            }
        );
    }

    #[test]
    fn latency_reports_the_median_and_p99_in_nanoseconds() {
        let bench = Bench {
            name: "test/latency",
            mode: Mode::Latency,
            setup: counter,
        };
        let measurement = measure(&bench, &context(), &quick()).unwrap();
        assert_eq!(measurement.bench, "test/latency");
        let names: Vec<(&str, Better)> = measurement
            .metrics
            .iter()
            .map(|metric| (metric.name, metric.better))
            .collect();
        assert_eq!(
            names,
            [("median_ns", Better::Lower), ("p99_ns", Better::Lower)]
        );
        let median = measurement.metrics[0].estimate.value;
        let p99 = measurement.metrics[1].estimate.value;
        assert!(median > 0.0 && p99 >= median, "{median} {p99}");
    }

    #[test]
    fn throughput_reports_the_unit_per_second() {
        let bench = Bench {
            name: "test/throughput",
            mode: Mode::Throughput(Unit::Bytes),
            setup: counter,
        };
        let measurement = measure(&bench, &context(), &quick()).unwrap();
        assert_eq!(measurement.metrics.len(), 1);
        let rate = &measurement.metrics[0];
        assert_eq!((rate.name, rate.better), ("bytes_per_s", Better::Higher));
        assert!(rate.estimate.value > 0.0, "{rate:?}");
    }

    #[test]
    fn unit_names_its_metric() {
        assert_eq!(Unit::Bytes.metric(), "bytes_per_s");
        assert_eq!(Unit::Values.metric(), "values_per_s");
    }

    #[test]
    fn measure_returns_the_workloads_error() {
        let bench = Bench {
            name: "test/fails",
            mode: Mode::Latency,
            setup: fails_third,
        };
        assert!(matches!(
            measure(&bench, &context(), &quick()),
            Err(BenchError::UnknownMachine)
        ));
    }

    #[test]
    fn measure_returns_the_setups_error() {
        let bench = Bench {
            name: "test/no-setup",
            mode: Mode::Latency,
            setup: fails_setup,
        };
        assert!(matches!(
            measure(&bench, &context(), &quick()),
            Err(BenchError::UnknownMachine)
        ));
        assert!(matches!(
            smoke(&bench, &context()),
            Err(BenchError::UnknownMachine)
        ));
    }

    #[test]
    fn smoke_runs_one_operation() {
        let bench = Bench {
            name: "test/smoke",
            mode: Mode::Throughput(Unit::Values),
            setup: fails_third,
        };
        // The workload fails on its third operation, so one operation passes.
        smoke(&bench, &context()).unwrap();
    }

    fn rate(value: f64, mad: f64) -> Vec<Metric> {
        vec![Metric {
            name: "values_per_s",
            estimate: Estimate { value, mad },
            better: Better::Higher,
        }]
    }

    fn settings_with_reruns(reruns: usize) -> Settings {
        Settings { reruns, ..quick() }
    }

    #[test]
    fn a_quiet_measurement_is_taken_once() {
        let attempts = Cell::new(0);
        let (metrics, noisy) = settle(&settings_with_reruns(3), || {
            attempts.set(attempts.get() + 1);
            Ok(rate(100.0, 5.0))
        })
        .unwrap();
        assert_eq!((attempts.get(), noisy), (1, false));
        assert_eq!(metrics, rate(100.0, 5.0));
    }

    #[test]
    fn a_noisy_measurement_is_taken_again_until_quiet() {
        let attempts = Cell::new(0);
        let (metrics, noisy) = settle(&settings_with_reruns(3), || {
            attempts.set(attempts.get() + 1);
            Ok(if attempts.get() < 3 {
                rate(100.0, 5.1)
            } else {
                rate(100.0, 1.0)
            })
        })
        .unwrap();
        assert_eq!((attempts.get(), noisy), (3, false));
        assert_eq!(metrics, rate(100.0, 1.0));
    }

    #[test]
    fn a_measurement_noisy_after_every_rerun_is_marked() {
        let attempts = Cell::new(0);
        let (metrics, noisy) = settle(&settings_with_reruns(3), || {
            attempts.set(attempts.get() + 1);
            Ok(rate(100.0, f64::from(attempts.get()) * 10.0))
        })
        .unwrap();
        assert_eq!((attempts.get(), noisy), (4, true));
        assert_eq!(metrics, rate(100.0, 40.0));
    }

    #[test]
    fn settle_returns_an_attempts_error() {
        let result = settle(&settings_with_reruns(3), || Err(BenchError::UnknownMachine));
        assert!(matches!(result, Err(BenchError::UnknownMachine)));
    }

    #[test]
    fn relative_noise_handles_zero() {
        let noise = |value, mad| Estimate { value, mad }.relative_noise();
        assert_eq!(noise(200.0, 10.0), 0.05);
        assert_eq!(noise(0.0, 0.0), 0.0);
        assert_eq!(noise(0.0, 1.0), f64::INFINITY);
    }

    #[test]
    fn estimate_of_repetitions() {
        assert_eq!(
            Estimate::of(&[10.0, 12.0, 11.0, 30.0, 9.0]),
            Some(Estimate {
                value: 11.0,
                mad: 1.0
            })
        );
        assert_eq!(Estimate::of(&[]), None);
    }

    #[test]
    fn each_bench_has_its_own_stream() {
        let context = context();
        assert_eq!(
            context.rng("crc32c/4k").next_u64(),
            context.rng("crc32c/4k").next_u64()
        );
        assert_ne!(
            context.rng("crc32c/4k").next_u64(),
            context.rng("varint/decode").next_u64()
        );
    }

    #[test]
    fn timer_overhead_is_measured() {
        let overhead = timer_overhead();
        // A clock reading takes nanoseconds, never a millisecond.
        assert!((0.0..1_000_000.0).contains(&overhead), "{overhead}");
    }
}
