# Subsystem: `hardshell-bench`

`hardshell-bench` will measure hardshellDB's speed and size and turn the budgets in
`docs/00-overview.md` into checks that fail. It will hold a small benchmark harness, written here
with no third-party crates, the benchmarks themselves, a stored baseline of past results for each
machine, and the code that compares a run with the budgets and the baseline. `cargo xtask bench
[filter]` (`subsystems/xtask.md`) builds and runs it. It will guarantee that a budget missed on the
reference machine fails the run, that a regression against the stored baseline fails the run, and
that every workload is generated from a fixed seed, so two runs measure the same work. ADR-0004
(first-party dependencies only) rules out crates such as `criterion`, and ADR-0006 (safety over
speed) and ADR-0014 (software CRC-32C) name costs that these benchmarks measure.

## Why a harness of our own, and why budgets fail the build

A benchmark that only prints a number doesn't stop a slowdown; `testing.md` asks for a check that
fails. The budgets are stated for one reference machine, so the harness must know which machine
it is on, check budgets only there, and still catch regressions everywhere else by comparing each
machine with its own earlier results.

The statistics needed are few: the median and the 99th percentile (p99) of latencies, the median
throughput of repeated runs, and a noise estimate. Writing them here costs a few hundred lines and
avoids a dependency tree.

## The harness

Planned in M0.7. A benchmark is a function registered by name, such as `lookup/pk-warm`, with a
setup step whose time isn't counted. The harness:

1. **Warms up**: runs the operation until 1 s has passed, so caches, the buffer pool, and the CPU's
   clock speed settle.
2. **Measures**, in one of two modes:
   - **latency**: times each operation with `std::time::Instant` and records it in a histogram
     with buckets 1% apart, from which it reads the median and p99. The timer's own cost is
     measured at startup and reported next to each latency result, so a reader can tell when it
     is a large part of the number.
   - **throughput**: runs the operation for at least 3 s and divides the count by the time.
3. **Repeats** the measurement 5 times and reports the median of the repetitions. Repeating, and
   taking the median, keeps one disturbed repetition, such as one interrupted by another program,
   from deciding the result.
4. **Estimates noise** with the median absolute deviation (MAD) of the repetitions: the median
   distance of each repetition from their median. If the MAD is more than 5% of the median, the
   harness runs the benchmark again, up to 3 times, and marks the result `noisy` if it stays
   that way. Outliers are reported, never dropped: a p99 exists to show the slow cases.

Every workload draws its keys and values from a seeded `Pcg32` (`subsystems/core.md`). Benchmarks
build in Cargo's `bench` profile, which inherits the release settings, including overflow checks
(ADR-0006).

Planned in M0.7; the code settles the details.

```rust
pub struct Bench {
    pub name: &'static str,
    pub mode: Mode,
    pub setup: fn(&mut Context) -> Result<Box<dyn Workload>, BenchError>,
}

pub enum Mode { Latency, Throughput }

pub trait Workload {
    /// Runs one operation; the harness times it.
    fn run_once(&mut self) -> Result<(), BenchError>;
}

pub struct Measurement {
    pub median: f64,
    pub p99: Option<f64>,
    pub unit: Unit,
    pub mad: f64,
    pub noisy: bool,
}
```

## The reference machine

Planned in M0.7. `cargo xtask bench --machine` prints a description of the machine it runs on: the
CPU model and its core and thread counts, the RAM, the storage device's model and the file system
of the benchmark's data directory, the OS and its version, and the `rustc` version. On Linux it
reads these from `/proc` and `/sys`. Its CPU model, core count, and RAM form a machine ID.

M0.7 runs it on the reference machine named in `docs/00-overview.md` (an Intel Core i7-11800H
laptop with 16 GB of RAM on Linux), and records the full description there, as the overview
says. A run whose machine ID matches checks the budgets; any other run skips them and says so.

## The baseline

Planned in M0.7. Each machine has a baseline file, `bench/baseline/<machine-id>.txt`, with one line
per benchmark and metric:

```text
# machine: <CPU model>, <threads> threads, <RAM>; recorded <date> at <commit>
lookup/pk-warm  median_ns  <value>
lookup/pk-warm  p99_ns     <value>
scan/count-filter  rows_per_s  <value>
```
 A run fails a benchmark that is
more than 10% worse than its baseline, when the difference is also larger than three times the
combined noise estimate, so noise alone doesn't fail a run. A benchmark without a baseline line,
or one marked `noisy`, is reported but doesn't fail. `cargo xtask bench --save-baseline` writes a
new baseline; a commit that changes a baseline says why, and never raises it to hide a regression
(`testing.md`).

