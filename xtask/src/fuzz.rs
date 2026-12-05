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

//! `cargo xtask fuzz-smoke`: mutation fuzzing of every parser and decoder of outside data.
//!
//! For each target in [`fuzz_targets`], the run replays every file in
//! `fuzz/corpus/<target>/`, then tries mutations of them for `--secs` seconds. The inputs run on
//! a thread of their own, and the calling thread watches it: an input that panics, fails the
//! target's check, runs longer than `--timeout-ms`, or takes the process's peak memory over
//! `--max-rss-mb` is a finding. Each finding's input is saved under `fuzz/crashes/<target>/`,
//! with the command that replays it.

use std::any::Any;
use std::fs;
use std::io::{self, Write};
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use hardshell_core::args::{Args, ArgsError};
use hardshell_core::crc32c;

use crate::error::Error;
use crate::fuzz_inputs::Inputs;
use crate::fuzz_targets::{self, Target};
use crate::problem::{Problem, report};
use crate::workspace;

/// Seconds of mutation for each target when `--secs` isn't given.
const DEFAULT_SECS: u64 = 60;

/// The seed when `--seed` isn't given. It is fixed, so a run without one repeats the last.
const DEFAULT_SEED: u64 = 0;

/// The milliseconds an input may run before it counts as a hang, when `--timeout-ms` isn't
/// given.
const DEFAULT_TIMEOUT_MS: u64 = 1_000;

/// The limit on the process's peak memory, in mebibytes, when `--max-rss-mb` isn't given.
const DEFAULT_MAX_RSS_MB: u64 = 2_048;

/// The bytes in a mebibyte (2²⁰), the "MB" of `--max-rss-mb`.
const MB: u64 = 1 << 20;

/// What `fuzz-smoke` was asked to do.
#[derive(Debug, PartialEq, Eq)]
enum Mode {
    /// Fuzz one target, or every target when `target` is `None`.
    Fuzz {
        target: Option<String>,
        secs: u64,
        seed: u64,
    },
    /// Run one saved input through one target.
    Replay { target: String, file: PathBuf },
}

/// The command line of `fuzz-smoke`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Options {
    mode: Mode,
    timeout_ms: u64,
    max_rss_mb: u64,
}

impl Options {
    /// Takes the options of `fuzz-smoke` from `args`, leaving anything else for
    /// [`Args::finish`] to reject.
    ///
    /// # Errors
    ///
    /// - [`Error::Args`] when a value is missing or isn't a number, or when `--timeout-ms` or
    ///   `--max-rss-mb` is 0.
    /// - [`Error::ReplayNeedsTarget`] when `--replay` comes without `--target`.
    /// - [`Error::NotWithReplay`] when `--replay` comes with `--secs` or `--seed`.
    pub(crate) fn take(args: &mut Args) -> Result<Options, Error> {
        let target = args.value("--target")?;
        let secs = args.parsed("--secs")?;
        let seed = args.parsed("--seed")?;
        let timeout_ms = positive(args, "--timeout-ms")?.unwrap_or(DEFAULT_TIMEOUT_MS);
        let max_rss_mb = positive(args, "--max-rss-mb")?.unwrap_or(DEFAULT_MAX_RSS_MB);
        let mode = match args.value("--replay")? {
            None => Mode::Fuzz {
                target,
                secs: secs.unwrap_or(DEFAULT_SECS),
                seed: seed.unwrap_or(DEFAULT_SEED),
            },
            Some(file) => {
                if secs.is_some() {
                    return Err(Error::NotWithReplay { option: "--secs" });
                }
                if seed.is_some() {
                    return Err(Error::NotWithReplay { option: "--seed" });
                }
                let target = target.ok_or(Error::ReplayNeedsTarget)?;
                Mode::Replay {
                    target,
                    file: PathBuf::from(file),
                }
            }
        };
        Ok(Options {
            mode,
            timeout_ms,
            max_rss_mb,
        })
    }
}

/// Takes the option `name` as a number above 0.
fn positive(args: &mut Args, name: &str) -> Result<Option<u64>, Error> {
    let Some(text) = args.value(name)? else {
        return Ok(None);
    };
    match text.parse::<u64>() {
        Ok(value) if value > 0 => Ok(Some(value)),
        _ => Err(Error::Args(ArgsError::InvalidValue {
            option: name.to_owned(),
            value: text,
        })),
    }
}

/// Runs `fuzz-smoke` as `options` say, on the workspace at `root`, and writes its report to
/// `out`. Returns whether it found nothing wrong.
///
/// # Errors
///
/// [`Error::UnknownTarget`] when `--target` names no registered target, and [`Error::Output`]
/// when writing the report fails.
pub(crate) fn run(root: &Path, options: &Options, out: &mut dyn Write) -> Result<bool, Error> {
    let find = |name: &str| {
        fuzz_targets::find(name).ok_or_else(|| Error::UnknownTarget {
            name: name.to_owned(),
        })
    };
    let mut settings = Settings {
        seed: DEFAULT_SEED,
        time: Duration::ZERO,
        max_mutations: u64::MAX,
        timeout: Duration::from_millis(options.timeout_ms),
        max_rss: options.max_rss_mb.saturating_mul(MB),
    };
    let passed = match &options.mode {
        Mode::Fuzz { target, secs, seed } => {
            let targets = match target {
                Some(name) => vec![find(name)?],
                None => fuzz_targets::TARGETS.iter().collect(),
            };
            settings.seed = *seed;
            settings.time = Duration::from_secs(*secs);
            fuzz(root, &targets, settings, out)?
        }
        Mode::Replay { target, file } => replay(root, find(target)?, file, settings, out)?,
    };
    Ok(passed)
}

/// How each target is fuzzed.
#[derive(Clone, Copy, Debug)]
struct Settings {
    seed: u64,
    /// How long each target tries mutated inputs. Replaying the corpus always finishes first.
    time: Duration,
    /// The most mutated inputs each target tries. A run from the command line has no limit
    /// but `time`; the tests set one, so they can say how many inputs a search may take.
    max_mutations: u64,
    /// How long one input may run before it counts as a hang.
    timeout: Duration,
    /// The limit on the process's peak resident memory, in bytes.
    max_rss: u64,
}

/// What went wrong with one input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The target panicked.
    Panic,
    /// The target returned an error: the code under test broke a rule the target checks.
    Check,
    /// The input ran longer than the timeout.
    Hang,
    /// The process's peak memory went over the limit.
    Memory,
}

