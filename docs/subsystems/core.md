# Subsystem: `hardshell-core`

`hardshell-core` is layer 0 of the workspace: the small pieces every other crate needs and that
depend on nothing but `std` and `nadir-core`. It holds the error conventions and SQLSTATE codes
(M0.2), the CRC-32C checksum and variable-length integers (M0.3), and the logging hook that
library crates report through, with thin wrappers over `nadir-core` for random numbers, property
tests, and argument parsing (M0.4), and a wrapper for UTC dates (M0.7). A CSV codec comes in
M8.1. Its checksum and varint decoder never panic on input, and their formats
never change once a file uses them. The logging hook lets library crates report diagnostics
without printing. ADR-0004 (first-party dependencies only, with `nadir-core` 0.4 behind wrapper
modules) and ADR-0006 (safety over speed, including keyed hashing of user data) shaped it, and
ADR-0014 (CRC-32C on every page and frame) fixes its checksum.

## Why one small foundation crate

Every crate maps its errors to SQLSTATE codes, every on-disk format needs the same checksum, and
every test needs the same seeded random numbers. Putting these in one crate at the bottom of the
dependency matrix (`docs/01-architecture.md`) means no crate has to depend sideways on another to
get them, and the formats exist in exactly one place.

The wrappers over `nadir-core` exist so that `nadir-core` appears in one crate only. If version
0.5 changes its API, or a better first-party crate appears, the change touches `hardshell-core`
and nothing else (ADR-0004). Two parts of `nadir-core` are deliberately not used:

- **Its CRC-32** uses the IEEE 802.3 polynomial, the checksum of PNG and zlib. hardshellDB's page
  and WAL formats use CRC-32C (the Castagnoli polynomial), which detects more error patterns in
  the data lengths a database writes and is what other storage systems use (ADR-0014). The two
  give different values, so they can't be swapped.
- **Its `FastHashMap`** hashes with no secret key. A hash join or `GROUP BY` over values an
  attacker chooses could then put every value in one bucket, turning a linear-time operation
  into a quadratic one (hash flooding). Hash tables over user data use std's `RandomState`,
  whose keys are random for each process (ADR-0006).

## Errors and SQLSTATE codes

Built in M0.2. Every crate has one error enum that implements `Display` and `std::error::Error`,
and every variant maps to one PostgreSQL SQLSTATE code: the five-character code that PostgreSQL
clients use to tell errors apart, such as `XX001` (`data_corrupted`). `hardshell-core` defines
the code type, a constant for each code the project uses, and the trait every error implements.
Both are at the crate root, as `hardshell_core::SqlState` and `hardshell_core::SqlError`.

Built in M0.2 as sketched here; the API reference generated from the code is authoritative.

```rust
/// A five-character SQLSTATE code, such as `XX001`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SqlState(&'static str);

impl SqlState {
    pub const DATA_CORRUPTED: SqlState = SqlState::new("XX001");
    pub const IO_ERROR: SqlState = SqlState::new("58030");
    pub const FEATURE_NOT_SUPPORTED: SqlState = SqlState::new("0A000");
    // … one constant for each code the project uses, named after PostgreSQL's condition name.

    pub const fn as_str(&self) -> &'static str;
}

impl std::fmt::Display for SqlState { /* writes the five characters */ }

/// Implemented by every error enum in the workspace.
pub trait SqlError: std::error::Error {
    fn sqlstate(&self) -> SqlState;
}
```

The code settled these details:

- **The constants are the only values.** The constructor is private, and other crates use the
  constants, so a code can't be misspelled outside `hardshell-core`. It holds 48 codes: every
  code that `docs/` cites, each checked against Table A.1 in Appendix A of PostgreSQL 19.0's
  documentation. A task that needs another code adds it there, with its condition name copied
  from the same table, and in the test's copy of the table.
- **A malformed code fails the build.** The constructor is a `const fn` that panics unless the
  code is five ASCII digits or uppercase letters. Every constant is also listed in an unnamed
  free constant, which Rust always evaluates; an associated constant alone is evaluated only
  where code uses it, so a code that nothing used yet would escape the check.
