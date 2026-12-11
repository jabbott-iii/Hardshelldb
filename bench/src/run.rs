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

//! A whole run, as `cargo xtask bench` starts it: [`run`] reads the command line, measures the
//! benchmarks, compares them with this machine's baseline, checks the budgets on the reference
//! machine, and prints the report.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use hardshell_core::args::Args;
use hardshell_core::time::UtcDateTime;

use crate::baseline::{self, Baseline, Comparison, Verdict};
use crate::benches::BENCHES;
use crate::budgets::{self, BUDGETS, Outcome, Report};
use crate::error::BenchError;
use crate::format;
use crate::harness::{self, Bench, Context, Measurement, Settings};
use crate::machine::{Machine, REFERENCE_ID};

/// The usage message of the runner, which `cargo xtask bench` starts.
pub const USAGE: &str = "\
usage: cargo xtask bench [options] [filter]

Runs the benchmarks whose names contain the filter, or every benchmark, compares
each result with this machine's baseline in bench/baseline/, and checks the
budgets on the reference machine.

options:
  --save-baseline   save the results as this machine's baseline; with a filter,
                    only the matching benchmarks' lines change
  --smoke           run each benchmark's operation once, without timing it
  --machine         describe this machine and stop
  --data-dir <dir>  where benchmarks write their files (default target/bench-data)
";

/// Where a run reads and writes, how it measures, and how it learns about the machine.
pub struct Config {
    /// The workspace root, which the report names paths relative to.
    pub root: PathBuf,
    /// The folder of baseline files, one per machine.
    pub baseline_dir: PathBuf,
    /// The data folder when `--data-dir` isn't given.
    pub data_dir: PathBuf,
    /// How long and how often each benchmark is measured.
    pub settings: Settings,
    /// Describes the machine, given the data folder.
    pub detect: fn(&Path) -> Machine,
    /// When and from what a baseline is saved, for its header: `<date> at <commit>`.
    pub stamp: fn() -> String,
}

impl Config {
    /// The configuration of a real run in this workspace: baselines in `bench/baseline/`, data
    /// in `target/bench-data/`, the settings in `docs/subsystems/bench.md`, the machine this
    /// process runs on, and today's date with the commit that `git describe` names.
    pub fn workspace() -> Config {
        let bench = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = bench.parent().unwrap_or(bench).to_path_buf();
        Config {
            baseline_dir: bench.join("baseline"),
            data_dir: root.join("target").join("bench-data"),
            root,
            settings: Settings::default(),
            detect: Machine::detect,
            stamp: workspace_stamp,
        }
    }
}

/// Today's UTC date and the commit that `git describe --always --dirty` names in the workspace,
/// such as `2026-12-10 at d52eb75-dirty`, where `-dirty` says the working tree had changes.
/// Without Git, the commit is `an unknown commit`.
fn workspace_stamp() -> String {
    let date = UtcDateTime::now().date();
    let commit = Command::new("git")
        .args(["describe", "--always", "--dirty", "--abbrev=12"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|commit| commit.trim().to_owned())
        .filter(|commit| !commit.is_empty())
        .unwrap_or_else(|| "an unknown commit".to_owned());
    format!("{date} at {commit}")
}

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    Help,
    Machine,
    Smoke,
    Compare,
    SaveBaseline,
}

/// The command line, read.
#[derive(Debug, PartialEq, Eq)]
struct Options {
    action: Action,
    filter: Option<String>,
    data_dir: Option<PathBuf>,
}

