# hardshell-core

The small pieces that every other hardshellDB crate needs: the SQLSTATE
codes (PostgreSQL's five-character error codes) and the trait that every
hardshellDB error implements to report one, the CRC-32C checksum,
variable-length integers, a logging hook that stays silent until an
application installs a sink, and seeded random numbers, property tests,
and argument parsing built on
[`nadir-core`](https://crates.io/crates/nadir-core).

It is part of [hardshellDB](https://github.com/jabbott-iii/hardshellDB), a
SQL database engine in Rust with SQL modeled on PostgreSQL's, no third-party
crates, and no `unsafe` code. Applications will reach it through
[hardshellite](https://crates.io/crates/hardshellite), the embedded library,
rather than depend on it directly.

## Status

hardshellDB is built in the open, one task of its
[roadmap](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/roadmap.md)
at a time, and this crate is at the start of that plan:

- **Built:** `SqlState`, with a constant for each SQLSTATE code that
  hardshellDB reports, and the `SqlError` trait (task M0.2); the CRC-32C
  checksum and variable-length integers (M0.3); the logging hook, and the
  `rng`, `testing`, and `args` modules over `nadir-core` (M0.4).
- **Planned:** a wrapper for UTC timestamps, with its first user, and a
  CSV reader and writer (M8.1).

Until 1.0, any release may change the API.

## Usage

The other hardshellDB crates use this one to report errors. Every error
reports a SQLSTATE code, the same one PostgreSQL reports for the same
condition, so a caller can tell errors apart without reading their
messages:

```rust
use hardshell_core::SqlState;

let code = SqlState::UNDEFINED_TABLE;
assert_eq!(code.as_str(), "42P01");
```

Match errors by their code, never by their message text, which may change.

The storage crates use the checksum and the variable-length integers in
the formats they write to disk. Decoding a varint never panics: bytes that
aren't the one valid encoding of a value fail with an error that reports
`XX001` (`data_corrupted`):

```rust
use hardshell_core::varint::{self, VarintError};
use hardshell_core::{SqlError, SqlState, crc32c};

assert_eq!(crc32c(b"123456789"), 0xE306_9283);

let mut bytes = Vec::new();
varint::encode_u64(300, &mut bytes);
assert_eq!(varint::decode_u64(&bytes), Ok((300, 2)));

assert_eq!(varint::decode_u64(&[0x80]), Err(VarintError::Truncated));
assert_eq!(VarintError::Truncated.sqlstate(), SqlState::DATA_CORRUPTED);
```

A library crate logs through the hook, which costs one atomic load and
formats nothing until an application installs a sink:

```rust
use hardshell_core::log;

log::warn!("page {} failed its checksum", 7);
assert!(!log::enabled(log::Level::Error));
```

## Documentation

- [The crate's design](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/subsystems/core.md)
- [hardshellDB on GitHub](https://github.com/jabbott-iii/hardshellDB)

## License

Licensed under the Apache License 2.0. The package holds the license's text
in `LICENSE`.