impl Kind {
    /// The name that starts the file a finding of this kind is saved in.
    fn name(self) -> &'static str {
        match self {
            Kind::Panic => "panic",
            Kind::Check => "check",
            Kind::Hang => "hang",
            Kind::Memory => "memory",
        }
    }

    /// Whether a finding of this kind stops the whole run. A hung thread can't be stopped from
    /// outside, so it would keep running beside the next target, and peak memory never goes
    /// down, so every later target would fail the same check.
    fn ends_the_run(self) -> bool {
        match self {
            Kind::Panic | Kind::Check => false,
            Kind::Hang | Kind::Memory => true,
        }
    }
}

/// One thing a run found wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Finding {
    kind: Kind,
    /// The input that caused it. A memory finding has none when no input was running.
    input: Option<Vec<u8>>,
    /// What went wrong, on one line.
    message: String,
}

/// What fuzzing one target did.
#[derive(Debug)]
struct Outcome {
    replayed: u64,
    mutated: u64,
    elapsed: Duration,
    finding: Option<Finding>,
}

/// What the fuzzing thread reports when it stops.
#[derive(Debug)]
struct Report {
    replayed: u64,
    mutated: u64,
    finding: Option<Finding>,
}

/// What the fuzzing thread and the thread watching it share.
#[derive(Debug, Default)]
struct Shared {
    current: Mutex<Current>,
    /// Set by the watching thread when the time is up, or when it gives up on the fuzzing
    /// thread, to stop the mutated inputs.
    stop: AtomicBool,
}

/// The input the fuzzing thread is running.
#[derive(Debug, Default)]
struct Current {
    /// How many inputs the thread has started: 0 before the first.
    number: u64,
    input: Vec<u8>,
}

impl Shared {
    /// Records that the fuzzing thread starts running `input`.
    fn start(&self, input: &[u8]) {
        // A panic while the lock is held can only come from this function or `Watch::check`,
        // neither of which leaves `Current` half-written, so a poisoned lock is still usable.
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        current.number += 1;
        current.input.clear();
        current.input.extend_from_slice(input);
    }

    /// Whether the fuzzing thread should stop trying mutated inputs.
    fn stopped(&self) -> bool {
        // The flag only tells the thread to stop; no other data is published through it, so
        // no ordering with other memory is needed.
        self.stop.load(Ordering::Relaxed)
    }