impl Options {
    fn parse(mut args: Args) -> Result<Options, BenchError> {
        // Cargo passes `--bench` to every benchmark target it runs; it means nothing here.
        let _ = args.flag("--bench");
        let help = args.flag("--help") || args.flag("-h");
        let flags = [
            ("--machine", args.flag("--machine")),
            ("--smoke", args.flag("--smoke")),
            ("--save-baseline", args.flag("--save-baseline")),
        ];
        let data_dir = args.value("--data-dir")?.map(PathBuf::from);
        let mut positional = args.finish()?.into_iter();
        let filter = positional.next();
        if let Some(argument) = positional.next() {
            return Err(BenchError::ExtraArgument { argument });
        }
        let given: Vec<&'static str> = flags
            .iter()
            .filter(|&&(_, given)| given)
            .map(|&(name, _)| name)
            .collect();
        if let [first, second, ..] = given.as_slice() {
            return Err(BenchError::Conflict { first, second });
        }
        let action = match given.first() {
            _ if help => Action::Help,
            Some(&"--machine") => {
                if filter.is_some() {
                    return Err(BenchError::FilterNotAllowed {
                        option: "--machine",
                    });
                }
                Action::Machine
            }
            Some(&"--smoke") => Action::Smoke,
            Some(_) => Action::SaveBaseline,
            None => Action::Compare,
        };
        Ok(Options {
            action,
            filter,
            data_dir,
        })
    }
}

/// Runs the command line `args` with `config`, writing the report to `out`. Returns whether the
/// run passed: no benchmark slower than its baseline, and no budget missed on the reference
/// machine.
///
/// # Errors
///
/// A [`BenchError`] when the command line is wrong, a file can't be read or written, the
/// baseline doesn't parse, a benchmark fails, or `--save-baseline` runs on a machine without
/// an ID.
pub fn run(args: Args, config: &Config, out: &mut dyn Write) -> Result<bool, BenchError> {
    let options = Options::parse(args)?;
    if options.action == Action::Help {
        emit(out, USAGE)?;
        return Ok(true);
    }
    let data_dir = options
        .data_dir
        .clone()
        .unwrap_or_else(|| config.data_dir.clone());
    fs::create_dir_all(&data_dir).map_err(|error| {
        BenchError::io(format!("failed to create `{}`", data_dir.display()), error)
    })?;
    let machine = (config.detect)(&data_dir);
    if options.action == Action::Machine {
        emit(out, &machine.describe(&data_dir))?;
        return Ok(true);
    }
    let benches = select(options.filter.as_deref())?;
    let context = Context::new(&data_dir);
    if options.action == Action::Smoke {
        for bench in &benches {
            harness::smoke(bench, &context)?;
            emit(out, &format!("{}: ok\n", bench.name))?;
        }
        emit(
            out,
            &format!("bench: {} benchmarks ran once each\n", benches.len()),
        )?;
        return Ok(true);
    }
    let saving = options.action == Action::SaveBaseline;
    let id = machine.id();
    if saving && id.is_none() {
        return Err(BenchError::UnknownMachine);
    }
    let path = id
        .as_ref()
        .map(|id| config.baseline_dir.join(format!("{id}.txt")));
    let baseline = match &path {
        Some(path) if path.exists() => Some(load(path, &config.root)?),
        _ => None,
    };
    emit(
        out,
        &preamble(&machine, baseline.as_ref(), path.as_deref(), config),
    )?;
    let mut problems = Vec::new();
    let mut measurements = Vec::new();
    for bench in &benches {
        let measurement = harness::measure(bench, &context, &config.settings)?;
        for metric in &measurement.metrics {
            let stored = baseline
                .as_ref()
                .and_then(|baseline| baseline.get(bench.name, metric.name));
            let comparison = baseline::compare(metric, stored, measurement.noisy);
            emit(out, &row(bench.name, metric, stored, comparison))?;
            if comparison.verdict == Verdict::Slower && !saving {
                problems.push(slower(bench.name, metric, stored, comparison));
            }
        }
        measurements.push(measurement);
    }
    if let (true, Some(path)) = (saving, &path) {
        let saved = save(baseline, &measurements, &machine, path, config)?;
        emit(
            out,
            &format!(
                "bench: saved {saved} results to {}\n",
                shown(path, &config.root)
            ),
        )?;
    }
    let budget_report = budgets::check(&machine, &measurements);
    emit(out, &budget_lines(&budget_report))?;
    problems.extend(budget_problems(&budget_report));
    for problem in &problems {
        emit(out, &format!("{problem}\n"))?;
    }
    emit(out, &summary(problems.len()))?;
    Ok(problems.is_empty())
}