- **The code is stored as `&'static str`** rather than the sketch's `[u8; 5]`, so `as_str`
  needs no UTF-8 check at run time.

Each error enum follows the rules on `SqlError`'s doc comment. Its `Display` is one line in
lowercase with no trailing period (`rust.md`), with context such as a page number or a byte
position added where an error crosses a layer. A variant that wraps another error returns it as
`source()`, and its own message doesn't repeat the inner message: callers join an error and its
sources with `: `, as in `failed to read page 7: permission denied`. Every variant reports a code
from the constants.

## CRC-32C

Built in M0.3. `crc32c(bytes)` returns the CRC-32C of a slice, and `Crc32c` computes one over
data that arrives in pieces. The implementation is software only, with no `unsafe` and no
CPU-specific instructions (ADR-0005, no `unsafe` code): the slice-by-8 method, which looks up
eight bytes at a time in eight tables of 256 entries each. The tables are computed by a `const
fn` at compile time, so no code runs at startup to build them.

Built in M0.3 as sketched here; the API reference generated from the code is authoritative.

```rust
pub fn crc32c(bytes: &[u8]) -> u32;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Crc32c { /* running state */ }

impl Crc32c {
    pub fn new() -> Self;
    pub fn update(&mut self, bytes: &[u8]);
    pub fn finish(&self) -> u32;
}

impl Default for Crc32c { /* the same as `new` */ }
```

The code settled these details:

- **Both items are at the crate root**, as `hardshell_core::crc32c` and `hardshell_core::Crc32c`.
- **The value is the standard CRC-32C**: the reflected Castagnoli polynomial `0x82F63B78`, an
  initial state of all ones, and a final inversion, so the CRC-32C of no bytes is 0. These are
  the parameters RFC 3720 (iSCSI) uses, and the tests check its examples.
- **`finish` borrows the state**, so a caller can read the CRC of the data so far and keep
  adding to it.
- **Table entry `k`, `b`** is the state that byte `b` leaves after it and `k` zero bytes have
  been processed. The `const fn` computes each entry with the one-bit-at-a-time definition
  rather than by looking up earlier entries, so it needs no `as` conversion to compute an index.

M0.7 measures its throughput on 4 KiB pages; a hardware version is a backlog item whose trigger
is CRC-32C above 10% of a budget benchmark's time (ADR-0014).

## Variable-length integers

Built in M0.3. A varint stores small numbers in fewer bytes. hardshellDB's format is unsigned
LEB128: each byte holds seven bits of the value, least significant group first, and its high bit
says whether another byte follows. A `u64` takes 1 to 10 bytes. Signed values are first mapped
with zigzag encoding (0, −1, 1, −2, … become 0, 1, 2, 3, …), so small negative numbers stay
short.

Decoding is strict, because varints are read from files that may be damaged or hostile. It
rejects, each with its own variant of `VarintError`:

- **truncated** input, where the last byte read still has its continuation bit set;
- **overlong** encodings, which use more bytes than the value needs (such as `0x80 0x00` for 0),
  so each value has exactly one encoding and two encodings of a key never compare differently;
- **overflow**, where a 10th byte carries bits beyond 64.

Built in M0.3 as sketched here, in the module `hardshell_core::varint`; the API reference
generated from the code is authoritative.

```rust
pub const MAX_LEN: usize = 10;

pub fn encode_u64(value: u64, out: &mut Vec<u8>) -> usize;
pub fn decode_u64(input: &[u8]) -> Result<(u64, usize), VarintError>;
pub fn encode_i64(value: i64, out: &mut Vec<u8>) -> usize;
pub fn decode_i64(input: &[u8]) -> Result<(i64, usize), VarintError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VarintError { Truncated, Overlong, Overflow }
```

The code settled these details:

- **The functions live in a module**, `hardshell_core::varint`, because names such as
  `encode_u64` would be unclear at the crate root.
- **`MAX_LEN` is the decoder's limit.** The decoder reads at most 10 bytes, and never past the
  end of its input, whatever the input claims. A 10th byte may hold only bit 63, so any 10th
  byte above `0x01` is an overflow, including one whose continuation bit says an 11th byte
  follows. A 10th byte of `0x00` is overlong, like any last byte of zero after the first.