    /// Tells the fuzzing thread to stop trying mutated inputs.
    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Fuzzes `targets` in order, saving each finding under `root`, and writes the report to `out`.
/// Returns whether nothing was found.
///
/// # Errors
///
/// The error from `out` when writing fails.
fn fuzz(
    root: &Path,
    targets: &[&'static Target],
    settings: Settings,
    out: &mut dyn Write,
) -> io::Result<bool> {
    writeln!(
        out,
        "fuzz-smoke: seed {}, {} s per target, timeout {} ms, memory limit {} MB",
        settings.seed,
        settings.time.as_secs(),
        settings.timeout.as_millis(),
        settings.max_rss / MB
    )?;
    note_memory_check(out)?;
    let mut problems = Vec::new();
    for (position, &target) in targets.iter().enumerate() {
        let corpus = match load_corpus(root, target.name) {
            Ok(corpus) => corpus,
            Err(mut found) => {
                problems.append(&mut found);
                continue;
            }
        };
        let outcome = match run_target(target, corpus, settings) {
            Ok(outcome) => outcome,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        writeln!(out, "{}", summary(target.name, &outcome))?;
        out.flush()?;
        let Some(finding) = outcome.finding else {
            continue;
        };
        let ends_the_run = finding.kind.ends_the_run();
        problems.push(record(root, target.name, finding));
        if ends_the_run {
            let rest: Vec<&str> = targets
                .iter()
                .skip(position + 1)
                .map(|target| target.name)
                .collect();
            if !rest.is_empty() {
                writeln!(
                    out,
                    "fuzz-smoke: stopped early, so these targets didn't run: {}",
                    rest.join(", ")
                )?;
            }
            break;
        }
    }
    report("fuzz-smoke", &problems, out)
}

/// Runs the input saved in `file` through `target`, as a fuzz run would, and writes the report
/// to `out`. Returns whether the input ran without a finding. Nothing is saved.
///
/// The report names `file` as it was given. [`replay_path`] says where a relative `file` is
/// read from, given the workspace at `root`.
///
/// # Errors
///
/// The error from `out` when writing fails.
fn replay(
    root: &Path,
    target: &'static Target,
    file: &Path,
    settings: Settings,
    out: &mut dyn Write,
) -> io::Result<bool> {
    let shown = file.to_string_lossy().into_owned();
    writeln!(out, "{}: replaying {shown}", target.name)?;
    note_memory_check(out)?;
    let input = match fs::read(replay_path(root, file)) {
        Ok(input) => input,
        Err(error) => {
            let problem = Problem::in_file(&shown, format!("can't read the file: {error}"));
            return report("fuzz-smoke", &[problem], out);
        }
    };
    let settings = Settings {
        max_mutations: 0,
        ..settings
    };
    let problems: Vec<Problem> = match run_target(target, vec![input], settings) {
        Ok(outcome) => outcome
            .finding
            .map(|finding| Problem::in_file(&shown, finding.message))
            .into_iter()
            .collect(),
        Err(problem) => vec![problem],
    };
    report("fuzz-smoke", &problems, out)
}

/// Where a replay reads `file`: from the current folder when the path exists there, and
/// otherwise under the workspace at `root`. A finding's replay command names the saved input
/// relative to the root, and `cargo xtask` runs in whatever folder it was started from, so the
/// command must work from any folder. Joining an absolute path to `root` gives the absolute
/// path back, so an absolute path is always read as given.
fn replay_path(root: &Path, file: &Path) -> PathBuf {
    if file.exists() {
        file.to_path_buf()
    } else {
        root.join(file)
    }
}

/// Says when this OS can't check the memory limit.
fn note_memory_check(out: &mut dyn Write) -> io::Result<()> {
    if peak_memory().is_none() {
        writeln!(
            out,
            "fuzz-smoke: the memory limit isn't checked on this OS: peak memory is read from \
             /proc/self/status, which only Linux has"
        )?;
    }
    Ok(())
}

/// One line on what fuzzing a target did.
fn summary(target: &str, outcome: &Outcome) -> String {
    let failures = u64::from(outcome.finding.is_some());
    format!(
        "{target}: {} and {} in {:.1} s, {}",
        count(outcome.replayed, "corpus input", "corpus inputs"),
        count(outcome.mutated, "mutated input", "mutated inputs"),
        outcome.elapsed.as_secs_f64(),
        count(failures, "failure", "failures")
    )
}

/// `n` with the noun that goes with it.
fn count(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Saves the input of `finding`, and returns the problem line that reports it, with the
/// command that replays it.
fn record(root: &Path, target: &str, finding: Finding) -> Problem {
    let Some(input) = finding.input else {
        return Problem::new(format!(
            "{target}: {}; no input was running, so none was saved",
            finding.message
        ));
    };
    match save(root, target, finding.kind, &input) {
        Ok(path) => {
            let shown = workspace::display(root, &path);
            Problem::in_file(
                &shown,
                format!(
                    "{}; replay it with `cargo xtask fuzz-smoke --target {target} --replay \
                     {shown}`",
                    finding.message
                ),
            )
        }
        Err(error) => Problem::new(format!(
            "{target}: {}; can't save the input under fuzz/crashes/{target}/: {error}",
            finding.message
        )),
    }
}

/// Writes `input` to `fuzz/crashes/<target>/<kind>-<crc>.bin` under `root`, named by its
/// CRC-32C so the same input always lands in the same file, and returns the file's path.
fn save(root: &Path, target: &str, kind: Kind, input: &[u8]) -> io::Result<PathBuf> {
    let folder = root.join("fuzz").join("crashes").join(target);
    fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{}-{:08x}.bin", kind.name(), crc32c(input)));
    fs::write(&path, input)?;
    Ok(path)
}

/// Reads the corpus of `target` from `fuzz/corpus/<target>/` under `root`: every file, sorted
/// by name, so every OS replays them in the same order. Names that start with `.`, such as
/// `.DS_Store`, are skipped.
///
/// # Errors
///
/// One problem for each part of the corpus that can't be read: a missing folder, an entry that
/// isn't a regular file, or a file that can't be read.
pub(crate) fn load_corpus(root: &Path, target: &str) -> Result<Vec<Vec<u8>>, Vec<Problem>> {
    let folder = root.join("fuzz").join("corpus").join(target);
    let shown = workspace::display(root, &folder);
    let entries = fs::read_dir(&folder).map_err(|error| {
        vec![Problem::in_file(
            &shown,
            format!("can't list the folder: {error}"),
        )]
    })?;
    let mut files = Vec::new();
    let mut problems = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                problems.push(Problem::in_file(
                    &shown,
                    format!("can't list the folder: {error}"),
                ));
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_file() => files.push((name, path)),
            Ok(_) => problems.push(Problem::in_file(
                &workspace::display(root, &path),
                "isn't a regular file, and a corpus holds only files",
            )),
            Err(error) => problems.push(Problem::in_file(
                &workspace::display(root, &path),
                format!("can't read the file's type: {error}"),
            )),
        }
    }
    files.sort();
    let mut corpus = Vec::with_capacity(files.len());
    for (_, path) in files {
        match fs::read(&path) {
            Ok(bytes) => corpus.push(bytes),
            Err(error) => problems.push(Problem::in_file(
                &workspace::display(root, &path),
                format!("can't read the file: {error}"),
            )),
        }
    }
    if problems.is_empty() {
        Ok(corpus)
    } else {
        problems.sort_by_key(ToString::to_string);
        Err(problems)
    }
}

/// Fuzzes `target` from `corpus` on a thread of its own, and watches that thread until it
/// stops or a finding ends it.
///
/// When an input hangs, or memory goes over the limit, the fuzzing thread is told to stop and
/// is left behind: a thread can't be stopped from outside, and it may never finish the input
/// it is running. The run stops after such a finding, so the process ends soon after.
///
/// # Errors
///
/// A problem when the thread can't start, when the fuzzer itself panics outside a target, or
/// when the peak memory can't be read.
fn run_target(
    target: &'static Target,
    corpus: Vec<Vec<u8>>,
    settings: Settings,
) -> Result<Outcome, Problem> {
    let corpus_len = u64::try_from(corpus.len()).unwrap_or(u64::MAX);
    let shared = Arc::new(Shared::default());
    if settings.time.is_zero() {
        // With no time for mutated inputs, the thread replays the corpus and nothing else.
        // Telling it here, before it starts, keeps it from trying a few mutated inputs before
        // the first check could stop it.
        shared.stop();
    }
    let (sender, receiver) = mpsc::channel();
    let inputs = Inputs::new(target, corpus, settings.seed);
    let worker = spawn_worker(
        target,
        inputs,
        settings.max_mutations,
        Arc::clone(&shared),
        sender,
    )?;
    let started = Instant::now();
    let deadline = started.checked_add(settings.time);
    let tick = (settings.timeout / 10).clamp(Duration::from_millis(1), Duration::from_millis(100));
    let mut watch = Watch {
        number: 0,
        since: started,
    };
    loop {
        let wait = match deadline {
            Some(deadline) if !shared.stopped() => {
                tick.min(deadline.saturating_duration_since(Instant::now()))
            }
            _ => tick,
        };
        match receiver.recv_timeout(wait) {
            Ok(report) => {
                if let Err(payload) = worker.join() {
                    return Err(fuzzer_failed(target, payload.as_ref()));
                }
                let finding = match report.finding {
                    Some(finding) => Some(finding),
                    None => memory_finding(None, settings.max_rss)?,
                };
                return Ok(Outcome {
                    replayed: report.replayed,
                    mutated: report.mutated,
                    elapsed: started.elapsed(),
                    finding,
                });
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(match worker.join() {
                    Err(payload) => fuzzer_failed(target, payload.as_ref()),
                    Ok(()) => Problem::new(format!(
                        "{}: the fuzzing thread ended without a report",
                        target.name
                    )),
                });
            }
        }
        let now = Instant::now();
        if deadline.is_some_and(|deadline| now >= deadline) {
            shared.stop();
        }
        if let Some((finding, started_inputs)) = watch.check(&shared, now, settings)? {
            shared.stop();
            let replayed = started_inputs.min(corpus_len);
            return Ok(Outcome {
                replayed,
                mutated: started_inputs - replayed,
                elapsed: started.elapsed(),
                finding: Some(finding),
            });
        }
    }
}

/// Starts the fuzzing thread, named `fuzz-<target>`, which runs [`work`] and sends what it
/// reports to `sender`.
///
/// # Errors
///
/// A problem when the thread can't start.
fn spawn_worker(
    target: &'static Target,
    inputs: Inputs,
    max_mutations: u64,
    shared: Arc<Shared>,
    sender: Sender<Report>,
) -> Result<JoinHandle<()>, Problem> {
    thread::Builder::new()
        .name(format!("fuzz-{}", target.name))
        .spawn(move || {
            let report = work(target, inputs, max_mutations, &shared);
            // The receiver is gone only when the watching thread has given up on this one, and
            // then nothing needs the report.
            let _ = sender.send(report);
        })
        .map_err(|error| {
            Problem::new(format!(
                "{}: can't start the fuzzing thread: {error}",
                target.name
            ))
        })
}

/// The problem when the fuzzer's own code panicked, outside a target.
fn fuzzer_failed(target: &Target, payload: &(dyn Any + Send)) -> Problem {
    Problem::new(format!(
        "{}: the fuzzer itself panicked: {}",
        target.name,
        panic_message(payload)
    ))
}

/// The fuzzing thread: runs the corpus, then mutated inputs until it is told to stop or has
/// tried `max_mutations`, and stops at the first finding.
fn work(target: &Target, mut inputs: Inputs, max_mutations: u64, shared: &Shared) -> Report {
    let mut input = Vec::new();
    let mut report = Report {
        replayed: 0,
        mutated: 0,
        finding: None,
    };
    loop {
        if inputs.next_corpus(&mut input) {
            report.replayed += 1;
        } else if report.mutated < max_mutations && !shared.stopped() {
            inputs.mutate(&mut input);
            report.mutated += 1;
        } else {
            return report;
        }
        shared.start(&input);
        report.finding = try_input(target, &input);
        if report.finding.is_some() {
            return report;
        }
    }
}

/// Runs one input through `target`, and returns what went wrong, if anything.
fn try_input(target: &Target, input: &[u8]) -> Option<Finding> {
    let (kind, message) = match panic::catch_unwind(|| (target.run)(input)) {
        Ok(Ok(())) => return None,
        Ok(Err(why)) => (
            Kind::Check,
            format!("the target's check failed: {}", one_line(&why)),
        ),
        Err(payload) => (
            Kind::Panic,
            format!("the target panicked: {}", panic_message(payload.as_ref())),
        ),
    };
    Some(Finding {
        kind,
        input: Some(input.to_vec()),
        message,
    })
}

/// The text a panic carried, on one line.
fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        one_line(text)
    } else if let Some(text) = payload.downcast_ref::<String>() {
        one_line(text)
    } else {
        "a panic whose payload isn't text".to_owned()
    }
}