/// The benchmarks whose names contain `filter`, or every benchmark without one.
fn select(filter: Option<&str>) -> Result<Vec<&'static Bench>, BenchError> {
    let benches: Vec<&'static Bench> = BENCHES
        .iter()
        .filter(|bench| filter.is_none_or(|filter| bench.name.contains(filter)))
        .collect();
    match filter {
        Some(filter) if benches.is_empty() => Err(BenchError::NoMatch {
            filter: filter.to_owned(),
        }),
        _ => Ok(benches),
    }
}

/// Reads the baseline file at `path`.
fn load(path: &Path, root: &Path) -> Result<Baseline, BenchError> {
    let shown = shown(path, root);
    let text = fs::read_to_string(path)
        .map_err(|error| BenchError::io(format!("failed to read `{shown}`"), error))?;
    Baseline::parse(&text, &shown)
}

/// Stores `measurements` in `baseline`, or in a new one, and writes it to `path`. Returns how
/// many results the run saved.
fn save(
    baseline: Option<Baseline>,
    measurements: &[Measurement],
    machine: &Machine,
    path: &Path,
    config: &Config,
) -> Result<usize, BenchError> {
    let recorded = format!("{}; recorded {}", machine.summary(), (config.stamp)());
    let mut baseline = baseline.unwrap_or_default();
    baseline.set_recorded(recorded);
    let mut saved = 0;
    for measurement in measurements {
        for metric in &measurement.metrics {
            baseline.insert(measurement.bench, metric.name, metric.estimate);
            saved += 1;
        }
    }
    let shown = shown(path, &config.root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)
            .map_err(|error| BenchError::io(format!("failed to create `{shown}`"), error))?;
    }
    fs::write(path, baseline.to_text())
        .map_err(|error| BenchError::io(format!("failed to write `{shown}`"), error))?;
    Ok(saved)
}

/// The lines before the results: the machine, the baseline, the timer's cost, and the header
/// of the results' table.
fn preamble(
    machine: &Machine,
    baseline: Option<&Baseline>,
    path: Option<&Path>,
    config: &Config,
) -> String {
    let mut text = match machine.id() {
        Some(id) if machine.is_reference() => {
            format!("bench: machine {id}, the reference machine, so the budgets are checked\n")
        }
        Some(id) => format!(
            "bench: machine {id}, not the reference machine, so the budgets aren't checked\n"
        ),
        None => "bench: this machine has no ID, because its CPU model, core count, or RAM is \
                 unknown, so it has no baseline and the budgets aren't checked\n"
            .to_owned(),
    };
    match (baseline, path) {
        (Some(baseline), Some(path)) => text.push_str(&format!(
            "bench: baseline {}: {}\n",
            shown(path, &config.root),
            baseline
                .recorded()
                .unwrap_or("no record of when it was saved")
        )),
        (None, Some(path)) => text.push_str(&format!(
            "bench: no baseline at {} yet; `cargo xtask bench --save-baseline` saves one\n",
            shown(path, &config.root)
        )),
        (_, None) => {}
    }
    text.push_str(&format!(
        "bench: timer overhead {} per reading\n",
        format::value("median_ns", harness::timer_overhead())
    ));
    text.push_str(&format!(
        "{:<24}{:<15}{:<17}{:<8}{:<17}{:<9}verdict\n",
        "benchmark", "metric", "result", "noise", "baseline", "change"
    ));
    text
}

/// One line of the results' table.
fn row(
    bench: &str,
    metric: &harness::Metric,
    stored: Option<harness::Estimate>,
    comparison: Comparison,
) -> String {
    let noise = format!("±{:.1}%", metric.estimate.relative_noise() * 100.0);
    let base = stored.map_or_else(
        || "-".to_owned(),
        |base| format::value(metric.name, base.value),
    );
    let change = comparison
        .change
        .map_or_else(|| "-".to_owned(), format::change);
    let verdict = match comparison.verdict {
        Verdict::Ok => "ok",
        Verdict::Slower => "slower",
        Verdict::New => "new",
        Verdict::Noisy => "noisy",
    };
    format!(
        "{bench:<24}{:<15}{:<17}{noise:<8}{base:<17}{change:<9}{verdict}\n",
        metric.name,
        format::value(metric.name, metric.estimate.value),
    )
}