- **Encoding appends and returns the count**, so a caller can write several fields into one
  buffer. Decoding returns the value and the number of bytes it took, and leaves the bytes after
  it unread, so the caller knows where the next field starts.
- **`VarintError` isn't `#[non_exhaustive]`.** Its three variants cover every way a byte string
  can fail to start with a valid varint, so no variant will be added.
- **The messages** are `varint ends before its last byte`, `varint takes more bytes than its
  value needs`, and `varint goes past 64 bits`. Each error has no source.

Varints appear inside pages, so a `VarintError` maps to `XX001` (`data_corrupted`). Varints
don't keep numeric order when compared as bytes; the order-preserving key encoding is a separate
format in `hardshell-types` (`subsystems/types.md`).

## Logging hook

Built in M0.4. Library crates never print (`rust.md`). They report diagnostics through the
macros in `hardshell_core::log`: `error!`, `warn!`, `info!`, `debug!`, and `trace!`. Each record
carries its level, its target (the module path of the code that logged it), and its message as
`fmt::Arguments`, which is formatted only if a sink receives it.

The hook is silent until the application installs a sink. With no sink, the maximum level is
off, every macro returns after one atomic load, and no argument is evaluated or formatted. An
application installs one sink for the process, with a maximum level; records above that level
are skipped the same way, before formatting.

Built in M0.4 as sketched here; the API reference generated from the code is authoritative.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level { Error, Warn, Info, Debug, Trace }

#[derive(Clone, Copy, Debug)]
pub struct Record<'a> {
    pub level: Level,
    pub target: &'static str,
    pub args: std::fmt::Arguments<'a>,
}

