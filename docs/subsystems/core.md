# Subsystem: `hardshell-core`

`hardshell-core` is layer 0 of the workspace: the small pieces every other crate needs and that
depend on nothing but `std` and `nadir-core`. It holds the error conventions and SQLSTATE codes
(M0.2), and the CRC-32C checksum and variable-length integers (M0.3). It will also hold the
logging hook that libraries report through, thin wrappers over `nadir-core` for random numbers,
property tests, argument parsing, and UTC timestamps, and later a CSV codec. Its checksum and
varint decoder never panic on input, and their formats never change once a file uses them. The
logging hook (M0.4) will let library crates report diagnostics without printing. ADR-0004
(first-party dependencies only, with `nadir-core` 0.4 behind wrapper modules) and ADR-0006
(safety over speed, including keyed hashing of user data) shaped it, and ADR-0014 (CRC-32C on
every page and frame) fixes its checksum.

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

Planned in M0.4. Library crates never print (`rust.md`). They will report diagnostics through the
macros in `hardshell_core::log`: `error!`, `warn!`, `info!`, `debug!`, and `trace!`. Each record
carries its level, its target (the module path of the code that logged it), and its message as
`fmt::Arguments`.

The hook is silent until the application installs a sink. With no sink, the maximum level is
`Off`, every macro returns after one atomic load, and no message is formatted. An application
installs one sink for the process, with a maximum level; records above that level are skipped
before formatting.

Planned in M0.4; the code settles the details.

```rust
pub enum Level { Error, Warn, Info, Debug, Trace }

pub struct Record<'a> {
    pub level: Level,
    pub target: &'static str,
    pub args: std::fmt::Arguments<'a>,
}

pub trait Sink: Send + Sync {
    fn log(&self, record: &Record<'_>);
}

/// Installs the process's sink, replacing any earlier one. `None` turns logging off.
pub fn set_sink(sink: Option<std::sync::Arc<dyn Sink>>, max_level: Level);

/// For the binaries: forwards every record to `nadir-core`'s logger.
pub fn forward_to_nadir(max_level: Level);
```

The `hardshell` shell and the `hardshelldb` server call `forward_to_nadir`, which installs a sink
that hands each record to `nadir-core`'s logger: stderr, a rotating file, and an in-memory buffer
of recent lines suit a command-line tool and a server. `nadir-core`'s own macros record the
module path of the code that calls them, which here would be `hardshell_core::log`, so M0.4 must
choose the `nadir-core` entry point that keeps the original record's target, and test that it
does. An application that embeds `hardshellite` can install its own sink instead, forwarding to
whatever logger it uses. Code on hot paths, such as the buffer pool's lookup, doesn't log at all.

## Wrappers over `nadir-core`

Planned in M0.4. Each wrapper exposes only what the workspace uses, under hardshellDB's names, so
the rest of the workspace never names a `nadir-core` type.

| Module | Wraps | Used for |
| :- | :- | :- |
| `rng` | `nadir_core::Pcg32` | Seeded random numbers that are the same on every OS: workloads, fault schedules, fuzzing, and test data. Never for secrets or keys |
| `testing` | `nadir_core::testing::check` and `check_sized` | Property tests: run a check on many generated inputs and report the seed of a failure, so it can be replayed |
| `args` | `nadir_core::cli::Args` | Argument parsing in `hardshell`, `hardshelldb`, and `xtask` |
| `time` | `nadir_core::civil::DateTime` | UTC timestamps in log lines and in the names of fuzz-crash and backup files. SQL dates and times are separate, in `hardshell-types` |

Planned in M0.4; the code settles the details.

```rust
pub mod rng {
    pub struct Pcg32(/* nadir_core::Pcg32 */);
    impl Pcg32 {
        pub fn new(seed: u64, stream: u64) -> Self;
        pub fn next_u32(&mut self) -> u32;
        pub fn next_u64(&mut self) -> u64;
        pub fn below(&mut self, bound: u64) -> u64;
        pub fn fill(&mut self, out: &mut [u8]);
    }
}
```

A property test prints its seed when it fails, and the environment variable
`HARDSHELL_TEST_SEED` replays that seed. The variable chooses test inputs only; it never changes
how the code under test behaves (`testing.md`).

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
6. With no sink installed, a log macro formats nothing and writes nothing to stdout or stderr.
7. `Pcg32` with the same seed and stream returns the same sequence on all six targets.
8. Writing a table of fields and `NULL`s as CSV and reading it back returns the same table, for
   every combination of delimiter, quote, and header options.
9. CSV input over any limit fails with that limit's error before the reader allocates past it,
   and no input makes the reader panic.

## Tests

| Invariant | Test | Task |
| :- | :- | :- |
| 1 | `sqlstate::tests::codes_are_well_formed`, and `codes_match_postgresql_appendix_a`, which checks each constant's code and name against a list copied from Table A.1 of PostgreSQL 19.0's appendix A; `new_rejects_*` check the constructor's guard | M0.2 |
| 2 | `crc32c::tests::matches_check_value` and `matches_rfc3720_vectors`, which checks all five examples in RFC 3720's appendix B.4; `matches_bitwise_reference_on_random_inputs` compares the tables with a one-bit-at-a-time version on 2,000 random inputs of 0 to 300 bytes | M0.3 |
| 3 | `crc32c::tests::split_updates_match_one_shot`, a property test over random inputs and split points | M0.3 |
| 4 | `varint::tests::round_trips_every_width`, which checks the smallest and largest value of each width from 1 to 10 bytes and 10,000 random values, and `round_trips_signed_values` | M0.3 |
| 5 | Tests for each rejected form: `rejects_truncated`, `rejects_overlong`, `rejects_overflow`; `matches_the_model_on_every_input_up_to_two_bytes` and `matches_the_model_on_random_inputs` (100,000 inputs of up to 12 bytes), which compare the decoder with a second one written differently and check that every accepted varint re-encodes to the same bytes; the `varint` fuzz target in `cargo xtask fuzz-smoke` | M0.3, M0.6 |
| 6 | `tests/log_silent.rs`: logs a value whose `Display` counts its calls, with no sink, and asserts the count is zero | M0.4 |
| 7 | `rng::tests::sequence_is_fixed`, which compares the first values for fixed seeds with values recorded in the test; CI runs it on all six targets (M0.8) | M0.4 |
| 8 | `csv::tests::round_trips_tables`, a property test | M8.1 |
| 9 | One test per limit (`rejects_field_over_limit` and the rest), malformed-input tests that assert `22P04` with the line and column, and the `csv` fuzz target | M8.1 |

The property tests of M0.3 draw their inputs from `test_rng`, a SplitMix64 generator (a small
seeded generator that adds a constant to its state and scrambles the sum) with a fixed seed in
each test, compiled only into test builds. A failure names its input, and the fixed seed makes it
recur on every run. M0.4 moves these tests onto `testing`, so a failure also prints its seed and
`HARDSHELL_TEST_SEED` can try others, and removes `test_rng`.

The error pattern is tested by `sqlstate::tests::error_*`, on an example enum with one variant
that wraps a `std::io::Error` and one that doesn't: it formats as one lowercase line, keeps its
source, joins with that source into one line, and reports its code directly and through
`dyn SqlError`. Each crate's own tests check its real messages and codes exactly (M0.2).

The forwarding sink is tested in `tests/log_forward.rs`, which checks that a record logged in one
module reaches `nadir-core`'s in-memory buffer with that module's target (M0.4).