/// Joins the lines of `text` with spaces, so each problem stays on one line.
fn one_line(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    lines.join(" ")
}

/// What the watching thread remembers between its checks.
#[derive(Debug)]
struct Watch {
    /// The input number it last saw.
    number: u64,
    /// When it first saw that number.
    since: Instant,
}

impl Watch {
    /// Checks the fuzzing thread at `now`. Returns a hang when the same input has been running
    /// for at least the timeout, or a memory finding when the process's peak memory is over the
    /// limit while an input runs, with the number of inputs started so far.
    ///
    /// An input counts as running from the first check that sees it, which is at most one tick
    /// after it started, so an input is never called a hang before it has run for the timeout.
    ///
    /// # Errors
    ///
    /// A problem when the peak memory can't be read.
    fn check(
        &mut self,
        shared: &Shared,
        now: Instant,
        settings: Settings,
    ) -> Result<Option<(Finding, u64)>, Problem> {
        let current = shared
            .current
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if current.number == 0 {
            // Nothing has run yet, so nothing can be blamed. The check after the last input
            // still catches memory over the limit.
            return Ok(None);
        }
        if current.number != self.number {
            self.number = current.number;
            self.since = now;
        } else if now.duration_since(self.since) >= settings.timeout {
            let finding = Finding {
                kind: Kind::Hang,
                input: Some(current.input.clone()),
                message: format!(
                    "the input ran for more than {} ms",
                    settings.timeout.as_millis()
                ),
            };
            return Ok(Some((finding, current.number)));
        }
        // The lock stays held while the memory is read, so the input blamed is the one that
        // was running when the peak was over the limit.
        let finding = memory_finding(Some(&current.input), settings.max_rss)?;
        Ok(finding.map(|finding| (finding, current.number)))
    }
}

/// A memory finding, blaming `input`, when the process's peak memory is over `max_rss` bytes.
///
/// # Errors
///
/// A problem when the peak memory can't be read.
fn memory_finding(input: Option<&[u8]>, max_rss: u64) -> Result<Option<Finding>, Problem> {
    match peak_memory() {
        Some(Ok(peak)) if peak > max_rss => Ok(Some(Finding {
            kind: Kind::Memory,
            input: input.map(<[u8]>::to_vec),
            message: format!(
                "peak memory reached {} MB, over the limit of {} MB",
                peak / MB,
                max_rss / MB
            ),
        })),
        Some(Ok(_)) | None => Ok(None),
        Some(Err(error)) => Err(Problem::new(format!(
            "can't read the peak memory from /proc/self/status: {error}"
        ))),
    }
}

/// The process's peak resident memory, in bytes, or `None` on an OS other than Linux, which is
/// the only one with `/proc/self/status`.
fn peak_memory() -> Option<io::Result<u64>> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    Some(fs::read_to_string("/proc/self/status").and_then(|status| {
        parse_peak(&status).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "it has no `VmHWM` line in kB")
        })
    }))
}