/// The problem line for a result slower than its baseline.
fn slower(
    bench: &str,
    metric: &harness::Metric,
    stored: Option<harness::Estimate>,
    comparison: Comparison,
) -> String {
    let base = stored.map_or(0.0, |base| base.value);
    format!(
        "{bench} {}: {} against the baseline ({} to {}), more than {:.0}% worse and more than \
         {:.0} times the noise",
        metric.name,
        comparison
            .change
            .map_or_else(|| "-".to_owned(), format::change),
        format::value(metric.name, base),
        format::value(metric.name, metric.estimate.value),
        baseline::THRESHOLD * 100.0,
        baseline::NOISE_FACTOR,
    )
}

/// The lines that report the budgets.
fn budget_lines(report: &Report) -> String {
    let Report::Checked(outcomes) = report else {
        return format!(
            "budgets: not checked, because this isn't the reference machine ({REFERENCE_ID})\n"
        );
    };
    let count = |wanted: fn(&Outcome) -> bool| {
        outcomes
            .iter()
            .filter(|(_, outcome)| wanted(outcome))
            .count()
    };
    let met = count(|outcome| *outcome == Outcome::Met);
    let missed = count(|outcome| matches!(outcome, Outcome::Missed(_)));
    let unmeasured = count(|outcome| *outcome == Outcome::NotMeasured);
    format!(
        "budgets: {met} met, {missed} missed, {unmeasured} not measured, of {}\n",
        BUDGETS.len()
    )
}

/// One problem line for each limit of each budget that `report` says was missed, such as
/// ``budget Open: `open/10gib-clean` median_ns is …``. Each one fails the run.
fn budget_problems(report: &Report) -> Vec<String> {
    let Report::Checked(outcomes) = report else {
        return Vec::new();
    };
    let mut problems = Vec::new();
    for (name, outcome) in outcomes {
        if let Outcome::Missed(lines) = outcome {
            problems.extend(lines.iter().map(|line| format!("budget {name}: {line}")));
        }
    }
    problems
}

/// The last line: `bench: ok`, or how many problems the run found.
fn summary(problems: usize) -> String {
    match problems {
        0 => "bench: ok\n".to_owned(),
        1 => "bench: 1 problem\n".to_owned(),
        count => format!("bench: {count} problems\n"),
    }
}

/// `path` relative to `root`, with `/` between folders on every OS, when it is inside `root`,
/// and otherwise `path` as the OS writes it.
fn shown(path: &Path, root: &Path) -> String {
    let Ok(relative) = path.strip_prefix(root) else {
        return path.display().to_string();
    };
    let parts: Vec<String> = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}

/// Writes `text` to the report.
fn emit(out: &mut dyn Write, text: &str) -> Result<(), BenchError> {
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .map_err(output_error)
}

