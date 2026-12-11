# Subsystem: `hardshell-bench`

`hardshell-bench` measures hardshellDB's speed and size and turns the budgets in
`docs/00-overview.md` into checks that fail. It holds a small benchmark harness, written here with
no third-party crates, the benchmarks themselves, a stored baseline of past results for each
machine, and the code that compares a run with the budgets and the baseline. `cargo xtask bench
[filter]` (`subsystems/xtask.md`) builds and runs it. It guarantees that a budget missed on the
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

Built in M0.7 as described here, in `bench/src/harness.rs`. A benchmark is a `Bench` registered by
name in `BENCHES` (`bench/src/benches.rs`), such as `crc32c/4k`: an area, a slash, and what it
measures. Its setup step builds the workload, and its time isn't counted. The harness:

1. **Warms up**: runs the operation until 1 s has passed, so caches, the buffer pool, and the CPU's
   clock speed settle.
2. **Measures**, in one of two modes:
   - **latency**: times each operation with `std::time::Instant` and records it in a histogram
     with buckets 1% apart, from which it reads the median and p99 of each repetition. A latency
     benchmark reports two metrics, `median_ns` and `p99_ns`. A run measures the timer's own
     cost once, as the median time between two readings of the clock, and prints it above the
     results, so a reader can tell when it is a large part of a number.
   - **throughput**: runs the operation for at least 3 s and divides the work done by the time.
     Each operation returns how much work it did in the benchmark's unit, so the one metric is a
     rate such as `bytes_per_s` or `values_per_s`. A throughput benchmark has no p99, because it
     times the whole repetition rather than each operation.
3. **Repeats** the measurement 5 times and reports, for each metric, the median of the
   repetitions. Repeating, and taking the median, keeps one disturbed repetition, such as one
   interrupted by another program, from deciding the result.
4. **Estimates noise** with the median absolute deviation (MAD) of the repetitions: the median
   distance of each repetition from their median. If the MAD of the benchmark's first metric
   (`median_ns`, or the rate) is more than 5% of its median, the harness measures again, up to 3
   more times, and marks the result `noisy` if it stays that way. Outliers are reported, never
   dropped: a p99 exists to show the slow cases.

Every workload draws its keys and values from a `Pcg32` (`subsystems/core.md`) with the fixed seed
0, and a stream chosen by the CRC-32C of the benchmark's name, so each benchmark gets numbers of
its own and adding a benchmark changes no other. Benchmarks build in Cargo's `bench` profile, which
inherits the release settings, including overflow checks (ADR-0006).

`cargo xtask bench` also adds one flag to rustc's, `-C llvm-args=-align-loops=64`, which makes LLVM
start every loop on a 64-byte boundary. A CPU fetches and caches instructions in aligned blocks, so
the speed of a tight loop depends on how its instructions fall across block boundaries, and that
depends on everything the linker placed before it. Without the flag, a change to code that no
benchmark runs moved `varint/encode` by 13–20% in M0.7, past the 10% that counts as a regression.
With it, the same two builds measured within 2% of each other. The flag costs a little padding
before each loop, and it makes tight-loop results differ from a plain release build's, by up to
13% either way in M0.7's runs, so the results compare benchmark builds with each other, not with
the release binary.

The types, as the code settled them:

```rust
pub struct Bench {
    pub name: &'static str,
    pub mode: Mode,
    pub setup: fn(&Context) -> Result<Box<dyn Workload>, BenchError>,
}

pub enum Mode { Latency, Throughput(Unit) }

pub trait Workload {
    /// Runs one operation, and returns how much it did: the bytes or values a throughput
    /// benchmark counts, or 1 for a latency benchmark.
    fn run_once(&mut self) -> Result<u64, BenchError>;
}

pub struct Measurement {
    pub bench: &'static str,
    pub metrics: Vec<Metric>, // `median_ns` and `p99_ns`, or one rate
    pub noisy: bool,
}

pub struct Metric {
    pub name: &'static str,
    pub estimate: Estimate, // the median of the repetitions, and their MAD
    pub better: Better,     // Lower for times, Higher for rates
}
```

M0.7 adds the first benchmarks, which measure costs the design accepts and the time the durable
commit budget is stated against:

