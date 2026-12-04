# hardshell-core

The small pieces that every other hardshellDB crate needs. Today that is
the SQLSTATE codes (PostgreSQL's five-character error codes) and the trait
that every hardshellDB error implements to report one. The CRC-32C
checksum, variable-length integers, a logging hook that stays silent until
an application installs a callback, and wrappers over `nadir-core` for
random numbers, property tests, argument parsing, and timestamps are
planned.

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
  hardshellDB reports, and the `SqlError` trait (task M0.2).
- **Planned:** the CRC-32C checksum and variable-length integers (M0.3), and
  the logging hook and the `nadir-core` wrappers (M0.4).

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

## Documentation

- [The crate's design](https://github.com/jabbott-iii/hardshellDB/blob/main/docs/subsystems/core.md)
- [hardshellDB on GitHub](https://github.com/jabbott-iii/hardshellDB)

## License

Licensed under the Apache License 2.0. The package holds the license's text
in `LICENSE`.