/// Reads the peak resident memory, in bytes, from the text of `/proc/self/status`: its `VmHWM`
/// line ("high water mark"), which Linux gives in kibibytes.
fn parse_peak(status: &str) -> Option<u64> {
    let value = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?;
    let kib: u64 = value.trim().strip_suffix("kB")?.trim_end().parse().ok()?;
    kib.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use hardshell_core::args::{Args, ArgsError};
    use hardshell_core::crc32c;

    use super::{
        Finding, Kind, MB, Mode, Options, Outcome, Settings, fuzz, load_corpus, memory_finding,
        one_line, panic_message, parse_peak, record, replay, run, run_target, summary,
    };
    use crate::error::Error;
    use crate::fixture::TempDir;
    use crate::fuzz_targets::Target;

    fn accept(_: &[u8]) -> Result<(), String> {
        Ok(())
    }

    /// Panics on every input that starts with `FUZZ`.
    fn planted(input: &[u8]) -> Result<(), String> {
        assert!(!input.starts_with(b"FUZZ"), "planted panic");
        Ok(())
    }

    /// Fails its check on every input that starts with `BAD`.
    fn checked(input: &[u8]) -> Result<(), String> {
        if input.starts_with(b"BAD") {
            Err("starts with BAD\nsecond line".to_owned())
        } else {
            Ok(())
        }
    }

    const PLAIN: Target = Target {
        name: "plain",
        run: accept,
        mutate: None,
        max_len: 64,
    };

    static PLANTED: Target = Target {
        name: "planted",
        run: planted,
        ..PLAIN
    };

    static CHECKED: Target = Target {
        name: "checked",
        run: checked,
        ..PLAIN
    };

    /// Settings for a test: a fixed seed, at most `max_mutations` mutated inputs within
    /// `secs` seconds, and the command line's default limits.
    fn settings(secs: u64, max_mutations: u64) -> Settings {
        Settings {
            seed: 0,
            time: Duration::from_secs(secs),
            max_mutations,
            timeout: Duration::from_millis(1_000),
            max_rss: 2_048 * MB,
        }
    }

    fn run_fuzz(dir: &TempDir, targets: &[&'static Target], settings: Settings) -> (bool, String) {
        let mut out = Vec::new();
        let passed = fuzz(dir.path(), targets, settings, &mut out).unwrap();
        (passed, String::from_utf8(out).unwrap())
    }

    fn run_replay(
        root: &Path,
        target: &'static Target,
        file: &Path,
        settings: Settings,
    ) -> (bool, String) {
        let mut out = Vec::new();
        let passed = replay(root, target, file, settings, &mut out).unwrap();
        (passed, String::from_utf8(out).unwrap())
    }

    /// The one file saved under `fuzz/crashes/<target>/`.
    fn saved(dir: &TempDir, target: &str) -> (PathBuf, Vec<u8>) {
        let folder = dir.path().join("fuzz/crashes").join(target);
        let mut files: Vec<PathBuf> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(files.len(), 1, "{files:?}");
        let path = files.pop().unwrap();
        let bytes = fs::read(&path).unwrap();
        (path, bytes)
    }

    /// The header line of a run with `settings(secs, _)`.
    fn header(secs: u64) -> String {
        format!("fuzz-smoke: seed 0, {secs} s per target, timeout 1000 ms, memory limit 2048 MB")
    }

    /// The line a run or a replay prints after its first line on an OS where it can't check
    /// memory, and nothing on Linux.
    const MEMORY_NOTE: &str = if cfg!(target_os = "linux") {
        ""
    } else {
        "fuzz-smoke: the memory limit isn't checked on this OS: peak memory is read from \
         /proc/self/status, which only Linux has\n"
    };

    /// The lines of a run's report, without the memory note. Where the note is printed, it must
    /// be the second line, and taking it out leaves the same lines on every OS.
    fn run_lines(out: &str) -> Vec<&str> {
        let mut lines: Vec<&str> = out.lines().collect();
        if let Some(note) = MEMORY_NOTE.strip_suffix('\n') {
            assert_eq!(lines.get(1), Some(&note), "{out}");
            lines.remove(1);
        }
        lines
    }

    /// The summary line of a target, without its time, which varies: the text before ` in `
    /// and the text after ` s, `.
    fn summary_parts(line: &str) -> (&str, &str) {
        let (before, rest) = line.split_once(" in ").unwrap();
        let (_, after) = rest.split_once(" s, ").unwrap();
        (before, after)
    }

    #[test]
    fn finds_a_planted_panic_within_10_s_and_saves_it() {
        let dir = TempDir::new("fuzz-planted");
        // One bit away from the prefix that panics: `z` is 0x7A, and `Z` is 0x5A.
        dir.write("fuzz/corpus/planted/near.bin", "FUZz");
        let started = Instant::now();
        let (passed, out) = run_fuzz(&dir, &[&PLANTED], settings(10, 10_000));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(!passed);

        let (path, input) = saved(&dir, "planted");
        assert!(input.starts_with(b"FUZZ"), "input {input:02x?}");
        let name = format!("panic-{:08x}.bin", crc32c(&input));
        assert_eq!(path.file_name().unwrap().to_str(), Some(name.as_str()));
        let lines = run_lines(&out);
        assert_eq!(lines.len(), 4, "{out}");
        assert_eq!(lines[0], header(10));
        let (before, after) = summary_parts(lines[1]);
        assert!(before.starts_with("planted: 1 corpus input and "), "{out}");
        assert!(before.ends_with(" mutated inputs"), "{out}");
        assert_eq!(after, "1 failure");
        assert_eq!(
            lines[2],
            format!(
                "fuzz/crashes/planted/{name}: the target panicked: planted panic; replay it with \
                 `cargo xtask fuzz-smoke --target planted --replay fuzz/crashes/planted/{name}`"
            )
        );
        assert_eq!(lines[3], "fuzz-smoke: 1 problem");

        // Replaying the saved file reproduces the panic.
        let (passed, out) = run_replay(dir.path(), &PLANTED, &path, settings(10, 0));
        assert!(!passed);
        let shown = path.to_string_lossy();
        assert_eq!(
            out,
            format!(
                "planted: replaying {shown}\n{MEMORY_NOTE}\
                 {shown}: the target panicked: planted panic\nfuzz-smoke: 1 problem\n"
            )
        );
    }

    #[test]
    fn the_corpus_runs_before_any_mutation() {
        let dir = TempDir::new("fuzz-corpus-first");
        dir.write("fuzz/corpus/planted/a.bin", "fine");
        dir.write("fuzz/corpus/planted/b.bin", "FUZZ in the corpus");
        let (passed, out) = run_fuzz(&dir, &[&PLANTED], settings(10, 10_000));
        assert!(!passed);
        let line = run_lines(&out)[1];
        assert_eq!(
            summary_parts(line),
            ("planted: 2 corpus inputs and 0 mutated inputs", "1 failure")
        );
        assert_eq!(saved(&dir, "planted").1, b"FUZZ in the corpus");
    }

    #[test]
    fn a_failed_check_is_saved_and_the_next_target_still_runs() {
        let dir = TempDir::new("fuzz-check");
        dir.write("fuzz/corpus/checked/a.bin", "BAD input");
        dir.write("fuzz/corpus/plain/a.bin", "anything");
        let (passed, out) = run_fuzz(&dir, &[&CHECKED, &PLAIN], settings(10, 100));
        assert!(!passed);
        let name = format!("check-{:08x}.bin", crc32c(b"BAD input"));
        let lines = run_lines(&out);
        assert_eq!(lines.len(), 5, "{out}");
        assert_eq!(
            summary_parts(lines[1]),
            ("checked: 1 corpus input and 0 mutated inputs", "1 failure")
        );
        assert_eq!(
            summary_parts(lines[2]),
            ("plain: 1 corpus input and 100 mutated inputs", "0 failures")
        );
        assert_eq!(
            lines[3],
            format!(
                "fuzz/crashes/checked/{name}: the target's check failed: starts with BAD second \
                 line; replay it with `cargo xtask fuzz-smoke --target checked --replay \
                 fuzz/crashes/checked/{name}`"
            )
        );
        assert_eq!(lines[4], "fuzz-smoke: 1 problem");
        assert_eq!(saved(&dir, "checked").1, b"BAD input");
    }

    #[test]
    fn a_clean_run_passes() {
        let dir = TempDir::new("fuzz-clean");
        dir.write("fuzz/corpus/plain/a.bin", "anything");
        let (passed, out) = run_fuzz(&dir, &[&PLAIN], settings(0, u64::MAX));
        assert!(passed);
        let lines = run_lines(&out);
        assert_eq!(lines.len(), 3, "{out}");
        assert_eq!(lines[0], header(0));
        assert_eq!(
            summary_parts(lines[1]),
            ("plain: 1 corpus input and 0 mutated inputs", "0 failures")
        );
        assert_eq!(lines[2], "fuzz-smoke: ok");
        assert!(!dir.path().join("fuzz/crashes").exists());
    }

    /// The thread used to start before it was told that there was no time for mutated inputs,
    /// so it could try a few. Many runs give that race many chances.
    #[test]
    fn zero_seconds_replays_the_corpus_alone() {
        for _ in 0..500 {
            let outcome =
                run_target(&PLAIN, vec![b"only".to_vec()], settings(0, u64::MAX)).unwrap();
            assert_eq!((outcome.replayed, outcome.mutated), (1, 0));
            assert_eq!(outcome.finding, None);
        }
    }

    #[test]
    fn the_time_limit_stops_the_mutations() {
        let dir = TempDir::new("fuzz-time");
        dir.write("fuzz/corpus/plain/a.bin", "anything");
        let started = Instant::now();
        let (passed, out) = run_fuzz(&dir, &[&PLAIN], settings(1, u64::MAX));
        let elapsed = started.elapsed();
        assert!(passed);
        assert!(elapsed >= Duration::from_secs(1), "{elapsed:?}");
        assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
        let (before, after) = summary_parts(run_lines(&out)[1]);
        assert!(before.starts_with("plain: 1 corpus input and "), "{out}");
        assert_eq!(after, "0 failures");
    }

    /// Set when the hang test is done, to let its stalled threads end.
    static HANG_RELEASED: AtomicBool = AtomicBool::new(false);

    /// Waits for the hang test to finish on every input that starts with `STALL`.
    fn stalls_for_the_hang_test(input: &[u8]) -> Result<(), String> {
        if input.starts_with(b"STALL") {
            while !HANG_RELEASED.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(())
    }

    static STALLS: Target = Target {
        name: "stalls",
        run: stalls_for_the_hang_test,
        ..PLAIN
    };

    #[test]
    fn finds_a_hang_saves_it_and_stops_the_run() {
        let dir = TempDir::new("fuzz-hang");
        dir.write("fuzz/corpus/stalls/a.bin", "fine");
        dir.write("fuzz/corpus/stalls/b.bin", "STALL here");
        dir.write("fuzz/corpus/plain/a.bin", "anything");
        let settings = Settings {
            timeout: Duration::from_millis(100),
            ..settings(10, 0)
        };
        let (passed, out) = run_fuzz(&dir, &[&STALLS, &PLAIN], settings);
        assert!(!passed);
        let name = format!("hang-{:08x}.bin", crc32c(b"STALL here"));
        let lines = run_lines(&out);
        assert_eq!(lines.len(), 5, "{out}");
        assert_eq!(
            lines[0],
            "fuzz-smoke: seed 0, 10 s per target, timeout 100 ms, memory limit 2048 MB"
        );
        assert_eq!(
            summary_parts(lines[1]),
            ("stalls: 2 corpus inputs and 0 mutated inputs", "1 failure")
        );
        assert_eq!(
            lines[2],
            "fuzz-smoke: stopped early, so these targets didn't run: plain"
        );
        assert_eq!(
            lines[3],
            format!(
                "fuzz/crashes/stalls/{name}: the input ran for more than 100 ms; replay it with \
                 `cargo xtask fuzz-smoke --target stalls --replay fuzz/crashes/stalls/{name}`"
            )
        );
        assert_eq!(lines[4], "fuzz-smoke: 1 problem");
        let (path, input) = saved(&dir, "stalls");
        assert_eq!(input, b"STALL here");

        // Replaying the saved file hangs again.
        let (passed, out) = run_replay(dir.path(), &STALLS, &path, settings);
        assert!(!passed);
        let shown = path.to_string_lossy();
        assert_eq!(
            out,
            format!(
                "stalls: replaying {shown}\n{MEMORY_NOTE}\
                 {shown}: the input ran for more than 100 ms\nfuzz-smoke: 1 problem\n"
            )
        );
        HANG_RELEASED.store(true, Ordering::Release);
    }

    /// Set when the memory test is done, to let its stalled thread end.
    static MEMORY_RELEASED: AtomicBool = AtomicBool::new(false);

    /// Waits for the memory test to finish on every input that starts with `STALL`.
    fn stalls_for_the_memory_test(input: &[u8]) -> Result<(), String> {
        if input.starts_with(b"STALL") {
            while !MEMORY_RELEASED.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(())
    }

    static HOLDS: Target = Target {
        name: "holds",
        run: stalls_for_the_memory_test,
        ..PLAIN
    };

    /// Every process has more than 1 MB of peak memory, so a limit of 1 MB fails on the first
    /// check while the stalled input runs.
    #[cfg(target_os = "linux")]
    #[test]
    fn memory_over_the_limit_blames_the_running_input() {
        let dir = TempDir::new("fuzz-memory");
        dir.write("fuzz/corpus/holds/a.bin", "STALL for memory");
        let settings = Settings {
            timeout: Duration::from_secs(60),
            max_rss: MB,
            ..settings(10, 0)
        };
        let (passed, out) = run_fuzz(&dir, &[&HOLDS], settings);
        MEMORY_RELEASED.store(true, Ordering::Release);
        assert!(!passed);
        let name = format!("memory-{:08x}.bin", crc32c(b"STALL for memory"));
        let lines = run_lines(&out);
        assert_eq!(lines.len(), 4, "{out}");
        let (before, after) = lines[2]
            .split_once(" MB, over the limit of 1 MB; ")
            .unwrap();
        let prefix = format!("fuzz/crashes/holds/{name}: peak memory reached ");
        assert!(before.starts_with(&prefix), "{out}");
        assert!(before[prefix.len()..].parse::<u64>().unwrap() >= 1, "{out}");
        assert_eq!(
            after,
            format!(
                "replay it with `cargo xtask fuzz-smoke --target holds --replay \
                 fuzz/crashes/holds/{name}`"
            )
        );
        assert_eq!(saved(&dir, "holds").1, b"STALL for memory");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn memory_over_the_limit_with_no_input_running_blames_none() {
        let finding = memory_finding(None, MB).unwrap().unwrap();
        assert_eq!(finding.kind, Kind::Memory);
        assert_eq!(finding.input, None);
        assert!(finding.message.ends_with(" MB, over the limit of 1 MB"));
        assert_eq!(memory_finding(None, u64::MAX).unwrap(), None);
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn memory_is_not_checked_off_linux() {
        assert_eq!(memory_finding(None, 0).unwrap(), None);
        let dir = TempDir::new("fuzz-no-memory");
        dir.write("fuzz/corpus/plain/a.bin", "anything");
        let (passed, out) = run_fuzz(&dir, &[&PLAIN], settings(0, 0));
        assert!(passed);
        assert_eq!(
            out.lines().nth(1),
            Some(
                "fuzz-smoke: the memory limit isn't checked on this OS: peak memory is read \
                 from /proc/self/status, which only Linux has"
            )
        );
    }

    #[test]
    fn a_finding_with_no_input_is_reported_without_a_file() {
        let dir = TempDir::new("fuzz-record-none");
        let finding = Finding {
            kind: Kind::Memory,
            input: None,
            message: "peak memory reached 3000 MB, over the limit of 2048 MB".to_owned(),
        };
        assert_eq!(
            record(dir.path(), "plain", finding).to_string(),
            "plain: peak memory reached 3000 MB, over the limit of 2048 MB; no input was \
             running, so none was saved"
        );
        assert!(!dir.path().join("fuzz").exists());
    }

    #[test]
    fn a_finding_that_cant_be_saved_is_still_reported() {
        let dir = TempDir::new("fuzz-record-fails");
        // A file where the crashes folder should be, so creating the folder fails.
        dir.write("fuzz/crashes", "");
        let finding = Finding {
            kind: Kind::Panic,
            input: Some(b"input".to_vec()),
            message: "the target panicked: boom".to_owned(),
        };
        let line = record(dir.path(), "plain", finding).to_string();
        let prefix =
            "plain: the target panicked: boom; can't save the input under fuzz/crashes/plain/: ";
        assert!(line.starts_with(prefix), "{line}");
    }

    #[test]
    fn replay_reports_a_file_it_cannot_read() {
        let dir = TempDir::new("fuzz-replay-missing");
        let path = dir.path().join("missing.bin");
        let os_message = fs::read(&path).unwrap_err().to_string();
        let (passed, out) = run_replay(dir.path(), &PLAIN, &path, settings(0, 0));
        assert!(!passed);
        let shown = path.to_string_lossy();
        assert_eq!(
            out,
            format!(
                "plain: replaying {shown}\n{MEMORY_NOTE}\
                 {shown}: can't read the file: {os_message}\nfuzz-smoke: 1 problem\n"
            )
        );
    }

    #[test]
    fn replay_of_a_fine_input_passes() {
        let dir = TempDir::new("fuzz-replay-fine");
        dir.write("input.bin", "FUZz");
        let path = dir.path().join("input.bin");
        let (passed, out) = run_replay(dir.path(), &PLANTED, &path, settings(0, 0));
        assert!(passed);
        let shown = path.to_string_lossy();
        assert_eq!(
            out,
            format!("planted: replaying {shown}\n{MEMORY_NOTE}fuzz-smoke: ok\n")
        );
    }

    /// Runs `fuzz-smoke --target varint --replay <file>` on the workspace at `root`.
    fn replay_varint(root: &Path, file: &str) -> (bool, String) {
        let options = options(&["--target", "varint", "--replay", file]).unwrap();
        let mut out = Vec::new();
        let passed = run(root, &options, &mut out).unwrap();
        (passed, String::from_utf8(out).unwrap())
    }

    // The tests run in the `xtask` folder, which has no `fuzz/` folder of its own.
    #[test]
    fn replay_reads_a_relative_path_under_the_workspace_root() {
        let dir = TempDir::new("fuzz-replay-root");
        dir.write("fuzz/crashes/varint/input.bin", "\u{1}");
        let (passed, out) = replay_varint(dir.path(), "fuzz/crashes/varint/input.bin");
        assert_eq!(
            out,
            format!(
                "varint: replaying fuzz/crashes/varint/input.bin\n{MEMORY_NOTE}fuzz-smoke: ok\n"
            )
        );
        assert!(passed);
    }

    // The tests run in the `xtask` folder, so `Cargo.toml` names its manifest there, which
    // `planted` accepts because it doesn't start with `FUZZ`. The same path under the
    // workspace root holds an input that `planted` panics on.
    #[test]
    fn replay_reads_a_relative_path_from_the_current_folder_first() {
        let dir = TempDir::new("fuzz-replay-here");
        dir.write("Cargo.toml", "FUZZ");
        let (passed, out) = run_replay(
            dir.path(),
            &PLANTED,
            Path::new("Cargo.toml"),
            settings(0, 0),
        );
        assert_eq!(
            out,
            format!("planted: replaying Cargo.toml\n{MEMORY_NOTE}fuzz-smoke: ok\n")
        );
        assert!(passed);
    }

    #[test]
    fn replay_names_a_relative_path_found_in_neither_folder_as_given() {
        let dir = TempDir::new("fuzz-replay-nowhere");
        let file = "fuzz/crashes/varint/gone.bin";
        let os_message = fs::read(dir.path().join(file)).unwrap_err().to_string();
        let (passed, out) = replay_varint(dir.path(), file);
        assert_eq!(
            out,
            format!(
                "varint: replaying {file}\n{MEMORY_NOTE}{file}: can't read the file: \
                 {os_message}\nfuzz-smoke: 1 problem\n"
            )
        );
        assert!(!passed);
    }

    #[test]
    fn load_corpus_reads_files_in_name_order_and_skips_hidden_ones() {
        let dir = TempDir::new("fuzz-load");
        dir.write("fuzz/corpus/plain/b.bin", "second");
        dir.write("fuzz/corpus/plain/a.bin", "first");
        dir.write("fuzz/corpus/plain/c", "");
        dir.write("fuzz/corpus/plain/.DS_Store", "hidden");
        assert_eq!(
            load_corpus(dir.path(), "plain").unwrap(),
            [b"first".to_vec(), b"second".to_vec(), Vec::new()]
        );
    }

    #[test]
    fn load_corpus_reports_a_missing_folder_and_subfolders() {
        let dir = TempDir::new("fuzz-load-bad");
        let missing = load_corpus(dir.path(), "plain").unwrap_err();
        assert_eq!(missing.len(), 1);
        assert!(
            missing[0]
                .to_string()
                .starts_with("fuzz/corpus/plain: can't list the folder: "),
            "{missing:?}"
        );
        dir.write("fuzz/corpus/plain/nested/a.bin", "");
        dir.write("fuzz/corpus/plain/a.bin", "");
        let lines: Vec<String> = load_corpus(dir.path(), "plain")
            .unwrap_err()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            lines,
            ["fuzz/corpus/plain/nested: isn't a regular file, and a corpus holds only files"]
        );
    }

    #[test]
    fn a_target_without_a_corpus_fails_and_the_rest_still_run() {
        let dir = TempDir::new("fuzz-no-corpus");
        dir.write("fuzz/corpus/plain/a.bin", "anything");
        let (passed, out) = run_fuzz(&dir, &[&PLANTED, &PLAIN], settings(0, 0));
        assert!(!passed);
        let lines = run_lines(&out);
        assert_eq!(lines.len(), 4, "{out}");
        assert_eq!(
            summary_parts(lines[1]),
            ("plain: 1 corpus input and 0 mutated inputs", "0 failures")
        );
        assert!(lines[2].starts_with("fuzz/corpus/planted: can't list the folder: "));
        assert_eq!(lines[3], "fuzz-smoke: 1 problem");
    }

    #[test]
    fn summary_counts_inputs_and_failures() {
        let mut outcome = Outcome {
            replayed: 1,
            mutated: 1,
            elapsed: Duration::from_millis(1_250),
            finding: None,
        };
        assert_eq!(
            summary("varint", &outcome),
            "varint: 1 corpus input and 1 mutated input in 1.2 s, 0 failures"
        );
        outcome.replayed = 23;
        outcome.mutated = 41_000_000;
        outcome.finding = Some(Finding {
            kind: Kind::Panic,
            input: Some(Vec::new()),
            message: String::new(),
        });
        assert_eq!(
            summary("varint", &outcome),
            "varint: 23 corpus inputs and 41000000 mutated inputs in 1.2 s, 1 failure"
        );
    }

    #[test]
    fn panic_messages_become_one_line() {
        let text: Box<dyn std::any::Any + Send> = Box::new("plain text");
        assert_eq!(panic_message(text.as_ref()), "plain text");
        let formatted: Box<dyn std::any::Any + Send> =
            Box::new("assertion failed\n  left: 1\n right: 2".to_owned());
        assert_eq!(
            panic_message(formatted.as_ref()),
            "assertion failed left: 1 right: 2"
        );
        let other: Box<dyn std::any::Any + Send> = Box::new(7_u32);
        assert_eq!(
            panic_message(other.as_ref()),
            "a panic whose payload isn't text"
        );
        assert_eq!(one_line("\n a \n\n b \n"), "a b");
    }

    #[test]
    fn parse_peak_reads_vm_hwm_in_bytes() {
        let status = "Name:\txtask\nVmPeak:\t  999 kB\nVmHWM:\t    4096 kB\nVmRSS:\t 100 kB\n";
        assert_eq!(parse_peak(status), Some(4096 * 1024));
        assert_eq!(parse_peak("VmRSS:\t100 kB\n"), None);
        assert_eq!(parse_peak("VmHWM:\t100 MB\n"), None);
        assert_eq!(parse_peak("VmHWM:\tlots kB\n"), None);
        assert_eq!(parse_peak(&format!("VmHWM:\t{} kB\n", u64::MAX)), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn peak_memory_is_read_on_linux() {
        let peak = super::peak_memory().unwrap().unwrap();
        assert!(peak > MB, "{peak}");
    }

    fn options(args: &[&str]) -> Result<Options, Error> {
        let mut args = Args::new(args.iter().copied());
        let options = Options::take(&mut args)?;
        assert_eq!(args.finish().unwrap(), Vec::<String>::new());
        Ok(options)
    }

    #[test]
    fn options_have_defaults() {
        assert_eq!(
            options(&[]).unwrap(),
            Options {
                mode: Mode::Fuzz {
                    target: None,
                    secs: 60,
                    seed: 0
                },
                timeout_ms: 1_000,
                max_rss_mb: 2_048,
            }
        );
    }

    #[test]
    fn options_take_every_value() {
        let fuzz = [
            "--target",
            "varint",
            "--secs",
            "5",
            "--seed=7",
            "--timeout-ms",
            "250",
            "--max-rss-mb",
            "512",
        ];
        assert_eq!(
            options(&fuzz).unwrap(),
            Options {
                mode: Mode::Fuzz {
                    target: Some("varint".to_owned()),
                    secs: 5,
                    seed: 7
                },
                timeout_ms: 250,
                max_rss_mb: 512,
            }
        );
        let replay = [
            "--target",
            "varint",
            "--replay",
            "fuzz/crashes/varint/a.bin",
        ];
        assert_eq!(
            options(&replay).unwrap().mode,
            Mode::Replay {
                target: "varint".to_owned(),
                file: PathBuf::from("fuzz/crashes/varint/a.bin")
            }
        );
    }

    #[test]
    fn options_reject_zero_limits() {
        for option in ["--timeout-ms", "--max-rss-mb"] {
            let error = options(&[option, "0"]).unwrap_err();
            assert!(
                matches!(
                    &error,
                    Error::Args(ArgsError::InvalidValue { option: name, value })
                        if name == option && value == "0"
                ),
                "{error:?}"
            );
        }
        assert!(matches!(
            options(&["--secs", "soon"]),
            Err(Error::Args(ArgsError::InvalidValue { .. }))
        ));
    }

    #[test]
    fn replay_needs_a_target_and_takes_no_secs_or_seed() {
        assert!(matches!(
            options(&["--replay", "a.bin"]),
            Err(Error::ReplayNeedsTarget)
        ));
        for option in ["--secs", "--seed"] {
            let args = ["--target", "varint", "--replay", "a.bin", option, "1"];
            assert!(
                matches!(options(&args), Err(Error::NotWithReplay { option: name }) if name == option),
                "{option}"
            );
        }
    }

    #[test]
    fn run_rejects_an_unknown_target() {
        let dir = TempDir::new("fuzz-unknown");
        for args in [
            &["--target", "nope"][..],
            &["--target", "nope", "--replay", "a.bin"],
        ] {
            let mut out = Vec::new();
            let error = run(dir.path(), &options(args).unwrap(), &mut out).unwrap_err();
            assert!(
                matches!(&error, Error::UnknownTarget { name } if name == "nope"),
                "{error:?}"
            );
            assert_eq!(out, b"");
        }
    }

    #[test]
    fn run_fuzzes_the_registered_target() {
        let mut out = Vec::new();
        let options = options(&["--target", "varint", "--secs", "0"]).unwrap();
        assert!(run(&crate::workspace::root(), &options, &mut out).unwrap());
        let out = String::from_utf8(out).unwrap();
        let lines = run_lines(&out);
        assert_eq!(
            lines[0],
            "fuzz-smoke: seed 0, 0 s per target, timeout 1000 ms, memory limit 2048 MB"
        );
        assert_eq!(
            summary_parts(lines[lines.len() - 2]),
            (
                "varint: 23 corpus inputs and 0 mutated inputs",
                "0 failures"
            )
        );
        assert_eq!(lines[lines.len() - 1], "fuzz-smoke: ok");
    }
}