pub trait Sink: Send + Sync {
    fn log(&self, record: &Record<'_>);
}

/// Installs the process's sink, replacing any earlier one.
pub fn set_sink(sink: std::sync::Arc<dyn Sink>, max_level: Level);
/// Removes the sink, which turns logging off.
pub fn remove_sink();
/// Whether a record at `level` would reach the sink.
pub fn enabled(level: Level) -> bool;
/// Sends one record to the sink; the macros call it.
pub fn log(record: &Record<'_>);

/// For the binaries: forwards every record to `nadir-core`'s logger.
pub fn forward_to_nadir(max_level: Level);
```

The code settled these details:

- **Installing and removing are two functions.** The sketch's `set_sink(None, level)` would
  have taken a level that means nothing, so `remove_sink` turns logging off instead.
- **The level is checked twice.** The macros read one atomic, the rank of the sink's maximum
  level (0 when there is no sink), before they evaluate their arguments. `log` then checks the
  record against the level stored with the sink itself, so a sink never receives a record above
  its level, even when another thread installs a new sink between the two checks.
- **No lock is held while a sink runs.** `log` clones the sink's `Arc` under a read lock and
  releases the lock before calling it, so a sink may call `set_sink` or `remove_sink`, and a
  replaced sink is dropped after the lock is released, so its `Drop` may log.
- **`Record` isn't `#[non_exhaustive]`**, because the macros build it in other crates, which
  that attribute forbids. Adding a field would break those crates, so `Record` stays as it is
  until 1.0.

The `hardshell` shell and the `hardshelldb` server call `forward_to_nadir`, which installs a sink
that hands each record to `nadir-core`'s logger. That logger writes each record as a line with
the time in UTC, the level, the target, and the message: to stderr, which it does by default, to
a rotating file once one is opened, and to an in-memory buffer of the last 1,000 lines. Wrappers
for opening the file and choosing whether to write to stderr come with the tasks that need them
(M8.2 and M11.4). `forward_to_nadir` also sets `nadir-core`'s default level to `max_level`;
otherwise its own filter, which starts at `Info`, would drop the debug and trace records this
hook sends.

`nadir-core`'s macros record the module path of the code that calls them, which here would be
`hardshell_core::log`. The sink calls `nadir_core::log::__log` instead, the function those macros
call, which takes the target as an argument, so each record keeps the target of the code that
logged it. `__log` is public but hidden from `nadir-core`'s docs, so a later version could change
it without notice; `tests/log_forward.rs` checks that it still keeps the target.

An application that embeds `hardshellite` can install its own sink instead, forwarding to
whatever logger it uses. Code on hot paths, such as the buffer pool's lookup, doesn't log at all.

## Wrappers over `nadir-core`

Each wrapper exposes only what the workspace uses, under hardshellDB's names, so the rest of the
workspace never names a `nadir-core` type.

| Module | Wraps | Used for | Task |
| :- | :- | :- | :- |
| `rng` | `nadir_core::Pcg32` | Seeded random numbers that are the same on every OS: workloads, fault schedules, fuzzing, and test data. Never for secrets or keys | M0.4 |
| `testing` | `nadir_core::testing::check` and `check_sized` | Property tests: run a check on many generated inputs and report the seed of a failure, so it can be replayed | M0.4 |
| `args` | `nadir_core::cli::Args` | Argument parsing in `hardshell`, `hardshelldb`, and `xtask` | M0.4 |
| `time` | `nadir_core::civil::DateTime` | UTC dates, such as the day a benchmark baseline was saved. SQL dates and times are separate, in `hardshell-types` | M0.7 |

Built in M0.4 as sketched here, and `time` in M0.7; the API reference generated from the code is
authoritative.

```rust
pub mod rng {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Pcg32(/* nadir_core::Pcg32 */);
    impl Pcg32 {
        pub const fn new(seed: u64, stream: u64) -> Self;
        pub fn next_u32(&mut self) -> u32;
        pub fn next_u64(&mut self) -> u64;
        pub fn below(&mut self, bound: u64) -> u64;
        pub fn fill(&mut self, out: &mut [u8]);
    }
}

pub mod testing {
    pub const SEED_VAR: &str = "NADIR_SEED";
    pub const MAX_SIZE: u32 = 100;
    pub fn check<T: Debug>(name: &str, cases: u32,
        generate: impl Fn(&mut Pcg32) -> T, property: impl Fn(&T) -> Result<(), String>);
    pub fn check_sized<T: Debug>(name: &str, cases: u32,
        generate: impl Fn(&mut Pcg32, u32) -> T, property: impl Fn(&T) -> Result<(), String>);
}

pub mod args {
    #[derive(Clone, Debug)]
    pub struct Args(/* nadir_core::cli::Args */);
    impl Args {
        pub fn new<I: IntoIterator<Item: Into<String>>>(args: I) -> Self;
        pub fn from_env() -> Self;
        pub fn subcommand(&mut self) -> Option<String>;
        pub fn flag(&mut self, name: &str) -> bool;
        pub fn value(&mut self, name: &str) -> Result<Option<String>, ArgsError>;
        pub fn parsed<T: FromStr>(&mut self, name: &str) -> Result<Option<T>, ArgsError>;
        pub fn finish(self) -> Result<Vec<String>, ArgsError>;
    }

    #[non_exhaustive]
    pub enum ArgsError {
        MissingValue { option: String },
        InvalidValue { option: String, value: String },
        Unexpected { argument: String },
    }
}

pub mod time {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct UtcDateTime(/* nadir_core::civil::DateTime */);
    impl UtcDateTime {
        pub fn now() -> Self;
        pub fn from_unix_seconds(seconds: i64) -> Self;
        pub fn date(self) -> String; // `2026-12-10`
    }
}
```

The code settled these details:

- **`next_u64` takes two 32-bit steps**, the first in the high half. **`below`** draws again
  when a draw would favor small results (rejection sampling), so every result is equally
  likely, and it panics on a bound of 0. **`fill`** takes one 32-bit step for each group of four
  bytes, in little-endian order, so the bytes are the same on every target.
- **The harness hands each case a `rng::Pcg32`.** `nadir-core`'s harness makes a
  `nadir_core::Pcg32` for each case; the wrapper moves it into a `rng::Pcg32` for the generator
  and back afterward, because safe Rust can't view one type as the other in place.
- **The seed variable is `NADIR_SEED`**, which the harness inside reads; the user chose it on
  2026-12-04 over a harness of hardshellDB's own that would read `HARDSHELL_TEST_SEED`.
  `testing::SEED_VAR` names it.
- **`ArgsError` reports `22023`** (`invalid_parameter_value`) for every variant, the code
  PostgreSQL uses for a setting or an argument that has a value it can't take. Its messages
  match `nadir-core`'s: ``option `--secs` needs a value``, ``invalid value `soon` for option
  `--secs` ``, and ``unexpected argument `--frobnicate` ``. It is `#[non_exhaustive]` because a
  later `nadir-core` may report more kinds of error.
- **`time` came with its first user**, as the user chose on 2026-12-04: the header of a
  benchmark baseline file, which records the day it was saved (M0.7, `subsystems/bench.md`).
  It holds only what that user needs. A `UtcDateTime` has no time zone and no leap seconds,
  as in Unix time, and `date` prints the year in at least four digits.

A property test prints a report when it fails: the property's name, the case, the seed, the
input, and the reason, ending with the command that replays it:

```text
property `no multiples of eight` failed at case 1 of 1000 (seed 0x4e41444952200001)
  error: 77832 is a multiple of eight
  input: 77832
  to reproduce, run the test again with NADIR_SEED=0x4e41444952200001
```

Without `NADIR_SEED`, the seed is fixed, so every run checks the same inputs; setting it to
another value tries others. The variable chooses test inputs only; it never changes how the code
under test behaves (`testing.md`).

## CSV codec

Planned in M8.1, for the shell's `\copy` and the server's `COPY` (M11.7). The reader and writer
will follow RFC 4180, the common definition of comma-separated values: fields separated by a
delimiter, a record per line, and fields that contain the delimiter, a quote, or a line break
enclosed in double quotes, with inner quotes doubled. They will also support the options
PostgreSQL's `COPY … (FORMAT csv)` takes: the delimiter, the quote and escape characters, a
header line, and the string that stands for `NULL`.

The reader streams from any `io::BufRead`, one record at a time, and never holds more than one
record. CSV input is hostile (`SECURITY.md`), so it enforces limits with named defaults:

| Limit | Default | Error |
| :- | :- | :- |
| Bytes in one field | 1 GiB, PostgreSQL's limit for one value | `54000` (`program_limit_exceeded`) |
| Fields in one record | 1,600, PostgreSQL's limit on columns in a table | `54000` (`program_limit_exceeded`) |
| Bytes in one record | 1 GiB | `54000` (`program_limit_exceeded`) |

Malformed input, such as a quote that never closes or text after a closing quote, fails with
`22P04` (`bad_copy_file_format`), with the line and column. Invalid UTF-8 fails with `22021`
(`character_not_in_repertoire`).

## Invariants

1. Every `SqlState` constant is five characters from `0`–`9` and `A`–`Z`, and names a code in
   PostgreSQL's appendix A.
2. `crc32c` returns `0xE3069283` for the ASCII bytes `123456789`, and matches the 32-byte test
   vectors in RFC 3720, appendix B.4.
3. `Crc32c` gives the same result as `crc32c` however the input is split into `update` calls.
4. For every `u64` and `i64`, decoding an encoding returns the value and the encoding's length,
   and the length is 1 to 10 bytes.
5. Every byte string is either the one canonical encoding of a value or is rejected with the
   variant that describes it; decoding never reads past the input and never panics.
6. With no sink installed, a log macro evaluates and formats nothing and writes nothing to
   stdout or stderr.
7. `Pcg32` with the same seed and stream returns the same sequence on all six targets.
8. Writing a table of fields and `NULL`s as CSV and reading it back returns the same table, for
   every combination of delimiter, quote, and header options.
9. CSV input over any limit fails with that limit's error before the reader allocates past it,
   and no input makes the reader panic.
10. A sink receives exactly the records at or below its maximum level, each with the target of
    the code that logged it, and a record above that level is never formatted.
11. A failing property test reports its seed, and running it again with that seed in
    `NADIR_SEED` reports the same failure.
12. `forward_to_nadir` hands each record at or below its level to `nadir-core`'s logger with the
    record's own target.

## Tests

| Invariant | Test | Task |
| :- | :- | :- |
| 1 | `sqlstate::tests::codes_are_well_formed`, and `codes_match_postgresql_appendix_a`, which checks each constant's code and name against a list copied from Table A.1 of PostgreSQL 19.0's appendix A; `new_rejects_*` check the constructor's guard | M0.2 |
| 2 | `crc32c::tests::matches_check_value` and `matches_rfc3720_vectors`, which checks all five examples in RFC 3720's appendix B.4; `matches_bitwise_reference_on_random_inputs` compares the tables with a one-bit-at-a-time version on 2,000 random inputs of 0 to 300 bytes | M0.3 |
| 3 | `crc32c::tests::split_updates_match_one_shot`, a property test over random inputs and split points | M0.3 |
| 4 | `varint::tests::round_trips_every_width`, which checks the smallest and largest value of each width from 1 to 10 bytes and 10,000 random values, and `round_trips_signed_values` | M0.3 |
| 5 | Tests for each rejected form: `rejects_truncated`, `rejects_overlong`, `rejects_overflow`; `matches_the_model_on_every_input_up_to_two_bytes` and `matches_the_model_on_random_inputs` (100,000 inputs of up to 12 bytes), which compare the decoder with a second one written differently and check that every accepted varint re-encodes to the same bytes; the `varint` fuzz target in `cargo xtask fuzz-smoke` | M0.3, M0.6 |
| 6 | `tests/log_silent.rs`: runs itself as a child process that logs at every level, with no sink, a value whose `Display` counts its calls; the child checks that the count is zero and no level is enabled, and the parent checks that the child wrote nothing to stdout or stderr | M0.4 |
| 7 | `rng::tests::sequence_is_fixed`, which checks the output of PCG32's reference implementation that its authors publish in their `pcg-c` repository (`test-high/expected/check-pcg32.out`); `next_u64_puts_the_first_step_high`, `below_matches_the_model`, `below_rejects_draws_that_would_bias_it`, and `fill_matches_the_model`, which check values from an independent PCG32 written in Python; CI runs them on all six targets (M0.8) | M0.4 |
| 8 | `csv::tests::round_trips_tables`, a property test | M8.1 |
| 9 | One test per limit (`rejects_field_over_limit` and the rest), malformed-input tests that assert `22P04` with the line and column, and the `csv` fuzz target | M8.1 |
| 10 | `log::tests`: `sink_receives_records_up_to_its_level_with_their_target`, `skipped_records_are_not_formatted_or_evaluated`, `enabled_follows_the_sinks_level`, `log_checks_the_level_of_a_record_passed_directly`, and the tests that replace and remove sinks, including from inside a sink and from a replaced sink's `Drop` | M0.4 |
| 11 | `tests/testing_replay.rs`: runs a failing property in a child process with no seed, then with the seed its report names (expecting the same report), then with another seed (expecting another input); `testing::tests` check the report's lines, the shrinking of `check_sized`, and that each case draws from the harness's generator | M0.4 |
| 12 | `tests/log_forward.rs`: logs at every level from a module of its own and reads `nadir-core`'s in-memory buffer back, at two maximum levels | M0.4 |

The property tests of M0.3 run on `testing::check` since M0.4, so a failure prints its seed and
`NADIR_SEED` can try others.

The error pattern is tested by `sqlstate::tests::error_*`, on an example enum with one variant
that wraps a `std::io::Error` and one that doesn't: it formats as one lowercase line, keeps its
source, joins with that source into one line, and reports its code directly and through
`dyn SqlError`. Each crate's own tests check its real messages and codes exactly (M0.2).

`args::tests` check each form of argument, each error with its message and code, and that
`from_env` leaves out the program's name (M0.4).

`time::tests` check the date at the Unix epoch and one second before it, at a leap day, on a day
in 2026, and on the first day of year 1 (the last three computed with Python's `datetime`), that
values sort in time order, and that `now` reads the system clock (M0.7).