fn output_error(error: io::Error) -> BenchError {
    BenchError::io("failed to write the report", error)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use hardshell_core::args::Args;

    use super::{Action, Config, Options, USAGE, budget_problems, run, shown};
    use crate::baseline::Baseline;
    use crate::budgets::{Outcome, Report};
    use crate::error::BenchError;
    use crate::harness::Settings;
    use crate::machine::Machine;
    use crate::test_dir::TestDir;

    fn options(args: &[&str]) -> Result<Options, BenchError> {
        Options::parse(Args::new(args.iter().copied()))
    }

    #[test]
    fn parse_reads_each_action() {
        let cases: [(&[&str], Action); 6] = [
            (&[], Action::Compare),
            (&["--bench"], Action::Compare),
            (&["--machine"], Action::Machine),
            (&["--smoke"], Action::Smoke),
            (&["--save-baseline"], Action::SaveBaseline),
            (&["--help"], Action::Help),
        ];
        for (args, action) in cases {
            assert_eq!(options(args).unwrap().action, action, "{args:?}");
        }
        assert_eq!(options(&["-h", "--smoke"]).unwrap().action, Action::Help);
    }

    #[test]
    fn parse_reads_the_filter_and_data_folder() {
        assert_eq!(
            options(&["--bench", "--data-dir", "/d", "crc"]).unwrap(),
            Options {
                action: Action::Compare,
                filter: Some("crc".to_owned()),
                data_dir: Some(PathBuf::from("/d")),
            }
        );
    }

    #[test]
    fn parse_rejects_two_filters() {
        assert!(matches!(
            options(&["crc", "varint"]),
            Err(BenchError::ExtraArgument { argument }) if argument == "varint"
        ));
    }

    #[test]
    fn parse_rejects_two_actions() {
        assert!(matches!(
            options(&["--save-baseline", "--smoke"]),
            Err(BenchError::Conflict {
                first: "--smoke",
                second: "--save-baseline"
            })
        ));
        assert!(matches!(
            options(&["--machine", "--smoke"]),
            Err(BenchError::Conflict {
                first: "--machine",
                second: "--smoke"
            })
        ));
    }

    #[test]
    fn parse_rejects_a_filter_with_machine() {
        assert!(matches!(
            options(&["--machine", "crc"]),
            Err(BenchError::FilterNotAllowed {
                option: "--machine"
            })
        ));
    }

    #[test]
    fn parse_rejects_an_unknown_option() {
        assert!(matches!(
            options(&["--frobnicate"]),
            Err(BenchError::Args(_))
        ));
    }

    #[test]
    fn shown_is_relative_to_the_root() {
        assert_eq!(
            shown(Path::new("/w/bench/baseline/x.txt"), Path::new("/w")),
            "bench/baseline/x.txt"
        );
        assert_eq!(
            shown(Path::new("/elsewhere/x.txt"), Path::new("/w")),
            "/elsewhere/x.txt"
        );
    }

    /// A machine that is the reference machine, whatever this test runs on.
    fn reference(_: &Path) -> Machine {
        Machine {
            cpu_model: Some("11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz".to_owned()),
            cores: Some(8),
            threads: Some(16),
            ram_bytes: Some(16 << 30),
            ..Machine::default()
        }
    }

    /// A machine with an ID that isn't the reference machine's.
    fn other(_: &Path) -> Machine {
        Machine {
            threads: Some(4),
            ..reference(Path::new(""))
        }
    }

    /// A machine with no ID.
    fn unknown(_: &Path) -> Machine {
        Machine::default()
    }

    fn stamp() -> String {
        "2026-12-10 at abc".to_owned()
    }

    fn config(dir: &TestDir, detect: fn(&Path) -> Machine) -> Config {
        Config {
            root: dir.path().to_path_buf(),
            baseline_dir: dir.path().join("bench/baseline"),
            data_dir: dir.path().join("data"),
            settings: Settings {
                warm_up: Duration::from_millis(1),
                repetition: Duration::from_millis(5),
                repetitions: 3,
                reruns: 0,
                // Repetitions this short are often noisy, and a noisy result reads `noisy`
                // instead of its comparison, which these tests check.
                noise_limit: f64::INFINITY,
            },
            detect,
            stamp,
        }
    }

    fn run_with(config: &Config, args: &[&str]) -> (Result<bool, BenchError>, String) {
        let mut out = Vec::new();
        let result = run(Args::new(args.iter().copied()), config, &mut out);
        (result, String::from_utf8(out).unwrap())
    }

    const REFERENCE_BASELINE: &str = "bench/baseline/11th-gen-intel-core-i7-11800h-8c16t-16gib.txt";

    #[test]
    fn help_prints_the_usage() {
        let dir = TestDir::new("run-help");
        let (result, out) = run_with(&config(&dir, reference), &["--help"]);
        assert!(result.unwrap());
        assert_eq!(out, USAGE);
    }

    #[test]
    fn machine_describes_the_machine_and_creates_the_data_folder() {
        let dir = TestDir::new("run-machine");
        let config = config(&dir, reference);
        let (result, out) = run_with(&config, &["--machine"]);
        assert!(result.unwrap());
        assert_eq!(out, reference(Path::new("")).describe(&config.data_dir));
        assert!(config.data_dir.is_dir());
    }

    #[test]
    fn smoke_runs_each_matching_benchmark_once() {
        let dir = TestDir::new("run-smoke");
        let (result, out) = run_with(&config(&dir, unknown), &["--smoke", "varint"]);
        assert!(result.unwrap());
        assert_eq!(
            out,
            "varint/encode: ok\nvarint/decode: ok\nbench: 2 benchmarks ran once each\n"
        );
    }

    #[test]
    fn a_filter_that_matches_nothing_is_an_error() {
        let dir = TestDir::new("run-nomatch");
        let (result, out) = run_with(&config(&dir, reference), &["nothing-has-this"]);
        assert!(matches!(
            result,
            Err(BenchError::NoMatch { filter }) if filter == "nothing-has-this"
        ));
        assert_eq!(out, "");
    }

    #[test]
    fn save_baseline_needs_a_machine_id() {
        let dir = TestDir::new("run-noid");
        let (result, _) = run_with(&config(&dir, unknown), &["--save-baseline", "crc32c"]);
        assert!(matches!(result, Err(BenchError::UnknownMachine)));
    }

    #[test]
    fn save_baseline_writes_the_file_then_a_run_compares_with_it() {
        let dir = TestDir::new("run-save");
        let config = config(&dir, reference);
        let (result, out) = run_with(&config, &["--save-baseline", "overflow"]);
        assert!(result.unwrap(), "{out}");
        assert!(out.contains(&format!("bench: saved 2 results to {REFERENCE_BASELINE}\n")));
        let text = fs::read_to_string(dir.path().join(REFERENCE_BASELINE)).unwrap();
        assert!(text.starts_with(
            "# machine: 11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz, 8 cores, 16 threads, \
             16.0 GiB; recorded 2026-12-10 at abc\n"
        ));
        let baseline = Baseline::parse(&text, "b").unwrap();
        assert_eq!(baseline.len(), 2);
        assert!(
            baseline
                .get("overflow/checked-sum", "values_per_s")
                .is_some()
        );
        assert!(
            baseline
                .get("overflow/wrapping-sum", "values_per_s")
                .is_some()
        );
        // A second save with another filter keeps the first one's lines.
        let (result, _) = run_with(&config, &["--save-baseline", "crc32c"]);
        assert!(result.unwrap());
        let text = fs::read_to_string(dir.path().join(REFERENCE_BASELINE)).unwrap();
        assert_eq!(Baseline::parse(&text, "b").unwrap().len(), 3);
    }

    #[test]
    fn a_run_without_a_baseline_reports_new_results_and_passes() {
        let dir = TestDir::new("run-new");
        let (result, out) = run_with(&config(&dir, reference), &["crc32c"]);
        assert!(result.unwrap(), "{out}");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(
            lines[0],
            "bench: machine 11th-gen-intel-core-i7-11800h-8c16t-16gib, the reference machine, \
             so the budgets are checked"
        );
        assert_eq!(
            lines[1],
            format!(
                "bench: no baseline at {REFERENCE_BASELINE} yet; `cargo xtask bench \
                 --save-baseline` saves one"
            )
        );
        assert!(lines[2].starts_with("bench: timer overhead "));
        assert!(lines[3].starts_with("benchmark               metric"));
        assert!(lines[4].starts_with("crc32c/4k               bytes_per_s"));
        assert!(
            lines[4].ends_with(" -                -        new"),
            "{}",
            lines[4]
        );
        assert_eq!(lines[5], "budgets: 0 met, 0 missed, 9 not measured, of 9");
        assert_eq!(lines[6], "bench: ok");
        assert_eq!(lines.len(), 7);
    }

    #[test]
    fn a_result_far_slower_than_its_baseline_fails_the_run() {
        let dir = TestDir::new("run-slower");
        let path = dir.path().join(REFERENCE_BASELINE);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // No CPU checksums an exabyte a second, so the run is far slower than this baseline.
        fs::write(
            &path,
            "# machine: test\ncrc32c/4k bytes_per_s 1000000000000000000 0\n",
        )
        .unwrap();
        let (result, out) = run_with(&config(&dir, reference), &["crc32c"]);
        assert!(!result.unwrap(), "{out}");
        assert!(out.contains(&format!("bench: baseline {REFERENCE_BASELINE}: test\n")));
        let problem = out.lines().rev().nth(1).unwrap();
        assert!(
            problem.starts_with(
                "crc32c/4k bytes_per_s: -100.0% against the baseline (1000000 TB/s to "
            ),
            "{problem}"
        );
        assert!(
            problem.ends_with("), more than 10% worse and more than 3 times the noise"),
            "{problem}"
        );
        assert!(out.ends_with("\nbench: 1 problem\n"), "{out}");
    }

    #[test]
    fn a_result_far_faster_than_its_baseline_passes() {
        let dir = TestDir::new("run-faster");
        let path = dir.path().join(REFERENCE_BASELINE);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "crc32c/4k bytes_per_s 1 0\n").unwrap();
        let (result, out) = run_with(&config(&dir, reference), &["crc32c"]);
        assert!(result.unwrap(), "{out}");
        assert!(out.contains("bench: baseline "), "{out}");
        assert!(out.contains(": no record of when it was saved\n"), "{out}");
    }

    #[test]
    fn a_baseline_that_doesnt_parse_is_an_error() {
        let dir = TestDir::new("run-badbase");
        let path = dir.path().join(REFERENCE_BASELINE);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "crc32c/4k bytes_per_s\n").unwrap();
        let (result, _) = run_with(&config(&dir, reference), &["crc32c"]);
        assert!(matches!(
            result,
            Err(BenchError::Baseline { path, line: 1, .. }) if path == REFERENCE_BASELINE
        ));
    }

    #[test]
    fn another_machine_skips_the_budgets() {
        let dir = TestDir::new("run-other");
        let (result, out) = run_with(&config(&dir, other), &["crc32c"]);
        assert!(result.unwrap(), "{out}");
        assert!(out.starts_with(
            "bench: machine 11th-gen-intel-core-i7-11800h-8c4t-16gib, not the reference \
             machine, so the budgets aren't checked\n"
        ));
        assert!(out.contains(
            "\nbudgets: not checked, because this isn't the reference machine \
             (11th-gen-intel-core-i7-11800h-8c16t-16gib)\n"
        ));
    }

    #[test]
    fn each_missed_limit_is_a_problem() {
        let report = Report::Checked(vec![
            (
                "Point lookup",
                Outcome::Missed(vec!["median".into(), "p99".into()]),
            ),
            ("Open", Outcome::Met),
            ("Footprint", Outcome::NotMeasured),
            ("Recovery", Outcome::Missed(vec!["time".into()])),
        ]);
        assert_eq!(
            budget_problems(&report),
            [
                "budget Point lookup: median",
                "budget Point lookup: p99",
                "budget Recovery: time"
            ]
        );
    }

    #[test]
    fn budgets_met_or_not_measured_are_no_problem() {
        let report = Report::Checked(vec![
            ("Open", Outcome::Met),
            ("Footprint", Outcome::NotMeasured),
        ]);
        assert_eq!(budget_problems(&report), Vec::<String>::new());
        assert_eq!(budget_problems(&Report::Skipped), Vec::<String>::new());
    }

    #[test]
    fn a_machine_without_an_id_has_no_baseline() {
        let dir = TestDir::new("run-unknown");
        let (result, out) = run_with(&config(&dir, unknown), &["crc32c"]);
        assert!(result.unwrap(), "{out}");
        let mut lines = out.lines();
        assert_eq!(
            lines.next(),
            Some(
                "bench: this machine has no ID, because its CPU model, core count, or RAM is \
                 unknown, so it has no baseline and the budgets aren't checked"
            )
        );
        assert!(lines.next().unwrap().starts_with("bench: timer overhead "));
    }

    #[test]
    fn a_data_folder_that_cant_be_created_is_an_error() {
        let dir = TestDir::new("run-nodata");
        let file = dir.path().join("file");
        fs::write(&file, "").unwrap();
        let (result, _) = run_with(
            &config(&dir, reference),
            &[
                "--data-dir",
                file.join("sub").to_str().unwrap(),
                "--machine",
            ],
        );
        let error = result.unwrap_err();
        assert!(
            error.to_string().starts_with("failed to create `"),
            "{error}"
        );
    }
}