| Benchmark | Mode | What one operation does |
| :- | :- | :- |
| `crc32c/4k` | throughput, `bytes_per_s` | Computes the CRC-32C of a random 4 KiB page (ADR-0014) |
| `varint/encode` | throughput, `values_per_s` | Encodes 4,096 values whose encoded lengths are spread evenly over 1–10 bytes |
| `varint/decode` | throughput, `values_per_s` | Decodes the same 4,096 values |
| `overflow/checked-sum` | throughput, `values_per_s` | Adds 4,096 values below 2³² with `+`, which checks for overflow in this profile (ADR-0006) |
| `overflow/wrapping-sum` | throughput, `values_per_s` | Adds the same values with `wrapping_add`, which doesn't; the ratio of the two is what the checks cost in a tight loop |
| `device/fdatasync-4k` | latency | Overwrites the first 4 KiB of a file in the data folder and calls `sync_data`, which is `fdatasync` on Linux |

## Running it

`cargo xtask bench [filter]` (`subsystems/xtask.md`) runs `cargo bench --locked --package
hardshell-bench --bench main --target-dir target/bench` with the loop alignment above, which builds
the runner (`bench/benches/main.rs`, a Cargo bench target with `harness = false`) and passes it the
options. Without a filter it runs every benchmark; with one, only those whose names contain it. A
`cargo bench` typed by hand builds without the alignment, so its results don't compare with the
baseline. Its options:

| Option | What it does |
| :- | :- |
| (none) | Measures, compares each result with the baseline, and checks the budgets |
| `--save-baseline` | Measures, and writes the results into this machine's baseline file. Results of benchmarks the run skipped stay as they were |
| `--smoke` | Runs each benchmark's setup and one operation, without timing them, so CI can check that every benchmark still works (M0.8) |
| `--machine` | Prints the machine description and stops |
| `--data-dir <dir>` | Where benchmarks write their files; `target/bench-data` by default |

A run prints the machine, the baseline it compares with, and the timer's cost, then one row per
benchmark and metric with the result, its noise, the baseline's value, the change, and a verdict:
`ok`, `slower`, `new` (no baseline line), or `noisy`. Then it prints how many budgets were met,
missed, and not measured, one line per problem, and `bench: ok` or the number of problems. It exits
with status 0 when there is no problem, 1 when a result is slower than its baseline, a budget is
missed, or the run fails (a benchmark's file can't be written, say), and 2 when the command line
is wrong.

Run benchmarks, and above all save a baseline, on an idle machine that has cooled down, not right
after `cargo --locked xtask ci` or another long build. A laptop CPU slows down while it is hot,
and the noise estimate sees only the variation inside one run. In M0.7 the `overflow` benchmarks
ran 12–13% slower right after the full gate than the same binary did a few minutes later.

## The reference machine

Built in M0.7. `cargo xtask bench --machine` prints a description of the machine it runs on: the
CPU model and its core and thread counts, the RAM, the storage device's model and the file system
of the data folder, the OS and its version, and the `rustc` version. On Linux it reads these from
`/proc` and `/sys`, and follows the data folder's device through partitions and device-mapper
layers (such as encryption and LVM) down to the disk. On macOS and Windows it knows only the OS and
`rustc`, so the machine has no ID: it has no baseline, and the budgets aren't checked.

The machine ID joins the CPU model, the core and thread counts, and the RAM rounded up to whole
gibibytes (GiB, 2³⁰ bytes). The model drops the `(R)` and `(TM)` marks and the clock speed, and
keeps its letters and digits in lowercase, joined by `-`. The reference machine named in
`docs/00-overview.md` (an Intel Core i7-11800H laptop with 16 GB of RAM on Linux) has the ID
`11th-gen-intel-core-i7-11800h-8c16t-16gib`, and M0.7 recorded its full description there. A run
whose machine ID matches checks the budgets; any other run skips them and says so.

## The baseline

Built in M0.7. Each machine has a baseline file, `bench/baseline/<machine-id>.txt`, with one line
per benchmark and metric: the benchmark, the metric, the median, and the MAD.

```text
# machine: <CPU model>, <cores> cores, <threads> threads, <RAM>; recorded <date> at <commit>
# benchmark  metric  median  mad
crc32c/4k                bytes_per_s    2307584250.0009456 6001263.309868813
device/fdatasync-4k      median_ns      3720907.180490194 36840.66515337024
```