CI runners vary too much for timing checks, so CI runs every benchmark once in a short mode that
checks it still works, without comparing times (M0.8). Timing checks run on the reference machine.

## Budgets as benchmarks

Each budget in `docs/00-overview.md` has one benchmark that fails the run when it is missed on the
reference machine. The task in the last column adds the benchmark, because it builds the path
the benchmark exercises; until then, the budget has nothing to measure.

| Budget | Benchmark | How it is measured | Fails when | Added by |
| :- | :- | :- | :- | :- |
| Point lookup | `lookup/pk-warm` | Latency of a prepared `SELECT … WHERE id = $1` through `hardshellite`, on a 1,000,000-row table cached in full, with random IDs | median > 5 µs, or p99 > 20 µs | M6.6 |
| Read scaling | `lookup/pk-warm-8t` | Throughput of the same lookups from 8 threads, each with its own connection, divided by 1 thread's | ratio < 6 | M6.6 |
| Bulk load | `load/1m-rows` | One transaction that inserts 1,000,000 rows of `(BIGINT, TEXT, DOUBLE PRECISION)` with 32-byte text values | time > 3 s | M6.6 |
| Durable commit | `commit/autocommit-insert` and `device/fdatasync-4k` | Latency of a one-row autocommit `INSERT` with `durability = Full`, against the latency of writing 4 KiB and calling `sync_data` on the same device | ratio of medians > 1.5 | M6.6 |
| Full scan | `scan/count-filter` | Throughput of `SELECT count(*) FROM t WHERE x > $1` on a warm 3-column table of 10,000,000 rows | < 5,000,000 rows/s | M6.6 |
| Open | `open/10gib-clean` | Time to open a cleanly closed 10 GiB database, built once in the benchmark data directory and reused | time > 50 ms | M6.6 |
| Footprint | `size/embed` | Size difference between two stripped release builds of a small program: one that opens a database and runs a query, and one that does nothing | > 3 MB | M6.6 |
| Recovery | `recovery/default-wal` | A child process commits until the WAL holds `wal_autocheckpoint` of frames and is killed with `Child::kill`; then the time to reopen | time > 200 ms | M6.8 |
| Server throughput | `server/simple-read` | Single-row reads by primary key from 4 connections over loopback, using `hardshell-wire`'s codec as the client; reads per second divided by the server process's CPU time per second, read from `/proc` on Linux | < 20,000 reads/s per core | M11.5 |

The open benchmark needs about 11 GiB of free disk space; `--data-dir` chooses where it builds its
database.

Lower-level benchmarks find where time goes, without budgets of their own: `crc32c/4k` (M0.7),
`pager/hit` (M1.5), `btree/insert` and `btree/lookup` (M3.2), and `commit/page-level` (M2.3).

## The performance pass and write scaling

- **Performance pass (M9.7).** On the reference machine, run every benchmark, check every budget,
  and record each number with the commit as evidence in the M9 gate. A budget that still fails
  needs a fix or an accepted ADR that changes it. The pass also measures the cost of ADR-0006's
  choices once, by building with overflow checks off and comparing, and reports it without
  changing the build.
- **Write scaling (M13.7).** After concurrent writers land, `write/concurrent-n` measures commit
  throughput and the rate of `40001` (`serialization_failure`) aborts for 1, 2, 4, and 8 writers,
  on separate keys and on one hot key. No budget exists yet; M13.7 proposes one from the
  measurements, for the user to set.

## Invariants

1. On the reference machine, every budget whose benchmark exists is checked, and a missed budget
   makes `cargo xtask bench` exit with a failure.
2. A result more than 10% worse than the baseline, by more than three times the noise estimate,
   fails the run; a result within either bound passes.
3. On a machine other than the reference machine, no budget is checked.
4. The same seed generates the same workload on every run and every machine.
5. Every benchmark runs, in the short mode, on all six targets in CI.

## Tests

| Invariant | Test | Task |
| :- | :- | :- |
| 1 | `tests/budgets.rs`: feeds fixed measurements to the budget check and expects a failure slightly over each budget and a pass slightly under it | M0.7 |
| 2 | `stats::tests`: median, p99, and MAD on known samples; `tests/baseline.rs`: a result 10.1% worse fails, 9.9% worse passes, and a large but noisy difference passes; the baseline file's parser and writer round-trip | M0.7 |
| 3 | `tests/machine.rs`: a machine description that doesn't match the reference skips budgets | M0.7 |
| 4 | `tests/workloads.rs`: each workload generator, run twice with one seed, yields equal data | M0.7 |
| 5 | The CI job that runs `cargo xtask bench --smoke` | M0.8 |