A run fails a benchmark that is more than 10% worse than its baseline, when the difference is also
larger than three times the combined noise estimate, so noise alone doesn't fail a run. The
combined noise is the square root of the sum of the two MADs squared. A benchmark without a
baseline line, or one marked `noisy`, is reported but doesn't fail. `cargo xtask bench
--save-baseline` writes a new baseline; a commit that changes a baseline says why, and never raises
it to hide a regression (`testing.md`). The date in the header is in UTC, from
`hardshell_core::time`, and the commit is what `git describe --always --dirty` names.

CI runners vary too much for timing checks, so CI runs every benchmark once in a short mode that
checks it still works, without comparing times (M0.8). Timing checks run on the reference machine.

## Budgets as benchmarks

Each budget in `docs/00-overview.md` has one benchmark that fails the run when it is missed on the
reference machine. The task in the last column adds the benchmark, because it builds the path
the benchmark exercises; until then, the budget has nothing to measure, and a run reports it as
not measured. `BUDGETS` in `bench/src/budgets.rs` holds each limit as M0.7 built it, against a
benchmark name and a metric, so the task that adds a benchmark uses the name and metric below.

| Budget | Benchmark | How it is measured | Fails when | Added by |
| :- | :- | :- | :- | :- |
| Point lookup | `lookup/pk-warm` | Latency of a prepared `SELECT … WHERE id = $1` through `hardshellite`, on a 1,000,000-row table cached in full, with random IDs | `median_ns` > 5 µs, or `p99_ns` > 20 µs | M6.6 |
| Read scaling | `lookup/pk-warm-8t` and `lookup/pk-warm-1t` | Throughput of the same lookups from 8 threads, each with its own connection, divided by 1 thread's | ratio of `lookups_per_s` < 6 | M6.6 |
| Bulk load | `load/1m-rows` | One transaction that inserts 1,000,000 rows of `(BIGINT, TEXT, DOUBLE PRECISION)` with 32-byte text values | `median_ns` > 3 s | M6.6 |
| Durable commit | `commit/autocommit-insert` and `device/fdatasync-4k` | Latency of a one-row autocommit `INSERT` with `durability = Full`, against the latency of writing 4 KiB and calling `sync_data` on the same device | ratio of `median_ns` > 1.5 | M6.6 (`device/fdatasync-4k`: M0.7) |
| Full scan | `scan/count-filter` | Throughput of `SELECT count(*) FROM t WHERE x > $1` on a warm 3-column table of 10,000,000 rows | `rows_per_s` < 5,000,000 | M6.6 |
| Open | `open/10gib-clean` | Time to open a cleanly closed 10 GiB database, built once in the benchmark data directory and reused | `median_ns` > 50 ms | M6.6 |
| Footprint | `size/embed` | Size difference between two stripped release builds of a small program: one that opens a database and runs a query, and one that does nothing. Neither mode measures a size, so M6.6 must add a way to report one | `bytes` > 3,000,000 | M6.6 |
| Recovery | `recovery/default-wal` | A child process commits until the WAL holds `wal_autocheckpoint` of frames and is killed with `Child::kill`; then the time to reopen | `median_ns` > 200 ms | M6.8 |
| Server throughput | `server/simple-read` | Single-row reads by primary key from 4 connections over loopback, using `hardshell-wire`'s codec as the client; reads per second divided by the server process's CPU time per second, read from `/proc` on Linux | `reads_per_cpu_s` < 20,000 | M11.5 |

The open benchmark needs about 11 GiB of free disk space; `--data-dir` chooses where it builds its
database.

Lower-level benchmarks find where time goes, without budgets of their own: `crc32c/4k`, the two
`varint/` and the two `overflow/` benchmarks (M0.7), `pager/hit` (M1.5), `btree/insert` and
`btree/lookup` (M3.2), and `commit/page-level` (M2.3).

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
| 1 | `tests/budgets.rs`: feeds fixed measurements to the budget check and expects each limit to fail slightly outside it and pass slightly within it and exactly at it, with the margin in the message, and a budget without its benchmarks to be not measured; `tests/machine.rs`: the reference machine checks every budget; `run::tests`: each missed limit is a problem that fails the run | M0.7 |
| 2 | `stats::tests`: median, MAD, and the histogram's quantiles on known samples; `tests/baseline.rs`: a time or rate 10.1% worse fails, 9.9% worse passes, a large but noisy difference passes, and the baseline file reads back exactly; `run::tests`: a result far slower than its baseline fails a whole run | M0.7 |
| 3 | `tests/machine.rs`: another machine, and a machine without an ID, skip the budgets even when their measurements would miss them | M0.7 |
| 4 | `tests/workloads.rs`: each workload generator, run twice with one seed, yields equal data, and the first bytes of `crc32c/4k`'s page are pinned | M0.7 |
| 5 | The CI job that runs `cargo xtask bench --smoke`; until then, `benches::tests` runs every benchmark in the short mode on the machine running the tests | M0.8 |
